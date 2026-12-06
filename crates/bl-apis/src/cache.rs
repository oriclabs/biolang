//! Lightweight disk response cache for idempotent GET bio API requests.
//!
//! Controlled via environment variables:
//! - `BIOLANG_API_CACHE`: set to `0` / `false` / `off` to disable (enabled by default).
//! - `BIOLANG_API_CACHE_TTL_SECS`: entry lifetime in seconds (default: `86400` = 24h; `0` disables).
//! - `BIOLANG_API_CACHE_DIR`: override cache directory (default: `~/.biolang/cache/apis`).
//! - `BIOLANG_API_CACHE_MAX_MB`: total size the directory is kept under (default: `512`).
//!   Every 64th write drops expired entries, then the oldest until it fits.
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

/// Default entry TTL: 24 hours.
pub const DEFAULT_TTL_SECS: u64 = 24 * 60 * 60;
/// Skip caching huge genomic downloads (e.g. whole-chromosome FASTA).
const MAX_CACHE_ENTRY_BYTES: usize = 16 * 1024 * 1024;
/// Default limit on the whole directory.
const DEFAULT_MAX_TOTAL_MB: u64 = 512;
/// Prune after this many writes.
const PRUNE_EVERY: u64 = 64;

pub(crate) fn is_enabled() -> bool {
    if let Ok(val) = std::env::var("BIOLANG_API_CACHE") {
        let lower = val.trim().to_ascii_lowercase();
        if matches!(lower.as_str(), "0" | "false" | "off" | "no") {
            return false;
        }
    }
    ttl_secs() > 0
}

pub(crate) fn ttl_secs() -> u64 {
    std::env::var("BIOLANG_API_CACHE_TTL_SECS")
        .ok()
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
pub(crate) fn get_in(dir: &Path, url: &str, headers: &[(&str, &str)]) -> Option<String> {
    let path = dir.join(format!("{}.cache", cache_key(url, headers)));
    let raw = fs::read_to_string(&path).ok()?;
    let (header, body) = raw.split_once('\n')?;
    let expires: u64 = header.trim().parse().ok()?;
    if now_unix() >= expires {
        let _ = fs::remove_file(&path);
        return None;
    }
    Some(body.to_string())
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
    std::env::var("BIOLANG_API_CACHE_MAX_MB")
        .ok()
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
    get_in(&cache_dir(), url, headers)
}

/// Drop a cached response using default environment settings.
pub(crate) fn forget(url: &str, headers: &[(&str, &str)]) {
    if let Some(dir) = test_dir() {
        return forget_in(&dir, url, headers);
    }
    forget_in(&cache_dir(), url, headers);
}

/// Store a response using default environment settings.
pub(crate) fn put(url: &str, headers: &[(&str, &str)], body: &str) {
    if let Some(dir) = test_dir() {
        return put_in(&dir, url, headers, body, DEFAULT_TTL_SECS);
    }
    if !is_cacheable(url, headers) {
        return;
    }
    put_in(&cache_dir(), url, headers, body, ttl_secs());
}

/// Remove all cached API responses from the default cache directory.
pub fn clear() -> std::io::Result<usize> {
    clear_in(&cache_dir())
}

/// Remove expired entries and temporary files abandoned over an hour ago,
/// then the least recently written entries until the rest fit in `max_bytes`.
pub(crate) fn prune_in(dir: &Path, max_bytes: u64) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let now = now_unix();
    let mut live: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in read.filter_map(|e| e.ok()) {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        match path.extension().and_then(|e| e.to_str()) {
            Some("tmp") => {
                let age = SystemTime::now()
                    .duration_since(modified)
                    .unwrap_or_default();
                if age.as_secs() > 3600 {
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
                    Some(expires) if expires > now => live.push((modified, meta.len(), path)),
                    _ => {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
            _ => {}
        }
    }
    let mut total: u64 = live.iter().map(|(_, len, _)| len).sum();
    live.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in live {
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
    fn stores_hits_and_evicts_expired_entries() {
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

        // Manually expire the entry and verify it misses and cleans up.
        let path = dir.join(format!("{}.cache", cache_key(url, &headers)));
        fs::write(&path, "1\nstale").unwrap();
        assert!(get_in(&dir, url, &headers).is_none());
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
}
