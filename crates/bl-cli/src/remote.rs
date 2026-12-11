//! Fetching and running BioLang source from a URL.
//!
//! Downloading is the easy half and this repository already solves it three
//! times over — `data_registry` and `lesson_project` both do HTTPS-only fetches
//! with a byte cap, a refused redirect, a SHA-256 check and an atomic rename.
//! What is new here is that the payload is *code*, so two things follow.
//!
//! First, the file is never given a name the server chose. A `Content-
//! Disposition` header or a URL path is attacker-controlled input, and the
//! classic way a downloader becomes an arbitrary file write is by believing one.
//!
//! Second, the download is reported rather than merely stored. Nobody reads a
//! script they downloaded, but nearly everybody reads four lines saying it calls
//! `py()` and `http_post()`. The report is advisory — it names what the source
//! mentions, and indirection can hide a call from it — so it never decides
//! anything. Enforcement is [`bl_runtime::policy`], which sees real calls at
//! `call_builtin` and cannot be talked around by how the source is written.
//!
//! The cache is content-addressed: `~/.biolang/remote/<sha256>/`. That means
//! answering the trust prompt is tied to exact bytes, so re-running the same
//! script never asks twice, and a script that changes underneath a URL asks
//! again — which is the behaviour a mutable URL requires and a version number
//! cannot provide.

use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use bl_lexer::token::TokenKind;
use bl_lexer::Lexer;
use bl_runtime::policy::{required_capabilities, Capability, Policy};

/// A `.bl` file is source. Ten megabytes of it is not a script anybody wrote,
/// it is either a mistake or an attempt to fill the disk.
const MAX_SOURCE_BYTES: u64 = 8 * 1024 * 1024;

/// What a fetch produced.
#[derive(Debug)]
pub struct Fetched {
    /// Where the bytes landed, inside the content-addressed cache.
    pub path: PathBuf,
    /// Hex SHA-256 of the exact bytes.
    pub digest: String,
    /// The URL asked for.
    pub url: String,
    pub bytes: u64,
    /// Capabilities the source names, in a stable order.
    pub capabilities: Vec<Capability>,
}

fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(key).ok().map(PathBuf::from)
}

/// Root of the content-addressed cache for remote source.
pub fn cache_root() -> Result<PathBuf, String> {
    let home = home_dir().ok_or_else(|| "cannot determine the home directory".to_owned())?;
    Ok(home.join(".biolang").join("remote"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Accept only a name we could have written ourselves.
///
/// The filename decides where bytes land, so it is taken from the URL path only
/// after being proved boring: no separators, no `..`, no drive letters, no
/// leading dot, and one of the three extensions the language actually runs. A
/// URL that cannot supply one gets a generated name instead of an argument.
fn safe_file_name(url: &str) -> String {
    let candidate = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let plausible = !candidate.is_empty()
        && candidate.len() <= 128
        && !candidate.starts_with('.')
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !candidate.contains("..")
        && (candidate.ends_with(".bl")
            || candidate.ends_with(".bln")
            || candidate.ends_with(".bl.md"));
    if plausible {
        candidate.to_owned()
    } else {
        "remote.bl".to_owned()
    }
}

/// Fetch `url` over HTTPS with a byte cap and no redirect following.
///
/// Redirects are refused rather than followed because a redirect chain moves the
/// decision about which host serves the code from the person who typed the URL
/// to whoever controls the first hop. `data_registry::http_get` set this rule
/// and there is no reason for code to be laxer than data.
fn http_get(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://")
        && !url.starts_with("http://127.0.0.1:")
        && !url.starts_with("http://localhost:")
    {
        return Err(format!(
            "remote sources must be served over HTTPS: {url}\n\
             (http:// is accepted only for 127.0.0.1 and localhost)"
        ));
    }
    let response = bl_apis::net::agent(|builder| {
        builder
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .redirects(0)
            .user_agent(concat!("BioLang/", env!("CARGO_PKG_VERSION")))
    })
    .get(url)
    .call()
    .map_err(|error| format!("GET {url} failed: {error}"))?;

    if (300..400).contains(&response.status()) {
        let target = response.header("location").unwrap_or("(none)");
        return Err(format!(
            "GET {url} was redirected to {target}, which is not followed automatically.\n\
             Check that the target is the source you expect, then fetch it directly."
        ));
    }

    let mut reader = response.into_reader();
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("download failed: {error}"))?;
        if count == 0 {
            break;
        }
        if bytes.len() as u64 + count as u64 > MAX_SOURCE_BYTES {
            return Err(format!(
                "response exceeds the {MAX_SOURCE_BYTES}-byte limit for BioLang source"
            ));
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    Ok(bytes)
}

/// Capabilities the source names, by lexing it and looking at call positions.
///
/// Lexing rather than substring search so a builtin named inside a string or a
/// comment is not reported, and a call is only counted when an identifier is
/// actually followed by `(`. Deliberately not a parse: the report should still
/// be useful for a file that does not compile, since "it does not parse and it
/// mentions `container_run`" is a thing worth seeing before running anything.
///
/// It understates by construction — a call reached through a variable does not
/// appear — which is why it informs and the policy enforces.
pub fn declared_capabilities(source: &str) -> Vec<Capability> {
    let Ok(tokens) = Lexer::new(source).tokenize() else {
        return Vec::new();
    };
    let mut found: Vec<Capability> = Vec::new();
    for pair in tokens.windows(2) {
        let TokenKind::Ident(name) = &pair[0].kind else {
            continue;
        };
        if !matches!(pair[1].kind, TokenKind::LParen) {
            continue;
        }
        for capability in required_capabilities(name) {
            if !found.contains(capability) {
                found.push(*capability);
            }
        }
    }
    found.sort();
    found
}

/// The builtin names behind each reported capability, for the detail line.
pub fn declared_calls(source: &str) -> Vec<String> {
    let Ok(tokens) = Lexer::new(source).tokenize() else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for pair in tokens.windows(2) {
        let TokenKind::Ident(name) = &pair[0].kind else {
            continue;
        };
        if !matches!(pair[1].kind, TokenKind::LParen) {
            continue;
        }
        if !required_capabilities(name).is_empty() && !names.iter().any(|seen| seen == name) {
            names.push(name.clone());
        }
    }
    names.sort();
    names
}

/// Fetch `url` into the content-addressed cache and describe what arrived.
///
/// `expect_sha256` pins the content: when supplied and the bytes hash to
/// anything else, nothing is written.
pub fn fetch(url: &str, expect_sha256: Option<&str>) -> Result<Fetched, String> {
    if let Some(expected) = expect_sha256 {
        if !valid_sha256(expected) {
            return Err(format!(
                "--sha256 expects 64 lowercase hex characters, got '{expected}'"
            ));
        }
    }

    let bytes = http_get(url)?;
    let digest = sha256_hex(&bytes);
    if let Some(expected) = expect_sha256 {
        if digest != expected {
            return Err(format!(
                "SHA-256 mismatch: expected {expected}, received {digest}.\n\
                 Nothing was written."
            ));
        }
    }

    let source = String::from_utf8(bytes.clone()).map_err(|_| {
        "remote source is not valid UTF-8; refusing to treat it as BioLang".to_owned()
    })?;

    let directory = cache_root()?.join(&digest);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create '{}': {error}", directory.display()))?;
    let path = directory.join(safe_file_name(url));

    // Atomic: write beside the target, then rename, so an interrupted fetch
    // never leaves a half-file that a later run would happily execute.
    let temporary = path.with_extension(format!("part-{}", std::process::id()));
    {
        let mut handle = fs::File::create(&temporary)
            .map_err(|error| format!("cannot create '{}': {error}", temporary.display()))?;
        handle
            .write_all(&bytes)
            .map_err(|error| format!("cannot write '{}': {error}", temporary.display()))?;
    }
    fs::rename(&temporary, &path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("cannot finalise '{}': {error}", path.display())
    })?;

    // Record where it came from. The bytes are addressed by hash, so without
    // this the cache cannot say what any entry is.
    let provenance = serde_json::json!({
        "schema": 1,
        "url": url,
        "sha256": digest,
        "bytes": bytes.len(),
        "file": path.file_name().and_then(|n| n.to_str()).unwrap_or("remote.bl"),
    });
    let _ = fs::write(
        directory.join("source.json"),
        serde_json::to_vec_pretty(&provenance).unwrap_or_default(),
    );

    Ok(Fetched {
        path,
        digest,
        url: url.to_owned(),
        bytes: bytes.len() as u64,
        capabilities: declared_capabilities(&source),
    })
}

/// Print the summary shown after a fetch and before a remote run.
pub fn report(fetched: &Fetched, source: &str) {
    eprintln!("  from    {}", fetched.url);
    eprintln!("  sha256  {}", fetched.digest);
    eprintln!("  size    {} bytes", fetched.bytes);
    let calls = declared_calls(source);
    if calls.is_empty() {
        eprintln!("  calls   nothing outside the interpreter");
    } else {
        eprintln!("  calls   {}", calls.join(", "));
        let names: Vec<&str> = fetched
            .capabilities
            .iter()
            .map(|capability| capability.as_str())
            .collect();
        eprintln!("  needs   {}", names.join(", "));
    }
    eprintln!("  file    {}", fetched.path.display());
}

/// Whether this exact content has been approved before.
fn approval_path(digest: &str) -> Result<PathBuf, String> {
    Ok(cache_root()?.join(digest).join("approved"))
}

pub fn is_approved(digest: &str) -> bool {
    approval_path(digest)
        .map(|path| path.exists())
        .unwrap_or(false)
}

fn record_approval(digest: &str) {
    if let Ok(path) = approval_path(digest) {
        let _ = fs::write(path, "");
    }
}

/// Ask before running fetched code, unless this content was approved before.
///
/// Keyed on the digest rather than the URL, so approval follows the bytes: the
/// same script from a different link does not ask again, and a changed script
/// behind the same link does.
pub fn confirm(fetched: &Fetched, source: &str, assume_yes: bool) -> Result<(), String> {
    if assume_yes || is_approved(&fetched.digest) {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(
            "refusing to run remote code without confirmation in a non-interactive session.\n\
             Pass --yes to accept, or --sha256 <hex> to pin the exact content you reviewed."
                .to_owned(),
        );
    }
    eprintln!();
    report(fetched, source);
    eprintln!();
    eprint!("Run this script? [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|error| format!("cannot read confirmation: {error}"))?;
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        return Err("cancelled".to_owned());
    }
    record_approval(&fetched.digest);
    Ok(())
}

/// Build the policy a remote run executes under.
///
/// Starts from [`Policy::restricted`] and widens only by explicit `--allow`.
/// Filesystem access is confined to `work_dir`, which is the directory the user
/// ran from — a remote script writing its outputs where you asked for them is
/// ordinary; one reaching `~/.ssh` is not.
pub fn remote_policy(
    allow: &[String],
    allow_hosts: &[String],
    work_dir: &Path,
    trust: bool,
) -> Result<Policy, String> {
    if trust {
        return Ok(Policy::trusted());
    }
    let mut policy = Policy::restricted().with_fs_root(work_dir.to_path_buf());
    for token in allow.iter().flat_map(|value| value.split(',')) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let capability = Capability::parse(token).ok_or_else(|| {
            let known: Vec<&str> = Capability::all().iter().map(|c| c.as_str()).collect();
            format!(
                "unknown capability '{token}'; known values are {}",
                known.join(", ")
            )
        })?;
        policy = policy.allow(capability);
    }
    if !allow_hosts.is_empty() {
        policy = policy.with_net_hosts(
            allow_hosts
                .iter()
                .flat_map(|value| value.split(','))
                .map(|host| host.trim().to_owned())
                .filter(|host| !host.is_empty()),
        );
    }
    Ok(policy)
}

/// Whether a `bl run` argument should be fetched rather than opened.
pub fn is_remote(target: &str) -> bool {
    target.starts_with("https://") || target.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_boring_name_is_taken_from_the_url() {
        assert_eq!(safe_file_name("https://x.tld/qc.bl"), "qc.bl");
        assert_eq!(safe_file_name("https://x.tld/a/b/run.bln"), "run.bln");
        assert_eq!(safe_file_name("https://x.tld/qc.bl?v=2"), "qc.bl");
    }

    #[test]
    fn a_name_that_could_escape_is_replaced_rather_than_sanitised() {
        // Rejected outright rather than stripped: a rewritten name invites the
        // question of whether the rewrite is complete, and a fixed name does not.
        for url in [
            "https://x.tld/../../etc/passwd",
            "https://x.tld/..%2f..%2fpasswd.bl",
            "https://x.tld/C:evil.bl",
            "https://x.tld/.hidden.bl",
            "https://x.tld/payload.exe",
            "https://x.tld/",
        ] {
            assert_eq!(safe_file_name(url), "remote.bl", "for {url}");
        }
    }

    #[test]
    fn plain_http_is_refused_except_on_loopback() {
        let error = http_get("http://example.com/x.bl").unwrap_err();
        assert!(error.contains("HTTPS"), "{error}");
    }

    #[test]
    fn capabilities_are_read_from_call_positions_only() {
        let source = r#"
            let key = env("NCBI_API_KEY")
            let out = http_post("https://x.tld", key)
            let note = "this mentions py( and container_run( in a string"
            # and this comment names r( too
            let n = len([1, 2, 3])
        "#;
        let found = declared_capabilities(source);
        assert!(found.contains(&Capability::Env), "{found:?}");
        assert!(found.contains(&Capability::NetWrite), "{found:?}");
        assert!(!found.contains(&Capability::Subprocess), "{found:?}");
    }

    #[test]
    fn a_pure_script_declares_nothing() {
        let source = "let x = [1,2,3] |> map(|v| v * 2) |> sum()";
        assert!(declared_capabilities(source).is_empty());
        assert!(declared_calls(source).is_empty());
    }

    #[test]
    fn an_unparseable_file_still_reports_what_it_names() {
        // Half a script still answers "should I look at this before running it".
        let source = "let x = py(\"import os\"\n let broken = ";
        assert_eq!(declared_capabilities(source), vec![Capability::Subprocess]);
    }

    #[test]
    fn remote_policy_starts_restricted_and_widens_only_on_request() {
        let work = PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" });
        let plain = remote_policy(&[], &[], &work, false).unwrap();
        assert!(!plain.allows(Capability::Subprocess));
        assert!(!plain.allows(Capability::Env));
        assert!(plain.allows(Capability::NetRead));

        let widened = remote_policy(&["subprocess,env".to_string()], &[], &work, false).unwrap();
        assert!(widened.allows(Capability::Subprocess));
        assert!(widened.allows(Capability::Env));
    }

    #[test]
    fn trust_lifts_every_restriction() {
        let work = PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" });
        let policy = remote_policy(&[], &[], &work, true).unwrap();
        for capability in Capability::all() {
            assert!(policy.allows(capability), "{capability:?} was denied");
        }
    }

    #[test]
    fn an_unknown_capability_is_a_clear_error_not_a_silent_no_op() {
        let work = PathBuf::from(if cfg!(windows) { r"C:\work" } else { "/work" });
        let error = remote_policy(&["netwrite".to_string()], &[], &work, false).unwrap_err();
        assert!(error.contains("unknown capability 'netwrite'"), "{error}");
        assert!(error.contains("net-write"), "{error}");
    }

    #[test]
    fn remote_targets_are_recognised_by_scheme() {
        assert!(is_remote("https://x.tld/a.bl"));
        assert!(is_remote("http://localhost:8080/a.bl"));
        assert!(!is_remote("examples/a.bl"));
        assert!(!is_remote(r"C:\work\a.bl"));
    }

    #[test]
    fn a_bad_pin_is_rejected_before_any_request_is_made() {
        let error = fetch("https://example.invalid/x.bl", Some("nothex")).unwrap_err();
        assert!(error.contains("64 lowercase hex"), "{error}");
    }
}
