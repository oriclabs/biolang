//! Capability registry, environment probe, and backend selection.
//!
//! A *capability* is an analysis step (e.g. `read_anndata_h5ad`,
//! `differential_expression`) that can be served by one or more *backends*
//! (native Rust, a local tool, a Python module, or a container image), listed
//! in precedence order. This module:
//!
//! - probes the live environment ([`probe_env`]),
//! - reports per-capability readiness (`bl doctor` → [`doctor_report`]),
//! - and picks a backend for a given context, with a human-readable reason
//!   for provenance/notification ([`select_backend`]).
//!
//! It is pure `std` — no interpreter dependency — so both the CLI and the
//! runtime dispatcher can share it.

use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

// ── Model ────────────────────────────────────────────────────────────────────

/// Where a capability can run, in the author's order of preference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backend {
    /// Built into `bl` unconditionally.
    Native,
    /// Built into `bl` only when compiled with the named cargo feature.
    NativeFeature(&'static str),
    /// An external executable expected on `PATH`.
    LocalTool(&'static str),
    /// A Python module (implies a working `python`).
    Python(&'static str),
    /// A container image / BioContainers tool (implies a container runtime).
    Container(&'static str),
}

impl Backend {
    /// Short human label for reports.
    pub fn label(&self) -> String {
        match self {
            Backend::Native => "native".into(),
            Backend::NativeFeature(f) => format!("native (--features {f})"),
            Backend::LocalTool(t) => format!("tool: {t}"),
            Backend::Python(m) => format!("python: {m}"),
            Backend::Container(i) => format!("container: {i}"),
        }
    }

    /// What the user must do to make this backend available.
    pub fn fix_hint(&self) -> String {
        match self {
            Backend::Native => "already available".into(),
            Backend::NativeFeature(f) => format!("rebuild with `cargo build --features {f}`"),
            Backend::LocalTool(t) => format!("install `{t}` and put it on PATH"),
            Backend::Python(m) => format!("`pip install {m}` (or use a container)"),
            Backend::Container(i) => {
                format!("install a container runtime, then `bl` will pull `{i}`")
            }
        }
    }
}

/// How native output relates to the reference implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fidelity {
    /// Native result is numerically equivalent to the reference tool.
    ReferenceEquivalent,
    /// Native result is fine for exploration but not a citeable reference.
    Exploration,
    /// Must use the reference tool; there is no trustworthy native path.
    ReferenceOnly,
}

impl Fidelity {
    pub fn label(&self) -> &'static str {
        match self {
            Fidelity::ReferenceEquivalent => "reference-equivalent",
            Fidelity::Exploration => "exploration-grade",
            Fidelity::ReferenceOnly => "reference-only",
        }
    }
}

/// An analysis step and the backends that can serve it.
#[derive(Debug, Clone)]
pub struct Capability {
    pub name: &'static str,
    pub description: &'static str,
    pub backends: Vec<Backend>,
    pub fidelity: Fidelity,
}

/// The registry of known capabilities.
pub fn registry() -> Vec<Capability> {
    use Backend::*;
    use Fidelity::*;
    vec![
        Capability {
            name: "read_10x",
            description: "Load 10x Genomics MTX matrices",
            backends: vec![Native],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            name: "read_anndata_zarr",
            description: "Read/write AnnData in Zarr form (pure-Rust, no C deps)",
            backends: vec![Native, Python("anndata")],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            name: "read_anndata_h5ad",
            description: "Read AnnData .h5ad (HDF5) and Cell Ranger .h5 (pure-Rust, no C deps)",
            backends: vec![Native, Python("anndata")],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            name: "write_anndata_h5ad",
            description: "Write AnnData .h5ad (HDF5)",
            backends: vec![Python("anndata"), Container("biocontainers/anndata")],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            name: "differential_expression",
            description: "Wilcoxon rank-sum marker genes with BH-FDR",
            backends: vec![Native],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            name: "dimreduce_pca",
            description: "Principal component analysis",
            backends: vec![Native],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            // Exact numeric replay is deliberately a process boundary. The
            // native CCA remains available and MIT-only; the optional provider
            // owns its R/GPL-family runtime and exchanges neutral matrices.
            name: "integrate_seurat_strict",
            description: "Strict Seurat 5.5.1 CCA/PCA numeric boundaries",
            backends: vec![LocalTool("bl-seurat-provider"), Native],
            fidelity: Exploration,
        },
        Capability {
            name: "embed_umap",
            description: "UMAP / t-SNE embedding",
            backends: vec![Native, Python("scanpy")],
            fidelity: Exploration,
        },
        Capability {
            name: "cluster_leiden",
            description: "Community-detection clustering",
            backends: vec![Native, Python("leidenalg")],
            fidelity: Exploration,
        },
        Capability {
            // Two engines, and the order matters. The GPL provider is listed
            // first because it is the one that reproduces `sctransform` v2:
            // measured against R 0.4.3 with glmGamPoi it agrees on theta to
            // 7.9e-8, on residuals to 1.6e-8 of the reference SD, and selects
            // the identical top-3,000 features. The native engine is derived
            // from the papers and lands at 98.2% feature agreement with
            // residuals within 1.9% of that SD -- fine for exploration, not a
            // number to publish as SCTransform.
            //
            // The provider is a separate GPL-3 program invoked as a process.
            // It is deliberately not a crate: linking it would make `bl` a
            // combined work and relicense the binary. `fidelity` below grades
            // the *native* path, which is why it is Exploration even though
            // the preferred backend is exact.
            name: "normalize_sctransform",
            description: "SCTransform v2 regularized negative-binomial normalization",
            backends: vec![
                LocalTool("bl-sctransform"),
                Container("oriclabs/sctransform-rs"),
                Native,
            ],
            fidelity: Exploration,
        },
        Capability {
            name: "integrate_scvi",
            description: "Deep-learning batch integration (scVI/scANVI)",
            backends: vec![Python("scvi"), Container("biocontainers/scvi-tools")],
            fidelity: ReferenceOnly,
        },
        Capability {
            name: "pseudobulk_deseq2",
            description: "Pseudobulk differential expression (DESeq2)",
            backends: vec![Container("biocontainers/bioconductor-deseq2")],
            fidelity: ReferenceOnly,
        },
        Capability {
            name: "align_fastq",
            description: "FASTQ → count matrix (upstream alignment)",
            backends: vec![Container("biocontainers/star"), LocalTool("STAR")],
            fidelity: ReferenceOnly,
        },
        Capability {
            name: "notebook_pdf",
            description: "Compile notebooks to PDF via Typst",
            backends: vec![LocalTool("typst")],
            fidelity: ReferenceEquivalent,
        },
        Capability {
            name: "code_import",
            description: "Convert Python/R/notebooks to BioLang",
            backends: vec![Native],
            fidelity: ReferenceEquivalent,
        },
    ]
}

// ── Environment probe ────────────────────────────────────────────────────────

/// A snapshot of what the current machine can run.
#[derive(Debug, Clone, Default)]
pub struct EnvReport {
    pub os: String,
    pub c_compiler: Option<String>,
    pub cmake: bool,
    pub python: Option<String>,
    pub python_modules: BTreeMap<String, bool>,
    pub container_runtime: Option<String>,
    pub container_daemon_up: bool,
    pub compiled_features: Vec<&'static str>,
    pub tools_on_path: BTreeMap<String, bool>,
    pub ram_gb: Option<f64>,
    /// Probes stopped at their deadline, by label.
    pub timed_out: Vec<String>,
}

/// How long one probe may run before it counts as not answering. A
/// container daemon that is starting, or a first Python import building its
/// caches, can otherwise hold `bl doctor` with nothing on screen.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// What running one program told us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// It could not be started: not on PATH.
    Missing,
    /// It ran and exited with a failure.
    Failed,
    /// It ran and exited 0.
    Succeeded,
    /// It was still running at the deadline and was stopped.
    TimedOut,
}

/// Run a program with no input and its output discarded, stopping it at
/// `timeout`.
pub fn run_probe(cmd: &str, args: &[&str], timeout: Duration) -> Probe {
    let child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return Probe::Missing;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Probe::Succeeded,
            Ok(Some(_)) => return Probe::Failed,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Probe::TimedOut;
            }
            Err(_) => return Probe::Failed,
        }
    }
}

/// How far `bl doctor` has got, for a progress line.
#[derive(Debug, Clone)]
pub struct ProbeProgress {
    pub done: usize,
    pub total: usize,
    /// What is still running, in the order it was started.
    pub waiting: Vec<String>,
}

/// One program to run, under a label for progress and the report.
struct ProbeSpec {
    label: String,
    cmd: String,
    args: Vec<String>,
}

impl ProbeSpec {
    fn new(label: impl Into<String>, cmd: &str, args: &[&str]) -> Self {
        Self {
            label: label.into(),
            cmd: cmd.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }
}

const PYTHON_MODULES: [&str; 4] = ["anndata", "scanpy", "scvi", "h5py"];

fn python_module_probes(python: &str) -> Vec<ProbeSpec> {
    PYTHON_MODULES
        .iter()
        .map(|module| {
            ProbeSpec::new(
                format!("{python}: import {module}"),
                python,
                &["-c", &format!("import {module}")],
            )
        })
        .collect()
}

/// Run every probe at once, each on its own thread, reporting progress as
/// each one finishes. They are independent programs, so the whole check
/// takes as long as the slowest one rather than the sum of them all.
fn run_probes(
    specs: Vec<ProbeSpec>,
    progress: &(dyn Fn(&ProbeProgress) + Sync),
    done_before: usize,
    total: usize,
) -> BTreeMap<String, Probe> {
    use std::sync::Mutex;
    let waiting = Mutex::new(specs.iter().map(|s| s.label.clone()).collect::<Vec<_>>());
    let results = Mutex::new(BTreeMap::new());
    let report = |waiting: &Vec<String>, results: &BTreeMap<String, Probe>| {
        progress(&ProbeProgress {
            done: done_before + results.len(),
            total,
            waiting: waiting.clone(),
        });
    };
    report(&waiting.lock().unwrap(), &results.lock().unwrap());
    std::thread::scope(|scope| {
        for spec in &specs {
            let (waiting, results, report) = (&waiting, &results, &report);
            scope.spawn(move || {
                let args: Vec<&str> = spec.args.iter().map(String::as_str).collect();
                let outcome = run_probe(&spec.cmd, &args, PROBE_TIMEOUT);
                let mut waiting = waiting.lock().unwrap();
                let mut results = results.lock().unwrap();
                waiting.retain(|label| label != &spec.label);
                results.insert(spec.label.clone(), outcome);
                report(&waiting, &results);
            });
        }
    });
    results.into_inner().unwrap()
}

/// Cargo features compiled into this build that gate native capabilities.
fn compiled_features() -> Vec<&'static str> {
    let mut features = Vec::new();
    #[cfg(feature = "gpu")]
    features.push("gpu");
    features
}

/// Best-effort total physical RAM in GB.
fn total_ram_gb() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: f64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
                return Some(kb / 1_048_576.0);
            }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
            ])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        Some(bytes / 1_073_741_824.0)
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()?;
        let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        Some(bytes / 1_073_741_824.0)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

/// Probe the machine: compilers, Python and its modules, container
/// runtimes, and every tool a capability names.
pub fn probe_env() -> EnvReport {
    probe_env_with_progress(&|_| {})
}

/// [`probe_env`], calling `progress` as each probe finishes.
pub fn probe_env_with_progress(progress: &(dyn Fn(&ProbeProgress) + Sync)) -> EnvReport {
    // Probe every tool the registry actually declares, not a hand-kept list.
    // The two used to be separate, so adding a `LocalTool` backend left it
    // permanently undetected: `select_backend` looks the name up in this map
    // and an absent key reads as "not installed". The capability would report
    // a working fallback and never mention the preferred backend, even with
    // the tool sitting on PATH. `samtools` and `cmake` are probed for the
    // environment section rather than for a backend.
    let mut tools: Vec<&'static str> = registry()
        .into_iter()
        .flat_map(|capability| capability.backends.into_iter())
        .filter_map(|backend| match backend {
            Backend::LocalTool(tool) => Some(tool),
            _ => None,
        })
        .chain(["samtools", "cmake"])
        .collect();
    tools.sort_unstable();
    tools.dedup();

    let mut specs = vec![
        ProbeSpec::new("cl", "cl", &[]),
        ProbeSpec::new("gcc", "gcc", &["--version"]),
        ProbeSpec::new("clang", "clang", &["--version"]),
        ProbeSpec::new("python", "python", &["--version"]),
        ProbeSpec::new("python3", "python3", &["--version"]),
    ];
    for runtime in ["docker", "podman", "singularity", "apptainer"] {
        specs.push(ProbeSpec::new(runtime, runtime, &["--version"]));
    }
    // Daemon checks only mean something for docker and podman.
    specs.push(ProbeSpec::new("docker info", "docker", &["info"]));
    specs.push(ProbeSpec::new("podman info", "podman", &["info"]));
    for tool in &tools {
        if !specs.iter().any(|s| s.label == *tool) {
            specs.push(ProbeSpec::new(*tool, tool, &["--version"]));
        }
    }
    // Most machines call it `python`, so its modules are checked in the same
    // round; only a machine with just `python3` needs a second one.
    specs.extend(python_module_probes("python"));

    let seurat_provider = std::env::var("BIOLANG_SEURAT_PROVIDER").ok();
    if let Some(path) = &seurat_provider {
        specs.push(ProbeSpec::new(
            "bl-seurat-provider (configured)",
            path,
            &["--version"],
        ));
    }

    let first_round = specs.len();
    let mut results = run_probes(specs, progress, 0, first_round);
    let ran = |results: &BTreeMap<String, Probe>, label: &str| {
        !matches!(results.get(label), None | Some(Probe::Missing))
    };
    let succeeded = |results: &BTreeMap<String, Probe>, label: &str| {
        results.get(label) == Some(&Probe::Succeeded)
    };

    let python = if succeeded(&results, "python") {
        Some("python".to_string())
    } else if succeeded(&results, "python3") {
        let second = python_module_probes("python3");
        let total = first_round + second.len();
        results.extend(run_probes(second, progress, first_round, total));
        Some("python3".to_string())
    } else {
        None
    };
    let mut python_modules = BTreeMap::new();
    if let Some(py) = &python {
        for module in PYTHON_MODULES {
            python_modules.insert(
                module.to_string(),
                succeeded(&results, &format!("{py}: import {module}")),
            );
        }
    }

    let c_compiler = if ran(&results, "cl") {
        Some("cl (MSVC)".into())
    } else if succeeded(&results, "gcc") {
        Some("gcc".into())
    } else if succeeded(&results, "clang") {
        Some("clang".into())
    } else {
        None
    };

    let container_runtime = ["docker", "podman", "singularity", "apptainer"]
        .into_iter()
        .find(|runtime| ran(&results, runtime))
        .map(String::from);
    let container_daemon_up = match container_runtime.as_deref() {
        Some(runtime @ ("docker" | "podman")) => succeeded(&results, &format!("{runtime} info")),
        Some(_) => true, // singularity/apptainer are daemonless
        None => false,
    };

    let mut tools_on_path = BTreeMap::new();
    for tool in &tools {
        let configured =
            *tool == "bl-seurat-provider" && ran(&results, "bl-seurat-provider (configured)");
        tools_on_path.insert(tool.to_string(), configured || ran(&results, tool));
    }

    // Every probe that hit its deadline, so the report can say which answers
    // are guesses.
    let timed_out = results
        .iter()
        .filter(|(_, outcome)| **outcome == Probe::TimedOut)
        .map(|(label, _)| label.clone())
        .collect();

    EnvReport {
        os: std::env::consts::OS.to_string(),
        c_compiler,
        cmake: succeeded(&results, "cmake"),
        python,
        python_modules,
        container_runtime,
        container_daemon_up,
        compiled_features: compiled_features(),
        tools_on_path,
        ram_gb: total_ram_gb(),
        timed_out,
    }
}

/// Probe the environment once per process (subprocess probes are cached).
pub fn cached_env() -> &'static EnvReport {
    static ENV: OnceLock<EnvReport> = OnceLock::new();
    ENV.get_or_init(probe_env)
}

/// Look up a capability by name.
pub fn find_capability(name: &str) -> Option<Capability> {
    registry().into_iter().find(|c| c.name == name)
}

// ── Availability + selection ─────────────────────────────────────────────────

/// Whether a specific backend can run in this environment.
pub fn backend_available(backend: &Backend, env: &EnvReport) -> bool {
    match backend {
        Backend::Native => true,
        Backend::NativeFeature(f) => env.compiled_features.contains(f),
        Backend::LocalTool(t) => *env.tools_on_path.get(*t).unwrap_or(&false),
        Backend::Python(m) => env.python.is_some() && *env.python_modules.get(*m).unwrap_or(&false),
        Backend::Container(_) => env.container_runtime.is_some() && env.container_daemon_up,
    }
}

/// Context for a selection decision.
#[derive(Debug, Clone, Default)]
pub struct SelectionContext {
    /// Prefer a pinned container for reproducibility, even when native exists.
    pub strict: bool,
    /// Dataset size, used to warn about the dense-matrix ceiling.
    pub n_cells: Option<usize>,
    /// Available RAM (GB); falls back to the probed value when None.
    pub ram_gb: Option<f64>,
}

/// The outcome of selecting a backend — carries the *reason*, so callers can
/// log it to a provenance ledger and surface it to the user.
#[derive(Debug, Clone)]
pub struct Decision {
    pub capability: String,
    pub backend: Option<Backend>,
    pub reason: String,
    pub warnings: Vec<String>,
}

/// Rough native dense-matrix cell ceiling for a RAM budget (assuming ~20k genes,
/// f64, and leaving ~half of RAM as headroom).
fn native_cell_ceiling(ram_gb: f64) -> usize {
    let genes = 20_000.0;
    let bytes = ram_gb * 0.5 * 1_073_741_824.0;
    (bytes / (8.0 * genes)) as usize
}

/// Pick a backend for `cap` under `ctx`. Precedence is the registry order
/// (native first), except in `strict` mode where an available container wins
/// for reproducibility.
pub fn select_backend(cap: &Capability, env: &EnvReport, ctx: &SelectionContext) -> Decision {
    let available: Vec<&Backend> = cap
        .backends
        .iter()
        .filter(|b| backend_available(b, env))
        .collect();

    let mut warnings = Vec::new();

    if available.is_empty() {
        let hint = cap
            .backends
            .first()
            .map(|b| b.fix_hint())
            .unwrap_or_default();
        return Decision {
            capability: cap.name.into(),
            backend: None,
            reason: format!("no backend available — {hint}"),
            warnings,
        };
    }

    // Strict mode: prefer a reproducible container if one is available.
    let (chosen, reason) = if ctx.strict {
        if let Some(container) = available
            .iter()
            .find(|b| matches!(b, Backend::Container(_)))
        {
            (
                (*container).clone(),
                "strict mode → reproducible pinned container".to_string(),
            )
        } else {
            (
                available[0].clone(),
                format!(
                    "strict mode, no container available → {}",
                    available[0].label()
                ),
            )
        }
    } else {
        (
            available[0].clone(),
            format!("first available by precedence → {}", available[0].label()),
        )
    };

    // Warn when running an exploration-grade native backend on a dataset that
    // likely exceeds the dense-matrix ceiling.
    if matches!(chosen, Backend::Native) && cap.fidelity == Fidelity::Exploration {
        if let (Some(n), Some(ram)) = (ctx.n_cells, ctx.ram_gb.or(env.ram_gb)) {
            let ceiling = native_cell_ceiling(ram);
            if n > ceiling {
                warnings.push(format!(
                    "{n} cells exceeds the native dense-matrix ceiling (~{ceiling} for {ram:.0} GB RAM); consider a container backend"
                ));
            }
        }
    }

    Decision {
        capability: cap.name.into(),
        backend: Some(chosen),
        reason,
        warnings,
    }
}

// ── `bl doctor` report ───────────────────────────────────────────────────────

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

/// Render the full `bl doctor` report as text.
/// How `bl doctor` draws its report.
#[derive(Debug, Clone, Copy)]
pub struct DoctorStyle {
    /// ANSI colour and bold.
    pub color: bool,
    /// ✓ ! ✗ rather than [ok] [!!] [--].
    pub unicode: bool,
}

impl DoctorStyle {
    /// For a pipe or a file: ASCII, no escape codes.
    pub fn plain() -> Self {
        Self {
            color: false,
            unicode: false,
        }
    }

    /// For a terminal.
    pub fn terminal() -> Self {
        Self {
            color: true,
            unicode: true,
        }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn heading(&self, text: &str) -> String {
        if self.color {
            self.paint("1", text)
        } else {
            format!("{text}\n{}", "-".repeat(text.chars().count()))
        }
    }

    fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }

    fn ok(&self) -> String {
        self.paint("32", if self.unicode { "✓" } else { "[ok]" })
    }

    fn fallback(&self) -> String {
        self.paint("33", if self.unicode { "!" } else { "[!!]" })
    }

    fn missing(&self) -> String {
        self.paint("31", if self.unicode { "✗" } else { "[--]" })
    }

    fn mark(&self, good: bool) -> String {
        if good {
            self.ok()
        } else {
            self.missing()
        }
    }
}

/// Text padded to `width` columns, counting characters rather than bytes.
fn pad(text: &str, width: usize) -> String {
    let n = text.chars().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(n)))
}

/// The `bl doctor` report, plain, as a pipe or a test wants it.
pub fn doctor_report() -> String {
    doctor_report_with(DoctorStyle::plain(), &|_| {})
}

/// The `bl doctor` report: probe the machine (calling `progress` as each
/// check finishes) and draw the result in `style`.
pub fn doctor_report_with(
    style: DoctorStyle,
    progress: &(dyn Fn(&ProbeProgress) + Sync),
) -> String {
    let started = Instant::now();
    // Opening a GPU adapter takes a moment too, so it runs beside the probes.
    let (env, gpu) = std::thread::scope(|scope| {
        let gpu = scope.spawn(crate::gpu::info);
        let env = probe_env_with_progress(progress);
        (env, gpu.join().unwrap_or_else(|_| crate::gpu::info()))
    });
    render_doctor(&env, &gpu, style, Some(started.elapsed()))
}

/// Draw the report for what was found.
pub fn render_doctor(
    env: &EnvReport,
    gpu: &crate::gpu::GpuInfo,
    style: DoctorStyle,
    elapsed: Option<Duration>,
) -> String {
    let ctx = SelectionContext::default();
    let decisions: Vec<(Capability, Decision)> = registry()
        .into_iter()
        .map(|cap| {
            let decision = select_backend(&cap, env, &ctx);
            (cap, decision)
        })
        .collect();
    let is_fallback = |cap: &Capability, decision: &Decision| match &decision.backend {
        Some(chosen) => cap.backends.iter().position(|b| b == chosen).unwrap_or(0) > 0,
        None => false,
    };
    let ready = decisions
        .iter()
        .filter(|(_, d)| d.backend.is_some())
        .count();
    let fallbacks = decisions.iter().filter(|(c, d)| is_fallback(c, d)).count();
    let unavailable = decisions.len() - ready;

    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push('\n');
    };

    // ── Summary ─────────────────────────────────────────────────────────
    let title = match elapsed {
        Some(time) => format!("BioLang doctor (checked in {:.1} s)", time.as_secs_f64()),
        None => "BioLang doctor".to_string(),
    };
    line(style.paint("1", &title));
    line(String::new());
    let mut summary = format!(
        "  {} {ready} of {} capabilities ready",
        style.ok(),
        decisions.len()
    );
    if fallbacks > 0 {
        summary.push_str(&format!(
            "    {} {fallbacks} on a fallback",
            style.fallback()
        ));
    }
    if unavailable > 0 {
        summary.push_str(&format!("    {} {unavailable} need setup", style.missing()));
    }
    line(summary);
    if !env.timed_out.is_empty() {
        line(format!(
            "  {} these did not answer within {} s and count as unavailable: {}",
            style.fallback(),
            PROBE_TIMEOUT.as_secs(),
            env.timed_out.join(", ")
        ));
    }

    // ── Environment ─────────────────────────────────────────────────────
    line(String::new());
    line(style.heading("Environment"));
    let row = |name: &str, value: String| format!("  {} {value}", style.dim(&pad(name, 18)));
    line(row("OS", env.os.clone()));
    if let Some(ram) = env.ram_gb {
        line(row(
            "Memory",
            format!(
                "{ram:.0} GB {}",
                style.dim(&format!(
                    "(about {} cells fit densely, at ~20k genes)",
                    native_cell_ceiling(ram)
                ))
            ),
        ));
    } else {
        line(row("Memory", "unknown".into()));
    }
    line(row(
        "C compiler",
        env.c_compiler.clone().unwrap_or_else(|| "none".into()),
    ));
    line(row("CMake", yes_no(env.cmake).into()));
    match &env.python {
        Some(python) => {
            let modules: Vec<String> = env
                .python_modules
                .iter()
                .map(|(module, ok)| format!("{} {module}", style.mark(*ok)))
                .collect();
            line(row("Python", format!("{python}   {}", modules.join("  "))));
        }
        None => line(row("Python", "none".into())),
    }
    line(row(
        "Containers",
        match (&env.container_runtime, env.container_daemon_up) {
            (Some(runtime), true) => format!("{runtime}, running"),
            (Some(runtime), false) => format!("{runtime}, not running"),
            (None, _) => "none".into(),
        },
    ));
    line(row(
        "Build features",
        if env.compiled_features.is_empty() {
            "none".to_string()
        } else {
            env.compiled_features.join(", ")
        },
    ));

    // ── GPU ─────────────────────────────────────────────────────────────
    line(String::new());
    line(style.heading("GPU acceleration"));
    let usable = gpu.compiled && gpu.enabled && gpu.available;
    let device = match &gpu.adapter {
        Some(adapter) => {
            let details: Vec<&str> = [&gpu.backend, &gpu.device_type, &gpu.driver]
                .into_iter()
                .filter_map(|d| d.as_deref().filter(|d| !d.is_empty()))
                .collect();
            if details.is_empty() {
                adapter.clone()
            } else {
                format!("{adapter} ({})", details.join(", "))
            }
        }
        None if !gpu.compiled => "not compiled into this build".into(),
        None if !gpu.enabled => "turned off".into(),
        None => "no usable adapter".into(),
    };
    line(format!("  {} {device}", style.mark(usable)));
    line(format!("    {}", style.dim(&gpu.reason)));
    line(format!(
        "    {}",
        style.dim("BIOLANG_GPU=off selects the CPU fallback")
    ));

    // ── Capabilities ────────────────────────────────────────────────────
    line(String::new());
    line(style.heading("Capabilities"));
    let name_width = decisions
        .iter()
        .map(|(c, _)| c.name.len())
        .max()
        .unwrap_or(0)
        + 2;
    let label_width = decisions
        .iter()
        .map(|(_, d)| d.backend.as_ref().map(|b| b.label().len()).unwrap_or(13))
        .max()
        .unwrap_or(0)
        + 2;
    let mut fixes: Vec<String> = Vec::new();
    for (cap, decision) in &decisions {
        // `fidelity` grades the *native* path, so printing it bare beside a
        // chosen external backend reads as a claim about the run that just
        // happened. When something else will execute, say which path the
        // grade describes.
        let grade = match &decision.backend {
            Some(Backend::Native) | None => cap.fidelity.label().to_string(),
            Some(_) => format!("native path: {}", cap.fidelity.label()),
        };
        match &decision.backend {
            Some(chosen) => {
                let mark = if is_fallback(cap, decision) {
                    style.fallback()
                } else {
                    style.ok()
                };
                line(format!(
                    "  {mark} {}{}{}",
                    pad(cap.name, name_width),
                    pad(&chosen.label(), label_width),
                    style.dim(&grade)
                ));
                // Something runs, but not the author's first choice. Say so:
                // a capability reporting ready while silently running a
                // fallback is how a user publishes exploration-grade numbers
                // believing they used the reference tool.
                if let Some(index) = cap.backends.iter().position(|b| b == chosen) {
                    for preferred in &cap.backends[..index] {
                        line(format!(
                            "      {}",
                            style.dim(&format!(
                                "preferred, unavailable: {}: {}",
                                preferred.label(),
                                preferred.fix_hint()
                            ))
                        ));
                    }
                }
            }
            None => {
                line(format!(
                    "  {} {}{}{}",
                    style.missing(),
                    pad(cap.name, name_width),
                    pad("not available", label_width),
                    style.dim(&grade)
                ));
                for backend in &cap.backends {
                    line(format!(
                        "      - {}: {}",
                        backend.label(),
                        backend.fix_hint()
                    ));
                }
                if let Some(first) = cap.backends.first() {
                    fixes.push(format!("{}: {}", cap.name, first.fix_hint()));
                }
            }
        }
    }

    // ── Programs the transfer functions run ─────────────────────────────
    #[cfg(feature = "native")]
    {
        // Programs BioLang runs but does not ship. A function whose program
        // is missing fails when it is called, so say which ones before that.
        line(String::new());
        line(style.heading("File transfer and cloud storage"));
        line(format!(
            "  {} {}",
            style.ok(),
            "built in, nothing to install: download, upload, http_get, http_post, ftp_*"
        ));
        for tool in crate::transfer::EXTERNAL_TOOLS {
            let found = crate::transfer::program_on_path(tool.program);
            line(format!(
                "  {} {}{}",
                style.mark(found),
                pad(tool.program, 13),
                tool.functions.join(", ")
            ));
            if !found {
                line(format!(
                    "      {}",
                    style.dim(&format!(
                        "not found: install {} and put it on PATH",
                        tool.package
                    ))
                ));
                fixes.push(format!(
                    "{}: install {} and put it on PATH",
                    tool.functions.join(", "),
                    tool.package
                ));
            }
        }
    }

    // ── What to do ──────────────────────────────────────────────────────
    line(String::new());
    line(style.heading("To set up"));
    if fixes.is_empty() {
        line(format!(
            "  {} nothing: everything listed above is ready",
            style.ok()
        ));
    } else {
        for fix in &fixes {
            line(format!("  - {fix}"));
        }
        line(format!(
            "  {}",
            style.dim("Only what you use needs setting up; the rest runs natively.")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_with(python: bool, modules: &[(&str, bool)], container: bool) -> EnvReport {
        let mut m = BTreeMap::new();
        for (k, v) in modules {
            m.insert(k.to_string(), *v);
        }
        EnvReport {
            os: "test".into(),
            python: python.then(|| "python".to_string()),
            python_modules: m,
            container_runtime: container.then(|| "docker".to_string()),
            container_daemon_up: container,
            ram_gb: Some(16.0),
            ..Default::default()
        }
    }

    #[test]
    fn a_probe_that_does_not_answer_is_stopped_at_its_deadline() {
        #[cfg(windows)]
        let (cmd, args) = ("ping", ["-n", "6", "127.0.0.1"]);
        #[cfg(not(windows))]
        let (cmd, args) = ("sleep", ["5", "5"]);
        let started = std::time::Instant::now();
        let result = run_probe(cmd, &args, std::time::Duration::from_millis(300));
        assert_eq!(result, Probe::TimedOut);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_missing_program_is_missing_not_failed() {
        let result = run_probe(
            "bl-no-such-program-xyz",
            &[],
            std::time::Duration::from_secs(5),
        );
        assert_eq!(result, Probe::Missing);
    }

    #[test]
    fn probing_reports_progress_until_everything_is_done() {
        let seen = std::sync::Mutex::new(Vec::new());
        let _ = probe_env_with_progress(&|progress: &ProbeProgress| {
            seen.lock()
                .unwrap()
                .push((progress.done, progress.total, progress.waiting.len()));
        });
        let seen = seen.into_inner().unwrap();
        let &(done, total, waiting) = seen.last().expect("progress was reported");
        assert!(total > 5, "{seen:?}");
        assert_eq!((done, waiting), (total, 0), "{seen:?}");
    }

    #[test]
    fn the_plain_report_opens_with_a_summary_and_has_no_escape_codes() {
        let env = env_with(true, &[("anndata", true)], false);
        let report = render_doctor(&env, &crate::gpu::info(), DoctorStyle::plain(), None);
        let first_lines: String = report.lines().take(4).collect::<Vec<_>>().join("\n");
        assert!(first_lines.contains("capabilities ready"), "{report}");
        assert!(!report.contains('\x1b'), "{report}");
        // The transfer functions exist only in the native build.
        assert_eq!(
            report.contains("File transfer and cloud storage"),
            cfg!(feature = "native"),
            "{report}"
        );
        assert!(report.contains("To set up"), "{report}");
    }

    #[test]
    fn the_styled_report_uses_colour_and_marks() {
        let env = env_with(true, &[("anndata", true)], false);
        let report = render_doctor(&env, &crate::gpu::info(), DoctorStyle::terminal(), None);
        assert!(report.contains("\x1b["), "{report}");
        assert!(report.contains('✓'), "{report}");
    }

    #[test]
    fn a_probe_that_timed_out_is_named_in_the_report() {
        let mut env = env_with(false, &[], false);
        env.timed_out = vec!["docker info".to_string()];
        let report = render_doctor(&env, &crate::gpu::info(), DoctorStyle::plain(), None);
        assert!(report.contains("docker info"), "{report}");
        assert!(report.contains("did not answer"), "{report}");
    }

    #[test]
    fn native_always_available() {
        let env = env_with(false, &[], false);
        let cap = &registry()[0]; // read_10x, native
        let d = select_backend(cap, &env, &SelectionContext::default());
        assert_eq!(d.backend, Some(Backend::Native));
    }

    #[test]
    fn falls_back_to_python_when_native_feature_missing() {
        // write_anndata_h5ad: [Python(anndata), Container]
        let env = env_with(true, &[("anndata", true)], false);
        let cap = registry()
            .into_iter()
            .find(|c| c.name == "write_anndata_h5ad")
            .unwrap();
        let d = select_backend(&cap, &env, &SelectionContext::default());
        assert_eq!(d.backend, Some(Backend::Python("anndata")));
    }

    #[test]
    fn none_available_reports_fix_hint() {
        let env = env_with(false, &[], false);
        let cap = registry()
            .into_iter()
            .find(|c| c.name == "integrate_scvi")
            .unwrap();
        let d = select_backend(&cap, &env, &SelectionContext::default());
        assert!(d.backend.is_none());
        assert!(d.reason.contains("pip install") || d.reason.contains("container"));
    }

    #[test]
    fn strict_mode_prefers_container() {
        // write_anndata_h5ad with both python and container available.
        let env = env_with(true, &[("anndata", true)], true);
        let cap = registry()
            .into_iter()
            .find(|c| c.name == "write_anndata_h5ad")
            .unwrap();
        let d = select_backend(
            &cap,
            &env,
            &SelectionContext {
                strict: true,
                ..Default::default()
            },
        );
        assert!(matches!(d.backend, Some(Backend::Container(_))));
    }

    #[test]
    fn warns_when_exploration_native_exceeds_ceiling() {
        let env = env_with(false, &[], false);
        let cap = registry()
            .into_iter()
            .find(|c| c.name == "embed_umap")
            .unwrap();
        let ctx = SelectionContext {
            n_cells: Some(5_000_000),
            ram_gb: Some(16.0),
            ..Default::default()
        };
        let d = select_backend(&cap, &env, &ctx);
        assert_eq!(d.backend, Some(Backend::Native));
        assert!(!d.warnings.is_empty());
    }
}
