//! Lightweight disk response cache for idempotent GET bio API requests.
//!
//! Controlled via environment variables:
//! - `BIOLANG_API_CACHE`: set to `0` / `false` / `off` to disable (enabled by default).
//! - `BIOLANG_API_CACHE_TTL_SECS`: entry lifetime in seconds (default: `86400` = 24h; `0` disables).
//! - `BIOLANG_API_CACHE_DIR`: override cache directory (default: `~/.biolang/cache/apis`).
//! - `BIOLANG_API_CACHE_MAX_MB`: total size the directory is kept under (default: `512`).
//!   Every 64th write drops entries too old to offer, then expired entries and
//!   after them live ones, oldest first, until it fits.
//! - `BIOLANG_API_STALE`: set to `0` / `false` / `off` / `no` to never answer from an
//!   expired entry. By default, when a service cannot be reached (no connection, a
//!   timeout, still busy or down after the retries), its last cached answer is used
//!   and the use is recorded so the caller can warn (see `client::take_stale_uses`).
//! - `BIOLANG_API_STALE_MAX_DAYS`: the oldest answer offered that way (default: `30`).
//!
//! In WebAssembly (the JavaScript package) there is no directory: answers are kept in
//! memory while the program runs, up to 32 MB (`BIOLANG_API_CACHE_MAX_MB`) and 24 hours.
//! `BIOLANG_API_CACHE` and `BIOLANG_API_CACHE_TTL_SECS` mean the same there.
//!
//! Safety guarantees:
//! - Loopback hosts (`localhost`, `127.0.0.1`, `::1`) are never cached.
//! - Requests carrying credential headers (`Authorization`, `Cookie`, `api-key`, `token`) are never cached.
//! - Query `api_key=...` values are stripped before hashing the cache key so secrets never hit disk.
//! - Payloads larger than `MAX_CACHE_ENTRY_BYTES` (16 MiB) are skipped.

use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::client::{authority, is_credential, redact_keys};
use crate::variable::variable;

/// Default entry TTL: 24 hours.
pub const DEFAULT_TTL_SECS: u64 = 24 * 60 * 60;
/// Skip caching huge genomic downloads (e.g. whole-chromosome FASTA).
const MAX_CACHE_ENTRY_BYTES: usize = 16 * 1024 * 1024;
/// Default limit on the whole directory, or in WebAssembly on the memory.
const DEFAULT_MAX_TOTAL_MB: u64 = if cfg!(target_arch = "wasm32") {
    32
} else {
    512
};
/// Prune after this many writes.
const PRUNE_EVERY: u64 = 64;

pub(crate) fn is_enabled() -> bool {
    if let Some(val) = variable("BIOLANG_API_CACHE") {
        let lower = val.trim().to_ascii_lowercase();
        if matches!(lower.as_str(), "0" | "false" | "off" | "no") {
            return false;
        }
    }
    ttl_secs() > 0
}

pub(crate) fn ttl_secs() -> u64 {
    variable("BIOLANG_API_CACHE_TTL_SECS")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_TTL_SECS)
}

/// The directory API responses are cached in.
pub fn cache_dir() -> PathBuf {
    if let Ok(val) = std::env::var("BIOLANG_API_CACHE_DIR") {
        if !val.trim().is_empty() {
            return PathBuf::from(val);
        }
    }
    crate::config::dirs_path().join("cache").join("apis")
}

/// Whether this GET request is eligible for disk caching.
pub(crate) fn is_cacheable(url: &str, headers: &[(&str, &str)]) -> bool {
    if !is_enabled() {
        return false;
    }
    if is_loopback(url) {
        return false;
    }
    // A BLAST answer is about one search, and says "WAITING" until it is
    // done: a cached one would never move on.
    if crate::client::is_blast(url) {
        return false;
    }
    if headers.iter().any(|(name, _)| is_credential(name)) {
        return false;
    }
    true
}

fn is_loopback(url: &str) -> bool {
    let host = authority(url);
    let host_only = if host.starts_with('[') {
        host.trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    };
    host_only.eq_ignore_ascii_case("localhost") || host_only == "127.0.0.1" || host_only == "::1"
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Stable 128-bit FNV-1a key hex digest over the redacted URL and sorted headers.
pub(crate) fn cache_key(url: &str, headers: &[(&str, &str)]) -> String {
    let clean_url = redact_keys(url);
    let mut sorted: Vec<(String, &str)> = headers
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), *v))
        .collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

    // Dual 64-bit FNV-1a with distinct offsets gives a collision-resistant 128-bit hex key.
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h1 ^= b as u64;
            h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
            h2 = h2.wrapping_mul(0x0000_0100_0000_01b3);
            h2 ^= b as u64;
        }
    };
    feed(clean_url.as_bytes());
    for (k, v) in sorted {
        feed(&[0xff]);
        feed(k.as_bytes());
        feed(&[0xfe]);
        feed(v.as_bytes());
    }
    format!("{h1:016x}{h2:016x}")
}

/// Look up a fresh cached response body in `dir` for `(url, headers)`.
/// An expired entry misses but stays on disk: when the service cannot be
/// reached, [`get_stale_in`] offers it.
pub(crate) fn get_in(dir: &Path, url: &str, headers: &[(&str, &str)]) -> Option<String> {
    let path = dir.join(format!("{}.cache", cache_key(url, headers)));
    let raw = fs::read_to_string(&path).ok()?;
    let (header, body) = raw.split_once('\n')?;
    let expires: u64 = header.trim().parse().ok()?;
    if now_unix() >= expires {
        return None;
    }
    Some(body.to_string())
}

/// A cached answer offered when the service could not be reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stale {
    pub body: String,
    /// Seconds since the answer was stored.
    pub age_secs: u64,
}

/// Default limit on the age of an answer offered during an outage: 30 days.
pub const DEFAULT_STALE_MAX_DAYS: u64 = 30;

/// Whether expired answers may be offered when a service cannot be
/// reached: on unless `BIOLANG_API_STALE` is 0 / false / off / no.
pub fn stale_allowed() -> bool {
    stale_allowed_from(std::env::var("BIOLANG_API_STALE").ok().as_deref())
}

fn stale_allowed_from(value: Option<&str>) -> bool {
    !matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("0" | "false" | "off" | "no")
    )
}

/// The oldest answer offered during an outage, in seconds
/// (`BIOLANG_API_STALE_MAX_DAYS`, default 30 days).
pub(crate) fn stale_max_secs() -> u64 {
    std::env::var("BIOLANG_API_STALE_MAX_DAYS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_STALE_MAX_DAYS)
        .saturating_mul(24 * 60 * 60)
}

fn age_of(meta: &fs::Metadata) -> u64 {
    SystemTime::now()
        .duration_since(meta.modified().unwrap_or(UNIX_EPOCH))
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Any cached answer for `(url, headers)`, fresh or expired, no older than
/// `max_age_secs`. One older than that is removed.
pub(crate) fn get_stale_in(
    dir: &Path,
    url: &str,
    headers: &[(&str, &str)],
    max_age_secs: u64,
) -> Option<Stale> {
    let path = dir.join(format!("{}.cache", cache_key(url, headers)));
    let age_secs = age_of(&fs::metadata(&path).ok()?);
    if age_secs >= max_age_secs {
        let _ = fs::remove_file(&path);
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let (_, body) = raw.split_once('\n')?;
    Some(Stale {
        body: body.to_string(),
        age_secs,
    })
}

/// Store a response body in `dir` with `ttl` seconds lifetime using atomic rename.
pub(crate) fn put_in(dir: &Path, url: &str, headers: &[(&str, &str)], body: &str, ttl: u64) {
    if ttl == 0 || body.len() > MAX_CACHE_ENTRY_BYTES {
        return;
    }
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let key = cache_key(url, headers);
    let final_path = dir.join(format!("{key}.cache"));
    let tmp_path = temp_path(dir, &key);
    let expires = now_unix().saturating_add(ttl);
    let content = format!("{expires}\n{body}");
    if fs::write(&tmp_path, content).is_err() {
        let _ = fs::remove_file(&tmp_path);
        return;
    }
    if fs::rename(&tmp_path, &final_path).is_err() {
        // On Windows a reader that opened the old entry without allowing
        // deletion blocks the replace. Remove the old entry and try once
        // more; failing that, keep neither, so the next call fetches afresh.
        let _ = fs::remove_file(&final_path);
        if fs::rename(&tmp_path, &final_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
    }
    static WRITES: AtomicU64 = AtomicU64::new(0);
    if WRITES.fetch_add(1, Ordering::Relaxed) % PRUNE_EVERY == PRUNE_EVERY - 1 {
        prune_in(dir, max_total_bytes());
    }
}

fn max_total_bytes() -> u64 {
    variable("BIOLANG_API_CACHE_MAX_MB")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MAX_TOTAL_MB)
        .saturating_mul(1024 * 1024)
}

/// Drop an entry, as when what was cached turns out to be unusable.
pub(crate) fn forget_in(dir: &Path, url: &str, headers: &[(&str, &str)]) {
    let _ = fs::remove_file(dir.join(format!("{}.cache", cache_key(url, headers))));
}

#[cfg(test)]
thread_local! {
    /// A cache directory for tests in this thread, used even for loopback
    /// addresses so a local test server's answers can be cached.
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn use_dir_in_this_thread(dir: Option<PathBuf>) {
    TEST_DIR.with(|d| *d.borrow_mut() = dir);
}

#[cfg(test)]
fn test_dir() -> Option<PathBuf> {
    TEST_DIR.with(|d| d.borrow().clone())
}

#[cfg(not(test))]
fn test_dir() -> Option<PathBuf> {
    None
}

/// Where a new entry is written before it is renamed into place: unique to
/// the process and to the write, so two threads storing the same address
/// never write into one file.
fn temp_path(dir: &Path, key: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{key}.{}.{n}.tmp", std::process::id()))
}

/// Look up a cached response using default environment settings.
pub(crate) fn get(url: &str, headers: &[(&str, &str)]) -> Option<String> {
    if let Some(dir) = test_dir() {
        return get_in(&dir, url, headers);
    }
    if !is_cacheable(url, headers) {
        return None;
    }
    #[cfg(target_arch = "wasm32")]
    return memory::get(url, headers);
    #[cfg(not(target_arch = "wasm32"))]
    get_in(&cache_dir(), url, headers)
}

/// Drop a cached response using default environment settings.
pub(crate) fn forget(url: &str, headers: &[(&str, &str)]) {
    if let Some(dir) = test_dir() {
        return forget_in(&dir, url, headers);
    }
    #[cfg(target_arch = "wasm32")]
    memory::forget(url, headers);
    #[cfg(not(target_arch = "wasm32"))]
    forget_in(&cache_dir(), url, headers);
}

/// An expired answer to offer when the service cannot be reached, using
/// default environment settings; `None` when falling back is switched off.
pub(crate) fn get_stale(url: &str, headers: &[(&str, &str)]) -> Option<Stale> {
    if let Some(dir) = test_dir() {
        return get_stale_in(&dir, url, headers, DEFAULT_STALE_MAX_DAYS * 24 * 60 * 60);
    }
    if !stale_allowed() || !is_cacheable(url, headers) {
        return None;
    }
    get_stale_in(&cache_dir(), url, headers, stale_max_secs())
}

/// Store a response using default environment settings.
pub(crate) fn put(url: &str, headers: &[(&str, &str)], body: &str) {
    if let Some(dir) = test_dir() {
        return put_in(&dir, url, headers, body, DEFAULT_TTL_SECS);
    }
    if !is_cacheable(url, headers) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    memory::put(url, headers, body);
    #[cfg(not(target_arch = "wasm32"))]
    put_in(&cache_dir(), url, headers, body, ttl_secs());
}

/// Answers kept in memory, for WebAssembly, which has no disk of its own.
#[cfg(any(test, target_arch = "wasm32"))]
mod memory {
    use std::collections::HashMap;

    use super::MAX_CACHE_ENTRY_BYTES;

    /// Answers by [`super::cache_key`], each with the time it came. Times are
    /// milliseconds on a clock that only goes forward.
    #[derive(Default)]
    pub(super) struct Answers {
        kept: HashMap<String, (f64, String)>,
        bytes: usize,
    }

    impl Answers {
        /// Removes every answer and says how many there were.
        pub fn clear(&mut self) -> usize {
            self.bytes = 0;
            self.kept.drain().count()
        }

        pub fn get(&mut self, key: &str, now: f64, ttl_ms: f64) -> Option<String> {
            let (came, body) = self.kept.get(key)?;
            if now - came < ttl_ms {
                return Some(body.clone());
            }
            self.forget(key);
            None
        }

        pub fn put(&mut self, key: String, body: &str, now: f64, most_bytes: usize) {
            self.forget(&key);
            if body.len() > MAX_CACHE_ENTRY_BYTES.min(most_bytes) {
                return;
            }
            while self.bytes + body.len() > most_bytes {
                let oldest = self.kept.iter().min_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
                let Some(key) = oldest.map(|(key, _)| key.clone()) else {
                    break;
                };
                self.forget(&key);
            }
            self.bytes += body.len();
            self.kept.insert(key, (now, body.to_string()));
        }

        pub fn forget(&mut self, key: &str) {
            if let Some((_, body)) = self.kept.remove(key) {
                self.bytes -= body.len();
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) use here::{clear, forget, get, put};

    #[cfg(target_arch = "wasm32")]
    mod here {
        use std::cell::RefCell;

        use super::super::{cache_key, max_total_bytes, ttl_secs};
        use super::Answers;
        use crate::around::now;

        thread_local! {
            static ANSWERS: RefCell<Answers> = RefCell::default();
        }

        pub fn get(url: &str, headers: &[(&str, &str)]) -> Option<String> {
            let (key, ttl) = (cache_key(url, headers), ttl_secs() as f64 * 1000.0);
            ANSWERS.with(|answers| answers.borrow_mut().get(&key, now()?, ttl))
        }

        pub fn put(url: &str, headers: &[(&str, &str)], body: &str) {
            let most = usize::try_from(max_total_bytes()).unwrap_or(usize::MAX);
            if let Some(now) = now() {
                let key = cache_key(url, headers);
                ANSWERS.with(|answers| answers.borrow_mut().put(key, body, now, most));
            }
        }

        pub fn forget(url: &str, headers: &[(&str, &str)]) {
            let key = cache_key(url, headers);
            ANSWERS.with(|answers| answers.borrow_mut().forget(&key));
        }

        pub fn clear() -> usize {
            ANSWERS.with(|answers| answers.borrow_mut().clear())
        }
    }
}

/// Remove all cached API responses from the default cache directory, or from
/// memory in WebAssembly.
pub fn clear() -> std::io::Result<usize> {
    #[cfg(target_arch = "wasm32")]
    return Ok(memory::clear());
    #[cfg(not(target_arch = "wasm32"))]
    clear_in(&cache_dir())
}

/// Remove temporary files abandoned over an hour ago and entries too old to
/// offer even during an outage, then, until the rest fit in `max_bytes`,
/// expired entries and after them live ones, oldest first.
pub(crate) fn prune_in(dir: &Path, max_bytes: u64) {
    prune_in_with(dir, max_bytes, stale_max_secs());
}

pub(crate) fn prune_in_with(dir: &Path, max_bytes: u64, stale_max_secs: u64) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let now = now_unix();
    // (expired, written, size, path): sorting puts expired entries first,
    // each group oldest first.
    let mut kept: Vec<(bool, SystemTime, u64, PathBuf)> = Vec::new();
    for entry in read.filter_map(|e| e.ok()) {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        match path.extension().and_then(|e| e.to_str()) {
            Some("tmp") => {
                if age_of(&meta) > 3600 {
                    let _ = fs::remove_file(&path);
                }
            }
            Some("cache") => {
                let expires = fs::File::open(&path).ok().and_then(|file| {
                    let mut header = String::new();
                    std::io::BufReader::new(file).read_line(&mut header).ok()?;
                    header.trim().parse::<u64>().ok()
                });
                match expires {
                    Some(expires) if expires > now => {
                        kept.push((false, modified, meta.len(), path))
                    }
                    Some(_) if age_of(&meta) < stale_max_secs => {
                        kept.push((true, modified, meta.len(), path))
                    }
                    _ => {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
            _ => {}
        }
    }
    let mut total: u64 = kept.iter().map(|(_, _, len, _)| len).sum();
    kept.sort_by_key(|(expired, modified, _, _)| (!*expired, *modified));
    for (_, _, len, path) in kept {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Remove every entry in `dir`, and any temporary files left by writes
/// that never finished.
pub(crate) fn clear_in(dir: &Path) -> std::io::Result<usize> {
    let dir = dir.to_path_buf();
    if !dir.exists() {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("cache" | "tmp")
        ) && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_in_memory_expire_and_stay_under_their_limit() {
        let mut answers = memory::Answers::default();
        let key = |k: &str| k.to_string();
        answers.put(key("a"), "12345", 0.0, 10);
        answers.put(key("b"), "1234", 1.0, 10);
        assert_eq!(answers.get("a", 50.0, 100.0).as_deref(), Some("12345"));
        // A third one takes the place of the oldest.
        answers.put(key("c"), "12", 2.0, 10);
        assert_eq!(answers.get("a", 50.0, 100.0), None);
        assert_eq!(answers.get("b", 50.0, 100.0).as_deref(), Some("1234"));
        // Too old, and gone from then on.
        assert_eq!(answers.get("b", 101.0, 100.0), None);
        assert_eq!(answers.get("b", 2.0, 100.0), None);
        // Written again, its size counts once; too large a one is not kept.
        for _ in 0..5 {
            answers.put(key("c"), "123456", 3.0, 10);
        }
        answers.put(key("d"), "1234", 4.0, 10);
        assert!(answers.get("c", 5.0, 100.0).is_some());
        answers.put(key("e"), "12345678901", 5.0, 10);
        assert_eq!(answers.get("e", 5.0, 100.0), None);
        assert!(answers.get("d", 5.0, 100.0).is_some());
        assert_eq!(answers.clear(), 2);
        assert_eq!(answers.get("d", 5.0, 100.0), None);
        answers.put(key("f"), "1234567890", 6.0, 10);
        assert!(answers.get("f", 6.0, 100.0).is_some());
    }

    #[test]
    fn stores_hits_and_keeps_expired_entries_for_outages() {
        let dir = std::env::temp_dir().join(format!("bl_apis_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let url = "https://rest.ensembl.org/lookup/symbol/homo_sapiens/TP53";
        let headers = [("Accept", "application/json")];

        assert!(get_in(&dir, url, &headers).is_none());
        put_in(&dir, url, &headers, r#"{"id":"ENSG00000141510"}"#, 60);
        assert_eq!(
            get_in(&dir, url, &headers).as_deref(),
            Some(r#"{"id":"ENSG00000141510"}"#)
        );

        // An expired entry misses, but is kept: when the service cannot be
        // reached it is the best answer there is.
        let path = dir.join(format!("{}.cache", cache_key(url, &headers)));
        fs::write(&path, "1\nstale").unwrap();
        assert!(get_in(&dir, url, &headers).is_none());
        assert!(path.exists());
        let stale = get_stale_in(&dir, url, &headers, 3600).unwrap();
        assert_eq!(stale.body, "stale");
        assert!(stale.age_secs < 60, "{}", stale.age_secs);
        // Too old to offer: dropped.
        assert!(get_stale_in(&dir, url, &headers, 0).is_none());
        assert!(!path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_ignores_api_key_values_and_header_order() {
        let k1 = cache_key(
            "https://eutils.ncbi.nlm.nih.gov/esearch.fcgi?db=gene&api_key=SECRET1&term=TP53",
            &[("Accept", "application/json"), ("X-Custom", "1")],
        );
        let k2 = cache_key(
            "https://eutils.ncbi.nlm.nih.gov/esearch.fcgi?db=gene&api_key=SECRET2&term=TP53",
            &[("x-custom", "1"), ("accept", "application/json")],
        );
        assert_eq!(k1, k2);
    }

    #[test]
    fn loopback_and_credential_headers_are_not_cached() {
        assert!(is_loopback("http://127.0.0.1:8080/test"));
        assert!(is_loopback("http://localhost:3000/api"));
        assert!(is_loopback("http://[::1]:9000/x"));
        assert!(!is_loopback("https://rest.ensembl.org/info/ping"));
        assert!(!is_cacheable("http://127.0.0.1:8080/test", &[]));
        assert!(!is_cacheable(
            "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?CMD=Get&FORMAT_OBJECT=SearchInfo&RID=X",
            &[]
        ));
        assert!(!is_cacheable(
            "https://rest.ensembl.org/info/ping",
            &[("Authorization", "Bearer secret")]
        ));
    }
}

#[cfg(test)]
mod review_fix_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bl_apis_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn threads_writing_the_same_entry_never_leave_a_mixed_body() {
        let dir = scratch("concurrent");
        let url = "https://rest.ensembl.org/lookup/symbol/homo_sapiens/BRCA2";
        let threads: Vec<_> = (0..8u8)
            .map(|t| {
                let dir = dir.clone();
                std::thread::spawn(move || {
                    let body = String::from((b'a' + t) as char).repeat(256 * 1024);
                    for _ in 0..25 {
                        put_in(&dir, url, &[], &body, 60);
                        if let Some(seen) = get_in(&dir, url, &[]) {
                            let first = seen.chars().next().unwrap();
                            assert!(
                                seen.chars().all(|c| c == first),
                                "a cache entry mixed two bodies"
                            );
                            assert_eq!(seen.len(), 256 * 1024);
                        }
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("tmp"))
            .collect();
        let _ = fs::remove_dir_all(&dir);
        assert!(
            leftovers.is_empty(),
            "temporary files were left: {}",
            leftovers.len()
        );
    }

    #[test]
    fn two_writes_never_share_a_temporary_file() {
        let dir = std::env::temp_dir();
        assert_ne!(temp_path(&dir, "abc"), temp_path(&dir, "abc"));
    }

    #[test]
    fn clearing_also_removes_abandoned_temporary_files() {
        let dir = scratch("clear");
        put_in(&dir, "https://rest.kegg.jp/get/hsa:7157", &[], "entry", 60);
        fs::write(dir.join("0123.4567.tmp"), "half written").unwrap();
        let removed = clear_in(&dir).unwrap();
        let left = fs::read_dir(&dir).unwrap().count();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!((removed, left), (2, 0));
    }

    #[test]
    fn pruning_drops_expired_entries_then_the_oldest_past_the_size_limit() {
        let dir = scratch("prune");
        put_in(&dir, "https://example.org/old", &[], &"o".repeat(1000), 60);
        std::thread::sleep(std::time::Duration::from_millis(50));
        put_in(&dir, "https://example.org/new", &[], &"n".repeat(1000), 60);
        let expired = dir.join(format!(
            "{}.cache",
            cache_key("https://example.org/gone", &[])
        ));
        fs::write(&expired, "1\nlong expired").unwrap();
        // Room for one entry: the expired one goes, then the older of the two.
        prune_in(&dir, 1500);
        let kept = (
            get_in(&dir, "https://example.org/old", &[]).is_some(),
            get_in(&dir, "https://example.org/new", &[]).is_some(),
            expired.exists(),
        );
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(kept, (false, true, false));
    }

    #[test]
    fn pruning_keeps_recent_expired_entries_and_drops_ones_too_old_to_offer() {
        let dir = scratch("prune_stale");
        let recent = dir.join(format!(
            "{}.cache",
            cache_key("https://example.org/recent", &[])
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(&recent, "1\nexpired yesterday").unwrap();
        // Under the size limit, an expired entry still young enough to offer
        // stays...
        prune_in_with(&dir, 1 << 20, 3600);
        assert!(recent.exists());
        // ...and one older than the stale limit goes.
        prune_in_with(&dir, 1 << 20, 0);
        let gone = !recent.exists();
        let _ = fs::remove_dir_all(&dir);
        assert!(gone);
    }

    #[test]
    fn falling_back_can_be_switched_off() {
        assert!(stale_allowed_from(None));
        assert!(stale_allowed_from(Some("1")));
        for off in ["0", "false", "off", "NO"] {
            assert!(!stale_allowed_from(Some(off)), "{off}");
        }
    }
}
