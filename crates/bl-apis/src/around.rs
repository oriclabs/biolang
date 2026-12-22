//! Requests without a network library, for WebAssembly: the program around
//! the module sends them.
//!
//! The host sends one request and gives back what came, also when that is a
//! redirect or a refusal. Which addresses may be asked, how often, and where
//! a redirect leads is decided here, as it is natively.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::client::{
    authority, blast_status_gap, is_credential, keeps_credentials, min_gap, permit, redact_keys,
    resolve_location,
};
use crate::error::{ApiError, Result};

pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub body: Option<&'a str>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Answer {
    pub status: u16,
    /// Names in lower case.
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

/// What the program around the module offers.
pub trait Host {
    /// Sends the request and waits for the answer. An `Err` says why there
    /// is none; a redirect is an answer, and is not followed.
    fn send(&self, request: &Request) -> std::result::Result<Answer, String>;

    /// Milliseconds on a clock that only goes forward.
    fn now(&self) -> f64;

    fn wait(&self, milliseconds: f64);

    /// An environment variable.
    fn variable(&self, name: &str) -> Option<String>;
}

thread_local! {
    static HOST: RefCell<Option<Rc<dyn Host>>> = const { RefCell::new(None) };
    /// When the next request to each host may start.
    static NEXT: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

pub fn set_host(host: Option<Rc<dyn Host>>) {
    HOST.with(|h| *h.borrow_mut() = host);
}

fn host() -> Option<Rc<dyn Host>> {
    HOST.with(|h| h.borrow().clone())
}

/// The host's clock, in milliseconds.
pub(crate) fn now() -> Option<f64> {
    Some(host()?.now())
}

pub(crate) fn variable(name: &str) -> Option<String> {
    host()?.variable(name)
}

const MAX_ATTEMPTS: u32 = 3;
const MAX_REDIRECTS: usize = 5;

/// Waits for the turn of a request to `url`, and keeps the one after it.
/// A BLAST status check also keeps its RID's one-minute gap.
fn pace(host: &dyn Host, url: &str) {
    let name = authority(url).to_ascii_lowercase();
    let gap = min_gap(url).map_or(0.0, |gap| gap.as_millis() as f64);
    let mut slots = vec![(name, gap)];
    if let Some((rid, gap)) = blast_status_gap(url) {
        slots.push((rid, gap.as_millis() as f64));
    }
    let now = host.now();
    let start = NEXT.with(|next| {
        let mut next = next.borrow_mut();
        let start = slots
            .iter()
            .filter_map(|(name, _)| next.get(name).copied())
            .fold(now, f64::max);
        for (name, gap) in slots {
            next.insert(name, start + gap);
        }
        start
    });
    if start > now {
        host.wait(start - now);
    }
}

/// Holds back the next request to a host whose answer says that the allowed
/// number is used up.
fn note_limit(host: &dyn Host, url: &str, answer: &Answer) {
    let number = |name| {
        answer
            .header(name)
            .and_then(|v| v.trim().parse::<u64>().ok())
    };
    if number("x-ratelimit-remaining") != Some(0) {
        return;
    }
    // Some services give the seconds to wait, others the time of day in
    // seconds since 1970. For the second, the most that is ever waited.
    let seconds = number("x-ratelimit-reset").unwrap_or(1).clamp(1, 10);
    let until = host.now() + seconds as f64 * 1000.0;
    NEXT.with(|next| {
        let mut next = next.borrow_mut();
        let slot = next
            .entry(authority(url).to_ascii_lowercase())
            .or_insert(until);
        *slot = slot.max(until);
    });
}

/// One request, sent again after a short wait when the service is busy.
fn send_once(host: &dyn Host, request: &Request) -> Result<Answer> {
    let mut attempt = 1;
    loop {
        pace(host, request.url);
        let answer = host
            .send(request)
            .map_err(|why| ApiError::Network(redact_keys(&why)))?;
        note_limit(host, request.url, &answer);
        if attempt == MAX_ATTEMPTS || !matches!(answer.status, 429 | 502 | 503 | 504) {
            return Ok(answer);
        }
        let asked = answer
            .header("retry-after")
            .and_then(|v| v.trim().parse::<u64>().ok());
        host.wait(match asked {
            Some(seconds) => seconds.min(10) as f64 * 1000.0,
            None => 700.0 * f64::from(attempt),
        });
        attempt += 1;
    }
}

/// Sends a request and follows its redirects: the body of the answer and its
/// Content-Type.
pub(crate) fn send(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    timeout_secs: u64,
) -> Result<(String, Option<String>)> {
    let host = host().ok_or_else(|| {
        ApiError::Network("the program running BioLang does not offer network access".to_string())
    })?;
    let mut method = method;
    let mut body = body;
    let mut url = url.to_string();
    let mut headers: Vec<(String, String)> = headers
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    for _ in 0..=MAX_REDIRECTS {
        let answer = send_once(
            host.as_ref(),
            &Request {
                method,
                url: &url,
                headers: &headers,
                body,
                timeout_secs,
            },
        )?;
        let moved = match answer.status {
            301..=303 => true,
            307 | 308 => body.is_none(),
            _ => false,
        };
        let target = match answer.header("location") {
            Some(location) if moved => resolve_location(&url, location),
            _ => return finish(answer, &url),
        };
        permit(&target).map_err(|reason| {
            ApiError::Network(format!(
                "the redirect to {} was not followed: {reason}",
                redact_keys(&target)
            ))
        })?;
        if !keeps_credentials(&url, &target) {
            headers.retain(|(name, _)| !is_credential(name));
        }
        if body.take().is_some() {
            method = "GET";
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        }
        url = target;
    }
    Err(ApiError::Network(format!(
        "more than {MAX_REDIRECTS} redirects, the last to {}",
        redact_keys(&url)
    )))
}

fn finish(answer: Answer, url: &str) -> Result<(String, Option<String>)> {
    let url = redact_keys(url);
    match answer.status {
        200..=399 => {
            let kind = answer.header("content-type").map(str::to_string);
            Ok((answer.body, kind))
        }
        429 => Err(ApiError::RateLimit { retry_after: None }),
        code @ (401 | 403) => Err(ApiError::Auth(format!(
            "HTTP {code} from {url}: {}",
            answer.body
        ))),
        status => Err(ApiError::Http {
            status,
            url,
            body: answer.body,
        }),
    }
}
