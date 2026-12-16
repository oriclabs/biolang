use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};
use std::io::Write;
use std::sync::OnceLock;

/// Shared HTTP agent for all bl-runtime HTTP operations. The proxy
/// (`https_proxy`, `http_proxy`, `all_proxy`, `no_proxy`, user:pass@host:port
/// accepted) and the trusted certificates are `bl_apis::net`'s.
pub(crate) fn shared_agent() -> &'static bl_apis::net::Agent {
    static AGENT: OnceLock<bl_apis::net::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let timeout = std::time::Duration::from_secs(30);
        // Each redirect is put to the policy before it is followed, so an
        // allowed host cannot hand the request on to one that is not.
        bl_apis::client::with_checked_redirects(
            |builder| builder.timeout(timeout).user_agent("biolang/0.1"),
            timeout,
            crate::policy::guard_api_request,
        )
    })
}

/// Returns the list of (name, arity) for all HTTP builtins.
pub fn http_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("http_get", Arity::Range(1, 2)),
        ("http_post", Arity::Range(2, 3)),
        ("download", Arity::Range(1, 2)),
        ("unzip", Arity::Range(2, 3)),
        ("upload", Arity::Range(2, 3)),
        ("ref_genome", Arity::Range(1, 2)),
        ("bio_fetch", Arity::Range(1, 2)),
        ("bio_sources", Arity::Range(0, 1)),
        ("package_update", Arity::Range(1, 2)),
        ("package_version", Arity::Exact(1)),
    ]
}

/// Check if a name is a known HTTP builtin.
pub fn is_http_builtin(name: &str) -> bool {
    matches!(
        name,
        "http_get"
            | "http_post"
            | "download"
            | "unzip"
            | "upload"
            | "ref_genome"
            | "bio_fetch"
            | "bio_sources"
            | "package_update"
            | "package_version"
    )
}

/// Execute an HTTP builtin by name.
pub fn call_http_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "http_get" => builtin_http_get(args),
        "http_post" => builtin_http_post(args),
        "download" => builtin_download(args),
        "unzip" => builtin_unzip(args),
        "upload" => builtin_upload(args),
        "ref_genome" => builtin_ref_genome(args),
        "bio_fetch" => builtin_bio_fetch(args),
        "bio_sources" => builtin_bio_sources(args),
        "package_update" => builtin_package_update(args),
        "package_version" => builtin_package_version(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown http builtin '{name}'"),
            None,
        )),
    }
}

// ---------------------------------------------------------------------------
// Packages from the BioLang Registry
// ---------------------------------------------------------------------------

/// package_update(name, version?): installs the newest release of a package
/// from the BioLang Registry, or the release `version` (which may be older:
/// that is how a release with a fault is rolled back), into
/// ~/.biolang/packages, checking the manifest's signature and every file's
/// SHA-256. Returns package_version's record with `changed`: false when that
/// release was already installed. Scripts already running keep the copy they
/// imported; the next session imports the new one.
fn builtin_package_update(args: Vec<Value>) -> Result<Value> {
    let given = require_str(&args[0], "package_update")?;
    if given.contains('@') {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "package_update() takes the version apart: package_update(\"{}\", \"{}\")",
                given.split('@').next().unwrap_or(given),
                given.split('@').nth(1).unwrap_or("")
            ),
            None,
        ));
    }
    let name = package_folder_name(given, "package_update")?;
    let spec = match args.get(1) {
        None | Some(Value::Nil) => given.to_string(),
        Some(Value::Str(version)) => {
            if version.contains('@') {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("package_update() version '{version}' should be a version number such as 1.10.1"),
                    None,
                ));
            }
            // A release older than the apis built in would be installed and
            // never imported: refused, rather than reported as done.
            let builtin = crate::interpreter::APIS_VERSION;
            if name == "apis"
                && !builtin.is_empty()
                && crate::interpreter::version_parts(version)
                    < crate::interpreter::version_parts(builtin)
            {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "apis {version} is older than the apis {builtin} built into this \
                         BioLang, which imports use instead; nothing was installed"
                    ),
                    None,
                ));
            }
            format!("{given}@{version}")
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "package_update() version must be Str or nil, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    // The host's policy decides where files may go; the registry's requests
    // are checked against it as any other (registry::http_get).
    let packages = crate::package::packages_dir();
    crate::policy::check_write_path("package_update", &packages.display().to_string())?;
    let (_, _, changed) = crate::registry::install_package(&spec, &packages, None, false)
        .map_err(|message| BioLangError::runtime(ErrorKind::IOError, message, None))?;
    let mut record = package_version_record(name);
    record.insert("changed".into(), Value::Bool(changed));
    Ok(Value::Record(record.into()))
}

/// package_version(name): {name, installed, builtin, used, path}. `installed`
/// is the version in ~/.biolang/packages (nil when there is none), `builtin`
/// the version compiled into this BioLang (the `apis` package only), and
/// `used` the one an import gets: the installed copy, unless it is older than
/// the built-in one.
fn builtin_package_version(args: Vec<Value>) -> Result<Value> {
    let given = require_str(&args[0], "package_version")?;
    let name = package_folder_name(given, "package_version")?;
    Ok(Value::Record(package_version_record(name).into()))
}

/// The folder under ~/.biolang/packages that `given` names: "apis" for
/// "apis" or "oriclabs/apis". Anything else ("..", "a/b/c", an absolute
/// path) is an error, so a name cannot point outside the packages folder.
fn package_folder_name<'a>(given: &'a str, function: &str) -> Result<&'a str> {
    let invalid =
        |message: String| BioLangError::type_error(format!("{function}(): {message}"), None);
    let name = match given.split_once('/') {
        Some((publisher, name)) if !name.contains('/') => {
            crate::package::validate_package_name(publisher).map_err(invalid)?;
            name
        }
        Some(_) => {
            return Err(invalid(format!(
                "takes a package name such as \"apis\" or \"oriclabs/apis\", not '{given}'"
            )))
        }
        None => given,
    };
    crate::package::validate_package_name(name).map_err(invalid)?;
    Ok(name)
}

fn package_version_record(name: &str) -> RecordMap {
    let dir = crate::package::packages_dir().join(name);
    let installed = crate::package::read_manifest(&dir)
        .ok()
        .map(|manifest| manifest.package.version);
    let builtin = (name == "apis" && !crate::interpreter::APIS_VERSION.is_empty())
        .then(|| crate::interpreter::APIS_VERSION.to_string());
    let used = match (&installed, &builtin) {
        (Some(have), Some(own))
            if crate::interpreter::version_parts(have) < crate::interpreter::version_parts(own) =>
        {
            Some(own.clone())
        }
        (Some(have), _) => Some(have.clone()),
        (None, own) => own.clone(),
    };
    let text = |value: Option<String>| value.map(Value::Str).unwrap_or(Value::Nil);
    let mut record = RecordMap::new();
    record.insert("name".into(), Value::Str(name.to_string()));
    record.insert("installed".into(), text(installed.clone()));
    record.insert("builtin".into(), text(builtin));
    record.insert("used".into(), text(used));
    record.insert(
        "path".into(),
        text(installed.map(|_| dir.display().to_string())),
    );
    record
}

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn apply_headers(mut req: ureq::Request, headers: &RecordMap) -> Result<ureq::Request> {
    for (key, val) in headers {
        match val {
            Value::Str(v) => {
                req = req.set(key, v);
            }
            other => {
                req = req.set(key, &format!("{other}"));
            }
        }
    }
    Ok(req)
}

fn extract_headers(val: &Value, func: &str) -> Result<RecordMap> {
    match val {
        Value::Record(m) | Value::Map(m) => Ok((m).as_ref().clone()),
        other => Err(BioLangError::type_error(
            format!("{func}() headers must be Record, got {}", other.type_of()),
            None,
        )),
    }
}

/// The most an answer read as text may hold, as ureq's `into_string`.
const MAX_TEXT_BYTES: usize = 10 * 1024 * 1024;

/// A text answer that is still gzip after the transfer's own `gzip` was undone.
/// UniProt compresses twice when asked with `Accept-Encoding: gzip`, which
/// ureq sends: its FASTA and JSON came back as compressed bytes. Text never
/// starts with gzip's 1f 8b (0x8b cannot start a UTF-8 character), so a body
/// declared as text, JSON or XML that does is unpacked; a gzip file served as
/// such (application/gzip, octet-stream) is left alone, as is anything that
/// does not unpack.
fn unwrap_gzip_text(bytes: Vec<u8>, content_type: &str) -> Vec<u8> {
    let textual = content_type.starts_with("text/")
        || content_type.contains("json")
        || content_type.contains("xml");
    if !textual || !bytes.starts_with(&[0x1f, 0x8b]) {
        return bytes;
    }
    let mut out = Vec::new();
    let unpacked = std::io::Read::read_to_end(
        &mut std::io::Read::take(
            flate2::read::MultiGzDecoder::new(&bytes[..]),
            (MAX_TEXT_BYTES + 1) as u64,
        ),
        &mut out,
    );
    match unpacked {
        Ok(_) if out.len() <= MAX_TEXT_BYTES => out,
        _ => bytes,
    }
}

fn response_to_value(resp: ureq::Response) -> Result<Value> {
    let status = resp.status();
    let mut resp_headers = RecordMap::new();
    for name in resp.headers_names() {
        if let Some(val) = resp.header(&name) {
            resp_headers.insert(name, Value::Str(val.to_string()));
        }
    }
    let content_type = resp.content_type().to_ascii_lowercase();
    let read_error = |e: std::io::Error| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("failed to read response body: {e}"),
            None,
        )
    };
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(resp.into_reader(), (MAX_TEXT_BYTES + 1) as u64),
        &mut bytes,
    )
    .map_err(read_error)?;
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(read_error(std::io::Error::other(
            "response too big for into_string",
        )));
    }
    let body = String::from_utf8_lossy(&unwrap_gzip_text(bytes, &content_type)).into_owned();

    let mut rec = RecordMap::new();
    rec.insert("status".to_string(), Value::Int(status as i64));
    rec.insert("body".to_string(), Value::Str(body));
    rec.insert("headers".to_string(), Value::Record((resp_headers).into()));
    Ok(Value::Record((rec).into()))
}

fn builtin_http_get(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "http_get")?;
    let mut req = shared_agent().get(url);

    if args.len() > 1 {
        let headers = extract_headers(&args[1], "http_get")?;
        req = apply_headers(req, &headers)?;
    }

    let resp = req.call().map_err(|e| {
        BioLangError::runtime(ErrorKind::IOError, format!("http_get() failed: {e}"), None)
    })?;

    response_to_value(resp)
}

fn builtin_http_post(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "http_post")?;
    let body = require_str(&args[1], "http_post")?;
    let mut req = shared_agent().post(url);

    if args.len() > 2 {
        let headers = extract_headers(&args[2], "http_post")?;
        req = apply_headers(req, &headers)?;
    }

    let resp = req.send_string(body).map_err(|e| {
        BioLangError::runtime(ErrorKind::IOError, format!("http_post() failed: {e}"), None)
    })?;

    response_to_value(resp)
}

/// unzip(archive, dest, prefix?) -> List<Str>
///
/// Extract members of a zip archive into `dest`, returning the paths written.
/// With `prefix`, only members whose name starts with it are extracted, and
/// they land in `dest` under their base name rather than their archive path.
///
/// This exists because `download` could fetch an archive and nothing could open
/// it. The single-cell teaching dataset is a 3.2 GB zip of which about 90 MB is
/// wanted, so "fetch the data" needed Python for the one step BioLang lacked.
///
/// Zip keeps its index at the end of the file, so selective extraction still
/// requires the whole archive locally; this does not stream from a URL.
#[cfg(all(not(target_arch = "wasm32"), feature = "native"))]
fn builtin_unzip(args: Vec<Value>) -> Result<Value> {
    unzip_within(args, MAX_ARCHIVE_BYTES)
}

/// `unzip`, writing at most `allowance` bytes in all.
#[cfg(all(not(target_arch = "wasm32"), feature = "native"))]
fn unzip_within(args: Vec<Value>, allowance: u64) -> Result<Value> {
    let archive_path = require_str(&args[0], "unzip")?;
    let dest = require_str(&args[1], "unzip")?;
    let prefix = if args.len() > 2 {
        require_str(&args[2], "unzip")?
    } else {
        ""
    };

    let file = std::fs::File::open(&archive_path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("unzip(): cannot open {archive_path}: {e}"),
            None,
        )
    })?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("unzip(): {archive_path} is not a readable zip: {e}"),
            None,
        )
    })?;

    std::fs::create_dir_all(&dest).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("unzip(): cannot create {dest}: {e}"),
            None,
        )
    })?;

    let mut written = Vec::new();
    let mut remaining = allowance;
    for i in 0..archive.len() {
        let mut member = archive.by_index(i).map_err(|e| {
            BioLangError::runtime(ErrorKind::IOError, format!("unzip(): {e}"), None)
        })?;
        let name = member.name().to_string();
        if member.is_dir() || (!prefix.is_empty() && !name.starts_with(prefix)) {
            continue;
        }
        // Never write outside dest: a crafted archive can carry ".." segments.
        let leaf = std::path::Path::new(&name)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if leaf.is_empty() {
            continue;
        }
        let out_path = std::path::Path::new(&dest).join(&leaf);
        // What is left of the allowance, not a fresh one per member: many
        // members each under a per-member limit could still fill the disk.
        let copied = copy_capped(&mut member, &out_path, remaining).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("unzip(): extracting {name} to {}: {e}", out_path.display()),
                None,
            )
        })?;
        remaining -= copied;
        written.push(Value::Str(out_path.to_string_lossy().to_string()));
    }

    Ok(Value::List(written.into()))
}

#[cfg(any(target_arch = "wasm32", not(feature = "native")))]
fn builtin_unzip(_args: Vec<Value>) -> Result<Value> {
    Err(BioLangError::runtime(
        ErrorKind::RuntimeError,
        "unzip() needs the native build",
        None,
    ))
}

fn builtin_download(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "download")?;
    // If no path given, save to ~/.biolang/downloads/<filename>
    let path_owned: String;
    let path = if args.len() > 1 {
        require_str(&args[1], "download")?
    } else {
        let filename = crate::transfer::filename_from_url(url);
        // Asked before the folder is made: a refused download leaves nothing.
        crate::policy::check_write_path(
            "download()",
            &format!("{}/{filename}", data_dir_path("downloads")),
        )?;
        let dir = default_data_dir("downloads");
        path_owned = format!("{dir}/{filename}");
        &path_owned
    };

    download_with_progress(url, path, "download")
}

/// Default data directory under ~/.biolang/<subdir>/
/// Where `subdir` of the data folder is, without creating it.
fn data_dir_path(subdir: &str) -> String {
    let base = std::env::var("BIOLANG_DATA_DIR").unwrap_or_else(|_| {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        format!("{home}/.biolang")
    });
    format!("{base}/{subdir}")
}

fn default_data_dir(subdir: &str) -> String {
    let dir = data_dir_path(subdir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// The most one archive may unpack to, all members together. Far above any
/// reference genome or index, and low enough that a few kilobytes of zip
/// cannot fill a disk.
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024 * 1024;

/// Copy `reader` to a new file at `out_path`, stopping with an error (and no
/// file) once more than `limit` bytes have come out of it. Streams, so the
/// member is never held in memory.
fn copy_capped(
    reader: &mut impl std::io::Read,
    out_path: &std::path::Path,
    limit: u64,
) -> std::io::Result<u64> {
    let mut file = std::fs::File::create(out_path)?;
    let copied = std::io::copy(
        &mut std::io::Read::take(&mut *reader, limit.saturating_add(1)),
        &mut file,
    )?;
    drop(file);
    if copied > limit {
        let _ = std::fs::remove_file(out_path);
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("it unpacks to more than {limit} bytes"),
        ));
    }
    Ok(copied)
}

fn download_with_progress(url: &str, path: &str, func: &str) -> Result<Value> {
    // The destination may have been chosen here rather than by the script
    // (one-argument `download`), so the builtin gate never saw it.
    if func == "download" {
        crate::policy::check_write_path("download()", path)?;
    }
    // `bio_fetch` and `ref_genome` choose the address themselves, so the gate
    // on the builtin's arguments never saw it.
    crate::policy::check_request(url)?;
    // The file as the server holds it: with gzip allowed, a server may
    // compress it for the transfer, and ureq would write it unpacked (a .gz
    // saved uncompressed) or, where the server compresses twice (UniProt),
    // still compressed.
    let resp = shared_agent()
        .get(url)
        .set("Accept-Encoding", "identity")
        .call()
        .map_err(|e| {
            BioLangError::runtime(ErrorKind::IOError, format!("{func}() failed: {e}"), None)
        })?;

    // Get content-length for progress
    let total: Option<u64> = resp.header("content-length").and_then(|s| s.parse().ok());

    let mut file = std::fs::File::create(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}() cannot create file: {e}"),
            None,
        )
    })?;

    let mut reader = resp.into_reader();
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    let mut last_print: u64 = 0;

    loop {
        let n = std::io::Read::read(&mut reader, &mut buf).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("{func}() read error: {e}"),
                None,
            )
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("{func}() write error: {e}"),
                None,
            )
        })?;
        downloaded += n as u64;

        // Print progress every 1MB
        if downloaded - last_print >= 1_048_576 {
            last_print = downloaded;
            if let Some(total) = total {
                let pct = (downloaded as f64 / total as f64 * 100.0) as u32;
                let mb_done = downloaded as f64 / 1_048_576.0;
                let mb_total = total as f64 / 1_048_576.0;
                eprint!("\r  {func}: {mb_done:.1} / {mb_total:.1} MB ({pct}%)  ");
            } else {
                let mb = downloaded as f64 / 1_048_576.0;
                eprint!("\r  {func}: {mb:.1} MB downloaded  ");
            }
        }
    }

    // Clear progress line
    if last_print > 0 {
        let size = format_bytes(downloaded);
        eprintln!("\r  {func}: {path} ({size})                    ");
    }

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(path.to_string()));
    rec.insert("size".to_string(), Value::Int(downloaded as i64));
    rec.insert("url".to_string(), Value::Str(url.to_string()));
    Ok(Value::Record((rec).into()))
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1_048_576 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1_073_741_824 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{:.2} GB", bytes as f64 / 1_073_741_824.0)
    }
}

fn builtin_upload(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "upload")?;
    let url = require_str(&args[1], "upload")?;

    bl_core::memory::ensure_file(path, "upload()")?;
    let content = std::fs::read(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("upload() cannot read file: {e}"),
            None,
        )
    })?;
    let size = content.len();

    let mut req = shared_agent().put(url);
    if args.len() > 2 {
        let headers = extract_headers(&args[2], "upload")?;
        req = apply_headers(req, &headers)?;
    }

    let resp = req
        .set("content-type", "application/octet-stream")
        .send_bytes(&content)
        .map_err(|e| {
            BioLangError::runtime(ErrorKind::IOError, format!("upload() failed: {e}"), None)
        })?;

    let status = resp.status();
    let body = resp.into_string().unwrap_or_default();

    let mut rec = RecordMap::new();
    rec.insert("status".to_string(), Value::Int(status as i64));
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("body".to_string(), Value::Str(body));
    Ok(Value::Record((rec).into()))
}

// ── Reference Genome Downloads ──────────────────────────────────

const REF_GENOMES: &[(&str, &str, &str)] = &[
    // (name, url, description)
    ("hg38", "https://hgdownload.soe.ucsc.edu/goldenPath/hg38/bigZips/hg38.fa.gz",
     "Human GRCh38/hg38"),
    ("grch38", "https://hgdownload.soe.ucsc.edu/goldenPath/hg38/bigZips/hg38.fa.gz",
     "Human GRCh38/hg38"),
    ("hg19", "https://hgdownload.soe.ucsc.edu/goldenPath/hg19/bigZips/hg19.fa.gz",
     "Human GRCh37/hg19"),
    ("grch37", "https://hgdownload.soe.ucsc.edu/goldenPath/hg19/bigZips/hg19.fa.gz",
     "Human GRCh37/hg19"),
    ("t2t", "https://s3-us-west-2.amazonaws.com/human-pangenomics/T2T/CHM13/assemblies/analysis_set/chm13v2.0.fa.gz",
     "T2T-CHM13 v2.0"),
    ("chm13", "https://s3-us-west-2.amazonaws.com/human-pangenomics/T2T/CHM13/assemblies/analysis_set/chm13v2.0.fa.gz",
     "T2T-CHM13 v2.0"),
    ("mm39", "https://hgdownload.soe.ucsc.edu/goldenPath/mm39/bigZips/mm39.fa.gz",
     "Mouse GRCm39/mm39"),
    ("mm10", "https://hgdownload.soe.ucsc.edu/goldenPath/mm10/bigZips/mm10.fa.gz",
     "Mouse GRCm38/mm10"),
    ("dm6", "https://hgdownload.soe.ucsc.edu/goldenPath/dm6/bigZips/dm6.fa.gz",
     "Drosophila dm6"),
    ("ce11", "https://hgdownload.soe.ucsc.edu/goldenPath/ce11/bigZips/ce11.fa.gz",
     "C. elegans ce11"),
    ("danrer11", "https://hgdownload.soe.ucsc.edu/goldenPath/danRer11/bigZips/danRer11.fa.gz",
     "Zebrafish GRCz11"),
    ("saccer3", "https://hgdownload.soe.ucsc.edu/goldenPath/sacCer3/bigZips/sacCer3.fa.gz",
     "S. cerevisiae sacCer3"),
];

fn builtin_ref_genome(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "ref_genome")?;
    let name_lower = name.to_lowercase();

    // If name is "list", show available genomes
    if name_lower == "list" {
        let items: Vec<Value> = REF_GENOMES
            .iter()
            .map(|(name, _url, desc)| {
                let mut rec = RecordMap::new();
                rec.insert("name".to_string(), Value::Str(name.to_string()));
                rec.insert("description".to_string(), Value::Str(desc.to_string()));
                Value::Record((rec).into())
            })
            .collect();
        // Deduplicate by name
        let mut seen = std::collections::HashSet::new();
        let items: Vec<Value> = items
            .into_iter()
            .filter(|v| {
                if let Value::Record(r) = v {
                    if let Some(Value::Str(n)) = r.get("name") {
                        return seen.insert(n.clone());
                    }
                }
                true
            })
            .collect();
        return Ok(Value::List((items).into()));
    }

    // Find the genome
    let entry = REF_GENOMES
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(&name_lower));

    let (_, url, desc) = match entry {
        Some(e) => e,
        None => {
            let available: Vec<&str> = REF_GENOMES.iter().map(|(n, _, _)| *n).collect();
            return Err(BioLangError::runtime(
                ErrorKind::NameError,
                format!(
                    "unknown reference genome '{}'. Available: {}. Use ref_genome(\"list\") to see all.",
                    name,
                    available.join(", ")
                ),
                None,
            ));
        }
    };

    // Determine output path
    let dest = if args.len() > 1 {
        require_str(&args[1], "ref_genome")?.to_string()
    } else {
        let dir = default_data_dir("genomes");
        format!("{dir}/{name_lower}.fa.gz")
    };

    // Check if already downloaded
    if std::path::Path::new(&dest).exists() {
        let meta = std::fs::metadata(&dest).ok();
        let size = meta.map(|m| m.len()).unwrap_or(0);
        if size > 0 {
            eprintln!(
                "  ref_genome: {name_lower} already exists at {dest} ({})",
                format_bytes(size)
            );
            let mut rec = RecordMap::new();
            rec.insert("path".to_string(), Value::Str(dest));
            rec.insert("name".to_string(), Value::Str(name_lower));
            rec.insert("description".to_string(), Value::Str(desc.to_string()));
            rec.insert("cached".to_string(), Value::Bool(true));
            return Ok(Value::Record((rec).into()));
        }
    }

    eprintln!("  ref_genome: downloading {desc} → {dest}");
    let result = download_with_progress(url, &dest, "ref_genome")?;

    // Enrich with genome info
    if let Value::Record(mut rec) = result {
        let rec_mut = std::sync::Arc::make_mut(&mut rec);
        rec_mut.insert("name".to_string(), Value::Str(name_lower));
        rec_mut.insert("description".to_string(), Value::Str(desc.to_string()));
        rec_mut.insert("cached".to_string(), Value::Bool(false));
        Ok(Value::Record(rec))
    } else {
        Ok(result)
    }
}

// ── bio_fetch / bio_sources ─────────────────────────────────────

/// Curated registry of common bioinformatics data sources.
/// (shortcut_name, url, category, description, filename_override)
const BIO_SOURCES: &[(&str, &str, &str, &str, &str)] = &[
    // ── Reference Genomes ───────────────────────────────────────
    ("hg38",       "https://hgdownload.soe.ucsc.edu/goldenPath/hg38/bigZips/hg38.fa.gz",
     "genome", "Human GRCh38/hg38 reference", "hg38.fa.gz"),
    ("hg19",       "https://hgdownload.soe.ucsc.edu/goldenPath/hg19/bigZips/hg19.fa.gz",
     "genome", "Human GRCh37/hg19 reference", "hg19.fa.gz"),
    ("t2t",        "https://s3-us-west-2.amazonaws.com/human-pangenomics/T2T/CHM13/assemblies/analysis_set/chm13v2.0.fa.gz",
     "genome", "T2T-CHM13 v2.0 telomere-to-telomere", "chm13v2.0.fa.gz"),
    ("mm39",       "https://hgdownload.soe.ucsc.edu/goldenPath/mm39/bigZips/mm39.fa.gz",
     "genome", "Mouse GRCm39/mm39 reference", "mm39.fa.gz"),
    ("mm10",       "https://hgdownload.soe.ucsc.edu/goldenPath/mm10/bigZips/mm10.fa.gz",
     "genome", "Mouse GRCm38/mm10 reference", "mm10.fa.gz"),
    ("dm6",        "https://hgdownload.soe.ucsc.edu/goldenPath/dm6/bigZips/dm6.fa.gz",
     "genome", "Drosophila melanogaster dm6", "dm6.fa.gz"),
    ("ce11",       "https://hgdownload.soe.ucsc.edu/goldenPath/ce11/bigZips/ce11.fa.gz",
     "genome", "C. elegans ce11", "ce11.fa.gz"),
    ("danrer11",   "https://hgdownload.soe.ucsc.edu/goldenPath/danRer11/bigZips/danRer11.fa.gz",
     "genome", "Zebrafish GRCz11", "danRer11.fa.gz"),
    ("saccer3",    "https://hgdownload.soe.ucsc.edu/goldenPath/sacCer3/bigZips/sacCer3.fa.gz",
     "genome", "S. cerevisiae sacCer3", "sacCer3.fa.gz"),
    ("e_coli",     "https://ftp.ncbi.nlm.nih.gov/genomes/all/GCF/000/005/845/GCF_000005845.2_ASM584v2/GCF_000005845.2_ASM584v2_genomic.fna.gz",
     "genome", "E. coli K-12 MG1655", "e_coli_k12.fa.gz"),

    // ── Gene Annotations ────────────────────────────────────────
    ("gencode_human", "https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_human/release_46/gencode.v46.annotation.gtf.gz",
     "annotation", "GENCODE v46 human gene annotation (GTF)", "gencode.v46.gtf.gz"),
    ("gencode_mouse", "https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_mouse/release_M35/gencode.vM35.annotation.gtf.gz",
     "annotation", "GENCODE vM35 mouse gene annotation (GTF)", "gencode.vM35.gtf.gz"),
    ("refseq_hg38", "https://ftp.ncbi.nlm.nih.gov/genomes/refseq/vertebrate_mammalian/Homo_sapiens/annotation_releases/GCF_000001405.40-RS_2024_08/GCF_000001405.40_GRCh38.p14_genomic.gff.gz",
     "annotation", "NCBI RefSeq GRCh38 annotation (GFF3)", "refseq_hg38.gff.gz"),

    // ── Transcriptomes (for Salmon/Kallisto) ────────────────────
    ("gencode_transcripts", "https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_human/release_46/gencode.v46.transcripts.fa.gz",
     "transcriptome", "GENCODE v46 human transcripts (cDNA)", "gencode.v46.transcripts.fa.gz"),
    ("gencode_mouse_transcripts", "https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_mouse/release_M35/gencode.vM35.transcripts.fa.gz",
     "transcriptome", "GENCODE vM35 mouse transcripts (cDNA)", "gencode.vM35.transcripts.fa.gz"),

    // ── Variant Databases ───────────────────────────────────────
    ("dbsnp",      "https://ftp.ncbi.nih.gov/snp/latest_release/VCF/GCF_000001405.40.gz",
     "variants", "dbSNP latest (GRCh38) VCF", "dbsnp_latest.vcf.gz"),
    ("dbsnp_index", "https://ftp.ncbi.nih.gov/snp/latest_release/VCF/GCF_000001405.40.gz.tbi",
     "variants", "dbSNP latest tabix index", "dbsnp_latest.vcf.gz.tbi"),
    ("clinvar",    "https://ftp.ncbi.nlm.nih.gov/pub/clinvar/vcf_GRCh38/clinvar.vcf.gz",
     "variants", "ClinVar GRCh38 VCF (latest)", "clinvar_grch38.vcf.gz"),
    ("clinvar_index", "https://ftp.ncbi.nlm.nih.gov/pub/clinvar/vcf_GRCh38/clinvar.vcf.gz.tbi",
     "variants", "ClinVar GRCh38 tabix index", "clinvar_grch38.vcf.gz.tbi"),
    ("gnomad_sites", "https://storage.googleapis.com/gcp-public-data--gnomad/release/4.1/vcf/exomes/gnomad.exomes.v4.1.sites.chr22.vcf.bgz",
     "variants", "gnomAD v4.1 exome sites chr22 (example)", "gnomad_exomes_chr22.vcf.bgz"),
    ("cosmic_coding", "https://cancer.sanger.ac.uk/cosmic/file_download/GRCh38/cosmic/v99/VCF/CosmicCodingMuts.vcf.gz",
     "variants", "COSMIC v99 coding mutations (requires key)", "cosmic_coding.vcf.gz"),

    // ── Blacklists & Regions ────────────────────────────────────
    ("blacklist_hg38", "https://github.com/Boyle-Lab/Blacklist/raw/master/lists/hg38-blacklist.v2.bed.gz",
     "regions", "ENCODE blacklist v2 (hg38)", "hg38_blacklist_v2.bed.gz"),
    ("blacklist_hg19", "https://github.com/Boyle-Lab/Blacklist/raw/master/lists/hg19-blacklist.v2.bed.gz",
     "regions", "ENCODE blacklist v2 (hg19)", "hg19_blacklist_v2.bed.gz"),
    ("blacklist_mm10", "https://github.com/Boyle-Lab/Blacklist/raw/master/lists/mm10-blacklist.v2.bed.gz",
     "regions", "ENCODE blacklist v2 (mm10)", "mm10_blacklist_v2.bed.gz"),
    ("centromeres_hg38", "https://hgdownload.soe.ucsc.edu/goldenPath/hg38/database/centromeres.txt.gz",
     "regions", "Centromere locations (hg38)", "hg38_centromeres.txt.gz"),

    // ── Adapter Sequences ───────────────────────────────────────
    ("adapters_illumina", "https://raw.githubusercontent.com/timflutre/trimmomatic/master/adapters/TruSeq3-PE-2.fa",
     "adapters", "Illumina TruSeq3 PE adapters (FASTA)", "TruSeq3-PE-2.fa"),
    ("adapters_nextera", "https://raw.githubusercontent.com/timflutre/trimmomatic/master/adapters/NexteraPE-PE.fa",
     "adapters", "Nextera PE adapters (FASTA)", "NexteraPE-PE.fa"),
    ("adapters_truseq", "https://raw.githubusercontent.com/timflutre/trimmomatic/master/adapters/TruSeq3-SE.fa",
     "adapters", "Illumina TruSeq3 SE adapters (FASTA)", "TruSeq3-SE.fa"),

    // ── Pre-built Indexes ───────────────────────────────────────
    ("bwa_hg38",   "https://genome-idx.s3.amazonaws.com/bt/GRCh38_noalt_as.zip",
     "index", "Bowtie2 hg38 no-alt index (zipped, 3.7 GB)", "GRCh38_noalt_as.zip"),
    ("hisat2_hg38", "https://genome-idx.s3.amazonaws.com/hisat/grch38_snptran.tar.gz",
     "index", "HISAT2 GRCh38 + SNP + transcripts index", "hisat2_grch38_snptran.tar.gz"),

    // ── Test / Example Data ─────────────────────────────────────
    ("test_fastq",  "https://raw.githubusercontent.com/biopython/biopython/biopython-185/Tests/Quality/example.fastq",
     "test", "Small test FASTQ (< 1KB)", "test.fastq"),
    ("test_bam",    "https://raw.githubusercontent.com/samtools/htslib/1.21/test/range.bam",
     "test", "Small test BAM from htslib (13 KB)", "test_range.bam"),
    ("test_vcf",    "https://raw.githubusercontent.com/samtools/htslib/1.21/test/tabix/vcf_file.vcf",
     "test", "Small test VCF from htslib", "test.vcf"),

    // ── Phylogenetics / Taxonomy ────────────────────────────────
    ("taxdump",     "https://ftp.ncbi.nlm.nih.gov/pub/taxonomy/taxdump.tar.gz",
     "taxonomy", "NCBI taxonomy dump (names, nodes, etc.)", "taxdump.tar.gz"),

    // ── Protein ─────────────────────────────────────────────────
    ("uniprot_human", "https://ftp.uniprot.org/pub/databases/uniprot/current_release/knowledgebase/reference_proteomes/Eukaryota/UP000005640/UP000005640_9606.fasta.gz",
     "protein", "UniProt human reference proteome", "uniprot_human.fasta.gz"),
    ("pfam",        "https://ftp.ebi.ac.uk/pub/databases/Pfam/current_release/Pfam-A.hmm.gz",
     "protein", "Pfam-A HMM profiles (latest)", "Pfam-A.hmm.gz"),
];

/// bio_fetch(name, path?) → {path, name, description, cached}
fn builtin_bio_fetch(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "bio_fetch")?;
    let name_lower = name.to_lowercase().replace('-', "_");

    // Special: "list" shows all sources
    if name_lower == "list" {
        return builtin_bio_sources(vec![]);
    }

    // Find in registry
    let entry = BIO_SOURCES
        .iter()
        .find(|(n, _, _, _, _)| n.eq_ignore_ascii_case(&name_lower));

    let (_, url, category, desc, default_filename) = match entry {
        Some(e) => e,
        None => {
            // Suggest close matches
            let mut suggestions: Vec<&str> = BIO_SOURCES
                .iter()
                .filter(|(n, _, _, _, _)| n.contains(&name_lower) || name_lower.contains(*n))
                .map(|(n, _, _, _, _)| *n)
                .collect();
            suggestions.truncate(5);

            let hint = if suggestions.is_empty() {
                "Use bio_fetch(\"list\") or bio_sources() to see all available.".to_string()
            } else {
                format!("Did you mean: {}?", suggestions.join(", "))
            };

            return Err(BioLangError::runtime(
                ErrorKind::NameError,
                format!("unknown data source '{name}'. {hint}"),
                None,
            ));
        }
    };

    // Determine output path
    let dest = if args.len() > 1 {
        require_str(&args[1], "bio_fetch")?.to_string()
    } else {
        let dir = default_data_dir(category);
        format!("{dir}/{default_filename}")
    };

    // Check cache
    if std::path::Path::new(&dest).exists() {
        let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        if size > 0 {
            eprintln!(
                "  bio_fetch: {} already cached at {} ({})",
                name_lower,
                dest,
                format_bytes(size)
            );
            let mut rec = RecordMap::new();
            rec.insert("path".to_string(), Value::Str(dest));
            rec.insert("name".to_string(), Value::Str(name_lower));
            rec.insert("category".to_string(), Value::Str(category.to_string()));
            rec.insert("description".to_string(), Value::Str(desc.to_string()));
            rec.insert("cached".to_string(), Value::Bool(true));
            return Ok(Value::Record((rec).into()));
        }
    }

    eprintln!("  bio_fetch: {desc}");
    let result = download_with_progress(url, &dest, "bio_fetch")?;

    if let Value::Record(mut rec) = result {
        let rec_mut = std::sync::Arc::make_mut(&mut rec);
        rec_mut.insert("name".to_string(), Value::Str(name_lower));
        rec_mut.insert("category".to_string(), Value::Str(category.to_string()));
        rec_mut.insert("description".to_string(), Value::Str(desc.to_string()));
        rec_mut.insert("cached".to_string(), Value::Bool(false));
        Ok(Value::Record(rec))
    } else {
        Ok(result)
    }
}

/// bio_sources(category?) → Table of all available data sources
fn builtin_bio_sources(args: Vec<Value>) -> Result<Value> {
    let filter = if !args.is_empty() {
        match &args[0] {
            Value::Str(s) => Some(s.to_lowercase()),
            _ => None,
        }
    } else {
        None
    };

    use bl_core::value::Table;

    let columns = vec![
        "name".to_string(),
        "category".to_string(),
        "description".to_string(),
    ];

    let rows: Vec<Vec<Value>> = BIO_SOURCES
        .iter()
        .filter(|(_, _, cat, _, _)| {
            filter
                .as_ref()
                .map(|f| cat.contains(f.as_str()))
                .unwrap_or(true)
        })
        .map(|(name, _, cat, desc, _)| {
            vec![
                Value::Str(name.to_string()),
                Value::Str(cat.to_string()),
                Value::Str(desc.to_string()),
            ]
        })
        .collect();

    Ok(Value::Table(Table::new(columns, rows)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_http_builtin() {
        assert!(is_http_builtin("http_get"));
        assert!(is_http_builtin("http_post"));
        assert!(is_http_builtin("download"));
        assert!(!is_http_builtin("http_put"));
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn text_still_gzip_after_the_transfer_is_unpacked() {
        // UniProt's P04637.fasta with Accept-Encoding: gzip (2026-12-17): the
        // body under the transfer's gzip is gzip again.
        let fasta = b">sp|P04637|P53_HUMAN Cellular tumor antigen p53\nMEEPQSDPSV\n";
        for kind in [
            "text/plain;format=fasta",
            "application/json",
            "application/xml",
        ] {
            assert_eq!(
                unwrap_gzip_text(gzip(fasta), kind),
                fasta.to_vec(),
                "{kind}"
            );
        }
        // Plain text, a gzip file served as one, and bytes that only look
        // like gzip are left as they came.
        assert_eq!(
            unwrap_gzip_text(fasta.to_vec(), "text/plain"),
            fasta.to_vec()
        );
        let packed = gzip(fasta);
        assert_eq!(unwrap_gzip_text(packed.clone(), "application/gzip"), packed);
        assert_eq!(
            unwrap_gzip_text(packed.clone(), "application/octet-stream"),
            packed
        );
        let broken = vec![0x1f, 0x8b, 1, 2, 3];
        assert_eq!(unwrap_gzip_text(broken.clone(), "text/plain"), broken);
    }

    #[test]
    fn test_http_get_bad_url() {
        let result = call_http_builtin("http_get", vec![Value::Str("not-a-url".into())]);
        assert!(result.is_err());
    }

    #[test]
    fn test_http_post_bad_url() {
        let result = call_http_builtin(
            "http_post",
            vec![Value::Str("not-a-url".into()), Value::Str("body".into())],
        );
        assert!(result.is_err());
    }

    #[test]
    fn test_download_bad_url() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.txt").to_string_lossy().to_string();
        let result = call_http_builtin(
            "download",
            vec![Value::Str("not-a-url".into()), Value::Str(path)],
        );
        assert!(result.is_err());
    }

    #[test]
    fn test_extract_headers() {
        let mut map = RecordMap::new();
        map.insert(
            "Content-Type".to_string(),
            Value::Str("application/json".into()),
        );
        let headers = extract_headers(&Value::Record((map).into()), "test").unwrap();
        assert_eq!(
            headers.get("Content-Type"),
            Some(&Value::Str("application/json".into()))
        );
    }

    #[test]
    fn test_extract_headers_wrong_type() {
        assert!(extract_headers(&Value::Int(42), "test").is_err());
    }

    #[test]
    fn small_test_files_are_pinned_to_a_release_not_a_branch() {
        // A branch moves: the file can change under the name or disappear,
        // which is how two of these went 404.
        for (name, url, category, _, _) in BIO_SOURCES {
            if *category == "test" {
                assert!(
                    !url.contains("/master/")
                        && !url.contains("/develop/")
                        && !url.contains("/main/"),
                    "{name} points at a moving branch: {url}"
                );
            }
        }
    }

    #[test]
    fn a_download_to_a_host_outside_the_allowed_list_is_refused_before_connecting() {
        use crate::policy::{with_policy, Policy};
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("x.bin");
        let policy = Policy::restricted().with_net_hosts(["example.org".to_string()]);
        // Nothing listens on port 1: an unchecked request fails as an I/O error.
        for func in ["bio_fetch", "ref_genome", "download"] {
            let error = with_policy(policy.clone(), || {
                download_with_progress("http://127.0.0.1:1/x.bin", &target.to_string_lossy(), func)
            })
            .unwrap_err();
            assert_eq!(error.kind, ErrorKind::PermissionDenied, "{func}: {error}");
        }
    }

    #[test]
    fn an_archive_member_larger_than_the_limit_is_not_written() {
        let directory = tempfile::tempdir().unwrap();
        let small = directory.path().join("small.txt");
        let mut reader = std::io::Cursor::new(vec![b'a'; 10]);
        assert_eq!(copy_capped(&mut reader, &small, 10).unwrap(), 10);
        assert_eq!(std::fs::read(&small).unwrap().len(), 10);

        let large = directory.path().join("large.txt");
        let mut reader = std::io::Cursor::new(vec![b'a'; 1000]);
        assert!(copy_capped(&mut reader, &large, 10).is_err());
        assert!(!large.exists(), "the oversized member was left on disk");
    }

    #[test]
    fn the_limit_covers_the_whole_archive_not_each_member() {
        use std::io::Write;
        let directory = tempfile::tempdir().unwrap();
        let archive = directory.path().join("many.zip");
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        for name in ["a.txt", "b.txt", "c.txt"] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&[b'x'; 100]).unwrap();
        }
        writer.finish().unwrap();
        let call = |folder: &str, allowance: u64| {
            let dest = directory.path().join(folder);
            unzip_within(
                vec![
                    Value::Str(archive.to_string_lossy().to_string()),
                    Value::Str(dest.to_string_lossy().to_string()),
                ],
                allowance,
            )
        };

        // Each member is under 250 bytes; together they are 300.
        assert!(call("over", 250).is_err());
        assert!(!directory.path().join("over").join("c.txt").exists());
        assert!(call("exact", 300).is_ok());
    }

    #[test]
    fn package_version_says_which_copy_an_import_uses() {
        let get = |record: &RecordMap, key: &str| record.get(key).cloned().unwrap_or(Value::Nil);
        let none = super::package_version_record("no_such_package_for_tests");
        assert_eq!(get(&none, "installed"), Value::Nil);
        assert_eq!(get(&none, "builtin"), Value::Nil);
        assert_eq!(get(&none, "used"), Value::Nil);

        // Whatever is installed on this machine, an import never uses a copy
        // older than the one built in.
        let apis = super::package_version_record("apis");
        let builtin = crate::interpreter::APIS_VERSION;
        assert_eq!(get(&apis, "builtin"), Value::Str(builtin.into()));
        let Value::Str(used) = get(&apis, "used") else {
            panic!("no version used: {apis:?}")
        };
        assert!(
            crate::interpreter::version_parts(&used) >= crate::interpreter::version_parts(builtin)
        );
    }

    #[test]
    fn package_update_takes_the_version_apart() {
        let error = super::builtin_package_update(vec![Value::Str("apis@1.0".into())])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("package_update(\"apis\", \"1.0\")"),
            "{error}"
        );
        let error = super::builtin_package_update(vec![Value::Str("apis".into()), Value::Int(1)])
            .unwrap_err()
            .to_string();
        assert!(error.contains("Str or nil"), "{error}");
    }

    #[test]
    fn a_package_name_cannot_leave_the_packages_folder() {
        for bad in [
            "..",
            ".",
            "../x",
            "a/b/c",
            "/etc",
            "C:\\x",
            "",
            "oriclabs/..",
            "/apis",
        ] {
            let error = super::builtin_package_version(vec![Value::Str(bad.into())])
                .expect_err(bad)
                .to_string();
            assert!(error.contains("package_version()"), "{bad}: {error}");
            assert!(
                super::builtin_package_update(vec![Value::Str(bad.into())]).is_err(),
                "{bad}"
            );
        }
        let record =
            super::builtin_package_version(vec![Value::Str("oriclabs/apis".into())]).unwrap();
        let Value::Record(record) = record else {
            panic!()
        };
        assert_eq!(record.get("name"), Some(&Value::Str("apis".into())));
    }

    #[test]
    fn an_apis_older_than_the_built_in_one_is_refused() {
        if crate::interpreter::APIS_VERSION.is_empty() {
            return;
        }
        let error = super::builtin_package_update(vec![
            Value::Str("apis".into()),
            Value::Str("0.1.0".into()),
        ])
        .unwrap_err()
        .to_string();
        assert!(error.contains("older than the apis"), "{error}");
    }

    #[test]
    fn package_update_keeps_to_the_policy() {
        use crate::policy::{with_policy, Policy};
        let update = || super::builtin_package_update(vec![Value::Str("apis".into())]);
        // Files confined to a folder the packages folder is not in.
        let confined = Policy::trusted().with_fs_root(std::env::temp_dir().join("bl-confined"));
        let error = with_policy(confined, update).unwrap_err().to_string();
        assert!(error.contains("confines file access"), "{error}");
        // Hosts limited to ones the registry is not: refused before any request.
        let hosts = Policy::trusted().with_net_hosts(["example.org".to_string()]);
        let error = with_policy(hosts, update).unwrap_err().to_string();
        assert!(
            error.contains("example.org") || error.contains("host"),
            "{error}"
        );
    }
}
