//! Capability policy for untrusted code.
//!
//! A BioLang script is source, not data: `py()` compiles arbitrary Python,
//! `container_run()` reaches a shell with the host bind-mounted, `env()` reads
//! every secret in the process environment, and `http_post()` will send them
//! anywhere. Running a script somebody linked you is therefore `curl | bash`
//! with a friendlier extension.
//!
//! The real answer to that is the WASM sandbox, where the dangerous modules are
//! not blocked but absent — `container`, `http`, `interop`, `fs`, `apis` and the
//! rest sit behind `#[cfg(feature = "native")]`, and a build without that
//! feature cannot reach them however hard it tries. A deny-list is a list
//! somebody forgets to extend when they add the twenty-third API client; a
//! missing module cannot be forgotten.
//!
//! This module is the *second* line, for the native interpreter, where the
//! modules are compiled in and absence is not available. It is a gate at
//! `call_builtin`, the one point every builtin call already funnels through.
//! Being honest about what that buys: it stops accidents and casual malice, and
//! it makes a script state its requirements up front. It is not a security
//! boundary — the process still runs as the invoking user, and anything that
//! escapes the interpreter escapes this. Use the WASM sandbox for code you have
//! genuinely no reason to trust.
//!
//! The default is [`Policy::trusted`]: every capability allowed, which is what
//! `bl run script.bl` has always done. Only a remote run narrows it.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::Value;

/// A class of thing a script can reach outside its own evaluation.
///
/// Deliberately coarse. A per-builtin permission list would be more precise and
/// far less likely to be understood, and a permission prompt nobody reads is
/// worse than no prompt at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Capability {
    /// Spawn a process: `py`, `r`, `container_run`, `tool`, external aligners.
    Subprocess,
    /// Read the process environment, and with it every API key on the machine.
    Env,
    /// Read from the network: `http_get`, the API clients, `chat`.
    NetRead,
    /// Send to the network: `http_post`, uploads. The exfiltration half.
    NetWrite,
    /// Read the filesystem.
    FsRead,
    /// Write, move, or delete on the filesystem.
    FsWrite,
    /// Load a plugin, which is native code and therefore total.
    Plugin,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Capability::Subprocess => "subprocess",
            Capability::Env => "env",
            Capability::NetRead => "net-read",
            Capability::NetWrite => "net-write",
            Capability::FsRead => "fs-read",
            Capability::FsWrite => "fs-write",
            Capability::Plugin => "plugin",
        }
    }

    /// Parse one `--allow` token.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "subprocess" | "py" | "r" => Some(Capability::Subprocess),
            "env" => Some(Capability::Env),
            "net-read" | "net" => Some(Capability::NetRead),
            "net-write" => Some(Capability::NetWrite),
            "fs-read" | "read" => Some(Capability::FsRead),
            "fs-write" | "write" => Some(Capability::FsWrite),
            "plugin" => Some(Capability::Plugin),
            _ => None,
        }
    }

    pub fn all() -> [Capability; 7] {
        [
            Capability::Subprocess,
            Capability::Env,
            Capability::NetRead,
            Capability::NetWrite,
            Capability::FsRead,
            Capability::FsWrite,
            Capability::Plugin,
        ]
    }

    /// Why a script might legitimately want this, shown when one is denied.
    pub fn rationale(self) -> &'static str {
        match self {
            Capability::Subprocess => "run Python, R, or a containerised tool",
            Capability::Env => "read environment variables, including API keys",
            Capability::NetRead => "fetch from NCBI, Ensembl, or another service",
            Capability::NetWrite => "upload or POST to a network service",
            Capability::FsRead => "read files outside the run directory",
            Capability::FsWrite => "create or modify files",
            Capability::Plugin => "load a native plugin",
        }
    }
}

/// Which capability a builtin needs, or `None` when it is pure computation.
///
/// Names come from the `*_builtin_list()` functions in the sibling modules.
/// A name that is not listed here is unrestricted, so the listing must stay
/// ahead of the modules; the `sensitive_modules_are_fully_classified` test
/// holds that line by checking the live builtin lists rather than a copy.
pub fn required_capability(name: &str) -> Option<Capability> {
    match name {
        // ── Subprocess ──────────────────────────────────────────────────────
        // `py`/`r` are `exec(compile(...))` and `eval(parse(...))`: complete
        // interpreters, so granting these grants everything below them too.
        "py" | "r" => Some(Capability::Subprocess),
        "container_run" | "container_pull" | "tool" | "tool_pull" => Some(Capability::Subprocess),
        // These wrap external binaries through `run_checked`: rsync, ascp, and
        // the SRA toolkit. Being transfer verbs makes them read as network
        // calls, but each one spawns a process, which is the stronger claim.
        "rsync" | "aspera_download" | "sra_prefetch" | "sra_fastq" => Some(Capability::Subprocess),

        // ── Environment ─────────────────────────────────────────────────────
        "env" => Some(Capability::Env),

        // ── Network, sending ────────────────────────────────────────────────
        // Separated from reading because this is the half that carries data off
        // the machine. A script that reads UniProt is ordinary; one that POSTs
        // is making a claim about where your data goes.
        "http_post" => Some(Capability::NetWrite),
        "ftp_upload" | "sftp_upload" | "scp" | "s3_upload" | "gcs_upload" | "azure_upload" => {
            Some(Capability::NetWrite)
        }
        // `upload` reads a local file and POSTs it: the exfiltration primitive
        // with the file read already built in.
        "upload" => Some(Capability::NetWrite),

        // ── Network, fetching ───────────────────────────────────────────────
        "http_get" => Some(Capability::NetRead),
        // `download` fetches *and* writes; classified as the write so the
        // stricter of the two governs.
        "download" => Some(Capability::FsWrite),
        "chat" | "chat_code" | "llm_models" => Some(Capability::NetRead),
        // BioContainers registry queries. They fetch and return; nothing runs.
        "tool_search" | "tool_popular" | "tool_info" => Some(Capability::NetRead),
        // Catalogue lookups that answer from a built-in table until asked for a
        // named source, at which point they fetch.
        "bio_sources" => Some(Capability::NetRead),
        "ftp_download" | "ftp_list" | "sftp_download" | "s3_download" | "s3_list"
        | "gcs_download" | "gcs_list" | "azure_download" | "azure_list" => {
            Some(Capability::NetRead)
        }

        // ── Filesystem, writing ─────────────────────────────────────────────
        "write_text" | "write_lines" | "append_text" | "mkdir" | "remove" | "remove_dir"
        | "copy_file" | "rename_file" => Some(Capability::FsWrite),
        // Fetch-and-write, like `download`: classified as the write because
        // that is the stricter half and it lands bytes on disk.
        "ref_genome" | "bio_fetch" => Some(Capability::FsWrite),
        // Extracts an archive into a destination directory. Worth its own
        // mention because an archive decides its own member paths, so this
        // writes to names the calling script never spelled out.
        "unzip" => Some(Capability::FsWrite),

        // ── Filesystem, reading ─────────────────────────────────────────────
        "read_text" | "read_lines" | "list_dir" | "glob" | "file_exists" | "file_size"
        | "is_dir" | "is_file" => Some(Capability::FsRead),

        // Path arithmetic (`basename`, `path_join`, `extension`, `abs_path`)
        // touches no disk and stays unrestricted; so does `temp_file`, which
        // only names a path inside the sandbox's own scratch area.
        _ => None,
    }
}

/// What a policy permits. Cheap to clone; installed per-thread by [`with_policy`].
#[derive(Debug, Clone)]
pub struct Policy {
    allowed: BTreeSet<Capability>,
    /// When set, `FsRead`/`FsWrite` are additionally confined to this subtree.
    fs_root: Option<PathBuf>,
    /// When set, network hosts are restricted to this allowlist.
    net_hosts: Option<BTreeSet<String>>,
    /// Human label used in denial messages ("remote", "trusted").
    label: &'static str,
}

impl Default for Policy {
    fn default() -> Self {
        Self::trusted()
    }
}

impl Policy {
    /// Everything allowed. What a local `bl run script.bl` has always done, and
    /// what stays in force unless a caller deliberately narrows it.
    pub fn trusted() -> Self {
        Policy {
            allowed: Capability::all().into_iter().collect(),
            fs_root: None,
            net_hosts: None,
            label: "trusted",
        }
    }

    /// The default for code fetched from a URL.
    ///
    /// Reads are fine — fetching a reference genome is the ordinary case, and a
    /// script that cannot read its own inputs is useless. Everything that runs
    /// code, reads secrets, or sends data is denied until asked for by name.
    pub fn restricted() -> Self {
        Policy {
            allowed: [Capability::NetRead, Capability::FsRead, Capability::FsWrite]
                .into_iter()
                .collect(),
            fs_root: None,
            net_hosts: None,
            label: "remote",
        }
    }

    /// Deny everything; the base for building a policy up by hand.
    pub fn nothing() -> Self {
        Policy {
            allowed: BTreeSet::new(),
            fs_root: None,
            net_hosts: None,
            label: "sandbox",
        }
    }

    pub fn allow(mut self, capability: Capability) -> Self {
        self.allowed.insert(capability);
        self
    }

    pub fn allows(&self, capability: Capability) -> bool {
        self.allowed.contains(&capability)
    }

    /// Confine filesystem access to `root`, which must already be absolute.
    pub fn with_fs_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.fs_root = Some(root.into());
        self
    }

    pub fn with_net_hosts<I: IntoIterator<Item = String>>(mut self, hosts: I) -> Self {
        self.net_hosts = Some(hosts.into_iter().collect());
        self
    }

    pub fn with_label(mut self, label: &'static str) -> Self {
        self.label = label;
        self
    }

    pub fn label(&self) -> &'static str {
        self.label
    }

    /// The capabilities this policy grants, for run records and reports.
    pub fn granted(&self) -> Vec<Capability> {
        self.allowed.iter().copied().collect()
    }

    fn deny(&self, name: &str, capability: Capability) -> BioLangError {
        BioLangError::runtime(
            ErrorKind::PermissionDenied,
            format!(
                "{name}() needs the '{cap}' capability, which the {label} policy does not grant \
                 (it would let this script {why}). Re-run with --allow {cap} if you have read \
                 the script, or --trust to lift every restriction.",
                cap = capability.as_str(),
                label = self.label,
                why = capability.rationale(),
            ),
            None,
        )
    }

    /// Gate one builtin call. `Ok(())` means the call may proceed.
    pub fn check(&self, name: &str, args: &[Value]) -> Result<()> {
        let Some(capability) = required_capability(name) else {
            return Ok(());
        };
        if !self.allowed.contains(&capability) {
            return Err(self.deny(name, capability));
        }
        match capability {
            Capability::FsRead | Capability::FsWrite => self.check_paths(name, args),
            Capability::NetRead | Capability::NetWrite => self.check_hosts(name, args),
            _ => Ok(()),
        }
    }

    /// Reject any string argument that resolves outside `fs_root`.
    ///
    /// Every filesystem builtin takes its paths as leading string arguments, so
    /// checking the strings covers them without a per-builtin table. Checking
    /// too much is safe here: a non-path string that happens to escape the root
    /// is not something these builtins accept anyway.
    fn check_paths(&self, name: &str, args: &[Value]) -> Result<()> {
        let Some(root) = self.fs_root.as_ref() else {
            return Ok(());
        };
        for arg in args {
            let Value::Str(raw) = arg else { continue };
            if !escapes(root, raw) {
                continue;
            }
            return Err(BioLangError::runtime(
                ErrorKind::PermissionDenied,
                format!(
                    "{name}() was denied access to '{raw}': the {} policy confines file access \
                     to {}. Re-run with --trust to lift the restriction.",
                    self.label,
                    root.display()
                ),
                None,
            ));
        }
        Ok(())
    }

    fn check_hosts(&self, name: &str, args: &[Value]) -> Result<()> {
        let Some(hosts) = self.net_hosts.as_ref() else {
            return Ok(());
        };
        for arg in args {
            let Value::Str(raw) = arg else { continue };
            let Some(host) = url_host(raw) else { continue };
            if hosts.iter().any(|allowed| host_matches(allowed, &host)) {
                continue;
            }
            return Err(BioLangError::runtime(
                ErrorKind::PermissionDenied,
                format!(
                    "{name}() was denied a request to '{host}': the {} policy allows only {}. \
                     Re-run with --allow-host {host} to add it.",
                    self.label,
                    hosts.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
                None,
            ));
        }
        Ok(())
    }
}

/// Whether `candidate` resolves outside `root`.
///
/// Done lexically, without touching the disk, because the file usually does not
/// exist yet when a write is being checked and `canonicalize` would fail. That
/// means a symlink already inside the root can still point out of it — which is
/// exactly the class of hole that says this is a speed bump, and that the WASI
/// preopen, enforced by the OS below the interpreter, is the real boundary.
fn escapes(root: &Path, candidate: &str) -> bool {
    let path = Path::new(candidate);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    let mut depth: i32 = 0;
    let mut normalised = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                depth -= 1;
                normalised.pop();
            }
            Component::CurDir => {}
            other => {
                depth += 1;
                normalised.push(other);
            }
        }
        if depth < 0 {
            return true;
        }
    }
    !normalised.starts_with(root)
}

/// Host portion of a URL, or `None` when the string is not one.
fn url_host(value: &str) -> Option<String> {
    let rest = value
        .split_once("://")
        .map(|(_, rest)| rest)
        .or_else(|| value.strip_prefix("//"))?;
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|piece| !piece.is_empty())?;
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.split(':').next()?,
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

/// Exact host match, or a `.suffix` match for a leading-dot allowlist entry.
fn host_matches(allowed: &str, host: &str) -> bool {
    let allowed = allowed.to_ascii_lowercase();
    match allowed.strip_prefix('.') {
        Some(suffix) => host == suffix || host.ends_with(&format!(".{suffix}")),
        None => host == allowed,
    }
}

thread_local! {
    static CURRENT: RefCell<Policy> = RefCell::new(Policy::trusted());
}

/// Run `body` with `policy` in force on this thread, restoring the previous
/// policy afterwards.
///
/// Scoped rather than a global setter so a nested trusted evaluation cannot
/// leave the process permanently widened.
pub fn with_policy<T>(policy: Policy, body: impl FnOnce() -> T) -> T {
    let previous = CURRENT.with(|cell| cell.replace(policy));
    let outcome = body();
    CURRENT.with(|cell| *cell.borrow_mut() = previous);
    outcome
}

/// Install `policy` for the rest of this thread's life.
///
/// Unscoped, unlike [`with_policy`], because a process entry point has nothing
/// to restore to: `bl run <url>` decides the policy once, before any user code
/// exists, and every later evaluation on that thread is the untrusted script.
pub fn install(policy: Policy) {
    CURRENT.with(|cell| *cell.borrow_mut() = policy);
}

/// The policy in force on this thread.
pub fn current() -> Policy {
    CURRENT.with(|cell| cell.borrow().clone())
}

/// Gate a builtin call against the policy in force.
///
/// The fast path is a single `match` miss for the overwhelming majority of
/// builtins, which are pure computation and never reach the borrow.
pub fn check(name: &str, args: &[Value]) -> Result<()> {
    if required_capability(name).is_none() {
        return Ok(());
    }
    CURRENT.with(|cell| cell.borrow().check(name, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(value: &str) -> Value {
        Value::Str(value.into())
    }

    #[test]
    fn trusted_policy_permits_everything() {
        let policy = Policy::trusted();
        for name in ["py", "r", "env", "http_post", "container_run", "write_text"] {
            assert!(policy.check(name, &[s("x")]).is_ok(), "{name} was denied");
        }
    }

    #[test]
    fn restricted_policy_denies_code_execution_and_secrets() {
        let policy = Policy::restricted();
        for name in ["py", "r", "container_run", "tool", "env", "http_post"] {
            assert!(policy.check(name, &[s("x")]).is_err(), "{name} was allowed");
        }
    }

    #[test]
    fn restricted_policy_still_allows_ordinary_analysis() {
        let policy = Policy::restricted();
        for name in ["http_get", "read_text", "write_text", "len", "map"] {
            assert!(policy.check(name, &[s("x")]).is_ok(), "{name} was denied");
        }
    }

    #[test]
    fn denial_message_names_the_flag_that_lifts_it() {
        let error = Policy::restricted()
            .check("py", &[s("print(1)")])
            .unwrap_err();
        let text = error.to_string();
        assert!(text.contains("--allow subprocess"), "{text}");
        assert!(text.contains("--trust"), "{text}");
    }

    #[test]
    fn fs_root_confines_relative_and_absolute_escapes() {
        let root = PathBuf::from(if cfg!(windows) { r"C:\run" } else { "/run" });
        let policy = Policy::restricted().with_fs_root(root);
        assert!(policy.check("write_text", &[s("out.txt")]).is_ok());
        assert!(policy.check("write_text", &[s("nested/out.txt")]).is_ok());
        assert!(policy.check("write_text", &[s("../escape.txt")]).is_err());
        assert!(policy
            .check("write_text", &[s("a/../../escape.txt")])
            .is_err());
        let absolute = if cfg!(windows) {
            r"C:\Windows\System32\drivers\etc\hosts"
        } else {
            "/etc/passwd"
        };
        assert!(policy.check("read_text", &[s(absolute)]).is_err());
    }

    #[test]
    fn a_descent_that_returns_inside_the_root_is_allowed() {
        let root = PathBuf::from(if cfg!(windows) { r"C:\run" } else { "/run" });
        let policy = Policy::restricted().with_fs_root(root);
        assert!(policy.check("write_text", &[s("a/b/../c.txt")]).is_ok());
    }

    #[test]
    fn host_allowlist_admits_only_listed_hosts() {
        let policy = Policy::restricted().with_net_hosts([
            "rest.uniprot.org".to_string(),
            ".ncbi.nlm.nih.gov".to_string(),
        ]);
        assert!(policy
            .check(
                "http_get",
                &[s("https://rest.uniprot.org/uniprotkb/P04637")]
            )
            .is_ok());
        assert!(policy
            .check(
                "http_get",
                &[s(
                    "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi"
                )]
            )
            .is_ok());
        assert!(policy
            .check("http_get", &[s("https://evil.tld/collect")])
            .is_err());
    }

    #[test]
    fn host_allowlist_is_not_fooled_by_userinfo_or_suffix_tricks() {
        let policy = Policy::restricted().with_net_hosts(["rest.uniprot.org".to_string()]);
        // `user@host` — the host is what follows the last '@', not the first.
        assert!(policy
            .check("http_get", &[s("https://rest.uniprot.org@evil.tld/x")])
            .is_err());
        // A suffix that merely ends with the allowed name is a different host.
        assert!(policy
            .check("http_get", &[s("https://notrest.uniprot.org.evil.tld/x")])
            .is_err());
        // A port does not change the host.
        assert!(policy
            .check("http_get", &[s("https://rest.uniprot.org:443/x")])
            .is_ok());
    }

    #[test]
    fn url_host_parses_the_shapes_that_matter() {
        assert_eq!(
            url_host("https://EXAMPLE.com/x"),
            Some("example.com".into())
        );
        assert_eq!(url_host("http://[::1]:8080/x"), Some("::1".into()));
        assert_eq!(url_host("not a url"), None);
        assert_eq!(url_host("https://"), None);
    }

    #[test]
    fn policy_is_restored_after_a_scoped_run() {
        assert!(current().allows(Capability::Subprocess));
        with_policy(Policy::restricted(), || {
            assert!(!current().allows(Capability::Subprocess));
        });
        assert!(current().allows(Capability::Subprocess));
    }

    #[test]
    fn capability_parse_round_trips_every_variant() {
        for capability in Capability::all() {
            assert_eq!(Capability::parse(capability.as_str()), Some(capability));
        }
        assert_eq!(Capability::parse("nonsense"), None);
    }

    /// The classifier is a hand-written list beside modules that grow, so the
    /// interesting failure is not a wrong answer but a *missing* one: a new
    /// subprocess or network builtin lands and silently defaults to
    /// unrestricted. This reads the live builtin lists rather than a copy, so
    /// adding one without classifying it fails here.
    #[cfg(feature = "native")]
    #[test]
    fn sensitive_modules_are_fully_classified() {
        let mut unclassified = Vec::new();
        let sensitive = [
            crate::interop::interop_builtin_list(),
            crate::container::container_builtin_list(),
            crate::http::http_builtin_list(),
            crate::transfer::transfer_builtin_list(),
            crate::llm::llm_builtin_list(),
        ];
        for list in sensitive.iter().flatten() {
            let (name, _) = list;
            // Status probes report what is installed and reach nothing.
            if matches!(
                *name,
                "interop_status" | "container_available" | "tool_available" | "tool_list"
            ) {
                continue;
            }
            if required_capability(name).is_none() {
                unclassified.push(*name);
            }
        }
        assert!(
            unclassified.is_empty(),
            "these builtins reach outside the interpreter but no capability governs them: {unclassified:?}"
        );
    }
}
