use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};
use std::io::Write;
use std::process::Command;

/// Returns the list of (name, arity) for all transfer builtins.
pub fn transfer_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        // FTP
        ("ftp_download", Arity::Range(1, 2)),
        ("ftp_list", Arity::Exact(1)),
        ("ftp_upload", Arity::Exact(2)),
        // SFTP/SCP
        ("sftp_download", Arity::Range(1, 2)),
        ("sftp_upload", Arity::Exact(2)),
        ("scp", Arity::Exact(2)),
        // S3
        ("s3_download", Arity::Range(1, 2)),
        ("s3_upload", Arity::Exact(2)),
        ("s3_list", Arity::Range(1, 2)),
        // GCS
        ("gcs_download", Arity::Range(1, 2)),
        ("gcs_upload", Arity::Exact(2)),
        // rsync
        ("rsync", Arity::Range(2, 3)),
        // Aspera
        ("aspera_download", Arity::Range(1, 2)),
        // SRA Toolkit
        ("sra_prefetch", Arity::Range(1, 2)),
        ("sra_fastq", Arity::Range(1, 2)),
    ]
}

pub fn is_transfer_builtin(name: &str) -> bool {
    matches!(
        name,
        "ftp_download"
            | "ftp_list"
            | "ftp_upload"
            | "sftp_download"
            | "sftp_upload"
            | "scp"
            | "s3_download"
            | "s3_upload"
            | "s3_list"
            | "gcs_download"
            | "gcs_upload"
            | "rsync"
            | "aspera_download"
            | "sra_prefetch"
            | "sra_fastq"
    )
}

pub fn call_transfer_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "ftp_download" => builtin_ftp_download(args),
        "ftp_list" => builtin_ftp_list(args),
        "ftp_upload" => builtin_ftp_upload(args),
        "sftp_download" => builtin_sftp_download(args),
        "sftp_upload" => builtin_sftp_upload(args),
        "scp" => builtin_scp(args),
        "s3_download" => builtin_s3_download(args),
        "s3_upload" => builtin_s3_upload(args),
        "s3_list" => builtin_s3_list(args),
        "gcs_download" => builtin_gcs_download(args),
        "gcs_upload" => builtin_gcs_upload(args),
        "rsync" => builtin_rsync(args),
        "aspera_download" => builtin_aspera_download(args),
        "sra_prefetch" => builtin_sra_prefetch(args),
        "sra_fastq" => builtin_sra_fastq(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown transfer builtin '{name}'"),
            None,
        )),
    }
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

fn default_data_dir(subdir: &str) -> String {
    let base = std::env::var("BIOLANG_DATA_DIR").unwrap_or_else(|_| {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        format!("{home}/.biolang")
    });
    let dir = format!("{base}/{subdir}");
    let _ = std::fs::create_dir_all(&dir);
    dir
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

/// Derive a local filename from a URL path.
///
/// The address is whatever the script or the server chose, so the result is
/// a bare file name and never a path: both separators end the name, anything
/// outside a plain set of characters becomes `_`, and a name that is empty or
/// hidden falls back to `download`. Without this a URL ending in
/// `..\..\somewhere\run.bat` wrote outside the downloads folder on Windows.
pub(crate) fn filename_from_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-+".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut name = cleaned.trim_start_matches('.').to_string();
    while name.contains("..") {
        name = name.replace("..", ".");
    }
    if name.is_empty() || name.len() > 200 {
        "download".to_string()
    } else {
        name
    }
}

/// A program some transfer builtins hand the work to. BioLang does not ship
/// these, so a function listed here works only where the program is installed.
pub struct ExternalTool {
    /// The executable looked up on PATH.
    pub program: &'static str,
    /// What it is called where people install it from.
    pub package: &'static str,
    /// The builtins that run it.
    pub functions: &'static [&'static str],
}

/// Every program a transfer builtin shells out to. `ftp_*`, `download`,
/// `upload` and the HTTP functions are built in and are not here.
pub const EXTERNAL_TOOLS: &[ExternalTool] = &[
    ExternalTool {
        program: "aws",
        package: "the AWS CLI",
        functions: &["s3_download", "s3_upload", "s3_list"],
    },
    ExternalTool {
        program: "gsutil",
        package: "the Google Cloud CLI (gsutil)",
        functions: &["gcs_download", "gcs_upload"],
    },
    ExternalTool {
        program: "rsync",
        package: "rsync",
        functions: &["rsync"],
    },
    ExternalTool {
        program: "scp",
        package: "an OpenSSH client (scp)",
        functions: &["scp", "sftp_download", "sftp_upload"],
    },
    ExternalTool {
        program: "ascp",
        package: "IBM Aspera Connect (ascp)",
        functions: &["aspera_download"],
    },
    ExternalTool {
        program: "prefetch",
        package: "the NCBI SRA Toolkit",
        functions: &["sra_prefetch"],
    },
    ExternalTool {
        program: "fasterq-dump",
        package: "the NCBI SRA Toolkit",
        functions: &["sra_fastq"],
    },
];

/// The program a builtin needs, if it needs one.
pub fn external_tool_for(function: &str) -> Option<&'static ExternalTool> {
    EXTERNAL_TOOLS
        .iter()
        .find(|tool| tool.functions.contains(&function))
}

/// Whether `program` is in one of the folders of `path`. Looks for the file
/// and does not run it: asking a program for its version to see whether it
/// exists is slow, and some print a browser prompt or a licence instead.
fn program_in(path: &std::ffi::OsStr, program: &str) -> bool {
    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };
    std::env::split_paths(path).any(|folder| {
        extensions
            .iter()
            .any(|extension| folder.join(format!("{program}{extension}")).is_file())
    })
}

/// Whether `program` can be found on this process's PATH.
pub fn program_on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| program_in(&path, program))
}

/// One line per missing program that `source` calls on, naming the calls.
///
/// The source is lexed, so a function named in a string or a comment is not
/// counted, and a call is a name followed by `(`. A call reached through a
/// variable is not seen, which is why this warns and the builtin itself still
/// reports the missing program when it runs.
pub fn missing_tool_warnings(source: &str, available: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Ok(tokens) = bl_lexer::Lexer::new(source).tokenize() else {
        return Vec::new();
    };
    let mut called: Vec<&str> = Vec::new();
    for pair in tokens.windows(2) {
        let bl_lexer::TokenKind::Ident(name) = &pair[0].kind else {
            continue;
        };
        if matches!(pair[1].kind, bl_lexer::TokenKind::LParen) && !called.contains(&name.as_str()) {
            called.push(name.as_str());
        }
    }
    // Which tools the script calls is known from its text; whether a tool is
    // installed means searching every folder on PATH, which on Windows tries
    // each of PATHEXT's endings and took 55 ms for the full list. So look
    // only for the tools the script calls: most scripts call none.
    EXTERNAL_TOOLS
        .iter()
        .filter_map(|tool| {
            let calls: Vec<String> = tool
                .functions
                .iter()
                .filter(|function| called.contains(function))
                .map(|function| format!("{function}()"))
                .collect();
            if calls.is_empty() || available(tool.program) {
                return None;
            }
            Some(format!(
                "{} {} {}, and '{}' is not installed or is not on your PATH.",
                calls.join(", "),
                if calls.len() == 1 { "needs" } else { "need" },
                tool.package,
                tool.program
            ))
        })
        .collect()
}

/// What to say when a transfer builtin's helper program is absent: which
/// program, and what it is called where people install it from.
fn missing_tool_message(func: &str, cmd: &str) -> String {
    let package = EXTERNAL_TOOLS
        .iter()
        .find(|tool| tool.program == cmd)
        .map_or(cmd, |tool| tool.package);
    format!(
        "{func}() needs {package}, and '{cmd}' is not installed or is not on your PATH. Install it and try again; `bl doctor` lists what this machine has."
    )
}

/// A file being downloaded. Dropped before `keep()`, it is deleted, so a
/// transfer that fails does not leave an empty or truncated file that looks
/// like a finished download.
struct PartialFile {
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
    keep: bool,
}

impl PartialFile {
    fn create(path: &std::path::Path) -> std::io::Result<Self> {
        Ok(Self {
            path: path.to_path_buf(),
            file: Some(std::fs::File::create(path)?),
            keep: false,
        })
    }

    fn file(&mut self) -> &mut std::fs::File {
        self.file.as_mut().expect("open until dropped")
    }

    fn keep(mut self) {
        self.keep = true;
    }
}

impl Drop for PartialFile {
    fn drop(&mut self) {
        // Close before deleting: Windows refuses to remove an open file.
        self.file.take();
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Run a subprocess with live stderr output and return (stdout, exit_code).
fn run_with_progress(cmd: &str, args: &[&str], func: &str) -> Result<(String, i32)> {
    let child = Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit()) // live progress
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                BioLangError::runtime(ErrorKind::IOError, missing_tool_message(func, cmd), None)
            } else {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("{func}(): could not start '{cmd}': {e}"),
                    None,
                )
            }
        })?;

    let output = child.wait_with_output().map_err(|e| {
        BioLangError::runtime(ErrorKind::IOError, format!("{func}() failed: {e}"), None)
    })?;

    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    Ok((stdout, code))
}

/// Run subprocess, fail if non-zero exit.
fn run_checked(cmd: &str, args: &[&str], func: &str) -> Result<String> {
    let (stdout, code) = run_with_progress(cmd, args, func)?;
    if code != 0 {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}() exited with code {code}"),
            None,
        ));
    }
    Ok(stdout)
}

// ── FTP (native via suppaftp) ───────────────────────────────────

/// Parse an FTP URL into (host, port, path, user, pass).
fn parse_ftp_url(url: &str) -> Result<(String, u16, String, String, String)> {
    // ftp://[user:pass@]host[:port]/path
    if url.starts_with("ftps://") {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "ftps:// (FTP over TLS) is not supported: the FTP functions make plain, unencrypted connections, and sending an ftps:// login that way would expose it. Use an https:// URL with download() if the server has one",
            None,
        ));
    }
    let stripped = url.strip_prefix("ftp://").ok_or_else(|| {
        BioLangError::runtime(ErrorKind::TypeError, "ftp URL must start with ftp://", None)
    })?;

    let (auth, rest) = if let Some(at_pos) = stripped.find('@') {
        (Some(&stripped[..at_pos]), &stripped[at_pos + 1..])
    } else {
        (None, stripped)
    };

    let (user, pass) = if let Some(auth) = auth {
        if let Some(colon) = auth.find(':') {
            (auth[..colon].to_string(), auth[colon + 1..].to_string())
        } else {
            (auth.to_string(), String::new())
        }
    } else {
        ("anonymous".to_string(), "biolang@".to_string())
    };

    let (host_port, path) = if let Some(slash) = rest.find('/') {
        (&rest[..slash], &rest[slash..])
    } else {
        (rest, "/")
    };

    let (host, port) = if let Some(colon) = host_port.rfind(':') {
        let p = host_port[colon + 1..].parse::<u16>().unwrap_or(21);
        (host_port[..colon].to_string(), p)
    } else {
        (host_port.to_string(), 21)
    };

    Ok((host, port, path.to_string(), user, pass))
}

/// ftp_download(url, path?) → {path, size}
fn builtin_ftp_download(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "ftp_download")?;
    let (host, port, remote_path, user, pass) = parse_ftp_url(url)?;

    let local_path = if args.len() > 1 {
        require_str(&args[1], "ftp_download")?.to_string()
    } else {
        let dir = default_data_dir("downloads");
        let fname = filename_from_url(url);
        format!("{dir}/{fname}")
    };

    eprintln!("  ftp: connecting to {host}:{port} ...");

    let addr = format!("{host}:{port}");
    let mut ftp = suppaftp::FtpStream::connect(&addr).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_download() connect failed: {e}"),
            None,
        )
    })?;

    ftp.login(&user, &pass).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_download() login failed: {e}"),
            None,
        )
    })?;

    // Switch to binary mode
    ftp.transfer_type(suppaftp::types::FileType::Binary)
        .map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("ftp_download() binary mode failed: {e}"),
                None,
            )
        })?;

    // Get file size if possible
    let remote_size = ftp.size(&remote_path).ok();

    eprintln!(
        "  ftp: downloading {remote_path} {}",
        remote_size
            .map(|s| format!("({})", format_bytes(s as u64)))
            .unwrap_or_default()
    );

    // Stream the file with progress
    crate::policy::check_write_path("ftp_download()", &local_path)?;
    let mut partial = PartialFile::create(std::path::Path::new(&local_path)).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_download() cannot create file: {e}"),
            None,
        )
    })?;

    let mut reader = ftp.retr_as_stream(&remote_path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_download() retrieve failed: {e}"),
            None,
        )
    })?;

    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    let mut last_print: u64 = 0;

    loop {
        let n = std::io::Read::read(&mut reader, &mut buf).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("ftp_download() read error: {e}"),
                None,
            )
        })?;
        if n == 0 {
            break;
        }
        partial.file().write_all(&buf[..n]).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("ftp_download() write error: {e}"),
                None,
            )
        })?;
        downloaded += n as u64;

        if downloaded - last_print >= 1_048_576 {
            last_print = downloaded;
            if let Some(total) = remote_size {
                let pct = (downloaded as f64 / total as f64 * 100.0) as u32;
                eprint!(
                    "\r  ftp: {:.1} / {:.1} MB ({pct}%)  ",
                    downloaded as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                );
            } else {
                eprint!("\r  ftp: {:.1} MB  ", downloaded as f64 / 1_048_576.0);
            }
        }
    }

    // Finalize transfer
    let _ = ftp.finalize_retr_stream(reader);
    let _ = ftp.quit();
    partial.keep();

    if last_print > 0 {
        eprintln!(
            "\r  ftp: {} ({})                    ",
            local_path,
            format_bytes(downloaded)
        );
    }

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(local_path));
    rec.insert("size".to_string(), Value::Int(downloaded as i64));
    rec.insert("protocol".to_string(), Value::Str("ftp".into()));
    Ok(Value::Record((rec).into()))
}

/// ftp_list(url) → List of Records {name, size, type}
fn builtin_ftp_list(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "ftp_list")?;
    let (host, port, remote_path, user, pass) = parse_ftp_url(url)?;

    let addr = format!("{host}:{port}");
    let mut ftp = suppaftp::FtpStream::connect(&addr).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_list() connect failed: {e}"),
            None,
        )
    })?;

    ftp.login(&user, &pass).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_list() login failed: {e}"),
            None,
        )
    })?;

    let entries = ftp.nlst(Some(&remote_path)).map_err(|e| {
        BioLangError::runtime(ErrorKind::IOError, format!("ftp_list() failed: {e}"), None)
    })?;

    let _ = ftp.quit();

    let items: Vec<Value> = entries
        .into_iter()
        .filter(|e| !e.is_empty())
        .map(|entry| {
            let name = entry.rsplit('/').next().unwrap_or(&entry).to_string();
            let mut rec = RecordMap::new();
            rec.insert("name".to_string(), Value::Str(name));
            rec.insert("path".to_string(), Value::Str(entry));
            Value::Record((rec).into())
        })
        .collect();

    Ok(Value::List((items).into()))
}

/// ftp_upload(path, url) → {size, protocol}
fn builtin_ftp_upload(args: Vec<Value>) -> Result<Value> {
    let local_path = require_str(&args[0], "ftp_upload")?;
    let url = require_str(&args[1], "ftp_upload")?;
    let (host, port, remote_path, user, pass) = parse_ftp_url(url)?;

    let content = std::fs::read(local_path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_upload() cannot read file: {e}"),
            None,
        )
    })?;
    let size = content.len();

    let addr = format!("{host}:{port}");
    let mut ftp = suppaftp::FtpStream::connect(&addr).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_upload() connect failed: {e}"),
            None,
        )
    })?;

    ftp.login(&user, &pass).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_upload() login failed: {e}"),
            None,
        )
    })?;

    ftp.transfer_type(suppaftp::types::FileType::Binary)
        .map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("ftp_upload() binary mode failed: {e}"),
                None,
            )
        })?;

    eprintln!(
        "  ftp: uploading {} ({}) → {remote_path}",
        local_path,
        format_bytes(size as u64)
    );

    let mut cursor = std::io::Cursor::new(content);
    ftp.put_file(&remote_path, &mut cursor).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("ftp_upload() failed: {e}"),
            None,
        )
    })?;

    let _ = ftp.quit();

    let mut rec = RecordMap::new();
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("ftp".into()));
    Ok(Value::Record((rec).into()))
}

// ── SFTP/SCP (subprocess) ───────────────────────────────────────

/// sftp_download(url, path?) → {path, size}
/// URL format: user@host:/remote/path or sftp://user@host/path
fn builtin_sftp_download(args: Vec<Value>) -> Result<Value> {
    let remote = require_str(&args[0], "sftp_download")?;
    let local = if args.len() > 1 {
        require_str(&args[1], "sftp_download")?.to_string()
    } else {
        let dir = default_data_dir("downloads");
        let fname = filename_from_url(remote);
        format!("{dir}/{fname}")
    };

    // Normalize sftp:// URL to scp format
    let scp_src = normalize_ssh_url(remote);

    eprintln!("  scp: downloading {scp_src} → {local}");
    run_checked("scp", &["-q", &scp_src, &local], "sftp_download")?;

    let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);

    eprintln!("  scp: done ({})", format_bytes(size));

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(local));
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("scp".into()));
    Ok(Value::Record((rec).into()))
}

/// sftp_upload(path, url) → {size}
fn builtin_sftp_upload(args: Vec<Value>) -> Result<Value> {
    let local = require_str(&args[0], "sftp_upload")?;
    let remote = require_str(&args[1], "sftp_upload")?;

    let size = std::fs::metadata(local).map(|m| m.len()).unwrap_or(0);

    let scp_dest = normalize_ssh_url(remote);

    eprintln!(
        "  scp: uploading {local} ({}) → {scp_dest}",
        format_bytes(size)
    );
    run_checked("scp", &["-q", local, &scp_dest], "sftp_upload")?;

    let mut rec = RecordMap::new();
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("scp".into()));
    Ok(Value::Record((rec).into()))
}

/// scp(source, dest) → {exit_code}  (generic scp wrapper)
fn builtin_scp(args: Vec<Value>) -> Result<Value> {
    let src = require_str(&args[0], "scp")?;
    let dst = require_str(&args[1], "scp")?;
    run_checked("scp", &["-r", src, dst], "scp")?;

    let mut rec = RecordMap::new();
    rec.insert("source".to_string(), Value::Str(src.to_string()));
    rec.insert("dest".to_string(), Value::Str(dst.to_string()));
    rec.insert("protocol".to_string(), Value::Str("scp".into()));
    Ok(Value::Record((rec).into()))
}

fn normalize_ssh_url(url: &str) -> String {
    if url.starts_with("sftp://") || url.starts_with("ssh://") {
        // sftp://user@host/path → user@host:/path
        let stripped = url.split("://").nth(1).unwrap_or(url);
        if let Some(slash) = stripped.find('/') {
            format!("{}:{}", &stripped[..slash], &stripped[slash..])
        } else {
            stripped.to_string()
        }
    } else {
        url.to_string() // already user@host:/path format
    }
}

// ── S3 (aws CLI subprocess) ─────────────────────────────────────

/// s3_download(s3_url, path?) → {path, size}
fn builtin_s3_download(args: Vec<Value>) -> Result<Value> {
    let s3_url = require_str(&args[0], "s3_download")?;
    let local = if args.len() > 1 {
        require_str(&args[1], "s3_download")?.to_string()
    } else {
        let dir = default_data_dir("downloads");
        let fname = filename_from_url(s3_url);
        format!("{dir}/{fname}")
    };

    eprintln!("  s3: downloading {s3_url}");
    run_checked("aws", &["s3", "cp", s3_url, &local], "s3_download")?;

    let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(local));
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("s3".into()));
    Ok(Value::Record((rec).into()))
}

/// s3_upload(path, s3_url) → {size}
fn builtin_s3_upload(args: Vec<Value>) -> Result<Value> {
    let local = require_str(&args[0], "s3_upload")?;
    let s3_url = require_str(&args[1], "s3_upload")?;

    let size = std::fs::metadata(local).map(|m| m.len()).unwrap_or(0);

    eprintln!(
        "  s3: uploading {local} ({}) → {s3_url}",
        format_bytes(size)
    );
    run_checked("aws", &["s3", "cp", local, s3_url], "s3_upload")?;

    let mut rec = RecordMap::new();
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("s3".into()));
    Ok(Value::Record((rec).into()))
}

/// s3_list(s3_url, opts?) → List of Records
fn builtin_s3_list(args: Vec<Value>) -> Result<Value> {
    let s3_url = require_str(&args[0], "s3_list")?;

    let mut cmd_args = vec!["s3", "ls", s3_url];
    // Check for recursive option
    let recursive = if args.len() > 1 {
        match &args[1] {
            Value::Bool(true) => true,
            Value::Record(r) => r
                .get("recursive")
                .map(|v| matches!(v, Value::Bool(true)))
                .unwrap_or(false),
            _ => false,
        }
    } else {
        false
    };
    if recursive {
        cmd_args.push("--recursive");
    }

    let stdout = run_checked("aws", &cmd_args, "s3_list")?;

    let items: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(|line| {
            let mut rec = RecordMap::new();
            rec.insert("entry".to_string(), Value::Str(line.trim().to_string()));
            // Try to parse: date time size name
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 {
                rec.insert("name".to_string(), Value::Str(parts[3..].join(" ")));
                if let Ok(size) = parts[2].parse::<i64>() {
                    rec.insert("size".to_string(), Value::Int(size));
                }
            } else if parts.len() >= 2 && parts[1].starts_with("PRE") {
                // Directory prefix
                let name = parts.get(2).unwrap_or(&"");
                rec.insert("name".to_string(), Value::Str(name.to_string()));
                rec.insert("type".to_string(), Value::Str("dir".into()));
            }
            Value::Record((rec).into())
        })
        .collect();

    Ok(Value::List((items).into()))
}

// ── GCS (gsutil subprocess) ─────────────────────────────────────

/// gcs_download(gs_url, path?) → {path, size}
fn builtin_gcs_download(args: Vec<Value>) -> Result<Value> {
    let gs_url = require_str(&args[0], "gcs_download")?;
    let local = if args.len() > 1 {
        require_str(&args[1], "gcs_download")?.to_string()
    } else {
        let dir = default_data_dir("downloads");
        let fname = filename_from_url(gs_url);
        format!("{dir}/{fname}")
    };

    eprintln!("  gcs: downloading {gs_url}");
    run_checked("gsutil", &["cp", gs_url, &local], "gcs_download")?;

    let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(local));
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("gcs".into()));
    Ok(Value::Record((rec).into()))
}

/// gcs_upload(path, gs_url) → {size}
fn builtin_gcs_upload(args: Vec<Value>) -> Result<Value> {
    let local = require_str(&args[0], "gcs_upload")?;
    let gs_url = require_str(&args[1], "gcs_upload")?;

    let size = std::fs::metadata(local).map(|m| m.len()).unwrap_or(0);

    eprintln!(
        "  gcs: uploading {local} ({}) → {gs_url}",
        format_bytes(size)
    );
    run_checked("gsutil", &["cp", local, gs_url], "gcs_upload")?;

    let mut rec = RecordMap::new();
    rec.insert("size".to_string(), Value::Int(size as i64));
    rec.insert("protocol".to_string(), Value::Str("gcs".into()));
    Ok(Value::Record((rec).into()))
}

// ── rsync (subprocess) ──────────────────────────────────────────

/// What `rsync()` runs. An option nobody reads is an error here and not a
/// warning: `delete` removes files, and a trial run that is none cannot be
/// taken back.
fn rsync_arguments(args: &[Value]) -> Result<Vec<String>> {
    let mut command = vec!["-av".to_string(), "--progress".to_string()];
    let accepted = ["compress", "delete", "dry_run", "exclude"];
    let opts = crate::text_files::options_arg(args, 2, "rsync", &accepted)?;
    if let Some(other) = opts.keys().find(|key| !accepted.contains(&key.as_str())) {
        return Err(BioLangError::type_error(
            format!(
                "rsync() has no option '{other}'; it takes {}",
                accepted.join(", ")
            ),
            None,
        ));
    }
    for (option, flag) in [
        ("compress", "-z"),
        ("delete", "--delete"),
        ("dry_run", "--dry-run"),
    ] {
        if crate::text_files::bool_option(&opts, option, "rsync")?.unwrap_or(false) {
            command.push(flag.to_string());
        }
    }
    let patterns = match opts.get("exclude") {
        None | Some(Value::Nil) => Vec::new(),
        Some(Value::List(patterns)) => patterns.iter().collect(),
        Some(pattern) => vec![pattern],
    };
    for pattern in patterns {
        command.push(format!("--exclude={}", require_str(pattern, "rsync")?));
    }
    command.push(require_str(&args[0], "rsync")?.to_string());
    command.push(require_str(&args[1], "rsync")?.to_string());
    Ok(command)
}

/// rsync(source, dest, opts?) → {exit_code}
/// opts Record: {compress: true, delete: false, dry_run: false, exclude: "pattern" or a list}
fn builtin_rsync(args: Vec<Value>) -> Result<Value> {
    let cmd_args = rsync_arguments(&args)?;
    let src = require_str(&args[0], "rsync")?;
    let dst = require_str(&args[1], "rsync")?;

    let refs: Vec<&str> = cmd_args.iter().map(|s| s.as_str()).collect();
    run_checked("rsync", &refs, "rsync")?;

    let mut rec = RecordMap::new();
    rec.insert("source".to_string(), Value::Str(src.to_string()));
    rec.insert("dest".to_string(), Value::Str(dst.to_string()));
    rec.insert("protocol".to_string(), Value::Str("rsync".into()));
    Ok(Value::Record((rec).into()))
}

// ── Aspera (ascp subprocess) ────────────────────────────────────

/// aspera_download(url, path?) → {path}
/// Wraps ascp for high-speed transfers from EBI/NCBI.
/// URL: era-fasp@fasp.sra.ebi.ac.uk:/vol1/... or anonftp@ftp.ncbi.nlm.nih.gov:/...
fn builtin_aspera_download(args: Vec<Value>) -> Result<Value> {
    let remote = require_str(&args[0], "aspera_download")?;
    let local = if args.len() > 1 {
        require_str(&args[1], "aspera_download")?.to_string()
    } else {
        default_data_dir("downloads")
    };

    eprintln!("  aspera: downloading {remote}");

    // ascp needs the OpenSSH key path — check common locations
    let key_candidates = [
        std::env::var("ASPERA_SCP_PASS").ok().unwrap_or_default(),
        expand_home("~/.aspera/connect/etc/asperaweb_id_dsa.openssh"),
        expand_home("~/.aspera/cli/etc/asperaweb_id_dsa.openssh"),
    ];

    let key_path = key_candidates
        .iter()
        .find(|p| !p.is_empty() && std::path::Path::new(p).exists());

    let mut cmd_args = vec!["-QT", "-l", "300m", "-P", "33001"];

    let key_str;
    if let Some(key) = key_path {
        key_str = key.clone();
        cmd_args.push("-i");
        cmd_args.push(&key_str);
    }

    cmd_args.push(remote);
    cmd_args.push(&local);

    run_checked("ascp", &cmd_args, "aspera_download")?;

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(local));
    rec.insert("protocol".to_string(), Value::Str("aspera".into()));
    Ok(Value::Record((rec).into()))
}

fn expand_home(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        format!("{home}/{rest}")
    } else {
        path.to_string()
    }
}

// ── SRA Toolkit (subprocess) ────────────────────────────────────

/// sra_prefetch(accession, path?) → {path, accession}
/// Downloads SRA data using prefetch.
fn builtin_sra_prefetch(args: Vec<Value>) -> Result<Value> {
    let accession = require_str(&args[0], "sra_prefetch")?;
    let output_dir = if args.len() > 1 {
        require_str(&args[1], "sra_prefetch")?.to_string()
    } else {
        default_data_dir("sra")
    };

    eprintln!("  sra: prefetching {accession} → {output_dir}");
    run_checked(
        "prefetch",
        &[accession, "--output-directory", &output_dir, "--progress"],
        "sra_prefetch",
    )?;

    let sra_path = format!("{output_dir}/{accession}/{accession}.sra");

    let mut rec = RecordMap::new();
    rec.insert("path".to_string(), Value::Str(sra_path));
    rec.insert("accession".to_string(), Value::Str(accession.to_string()));
    rec.insert("output_dir".to_string(), Value::Str(output_dir));
    Ok(Value::Record((rec).into()))
}

/// sra_fastq(accession, path?) → {path, accession}
/// Converts SRA to FASTQ using fasterq-dump.
fn builtin_sra_fastq(args: Vec<Value>) -> Result<Value> {
    let accession = require_str(&args[0], "sra_fastq")?;
    let output_dir = if args.len() > 1 {
        require_str(&args[1], "sra_fastq")?.to_string()
    } else {
        default_data_dir("fastq")
    };

    let _ = std::fs::create_dir_all(&output_dir);

    eprintln!("  sra: converting {accession} to FASTQ → {output_dir}");
    run_checked(
        "fasterq-dump",
        &[
            accession,
            "--outdir",
            &output_dir,
            "--progress",
            "--split-3",
        ],
        "sra_fastq",
    )?;

    // Detect output files
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&output_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(accession) && name.ends_with(".fastq") {
                files.push(Value::Str(entry.path().to_string_lossy().to_string()));
            }
        }
    }

    let mut rec = RecordMap::new();
    rec.insert("accession".to_string(), Value::Str(accession.to_string()));
    rec.insert("output_dir".to_string(), Value::Str(output_dir));
    rec.insert("files".to_string(), Value::List((files).into()));
    Ok(Value::Record((rec).into()))
}

// Tests are inline because they exercise private helpers: parse_ftp_url, normalize_ssh_url,
// filename_from_url, format_bytes, run_with_progress, run_checked.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsync_heeds_every_option_or_refuses() {
        let call = |options: Vec<(&str, Value)>| {
            let record: RecordMap = options
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect();
            let text = |s: &str| Value::Str(s.to_string());
            super::rsync_arguments(&[text("a/"), text("b/"), Value::Map(record.into())])
        };
        let patterns = vec![Value::Str("*.tmp".into()), Value::Str("*.log".into())];
        assert_eq!(
            call(vec![
                ("dry_run", Value::Bool(true)),
                ("delete", Value::Bool(true)),
                ("exclude", Value::List(patterns.into())),
            ])
            .unwrap(),
            [
                "-av",
                "--progress",
                "--delete",
                "--dry-run",
                "--exclude=*.tmp",
                "--exclude=*.log",
                "a/",
                "b/"
            ]
        );
        assert!(call(vec![("dry_run", Value::Str("yes".into()))]).is_err());
        let error = call(vec![("dryrun", Value::Bool(true))]).unwrap_err();
        assert!(
            error.message.contains("no option 'dryrun'"),
            "{}",
            error.message
        );
    }

    #[test]
    fn test_parse_ftp_url_anonymous() {
        let (host, port, path, user, _pass) =
            parse_ftp_url("ftp://ftp.ncbi.nlm.nih.gov/genomes/refseq").unwrap();
        assert_eq!(host, "ftp.ncbi.nlm.nih.gov");
        assert_eq!(port, 21);
        assert_eq!(path, "/genomes/refseq");
        assert_eq!(user, "anonymous");
    }

    #[test]
    fn test_parse_ftp_url_with_auth() {
        let (host, port, path, user, pass) =
            parse_ftp_url("ftp://user:secret@myhost.com:2121/data/file.gz").unwrap();
        assert_eq!(host, "myhost.com");
        assert_eq!(port, 2121);
        assert_eq!(path, "/data/file.gz");
        assert_eq!(user, "user");
        assert_eq!(pass, "secret");
    }

    #[test]
    fn test_normalize_ssh_url() {
        assert_eq!(
            normalize_ssh_url("sftp://user@host/path/file"),
            "user@host:/path/file"
        );
        assert_eq!(
            normalize_ssh_url("user@host:/path/file"),
            "user@host:/path/file"
        );
    }

    #[test]
    fn test_is_transfer_builtin() {
        assert!(is_transfer_builtin("ftp_download"));
        assert!(is_transfer_builtin("s3_download"));
        assert!(is_transfer_builtin("sra_fastq"));
        assert!(is_transfer_builtin("rsync"));
        assert!(!is_transfer_builtin("http_get"));
    }

    #[test]
    fn test_filename_from_url() {
        assert_eq!(filename_from_url("ftp://host/path/to/file.gz"), "file.gz");
        assert_eq!(
            filename_from_url("s3://bucket/key/data.bam?version=1"),
            "data.bam"
        );
    }

    // Edge case: parse_ftp_url with IPv6 address
    #[test]
    fn test_parse_ftp_url_ipv6() {
        // IPv6 addresses in URLs are bracketed: ftp://[::1]/path
        // Our parser doesn't handle brackets specially, but should not panic
        let result = parse_ftp_url("ftp://[::1]/data/file.gz");
        // The parser will treat "[" as part of host — it won't crash
        assert!(result.is_ok());
    }

    // Edge case: parse_ftp_url with path containing spaces (percent-encoded)
    #[test]
    fn test_parse_ftp_url_path_with_spaces() {
        let (host, port, path, user, _pass) =
            parse_ftp_url("ftp://ftp.example.com/path%20with%20spaces/file.txt").unwrap();
        assert_eq!(host, "ftp.example.com");
        assert_eq!(port, 21);
        assert!(path.contains("path%20with%20spaces"));
        assert_eq!(user, "anonymous");
    }

    // Edge case: parse_ftp_url with no path
    #[test]
    fn test_parse_ftp_url_no_path() {
        let (host, port, path, _user, _pass) = parse_ftp_url("ftp://ftp.example.com").unwrap();
        assert_eq!(host, "ftp.example.com");
        assert_eq!(port, 21);
        assert_eq!(path, "/");
    }

    // ftps:// asks for an encrypted connection, and the FTP functions only
    // make plain ones: refuse it rather than send the password in the clear.
    #[test]
    fn test_parse_ftp_url_ftps_is_refused() {
        let error = parse_ftp_url("ftps://user:secret@secure.host.com/files/data.gz")
            .err()
            .expect("an ftps:// URL must not be fetched over plain FTP");
        assert!(error.to_string().contains("ftps://"), "{error}");
    }

    // Edge case: parse_ftp_url with invalid scheme
    #[test]
    fn test_parse_ftp_url_invalid_scheme() {
        let result = parse_ftp_url("http://example.com/file");
        assert!(result.is_err());
    }

    // Edge case: filename_from_url with query parameters
    #[test]
    fn test_filename_from_url_query_params() {
        assert_eq!(
            filename_from_url("https://example.com/path/genome.fa?auth=token&ver=2"),
            "genome.fa"
        );
    }

    // Edge case: filename_from_url with fragment
    #[test]
    fn test_filename_from_url_fragment() {
        // A fragment is not part of the file name.
        assert_eq!(
            filename_from_url("https://example.com/data.vcf#section1"),
            "data.vcf"
        );
    }

    // Edge case: filename_from_url with no path (just host)
    #[test]
    fn test_filename_from_url_no_path() {
        // If URL has no path segments, should return "download" or the host
        let name = filename_from_url("https://example.com");
        assert!(!name.is_empty());
    }

    // Edge case: filename_from_url with trailing slash
    #[test]
    fn test_filename_from_url_trailing_slash() {
        let name = filename_from_url("https://example.com/dir/");
        // No name in the address: a fixed one, never an empty path.
        assert_eq!(name, "download");
    }

    // Edge case: is_transfer_builtin for all known builtins
    #[test]
    fn test_is_transfer_builtin_all_known() {
        let known = [
            "ftp_download",
            "ftp_list",
            "ftp_upload",
            "sftp_download",
            "sftp_upload",
            "scp",
            "s3_download",
            "s3_upload",
            "s3_list",
            "gcs_download",
            "gcs_upload",
            "rsync",
            "aspera_download",
            "sra_prefetch",
            "sra_fastq",
        ];
        for name in &known {
            assert!(
                is_transfer_builtin(name),
                "{name} should be a transfer builtin"
            );
        }
        // Negative cases
        assert!(!is_transfer_builtin("http_get"));
        assert!(!is_transfer_builtin("download"));
        assert!(!is_transfer_builtin(""));
    }

    // Edge case: normalize_ssh_url with ssh:// scheme
    #[test]
    fn test_normalize_ssh_url_ssh_scheme() {
        assert_eq!(
            normalize_ssh_url("ssh://user@host/remote/path"),
            "user@host:/remote/path"
        );
    }

    // Edge case: normalize_ssh_url with no path
    #[test]
    fn test_normalize_ssh_url_no_path() {
        assert_eq!(normalize_ssh_url("sftp://user@host"), "user@host");
    }

    // Edge case: format_bytes boundary values
    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert!(format_bytes(1024).contains("KB"));
        assert!(format_bytes(1_048_576).contains("MB"));
        assert!(format_bytes(1_073_741_824).contains("GB"));
    }

    #[test]
    fn a_missing_helper_program_is_named_with_what_to_install() {
        let message = missing_tool_message("s3_download", "aws");
        assert!(message.contains("'aws' is not installed"), "{message}");
        assert!(message.contains("AWS CLI"), "{message}");
        // The wording must not trip the hint written for a missing data file.
        let hints = bl_core::hints::suggest(&ErrorKind::IOError, &message);
        assert!(
            hints
                .iter()
                .all(|hint| !hint.text.contains("relative paths")),
            "{:?}",
            hints.iter().map(|hint| &hint.text).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_download_that_fails_leaves_no_empty_file_behind() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("reads.fastq.gz");
        {
            let _partial = PartialFile::create(&path).unwrap();
            assert!(path.exists());
        }
        assert!(!path.exists(), "an abandoned download was left on disk");
    }

    #[test]
    fn a_download_that_completes_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("reads.fastq.gz");
        let partial = PartialFile::create(&path).unwrap();
        partial.keep();
        assert!(path.exists());
    }

    #[test]
    fn every_function_that_shells_out_names_its_program() {
        for (function, program) in [
            ("s3_download", "aws"),
            ("s3_upload", "aws"),
            ("s3_list", "aws"),
            ("gcs_download", "gsutil"),
            ("gcs_upload", "gsutil"),
            ("rsync", "rsync"),
            ("scp", "scp"),
            ("sftp_download", "scp"),
            ("sftp_upload", "scp"),
            ("aspera_download", "ascp"),
            ("sra_prefetch", "prefetch"),
            ("sra_fastq", "fasterq-dump"),
        ] {
            let tool = external_tool_for(function)
                .unwrap_or_else(|| panic!("{function} has no entry in EXTERNAL_TOOLS"));
            assert_eq!(tool.program, program, "{function}");
        }
        // FTP is built in and needs nothing installed.
        assert!(external_tool_for("ftp_download").is_none());
        assert!(external_tool_for("download").is_none());
    }

    #[test]
    fn a_script_is_warned_about_each_missing_program_once() {
        let source = "let a = s3_download(\"s3://bucket/a\")\nlet b = s3_list(\"s3://bucket/\")\nrsync(\"x\", \"y\")\n";
        let warnings = missing_tool_warnings(source, &|program| program == "rsync");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("s3_download()"), "{warnings:?}");
        assert!(warnings[0].contains("s3_list()"), "{warnings:?}");
        assert!(warnings[0].contains("the AWS CLI"), "{warnings:?}");
        assert!(warnings[0].contains("'aws'"), "{warnings:?}");
    }

    #[test]
    fn a_function_named_only_in_a_string_or_comment_is_not_warned_about() {
        let source = "# s3_download(\"x\") would need aws\nprintln(\"gcs_upload(a, b)\")\n";
        assert!(missing_tool_warnings(source, &|_| false).is_empty());
    }

    /// Looking for a program searches every folder on PATH, which took 55 ms
    /// of every `bl run` on Windows when every tool was looked for. Only the
    /// tools a script calls may be looked for.
    #[test]
    fn only_the_programs_a_script_calls_are_looked_for() {
        let looked = std::cell::RefCell::new(Vec::<String>::new());
        let available = |program: &str| {
            looked.borrow_mut().push(program.to_string());
            false
        };
        assert!(missing_tool_warnings("println(1 + 2)\n", &available).is_empty());
        assert!(looked.borrow().is_empty(), "{:?}", looked.borrow());
        assert_eq!(
            missing_tool_warnings("s3_list(\"s3://b/\")\n", &available).len(),
            1
        );
        assert_eq!(*looked.borrow(), vec!["aws".to_string()]);
    }

    #[test]
    fn nothing_is_said_when_the_programs_are_installed() {
        let source = "s3_download(\"s3://bucket/a\")\n";
        assert!(missing_tool_warnings(source, &|_| true).is_empty());
    }

    #[test]
    fn a_program_is_found_on_the_path_without_being_run() {
        let directory = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) {
            "blprobe.exe"
        } else {
            "blprobe"
        };
        std::fs::write(directory.path().join(name), b"").unwrap();
        let path = std::env::join_paths([directory.path()]).unwrap();
        assert!(program_in(&path, "blprobe"));
        assert!(!program_in(&path, "blprobe-absent"));
    }

    #[test]
    fn a_download_name_never_carries_a_path() {
        for url in [
            r"https://host/files/..\..\AppData\Start Menu\run.bat",
            "https://host/files/..",
            "https://host/files/.bashrc",
            "https://host/files/a%2f..%2fb",
            "https://host/files/",
            r"https://host/C:\Windows\x.dll",
        ] {
            let name = filename_from_url(url);
            assert!(!name.is_empty(), "{url}");
            assert!(
                !name.contains('/') && !name.contains('\\'),
                "{url} -> {name}"
            );
            assert!(
                !name.contains(':') && !name.contains(".."),
                "{url} -> {name}"
            );
            assert!(!name.starts_with('.'), "{url} -> {name}");
        }
        assert_eq!(filename_from_url("https://host/files/"), "download");
        assert_eq!(
            filename_from_url("https://host/a/reads_R1.fastq.gz#frag"),
            "reads_R1.fastq.gz"
        );
    }
}
