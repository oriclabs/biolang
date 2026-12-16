use crate::error::{ApiError, Result};

/// Shared HTTP client with timeout and user-agent. API keys are read by
/// [`api_key_variable`] and put in the request by its caller.
pub struct BaseClient {
    #[cfg(not(target_arch = "wasm32"))]
    agent: crate::net::Agent,
    #[cfg(target_arch = "wasm32")]
    timeout: std::time::Duration,
}

/// Asked before every request; an `Err` stops it. Set once by the program
/// embedding this crate, which is where any policy about hosts lives.
static REQUEST_GUARD: std::sync::OnceLock<fn(&str) -> std::result::Result<(), String>> =
    std::sync::OnceLock::new();

/// Install the function asked before every request. The first call wins.
pub fn set_request_guard(guard: fn(&str) -> std::result::Result<(), String>) {
    let _ = REQUEST_GUARD.set(guard);
}

pub(crate) fn permit(url: &str) -> Result<()> {
    match REQUEST_GUARD.get() {
        Some(guard) => guard(url).map_err(ApiError::Denied),
        None => Ok(()),
    }
}

/// The gap a service asks clients to leave between requests, where it
/// publishes one.
/// - NCBI E-utilities: 3 req/s without an API key, 10 req/s with one.
/// - Ensembl REST: 15 req/s.
/// - KEGG REST: ~3 req/s.
/// - UniProt REST: ~10 req/s gentle pacing.
/// - NCBI BLAST: one request every 10 seconds.
pub(crate) fn min_gap(url: &str) -> Option<std::time::Duration> {
    let host = authority(url);
    if host.eq_ignore_ascii_case("eutils.ncbi.nlm.nih.gov") {
        let millis = if url.contains("api_key=") { 105 } else { 340 };
        return Some(std::time::Duration::from_millis(millis));
    }
    if host.eq_ignore_ascii_case("rest.ensembl.org")
        || host.eq_ignore_ascii_case("grch37.rest.ensembl.org")
    {
        return Some(std::time::Duration::from_millis(70));
    }
    if host.eq_ignore_ascii_case("rest.kegg.jp") {
        return Some(std::time::Duration::from_millis(340));
    }
    if host.eq_ignore_ascii_case("rest.uniprot.org") {
        return Some(std::time::Duration::from_millis(105));
    }
    // NCBI BLAST URL API: no more than one request every 10 seconds.
    if is_blast(url) {
        return Some(std::time::Duration::from_secs(10));
    }
    None
}

pub(crate) fn is_blast(url: &str) -> bool {
    authority(url).eq_ignore_ascii_case("blast.ncbi.nlm.nih.gov")
}

/// The value of query parameter `name` in `url` (names compared without
/// case, the value as sent), or `None`.
fn query_value<'a>(url: &'a str, name: &str) -> Option<&'a str> {
    let query = url.split_once('?')?.1;
    let query = query.split('#').next().unwrap_or(query);
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
}

/// NCBI BLAST asks that a search's status be checked no more than once a
/// minute per RID. A status check is `CMD=Get&FORMAT_OBJECT=SearchInfo&RID=...`;
/// for one, the slot name and gap to keep besides the host's 10 seconds.
pub(crate) fn blast_status_gap(url: &str) -> Option<(String, std::time::Duration)> {
    if !is_blast(url) {
        return None;
    }
    let is_get = query_value(url, "CMD").is_some_and(|v| v.eq_ignore_ascii_case("Get"));
    let is_status =
        query_value(url, "FORMAT_OBJECT").is_some_and(|v| v.eq_ignore_ascii_case("SearchInfo"));
    let rid = query_value(url, "RID").filter(|rid| !rid.is_empty())?;
    (is_get && is_status).then(|| {
        (
            format!("blast.ncbi.nlm.nih.gov RID {rid}"),
            std::time::Duration::from_secs(60),
        )
    })
}

/// When the next request to each paced host may start. Shared by every client
/// in the process: services count requests per IP address, not per client.
#[cfg(not(target_arch = "wasm32"))]
static NEXT_SLOT: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> =
    std::sync::Mutex::new(None);

/// Wait, if needed, so requests to a paced host keep the gap it asks for,
/// or honor an earlier `X-RateLimit-Reset` backoff recorded for that host.
/// When a request needing the slots `keys` may start: once every one of them
/// is free. Each slot with a gap is then taken until start + gap.
#[cfg(not(target_arch = "wasm32"))]
fn reserve(
    slots: &mut std::collections::HashMap<String, std::time::Instant>,
    keys: Vec<(String, Option<std::time::Duration>)>,
    now: std::time::Instant,
) -> std::time::Instant {
    let start = keys
        .iter()
        .filter_map(|(key, _)| slots.get(key).copied())
        .filter(|slot| *slot > now)
        .max()
        .unwrap_or(now);
    for (key, gap) in keys {
        if let Some(gap) = gap {
            slots.insert(key, start + gap);
        }
    }
    start
}

/// A BLAST status check also keeps its RID's one-minute gap.
#[cfg(not(target_arch = "wasm32"))]
fn pace(url: &str) {
    let host = authority(url).to_ascii_lowercase();
    let mut keys = vec![(host, min_gap(url))];
    if let Some((rid, gap)) = blast_status_gap(url) {
        keys.push((rid, Some(gap)));
    }
    let wait = {
        let mut slots = NEXT_SLOT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let slots = slots.get_or_insert_with(std::collections::HashMap::new);
        let now = std::time::Instant::now();
        reserve(slots, keys, now).saturating_duration_since(now)
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

/// Push back the next slot for `url`'s host when a response reports zero
/// remaining quota via `X-RateLimit-Remaining: 0` + `X-RateLimit-Reset`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn record_rate_limit_hint(url: &str, remaining: Option<&str>, reset: Option<&str>) {
    let Some(rem) = remaining.and_then(|v| v.trim().parse::<u64>().ok()) else {
        return;
    };
    if rem > 0 {
        return;
    }
    let wait_secs = reset
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|val| {
            // Ensembl sends relative seconds (e.g. "1"); GitHub sends Unix epoch seconds.
            if val > 1_000_000_000 {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                val.saturating_sub(now)
            } else {
                val
            }
        })
        .unwrap_or(1)
        .clamp(1, 10);
    let host = authority(url).to_ascii_lowercase();
    let mut slots = NEXT_SLOT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let slots = slots.get_or_insert_with(std::collections::HashMap::new);
    let target = std::time::Instant::now() + std::time::Duration::from_secs(wait_secs);
    slots
        .entry(host)
        .and_modify(|slot| {
            if target > *slot {
                *slot = target;
            }
        })
        .or_insert(target);
}

#[cfg(not(target_arch = "wasm32"))]
fn note_response_rate_limit(url: &str, response: &ureq::Response) {
    record_rate_limit_hint(
        url,
        response.header("x-ratelimit-remaining"),
        response.header("x-ratelimit-reset"),
    );
}

/// How many times one request is sent before its failure is reported.
#[cfg(not(target_arch = "wasm32"))]
const MAX_ATTEMPTS: u64 = 3;

/// Send a request, pacing it, and send it again after a short wait when the
/// service says it is busy (429) or briefly unavailable (502, 503, 504).
#[cfg(not(target_arch = "wasm32"))]
fn send_with_retries(
    url: &str,
    mut send: impl FnMut() -> std::result::Result<ureq::Response, ureq::Error>,
) -> std::result::Result<ureq::Response, ureq::Error> {
    let mut attempt = 1;
    loop {
        pace(url);
        match send() {
            Err(ureq::Error::Status(code, response)) => {
                // A refusal can carry the reset time too, and the next request
                // to this host, from any thread, must wait for it.
                note_response_rate_limit(url, &response);
                if attempt >= MAX_ATTEMPTS || !matches!(code, 429 | 502 | 503 | 504) {
                    return Err(ureq::Error::Status(code, response));
                }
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
            Ok(resp) => {
                note_response_rate_limit(url, &resp);
                return Ok(resp);
            }
            other => return other,
        }
    }
}

/// How many redirects one request may follow.
#[cfg(not(target_arch = "wasm32"))]
const MAX_REDIRECTS: usize = 5;

/// Follows redirects one at a time, asking `permit` about each address first.
///
/// ureq follows redirects below anything a caller can see, so a check made on
/// the address a script gave says nothing about where the request ends up: an
/// allowed host answers 302 and the request goes on to one that is not. With
/// this in place the agent follows nothing by itself.
#[cfg(not(target_arch = "wasm32"))]
struct CheckedRedirects {
    permit: std::sync::Arc<dyn Fn(&str) -> std::result::Result<(), String> + Send + Sync>,
    follow: crate::net::Agent,
}

#[cfg(not(target_arch = "wasm32"))]
fn refused(why: String) -> ureq::Error {
    ureq::Error::from(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        why,
    ))
}

#[cfg(not(target_arch = "wasm32"))]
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
            .filter_map(|name| {
                request
                    .header(&name)
                    .map(|value| (name.clone(), value.to_string()))
            })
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
        Err(refused(format!(
            "more than {MAX_REDIRECTS} redirects from {}",
            redact_keys(&url)
        )))
    }
}

/// Whether a header carries a credential.
pub(crate) fn is_credential(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "authorization" | "proxy-authorization" | "cookie"
    ) || name.contains("api-key")
        || name.contains("apikey")
        || name.contains("token")
}

/// Whether a request's credentials may go with it to a redirect target: only
/// to the same host and port, and never from https down to plain http, where
/// anyone on the path could read them.
pub(crate) fn keeps_credentials(from: &str, to: &str) -> bool {
    let scheme = |url: &str| {
        url.split_once("://")
            .map_or("", |(scheme, _)| scheme)
            .to_ascii_lowercase()
    };
    let downgrade = scheme(from) == "https" && scheme(to) != "https";
    authority(from).eq_ignore_ascii_case(authority(to)) && !downgrade
}

/// Build an agent that asks `permit` about every address it is redirected to
/// before going there, and stops with an error when the answer is no.
///
/// `configure` sets up each underlying agent (timeout, user agent); the proxy
/// and certificates come from [`crate::net`]. `timeout` must be the one
/// `configure` sets: each redirect is followed by a second agent, which would
/// otherwise not know it.
#[cfg(not(target_arch = "wasm32"))]
pub fn with_checked_redirects(
    configure: impl Fn(ureq::AgentBuilder) -> ureq::AgentBuilder,
    timeout: std::time::Duration,
    permit: impl Fn(&str) -> std::result::Result<(), String> + Send + Sync + 'static,
) -> crate::net::Agent {
    let permit: std::sync::Arc<dyn Fn(&str) -> std::result::Result<(), String> + Send + Sync> =
        std::sync::Arc::new(permit);
    let follow = crate::net::agent(|builder| {
        builder
            .timeout(timeout)
            .user_agent("biolang/0.1")
            .redirects(0)
    });
    crate::net::agent(|builder| {
        configure(builder)
            .redirects(0)
            .middleware(CheckedRedirects {
                permit: permit.clone(),
                follow: follow.clone(),
            })
    })
}

/// The `host[:port]` part of an address, without any user name.
pub(crate) fn authority(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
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
#[cfg(not(target_arch = "wasm32"))]
const MAX_BODY_BYTES: u64 = 512 * 1024 * 1024;

/// A service's own explanation in a JSON answer, if it gave one: GraphQL
/// `errors[].message`, or an `error` / `ERROR` / `message` / `detail` field
/// at the top level or one level down (NCBI puts its ERROR inside
/// `esearchresult`).
pub(crate) fn service_message(json: &serde_json::Value) -> Option<String> {
    fn text(value: &serde_json::Value) -> Option<String> {
        match value {
            serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            serde_json::Value::Object(map) => map.get("message").and_then(text),
            serde_json::Value::Array(items) => {
                let all: Vec<String> = items.iter().filter_map(text).collect();
                (!all.is_empty()).then(|| all.join("; "))
            }
            _ => None,
        }
    }
    fn own(map: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
        ["errors", "error", "ERROR", "message", "detail"]
            .iter()
            .find_map(|key| map.get(*key).and_then(text))
    }
    let map = json.as_object()?;
    own(map)
        .or_else(|| map.values().filter_map(|v| v.as_object()).find_map(own))
        .map(|said| said.chars().take(300).collect())
}

/// The value of a key variable such as NCBI_API_KEY, when it is set and not empty.
pub fn api_key_variable(name: &str) -> Option<String> {
    crate::variable::variable(name).filter(|value| !value.is_empty())
}

/// [`require`] for programs outside this crate, such as the `apis` package's
/// `api_check` builtin: the same error, worded the same way.
pub fn require_fields(
    json: &serde_json::Value,
    service: &str,
    what: &str,
    paths: &[&str],
) -> Result<()> {
    require(json, service, what, paths)
}

/// Fail loudly when an answer lacks the fields a client reads, instead of
/// letting them become empty values. Paths are dotted (`esearchresult.idlist`);
/// a null counts as missing, an empty list does not.
pub(crate) fn require(
    json: &serde_json::Value,
    service: &str,
    what: &str,
    paths: &[&str],
) -> Result<()> {
    let missing: Vec<String> = paths
        .iter()
        .filter(|path| {
            path.split('.')
                .try_fold(json, |at, key| at.get(key))
                .is_none_or(|v| v.is_null())
        })
        .map(|path| path.to_string())
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(ApiError::Format {
        service: service.to_string(),
        what: what.to_string(),
        missing,
        said: service_message(json),
    })
}

/// Whether an error means the service could not be reached, as opposed to
/// a service that answered (not found, refused, a bad request).
fn is_unreachable(error: &ApiError) -> bool {
    match error {
        ApiError::Network(_) | ApiError::RateLimit { .. } => true,
        ApiError::Http { status, .. } => *status >= 500,
        _ => false,
    }
}

/// An answer that came from the cache because its service could not be
/// reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleUse {
    /// The service's host (and port, if not the default).
    pub service: String,
    /// The request, with API keys hidden.
    pub url: String,
    /// How long ago the answer was stored, in seconds.
    pub age_secs: u64,
    /// Why the service could not be reached.
    pub reason: String,
}

impl StaleUse {
    /// A one-line warning: what failed and how old the answer used is.
    pub fn warning(&self) -> String {
        format!(
            "{} could not be reached ({}); using its answer cached {} ago",
            self.service,
            self.reason,
            describe_age(self.age_secs)
        )
    }
}

static STALE_PENDING: std::sync::Mutex<Vec<StaleUse>> = std::sync::Mutex::new(Vec::new());
static STALE_ALL: std::sync::Mutex<Vec<StaleUse>> = std::sync::Mutex::new(Vec::new());

fn record_stale_use(stale: StaleUse) {
    if let Ok(mut all) = STALE_ALL.lock() {
        all.push(stale.clone());
    }
    if let Ok(mut pending) = STALE_PENDING.lock() {
        pending.push(stale);
    }
}

/// Answers served from the cache during an outage since the last call, for
/// a warning where they are used.
pub fn take_stale_uses() -> Vec<StaleUse> {
    STALE_PENDING
        .lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default()
}

/// Every answer served from the cache during an outage in this process,
/// for a closing summary or an audit log.
pub fn stale_uses_so_far() -> Vec<StaleUse> {
    STALE_ALL.lock().map(|all| all.clone()).unwrap_or_default()
}

/// An age in the largest whole unit: "3 days", "5 hours", "1 minute".
pub fn describe_age(secs: u64) -> String {
    let (n, unit) = match secs {
        0..=59 => return "less than a minute".to_string(),
        60..=3599 => (secs / 60, "minute"),
        3600..=86_399 => (secs / 3600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// What a text answer should look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// Any text that is not a web page.
    Any,
    /// FASTA: the first non-blank character is `>`.
    Fasta,
}

/// What to do with a text answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TextVerdict {
    /// Data: return it and cache it.
    Keep,
    /// Return it, but do not cache it (an empty answer).
    DontCache,
    /// Not data: an error saying what came back.
    Reject(String),
}

/// Whether a 200 answer is data. Services and the proxies in front of them
/// answer 200 with maintenance and login pages, sometimes labelled as
/// text/plain, so the start of the body is checked as well as its label.
pub(crate) fn judge_text(body: &str, content_type: Option<&str>, kind: TextKind) -> TextVerdict {
    let trimmed = body.trim_start();
    if trimmed.trim_end().is_empty() {
        return TextVerdict::DontCache;
    }
    let head: String = trimmed
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    let labelled_html = content_type
        .map(|t| t.trim().to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false);
    let first_line = trimmed.lines().next().unwrap_or("").trim();
    let shown: String = first_line.chars().take(120).collect();
    if labelled_html || head.starts_with("<!doctype html") || head.starts_with("<html") {
        return TextVerdict::Reject(format!(
            "the service answered with a web page instead of data (often a maintenance \
             or error page), starting: {shown}"
        ));
    }
    match kind {
        TextKind::Any => TextVerdict::Keep,
        TextKind::Fasta if trimmed.starts_with('>') => TextVerdict::Keep,
        TextKind::Fasta => TextVerdict::Reject(format!(
            "expected FASTA (a line starting with '>'), but the service answered: {shown}"
        )),
    }
}

#[cfg(not(target_arch = "wasm32"))]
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

fn default_timeout() -> std::time::Duration {
    let secs = crate::variable::variable("BIOLANG_API_TIMEOUT_SECS")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&s| s > 0)
        .unwrap_or(30);
    std::time::Duration::from_secs(secs)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_agent(timeout: std::time::Duration) -> crate::net::Agent {
    with_checked_redirects(
        |builder| builder.timeout(timeout).user_agent("bio-apis/0.1"),
        timeout,
        |url| match REQUEST_GUARD.get() {
            Some(guard) => guard(url),
            None => Ok(()),
        },
    )
}

/// Process-wide shared HTTP agent pool reused by all default `BaseClient`
/// instances so TLS sessions and keep-alive connections are shared across
/// NCBI, Ensembl, UniProt, KEGG, etc.
#[cfg(not(target_arch = "wasm32"))]
fn shared_agent() -> crate::net::Agent {
    static AGENT: std::sync::OnceLock<crate::net::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| build_agent(default_timeout())).clone()
}

impl BaseClient {
    /// Create a new client backed by the shared HTTP connection pool.
    pub fn new() -> Self {
        BaseClient {
            #[cfg(not(target_arch = "wasm32"))]
            agent: shared_agent(),
            #[cfg(target_arch = "wasm32")]
            timeout: default_timeout(),
        }
    }

    /// Create a client with a custom per-request timeout (e.g. for slow
    /// BioMart or bulk VEP queries).
    pub fn with_timeout(timeout: std::time::Duration) -> Self {
        BaseClient {
            #[cfg(not(target_arch = "wasm32"))]
            agent: build_agent(timeout),
            #[cfg(target_arch = "wasm32")]
            timeout,
        }
    }

    /// HTTP GET returning the response body as a string (disk-cached when enabled).
    pub fn get_text(&self, url: &str) -> Result<String> {
        self.get_text_with_headers(url, &[])
    }

    /// HTTP GET returning parsed JSON.
    pub fn get_json(&self, url: &str) -> Result<serde_json::Value> {
        self.get_json_with_headers(url, &[])
    }

    /// HTTP GET with custom headers, returning parsed JSON.
    ///
    /// Only a body that parses is cached. A service that answers 200 with a
    /// maintenance page or a cut-off body would otherwise have that answer
    /// served from the cache for a day; a cached body that does not parse is
    /// dropped and fetched again.
    pub fn get_json_with_headers(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value> {
        permit(url)?;
        if let Some(cached) = crate::cache::get(url, headers) {
            if let Ok(value) = serde_json::from_str(&cached) {
                return Ok(value);
            }
            crate::cache::forget(url, headers);
        }
        let (text, content_type) = match self.fetch_typed(url, headers) {
            Ok(fetched) => fetched,
            Err(error) => {
                return self.fall_back(url, headers, error, |body| serde_json::from_str(body).ok())
            }
        };
        let value = serde_json::from_str(&text).map_err(|e| {
            // Say so plainly when the answer was a web page, not broken JSON.
            let source = match judge_text(&text, content_type.as_deref(), TextKind::Any) {
                TextVerdict::Reject(what) => what,
                _ => e.to_string(),
            };
            ApiError::Parse {
                context: redact_keys(url),
                source,
            }
        })?;
        crate::cache::put(url, headers, &text);
        Ok(value)
    }

    /// HTTP GET with custom headers, returning raw text (disk-cached when enabled
    /// and no credential headers are present).
    pub fn get_text_with_headers(&self, url: &str, headers: &[(&str, &str)]) -> Result<String> {
        self.get_text_as(url, headers, TextKind::Any)
    }

    /// HTTP GET of text of the given kind. A web page, or text that is not
    /// of the expected kind, is an error and is never cached; an empty answer
    /// ("no results" from some services) is returned but not cached. A cached
    /// body that fails the same checks is dropped and fetched again.
    pub fn get_text_as(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        kind: TextKind,
    ) -> Result<String> {
        permit(url)?;
        if let Some(cached) = crate::cache::get(url, headers) {
            if judge_text(&cached, None, kind) == TextVerdict::Keep {
                return Ok(cached);
            }
            crate::cache::forget(url, headers);
        }
        let (body, content_type) = match self.fetch_typed(url, headers) {
            Ok(fetched) => fetched,
            Err(error) => {
                return self.fall_back(url, headers, error, |body| {
                    (judge_text(body, None, kind) == TextVerdict::Keep).then(|| body.to_string())
                })
            }
        };
        match judge_text(&body, content_type.as_deref(), kind) {
            TextVerdict::Keep => crate::cache::put(url, headers, &body),
            TextVerdict::DontCache => {}
            TextVerdict::Reject(what) => {
                return Err(ApiError::Parse {
                    context: redact_keys(url),
                    source: what,
                })
            }
        }
        Ok(body)
    }

    /// When a service cannot be reached (no connection, a timeout, still busy
    /// or down after the retries), its last answer from the cache, expired or
    /// not, if it passes `usable`; the use is recorded for a warning. Any
    /// other error, such as "not found", stands.
    fn fall_back<T>(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        error: ApiError,
        usable: impl Fn(&str) -> Option<T>,
    ) -> Result<T> {
        if !is_unreachable(&error) {
            return Err(error);
        }
        let Some(stale) = crate::cache::get_stale(url, headers) else {
            return Err(error);
        };
        let Some(value) = usable(&stale.body) else {
            return Err(error);
        };
        record_stale_use(StaleUse {
            service: authority(url).to_string(),
            url: redact_keys(url),
            age_secs: stale.age_secs,
            reason: error.to_string(),
        });
        Ok(value)
    }

    /// GET from the network, without the cache: the body and its Content-Type.
    fn fetch_typed(&self, url: &str, headers: &[(&str, &str)]) -> Result<(String, Option<String>)> {
        let mut all = vec![("Accept-Encoding", "identity")];
        all.extend_from_slice(headers);
        self.send("GET", url, &all, None)
    }

    /// Sends a request, again when the service is busy: the body of the
    /// answer and its Content-Type.
    #[cfg(not(target_arch = "wasm32"))]
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<(String, Option<String>)> {
        let mut request = self.agent.request(method, url);
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let response = send_with_retries(url, || match body {
            Some(body) => request.clone().send_string(body),
            None => request.clone().call(),
        })
        .map_err(|e| map_ureq_error(e, url))?;
        let content_type = response.header("Content-Type").map(str::to_string);
        Ok((read_body(response, url)?, content_type))
    }

    #[cfg(target_arch = "wasm32")]
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<(String, Option<String>)> {
        crate::around::send(method, url, headers, body, self.timeout.as_secs())
    }

    /// HTTP POST with JSON body, returning parsed JSON.
    pub fn post_json(&self, url: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        self.post_json_inner(url, body, false)
    }

    /// HTTP POST with JSON body, for services that answer "nothing found"
    /// with an empty body (RCSB search gives 204): that is `Null`, not an
    /// error.
    pub fn post_json_allow_empty(
        &self,
        url: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        self.post_json_inner(url, body, true)
    }

    fn post_json_inner(
        &self,
        url: &str,
        body: &serde_json::Value,
        allow_empty: bool,
    ) -> Result<serde_json::Value> {
        permit(url)?;
        let (text, content_type) = self.send(
            "POST",
            url,
            &[("Content-Type", "application/json")],
            Some(&body.to_string()),
        )?;
        if allow_empty && text.trim().is_empty() {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&text).map_err(|e| {
            let source = match judge_text(&text, content_type.as_deref(), TextKind::Any) {
                TextVerdict::Reject(what) => what,
                _ => e.to_string(),
            };
            ApiError::Parse {
                context: redact_keys(url),
                source,
            }
        })
    }

    /// HTTP POST with form-encoded body, returning raw text.
    pub fn post_form(&self, url: &str, params: &[(&str, &str)]) -> Result<String> {
        permit(url)?;
        // Build form-encoded body
        let body: String = params
            .iter()
            .map(|(k, v)| format!("{}={}", urlencod(k), urlencod(v)))
            .collect::<Vec<_>>()
            .join("&");
        let headers = [("Content-Type", "application/x-www-form-urlencoded")];
        let (text, _) = self.send("POST", url, &headers, Some(&body))?;
        Ok(text)
    }
}

impl Default for BaseClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Percent-encoding for form values: a space becomes `+`.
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
#[cfg(not(target_arch = "wasm32"))]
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
        let shown = redact_keys(
            "https://eutils.ncbi.nlm.nih.gov/esearch.fcgi?db=gene&api_key=abc123SECRET&term=x",
        );
        assert!(!shown.contains("abc123SECRET"), "{shown}");
        assert!(shown.contains("api_key=***"), "{shown}");
        assert!(shown.contains("term=x"), "{shown}");
        assert_eq!(
            redact_keys("https://host/path?term=x"),
            "https://host/path?term=x"
        );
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
        let agent = with_checked_redirects(
            |builder| builder,
            std::time::Duration::from_secs(30),
            move |url| {
                if url.contains(&refused) {
                    Err("that host is not in the allowed list".to_string())
                } else {
                    Ok(())
                }
            },
        );

        let error = agent
            .get(&format!("http://127.0.0.1:{first}/start"))
            .call()
            .unwrap_err()
            .to_string();

        assert!(error.contains("redirect"), "{error}");
        assert!(error.contains("not in the allowed list"), "{error}");
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(
            !second_asked.load(Ordering::SeqCst),
            "the refused address was contacted"
        );
    }

    #[test]
    fn a_redirect_to_an_accepted_address_is_followed() {
        let (second, _) = serve_once(ok("moved here"));
        let (first, _) = serve_once(redirect(&format!("http://127.0.0.1:{second}/data")));
        let agent = with_checked_redirects(
            |builder| builder,
            std::time::Duration::from_secs(30),
            |_| Ok(()),
        );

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
        assert_eq!(
            resolve_location(from, "https://other.example/z"),
            "https://other.example/z"
        );
        assert_eq!(
            resolve_location(from, "/root/file"),
            "https://host.example/root/file"
        );
        assert_eq!(
            resolve_location(from, "sibling"),
            "https://host.example/a/b/sibling"
        );
        assert_eq!(
            resolve_location(from, "//cdn.example/x"),
            "https://cdn.example/x"
        );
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
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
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
        let port = serve_in_turn(vec![
            busy(),
            busy(),
            busy(),
            answer("200 OK", "", "too late"),
        ]);
        let error = BaseClient::new()
            .get_text(&format!("http://127.0.0.1:{port}/x"))
            .unwrap_err();
        assert!(
            matches!(error, crate::error::ApiError::RateLimit { .. }),
            "{error}"
        );
    }

    #[test]
    fn a_missing_page_is_not_asked_again() {
        let port = serve_in_turn(vec![
            answer("404 Not Found", "", ""),
            answer("200 OK", "", "x"),
        ]);
        assert!(BaseClient::new()
            .get_text(&format!("http://127.0.0.1:{port}/x"))
            .is_err());
    }

    #[test]
    fn bio_hosts_are_paced_to_their_published_limits() {
        let without_key = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=gene";
        let with_key =
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=gene&api_key=k";
        // NCBI: 3/s without a key, 10/s with one.
        assert!(min_gap(without_key).unwrap() >= Duration::from_millis(334));
        assert!(min_gap(with_key).unwrap() >= Duration::from_millis(100));
        assert!(min_gap(with_key).unwrap() < min_gap(without_key).unwrap());
        // Ensembl, KEGG, UniProt are also paced; unknown hosts are not.
        assert!(min_gap("https://rest.ensembl.org/lookup/id/x").is_some());
        assert!(min_gap("https://rest.kegg.jp/get/hsa:7157").is_some());
        assert!(min_gap("https://rest.uniprot.org/uniprotkb/P04637").is_some());
        assert!(min_gap("https://example.org/data").is_none());
        // NCBI BLAST: one request every 10 seconds.
        assert_eq!(
            min_gap("https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi"),
            Some(Duration::from_secs(10))
        );

        let started = Instant::now();
        for _ in 0..3 {
            pace(without_key);
        }
        assert!(
            started.elapsed() >= Duration::from_millis(600),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_blast_status_check_keeps_a_minute_per_rid() {
        let status = "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?CMD=Get&FORMAT_OBJECT=SearchInfo&RID=AB12CD34016";
        let (slot, gap) = super::blast_status_gap(status).unwrap();
        assert_eq!(gap, Duration::from_secs(60));
        assert!(slot.ends_with("AB12CD34016"));
        let other = super::blast_status_gap(
            "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?cmd=get&format_object=searchinfo&rid=ZZ9",
        )
        .unwrap();
        assert_ne!(slot, other.0);
        // Fetching the results, a submission and other hosts keep only the host's gap.
        for url in [
            "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?CMD=Get&FORMAT_TYPE=Text&RID=AB12CD34016",
            "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi",
            "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?CMD=Get&FORMAT_OBJECT=SearchInfo",
            "https://example.org/x?CMD=Get&FORMAT_OBJECT=SearchInfo&RID=AB12CD34016",
        ] {
            assert!(super::blast_status_gap(url).is_none(), "{url}");
        }
    }

    #[test]
    fn a_request_starts_when_every_slot_it_needs_is_free() {
        let mut slots = std::collections::HashMap::new();
        let now = Instant::now();
        let ten = Some(Duration::from_secs(10));
        let minute = Some(Duration::from_secs(60));
        let check = || {
            vec![
                ("blast".to_string(), ten),
                ("blast RID A".to_string(), minute),
            ]
        };
        // The first status check goes at once and takes both slots.
        assert_eq!(super::reserve(&mut slots, check(), now), now);
        // A submission waits only for the host's 10 seconds...
        let submit = super::reserve(&mut slots, vec![("blast".to_string(), ten)], now);
        assert_eq!(submit, now + Duration::from_secs(10));
        // ...and the next check of RID A for its minute.
        let again = super::reserve(&mut slots, check(), now);
        assert_eq!(again, now + Duration::from_secs(60));
        assert_eq!(slots["blast"], now + Duration::from_secs(70));
        // A host without a gap waits for a reset hint but takes no slot.
        slots.insert("hinted".to_string(), now + Duration::from_secs(5));
        let hinted = super::reserve(&mut slots, vec![("hinted".to_string(), None)], now);
        assert_eq!(hinted, now + Duration::from_secs(5));
        assert_eq!(slots["hinted"], now + Duration::from_secs(5));
    }

    #[test]
    fn ratelimit_reset_header_delays_next_request_to_that_host() {
        let url = "https://ratelimit-test.invalid/endpoint";
        super::record_rate_limit_hint(url, Some("0"), Some("1"));
        let started = Instant::now();
        pace(url);
        assert!(
            started.elapsed() >= Duration::from_millis(800),
            "{:?}",
            started.elapsed()
        );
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
            let agent = with_checked_redirects(
                |builder| builder,
                std::time::Duration::from_secs(30),
                |_| Ok(()),
            );
            let response = agent
                .get(&format!("http://127.0.0.1:{first}/start"))
                .call()
                .unwrap();
            assert_eq!(format!("{}", response.status()), &status[..3]);
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(
                !second_asked.load(Ordering::SeqCst),
                "{status} was followed"
            );
        }
    }

    #[test]
    fn a_host_header_and_credentials_do_not_follow_a_redirect_to_another_host() {
        let (second, _, received) = serve_once(ok("moved"));
        let (first, _, _) = serve_once(format!(
            "HTTP/1.1 302 Found\r\nLocation: http://localhost:{second}/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ));
        let agent = with_checked_redirects(
            |builder| builder,
            std::time::Duration::from_secs(30),
            |_| Ok(()),
        );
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
    use super::keeps_credentials;

    #[test]
    fn credentials_stay_with_the_same_host_and_never_drop_to_plain_http() {
        assert!(keeps_credentials(
            "https://api.example/a",
            "https://API.example/b"
        ));
        assert!(keeps_credentials(
            "http://api.example/a",
            "https://api.example/b"
        ));
        assert!(keeps_credentials(
            "http://api.example/a",
            "http://api.example/b"
        ));
        assert!(!keeps_credentials(
            "https://api.example/a",
            "http://api.example/b"
        ));
        assert!(!keeps_credentials(
            "https://api.example/a",
            "https://other.example/b"
        ));
        assert!(!keeps_credentials(
            "https://api.example/a",
            "https://api.example:8443/b"
        ));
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
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                kept.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buffer[..read]).to_string());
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
        let agent = with_checked_redirects(
            |builder| builder,
            std::time::Duration::from_secs(30),
            |_| Ok(()),
        );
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
            assert!(
                !request.to_ascii_lowercase().contains("secret"),
                "{request}"
            );
        }
    }
}

#[cfg(test)]
mod field_check_tests {
    use super::{require, service_message};
    use serde_json::json;

    #[test]
    fn present_fields_pass_and_empty_lists_count_as_present() {
        let answer = json!({"esearchresult": {"idlist": [], "count": "0"}});
        assert!(require(&answer, "NCBI", "search results", &["esearchresult.idlist"]).is_ok());
    }

    #[test]
    fn missing_fields_are_named_with_a_hint_about_format_changes() {
        let answer = json!({"result": {"renamed": 1}});
        let error = require(
            &answer,
            "UniProt",
            "an entry",
            &["primaryAccession", "result.uids"],
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("UniProt"), "{error}");
        assert!(error.contains("primaryAccession"), "{error}");
        assert!(error.contains("result.uids"), "{error}");
        assert!(error.contains("changed"), "{error}");
        // A null counts as missing.
        assert!(require(&json!({"id": null}), "Ensembl", "a gene", &["id"]).is_err());
    }

    #[test]
    fn a_service_that_explains_itself_is_quoted() {
        let graphql =
            json!({"errors": [{"message": "Variant not found"}], "data": {"variant": null}});
        assert_eq!(
            service_message(&graphql).as_deref(),
            Some("Variant not found")
        );
        let error = require(&graphql, "gnomAD", "a variant", &["data.variant"])
            .unwrap_err()
            .to_string();
        assert!(error.contains("Variant not found"), "{error}");
        assert!(!error.contains("changed"), "{error}");
        assert_eq!(
            service_message(&json!({"error": "Invalid uid"})).as_deref(),
            Some("Invalid uid")
        );
        assert_eq!(
            service_message(&json!({"error": {"message": "quota exceeded"}})).as_deref(),
            Some("quota exceeded")
        );
        assert_eq!(service_message(&json!({"id": "ENSG1"})), None);
    }
}

#[cfg(test)]
mod review_fix_tests {
    use super::BaseClient;
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    /// A local server that answers each connection in turn, waiting `delay`
    /// before each answer.
    fn serve(responses: Vec<(Duration, String)>) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (delay, response) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                read_request(&mut stream);
                std::thread::sleep(delay);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        port
    }

    /// Reads one whole request, its body included. Closing a connection with
    /// part of a POST body unread makes Windows reset it, and the client then
    /// sees a network error rather than the answer.
    fn read_request(stream: &mut std::net::TcpStream) {
        let mut request = Vec::new();
        let mut buffer = [0u8; 2048];
        loop {
            if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    return;
                }
            }
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => return,
                Ok(read) => request.extend_from_slice(&buffer[..read]),
            }
        }
    }

    fn answer(status: &str, extra: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_client_timeout_holds_after_a_redirect() {
        let slow = serve(vec![(Duration::from_secs(4), answer("200 OK", "", "late"))]);
        let first = serve(vec![(
            Duration::ZERO,
            answer(
                "302 Found",
                &format!("Location: http://127.0.0.1:{slow}/data\r\n"),
                "",
            ),
        )]);
        let started = Instant::now();
        let result = BaseClient::with_timeout(Duration::from_secs(1))
            .get_text(&format!("http://127.0.0.1:{first}/start"));
        assert!(
            result.is_err(),
            "the redirected request outlived a 1 s timeout: {result:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_busy_answer_with_a_reset_time_holds_back_the_host() {
        // No Retry-After, so the retry waits 0.7 s; the reset asks for 2 s,
        // which the next request to the host must honour.
        let port = serve(vec![
            (
                Duration::ZERO,
                answer(
                    "429 Too Many Requests",
                    "X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 2\r\n",
                    "",
                ),
            ),
            (Duration::ZERO, answer("200 OK", "", "the data")),
        ]);
        let started = Instant::now();
        let body = BaseClient::new()
            .get_text(&format!("http://127.0.0.1:{port}/x"))
            .unwrap();
        assert_eq!(body, "the data");
        assert!(
            started.elapsed() >= Duration::from_millis(1800),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_page_that_is_not_json_is_not_cached_for_json_callers() {
        let dir = std::env::temp_dir().join(format!("bl_apis_json_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::cache::use_dir_in_this_thread(Some(dir.clone()));
        let port = serve(vec![
            (
                Duration::ZERO,
                answer("200 OK", "", "<html>down for maintenance</html>"),
            ),
            (
                Duration::ZERO,
                answer("200 OK", "", r#"{"id":"ENSG00000141510"}"#),
            ),
        ]);
        let url = format!("http://127.0.0.1:{port}/lookup");
        let client = BaseClient::new();
        assert!(client.get_json(&url).is_err());
        let second = client.get_json(&url);
        crate::cache::use_dir_in_this_thread(None);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(second.unwrap()["id"], "ENSG00000141510");
    }

    /// A web page served with 200 where data was expected: a maintenance or
    /// login page, often mislabelled as text/plain by a proxy.
    #[test]
    fn web_pages_are_never_data() {
        use super::{judge_text, TextKind, TextVerdict};
        let page = "\n  <!DOCTYPE html><html><body>Down for maintenance</body></html>";
        assert!(matches!(
            judge_text(page, Some("text/plain"), TextKind::Any),
            TextVerdict::Reject(_)
        ));
        assert!(matches!(
            judge_text(
                "ID\tname\n",
                Some("text/html; charset=utf-8"),
                TextKind::Any
            ),
            TextVerdict::Reject(_)
        ));
        assert!(matches!(
            judge_text("<HTML><p>x</p>", None, TextKind::Any),
            TextVerdict::Reject(_)
        ));
        assert_eq!(
            judge_text("hsa:7157\tTP53\n", Some("text/plain"), TextKind::Any),
            TextVerdict::Keep
        );
        // FASTA must look like FASTA; an error line in its place is refused.
        assert_eq!(
            judge_text(">sp|P04637|P53_HUMAN\nMEEP\n", None, TextKind::Fasta),
            TextVerdict::Keep
        );
        let TextVerdict::Reject(what) = judge_text(
            "Error: ID list is empty!\n",
            Some("text/plain"),
            TextKind::Fasta,
        ) else {
            panic!("an error line is not FASTA")
        };
        assert!(what.contains("Error: ID list is empty!"), "{what}");
        // "No results" can be an empty 200: an answer, but not one to keep.
        assert_eq!(
            judge_text("  \n", None, TextKind::Fasta),
            TextVerdict::DontCache
        );
    }

    #[test]
    fn an_empty_answer_to_a_search_post_is_nothing_found() {
        let port = serve(vec![
            (Duration::ZERO, answer("204 No Content", "", "")),
            (Duration::ZERO, answer("204 No Content", "", "")),
        ]);
        let url = format!("http://127.0.0.1:{port}/query");
        let client = BaseClient::new();
        let body = serde_json::json!({"query": "nothing"});
        assert_eq!(
            client.post_json_allow_empty(&url, &body).unwrap(),
            serde_json::Value::Null
        );
        assert!(client.post_json(&url, &body).is_err());
    }

    #[test]
    fn a_maintenance_page_is_an_error_and_is_not_cached_for_text_callers() {
        let dir = std::env::temp_dir().join(format!("bl_apis_text_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::cache::use_dir_in_this_thread(Some(dir.clone()));
        let port = serve(vec![
            (
                Duration::ZERO,
                answer(
                    "200 OK",
                    "Content-Type: text/plain\r\n",
                    "<!doctype html><title>Maintenance</title>",
                ),
            ),
            (Duration::ZERO, answer("200 OK", "", "")),
            (Duration::ZERO, answer("200 OK", "", "hsa:7157\tTP53")),
        ]);
        let url = format!("http://127.0.0.1:{port}/find/hsa/tp53?api_key=SECRET");
        let client = BaseClient::new();
        let error = client.get_text(&url).unwrap_err().to_string();
        // An empty answer comes back as empty and is not kept either.
        let empty = client.get_text(&url);
        let third = client.get_text(&url);
        crate::cache::use_dir_in_this_thread(None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(error.contains("web page"), "{error}");
        assert!(!error.contains("SECRET"), "{error}");
        assert_eq!(empty.unwrap(), "");
        assert_eq!(third.unwrap(), "hsa:7157\tTP53");
    }
}

#[cfg(test)]
mod stale_fallback_tests {
    use super::{stale_uses_so_far, take_stale_uses, BaseClient};
    use std::io::{Read, Write};

    fn serve(responses: Vec<String>) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        port
    }

    fn answer(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nRetry-After: 0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    /// A cache directory holding one expired answer for `url`.
    fn expired_cache(name: &str, url: &str, body: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bl_apis_stale_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = crate::cache::cache_key(url, &[]);
        std::fs::write(dir.join(format!("{key}.cache")), format!("1\n{body}")).unwrap();
        crate::cache::use_dir_in_this_thread(Some(dir.clone()));
        dir
    }

    fn finish(dir: std::path::PathBuf) {
        crate::cache::use_dir_in_this_thread(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// This test's uses, from the whole record: tests run in parallel, and
    /// draining the pending list could take another test's entry.
    fn uses_for(url: &str) -> Vec<super::StaleUse> {
        stale_uses_so_far()
            .into_iter()
            .filter(|u| u.url == url)
            .collect()
    }

    #[test]
    fn pending_uses_are_handed_out_once() {
        super::record_stale_use(super::StaleUse {
            service: "drain.example".into(),
            url: "https://drain.example/once".into(),
            age_secs: 1,
            reason: "test".into(),
        });
        let mine = |uses: Vec<super::StaleUse>| {
            uses.into_iter()
                .filter(|u| u.url == "https://drain.example/once")
                .count()
        };
        assert_eq!(mine(take_stale_uses()), 1);
        assert_eq!(mine(take_stale_uses()), 0);
        assert_eq!(mine(stale_uses_so_far()), 1);
    }

    #[test]
    fn a_service_that_is_down_gets_yesterdays_answer_with_a_record() {
        let down = || answer("503 Service Unavailable", "");
        let port = serve(vec![down(), down(), down()]);
        let url = format!("http://127.0.0.1:{port}/find/hsa/tp53");
        let dir = expired_cache("down", &url, "hsa:7157\tTP53");
        let body = BaseClient::new().get_text(&url);
        finish(dir);
        assert_eq!(body.unwrap(), "hsa:7157\tTP53");
        let uses = uses_for(&url);
        assert_eq!(uses.len(), 1, "{uses:?}");
        assert!(uses[0].reason.contains("503"), "{}", uses[0].reason);
        assert_eq!(uses[0].service, format!("127.0.0.1:{port}"));
    }

    #[test]
    fn a_service_that_cannot_be_connected_to_gets_the_cached_json() {
        // A port nothing listens on: the connection is refused.
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let url = format!("http://127.0.0.1:{port}/lookup/id/ENSG00000141510");
        let dir = expired_cache("refused", &url, r#"{"id":"ENSG00000141510"}"#);
        let json = BaseClient::new().get_json(&url);
        finish(dir);
        assert_eq!(json.unwrap()["id"], "ENSG00000141510");
        assert_eq!(uses_for(&url).len(), 1);
    }

    /// A service that answers, even with "no such thing", is reachable: its
    /// answer stands and nothing old is offered in its place.
    #[test]
    fn a_service_that_answers_is_not_replaced_by_the_cache() {
        let port = serve(vec![answer("404 Not Found", "no such gene")]);
        let url = format!("http://127.0.0.1:{port}/lookup/id/NOPE");
        let dir = expired_cache("answers", &url, r#"{"id":"OLD"}"#);
        let result = BaseClient::new().get_json(&url);
        finish(dir);
        assert!(result.is_err());
        assert!(uses_for(&url).is_empty());
    }

    #[test]
    fn a_cached_web_page_is_not_offered_either() {
        let down = || answer("502 Bad Gateway", "");
        let port = serve(vec![down(), down(), down()]);
        let url = format!("http://127.0.0.1:{port}/x");
        let dir = expired_cache("page", &url, "<html>maintenance</html>");
        let result = BaseClient::new().get_text(&url);
        finish(dir);
        assert!(result.is_err());
        assert!(uses_for(&url).is_empty());
    }

    #[test]
    fn ages_read_plainly() {
        use super::describe_age;
        assert_eq!(describe_age(30), "less than a minute");
        assert_eq!(describe_age(60), "1 minute");
        assert_eq!(describe_age(5 * 3600 + 10), "5 hours");
        assert_eq!(describe_age(86_400), "1 day");
        assert_eq!(describe_age(3 * 86_400 + 7200), "3 days");
    }
}
