use std::collections::HashMap;

use crate::error::{ApiError, Result};

/// Shared HTTP client with timeout, user-agent, and API key management.
pub struct BaseClient {
    agent: ureq::Agent,
    api_keys: HashMap<String, String>,
}

/// Asked before every request; an `Err` stops it. Set once by the program
/// embedding this crate, which is where any policy about hosts lives.
static REQUEST_GUARD: std::sync::OnceLock<fn(&str) -> std::result::Result<(), String>> =
    std::sync::OnceLock::new();

/// Install the function asked before every request. The first call wins.
pub fn set_request_guard(guard: fn(&str) -> std::result::Result<(), String>) {
    let _ = REQUEST_GUARD.set(guard);
}

fn permit(url: &str) -> Result<()> {
    match REQUEST_GUARD.get() {
        Some(guard) => guard(url).map_err(ApiError::Denied),
        None => Ok(()),
    }
}

/// The gap a service asks clients to leave between requests, where it
/// publishes one. NCBI E-utilities allow 3 requests a second without an API
/// key and 10 with one, and answer 429 past that.
pub(crate) fn min_gap(url: &str) -> Option<std::time::Duration> {
    if authority(url).eq_ignore_ascii_case("eutils.ncbi.nlm.nih.gov") {
        let millis = if url.contains("api_key=") { 105 } else { 340 };
        return Some(std::time::Duration::from_millis(millis));
    }
    None
}

/// When the next request to each paced host may start. Shared by every client
/// in the process: NCBI counts requests per address, not per client.
static NEXT_SLOT: std::sync::Mutex<Option<HashMap<String, std::time::Instant>>> =
    std::sync::Mutex::new(None);

/// Wait, if needed, so requests to a paced host keep the gap it asks for.
fn pace(url: &str) {
    let Some(gap) = min_gap(url) else { return };
    let host = authority(url).to_ascii_lowercase();
    let wait = {
        let mut slots = NEXT_SLOT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let slots = slots.get_or_insert_with(HashMap::new);
        let now = std::time::Instant::now();
        let start = slots.get(&host).copied().filter(|slot| *slot > now).unwrap_or(now);
        slots.insert(host, start + gap);
        start.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

/// How many times one request is sent before its failure is reported.
const MAX_ATTEMPTS: u64 = 3;

/// Send a request, pacing it, and send it again after a short wait when the
/// service says it is busy (429) or briefly unavailable (502, 503, 504).
fn send_with_retries(
    url: &str,
    mut send: impl FnMut() -> std::result::Result<ureq::Response, ureq::Error>,
) -> std::result::Result<ureq::Response, ureq::Error> {
    let mut attempt = 1;
    loop {
        pace(url);
        match send() {
            Err(ureq::Error::Status(code, response))
                if attempt < MAX_ATTEMPTS && matches!(code, 429 | 502 | 503 | 504) =>
            {
                let asked = response
                    .header("retry-after")
                    .and_then(|value| value.trim().parse::<u64>().ok());
                let wait = match asked {
                    Some(seconds) => std::time::Duration::from_secs(seconds.min(10)),
                    None => std::time::Duration::from_millis(700 * attempt),
                };
                std::thread::sleep(wait);
                attempt += 1;
            }
            other => return other,
        }
    }
}

/// How many redirects one request may follow.
const MAX_REDIRECTS: usize = 5;

/// Follows redirects one at a time, asking `permit` about each address first.
///
/// ureq follows redirects below anything a caller can see, so a check made on
/// the address a script gave says nothing about where the request ends up: an
/// allowed host answers 302 and the request goes on to one that is not. With
/// this in place the agent follows nothing by itself.
struct CheckedRedirects {
    permit: Box<dyn Fn(&str) -> std::result::Result<(), String> + Send + Sync>,
    follow: ureq::Agent,
}

fn refused(why: String) -> ureq::Error {
    ureq::Error::from(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why))
}

impl ureq::Middleware for CheckedRedirects {
    fn handle(
        &self,
        request: ureq::Request,
        next: ureq::MiddlewareNext,
    ) -> std::result::Result<ureq::Response, ureq::Error> {
        let method = request.method().to_ascii_uppercase();
        let mut url = request.url().to_string();
        let mut headers: Vec<(String, String)> = request
            .header_names()
            .into_iter()
            .filter_map(|name| request.header(&name).map(|value| (name.clone(), value.to_string())))
            .collect();
        let mut response = next.handle(request)?;
        for _ in 0..MAX_REDIRECTS {
            let status = response.status();
            // Only these five mean "go there instead". A 300 or a 304 can
            // carry a Location too, and is an answer in its own right.
            if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            let Some(location) = response.header("location") else {
                return Ok(response);
            };
            let target = resolve_location(&url, location);
            if let Err(reason) = (self.permit)(&target) {
                return Err(refused(format!(
                    "the redirect to {} was not followed: {reason}",
                    redact_keys(&target)
                )));
            }
            // A GET or HEAD is repeated at the new address. A request with a
            // body is repeated as a GET only where the status says to; for
            // 307 and 308 the caller gets the redirect itself.
            let reading = matches!(method.as_str(), "GET" | "HEAD");
            if !reading && !matches!(status, 301 | 302 | 303) {
                return Ok(response);
            }
            let same_host = authority(&url).eq_ignore_ascii_case(authority(&target));
            // Dropped for good, not for this hop alone: a later hop that stays
            // on the new host would otherwise count as "same host" and send
            // the first host's credentials to it.
            if !keeps_credentials(&url, &target) {
                headers.retain(|(name, _)| !is_credential(name));
            }
            if !same_host {
                headers.retain(|(name, _)| !name.eq_ignore_ascii_case("host"));
            }
            let mut onward = if method == "HEAD" {
                self.follow.head(&target)
            } else {
                self.follow.get(&target)
            };
            for (name, value) in &headers {
                let name_lower = name.to_ascii_lowercase();
                let carries_body = matches!(name_lower.as_str(), "content-length" | "content-type");
                if (carries_body && !reading) || name_lower == "content-length" {
                    continue;
                }
                onward = onward.set(name, value);
            }
            response = onward.call()?;
            url = target;
        }
        Err(refused(format!("more than {MAX_REDIRECTS} redirects from {}", redact_keys(&url))))
    }
}

/// Whether a header carries a credential.
fn is_credential(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "authorization" | "proxy-authorization" | "cookie")
        || name.contains("api-key")
        || name.contains("apikey")
        || name.contains("token")
}

/// Whether a request's credentials may go with it to a redirect target: only
/// to the same host and port, and never from https down to plain http, where
/// anyone on the path could read them.
fn keeps_credentials(from: &str, to: &str) -> bool {
    let scheme = |url: &str| url.split_once("://").map_or("", |(scheme, _)| scheme).to_ascii_lowercase();
    let downgrade = scheme(from) == "https" && scheme(to) != "https";
    authority(from).eq_ignore_ascii_case(authority(to)) && !downgrade
}

/// Build an agent that asks `permit` about every address it is redirected to
/// before going there, and stops with an error when the answer is no.
pub fn with_checked_redirects(
    builder: ureq::AgentBuilder,
    permit: impl Fn(&str) -> std::result::Result<(), String> + Send + Sync + 'static,
) -> ureq::Agent {
    let mut follow = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("biolang/0.1")
        .redirects(0);
    if let Some(proxy) = proxy_from_env() {
        follow = follow.proxy(proxy);
    }
    builder
        .redirects(0)
        .middleware(CheckedRedirects {
            permit: Box::new(permit),
            follow: follow.build(),
        })
        .build()
}

/// The `host[:port]` part of an address, without any user name.
fn authority(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

/// The address a `Location` header means, given the address that sent it.
pub(crate) fn resolve_location(base: &str, location: &str) -> String {
    let location = location.trim();
    let has_scheme = location.split_once("://").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    if has_scheme {
        return location.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    if let Some(host_and_path) = location.strip_prefix("//") {
        return format!("{scheme}://{host_and_path}");
    }
    let path_start = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..path_start];
    if location.starts_with('/') {
        return format!("{scheme}://{host}{location}");
    }
    let path = rest[path_start..].split(['?', '#']).next().unwrap_or("");
    let folder = match path.rfind('/') {
        Some(last) => &path[..=last],
        None => "/",
    };
    format!("{scheme}://{host}{folder}{location}")
}

/// Read a response body, allowing far more than ureq's default.
///
/// `Response::into_string()` refuses anything over 10 MB with "response too big
/// for into_string". Genomic payloads pass that routinely — chromosome 17 as
/// FASTA is ~83 MB, and UCSC's hg38 track list clears it too — so those calls
/// failed outright rather than returning data. The cap here exists only so a
/// runaway response cannot exhaust memory silently.
const MAX_BODY_BYTES: u64 = 512 * 1024 * 1024;

fn read_body(resp: ureq::Response, url: &str) -> Result<String> {
    use std::io::Read;
    let mut body = String::new();
    resp.into_reader()
        .take(MAX_BODY_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| ApiError::Parse {
            context: url.to_string(),
            source: e.to_string(),
        })?;
    Ok(body)
}

impl BaseClient {
    /// Create a new client, auto-reading known API keys from env vars.
    pub fn new() -> Self {
        let mut builder = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(30))
            .user_agent("bio-apis/0.1");
        if let Some(proxy) = proxy_from_env() {
            builder = builder.proxy(proxy);
        }
        let agent = with_checked_redirects(builder, |url| match REQUEST_GUARD.get() {
            Some(guard) => guard(url),
            None => Ok(()),
        });

        let mut api_keys = HashMap::new();
        for var in &["NCBI_API_KEY", "COSMIC_API_KEY"] {
            if let Ok(val) = std::env::var(var) {
                if !val.is_empty() {
                    api_keys.insert(var.to_string(), val);
                }
            }
        }

        BaseClient { agent, api_keys }
    }

    /// Store an API key by name.
    pub fn set_api_key(&mut self, name: &str, value: String) {
        self.api_keys.insert(name.to_string(), value);
    }

    /// Retrieve an API key by name.
    pub fn get_api_key(&self, name: &str) -> Option<&str> {
        self.api_keys.get(name).map(|s| s.as_str())
    }

    /// HTTP GET returning the response body as a string.
    pub fn get_text(&self, url: &str) -> Result<String> {
        permit(url)?;
        let request = self.agent.get(url).set("Accept-Encoding", "identity");
        let resp = send_with_retries(url, || request.clone().call())
            .map_err(|e| map_ureq_error(e, url))?;
        read_body(resp, url)
    }

    /// HTTP GET returning parsed JSON.
    pub fn get_json(&self, url: &str) -> Result<serde_json::Value> {
        let text = self.get_text(url)?;
        serde_json::from_str(&text).map_err(|e| ApiError::Parse {
            context: url.to_string(),
            source: e.to_string(),
        })
    }

    /// HTTP GET with custom headers, returning parsed JSON.
    pub fn get_json_with_headers(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value> {
        permit(url)?;
        let mut req = self.agent.get(url).set("Accept-Encoding", "identity");
        for (k, v) in headers {
            req = req.set(k, v);
        }
        let resp = send_with_retries(url, || req.clone().call())
            .map_err(|e| map_ureq_error(e, url))?;
        let text = read_body(resp, url)?;
        serde_json::from_str(&text).map_err(|e| ApiError::Parse {
            context: url.to_string(),
            source: e.to_string(),
        })
    }

    /// HTTP GET with custom headers, returning raw text.
    pub fn get_text_with_headers(&self, url: &str, headers: &[(&str, &str)]) -> Result<String> {
        permit(url)?;
        let mut req = self.agent.get(url).set("Accept-Encoding", "identity");
        for (k, v) in headers {
            req = req.set(k, v);
        }
        let resp = send_with_retries(url, || req.clone().call())
            .map_err(|e| map_ureq_error(e, url))?;
        read_body(resp, url)
    }

    /// HTTP POST with JSON body, returning parsed JSON.
    pub fn post_json(&self, url: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        permit(url)?;
        let request = self.agent.post(url).set("Content-Type", "application/json");
        let payload = body.to_string();
        let resp = send_with_retries(url, || request.clone().send_string(&payload))
            .map_err(|e| map_ureq_error(e, url))?;
        let text = read_body(resp, url)?;
        serde_json::from_str(&text).map_err(|e| ApiError::Parse {
            context: url.to_string(),
            source: e.to_string(),
        })
    }

    /// HTTP POST with form-encoded body, returning raw text.
    pub fn post_form(&self, url: &str, params: &[(&str, &str)]) -> Result<String> {
        permit(url)?;
        let mut req = self.agent.post(url);
        // Build form-encoded body
        let body: String = params
            .iter()
            .map(|(k, v)| format!("{}={}", urlencod(k), urlencod(v)))
            .collect::<Vec<_>>()
            .join("&");
        req = req.set("Content-Type", "application/x-www-form-urlencoded");
        let resp = send_with_retries(url, || req.clone().send_string(&body))
            .map_err(|e| map_ureq_error(e, url))?;
        read_body(resp, url)
    }
}

impl Default for BaseClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Read proxy settings from environment variables.
/// Checks ALL_PROXY, HTTPS_PROXY, HTTP_PROXY in order (case-insensitive).
fn proxy_from_env() -> Option<ureq::Proxy> {
    for var in &[
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(val) = std::env::var(var) {
            if !val.is_empty() {
                if let Ok(proxy) = ureq::Proxy::new(&val) {
                    return Some(proxy);
                }
            }
        }
    }
    None
}

/// Minimal percent-encoding for form values.
/// Escape a value for use anywhere in an address: everything but letters,
/// digits and `-_.~` becomes `%XX`, so a value cannot end its parameter or
/// start another.
pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) fn urlencod(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

/// The address with any `api_key` value replaced, for error messages. An
/// error reaches the script (through `catch`) and the terminal, and neither
/// should be handed the user's key.
pub(crate) fn redact_keys(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    let mut rest = url;
    while let Some(at) = rest.find("api_key=") {
        let value_start = at + "api_key=".len();
        out.push_str(&rest[..value_start]);
        out.push_str("***");
        let value_end = rest[value_start..]
            .find(['&', '#', ' '])
            .map_or(rest.len(), |offset| value_start + offset);
        rest = &rest[value_end..];
    }
    out.push_str(rest);
    out
}

/// Map ureq errors to our ApiError.
fn map_ureq_error(err: ureq::Error, url: &str) -> ApiError {
    let url = redact_keys(url);
    let url = url.as_str();
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            if code == 429 {
                ApiError::RateLimit { retry_after: None }
            } else if code == 401 || code == 403 {
                ApiError::Auth(format!("HTTP {code} from {url}: {body}"))
            } else {
                ApiError::Http {
                    status: code,
                    url: url.to_string(),
                    body,
                }
            }
        }
        ureq::Error::Transport(t) => ApiError::Network(redact_keys(&t.to_string())),
    }
}

#[cfg(test)]
mod redaction_tests {
    use super::redact_keys;

    #[test]
    fn an_api_key_in_an_address_is_not_repeated_in_errors() {
        let shown = redact_keys("https://eutils.ncbi.nlm.nih.gov/esearch.fcgi?db=gene&api_key=abc123SECRET&term=x");
        assert!(!shown.contains("abc123SECRET"), "{shown}");
        assert!(shown.contains("api_key=***"), "{shown}");
        assert!(shown.contains("term=x"), "{shown}");
        assert_eq!(redact_keys("https://host/path?term=x"), "https://host/path?term=x");
    }
}

#[cfg(test)]
mod redirect_tests {
    use super::{resolve_location, with_checked_redirects};
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// A local server that answers one request with `response` and records
    /// that it was asked.
    fn serve_once(response: String) -> (u16, Arc<AtomicBool>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(AtomicBool::new(false));
        let flag = asked.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                flag.store(true, Ordering::SeqCst);
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (port, asked)
    }

    fn ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn redirect(to: &str) -> String {
        format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    }

    #[test]
    fn a_redirect_to_a_refused_address_is_not_followed() {
        let (second, second_asked) = serve_once(ok("secret"));
        let (first, _) = serve_once(redirect(&format!("http://127.0.0.1:{second}/data")));
        let refused = format!(":{second}/");
        let agent = with_checked_redirects(ureq::AgentBuilder::new(), move |url| {
            if url.contains(&refused) {
                Err("that host is not in the allowed list".to_string())
            } else {
                Ok(())
            }
        });

        let error = agent
            .get(&format!("http://127.0.0.1:{first}/start"))
            .call()
            .unwrap_err()
            .to_string();

        assert!(error.contains("redirect"), "{error}");
        assert!(error.contains("not in the allowed list"), "{error}");
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!second_asked.load(Ordering::SeqCst), "the refused address was contacted");
    }

    #[test]
    fn a_redirect_to_an_accepted_address_is_followed() {
        let (second, _) = serve_once(ok("moved here"));
        let (first, _) = serve_once(redirect(&format!("http://127.0.0.1:{second}/data")));
        let agent = with_checked_redirects(ureq::AgentBuilder::new(), |_| Ok(()));

        let body = agent
            .get(&format!("http://127.0.0.1:{first}/start"))
            .call()
            .unwrap()
            .into_string()
            .unwrap();

        assert_eq!(body, "moved here");
    }

    #[test]
    fn a_redirect_address_is_read_against_the_one_that_sent_it() {
        let from = "https://host.example/a/b/page?x=1";
        assert_eq!(resolve_location(from, "https://other.example/z"), "https://other.example/z");
        assert_eq!(resolve_location(from, "/root/file"), "https://host.example/root/file");
        assert_eq!(resolve_location(from, "sibling"), "https://host.example/a/b/sibling");
        assert_eq!(resolve_location(from, "//cdn.example/x"), "https://cdn.example/x");
    }
}

#[cfg(test)]
mod pacing_tests {
    use super::{min_gap, pace, BaseClient};
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    /// A local server that answers each connection in turn with the next response.
    fn serve_in_turn(responses: Vec<String>) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        port
    }

    fn answer(status: &str, extra: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_busy_answer_is_asked_again() {
        let port = serve_in_turn(vec![
            answer("429 Too Many Requests", "Retry-After: 0\r\n", ""),
            answer("503 Service Unavailable", "Retry-After: 0\r\n", ""),
            answer("200 OK", "", "the data"),
        ]);
        let body = BaseClient::new()
            .get_text(&format!("http://127.0.0.1:{port}/x"))
            .unwrap();
        assert_eq!(body, "the data");
    }

    #[test]
    fn a_service_that_stays_busy_is_reported_after_three_tries() {
        let busy = || answer("429 Too Many Requests", "Retry-After: 0\r\n", "");
        let port = serve_in_turn(vec![busy(), busy(), busy(), answer("200 OK", "", "too late")]);
        let error = BaseClient::new()
            .get_text(&format!("http://127.0.0.1:{port}/x"))
            .unwrap_err();
        assert!(matches!(error, crate::error::ApiError::RateLimit { .. }), "{error}");
    }

    #[test]
    fn a_missing_page_is_not_asked_again() {
        let port = serve_in_turn(vec![answer("404 Not Found", "", ""), answer("200 OK", "", "x")]);
        assert!(BaseClient::new()
            .get_text(&format!("http://127.0.0.1:{port}/x"))
            .is_err());
    }

    #[test]
    fn ncbi_is_paced_to_its_published_limit() {
        let without_key = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=gene";
        let with_key = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=gene&api_key=k";
        // 3 a second without a key, 10 with one.
        assert!(min_gap(without_key).unwrap() >= Duration::from_millis(334));
        assert!(min_gap(with_key).unwrap() >= Duration::from_millis(100));
        assert!(min_gap(with_key).unwrap() < min_gap(without_key).unwrap());
        assert!(min_gap("https://rest.ensembl.org/lookup/id/x").is_none());

        let started = Instant::now();
        for _ in 0..3 {
            pace(without_key);
        }
        assert!(started.elapsed() >= Duration::from_millis(600), "{:?}", started.elapsed());
    }
}

#[cfg(test)]
mod redirect_rule_tests {
    use super::with_checked_redirects;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// A local server that answers one request with `response`, and keeps what
    /// it was sent.
    fn serve_once(response: String) -> (u16, Arc<AtomicBool>, Arc<Mutex<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(AtomicBool::new(false));
        let received = Arc::new(Mutex::new(String::new()));
        let (flag, kept) = (asked.clone(), received.clone());
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                flag.store(true, Ordering::SeqCst);
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                *kept.lock().unwrap() = String::from_utf8_lossy(&buffer[..read]).to_string();
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (port, asked, received)
    }

    fn ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_status_that_is_not_a_redirect_is_not_followed_even_with_a_location() {
        for status in ["300 Multiple Choices", "304 Not Modified"] {
            let (second, second_asked, _) = serve_once(ok("elsewhere"));
            let (first, _, _) = serve_once(format!(
                "HTTP/1.1 {status}\r\nLocation: http://127.0.0.1:{second}/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ));
            let agent = with_checked_redirects(ureq::AgentBuilder::new(), |_| Ok(()));
            let response = agent.get(&format!("http://127.0.0.1:{first}/start")).call().unwrap();
            assert_eq!(format!("{}", response.status()), &status[..3]);
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(!second_asked.load(Ordering::SeqCst), "{status} was followed");
        }
    }

    #[test]
    fn a_host_header_and_credentials_do_not_follow_a_redirect_to_another_host() {
        let (second, _, received) = serve_once(ok("moved"));
        let (first, _, _) = serve_once(format!(
            "HTTP/1.1 302 Found\r\nLocation: http://localhost:{second}/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ));
        let agent = with_checked_redirects(ureq::AgentBuilder::new(), |_| Ok(()));
        agent
            .get(&format!("http://127.0.0.1:{first}/start"))
            .set("Host", "internal.example")
            .set("Authorization", "Bearer secret")
            .set("Accept", "text/plain")
            .call()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let sent = received.lock().unwrap().to_ascii_lowercase();
        assert!(sent.contains("accept: text/plain"), "{sent}");
        assert!(!sent.contains("internal.example"), "{sent}");
        assert!(!sent.contains("secret"), "{sent}");
    }
}

#[cfg(test)]
mod credential_tests {
    use super::{keeps_credentials, percent_encode};

    #[test]
    fn credentials_stay_with_the_same_host_and_never_drop_to_plain_http() {
        assert!(keeps_credentials("https://api.example/a", "https://API.example/b"));
        assert!(keeps_credentials("http://api.example/a", "https://api.example/b"));
        assert!(keeps_credentials("http://api.example/a", "http://api.example/b"));
        assert!(!keeps_credentials("https://api.example/a", "http://api.example/b"));
        assert!(!keeps_credentials("https://api.example/a", "https://other.example/b"));
        assert!(!keeps_credentials("https://api.example/a", "https://api.example:8443/b"));
    }

    #[test]
    fn a_value_is_escaped_whole() {
        assert_eq!(percent_encode("a b&c=d#e%f+g/h?i"), "a%20b%26c%3Dd%23e%25f%2Bg%2Fh%3Fi");
        assert_eq!(percent_encode("TP53-x_y.z~"), "TP53-x_y.z~");
        assert_eq!(percent_encode("é"), "%C3%A9");
    }
}

#[cfg(test)]
mod redirect_chain_tests {
    use super::with_checked_redirects;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    /// A local server that answers each connection in turn and keeps what each sent.
    fn serve_in_turn(responses: Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let kept = received.clone();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                kept.lock().unwrap().push(String::from_utf8_lossy(&buffer[..read]).to_string());
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (port, received)
    }

    fn redirect(to: &str) -> String {
        format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    }

    #[test]
    fn credentials_dropped_on_one_hop_are_not_sent_on_a_later_one() {
        // first host -> other host -> the other host again. The second hop
        // stays on one host, which must not bring the credentials back.
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string();
        let (other, received) = serve_in_turn(vec![redirect("/second"), ok]);
        let (first, _) = serve_in_turn(vec![redirect(&format!("http://localhost:{other}/first"))]);
        let agent = with_checked_redirects(ureq::AgentBuilder::new(), |_| Ok(()));
        agent
            .get(&format!("http://127.0.0.1:{first}/start"))
            .set("Authorization", "Bearer secret")
            .set("X-Api-Key", "secret-key")
            .call()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let received = received.lock().unwrap();
        assert_eq!(received.len(), 2, "{received:?}");
        for request in received.iter() {
            assert!(!request.to_ascii_lowercase().contains("secret"), "{request}");
        }
    }
}
