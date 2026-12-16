//! The engine's side of the database clients.
//!
//! The clients themselves are the `apis` package, written in BioLang. Here are
//! the general requests it is written with (`api_get`, `api_post` and the
//! rest), which go through bl-apis's shared client for pacing, retries and the
//! disk cache; `api_endpoints`, the URLs the package's clients use; and the
//! BioContainers builtins.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};

// ---------------------------------------------------------------------------
// Thread-local shared clients
// ---------------------------------------------------------------------------

thread_local! {
    static BIOCONTAINERS: bl_apis::BioContainersClient = bl_apis::BioContainersClient::new();
}

// ---------------------------------------------------------------------------
// Three-function registration pattern
// ---------------------------------------------------------------------------

pub fn apis_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        // General requests through the shared client (pacing, retries, cache)
        ("api_get", Arity::Range(1, 2)),
        ("api_post", Arity::Range(2, 3)),
        ("api_url", Arity::Exact(2)),
        ("api_key", Arity::Exact(1)),
        ("api_check", Arity::Exact(4)),
        ("url_encode", Arity::Exact(1)),
        ("biolang_version", Arity::Exact(0)),
        // BioContainers
        ("biocontainers_search", Arity::Range(1, 2)),
        ("biocontainers_popular", Arity::Range(0, 1)),
        ("biocontainers_info", Arity::Exact(1)),
        ("biocontainers_versions", Arity::Exact(1)),
        // Config
        ("api_endpoints", Arity::Exact(0)),
        // Utility
        ("bio_icon", Arity::Exact(1)),
    ]
}

pub fn is_apis_builtin(name: &str) -> bool {
    matches!(
        name,
        "api_get"
            | "api_post"
            | "api_url"
            | "api_key"
            | "api_check"
            | "url_encode"
            | "biolang_version"
            | "biocontainers_search"
            | "biocontainers_popular"
            | "biocontainers_info"
            | "biocontainers_versions"
            | "api_endpoints"
            | "bio_icon"
    )
}

pub fn call_apis_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "api_get" => builtin_api_get(args),
        "api_post" => builtin_api_post(args),
        "api_url" => builtin_api_url(args),
        "api_key" => builtin_api_key(args),
        "api_check" => builtin_api_check(args),
        "url_encode" => Ok(Value::Str(encode_query_value(require_str(
            &args[0],
            "url_encode",
        )?))),
        "biolang_version" => Ok(Value::Str(env!("CARGO_PKG_VERSION").to_string())),
        // BioContainers
        "biocontainers_search" => builtin_biocontainers_search(args),
        "biocontainers_popular" => builtin_biocontainers_popular(args),
        "biocontainers_info" => builtin_biocontainers_info(args),
        "biocontainers_versions" => builtin_biocontainers_versions(args),
        // Config
        "api_endpoints" => builtin_api_endpoints(),
        // Utility
        "bio_icon" => builtin_bio_icon(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown API builtin '{name}'"),
            None,
        )),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

/// A number of results, a taxonomy id or the like: whole, not negative, and
/// not so large that a service could not take it.
fn require_count(val: &Value, func: &str) -> Result<u32> {
    let n = require_int(val, func)?;
    u32::try_from(n).map_err(|_| {
        BioLangError::type_error(
            format!(
                "{func}(): expected a whole number from 0 to {}, got {n}",
                u32::MAX
            ),
            None,
        )
    })
}

fn require_int(val: &Value, func: &str) -> Result<i64> {
    match val {
        Value::Int(n) => Ok(*n),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Int, got {}{}",
                other.type_of(),
                other.int_hint()
            ),
            None,
        )),
    }
}

fn require_list<'a>(val: &'a Value, func: &str) -> Result<&'a Vec<Value>> {
    match val {
        Value::List(l) => Ok(l),
        other => Err(BioLangError::type_error(
            format!("{func}() requires List, got {}", other.type_of()),
            None,
        )),
    }
}

fn api_err(e: bl_apis::ApiError) -> BioLangError {
    let kind = match e {
        bl_apis::ApiError::Denied(_) => ErrorKind::PermissionDenied,
        _ => ErrorKind::IOError,
    };
    BioLangError::runtime(kind, e.to_string(), None)
}

/// Run a blocking API call with a status indicator on stderr.
/// Shows "⏳ message..." while running, clears when done.
fn with_progress<T>(message: &str, f: impl FnOnce() -> T) -> T {
    use std::io::Write;
    let is_tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
    if is_tty {
        eprint!(
            "{}",
            bl_core::term::err(bl_core::term::GREY, &format!("{message}..."))
        );
        let _ = std::io::stderr().flush();
    }
    let result = f();
    if is_tty {
        eprint!("\r\x1b[K");
        let _ = std::io::stderr().flush();
    }
    // A service that could not be reached may have been answered from the
    // cache: say so where it happens, with the answer's age.
    for stale in bl_apis::take_stale_uses() {
        eprintln!("{} {}", bl_core::term::warning_label(), stale.warning());
    }
    result
}

/// A closing line for a run in which answers came from the cache because
/// their services could not be reached; `None` when none did.
pub fn stale_api_summary() -> Option<String> {
    summarize_stale(&bl_apis::stale_uses_so_far())
}

/// The same uses as JSON records, for structured run events and audit logs:
/// `{source: "stale_cache", service, url, age_secs, reason}`.
pub fn stale_api_records() -> serde_json::Value {
    serde_json::Value::Array(
        bl_apis::stale_uses_so_far()
            .into_iter()
            .map(|stale| {
                serde_json::json!({
                    "source": "stale_cache",
                    "service": stale.service,
                    "url": stale.url,
                    "age_secs": stale.age_secs,
                    "reason": stale.reason,
                })
            })
            .collect(),
    )
}

fn summarize_stale(uses: &[bl_apis::StaleUse]) -> Option<String> {
    if uses.is_empty() {
        return None;
    }
    let mut services: Vec<String> = Vec::new();
    for stale in uses {
        let entry = format!(
            "{}, {} old",
            stale.service,
            bl_apis::describe_age(stale.age_secs)
        );
        if !services.contains(&entry) {
            services.push(entry);
        }
    }
    let count = uses.len();
    Some(format!(
        "{count} {} came from an expired cache because the service could not be reached: {}",
        if count == 1 { "answer" } else { "answers" },
        services.join("; ")
    ))
}

/// Convenience: run an API call with progress, then map_err.
fn api_call<T>(
    label: &str,
    f: impl FnOnce() -> std::result::Result<T, bl_apis::ApiError>,
) -> Result<T> {
    with_progress(label, f).map_err(api_err)
}

// ── api_get / api_post ─────────────────────────────────────────────────────
//
// The general requests the `apis` package is written with. They go through
// bl-apis's shared client: requests to a host that
// asks for a gap between them are spaced, a busy service is retried (Retry-After
// and rate-limit headers honoured), GET answers are cached on disk, and when a
// service cannot be reached a cached answer is used with a warning.

/// Percent-encodes a query value (RFC 3986 unreserved characters kept).
fn encode_query_value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A query value as text: strings as they are, numbers and booleans written out,
/// a list as repeated values joined by commas.
fn query_text(value: &Value, func: &str, key: &str) -> Result<String> {
    Ok(match value {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::List(items) => items
            .iter()
            .map(|v| query_text(v, func, key))
            .collect::<Result<Vec<_>>>()?
            .join(","),
        other => {
            return Err(BioLangError::type_error(
                format!("{func}(): query value {key} must be text, a number, a boolean or a list of them, got {}", other.type_of()),
                None,
            ))
        }
    })
}

/// `url` with the `query` record appended (keys in the record's order; nil values left out).
fn url_with_query(url: &str, query: Option<&Value>, func: &str) -> Result<String> {
    let Some(query) = query.filter(|q| !matches!(q, Value::Nil)) else {
        return Ok(url.to_string());
    };
    let Value::Record(fields) = query else {
        return Err(BioLangError::type_error(
            format!("{func}(): query must be a record such as {{term: \"BRCA1\"}}"),
            None,
        ));
    };
    let mut parts = Vec::new();
    for (key, value) in fields.iter() {
        if matches!(value, Value::Nil) {
            continue;
        }
        parts.push(format!(
            "{}={}",
            encode_query_value(key),
            encode_query_value(&query_text(value, func, key)?)
        ));
    }
    if parts.is_empty() {
        return Ok(url.to_string());
    }
    let joiner = if url.contains('?') { '&' } else { '?' };
    Ok(format!("{url}{joiner}{}", parts.join("&")))
}

fn header_pairs(headers: Option<&Value>, func: &str) -> Result<Vec<(String, String)>> {
    let Some(headers) = headers else {
        return Ok(Vec::new());
    };
    let Value::Record(fields) = headers else {
        return Err(BioLangError::type_error(
            format!("{func}(): headers must be a record of text values"),
            None,
        ));
    };
    fields
        .iter()
        .map(|(k, v)| match v {
            Value::Str(s) => Ok((k.clone(), s.clone())),
            other => Err(BioLangError::type_error(
                format!("{func}(): header {k} must be text, got {}", other.type_of()),
                None,
            )),
        })
        .collect()
}

fn api_options<'a>(
    args: &'a [Value],
    at: usize,
    func: &str,
    allowed: &[&str],
) -> Result<Option<&'a RecordMap>> {
    match args.get(at) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Record(opts)) => {
            if let Some(unknown) = opts.keys().find(|k| !allowed.contains(&k.as_str())) {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "{func}(): unknown option {unknown}; options are {}",
                        allowed.join(", ")
                    ),
                    None,
                ));
            }
            Ok(Some(opts))
        }
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{func}(): options must be a record, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Json,
    Text,
    /// Text that must be FASTA; anything else (a web page) is an error and is not cached.
    Fasta,
}

/// "json" (the default), "text", or (for api_get) "fasta".
fn answer_kind(opts: Option<&RecordMap>, func: &str, fasta: bool) -> Result<Answer> {
    match opts.and_then(|o| o.get("as")) {
        None | Some(Value::Nil) => Ok(Answer::Json),
        Some(Value::Str(s)) if s == "json" => Ok(Answer::Json),
        Some(Value::Str(s)) if s == "text" => Ok(Answer::Text),
        Some(Value::Str(s)) if s == "fasta" && fasta => Ok(Answer::Fasta),
        Some(other) => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "{func}(): as must be {}, got {other}",
                if fasta {
                    "\"json\", \"text\" or \"fasta\""
                } else {
                    "\"json\" or \"text\""
                }
            ),
            None,
        )),
    }
}

/// The host a URL names, for the progress line.
fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The client for one request: the shared one, or one with the `timeout`
/// option's seconds.
fn request_client(opts: Option<&RecordMap>, func: &str) -> Result<bl_apis::BaseClient> {
    match opts.and_then(|o| o.get("timeout")) {
        None | Some(Value::Nil) => Ok(bl_apis::BaseClient::new()),
        Some(Value::Int(n)) if *n > 0 => Ok(bl_apis::BaseClient::with_timeout(
            std::time::Duration::from_secs(*n as u64),
        )),
        Some(Value::Float(f)) if *f > 0.0 && f.is_finite() => Ok(
            bl_apis::BaseClient::with_timeout(std::time::Duration::from_secs_f64(*f)),
        ),
        Some(other) => Err(BioLangError::type_error(
            format!("{func}(): timeout must be a positive number of seconds, got {other}"),
            None,
        )),
    }
}

fn builtin_api_get(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "api_get")?;
    let opts = api_options(
        &args,
        1,
        "api_get",
        &["query", "headers", "as", "timeout", "not_found"],
    )?;
    let url = url_with_query(url, opts.and_then(|o| o.get("query")), "api_get")?;
    let headers = header_pairs(opts.and_then(|o| o.get("headers")), "api_get")?;
    let pairs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let kind = answer_kind(opts, "api_get", true)?;
    let label = format!("Fetching from {}", url_host(&url));
    let client = request_client(opts, "api_get")?;
    // {not_found: value}: a 404 (the service has no such record) answers
    // with that value instead of an error.
    let not_found = opts.and_then(|o| o.get("not_found")).cloned();
    let fetched: std::result::Result<Value, bl_apis::ApiError> =
        with_progress(&label, || match kind {
            Answer::Json => client
                .get_json_with_headers(&url, &pairs)
                .map(|value| json_to_value(&value)),
            Answer::Text => client.get_text_with_headers(&url, &pairs).map(Value::Str),
            Answer::Fasta => client
                .get_text_as(&url, &pairs, bl_apis::client::TextKind::Fasta)
                .map(Value::Str),
        });
    match (fetched, not_found) {
        (Err(bl_apis::ApiError::Http { status: 404, .. }), Some(value)) => Ok(value),
        (fetched, _) => fetched.map_err(api_err),
    }
}

fn builtin_api_post(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "api_post")?;
    let opts = api_options(
        &args,
        2,
        "api_post",
        &["headers", "as", "form", "allow_empty", "timeout"],
    )?;
    if opts.and_then(|o| o.get("headers")).is_some() {
        // BaseClient's POST sends its own JSON or form headers.
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "api_post(): headers are not supported yet; the body is sent as JSON, or as a form with {form: true}".to_string(),
            None,
        ));
    }
    let form = matches!(opts.and_then(|o| o.get("form")), Some(Value::Bool(true)));
    let json = answer_kind(opts, "api_post", false)? == Answer::Json;
    let label = format!("Sending to {}", url_host(url));
    let client = request_client(opts, "api_post")?;
    let allow_empty = matches!(
        opts.and_then(|o| o.get("allow_empty")),
        Some(Value::Bool(true))
    );
    if form {
        let Value::Record(fields) = &args[1] else {
            return Err(BioLangError::type_error(
                "api_post(): with {form: true} the body must be a record".to_string(),
                None,
            ));
        };
        let values: Vec<(String, String)> = fields
            .iter()
            .filter(|(_, v)| !matches!(v, Value::Nil))
            .map(|(k, v)| Ok((k.clone(), query_text(v, "api_post", k)?)))
            .collect::<Result<_>>()?;
        let pairs: Vec<(&str, &str)> = values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let text = api_call(&label, || client.post_form(url, &pairs))?;
        if allow_empty && text.trim().is_empty() {
            return Ok(Value::Nil);
        }
        if json {
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("api_post(): the answer is not JSON ({e}); pass {{as: \"text\"}}"),
                    None,
                )
            })?;
            return Ok(json_to_value(&value));
        }
        return Ok(Value::Str(text));
    }
    let body = crate::json::value_to_json(&args[1]);
    let value = if allow_empty {
        // An empty answer (RCSB search's 204 "no hits") is nil, not an error.
        api_call(&label, || client.post_json_allow_empty(url, &body))?
    } else {
        api_call(&label, || client.post_json(url, &body))?
    };
    if json {
        Ok(json_to_value(&value))
    } else {
        Ok(Value::Str(match value {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        }))
    }
}

fn builtin_api_url(args: Vec<Value>) -> Result<Value> {
    let service = require_str(&args[0], "api_url")?;
    let default = require_str(&args[1], "api_url")?;
    Ok(Value::Str(bl_apis::config::resolve_url(service, default)))
}

fn builtin_api_key(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "api_key")?;
    Ok(bl_apis::client::api_key_variable(name).map_or(Value::Nil, Value::Str))
}

/// `api_check(answer, service, what, paths)`: nil when every dotted path is
/// present and not nil, otherwise the error a client raises for an answer without them.
fn builtin_api_check(args: Vec<Value>) -> Result<Value> {
    let service = require_str(&args[1], "api_check")?;
    let what = require_str(&args[2], "api_check")?;
    let paths = list_of_str_refs(require_list(&args[3], "api_check")?, "api_check")?;
    let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
    let json = crate::json::value_to_json(&args[0]);
    bl_apis::client::require_fields(&json, service, what, &refs).map_err(api_err)?;
    Ok(Value::Nil)
}

/// Convert a serde_json::Value to a BioLang Value.
fn json_to_value(j: &serde_json::Value) -> Value {
    match j {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Str(s.clone()),
        serde_json::Value::Array(arr) => {
            Value::List(arr.iter().map(json_to_value).collect::<Vec<_>>().into())
        }
        serde_json::Value::Object(obj) => {
            let mut map = RecordMap::new();
            for (k, v) in obj {
                map.insert(k.clone(), json_to_value(v));
            }
            Value::Record((map).into())
        }
    }
}

fn list_of_str_refs(list: &[Value], func: &str) -> Result<Vec<String>> {
    list.iter()
        .map(|v| match v {
            Value::Str(s) => Ok(s.clone()),
            other => Err(BioLangError::type_error(
                format!("{func}() list items must be Str, got {}", other.type_of()),
                None,
            )),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// BioContainers builtins
// ---------------------------------------------------------------------------

fn bc_image_uri(img: &bl_apis::biocontainers::ContainerImage) -> String {
    if img.registry_host.is_empty() {
        img.image_name.clone()
    } else {
        format!("{}/{}", img.registry_host, img.image_name)
    }
}

fn bc_tool_to_summary(t: &bl_apis::biocontainers::Tool) -> Value {
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(t.name.clone()));
    rec.insert("description".into(), Value::Str(t.description.clone()));
    rec.insert("organization".into(), Value::Str(t.organization.clone()));
    // Search and the popular list return repository names only; versions come
    // from the detail call. An empty list here therefore means "not fetched",
    // and saying 0 would claim the tool has no versions at all.
    let version_count = if t.versions.is_empty() {
        Value::Nil
    } else {
        Value::Int(t.versions.len() as i64)
    };
    rec.insert("version_count".into(), version_count);
    let latest = t.versions.first();
    rec.insert(
        "latest_version".into(),
        latest
            .map(|v| Value::Str(v.name.clone()))
            .unwrap_or(Value::Nil),
    );
    let latest_image = latest
        .and_then(|v| v.images.first())
        .map(|img| Value::Str(bc_image_uri(img)))
        .unwrap_or(Value::Nil);
    rec.insert("latest_image".into(), latest_image);
    Value::Record((rec).into())
}

fn builtin_biocontainers_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "biocontainers_search")?;
    let limit = if args.len() > 1 {
        require_count(&args[1], "biocontainers_search")? as usize
    } else {
        25
    };
    let tools = api_call(&format!("biocontainers_search(\"{query}\")"), || {
        BIOCONTAINERS.with(|c| c.search(query, limit))
    })?;
    let items: Vec<Value> = tools.iter().map(bc_tool_to_summary).collect();
    Ok(Value::List((items).into()))
}

fn builtin_biocontainers_popular(args: Vec<Value>) -> Result<Value> {
    let limit = if !args.is_empty() {
        require_count(&args[0], "biocontainers_popular")? as usize
    } else {
        20
    };
    let tools = api_call("biocontainers_popular()", || {
        BIOCONTAINERS.with(|c| c.popular(limit))
    })?;
    let items: Vec<Value> = tools.iter().map(bc_tool_to_summary).collect();
    Ok(Value::List((items).into()))
}

fn builtin_biocontainers_info(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "biocontainers_info")?;
    let tool = api_call(&format!("biocontainers_info(\"{name}\")"), || {
        BIOCONTAINERS.with(|c| c.tool_info(name))
    })?;
    Ok(bc_tool_to_info(&tool))
}

fn bc_tool_to_info(tool: &bl_apis::biocontainers::Tool) -> Value {
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(tool.name.clone()));
    rec.insert("description".into(), Value::Str(tool.description.clone()));
    rec.insert("organization".into(), Value::Str(tool.organization.clone()));
    rec.insert(
        "aliases".into(),
        Value::List(
            tool.aliases
                .iter()
                .map(|a| Value::Str(a.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    let versions: Vec<Value> = tool
        .versions
        .iter()
        .map(|v| {
            let mut vm = RecordMap::new();
            vm.insert("version".into(), Value::Str(v.name.clone()));
            let images: Vec<Value> = v
                .images
                .iter()
                .map(|img| {
                    let mut im = RecordMap::new();
                    im.insert("registry".into(), Value::Str(img.registry_host.clone()));
                    im.insert("image".into(), Value::Str(img.image_name.clone()));
                    im.insert("type".into(), Value::Str(img.image_type.clone()));
                    im.insert(
                        "size".into(),
                        img.size.map(|s| Value::Int(s as i64)).unwrap_or(Value::Nil),
                    );
                    Value::Record((im).into())
                })
                .collect();
            vm.insert("images".into(), Value::List((images).into()));
            Value::Record((vm).into())
        })
        .collect();
    rec.insert("versions".into(), Value::List((versions).into()));
    // The summary record from `biocontainers_search` carries these, and the
    // documented examples read them off `biocontainers_info` too. Leaving them
    // off meant every one of those examples died with "no field on record".
    rec.insert(
        "version_count".into(),
        Value::Int(tool.versions.len() as i64),
    );
    rec.insert(
        "latest_version".into(),
        tool.versions
            .first()
            .map(|v| Value::Str(v.name.clone()))
            .unwrap_or(Value::Nil),
    );
    rec.insert(
        "latest_image".into(),
        tool.versions
            .first()
            .and_then(|v| v.images.first())
            .map(|img| Value::Str(bc_image_uri(img)))
            .unwrap_or(Value::Nil),
    );
    Value::Record((rec).into())
}

fn builtin_biocontainers_versions(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "biocontainers_versions")?;
    let versions = api_call(&format!("biocontainers_versions(\"{name}\")"), || {
        BIOCONTAINERS.with(|c| c.tool_versions(name))
    })?;
    let items: Vec<Value> = versions
        .iter()
        .map(|v| {
            let mut vm = RecordMap::new();
            vm.insert("version".into(), Value::Str(v.name.clone()));
            let images: Vec<Value> = v
                .images
                .iter()
                .map(|img| Value::Str(bc_image_uri(img)))
                .collect();
            vm.insert("images".into(), Value::List((images).into()));
            Value::Record((vm).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// Config: api_endpoints()
// ---------------------------------------------------------------------------

fn builtin_api_endpoints() -> Result<Value> {
    use bl_apis::config::resolve_url;
    let mut rec = RecordMap::new();
    rec.insert(
        "ncbi".into(),
        Value::Str(resolve_url(
            "ncbi",
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
        )),
    );
    rec.insert(
        "ensembl".into(),
        Value::Str(resolve_url("ensembl", "https://rest.ensembl.org")),
    );
    rec.insert(
        "uniprot".into(),
        Value::Str(resolve_url("uniprot", "https://rest.uniprot.org")),
    );
    rec.insert(
        "ucsc".into(),
        Value::Str(resolve_url("ucsc", "https://api.genome.ucsc.edu")),
    );
    rec.insert(
        "biomart".into(),
        Value::Str(resolve_url(
            "biomart",
            "https://www.ensembl.org/biomart/martservice",
        )),
    );
    rec.insert(
        "kegg".into(),
        Value::Str(resolve_url("kegg", "https://rest.kegg.jp")),
    );
    rec.insert(
        "string_db".into(),
        Value::Str(resolve_url("string_db", "https://string-db.org/api")),
    );
    rec.insert(
        "pdb_data".into(),
        Value::Str(resolve_url(
            "pdb_data",
            "https://data.rcsb.org/rest/v1/core",
        )),
    );
    rec.insert(
        "pdb_search".into(),
        Value::Str(resolve_url(
            "pdb_search",
            "https://search.rcsb.org/rcsbsearch/v2/query",
        )),
    );
    rec.insert(
        "reactome".into(),
        Value::Str(resolve_url(
            "reactome",
            "https://reactome.org/ContentService",
        )),
    );
    rec.insert(
        "go".into(),
        Value::Str(resolve_url("go", "https://www.ebi.ac.uk/QuickGO/services")),
    );
    rec.insert(
        "cosmic".into(),
        Value::Str(resolve_url("cosmic", "https://cancer.sanger.ac.uk/api/v1")),
    );
    rec.insert(
        "ncbi_datasets".into(),
        Value::Str(resolve_url(
            "ncbi_datasets",
            "https://api.ncbi.nlm.nih.gov/datasets/v2",
        )),
    );
    rec.insert(
        "nfcore_catalog".into(),
        Value::Str(resolve_url(
            "nfcore_catalog",
            "https://nf-co.re/pipelines.json",
        )),
    );
    rec.insert(
        "nfcore_github".into(),
        Value::Str(resolve_url("nfcore_github", "https://api.github.com")),
    );
    rec.insert(
        "biocontainers".into(),
        Value::Str(resolve_url("biocontainers", "https://quay.io/api/v1")),
    );
    rec.insert(
        "galaxy_toolshed".into(),
        Value::Str(resolve_url(
            "galaxy_toolshed",
            "https://toolshed.g2.bx.psu.edu",
        )),
    );
    rec.insert(
        "geo".into(),
        Value::Str(resolve_url(
            "ncbi_eutils",
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
        )),
    );
    rec.insert(
        "cbioportal".into(),
        Value::Str(resolve_url("cbioportal", "https://www.cbioportal.org/api")),
    );
    rec.insert(
        "gnomad".into(),
        Value::Str(resolve_url(
            "gnomad",
            "https://gnomad.broadinstitute.org/api",
        )),
    );
    rec.insert(
        "gtex".into(),
        Value::Str(resolve_url("gtex", "https://gtexportal.org/api/v2")),
    );
    rec.insert(
        "opentargets".into(),
        Value::Str(resolve_url(
            "opentargets",
            "https://api.platform.opentargets.org/api/v4/graphql",
        )),
    );
    rec.insert(
        "clinvar".into(),
        Value::Str(resolve_url(
            "ncbi_eutils",
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
        )),
    );
    Ok(Value::Record((rec).into()))
}

// ---------------------------------------------------------------------------
// Utility builtins
// ---------------------------------------------------------------------------

/// `bio_icon(name)` — Return BioIcons search URL and category info for an icon keyword.
fn builtin_bio_icon(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "bio_icon")?;
    let encoded = name.replace(' ', "+");
    let url = format!("https://bioicons.com/?search={encoded}");

    let categories = vec![
        "cell_biology",
        "chemistry",
        "genetics",
        "microbiology",
        "molecular_biology",
        "neuroscience",
        "oncology",
        "organisms",
        "physiology",
        "safety_symbols",
        "tissues",
        "equipment",
    ];

    let mut map = RecordMap::new();
    map.insert("name".into(), Value::Str(name.to_string()));
    map.insert("url".into(), Value::Str(url));
    map.insert(
        "categories".into(),
        Value::List(
            categories
                .into_iter()
                .map(|c| Value::Str(c.into()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert(
        "tip".into(),
        Value::Str("Visit the URL to browse and download SVG icons".into()),
    );
    Ok(Value::Record((map).into()))
}

#[cfg(test)]
mod biocontainers_record_tests {
    use super::*;
    use bl_apis::biocontainers::{ContainerImage, Tool, ToolVersion};

    fn tool(versions: Vec<ToolVersion>) -> Tool {
        Tool {
            id: "samtools".into(),
            name: "samtools".into(),
            description: "Tools for SAM/BAM".into(),
            organization: "biocontainers".into(),
            pulls: 0.0,
            versions,
            aliases: vec![],
        }
    }

    fn version(name: &str) -> ToolVersion {
        ToolVersion {
            id: name.into(),
            name: name.into(),
            meta_version: None,
            images: vec![ContainerImage {
                registry_host: "quay.io".into(),
                image_name: format!("biocontainers/samtools:{name}"),
                image_type: "Docker".into(),
                size: None,
            }],
        }
    }

    fn field(record: &Value, key: &str) -> Value {
        match record {
            Value::Record(map) => map
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("no field {key}")),
            other => panic!("expected a record, got {other:?}"),
        }
    }

    // Issue #40: a search hit carries no versions because search does not fetch
    // them. Reporting 0 said the tool has none, when samtools has 141.
    #[test]
    fn a_search_hit_without_versions_reports_them_as_not_fetched() {
        let hit = bc_tool_to_summary(&tool(vec![]));
        assert!(matches!(field(&hit, "version_count"), Value::Nil));
        assert!(matches!(field(&hit, "latest_version"), Value::Nil));
        assert!(matches!(field(&hit, "latest_image"), Value::Nil));
    }

    #[test]
    fn a_summary_with_versions_counts_them() {
        let hit = bc_tool_to_summary(&tool(vec![version("1.19"), version("1.18")]));
        assert!(matches!(field(&hit, "version_count"), Value::Int(2)));
        assert!(matches!(field(&hit, "latest_version"), Value::Str(v) if v == "1.19"));
    }

    // Issue #40: every key of a search hit is also on the info record, so code
    // written against one works on the other.
    #[test]
    fn the_info_record_has_every_key_of_a_search_hit() {
        let t = tool(vec![version("1.19")]);
        let (hit, info) = (bc_tool_to_summary(&t), bc_tool_to_info(&t));
        let (Value::Record(hit), Value::Record(info)) = (hit, info) else {
            panic!("expected records");
        };
        for key in hit.keys() {
            assert!(info.contains_key(key), "info lacks {key}");
        }
        assert!(
            matches!(info.get("latest_image"), Some(Value::Str(i)) if i == "quay.io/biocontainers/samtools:1.19")
        );
    }

    // The info call does fetch versions, so there an empty list is a real zero.
    #[test]
    fn the_info_record_counts_zero_versions_as_zero() {
        let info = bc_tool_to_info(&tool(vec![]));
        assert!(matches!(field(&info, "version_count"), Value::Int(0)));
    }
}

#[cfg(test)]
mod stale_summary_tests {
    use super::summarize_stale;

    fn stale(service: &str, age_secs: u64) -> bl_apis::StaleUse {
        bl_apis::StaleUse {
            service: service.into(),
            url: format!("https://{service}/x"),
            age_secs,
            reason: "network error: timed out".into(),
        }
    }

    #[test]
    fn a_run_with_no_cached_answers_says_nothing() {
        assert_eq!(summarize_stale(&[]), None);
    }

    #[test]
    fn the_closing_line_counts_answers_and_names_each_service_once() {
        let line = summarize_stale(&[
            stale("eutils.ncbi.nlm.nih.gov", 3 * 86_400),
            stale("eutils.ncbi.nlm.nih.gov", 3 * 86_400),
            stale("rest.uniprot.org", 7200),
        ])
        .unwrap();
        assert_eq!(
            line,
            concat!(
                "3 answers came from an expired cache because the service could not be reached: ",
                "eutils.ncbi.nlm.nih.gov, 3 days old; rest.uniprot.org, 2 hours old"
            )
        );
        let one = summarize_stale(&[stale("rest.ensembl.org", 120)]).unwrap();
        assert!(one.starts_with("1 answer came"), "{one}");
    }
}

#[cfg(test)]
mod api_request_tests {
    use super::*;

    fn record(pairs: &[(&str, Value)]) -> Value {
        let mut map = RecordMap::new();
        for (k, v) in pairs {
            map.insert(k.to_string(), v.clone());
        }
        Value::Record(map.into())
    }

    #[test]
    fn query_values_are_percent_encoded_and_nil_is_left_out() {
        let query = record(&[
            ("term", Value::Str("BRCA1[sym] AND human".into())),
            ("retmax", Value::Int(5)),
            ("skip", Value::Nil),
        ]);
        let url = url_with_query("https://x.org/esearch", Some(&query), "api_get").unwrap();
        assert!(url.starts_with("https://x.org/esearch?"), "{url}");
        assert!(url.contains("term=BRCA1%5Bsym%5D%20AND%20human"), "{url}");
        assert!(url.contains("retmax=5"), "{url}");
        assert!(!url.contains("skip"), "{url}");
    }

    #[test]
    fn a_url_that_already_has_a_query_is_extended() {
        let query = record(&[(
            "id",
            Value::List(vec![Value::Str("1".into()), Value::Int(2)].into()),
        )]);
        let url = url_with_query("https://x.org/a?db=gene", Some(&query), "api_get").unwrap();
        assert_eq!(url, "https://x.org/a?db=gene&id=1%2C2");
        assert_eq!(
            url_with_query("https://x.org/a", None, "api_get").unwrap(),
            "https://x.org/a"
        );
    }

    #[test]
    fn unknown_options_and_wrong_answer_kinds_are_errors() {
        let args = vec![
            Value::Str("https://x.org".into()),
            record(&[("retries", Value::Int(1))]),
        ];
        let error = builtin_api_get(args).unwrap_err();
        assert!(
            error.to_string().contains("unknown option retries"),
            "{error}"
        );
        let args = vec![
            Value::Str("https://x.org".into()),
            record(&[("as", Value::Str("xml".into()))]),
        ];
        let error = builtin_api_get(args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("\"json\", \"text\" or \"fasta\""),
            "{error}"
        );
    }

    #[test]
    fn url_encode_keeps_unreserved_characters_and_encodes_the_rest_as_utf8() {
        let encoded =
            call_apis_builtin("url_encode", vec![Value::Str("a b/é~_.-".into())]).unwrap();
        assert_eq!(encoded, Value::Str("a%20b%2F%C3%A9~_.-".into()));
    }

    #[test]
    fn a_timeout_must_be_a_positive_number_of_seconds() {
        let args = vec![
            Value::Str("https://x.org".into()),
            record(&[("timeout", Value::Int(0))]),
        ];
        let error = builtin_api_get(args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("timeout must be a positive number of seconds"),
            "{error}"
        );
    }

    #[test]
    fn a_nil_query_adds_nothing() {
        assert_eq!(
            url_with_query("https://x.org/a", Some(&Value::Nil), "api_get").unwrap(),
            "https://x.org/a"
        );
    }

    #[test]
    fn the_progress_line_names_the_host() {
        assert_eq!(
            url_host("https://rest.ensembl.org/lookup/id/X?a=1"),
            "rest.ensembl.org"
        );
        assert_eq!(
            url_host("eutils.ncbi.nlm.nih.gov"),
            "eutils.ncbi.nlm.nih.gov"
        );
    }

    #[test]
    fn api_check_raises_the_clients_error() {
        let answer = record(&[("result", Value::Nil)]);
        let args = vec![
            answer,
            Value::Str("NCBI".into()),
            Value::Str("summaries".into()),
            Value::List(vec![Value::Str("result".into())].into()),
        ];
        let error = builtin_api_check(args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("NCBI's answer for summaries has no result"),
            "{error}"
        );
    }
}

#[cfg(test)]
mod apis_autoload_tests {
    use crate::interpreter::{Interpreter, APIS_EXPORTS};
    use bl_core::span::Span;
    use bl_core::value::Value;

    #[test]
    fn the_package_is_compiled_in_with_its_function_names() {
        assert!(APIS_EXPORTS.contains(&"ncbi_gene"));
        assert!(APIS_EXPORTS.contains(&"uniprot_entry"));
        assert!(
            APIS_EXPORTS.windows(2).all(|pair| pair[0] < pair[1]),
            "sorted"
        );
    }

    #[test]
    fn a_package_function_is_found_without_an_import() {
        let mut interp = Interpreter::new();
        // The package's own function, written in BioLang, not a builtin.
        let found = interp.autoload("ncbi_gene", Span::default());
        assert!(matches!(found, Some(Value::Function(_))), "{found:?}");
        // A name the package does not define is left alone.
        assert!(interp
            .autoload("not_a_package_function", Span::default())
            .is_none());
    }
}

#[cfg(test)]
mod apis_copy_tests {
    use crate::interpreter::{apis_copy_is_older, APIS_VERSION};

    /// A copy of the package at `version`, and the path its entry resolves to.
    fn installed(version: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path().join("apis");
        std::fs::create_dir_all(pkg.join("src")).unwrap();
        std::fs::write(
            pkg.join("biolang.toml"),
            format!("[package]\nname = \"apis\"\nversion = \"{version}\"\n"),
        )
        .unwrap();
        std::fs::write(pkg.join("src/mod.bl"), "").unwrap();
        let entry = pkg.join("src/mod.bl");
        (dir, entry)
    }

    #[test]
    fn an_installed_copy_is_passed_over_only_when_it_is_older() {
        assert!(!APIS_VERSION.is_empty());
        let (_old, old_entry) = installed("0.0.1");
        assert!(apis_copy_is_older("apis", &old_entry));
        assert!(apis_copy_is_older("apis/src/ncbi", &old_entry));
        let (_same, same_entry) = installed(APIS_VERSION);
        assert!(!apis_copy_is_older("apis", &same_entry));
        let (_new, new_entry) = installed("99.0.0");
        assert!(!apis_copy_is_older("apis", &new_entry));
        // Another package is never second-guessed.
        assert!(!apis_copy_is_older("statistics", &old_entry));
    }
}
