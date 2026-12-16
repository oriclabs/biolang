//! Capability policy for untrusted code.
//!
//! A BioLang script is source, not data: `py()` compiles arbitrary Python,
//! `container_run()` reaches a shell with the host bind-mounted, `env()` reads
//! every secret in the process environment, and `http_post()` will send them
//! anywhere. Running a script somebody linked you is therefore `curl | bash`
//! with a friendlier extension.
//!
//! The real answer to that is the WASM sandbox, where the dangerous modules are
//! not blocked but absent — `container`, `http`, `interop`, `apis` and the
//! rest sit behind `#[cfg(feature = "native")]`, and a build without that
//! feature cannot reach them however hard it tries. What it can do with files
//! is what the program around it offers (`bl_core::disk::host`): a web page
//! gives no way to write one, and the npm package only with `{ write: true }`. A deny-list is a list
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

/// Every capability a builtin needs; empty when the policy does not govern it.
///
/// A builtin can need more than one: `download` fetches and writes, and the
/// cloud transfer verbs both reach the network and spawn a command-line tool.
/// All of them must be granted.
///
/// A name that is not listed here is unrestricted, so the listing has to stay
/// ahead of the modules. Two tests hold that line: every registered builtin
/// must be either classified here or named in `ungated_builtins.txt`, so adding
/// a builtin without deciding which it is fails the build.
pub fn required_capabilities(name: &str) -> &'static [Capability] {
    use Capability::{Env, FsRead, FsWrite, NetRead, NetWrite, Subprocess};
    match name {
        // ── Subprocess ──────────────────────────────────────────────────────
        // `py`/`r` are `exec(compile(...))` and `eval(parse(...))`, and `shell`
        // is a shell: complete interpreters, so granting these grants
        // everything below them too.
        "py" | "r" | "shell" => &[Subprocess],
        "container_run" | "container_pull" | "tool" | "tool_pull" => &[Subprocess],
        // These wrap external binaries through `run_checked`: rsync, ascp, and
        // the SRA toolkit. Being transfer verbs makes them read as network
        // calls, but each one spawns a process, which is the stronger claim.
        "rsync" | "aspera_download" | "sra_prefetch" | "sra_fastq" => &[Subprocess],
        // `msa` hands the sequences to mafft or muscle when one is installed.
        // `doctor` runs version probes for every tool it knows about.
        "msa" | "doctor" => &[Subprocess],
        // The cloud and ssh transfer verbs run `aws`, `gsutil`, `scp` or
        // `sftp` with arguments the script chose, so they need both halves.
        "scp" | "sftp_upload" | "s3_upload" | "gcs_upload" | "azure_upload" => {
            &[Subprocess, NetWrite]
        }
        "sftp_download" | "s3_download" | "s3_list" | "gcs_download" | "gcs_list"
        | "azure_download" | "azure_list" => &[Subprocess, NetRead],

        // ── Environment ─────────────────────────────────────────────────────
        "env" | "api_key" => &[Env],
        // A service's address, after the BIOLANG_<SERVICE>_URL variables and
        // ~/.biolang/apis.yaml: what they say is the user's, as an API key is.
        "api_url" | "api_endpoints" => &[Env],

        // ── Network, sending ────────────────────────────────────────────────
        // Separated from reading because this is the half that carries data off
        // the machine. A script that reads UniProt is ordinary; one that POSTs
        // is making a claim about where your data goes.
        "http_post" | "api_post" => &[NetWrite],
        // Messages to a webhook or mailbox the script names: the same
        // exfiltration channel as a POST, with a friendlier name.
        "slack" | "teams" | "telegram" | "discord" | "notify" | "email" => &[NetWrite],
        // `upload` reads a local file and sends it: the exfiltration primitive
        // with the file read already built in.
        "upload" | "ftp_upload" => &[NetWrite, FsRead],

        // ── Network, fetching ───────────────────────────────────────────────
        "http_get" | "api_get" => &[NetRead],
        // A prompt is data leaving the machine, sent with the user's key.
        "chat" | "chat_code" => &[NetWrite],
        "llm_models" => &[NetRead],
        // BioContainers registry queries. They fetch and return; nothing runs.
        "tool_search" | "tool_popular" | "tool_info" => &[NetRead],
        "biocontainers_search"
        | "biocontainers_popular"
        | "biocontainers_info"
        | "biocontainers_versions" => &[NetRead],
        // Catalogue lookups that answer from a built-in table until asked for a
        // named source, at which point they fetch.
        "bio_sources" => &[NetRead],
        "ftp_list" => &[NetRead],
        // Fetch and write to disk.
        "download" | "ftp_download" | "ref_genome" | "bio_fetch" => &[NetRead, FsWrite],
        // Installs into ~/.biolang/packages, and so changes what later
        // imports run.
        "package_update" => &[NetRead, FsWrite],
        "package_version" => &[FsRead],

        // ── Filesystem, writing ─────────────────────────────────────────────
        "write_text" | "write_lines" | "append_text" | "mkdir" | "remove" | "remove_dir"
        | "copy_file" | "rename_file" => &[FsWrite],
        // Extracts an archive into a destination directory. Worth its own
        // mention because an archive decides its own member paths, so this
        // writes to names the calling script never spelled out.
        "unzip" => &[FsWrite],
        "write_csv" | "write_tsv" | "write_json" | "write_parquet" | "write_anndata"
        | "write_html" | "write_markdown" | "write_excel" => &[FsWrite],
        "write_fasta" | "write_fastq" | "write_bed" | "write_bedgraph" | "write_vcf"
        | "write_gff" | "write_genbank" | "write_alignment" => &[FsWrite],
        "save_svg" | "save_png" | "save_pdf" | "save_plot" => &[FsWrite],
        "tee" | "checkpoint" => &[FsWrite],
        // Read one file and write another.
        "gzip" | "gunzip" | "bgzip" => &[FsRead, FsWrite],
        // Reads the file and writes the .bai, .fai or .tbi beside it.
        "index_file" => &[FsRead, FsWrite],
        // Read one file of reads and write another.
        "trim_reads" | "trim_adapters" | "trim_quality" | "filter_reads" => &[FsWrite],
        // Opens the database file, creating it when it is missing.
        "sqlite" => &[FsWrite],

        // ── Filesystem, reading ─────────────────────────────────────────────
        "read_text" | "read_lines" | "list_dir" | "glob" | "file_exists" | "file_size"
        | "is_dir" | "is_file" => &[FsRead],
        // Tables.
        "csv" | "tsv" | "read_csv" | "read_tsv" | "read_json" | "read_parquet" | "read_sav"
        | "read_excel" | "excel_sheets" | "read_dta" | "read_pzfx" | "pzfx_tables" | "read_xpt"
        | "xpt_members" | "read_sas" | "read_mzml" | "mzml_chromatograms" | "read_f64_matrix"
        | "read_gmt" | "read_pdf" | "load_maxquant" => &[FsRead],
        // Sequence, interval, variant and alignment files, as streams and as
        // tables, and the builtins that open such a file to summarise it.
        "fasta" | "fastq" | "bed" | "gff" | "vcf" | "sam" | "bam" | "cram" | "maf" | "bedgraph"
        | "genbank" | "read_genbank" | "read_blast" | "read_hmmer" | "alignments"
        | "read_alignment" | "read_structure" => &[FsRead],
        "read_fasta" | "read_fastq" | "read_bed" | "read_gff" | "read_gtf" | "read_vcf"
        | "read_sam" | "read_bam" | "read_cram" | "read_maf" | "read_bedgraph" | "read_bigwig"
        | "bigwig" => &[FsRead],
        "fasta_stats" | "sam_header" | "validate" | "vcf_filter" | "read_stats"
        | "detect_adapters" | "depth" | "insert_size" | "mapping_rate" | "coverage_hist"
        | "gc_bias" | "on_target" | "microsatellites" | "msi_score" => &[FsRead],
        // Single-cell and ATAC inputs.
        "read_10x" | "read_10x_sparse" | "read_10x_h5" | "read_anndata" | "read_h5ad"
        | "atac_fragment_qc" | "atac_tss_qc" | "peak_matrix" | "peak_matrix_sparse"
        | "gene_activity" => &[FsRead],
        "nf_parse" | "config" | "count_lines" | "stream_lines" | "verify_checksum"
        | "resume_checkpoint" => &[FsRead],
        // Text or a path: see `takes_text_or_path`.
        "grep" | "grep_count" | "wc" | "fastq_stats" | "gc_per_read" | "read_quality_dist" => {
            &[FsRead]
        }

        // Path arithmetic (`basename`, `path_join`, `extension`, `abs_path`)
        // touches no disk and stays unrestricted; so does `temp_file`, which
        // only names a path inside the sandbox's own scratch area.
        _ => &[],
    }
}

/// The first capability a builtin needs, or `None` when the policy does not
/// govern it. See [`required_capabilities`] for the whole list.
pub fn required_capability(name: &str) -> Option<Capability> {
    required_capabilities(name).first().copied()
}

/// Builtins whose first argument is either text to work on or the path of a
/// file holding it. A string is only a path for them when such a file exists.
fn takes_text_or_path(name: &str) -> bool {
    matches!(
        name,
        "grep" | "grep_count" | "wc" | "fastq_stats" | "gc_per_read" | "read_quality_dist"
    )
}

/// Whether a string names a local file in address form: `file:` in any case,
/// with or without the slashes.
fn is_file_address(value: &str) -> bool {
    value
        .trim_start()
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
}

/// The user's home folder, found the way module resolution finds it, so the
/// import check and the resolver agree on where installed code lives. They
/// once did not: one read `USERPROFILE`, the other asked Windows directly.
#[cfg(feature = "native")]
pub(crate) fn user_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
}

/// Whether a string argument is a URL: a scheme, `://`, and no whitespace.
/// Stricter than [`url_host`], which is only handed strings already known to
/// be addresses; this one is asked about file contents and patterns too.
fn is_url(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    !rest.is_empty()
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        && !value.contains(char::is_whitespace)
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
    /// The package whose manifest narrowed this policy, if one did; denial
    /// messages then name the package and what it declares.
    package: Option<std::sync::Arc<bl_core::value::PackageLimit>>,
    /// The policy before a package narrowed it: what decides whether the
    /// package may import its own files and installed packages.
    host: Option<Box<Policy>>,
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
            package: None,
            host: None,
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
            package: None,
            host: None,
        }
    }

    /// Deny everything; the base for building a policy up by hand.
    pub fn nothing() -> Self {
        Policy {
            allowed: BTreeSet::new(),
            fs_root: None,
            net_hosts: None,
            label: "sandbox",
            package: None,
            host: None,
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

    /// This policy, narrowed to what a package declares: what both allow.
    /// The file root and the host list stay as they are, since a package
    /// cannot widen them either.
    pub fn within(&self, limit: &std::sync::Arc<bl_core::value::PackageLimit>) -> Policy {
        let declared: BTreeSet<Capability> = limit
            .capabilities
            .iter()
            .filter_map(|name| Capability::parse(name))
            .collect();
        Policy {
            allowed: self.allowed.intersection(&declared).copied().collect(),
            fs_root: self.fs_root.clone(),
            net_hosts: self.net_hosts.clone(),
            label: self.label,
            package: Some(limit.clone()),
            // Kept once: narrowing an already narrowed policy keeps the host.
            host: Some(self.host.clone().unwrap_or_else(|| Box::new(self.clone()))),
        }
    }

    /// The capabilities this policy grants, for run records and reports.
    pub fn granted(&self) -> Vec<Capability> {
        self.allowed.iter().copied().collect()
    }

    fn deny(&self, name: &str, capability: Capability) -> BioLangError {
        if let Some(limit) = &self.package {
            if !limit
                .capabilities
                .iter()
                .any(|c| Capability::parse(c) == Some(capability))
            {
                let declared = if limit.capabilities.is_empty() {
                    "none".to_string()
                } else {
                    limit.capabilities.join(", ")
                };
                return BioLangError::runtime(
                    ErrorKind::PermissionDenied,
                    format!(
                        "{what} needs the '{cap}' capability, which the {package} package does \
                         not declare (its biolang.toml lists: {declared}). A package's code can \
                         do only what its manifest declares, whatever the script allows.",
                        what = described(name),
                        cap = capability.as_str(),
                        package = limit.package,
                    ),
                    None,
                );
            }
        }
        BioLangError::runtime(
            ErrorKind::PermissionDenied,
            format!(
                "{what} needs the '{cap}' capability, which the {label} policy does not grant \
                 (it would let this script {why}). Re-run with --allow {cap} if you have read \
                 the script, or --trust to lift every restriction.",
                what = described(name),
                cap = capability.as_str(),
                label = self.label,
                why = capability.rationale(),
            ),
            None,
        )
    }

    /// Gate one builtin call. `Ok(())` means the call may proceed.
    pub fn check(&self, name: &str, args: &[Value]) -> Result<()> {
        let needed = required_capabilities(name);
        if needed.is_empty() {
            return Ok(());
        }
        // A package reads the files it ships (its tables, its panels) without
        // declaring fs-read: a read whose every path is inside the package's
        // folder is for the host to allow or not.
        if let (Some(limit), Some(host), [Capability::FsRead]) = (&self.package, &self.host, needed)
        {
            let mut paths = args.iter().filter_map(|arg| match arg {
                Value::Str(path) if !is_url(path) => Some(path),
                _ => None,
            });
            let all_inside = limit.root.as_ref().is_some_and(|root| {
                let mut any = false;
                let ok = paths.all(|path| {
                    any = true;
                    let path = Path::new(path.as_str());
                    path.is_absolute() && inside(path, root)
                });
                any && ok
            });
            if !self.allowed.contains(&Capability::FsRead) && all_inside {
                return host.check(name, args);
            }
        }
        for capability in needed {
            if !self.allowed.contains(capability) {
                return Err(self.deny(name, *capability));
            }
        }
        let reads_files = needed.contains(&Capability::FsRead);
        let touches_files = reads_files || needed.contains(&Capability::FsWrite);
        let reaches_network =
            needed.contains(&Capability::NetRead) || needed.contains(&Capability::NetWrite);
        // The readers fetch when handed a URL, so a URL makes the call a
        // network request whatever the builtin is called.
        let fetches = reads_files
            && args
                .iter()
                .any(|arg| matches!(arg, Value::Str(raw) if is_url(raw)));
        if fetches && !self.allowed.contains(&Capability::NetRead) {
            return Err(self.deny(name, Capability::NetRead));
        }
        if touches_files {
            self.check_paths(name, args)?;
        }
        if reaches_network || fetches {
            self.check_hosts(name, args)?;
        }
        Ok(())
    }

    /// Gate something that is not a builtin call: loading a plugin.
    pub fn require(&self, capability: Capability, what: &str) -> Result<()> {
        if self.allowed.contains(&capability) {
            Ok(())
        } else {
            Err(self.deny(what, capability))
        }
    }

    /// Whether file access is confined to a folder.
    pub fn confines_files(&self) -> bool {
        self.fs_root.is_some()
    }

    /// Gate a write to a path the builtin chose itself, which the argument
    /// check in [`Policy::check`] therefore never saw.
    pub fn check_write_path(&self, what: &str, path: &str) -> Result<()> {
        let Some(root) = self.fs_root.as_ref() else {
            return Ok(());
        };
        if !escapes(root, path) {
            return Ok(());
        }
        Err(BioLangError::runtime(
            ErrorKind::PermissionDenied,
            format!(
                "{what} was denied access to '{path}': the {} policy confines file access to {}. Give a destination inside that folder, or re-run with --trust to lift the restriction.",
                self.label,
                root.display(),
            ),
            None,
        ))
    }

    /// Gate `import` of the module file at `resolved` (already canonical).
    ///
    /// An import reads a file and runs it, and it is a statement, so it never
    /// passes through [`Policy::check`]. Without this a confined script could
    /// read outside its folder by importing.
    pub fn check_import(&self, resolved: &Path) -> Result<()> {
        // A package's code loads its own files and the installed packages it
        // uses without declaring fs-read: that is reading code, not data. The
        // host still decides whether such an import may happen.
        if let (Some(limit), Some(host)) = (&self.package, &self.host) {
            if !self.allowed.contains(&Capability::FsRead)
                && (limit
                    .root
                    .as_ref()
                    .is_some_and(|root| inside(resolved, root))
                    || installed_code(resolved))
            {
                return host.check_import(resolved);
            }
        }
        if !self.allowed.contains(&Capability::FsRead) {
            return Err(self.deny("an import", Capability::FsRead));
        }
        let Some(root) = self.fs_root.as_ref() else {
            return Ok(());
        };
        // Compare like with like: the module path is canonical, so the root
        // must be too (on Windows that adds a prefix a plain path lacks).
        let canonical_root = root.canonicalize().unwrap_or_else(|_| root.clone());
        if resolved.starts_with(&canonical_root) || resolved.starts_with(root) {
            return Ok(());
        }
        // Installed code stays importable: a confined script that could not
        // use the standard library or an installed package would be useless,
        // and it cannot write to these folders.
        #[cfg(feature = "native")]
        if let Some(home) = user_home() {
            for folder in ["stdlib", "packages", "bundled-packages"] {
                let installed = home.join(".biolang").join(folder);
                let canonical = installed
                    .canonicalize()
                    .unwrap_or_else(|_| installed.clone());
                if resolved.starts_with(&canonical) || resolved.starts_with(&installed) {
                    return Ok(());
                }
            }
        }
        Err(BioLangError::runtime(
            ErrorKind::PermissionDenied,
            format!(
                "an import was denied access to '{}': the {} policy confines file access to {}. Re-run with --trust to lift the restriction.",
                resolved.display(),
                self.label,
                root.display(),
            ),
            None,
        ))
    }

    /// Gate a request about to be made to `url`, for the clients that choose
    /// their own address and so never show it to [`Policy::check`].
    pub fn check_request(&self, url: &str) -> Result<()> {
        if !self.allowed.contains(&Capability::NetRead)
            && !self.allowed.contains(&Capability::NetWrite)
        {
            return Err(self.deny("this request", Capability::NetRead));
        }
        self.check_hosts("this request", &[Value::Str(url.to_string())])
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
        let text_or_path = takes_text_or_path(name);
        // The second argument of these is a region such as `chr1:100-200`,
        // never a path. Read as one, a sequence named `C` is a drive letter
        // and one named `file` is a file: address.
        let region_at = matches!(
            name,
            "read_bam"
                | "read_vcf"
                | "read_bed"
                | "read_gff"
                | "read_gtf"
                | "read_fasta"
                | "read_bigwig"
                | "read_cram"
                | "bam"
                | "vcf"
                | "bed"
                | "gff"
                | "fasta"
                | "bigwig"
                | "cram"
        )
        .then_some(1);
        // Files a builtin is given inside its options record rather than as
        // an argument: the reference genome a CRAM is decoded against.
        let record_paths: &[&str] = match name {
            "read_cram" | "cram" => &["reference"],
            _ => &[],
        };
        let mut strings: Vec<&String> = Vec::new();
        for (position, arg) in args.iter().enumerate() {
            match arg {
                Value::Str(raw) if region_at != Some(position) => strings.push(raw),
                Value::Record(fields) => {
                    for key in record_paths {
                        if let Some(Value::Str(raw)) = fields.get(*key) {
                            strings.push(raw);
                        }
                    }
                }
                _ => {}
            }
        }
        for raw in strings {
            // `file:` names a local file in address form. SQLite and some
            // readers accept it, the host check has no host to look at, and
            // read as a path it looks like a harmless relative name. Under
            // confinement it is refused, whatever follows the colon.
            if is_file_address(raw) && !(text_or_path && raw.contains(char::is_whitespace)) {
                return Err(BioLangError::runtime(
                    ErrorKind::PermissionDenied,
                    format!(
                        "{name}() was given a file: address ('{raw}'): the {} policy confines file access to {}, so name the file by a plain path inside it. Re-run with --trust to lift the restriction.",
                        self.label,
                        root.display()
                    ),
                    None,
                ));
            }
            // A URL is the host check's business, not a path.
            if is_url(raw) || !escapes(root, raw) {
                continue;
            }
            if text_or_path && !Path::new(raw.as_str()).is_file() {
                continue;
            }
            return Err(BioLangError::runtime(
                ErrorKind::PermissionDenied,
                format!(
                    "{what} was denied access to '{raw}': the {} policy confines file access \
                     to {}. Re-run with --trust to lift the restriction.",
                    self.label,
                    root.display(),
                    what = described(name),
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
                    "{what} was denied a request to '{host}': the {} policy allows only {}. \
                     Re-run with --allow-host {host} to add it.",
                    self.label,
                    hosts.iter().cloned().collect::<Vec<_>>().join(", "),
                    what = described(name),
                ),
                None,
            ));
        }
        Ok(())
    }
}

/// How a denial names what was refused: a builtin as a call, anything else as
/// the phrase it was given.
fn described(name: &str) -> String {
    if name.contains(' ') {
        name.to_string()
    } else {
        format!("{name}()")
    }
}

/// Whether `candidate` resolves outside `root`.
///
/// Decided lexically first, because the file usually does not exist yet when a
/// write is being checked and `canonicalize` would fail. Only a path that looks
/// outside is resolved through the disk, so a path that names the root by a
/// link is not refused. A symlink already inside the root can still point out
/// of it — which is exactly the class of hole that says this is a speed bump,
/// and that the WASI preopen, enforced by the OS below the interpreter, is the
/// real boundary.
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
    if normalised.starts_with(root) {
        return false;
    }
    !inside_once_resolved(root, &normalised)
}

/// Whether `path` is inside `root` once symlinks and junctions in both are
/// resolved. The same folder can be spelt two ways (on macOS /var is a link to
/// /private/var, and bl starts in the resolved form), and refusing a file that
/// is really inside the folder only makes scripts fail. Only the part of
/// `path` that exists is resolved; the rest, such as a file about to be
/// written, is appended as written.
#[cfg(not(target_arch = "wasm32"))]
fn inside_once_resolved(root: &Path, path: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let mut existing = path;
    let mut rest = Vec::new();
    let resolved = loop {
        if let Ok(resolved) = existing.canonicalize() {
            break resolved;
        }
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            return false;
        };
        rest.push(name);
        existing = parent;
    };
    let full = rest
        .iter()
        .rev()
        .fold(resolved, |path, name| path.join(name));
    full.starts_with(root)
}

#[cfg(target_arch = "wasm32")]
fn inside_once_resolved(_root: &Path, _path: &Path) -> bool {
    false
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

/// Whether `path` is inside `folder`, comparing canonical forms as well.
/// The path is resolved first (links, `..`), so it cannot climb out.
fn inside(path: &Path, folder: &Path) -> bool {
    let canonical = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    match path.canonicalize() {
        Ok(resolved) => resolved.starts_with(&canonical) || resolved.starts_with(folder),
        // Not there to resolve: only a path with no `..` can be judged.
        Err(_) => {
            !path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
                && (path.starts_with(&canonical) || path.starts_with(folder))
        }
    }
}

/// Whether `path` is in a folder of installed BioLang code: the user's
/// standard library and packages, or the packages beside the executable.
fn installed_code(path: &Path) -> bool {
    #[cfg(feature = "native")]
    {
        if let Some(home) = user_home() {
            for folder in ["stdlib", "packages", "bundled-packages"] {
                if inside(path, &home.join(".biolang").join(folder)) {
                    return true;
                }
            }
        }
        if let Some(beside) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("packages")))
        {
            if inside(path, &beside) {
                return true;
            }
        }
    }
    let _ = path;
    false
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
    if required_capabilities(name).is_empty() {
        return Ok(());
    }
    CURRENT.with(|cell| cell.borrow().check(name, args))
}

/// Gate something that is not a builtin call against the policy in force.
pub fn require(capability: Capability, what: &str) -> Result<()> {
    CURRENT.with(|cell| cell.borrow().require(capability, what))
}

/// Gate a write to a builtin-chosen `path` against the policy in force.
pub fn check_write_path(what: &str, path: &str) -> Result<()> {
    CURRENT.with(|cell| cell.borrow().check_write_path(what, path))
}

/// Whether the policy in force confines file access to a folder.
pub fn confines_files() -> bool {
    CURRENT.with(|cell| cell.borrow().confines_files())
}

/// Gate an `import` of the module file at `resolved` against the policy in force.
pub fn check_import(resolved: &Path) -> Result<()> {
    CURRENT.with(|cell| cell.borrow().check_import(resolved))
}

/// Gate a request to `url` against the policy in force.
pub fn check_request(url: &str) -> Result<()> {
    CURRENT.with(|cell| cell.borrow().check_request(url))
}

/// The same, in the shape `bl-apis` asks for: it cannot see this crate, so it
/// is handed this function and calls it before every request.
#[cfg(feature = "apis")]
pub(crate) fn guard_api_request(url: &str) -> std::result::Result<(), String> {
    check_request(url).map_err(|error| error.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(value: &str) -> Value {
        Value::Str(value.into())
    }

    // The database clients are the `apis` package; what the engine keeps for
    // them is classified by what each builtin does, so the pure helpers the
    // package is written with still work offline.
    #[test]
    fn the_engine_side_of_the_database_clients_needs_only_what_it_uses() {
        use Capability::*;
        for (name, needs) in [
            ("api_get", &[NetRead][..]),
            ("api_post", &[NetWrite][..]),
            ("biocontainers_search", &[NetRead][..]),
            ("biocontainers_popular", &[NetRead][..]),
            ("biocontainers_info", &[NetRead][..]),
            ("biocontainers_versions", &[NetRead][..]),
            ("api_key", &[Env][..]),
            ("api_url", &[Env][..]),
            ("api_endpoints", &[Env][..]),
            ("url_encode", &[][..]),
            ("biolang_version", &[][..]),
            ("bio_icon", &[][..]),
            ("api_check", &[][..]),
        ] {
            assert_eq!(required_capabilities(name), needs, "{name}");
        }
        let offline = Policy::nothing();
        for name in ["url_encode", "biolang_version", "bio_icon", "api_check"] {
            assert!(
                offline.check(name, &[s("a b")]).is_ok(),
                "{name} was denied"
            );
        }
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

    /// Link `link` to the directory `target`: a symlink on Unix, a junction
    /// on Windows (which needs no special privilege).
    #[cfg(not(target_arch = "wasm32"))]
    fn link_dir(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "could not create a junction");
        }
    }

    // On macOS /var is a symlink to /private/var, so the folder bl starts in
    // and the paths a script names can spell the same place two ways.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_path_through_a_link_to_the_root_is_inside_it() {
        let base = tempfile::tempdir().unwrap();
        let real = base.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("data.txt"), "x").unwrap();
        let alias = base.path().join("alias");
        link_dir(&real, &alias);
        let real_root = real.canonicalize().unwrap();
        let through_alias = alias.join("data.txt").to_string_lossy().to_string();
        let new_file = alias.join("out.txt").to_string_lossy().to_string();

        // Root resolved, path spelt through the link: as on macOS.
        let policy = Policy::restricted().with_fs_root(&real_root);
        assert!(policy.check("read_text", &[s(&through_alias)]).is_ok());
        assert!(policy.check("write_text", &[s(&new_file)]).is_ok());

        // Root spelt through the link, path resolved.
        let policy = Policy::restricted().with_fs_root(&alias);
        let resolved = real_root.join("data.txt").to_string_lossy().to_string();
        assert!(policy.check("read_text", &[s(&resolved)]).is_ok());

        // Resolving links must not let in a path that is outside however it
        // is spelt.
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "x").unwrap();
        let elsewhere = base.path().join("elsewhere");
        link_dir(outside.path(), &elsewhere);
        let policy = Policy::restricted().with_fs_root(&real_root);
        let secret = elsewhere.join("secret.txt").to_string_lossy().to_string();
        assert!(policy.check("read_text", &[s(&secret)]).is_err());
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

    /// Builtins the policy deliberately leaves alone, one per line.
    const UNGATED: &str = include_str!("ungated_builtins.txt");

    fn ungated() -> BTreeSet<&'static str> {
        UNGATED
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    }

    /// The default is the dangerous direction: a builtin nobody classified is
    /// unrestricted. So every builtin has to be accounted for, either with a
    /// capability or by name in the ungated list, and a new one fails here
    /// until somebody decides.
    #[cfg(feature = "native")]
    #[test]
    fn every_builtin_is_classified_or_listed_as_ungated() {
        let ungated = ungated();
        let undecided: Vec<&str> = crate::builtins::all_builtin_names()
            .into_iter()
            .filter(|name| required_capabilities(name).is_empty() && !ungated.contains(name))
            .collect();
        assert!(
            undecided.is_empty(),
            "decide whether these builtins reach outside the interpreter: give each a \
             capability in required_capabilities, or add it to ungated_builtins.txt: {undecided:?}"
        );
    }

    #[cfg(feature = "native")]
    #[test]
    fn the_ungated_list_holds_only_real_unclassified_builtins() {
        let registered: BTreeSet<&str> = crate::builtins::all_builtin_names().into_iter().collect();
        let mut wrong = Vec::new();
        for name in ungated() {
            if !registered.contains(name) {
                wrong.push(format!("{name} is not a builtin"));
            } else if !required_capabilities(name).is_empty() {
                wrong.push(format!("{name} is classified"));
            }
        }
        assert!(wrong.is_empty(), "ungated_builtins.txt is stale: {wrong:?}");
    }

    #[test]
    fn a_builtin_can_need_two_capabilities() {
        let policy = Policy::restricted();
        // Net-read alone is not enough for a verb that also runs `aws`.
        assert!(policy
            .check("s3_download", &[s("s3://bucket/key")])
            .is_err());
        assert!(policy
            .allow(Capability::Subprocess)
            .check("s3_download", &[s("s3://bucket/key")])
            .is_ok());
        assert_eq!(
            required_capabilities("download"),
            &[Capability::NetRead, Capability::FsWrite]
        );
    }

    #[test]
    fn only_a_whole_string_address_counts_as_a_url() {
        assert!(is_url("https://example.com/x.csv"));
        assert!(is_url("s3://bucket/key"));
        assert!(!is_url("see https://example.com for details"));
        assert!(!is_url("a://"));
        assert!(!is_url("C:\\data\\x.csv"));
        assert!(!is_url("plain text"));
    }

    #[test]
    fn written_text_that_mentions_a_url_is_not_a_request() {
        let policy = Policy::restricted().with_net_hosts(["rest.uniprot.org".to_string()]);
        assert!(policy
            .check("write_text", &[s("out.txt"), s("see https://example.com")])
            .is_ok());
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
