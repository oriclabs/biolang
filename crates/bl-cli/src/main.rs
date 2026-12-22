use bl_runtime::registry as data_registry;
mod events;
mod lesson_project;
mod mcp;
mod notebook;
#[cfg(feature = "notebook-server")]
mod notebook_server;
mod pipe_report;
mod remote;
mod run_manifest;
mod sandbox;
mod stats_guide;
mod testing;
mod update;

use bl_core::term;
use bl_import as import;
use clap::{Parser, Subcommand, ValueEnum};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ColorArg {
    Auto,
    Always,
    Never,
}

impl From<ColorArg> for term::ColorChoice {
    fn from(arg: ColorArg) -> Self {
        match arg {
            ColorArg::Auto => term::ColorChoice::Auto,
            ColorArg::Always => term::ColorChoice::Always,
            ColorArg::Never => term::ColorChoice::Never,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum PlotModeArg {
    /// An image where the terminal is known to show them, else Braille; SVG when redirected
    Auto,
    /// As auto, saying so when the terminal is not known to show images
    Image,
    /// An image by the Kitty graphics protocol
    Kitty,
    /// An image by iTerm2's inline image protocol
    Iterm,
    /// An image as Sixel
    Sixel,
    /// Half blocks in 24-bit colour
    Blocks,
    /// Braille dots
    Unicode,
    Ascii,
    File,
    Open,
    Raw,
    None,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum DataKindArg {
    Lesson,
    Package,
    Workflow,
    Tool,
    Dataset,
    Provider,
    All,
}

impl DataKindArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Lesson => "lesson",
            Self::Package => "package",
            Self::Workflow => "workflow",
            Self::Tool => "tool",
            Self::Dataset => "dataset",
            Self::Provider => "provider",
            Self::All => "all",
        }
    }
}

#[derive(Subcommand)]
enum DataCommands {
    /// Search registered datasets or providers without downloading them
    Search {
        /// Words matched against identity, title, description, categories, tags, lesson problems, methods, plots, aliases, and functions
        query: Option<String>,
        /// Require this registry category slug
        #[arg(long)]
        category: Option<String>,
        /// Search one registry kind, or all kinds
        #[arg(long, value_enum, default_value_t = DataKindArg::Dataset)]
        kind: DataKindArg,
        /// Emit registry entries as JSON
        #[arg(long)]
        json: bool,
        /// Use a compatible registry index instead of the official registry
        #[arg(long, value_name = "URL")]
        registry: Option<String>,
    },
    /// Show a dataset's source, rights, files, sizes, and suggested readers
    Info {
        /// Dataset publisher/name, optionally followed by @version
        dataset: String,
        /// Emit the verified dataset manifest as JSON
        #[arg(long)]
        json: bool,
        /// Use a compatible registry index instead of the official registry
        #[arg(long, value_name = "URL")]
        registry: Option<String>,
    },
    /// Explicitly download and verify a registered dataset
    Fetch {
        /// Dataset publisher/name, optionally followed by @version
        dataset: String,
        /// Fetch only one declared file ID
        #[arg(long)]
        file: Option<String>,
        /// Confirm that source terms disclosed by the manifest were accepted
        #[arg(long)]
        accept_terms: bool,
        /// Redownload even when a matching verified cache entry exists
        #[arg(long)]
        force: bool,
        /// Emit downloaded paths and integrity metadata as JSON
        #[arg(long)]
        json: bool,
        /// Use a compatible registry index instead of the official registry
        #[arg(long, value_name = "URL")]
        registry: Option<String>,
    },
    /// Print verified local paths for an already downloaded dataset
    Path {
        /// Dataset publisher/name, optionally followed by @version
        dataset: String,
        /// Print only one declared file ID
        #[arg(long)]
        file: Option<String>,
        /// Emit paths and integrity metadata as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum LessonCommands {
    /// Download or verify every input declared by a Studio CLI project
    Prepare {
        /// Path to the exported lesson-data.json lock
        #[arg(default_value = "lesson-data.json")]
        lock: PathBuf,
        /// Replace an existing input only after the new download passes verification
        #[arg(long)]
        force: bool,
        /// Verify local files without making network requests
        #[arg(long)]
        offline: bool,
        /// Emit prepared paths and integrity metadata as JSON
        #[arg(long)]
        json: bool,
    },
    /// Prepare declared inputs, then run the generated BioLang script
    Run {
        /// Path to the exported lesson-data.json lock
        #[arg(default_value = "lesson-data.json")]
        lock: PathBuf,
        /// Replace an existing input only after the new download passes verification
        #[arg(long)]
        force: bool,
        /// Require all inputs to be present and verified without network requests
        #[arg(long)]
        offline: bool,
        /// Show each script step as it executes
        #[arg(short, long)]
        verbose: bool,
        /// Emit versioned JSON Lines execution events
        #[arg(long)]
        events: bool,
        /// Print the script's final non-nil value
        #[arg(long)]
        print_result: bool,
        /// Save a reproducible JSON run record
        #[arg(long, value_name = "FILE")]
        record: Option<PathBuf>,
        /// Seed BioLang's runtime random stream and record the value
        #[arg(long)]
        seed: Option<u64>,
    },
}

impl PlotModeArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Image => "image",
            Self::Kitty => "kitty",
            Self::Iterm => "iterm",
            Self::Sixel => "sixel",
            Self::Blocks => "blocks",
            Self::Unicode => "unicode",
            Self::Ascii => "ascii",
            Self::File => "file",
            Self::Open => "open",
            Self::Raw => "raw",
            Self::None => "none",
        }
    }
}

/// Fetch a remote script, show what it is, and leave it on disk unrun.
///
/// Split from `bl run <url>` because "let me look at it first" is the response
/// a capability report is supposed to provoke, and it should not require
/// cancelling a prompt to act on.
fn fetch_remote(url: &str, sha256: Option<&str>, output: Option<&Path>, force: bool) {
    let fetched = match remote::fetch(url, sha256) {
        Ok(fetched) => fetched,
        Err(error) => {
            eprintln!("Error: {error}");
            process::exit(1);
        }
    };
    let source = fs::read_to_string(&fetched.path).unwrap_or_default();
    eprintln!("Fetched:");
    remote::report(&fetched, &source);

    if let Some(destination) = output {
        if destination.exists() && !force {
            eprintln!(
                "Error: '{}' exists. Pass --force to overwrite it.",
                destination.display()
            );
            process::exit(1);
        }
        if let Err(error) = fs::copy(&fetched.path, destination) {
            eprintln!("Error: cannot write '{}': {error}", destination.display());
            process::exit(1);
        }
        eprintln!("  saved   {}", destination.display());
    }

    if !fetched.capabilities.is_empty() {
        eprintln!();
        eprintln!("This script reaches outside the interpreter. Read it before running it:");
        eprintln!("    bl run {url}");
        eprintln!("runs it under the remote policy, which denies what it has not been granted.");
    }
}

/// Fetch, confirm, and install the policy a remote run executes under.
///
/// Returns the local path to run. Everything that can refuse — the scheme, the
/// pin, the confirmation, an unavailable sandbox — refuses before any of the
/// fetched code is evaluated.
fn prepare_remote_run(
    url: &str,
    allow: &[String],
    allow_host: &[String],
    trust: bool,
    yes: bool,
    sha256: Option<&str>,
    sandbox_mode: Option<&str>,
) -> Result<String, String> {
    let mode = sandbox::resolve(sandbox_mode)?;

    let fetched = remote::fetch(url, sha256)?;
    let source = fs::read_to_string(&fetched.path)
        .map_err(|error| format!("cannot read the fetched source: {error}"))?;

    // A pin is a statement that this exact content was already reviewed, so it
    // answers the confirmation on its own.
    remote::confirm(&fetched, &source, yes || sha256.is_some())?;

    let work_dir = std::env::current_dir()
        .map_err(|error| format!("cannot determine the working directory: {error}"))?;
    let policy = remote::remote_policy(allow, allow_host, &work_dir, trust)?;

    if trust {
        eprintln!("Running {url} with full capabilities (--trust).");
    } else {
        let granted: Vec<&str> = policy
            .granted()
            .iter()
            .map(|capability| capability.as_str())
            .collect();
        eprintln!(
            "Running {url} under the {} sandbox; granted: {}.",
            mode,
            granted.join(", ")
        );
    }

    bl_runtime::policy::install(policy);
    Ok(fetched.path.to_string_lossy().into_owned())
}

fn is_notebook_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".bln") || path.ends_with(".bl.md")
}

#[cfg(test)]
mod notebook_path_tests {
    use super::is_notebook_path;

    #[test]
    fn recognizes_notebook_extensions_case_insensitively() {
        assert!(is_notebook_path("lesson.bln"));
        assert!(is_notebook_path("lesson.BL.MD"));
        assert!(!is_notebook_path("analysis.bl"));
    }
}

#[derive(Parser)]
#[command(
    name = "bl",
    version = env!("CARGO_PKG_VERSION"),
    about = "BioLang — pipe-first bioinformatics DSL"
)]
struct Cli {
    /// Disable GPU acceleration and use the deterministic f64 CPU backend
    #[arg(long, global = true, conflicts_with = "gpu")]
    no_gpu: bool,
    /// Enable GPU auto-detection explicitly (this is the default)
    #[arg(long, global = true, conflicts_with = "no_gpu")]
    gpu: bool,
    /// Display SVG plots as terminal images or text, files, raw markup, or not
    /// at all (also BIOLANG_PLOT)
    #[arg(long, global = true, value_enum)]
    plot: Option<PlotModeArg>,
    /// Directory used by --plot file and --plot open
    #[arg(long, global = true, value_name = "DIR")]
    plot_dir: Option<PathBuf>,
    /// Colour BioLang's own messages: auto (on a terminal, unless NO_COLOR is
    /// set), always, or never. What a script prints is never coloured.
    #[arg(
        long,
        global = true,
        value_enum,
        default_value = "auto",
        value_name = "WHEN"
    )]
    color: ColorArg,
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a BioLang script or notebook, from a path or an https:// URL
    #[command(long_about = "Run a BioLang script or notebook.

A local path runs with full capabilities, exactly as it always has.

An https:// URL is different, because a .bl file is source rather than data: it
can read environment variables, POST anywhere, and start a Python interpreter or
a container. So a URL is fetched to a content-addressed cache, reported (size,
SHA-256, and which builtins it calls), confirmed, and then run under a policy
that starts restricted:

    allowed   reading files under the working directory, writing there, and
              fetching over the network
    denied    subprocesses (py, r, container_run, tool, rsync, the SRA tools),
              environment variables, outbound POSTs and uploads, and any file
              access outside the working directory

Widen it deliberately with --allow, and narrow the network further with
--allow-host. A denial names the flag that lifts it.

The confirmation is keyed on the SHA-256, so re-running identical bytes never
asks twice and a script that changes behind its URL asks again. --sha256 pins
the content you reviewed and doubles as the confirmation, which is what makes a
remote run usable in CI.

This policy stops accidents and casual malice. It is not isolation -- the
process still runs as you. For code you genuinely distrust, see --sandbox.")]
    Run {
        /// Path to a .bl script or .bln/.bl.md notebook, or an https:// URL
        file: String,
        /// Grant a capability to a remote script (subprocess, env, net-read,
        /// net-write, fs-read, fs-write, plugin); repeatable or comma-separated
        #[arg(long, value_name = "CAPABILITY", help_heading = "Remote runs")]
        allow: Vec<String>,
        /// Restrict a remote script's network access to these hosts
        #[arg(long, value_name = "HOST", help_heading = "Remote runs")]
        allow_host: Vec<String>,
        /// Run a remote script with no restrictions, as a local script runs
        #[arg(long, help_heading = "Remote runs")]
        trust: bool,
        /// Do not ask before running fetched code
        #[arg(long, help_heading = "Remote runs")]
        yes: bool,
        /// Require the fetched source to have exactly this SHA-256
        #[arg(long, value_name = "HEX", help_heading = "Remote runs")]
        sha256: Option<String>,
        /// Isolation for a remote run: policy (default) or wasm
        #[arg(long, value_name = "MODE", help_heading = "Remote runs")]
        sandbox: Option<String>,
        /// Show each step as it executes
        #[arg(short, long)]
        verbose: bool,
        /// Emit versioned JSON Lines execution events
        #[arg(long)]
        events: bool,
        /// Print the script's final non-nil value
        #[arg(long)]
        print_result: bool,
        /// Save a reproducible JSON run record (biolang.run/v1)
        #[arg(long, value_name = "FILE")]
        record: Option<PathBuf>,
        /// Declare an input file or directory to hash in the run record
        #[arg(long, value_name = "PATH")]
        input: Vec<PathBuf>,
        /// Declare an expected output file or directory to hash after the run
        #[arg(long, value_name = "PATH")]
        output: Vec<PathBuf>,
        /// Provide a typed non-secret parameter; recorded verbatim and read with run_param()
        #[arg(long, value_name = "NAME=VALUE")]
        param: Vec<String>,
        /// Seed BioLang's runtime random stream and record the value
        #[arg(long)]
        seed: Option<u64>,
        /// After the run, show what each |> stage took in, passed on and cost
        #[arg(long)]
        trace: bool,
    },
    /// Download a BioLang script from a URL without running it
    #[command(
        long_about = "Download a BioLang script from a URL and report what it is, without running it.

Prints the size, the SHA-256, the builtins the source calls, and the
capabilities those imply, then leaves the file in the content-addressed cache
under ~/.biolang/remote/<sha256>/. Use --output to also copy it somewhere you
can read it.

The report is advisory. It names what the source mentions, so a call reached
through a variable will not appear in it; enforcement is the policy applied by
`bl run <url>`, which sees real calls as they happen.

The SHA-256 it prints is the value to pass to `bl run --sha256` once you have
read the script, which pins those exact bytes and skips the confirmation.

Downloads are HTTPS-only, capped at 8 MB, and do not follow redirects. The
filename is taken from the URL only when it is already safe; anything else is
stored as remote.bl rather than being rewritten."
    )]
    Fetch {
        /// https:// URL of a .bl script or .bln notebook
        url: String,
        /// Require the source to have exactly this SHA-256
        #[arg(long, value_name = "HEX")]
        sha256: Option<String>,
        /// Also copy the verified source to this path
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Overwrite --output if it already exists
        #[arg(long)]
        force: bool,
    },
    /// Check BioLang files for syntax errors, undefined names and wrong argument counts, without executing them
    Check {
        /// Paths to one or more .bl files
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Run `test_*` functions and report pass or fail
    Test {
        /// Files or directories to search; defaults to the working directory
        files: Vec<String>,
        /// Emit versioned JSON Lines test events
        #[arg(long)]
        events: bool,
    },
    /// Rewrite BioLang files in the canonical layout
    Fmt {
        /// Paths to .bl files, or `-` to format stdin to stdout
        #[arg(required = true)]
        files: Vec<String>,
        /// Report which files would change without writing them
        #[arg(long)]
        check: bool,
        /// Print the formatted source instead of rewriting the file
        #[arg(long)]
        stdout: bool,
        /// Spaces per indent level
        #[arg(long, default_value_t = 4)]
        indent: usize,
    },
    /// Start the interactive REPL
    Repl {
        /// Use the newline-delimited JSON protocol for editor integrations
        #[arg(long)]
        json: bool,
    },
    /// Start the LSP server (for editor integration)
    Lsp {
        /// Accepted and ignored: the server always speaks over stdio, and many
        /// editors' clients pass this flag.
        #[arg(long, hide = true)]
        stdio: bool,
    },
    /// Add a plugin (local path)
    Add {
        /// Plugin name (e.g. somer.align)
        name: String,
        /// Local path to plugin directory
        #[arg(long)]
        path: Option<String>,
    },
    /// Remove a plugin
    Remove {
        /// Plugin name (e.g. somer.align)
        name: String,
    },
    /// List installed plugins
    Plugins,
    /// Initialize a new BioLang package (creates biolang.toml)
    Init {
        /// Package name (defaults to directory name)
        #[arg(long)]
        name: Option<String>,
    },
    /// Run a literate notebook (.bln or .bl.md file)
    Notebook {
        /// Path to a notebook, or `serve` followed by a notebook path
        file: String,
        /// Notebook path when using `bl notebook serve NOTEBOOK`
        #[arg(value_name = "NOTEBOOK")]
        serve_file: Option<String>,
        /// Export format: html, html-wasm, typst, pdf
        #[arg(long)]
        export: Option<String>,
        /// Where `--export html-wasm` should load the runtime from.
        ///
        /// The exported page is a loose file that can be served from anywhere,
        /// so it cannot assume the site layout the website itself uses.
        #[arg(long, default_value = "https://biolang.dev/wasm")]
        wasm_base: String,
        /// Convert Jupyter .ipynb to .bln format (prints to stdout)
        #[arg(long)]
        from_ipynb: bool,
        /// Convert .bln to Jupyter .ipynb format (prints to stdout)
        #[arg(long)]
        to_ipynb: bool,
        /// Loopback address for `notebook serve`
        #[arg(long, default_value = "127.0.0.1")]
        bind: String,
        /// Port for `notebook serve`; 0 asks the operating system for a free port
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Filesystem root disclosed to the notebook server (defaults to the notebook directory)
        #[arg(long)]
        root: Option<String>,
        /// Do not open the local notebook page in the default browser
        #[arg(long)]
        no_open: bool,
    },
    /// Install package dependencies
    Install {
        /// Package name or path
        source: Option<String>,
        /// Git URL
        #[arg(long)]
        git: Option<String>,
        /// Git branch
        #[arg(long)]
        branch: Option<String>,
    },
    /// List or copy examples bundled with an installed or local package
    Examples {
        /// Installed package name or local package directory
        package: String,
        /// Copy the complete example set into this new or empty directory
        #[arg(long, value_name = "DIR")]
        copy: Option<String>,
    },
    /// Convert Python, R, Jupyter, or R Markdown source to BioLang
    Import {
        /// Source file to convert (.py, .R, .ipynb, .Rmd), or `-` to read stdin
        file: String,
        /// Source format: python, r, ipynb, rmd (auto-detected from extension)
        #[arg(long)]
        from: Option<String>,
        /// Original file name used for format detection and naming (required with `-`)
        #[arg(long)]
        name: Option<String>,
        /// Write output to this file instead of stdout
        #[arg(short, long)]
        output: Option<String>,
        /// Validate generated BioLang syntax and exit non-zero when diagnostics remain
        #[arg(long)]
        validate: bool,
        /// Emit the full import result (content + validation) as JSON on stdout
        #[arg(long)]
        json: bool,
    },
    /// Convert biological data files with the optional bl-convert executable
    Convert {
        /// BL Convert arguments; INPUT OUTPUT implies the `convert` operation
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arguments: Vec<OsString>,
    },
    /// Discover and explicitly download checksum-verified registered data
    Data {
        #[command(subcommand)]
        command: DataCommands,
    },
    /// Prepare or run a reproducible lesson project exported by Studio
    Lesson {
        #[command(subcommand)]
        command: LessonCommands,
    },
    /// Create an explainable, task-first statistics notebook
    Stats {
        /// Question type; omit it to list the available guided tasks
        task: Option<String>,
        /// CSV input used by the generated notebook
        input: Option<PathBuf>,
        /// CSV columns in task order, for example control,treated
        #[arg(long, value_delimiter = ',', value_name = "NAME,NAME")]
        columns: Vec<String>,
        /// Explicit statistical method; each task lists its supported choices
        #[arg(long)]
        method: Option<String>,
        /// Write a .bln notebook instead of printing it
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// Check the environment and per-capability readiness (native vs container)
    Doctor,
    /// Print a shell completion script
    ///
    /// Shells already complete file paths for native commands, so the value
    /// here is the part they cannot guess — subcommands and flags — and
    /// narrowing `bl run` to the files it can actually run.
    ///
    ///   bash:       bl completions bash       >> ~/.bashrc
    ///   zsh:        bl completions zsh        > ~/.zfunc/_bl
    ///   fish:       bl completions fish       > ~/.config/fish/completions/bl.fish
    ///   powershell: bl completions powershell >> $PROFILE
    Completions {
        /// Shell to generate for
        shell: clap_complete::Shell,
    },
    /// Show version and check for updates
    Version,
    /// Upgrade to the latest release
    Upgrade,
    /// Export structured language and builtin metadata
    Metadata {
        /// Output format
        #[arg(long, default_value = "json")]
        format: String,
    },
    /// Run a local Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio
    #[command(
        long_about = "Run a local Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio.

An assistant decides what code runs here, so by default that code is confined
as a fetched script is under `bl run <url>`:

    allowed   reading files under the folder the server starts in (or
              --root), writing there, and fetching over the network
    denied    subprocesses (shell, py, r, container_run, tool), environment
              variables, outbound POSTs and uploads, and any file access
              outside that folder

Widen it with --allow and narrow the network with --allow-host. --trust gives
the assistant your full permissions, as a local `bl run` has. This policy stops
accidents and casual misuse; it is not isolation, and the process runs as you."
    )]
    Mcp {
        /// Grant a capability (subprocess, env, net-read, net-write, fs-read,
        /// fs-write, plugin); repeatable or comma-separated
        #[arg(long, value_name = "CAPABILITY")]
        allow: Vec<String>,
        /// Restrict network access to these hosts
        #[arg(long, value_name = "HOST")]
        allow_host: Vec<String>,
        /// Lift every restriction: the assistant's code runs with your permissions
        #[arg(long)]
        trust: bool,
        /// The folder code works in and is confined to (default: the folder
        /// the server starts in, which some assistants do not let you choose)
        #[arg(long, value_name = "FOLDER")]
        root: Option<PathBuf>,
    },
}

fn main() {
    // Spawn on a thread with a large stack: the interpreter spends several Rust
    // frames per BioLang call, so recursion is far more stack-hungry than the
    // source suggests. At 64 MB a plain `fn f(n) { f(n-1) }` aborted the process
    // somewhere past a hundred levels, which ordinary tree recursion reaches.
    // 256 MB carries MAX_CALL_DEPTH comfortably; past that the interpreter
    // raises a BioLang error rather than letting the stack overflow.
    //
    // The comment here used to say 8 MB while the code asked for 64.
    let builder = std::thread::Builder::new()
        .name("bl-main".into())
        .stack_size(256 * 1024 * 1024);
    let handler = builder
        .spawn(|| {
            let cli = Cli::parse();
            term::set_color_choice(cli.color.into());

            // Set the policy before either `doctor` or an analysis can cause
            // the lazy adapter probe to be cached. The environment variable is
            // also the stable interface for notebooks, services, and workers.
            if cli.no_gpu {
                std::env::set_var("BIOLANG_GPU", "off");
            } else if cli.gpu {
                std::env::set_var("BIOLANG_GPU", "on");
            }
            if let Some(mode) = cli.plot {
                std::env::set_var("BIOLANG_PLOT", mode.as_str());
            }
            if let Some(directory) = cli.plot_dir {
                std::env::set_var("BIOLANG_PLOT_DIR", directory);
            }

            // Background update check for interactive commands
            match &cli.command {
                Some(Commands::Run { events: false, .. })
                | Some(Commands::Repl { json: false })
                | None => {
                    update::check_for_updates_background();
                }
                _ => {}
            }

            match cli.command {
                Some(Commands::Run {
                    file,
                    allow,
                    allow_host,
                    trust,
                    yes,
                    sha256,
                    sandbox: sandbox_mode,
                    verbose,
                    events,
                    print_result,
                    record,
                    input,
                    output,
                    param,
                    seed,
                    trace,
                }) => {
                    // A URL is fetched, reported, confirmed, and then run under
                    // a policy; a path keeps the behaviour it always had, fully
                    // trusted, with none of this in the way.
                    let file = if remote::is_remote(&file) {
                        match prepare_remote_run(
                            &file,
                            &allow,
                            &allow_host,
                            trust,
                            yes,
                            sha256.as_deref(),
                            sandbox_mode.as_deref(),
                        ) {
                            Ok(local) => local,
                            Err(error) => {
                                eprintln!("Error: {error}");
                                process::exit(2);
                            }
                        }
                    } else {
                        if trust || yes || !allow.is_empty() || !allow_host.is_empty()
                            || sha256.is_some() || sandbox_mode.is_some()
                        {
                            eprintln!(
                                "Error: --allow, --allow-host, --trust, --yes, --sha256 and                                  --sandbox apply to remote runs. '{file}' is a local path, which                                  runs with full capabilities already."
                            );
                            process::exit(2);
                        }
                        file
                    };
                    if is_notebook_path(&file) {
                        if verbose
                            || events
                            || print_result
                            || record.is_some()
                            || !input.is_empty()
                            || !output.is_empty()
                            || !param.is_empty()
                            || seed.is_some()
                            || trace
                        {
                            eprintln!("Error: `bl run` notebook auto-detection currently accepts no run-record or script flags. Use `bl notebook {file}` for an interactive terminal run.");
                            process::exit(2);
                        }
                        notebook::run_notebook(&file);
                    } else {
                        run_file(
                            &file,
                            verbose,
                            events,
                            print_result,
                            record,
                            input,
                            output,
                            param,
                            seed,
                            trace,
                        );
                    }
                }
                Some(Commands::Fetch {
                    url,
                    sha256,
                    output,
                    force,
                }) => fetch_remote(&url, sha256.as_deref(), output.as_deref(), force),
                Some(Commands::Check { files }) => check_files(&files),
                Some(Commands::Test { files, events }) => run_tests(&files, events),
                Some(Commands::Fmt {
                    files,
                    check,
                    stdout,
                    indent,
                }) => format_files(&files, check, stdout, indent),
                Some(Commands::Notebook {
                    file,
                    serve_file,
                    export,
                    wasm_base,
                    from_ipynb,
                    to_ipynb,
                    bind,
                    port,
                    root,
                    no_open,
                }) => {
                    if file == "serve" {
                        let Some(notebook_path) = serve_file else {
                            eprintln!("Usage: bl notebook serve <NOTEBOOK> [--port PORT] [--no-open]");
                            process::exit(2);
                        };
                        if export.is_some() || from_ipynb || to_ipynb {
                            eprintln!("Error: export and conversion flags cannot be used with notebook serve");
                            process::exit(2);
                        }
                        #[cfg(feature = "notebook-server")]
                        notebook_server::serve(
                            &notebook_path,
                            &bind,
                            port,
                            root.as_deref(),
                            !no_open,
                        );
                        #[cfg(not(feature = "notebook-server"))]
                        {
                            let _ = (notebook_path, bind, port, root, no_open);
                            eprintln!(
                                "Error: this bl binary was built without the `notebook-server` feature"
                            );
                            process::exit(2);
                        }
                    } else if serve_file.is_some() {
                        eprintln!("Error: unexpected second notebook path; use `bl notebook serve <NOTEBOOK>`");
                        process::exit(2);
                    } else if from_ipynb {
                        notebook::ipynb_to_bln(&file);
                    } else if to_ipynb {
                        notebook::bln_to_ipynb(&file);
                    } else if let Some(fmt) = export {
                        match fmt.as_str() {
                            "html" => notebook::export_html(&file),
                            "html-wasm" | "html-live" => {
                                notebook::export_html_wasm(&file, &wasm_base)
                            }
                            "typst" | "typ" => notebook::export_typst(&file),
                            "pdf" => notebook::export_pdf(&file),
                            _ => {
                                eprintln!(
                                    "Unknown export format '{fmt}'. Supported: html, html-wasm, typst, pdf"
                                );
                                process::exit(1);
                            }
                        }
                    } else {
                        notebook::run_notebook(&file);
                    }
                }
                Some(Commands::Lsp { .. }) => cmd_lsp(),
                Some(Commands::Add { name, path }) => cmd_add(&name, path.as_deref()),
                Some(Commands::Remove { name }) => cmd_remove(&name),
                Some(Commands::Plugins) => cmd_plugins(),
                Some(Commands::Init { name }) => cmd_init(name.as_deref()),
                Some(Commands::Install {
                    source,
                    git,
                    branch,
                }) => cmd_install(source.as_deref(), git.as_deref(), branch.as_deref()),
                Some(Commands::Examples { package, copy }) => {
                    cmd_examples(&package, copy.as_deref())
                }
                Some(Commands::Import {
                    file,
                    from,
                    name,
                    output,
                    validate,
                    json,
                }) => cmd_import(
                    &file,
                    from.as_deref(),
                    name.as_deref(),
                    output.as_deref(),
                    validate,
                    json,
                ),
                Some(Commands::Convert { arguments }) => cmd_convert(arguments),
                Some(Commands::Data { command }) => {
                    let result = match command {
                        DataCommands::Search {
                            query,
                            category,
                            kind,
                            json,
                            registry,
                        } => data_registry::search(
                            query.as_deref(),
                            category.as_deref(),
                            kind.as_str(),
                            json,
                            registry.as_deref(),
                        ),
                        DataCommands::Info {
                            dataset,
                            json,
                            registry,
                        } => data_registry::info(&dataset, json, registry.as_deref()),
                        DataCommands::Fetch {
                            dataset,
                            file,
                            accept_terms,
                            force,
                            json,
                            registry,
                        } => data_registry::fetch(
                            &dataset,
                            file.as_deref(),
                            accept_terms,
                            force,
                            json,
                            registry.as_deref(),
                        ),
                        DataCommands::Path {
                            dataset,
                            file,
                            json,
                        } => data_registry::path(&dataset, file.as_deref(), json),
                    };
                    if let Err(error) = result {
                        eprintln!("Data error: {error}");
                        process::exit(1);
                    }
                }
                Some(Commands::Lesson { command }) => match command {
                    LessonCommands::Prepare { lock, force, offline, json } => {
                        if let Err(error) = lesson_project::prepare(&lock, force, offline, json, false) {
                            eprintln!("Lesson error: {error}");
                            process::exit(1);
                        }
                    }
                    LessonCommands::Run { lock, force, offline, verbose, events, print_result, record, seed } => {
                        let project = match lesson_project::prepare(&lock, force, offline, false, true) {
                            Ok(project) => project,
                            Err(error) => {
                                eprintln!("Lesson error: {error}");
                                process::exit(1);
                            }
                        };
                        let record = record.map(|path| if path.is_absolute() { path } else { project.root.join(path) });
                        if let Err(error) = std::env::set_current_dir(&project.root) {
                            eprintln!("Lesson error: cannot enter '{}': {error}", project.root.display());
                            process::exit(1);
                        }
                        run_file(
                            &project.script.to_string_lossy(), verbose, events, print_result, record,
                            project.inputs, Vec::new(), Vec::new(), seed, false,
                        );
                    }
                },
                Some(Commands::Stats { task, input, columns, method, output }) => {
                    match (task, input) {
                        (None, None) => stats_guide::print_catalog(),
                        (Some(task), Some(input)) => {
                            let result = stats_guide::generate_notebook(
                                &task,
                                &input,
                                &columns,
                                method.as_deref(),
                            ).and_then(|source| stats_guide::write_or_print(&source, output));
                            if let Err(error) = result {
                                eprintln!("Statistics guide error: {error}");
                                process::exit(2);
                            }
                        }
                        _ => {
                            eprintln!("Usage: bl stats TASK INPUT.csv --columns NAME,NAME [--method METHOD] [--output analysis.bln]");
                            process::exit(2);
                        }
                    }
                }
                Some(Commands::Doctor) => run_doctor(),
                Some(Commands::Completions { shell }) => {
                    let mut cmd = <Cli as clap::CommandFactory>::command();
                    let name = cmd.get_name().to_string();
                    clap_complete::generate(shell, &mut cmd, name, &mut std::io::stdout());
                }
                Some(Commands::Version) => update::cmd_version(),
                Some(Commands::Upgrade) => update::cmd_upgrade(),
                Some(Commands::Metadata { format }) => cmd_metadata(&format),
                Some(Commands::Mcp {
                    allow,
                    allow_host,
                    trust,
                    root,
                }) => {
                    if let Some(root) = &root {
                        // Relative paths in the assistant's code start here too.
                        if let Err(error) = std::env::set_current_dir(root) {
                            eprintln!("Error: cannot use '{}' as the root: {error}", root.display());
                            process::exit(2);
                        }
                    }
                    let work_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                    let policy =
                        match remote::remote_policy(&allow, &allow_host, &work_dir, trust) {
                            Ok(policy) if trust => policy,
                            Ok(policy) => policy.with_label("bl mcp"),
                            Err(error) => {
                                eprintln!("Error: {error}");
                                process::exit(2);
                            }
                        };
                    if trust {
                        eprintln!("bl mcp: running assistant code with full permissions (--trust).");
                    } else {
                        let granted: Vec<&str> =
                            policy.granted().iter().map(|c| c.as_str()).collect();
                        eprintln!(
                            "bl mcp: assistant code is confined to {}; granted: {}.",
                            work_dir.display(),
                            granted.join(", ")
                        );
                    }
                    bl_runtime::policy::install(policy);
                    if let Err(error) = mcp::run_stdio() {
                        eprintln!("MCP server error: {error}");
                        process::exit(1);
                    }
                }
                Some(Commands::Repl { json: true }) => {
                    if let Err(error) = bl_repl::run_console_protocol() {
                        eprintln!("Console protocol failed: {error}");
                        process::exit(1);
                    }
                }
                Some(Commands::Repl { json: false }) | None => start_repl(),
            }
        })
        .expect("failed to spawn main thread");
    handler.join().expect("main thread panicked");
}

fn cmd_convert(mut arguments: Vec<OsString>) {
    let direct_commands = ["convert", "formats", "inspect", "doctor", "tool", "help"];
    let direct = arguments
        .first()
        .and_then(|argument| argument.to_str())
        .is_some_and(|argument| direct_commands.contains(&argument));
    if !direct && !arguments.is_empty() {
        arguments.insert(0, OsString::from("convert"));
    }

    let sibling = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf))
        .map(|directory| directory.join(format!("bl-convert{}", std::env::consts::EXE_SUFFIX)))
        .filter(|candidate| candidate.is_file());
    let executable = sibling.unwrap_or_else(|| PathBuf::from("bl-convert"));
    match process::Command::new(&executable).args(arguments).status() {
        Ok(status) => process::exit(status.code().unwrap_or(1)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("BL Convert is not installed.");
            eprintln!("Install it from a BioLang checkout with:");
            eprintln!("  cargo install --path crates/bl-convert");
            process::exit(2);
        }
        Err(error) => {
            eprintln!("Could not start '{}': {error}", executable.display());
            process::exit(2);
        }
    }
}

fn cmd_metadata(format: &str) {
    if format != "json" {
        eprintln!("Unknown metadata format '{format}'. Supported: json");
        process::exit(1);
    }
    match serde_json::to_string_pretty(&bl_repl::biolang_metadata()) {
        Ok(document) => println!("{document}"),
        Err(error) => {
            eprintln!("Cannot serialize BioLang metadata: {error}");
            process::exit(1);
        }
    }
}

fn fail_run(
    message: String,
    structured_events: bool,
    start: &Instant,
    recorder: Option<&run_manifest::RunRecorder>,
) -> ! {
    if structured_events {
        events::emit(serde_json::json!({
            "protocol": "biolang.events/v1",
            "event": "error",
            "message": message,
        }));
        events::emit(serde_json::json!({
            "protocol": "biolang.events/v1",
            "event": "finished",
            "status": "failed",
            "durationMs": start.elapsed().as_millis(),
        }));
    } else {
        eprintln!("{}", term::style_error(&message));
    }
    if let Some(recorder) = recorder {
        if let Err(error) = recorder.finish("failed", start.elapsed().as_millis(), Some(&message)) {
            eprintln!(
                "Could not write run record '{}': {error}",
                recorder.destination().display()
            );
        }
    }
    bl_runtime::builtins::clear_run_parameters();
    process::exit(1);
}

/// Upper bound on typed results promoted from print/println in one run, so a
/// loop printing a table per iteration cannot flood the event stream.
const MAX_DISPLAYED_RESULTS: usize = 32;

/// Upper bound on inline trace events. Higher than the typed-result cap because
/// a trace line is a short string, but still bounded so a print inside a loop
/// over a million reads cannot flood the event stream.
const MAX_TRACE_EVENTS: usize = 500;

/// A "did you mean" for a script path that could not be read.
///
/// The language already does this for identifiers — see `suggest_builtin` — so
/// a mistyped file name gets the same treatment. It only ever runs after a read
/// has already failed, so it cannot change what a working command does; a name
/// that resolves is never second-guessed.
///
/// Deliberately not prefix resolution. Having `bl run ch03` silently pick
/// `ch03-normalization-pca.bl` would make a script's meaning depend on what
/// else is sitting in the directory, so a working command could start running a
/// different file the day someone adds a similarly named one.
fn nearby_script_hint(path: &str) -> String {
    let wanted = PathBuf::from(path);
    let dir = match wanted.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let stem = wanted
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if stem.is_empty() {
        return String::new();
    }

    let Ok(entries) = std::fs::read_dir(&dir) else {
        return String::new();
    };
    let mut candidates: Vec<String> = entries
        .filter_map(std::result::Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| {
            let lower = n.to_lowercase();
            lower.ends_with(".bl") || lower.ends_with(".bln") || lower.ends_with(".bl.md")
        })
        .collect();
    if candidates.is_empty() {
        return String::new();
    }

    // A shared prefix is the common case with numbered chapter scripts;
    // otherwise fall back to the closest name by edit distance.
    let bare = stem.trim_end_matches(".bl").trim_end_matches(".bln");
    let mut by_prefix: Vec<&String> = candidates
        .iter()
        .filter(|n| n.to_lowercase().starts_with(bare) && !bare.is_empty())
        .collect();
    by_prefix.sort();
    if !by_prefix.is_empty() {
        let list = by_prefix
            .iter()
            .take(3)
            .map(|n| n.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return format!(
            "
  did you mean {list}?"
        );
    }

    candidates.sort_by_key(|n| edit_distance(&stem, &n.to_lowercase()));
    let best = &candidates[0];
    if edit_distance(&stem, &best.to_lowercase()) <= (stem.len() / 2).max(3) {
        return format!(
            "
  did you mean {best}?"
        );
    }
    String::new()
}

/// Levenshtein distance, for the suggestion above.
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[allow(clippy::too_many_arguments)]
fn run_file(
    path: &str,
    verbose: bool,
    structured_events: bool,
    print_result: bool,
    record_path: Option<PathBuf>,
    inputs: Vec<PathBuf>,
    outputs: Vec<PathBuf>,
    raw_parameters: Vec<String>,
    seed: Option<u64>,
    trace: bool,
) {
    let start = Instant::now();
    let (parameters, runtime_parameters) = match run_manifest::parse_parameters(&raw_parameters) {
        Ok(parameters) => parameters,
        Err(error) => fail_run(error, structured_events, &start, None),
    };
    bl_runtime::builtins::set_run_parameters(runtime_parameters);
    if structured_events {
        // A program reading the events gets a warning as one of them, not as
        // coloured text on another stream.
        bl_core::warnings::set_sink(Some(std::sync::Arc::new(|message: &str| {
            events::emit(serde_json::json!({
                "protocol": "biolang.events/v1",
                "event": "warning",
                "message": message,
            }));
        })));
    }
    if let Some(seed) = seed {
        bl_runtime::stats::set_random_seed(seed);
    }
    // Said without starting a GPU: most scripts never use one, and looking
    // for one takes about half a second. The run record reports what ran.
    let compute_backend = bl_runtime::gpu::planned_summary();
    let run_options = run_manifest::RunOptions {
        verbose,
        events: structured_events,
        print_result,
        seed,
        parameters,
        plot_mode: std::env::var("BIOLANG_PLOT").unwrap_or_else(|_| "auto".to_string()),
    };
    let recorder = record_path.map(|destination| {
        run_manifest::RunRecorder::new(destination, Path::new(path), &inputs, &outputs, run_options)
    });
    if let Some(error) = recorder
        .as_ref()
        .and_then(run_manifest::RunRecorder::preflight_error)
    {
        let safe_recorder = recorder
            .as_ref()
            .filter(|recorder| recorder.can_write_safely());
        fail_run(
            format!("Run-record preflight failed:\n{error}"),
            structured_events,
            &start,
            safe_recorder,
        );
    }
    if Path::new(path).is_dir() {
        fail_run(
            format!(
                "'{path}' is a folder. Give the script to run, for example: bl run {}/main.bl",
                path.trim_end_matches(['/', '\\'])
            ),
            structured_events,
            &start,
            recorder.as_ref(),
        );
    }
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(error) => fail_run(
            format!(
                "Error reading '{path}': {error}{}",
                nearby_script_hint(path)
            ),
            structured_events,
            &start,
            recorder.as_ref(),
        ),
    };

    // Show what we're running
    let display_path = PathBuf::from(path);
    let filename = display_path
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    if structured_events {
        events::emit(serde_json::json!({
            "protocol": "biolang.events/v1",
            "event": "started",
            "path": path,
            "file": filename,
            "computeBackend": compute_backend,
            "randomSeed": seed,
            "recordPath": recorder.as_ref().map(|record| record.destination().to_string_lossy()),
        }));
    } else {
        eprintln!("{}", term::err(term::DIM, &format!("▶ running {filename}")));
        // Said before the run, not three hours into it: a transfer function
        // whose helper program is absent fails only when it is reached.
        for warning in bl_runtime::transfer::missing_tool_warnings(
            &source,
            &bl_runtime::transfer::program_on_path,
        ) {
            eprintln!(
                "{}",
                term::err(term::YELLOW, &format!("warning: {warning}"))
            );
        }
        // `push(xs, 2)` alone on a line drops the new list; say so before the
        // script runs on with the old one.
        for warning in bl_parser::lint::discarded_result_lines(&source) {
            eprintln!(
                "{}",
                term::err(term::YELLOW, &format!("warning: {warning}"))
            );
        }
        eprintln!(
            "{}",
            term::err(term::DIM, &format!("  compute backend: {compute_backend}"))
        );
        if let Some(seed) = seed {
            eprintln!(
                "{}",
                term::err(term::DIM, &format!("  random seed: {seed}"))
            );
        }
    }

    let tokens = match bl_lexer::Lexer::new(&source).tokenize() {
        Ok(t) => t,
        Err(error) => fail_run(
            error.format_with_source(&source),
            structured_events,
            &start,
            recorder.as_ref(),
        ),
    };

    let parse_result = match bl_parser::Parser::new(tokens).parse() {
        Ok(r) => r,
        Err(error) => fail_run(
            error.format_with_source(&source),
            structured_events,
            &start,
            recorder.as_ref(),
        ),
    };
    if parse_result.has_errors() {
        fail_run(
            parse_result
                .errors
                .iter()
                .map(|error| error.format_with_source(&source))
                .collect::<Vec<_>>()
                .join("\n"),
            structured_events,
            &start,
            recorder.as_ref(),
        );
    }
    let program = parse_result.program;
    if !structured_events {
        // A misspelled name otherwise surfaces only when the run reaches it,
        // which in a long pipeline can be hours in. Warn, not refuse: the
        // interpreter has the last word on what runs.
        let resolver = bl_runtime::resolve::ImportResolver::new();
        let file = std::path::Path::new(path);
        let exports = |import_path: &str| resolver.exports(import_path, Some(file));
        for finding in bl_runtime::resolve::check_names(&program, &exports) {
            let line = line_of(&source, finding.span.start);
            eprintln!(
                "{}",
                term::err(
                    term::YELLOW,
                    &format!("warning: line {line}: {}", finding.message)
                )
            );
        }
    }

    let mut interpreter = bl_runtime::Interpreter::new();
    interpreter.verbose = verbose;
    if trace {
        interpreter.pipe_trace = Some(Vec::new());
    }
    if let Ok(canonical) = std::fs::canonicalize(path) {
        interpreter.set_current_file(Some(canonical));
    } else {
        interpreter.set_current_file(Some(PathBuf::from(path)));
    }
    if structured_events {
        bl_runtime::builtins::set_output_sink(Some(std::sync::Arc::new(|text| {
            events::emit(serde_json::json!({
                "protocol": "biolang.events/v1",
                "event": "output",
                "stream": "stdout",
                "text": text,
            }));
        })));
        // A printed table is a result the author asked to look at. Emitting one
        // only for the program's trailing expression hid every table written
        // the idiomatic way, as `println(...)` returns Nil.
        let displayed = std::sync::atomic::AtomicUsize::new(0);
        let traced = std::sync::atomic::AtomicUsize::new(0);
        let lines = events::LineIndex::new(&source);
        bl_runtime::builtins::set_display_sink(Some(std::sync::Arc::new(move |value, offset| {
            // A `trace` event carries the line that produced the value so the
            // editor can annotate the source, not just the output log.
            if let Some(offset) = offset {
                if traced.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < MAX_TRACE_EVENTS {
                    events::emit(serde_json::json!({
                        "protocol": "biolang.events/v1",
                        "event": "trace",
                        "line": lines.line_of(offset),
                        "text": events::value_preview(value),
                    }));
                }
            }
            if displayed.load(std::sync::atomic::Ordering::Relaxed) >= MAX_DISPLAYED_RESULTS {
                return;
            }
            if !events::is_structured_result(value) {
                return;
            }
            displayed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            events::emit(serde_json::json!({
                "protocol": "biolang.events/v1",
                "event": "result",
                "value": events::value_to_json(value),
            }));
        })));
    } else {
        // A script may either return an SVG or explicitly print one. Both
        // should obey the same CLI plot policy; normal text is unchanged.
        bl_runtime::builtins::set_output_sink(Some(std::sync::Arc::new(bl_repl::write_cli_output)));
        bl_runtime::builtins::set_output_sink_is_stdout(true);
    }
    let outcome = interpreter.run(&program);
    // Shown whether the run finished or failed: a failed run is when the last
    // stage reached is most worth seeing.
    if let Some(stages) = interpreter.pipe_trace.take() {
        bl_runtime::builtins::flush_trailing_newline();
        if structured_events {
            pipe_report::emit(&stages, Path::new(path), &source);
        } else {
            pipe_report::print(&stages, Path::new(path), &source);
        }
    }
    match outcome {
        Ok(value) => {
            let loaded_modules = interpreter.loaded_module_paths();
            if structured_events {
                bl_runtime::builtins::flush_trailing_newline();
                bl_runtime::builtins::set_output_sink(None);
                bl_runtime::builtins::set_display_sink(None);
                // A script ending in `println(...)` returns Nil. Reporting that
                // as a result padded the run summary with a phantom entry
                // beside the tables the author actually printed.
                if !matches!(value, bl_core::value::Value::Nil) {
                    events::emit(serde_json::json!({
                        "protocol": "biolang.events/v1",
                        "event": "result",
                        "value": events::value_to_json(&value),
                    }));
                }
            } else {
                bl_runtime::builtins::flush_trailing_newline();
                bl_runtime::builtins::set_output_sink(None);
                if print_result && !matches!(value, bl_core::value::Value::Nil) {
                    bl_repl::print_cli_value(&value);
                }
            }
            if let Some(recorder) = &recorder {
                if let Some(error) = recorder.postflight_error() {
                    let message = format!("Run-record postflight failed:\n{error}");
                    let _ = recorder.finish_with_dependencies(
                        "failed",
                        start.elapsed().as_millis(),
                        Some(&message),
                        &loaded_modules,
                    );
                    if structured_events {
                        events::emit(serde_json::json!({
                            "protocol": "biolang.events/v1",
                            "event": "error",
                            "message": message,
                        }));
                        events::emit(serde_json::json!({
                            "protocol": "biolang.events/v1",
                            "event": "finished",
                            "status": "failed",
                            "durationMs": start.elapsed().as_millis(),
                            "recordPath": recorder.destination().to_string_lossy(),
                        }));
                    } else {
                        eprintln!("{}", term::style_error(&message));
                    }
                    bl_runtime::builtins::clear_run_parameters();
                    bl_runtime::tempfiles::cleanup_all();
                    process::exit(1);
                }
                if let Err(error) = recorder.finish_with_dependencies(
                    "succeeded",
                    start.elapsed().as_millis(),
                    None,
                    &loaded_modules,
                ) {
                    if structured_events {
                        events::emit(serde_json::json!({
                            "protocol": "biolang.events/v1",
                            "event": "error",
                            "message": format!("run record could not be written: {error}"),
                        }));
                        events::emit(serde_json::json!({
                            "protocol": "biolang.events/v1",
                            "event": "finished",
                            "status": "failed",
                            "durationMs": start.elapsed().as_millis(),
                        }));
                    } else {
                        eprintln!(
                            "Analysis succeeded, but run record '{}' could not be written: {error}",
                            recorder.destination().display()
                        );
                    }
                    bl_runtime::builtins::clear_run_parameters();
                    bl_runtime::tempfiles::cleanup_all();
                    process::exit(1);
                }
            }
            if structured_events {
                events::emit(serde_json::json!({
                    "protocol": "biolang.events/v1",
                    "event": "finished",
                    "status": "succeeded",
                    "durationMs": start.elapsed().as_millis(),
                    "recordPath": recorder.as_ref().map(|record| record.destination().to_string_lossy()),
                    "staleCache": bl_runtime::apis::stale_api_records(),
                }));
            } else {
                if let Some(summary) = bl_runtime::apis::stale_api_summary() {
                    eprintln!("{} {summary}", term::warning_label());
                }
                let elapsed = start.elapsed();
                eprintln!(
                    "{}",
                    term::err(term::DIM, &format!("✓ done in {elapsed:.2?}"))
                );
                if let Some(recorder) = &recorder {
                    eprintln!("  run record: {}", recorder.destination().display());
                }
            }
            bl_runtime::builtins::clear_run_parameters();
            bl_runtime::tempfiles::cleanup_all();
        }
        Err(e) => {
            let loaded_modules = interpreter.loaded_module_paths();
            if structured_events {
                bl_runtime::builtins::set_output_sink(None);
                bl_runtime::builtins::set_display_sink(None);
                events::emit(serde_json::json!({
                    "protocol": "biolang.events/v1",
                    "event": "error",
                    "message": e.format_with_source(&source),
                }));
                events::emit(serde_json::json!({
                    "protocol": "biolang.events/v1",
                    "event": "finished",
                    "status": "failed",
                    "durationMs": start.elapsed().as_millis(),
                    "staleCache": bl_runtime::apis::stale_api_records(),
                }));
            } else {
                bl_runtime::builtins::flush_trailing_newline();
                bl_runtime::builtins::set_output_sink(None);
                eprintln!("{}", term::style_error(&e.format_with_source(&source)));
                if let Some(summary) = bl_runtime::apis::stale_api_summary() {
                    eprintln!("{} {summary}", term::warning_label());
                }
            }
            let formatted_error = e.format_with_source(&source);
            if let Some(recorder) = &recorder {
                if let Err(error) = recorder.finish_with_dependencies(
                    "failed",
                    start.elapsed().as_millis(),
                    Some(&formatted_error),
                    &loaded_modules,
                ) {
                    eprintln!(
                        "Could not write run record '{}': {error}",
                        recorder.destination().display()
                    );
                }
            }
            bl_runtime::builtins::clear_run_parameters();
            bl_runtime::tempfiles::cleanup_all();
            process::exit(1);
        }
    }
}

/// Format `files` in place, or report/print instead when asked.
///
/// Exits non-zero when `--check` finds work to do, so it drops straight into a
/// CI step or a pre-commit hook.
/// The parse errors in `source`, shown against it; `None` when it parses.
/// The formatter works on text and would re-indent a file that does not
/// parse, so `bl fmt` checks first and leaves such a file alone.
fn parse_errors(source: &str) -> Option<String> {
    let tokens = match bl_lexer::Lexer::new(source).tokenize() {
        Ok(tokens) => tokens,
        Err(error) => return Some(error.format_with_source(source)),
    };
    match bl_parser::Parser::new(tokens).parse() {
        Err(error) => Some(error.format_with_source(source)),
        Ok(parsed) if parsed.has_errors() => Some(
            parsed
                .errors
                .iter()
                .map(|error| error.format_with_source(source))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Ok(_) => None,
    }
}

fn format_files(files: &[String], check: bool, to_stdout: bool, indent: usize) {
    let options = bl_fmt::FormatOptions {
        indent_width: indent.clamp(1, 16),
        ..bl_fmt::FormatOptions::default()
    };
    let mut changed = 0usize;
    let mut failures = 0usize;

    for path in files {
        if path == "-" {
            let mut source = String::new();
            if let Err(error) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut source) {
                eprintln!("cannot read stdin: {error}");
                failures += 1;
                continue;
            }
            if let Some(errors) = parse_errors(&source) {
                eprintln!("<stdin>:\n{}", term::style_error(&errors));
                failures += 1;
                continue;
            }
            print!("{}", bl_fmt::format_source(&source, options));
            continue;
        }

        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{path}: cannot read file: {error}");
                failures += 1;
                continue;
            }
        };
        if let Some(errors) = parse_errors(&source) {
            eprintln!(
                "{path}: not formatted, it does not parse:\n{}",
                term::style_error(&errors)
            );
            failures += 1;
            continue;
        }
        let formatted = bl_fmt::format_source(&source, options);
        if to_stdout {
            print!("{formatted}");
            continue;
        }
        if formatted == source {
            continue;
        }
        changed += 1;
        if check {
            println!("{path}");
            continue;
        }
        if let Err(error) = bl_core::disk::write(path, &formatted) {
            eprintln!("{path}: cannot write file: {error}");
            failures += 1;
        } else {
            println!("formatted {path}");
        }
    }

    if failures > 0 {
        process::exit(1);
    }
    if check && changed > 0 {
        eprintln!(
            "{changed} file{} would be reformatted",
            if changed == 1 { "" } else { "s" }
        );
        process::exit(1);
    }
}

/// Run `test_*` functions across the given files or directories.
///
/// Exits non-zero on any failure so it drops into CI without a wrapper.
fn run_tests(files: &[String], structured_events: bool) {
    let targets = if files.is_empty() {
        vec![".".to_string()]
    } else {
        files.to_vec()
    };
    let paths = testing::collect_files(&targets);
    if paths.is_empty() {
        eprintln!("No .bl files found");
        process::exit(1);
    }

    let started = Instant::now();
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut files_with_tests = 0usize;

    for path in &paths {
        let display = path.display().to_string().replace('\\', "/");
        let outcomes = match testing::run_file(path) {
            Ok(outcomes) => outcomes,
            Err(error) => {
                failed += 1;
                if structured_events {
                    events::emit(serde_json::json!({
                        "protocol": "biolang.events/v1",
                        "event": "testFailed",
                        "file": display,
                        "name": "(file)",
                        "message": error,
                    }));
                } else {
                    eprintln!("{error}");
                }
                continue;
            }
        };
        if outcomes.is_empty() {
            continue;
        }
        files_with_tests += 1;
        if !structured_events {
            println!("\n{display}");
        }
        for outcome in outcomes {
            let label = testing::describe(&outcome.name);
            if outcome.passed {
                passed += 1;
            } else {
                failed += 1;
            }
            if structured_events {
                events::emit(serde_json::json!({
                    "protocol": "biolang.events/v1",
                    "event": if outcome.passed { "testPassed" } else { "testFailed" },
                    "file": display,
                    "name": outcome.name,
                    "label": label,
                    "durationMs": outcome.duration_ms,
                    "message": outcome.message,
                }));
            } else if outcome.passed {
                println!(
                    "  {}   {label} ({} ms)",
                    term::out(term::GREEN, "ok"),
                    outcome.duration_ms
                );
            } else {
                println!("  {} {label}", term::out(term::RED, "FAIL"));
                if let Some(message) = &outcome.message {
                    println!("       {message}");
                }
            }
        }
    }

    let elapsed = started.elapsed();
    if structured_events {
        events::emit(serde_json::json!({
            "protocol": "biolang.events/v1",
            "event": "testFinished",
            "passed": passed,
            "failed": failed,
            "files": files_with_tests,
            "durationMs": elapsed.as_millis(),
        }));
    } else if passed + failed == 0 {
        println!("No tests found. Name a function `test_something` to make it one.");
    } else {
        println!(
            "\n{passed} passed, {failed} failed in {files_with_tests} file{} ({elapsed:.2?})",
            if files_with_tests == 1 { "" } else { "s" }
        );
    }
    if failed > 0 {
        process::exit(1);
    }
}

/// `bl doctor`: a live line on stderr while the checks run, then the report,
/// coloured on a terminal and plain in a pipe.
fn run_doctor() {
    use bl_runtime::capabilities::{doctor_report_with, DoctorStyle, ProbeProgress};
    use std::io::Write;
    let live = term::live_progress();
    let style = if term::stdout_color() {
        DoctorStyle::terminal()
    } else {
        DoctorStyle::plain()
    };
    let progress = |progress: &ProbeProgress| {
        if !live {
            return;
        }
        let mut line = format!(
            "Checking your setup: {} of {} done",
            progress.done, progress.total
        );
        if !progress.waiting.is_empty() {
            let shown: Vec<&str> = progress
                .waiting
                .iter()
                .take(3)
                .map(String::as_str)
                .collect();
            line.push_str(&format!(", waiting on {}", shown.join(", ")));
            if progress.waiting.len() > shown.len() {
                line.push_str(&format!(
                    " and {} more",
                    progress.waiting.len() - shown.len()
                ));
            }
        }
        // One line, rewritten in place; cut to fit a narrow terminal.
        let line: String = line.chars().take(110).collect();
        let mut err = std::io::stderr().lock();
        let _ = write!(err, "\r\x1b[2K{}", term::err(term::DIM, &line));
        let _ = err.flush();
    };
    let report = doctor_report_with(style, &progress);
    if live {
        eprint!("\r\x1b[2K");
    }
    print!("{report}");
}

/// The 1-based line a byte offset falls on.
fn line_of(source: &str, offset: usize) -> usize {
    source.as_bytes()[..offset.min(source.len())]
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count()
        + 1
}

fn check_files(files: &[String]) {
    let mut failures = 0usize;
    let resolver = bl_runtime::resolve::ImportResolver::new();
    for path in files {
        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{path}: cannot read file: {error}");
                failures += 1;
                continue;
            }
        };
        let tokens = match bl_lexer::Lexer::new(&source).tokenize() {
            Ok(tokens) => tokens,
            Err(error) => {
                eprintln!(
                    "{path}:\n{}",
                    term::style_error(&error.format_with_source(&source))
                );
                failures += 1;
                continue;
            }
        };
        let parsed = match bl_parser::Parser::new(tokens).parse() {
            Ok(parsed) => parsed,
            Err(error) => {
                eprintln!(
                    "{path}:\n{}",
                    term::style_error(&error.format_with_source(&source))
                );
                failures += 1;
                continue;
            }
        };
        if parsed.has_errors() {
            eprintln!(
                "{path}:\n{}",
                term::style_error(
                    &parsed
                        .errors
                        .iter()
                        .map(|error| error.format_with_source(&source))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            );
            failures += 1;
            continue;
        }
        // Warnings, not failures: the file is valid and runs.
        for warning in bl_parser::lint::discarded_result_lines(&source) {
            eprintln!(
                "{path}: {}",
                term::err(term::YELLOW, &format!("warning: {warning}"))
            );
        }
        let file = std::path::Path::new(path);
        let exports = |import_path: &str| resolver.exports(import_path, Some(file));
        let findings = bl_runtime::resolve::check_names(&parsed.program, &exports);
        let mut file_failed = false;
        for finding in findings {
            match finding.severity {
                bl_runtime::resolve::Severity::Error => {
                    let kind = match finding.kind {
                        bl_runtime::resolve::Kind::Name => bl_core::error::ErrorKind::NameError,
                        bl_runtime::resolve::Kind::Arguments => {
                            bl_core::error::ErrorKind::ArityError
                        }
                    };
                    let error = bl_core::error::BioLangError::new(
                        kind,
                        finding.message,
                        Some(finding.span),
                    );
                    eprintln!(
                        "{path}:\n{}",
                        term::style_error(&error.format_with_source(&source))
                    );
                    file_failed = true;
                }
                bl_runtime::resolve::Severity::Warning => {
                    let line = line_of(&source, finding.span.start);
                    eprintln!(
                        "{path}: {}",
                        term::err(
                            term::YELLOW,
                            &format!("warning: line {line}: {}", finding.message)
                        )
                    );
                }
            }
        }
        if file_failed {
            failures += 1;
        }
    }
    if failures > 0 {
        eprintln!(
            "{failures} of {} BioLang file{} failed checking",
            files.len(),
            if files.len() == 1 { "" } else { "s" }
        );
        process::exit(1);
    }
    println!(
        "Checked {} BioLang file{}",
        files.len(),
        if files.len() == 1 { "" } else { "s" }
    );
}

fn start_repl() {
    let mut repl = bl_repl::Repl::new();
    if let Err(e) = repl.run() {
        eprintln!("REPL error: {e}");
        process::exit(1);
    }
}

fn cmd_lsp() {
    // Spawn bl-lsp binary (built from bl-lsp crate in same workspace)
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bl"));
    let lsp_exe = exe
        .parent()
        .map(|p| p.join(format!("bl-lsp{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.exists());

    if let Some(lp) = lsp_exe {
        let status = std::process::Command::new(lp).status();
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => process::exit(s.code().unwrap_or(1)),
            Err(e) => {
                eprintln!("Error running bl-lsp: {e}");
                process::exit(1);
            }
        }
    } else {
        eprintln!("bl-lsp binary not found. Build it first: cargo build -p bl-lsp");
        process::exit(1);
    }
}

fn cmd_add(name: &str, local_path: Option<&str>) {
    let dir_name = bl_runtime::plugins::normalize_plugin_name(name);

    let target = match bl_runtime::plugins::plugins_dir() {
        Some(d) => d.join(&dir_name),
        None => {
            eprintln!("Error: cannot determine plugins directory (no HOME)");
            process::exit(1);
        }
    };

    let source = match local_path {
        Some(p) => PathBuf::from(p),
        None => {
            eprintln!("Error: --path is required (remote install not yet supported)");
            process::exit(1);
        }
    };

    // Validate source has plugin.json
    let manifest_path = source.join("plugin.json");
    if !manifest_path.is_file() {
        eprintln!("Error: no plugin.json found in '{}'", source.display());
        process::exit(1);
    }

    // Validate plugin.json is valid
    let content = match std::fs::read_to_string(&manifest_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error reading plugin.json: {e}");
            process::exit(1);
        }
    };
    if serde_json::from_str::<serde_json::Value>(&content).is_err() {
        eprintln!("Error: invalid JSON in plugin.json");
        process::exit(1);
    }

    // Copy directory contents
    if target.exists() {
        let _ = std::fs::remove_dir_all(&target);
    }
    if let Err(e) = copy_dir_recursive(&source, &target) {
        eprintln!("Error copying plugin: {e}");
        process::exit(1);
    }

    println!("Installed plugin '{name}' to {}", target.display());
}

fn cmd_remove(name: &str) {
    let dir_name = bl_runtime::plugins::normalize_plugin_name(name);

    let target = match bl_runtime::plugins::plugins_dir() {
        Some(d) => d.join(&dir_name),
        None => {
            eprintln!("Error: cannot determine plugins directory");
            process::exit(1);
        }
    };

    if !target.exists() {
        eprintln!("Plugin '{name}' is not installed");
        process::exit(1);
    }

    if let Err(e) = std::fs::remove_dir_all(&target) {
        eprintln!("Error removing plugin: {e}");
        process::exit(1);
    }

    println!("Removed plugin '{name}'");
}

fn cmd_plugins() {
    let plugins = bl_runtime::plugins::list_installed_plugins();

    if plugins.is_empty() {
        println!("No plugins installed.");
        println!("Use 'bl add <name> --path <dir>' to install a plugin.");
        return;
    }

    println!(
        "{:<20} {:<10} {:<12} DESCRIPTION",
        "NAME", "VERSION", "KIND"
    );
    println!("{}", "-".repeat(70));
    for p in &plugins {
        println!(
            "{:<20} {:<10} {:<12} {}",
            p.name, p.version, p.kind, p.description
        );
    }
    println!("\n{} plugin(s) installed.", plugins.len());
}

fn cmd_init(name: Option<&str>) {
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let pkg_name = name.map(|s| s.to_string()).unwrap_or_else(|| {
        dir.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "my-project".to_string())
    });

    match bl_runtime::package::init_package(&dir, &pkg_name) {
        Ok(path) => println!("Created {}", path.display()),
        Err(e) => {
            eprintln!("Error: {e}");
            process::exit(1);
        }
    }
}

fn cmd_install(source: Option<&str>, git: Option<&str>, branch: Option<&str>) {
    // If no args, install all deps from biolang.toml
    if source.is_none() && git.is_none() {
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        match bl_runtime::package::read_manifest(&dir) {
            Ok(manifest) => {
                if manifest.dependencies.is_empty() {
                    println!("No dependencies to install.");
                    return;
                }
                for (name, dep) in &manifest.dependencies {
                    match dep {
                        bl_runtime::package::Dependency::Version(v) => {
                            println!("Skipping {name}@{v} (registry not yet supported)");
                        }
                        bl_runtime::package::Dependency::Detailed(d) => {
                            if let Some(path) = &d.path {
                                match bl_runtime::package::install_path_dep(
                                    name,
                                    &PathBuf::from(path),
                                ) {
                                    Ok(p) => println!("Installed {name} from {}", p.display()),
                                    Err(e) => eprintln!("Error installing {name}: {e}"),
                                }
                            } else if let Some(url) = &d.git {
                                match bl_runtime::package::install_git_dep(
                                    name,
                                    url,
                                    d.branch.as_deref(),
                                ) {
                                    Ok(p) => println!("Installed {name} from {}", p.display()),
                                    Err(e) => eprintln!("Error installing {name}: {e}"),
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
        return;
    }

    // Install a specific package
    if let Some(url) = git {
        let name = source.unwrap_or_else(|| {
            url.rsplit('/')
                .next()
                .unwrap_or("package")
                .trim_end_matches(".git")
        });
        match bl_runtime::package::install_git_dep(name, url, branch) {
            Ok(p) => println!("Installed {name} to {}", p.display()),
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
    } else if let Some(path) = source {
        let src = PathBuf::from(path);
        if !src.exists() {
            // A name: the registry first, which checks every file against
            // its SHA-256 and needs no git. `bl install apis` updates the
            // database clients this way, ahead of the next BioLang.
            match data_registry::install_package(
                path,
                &bl_runtime::package::packages_dir(),
                None,
                false,
            ) {
                Ok((dir, version, true)) => {
                    println!("Installed {path} {version} to {}", dir.display());
                    return;
                }
                Ok((dir, version, false)) => {
                    println!("{path} {version} is already installed at {}", dir.display());
                    return;
                }
                Err(error) if !error.contains("was not found in the registry") => {
                    eprintln!("Error: {error}");
                    process::exit(1);
                }
                Err(_) => {}
            }
            if let Some(url) = bl_runtime::package::registry_git_url(path) {
                match bl_runtime::package::install_git_dep(path, url, branch) {
                    Ok(p) => println!("Installed {path} to {}", p.display()),
                    Err(e) => {
                        eprintln!("Error: {e}");
                        process::exit(1);
                    }
                }
                return;
            }
            eprintln!(
                "Error: package '{path}' is not a known package or an existing local path\n\
                 hint: install a Git package with `bl install <name> --git <url>`"
            );
            process::exit(1);
        }
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "package".to_string());
        match bl_runtime::package::install_path_dep(&name, &src) {
            Ok(p) => println!("Installed {name} to {}", p.display()),
            Err(e) => {
                eprintln!("Error: {e}");
                process::exit(1);
            }
        }
    }
}

fn cmd_examples(package: &str, copy: Option<&str>) {
    let local = PathBuf::from(package);
    let package_dir = if local.is_dir() {
        local
    } else {
        bl_runtime::package::resolve_package(package).unwrap_or_else(|| {
            eprintln!("Package '{package}' is not installed. Install it first with `bl install`.");
            process::exit(1);
        })
    };

    let examples = match bl_runtime::package::list_examples(&package_dir) {
        Ok(examples) => examples,
        Err(error) => {
            eprintln!("Error: {error}");
            process::exit(1);
        }
    };

    if let Some(destination) = copy {
        let destination = PathBuf::from(destination);
        match bl_runtime::package::copy_examples(&package_dir, &destination) {
            Ok(path) => {
                println!(
                    "Copied {} example file(s) to {}",
                    examples.len(),
                    path.display()
                )
            }
            Err(error) => {
                eprintln!("Error: {error}");
                process::exit(1);
            }
        }
        return;
    }

    let root = package_dir.join("examples");
    println!("Examples for {package} ({})", root.display());
    for example in examples {
        println!("{}", example.display());
    }
}

fn cmd_import(
    file: &str,
    from: Option<&str>,
    name: Option<&str>,
    output: Option<&str>,
    validate: bool,
    json: bool,
) {
    let from_stdin = file == "-";

    // The name used for format detection and output naming: explicit --name wins,
    // otherwise the source path's file name. Required when reading from stdin.
    let filename = match name {
        Some(n) => n.to_string(),
        None if from_stdin => {
            eprintln!("Reading from stdin requires --name <file.py|.R|.ipynb|.Rmd>");
            process::exit(1);
        }
        None => PathBuf::from(file)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| file.to_string()),
    };

    let source = if from_stdin {
        let mut buffer = String::new();
        if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer) {
            eprintln!("Error reading stdin: {e}");
            process::exit(1);
        }
        buffer
    } else {
        match std::fs::read_to_string(file) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Error reading '{file}': {e}");
                process::exit(1);
            }
        }
    };

    let lang = match from {
        Some(l) => l.to_lowercase(),
        None => match import::detect_language(Path::new(&filename)) {
            Some(l) => l.to_string(),
            None => {
                eprintln!(
                    "Cannot detect language from '{filename}'.\n\
                     Use --from python, r, ipynb, or rmd"
                );
                process::exit(1);
            }
        },
    };

    let lang = match import::normalize_format(&lang) {
        Some(format) => format.to_string(),
        None => {
            eprintln!("Unsupported import format '{lang}'. Supported: python, r, ipynb, rmd");
            process::exit(1);
        }
    };

    let is_notebook = import::is_notebook_format(&lang);

    if !json {
        eprintln!(
            "Converting {filename} ({lang} → BioLang {})…",
            if is_notebook {
                ".bln notebook"
            } else {
                ".bl script"
            }
        );
    }

    let imported = match import::import_source(&source, &lang, &filename) {
        Ok(imported) => imported,
        Err(error) => {
            eprintln!("Import failed: {error}");
            process::exit(1);
        }
    };

    // JSON mode: emit the full ImportResult (content + validation) and return.
    // Validation diagnostics are carried in the payload, so exit stays 0.
    if json {
        match serde_json::to_string(&imported) {
            Ok(text) => {
                println!("{text}");
                return;
            }
            Err(error) => {
                eprintln!("Cannot serialize import result: {error}");
                process::exit(1);
            }
        }
    }

    let converted = imported.content;

    // Derive a default output path when --output is not given for notebooks
    let derived_output: Option<String> = if is_notebook && output.is_none() {
        let stem = Path::new(&filename)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| filename.clone());
        Some(format!("{stem}.bln"))
    } else {
        None
    };

    let out_path = output.or(derived_output.as_deref());

    match out_path {
        Some(out_path) => {
            if let Err(e) = bl_core::disk::write(out_path, &converted) {
                eprintln!("Error writing '{out_path}': {e}");
                process::exit(1);
            }
            eprintln!("Written to {out_path}");
            if is_notebook {
                eprintln!("Run: bl notebook {out_path}");
            } else {
                eprintln!("Run: bl check {out_path}");
            }
        }
        None => {
            print!("{converted}");
        }
    }
    if validate {
        if imported.validation.valid {
            eprintln!(
                "Validation passed ({} {} checked)",
                imported.validation.units_checked,
                if is_notebook { "cells" } else { "script" }
            );
        } else {
            eprintln!(
                "Validation found {} diagnostic{}:",
                imported.validation.diagnostics.len(),
                if imported.validation.diagnostics.len() == 1 {
                    ""
                } else {
                    "s"
                }
            );
            for diagnostic in &imported.validation.diagnostics {
                eprintln!(
                    "{}:{}:{}: {}",
                    diagnostic.unit, diagnostic.line, diagnostic.column, diagnostic.message
                );
            }
            process::exit(2);
        }
    }
}

/// Recursively copy a directory.
fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}
