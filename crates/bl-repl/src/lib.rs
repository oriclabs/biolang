use bl_core::value::RecordMap;
use bl_core::value::{table_cell, Table, Value};
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::builtins::{all_builtin_names, flush_trailing_newline, set_output_sink};
use bl_runtime::plot::TerminalImage;
use bl_runtime::Interpreter;
use rustyline::completion::{Completer, Pair};
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::{History, SearchDirection};
use rustyline::validate::Validator;
use rustyline::{Config, Context, Editor, Helper};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

const PROMPT: &str = "bl> ";
const CONTINUATION: &str = "+   ";
const PLOT_MODE_ENV: &str = "BIOLANG_PLOT";
const PLOT_DIR_ENV: &str = "BIOLANG_PLOT_DIR";

// ANSI colour codes. Each one writes itself only while the REPL may use
// colour (see `color_enabled`), so `format!("{RED}...{RESET}")` comes out
// plain under `--color never`, `NO_COLOR` or a pipe, with no change at the
// places that draw.
const RED: Sgr = Sgr("\x1b[31m");
const GREEN: Sgr = Sgr("\x1b[32m");
const YELLOW: Sgr = Sgr("\x1b[33m");
const BLUE: Sgr = Sgr("\x1b[34m");
const MAGENTA: Sgr = Sgr("\x1b[35m");
const CYAN: Sgr = Sgr("\x1b[36m");
const DIM: Sgr = Sgr("\x1b[2m");
const BOLD: Sgr = Sgr("\x1b[1m");
const UNDERLINE: Sgr = Sgr("\x1b[4m");
const RESET: Sgr = Sgr("\x1b[0m");

/// An SGR escape sequence that is written only when colour is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sgr(&'static str);

impl Sgr {
    /// The sequence, or nothing when colour is off.
    fn as_str(self) -> &'static str {
        if color_enabled() {
            self.0
        } else {
            ""
        }
    }

    /// The sequence whether or not colour is on, for removing it from text.
    fn code(self) -> &'static str {
        self.0
    }
}

impl std::fmt::Display for Sgr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether the REPL colours what it draws: 0 until decided, then 1 (on) or
/// 2 (off). Decided once, on first use, since the inputs (the `--color`
/// option, `NO_COLOR`, `FORCE_COLOR`, whether stdout is a terminal) do not
/// change during a session, and a table asks for every cell it colours.
static REPL_COLOR: AtomicU8 = AtomicU8::new(0);

/// May the REPL colour its output? The same rule as the rest of `bl`
/// (`bl_core::term`): `--color always` or `never` decides; under `auto`,
/// colour is on only when stdout is a terminal and `NO_COLOR` is unset or
/// empty, unless `FORCE_COLOR` is set.
pub fn color_enabled() -> bool {
    match REPL_COLOR.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let on = bl_core::term::stdout_color();
            set_color_enabled(on);
            on
        }
    }
}

/// Whether `--color always` was given.
fn color_forced() -> bool {
    bl_core::term::color_choice() == bl_core::term::ColorChoice::Always
}

/// Settle whether the REPL colours its output, overriding the decision
/// `color_enabled` would make. For front ends that know better, and tests.
pub fn set_color_enabled(on: bool) {
    REPL_COLOR.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}

const REPL_COMMANDS: &[&str] = &[
    ":builtins",
    ":clear",
    ":cls",
    ":env",
    ":export",
    ":exit",
    ":paste",
    ":fns",
    ":h",
    ":help",
    ":history",
    ":load",
    ":plot",
    ":plugins",
    ":profile",
    ":q",
    ":quit",
    ":reset",
    ":restore",
    ":save",
    ":workspace",
    ":time",
    ":type",
];

/// (command, description) — used for auto-hints when typing `:` commands
const REPL_COMMAND_HINTS: &[(&str, &str)] = &[
    (":help", "Show help"),
    (":h", "Show help"),
    (":paste", "Paste a multi-line block; end it with a lone '.'"),
    (":quit", "Exit the REPL"),
    (":q", "Exit the REPL"),
    (":exit", "Exit the REPL"),
    (":env", "Show user-defined variables"),
    (":export", "Stream a named variable to a file <name> <file>"),
    (":builtins", "List built-in functions [category]"),
    (":fns", "List built-in functions [category]"),
    (":type", "Show expression type <expr>"),
    (":time", "Evaluate with timing <expr>"),
    (":load", "Load a .bl script <file>"),
    (":save", "Save session to file <file>"),
    (":workspace", "Save variable values to a file [file]"),
    (":restore", "Restore variable values from a file [file]"),
    (":reset", "Clear all user-defined state"),
    (":plugins", "List installed plugins"),
    (":profile", "Profile expression <expr>"),
    (":clear", "Clear the screen"),
    (":cls", "Clear the screen"),
    (":history", "Show command history [n] or search [text]"),
    (
        ":plot",
        "Plot display mode, or histogram of last result [mode|bins]",
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum PlotDisplayMode {
    Auto = 0,
    Unicode = 1,
    Ascii = 2,
    File = 3,
    Open = 4,
    Raw = 5,
    None = 6,
    /// As an image, by the protocol the terminal is known to take.
    Image = 7,
    Kitty = 8,
    Iterm = 9,
    Sixel = 10,
    Blocks = 11,
}

/// Cache behind `PlotDisplayMode::current()`.
///
/// The mode is consulted once per `print` call, and `std::env::var` allocates a
/// fresh `String` every time it is asked. `UNSEEDED` means the environment has
/// not been read yet; after the first call this is a relaxed atomic load on the
/// output hot path. It also stops `:plot` from writing process-wide environment
/// state as the only way to publish a mode change.
const UNSEEDED_PLOT_MODE: u8 = u8::MAX;
static PLOT_MODE_CACHE: AtomicU8 = AtomicU8::new(UNSEEDED_PLOT_MODE);

impl PlotDisplayMode {
    fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "unicode" | "braille" => Some(Self::Unicode),
            "ascii" => Some(Self::Ascii),
            "file" => Some(Self::File),
            "open" => Some(Self::Open),
            "raw" | "svg" => Some(Self::Raw),
            "none" | "off" => Some(Self::None),
            "image" => Some(Self::Image),
            "kitty" => Some(Self::Kitty),
            "iterm" | "iterm2" => Some(Self::Iterm),
            "sixel" => Some(Self::Sixel),
            "blocks" => Some(Self::Blocks),
            _ => None,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Auto),
            1 => Some(Self::Unicode),
            2 => Some(Self::Ascii),
            3 => Some(Self::File),
            4 => Some(Self::Open),
            5 => Some(Self::Raw),
            6 => Some(Self::None),
            7 => Some(Self::Image),
            8 => Some(Self::Kitty),
            9 => Some(Self::Iterm),
            10 => Some(Self::Sixel),
            11 => Some(Self::Blocks),
            _ => None,
        }
    }

    fn current() -> Self {
        if let Some(mode) = Self::from_code(PLOT_MODE_CACHE.load(Ordering::Relaxed)) {
            return mode;
        }
        let mode = std::env::var(PLOT_MODE_ENV)
            .ok()
            .as_deref()
            .and_then(Self::from_name)
            .unwrap_or(Self::Auto);
        PLOT_MODE_CACHE.store(mode as u8, Ordering::Relaxed);
        mode
    }

    /// Select the mode for the rest of the session.
    ///
    /// The environment variable stays the interface a child process or a
    /// notebook backend reads, so it is kept in step with the cache.
    fn make_current(self) {
        std::env::set_var(PLOT_MODE_ENV, self.name());
        PLOT_MODE_CACHE.store(self as u8, Ordering::Relaxed);
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Unicode => "unicode",
            Self::Ascii => "ascii",
            Self::File => "file",
            Self::Open => "open",
            Self::Raw => "raw",
            Self::None => "none",
            Self::Image => "image",
            Self::Kitty => "kitty",
            Self::Iterm => "iterm",
            Self::Sixel => "sixel",
            Self::Blocks => "blocks",
        }
    }

    /// The image encoding this mode asks for by name.
    fn image_encoding(self) -> Option<TerminalImage> {
        match self {
            Self::Kitty => Some(TerminalImage::Kitty),
            Self::Iterm => Some(TerminalImage::Iterm),
            Self::Sixel => Some(TerminalImage::Sixel),
            Self::Blocks => Some(TerminalImage::Blocks),
            _ => None,
        }
    }
}

/// The way this terminal is known to take images, from its environment, or
/// `None` when that is not certain.
///
/// Only terminals that name themselves and always take the protocol count. A
/// terminal that may (VS Code, Windows Terminal, Konsole, mintty) would
/// otherwise get a screen of base64 or nothing at all. Nor do those inside
/// tmux or screen, which do not pass images on, and WezTerm on Windows, where
/// the console layer between may drop them: there the mode is given by name.
fn detected_image_protocol(
    variable: impl Fn(&str) -> Option<String>,
    windows: bool,
) -> Option<TerminalImage> {
    let set = |name: &str| variable(name).is_some_and(|value| !value.is_empty());
    let term = variable("TERM").unwrap_or_default();
    if set("NO_COLOR")
        || set("TMUX")
        || set("STY")
        || ["dumb", "screen", "tmux"]
            .iter()
            .any(|name| term.starts_with(name))
    {
        return None;
    }
    let program = variable("TERM_PROGRAM").unwrap_or_default();
    if set("KITTY_WINDOW_ID")
        || ["xterm-kitty", "xterm-ghostty"].contains(&term.as_str())
        || program == "ghostty"
    {
        return Some(TerminalImage::Kitty);
    }
    if program == "iTerm.app"
        || variable("LC_TERMINAL").as_deref() == Some("iTerm2")
        || (program == "WezTerm" && !windows)
    {
        return Some(TerminalImage::Iterm);
    }
    if term == "foot" || term.starts_with("foot-") || term.starts_with("mlterm") {
        return Some(TerminalImage::Sixel);
    }
    None
}

fn image_protocol() -> Option<TerminalImage> {
    if bl_core::term::color_choice() == bl_core::term::ColorChoice::Never {
        return None;
    }
    detected_image_protocol(|name| std::env::var(name).ok(), cfg!(windows))
}

const KEYWORDS: &[&str] = &[
    "and", "else", "enum", "false", "fn", "for", "if", "import", "in", "into", "let", "match",
    "nil", "not", "null", "or", "return", "true", "while", "yield",
];

// ── Tab Completion Helper ────────────────────────────────────────

struct BioHelper {
    words: Vec<String>,
    /// User-defined names, so hints can say where a suggestion came from.
    user_vars: Vec<String>,
    /// Display-only suffix appended by highlight_hint (not inserted on accept).
    hint_desc: RefCell<String>,
}

impl BioHelper {
    fn new() -> Self {
        let mut words: Vec<String> = KEYWORDS.iter().map(|s| s.to_string()).collect();
        // Runtime registration is authoritative; the curated catalog only adds metadata.
        for name in all_builtin_names() {
            if !words.contains(&name.to_string()) {
                words.push(name.to_string());
            }
        }
        words.sort();
        Self {
            words,
            user_vars: Vec::new(),
            hint_desc: RefCell::new(String::new()),
        }
    }

    /// Rebuild the completion word list from the interpreter's environment.
    fn refresh_from(&mut self, interp: &Interpreter) {
        let mut words: Vec<String> = KEYWORDS.iter().map(|s| s.to_string()).collect();
        // Include all builtin names
        for name in all_builtin_names() {
            words.push(name.to_string());
        }
        let mut user: Vec<String> = Vec::new();
        for (name, value) in interp.env().list_global_vars() {
            if name != "_" && !matches!(value, Value::NativeFunction { .. }) {
                user.push(name.to_string());
            }
            if !words.contains(&name.to_string()) {
                words.push(name.to_string());
            }
        }
        words.sort();
        words.dedup();
        user.sort();
        self.words = words;
        self.user_vars = user;
    }

    /// Longest common prefix of every word starting with `prefix`, plus how
    /// many matched. Used to show ghost text for an ambiguous prefix.
    fn common_completion(&self, prefix: &str) -> Option<(String, usize)> {
        let matches: Vec<&String> = self
            .words
            .iter()
            .filter(|w| w.starts_with(prefix))
            .collect();
        let (first, rest) = matches.split_first()?;
        let mut common = (*first).clone();
        for w in rest {
            let keep = common
                .char_indices()
                .zip(w.char_indices())
                .take_while(|((_, a), (_, b))| a == b)
                .count();
            common.truncate(
                common
                    .char_indices()
                    .nth(keep)
                    .map(|(i, _)| i)
                    .unwrap_or(common.len()),
            );
            if common.len() <= prefix.len() {
                break; // nothing further is shared; the count is still exact
            }
        }
        let completion = if common.len() <= prefix.len() {
            String::new()
        } else {
            common[prefix.len()..].to_string()
        };
        Some((completion, matches.len()))
    }
}

impl Completer for BioHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let text = &line[..pos];

        // Complete REPL commands
        if text.trim_start().starts_with(':') {
            if let Some(colon_pos) = text.find(':') {
                let prefix = &text[colon_pos..];
                let matches: Vec<Pair> = REPL_COMMANDS
                    .iter()
                    .filter(|c| c.starts_with(prefix) && **c != prefix)
                    .map(|c| Pair {
                        display: c.to_string(),
                        replacement: c.to_string(),
                    })
                    .collect();
                return Ok((colon_pos, matches));
            }
        }

        // Find current word boundary
        let start = text
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map(|i| i + text[i..].chars().next().map_or(1, |c| c.len_utf8()))
            .unwrap_or(0);
        let prefix = &text[start..];
        if prefix.is_empty() {
            return Ok((pos, vec![]));
        }

        let matches: Vec<Pair> = self
            .words
            .iter()
            .filter(|w| w.starts_with(prefix) && w.as_str() != prefix)
            .map(|w| Pair {
                display: w.clone(),
                replacement: w.clone(),
            })
            .collect();
        Ok((start, matches))
    }
}

impl Hinter for BioHelper {
    type Hint = String;

    fn hint(&self, line: &str, pos: usize, _ctx: &Context<'_>) -> Option<String> {
        let text = &line[..pos];
        if pos != line.len() || text.is_empty() {
            *self.hint_desc.borrow_mut() = String::new();
            return None;
        }

        // Hint for : commands — only return completion text, store description separately
        let trimmed = text.trim_start();
        if trimmed.starts_with(':') {
            for (cmd, desc) in REPL_COMMAND_HINTS {
                if cmd.starts_with(trimmed) && *cmd != trimmed {
                    *self.hint_desc.borrow_mut() = format!(" — {desc}");
                    return Some(cmd[trimmed.len()..].to_string());
                }
            }
            *self.hint_desc.borrow_mut() = String::new();
            return None;
        }

        // Find last word
        let start = text
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map(|i| i + text[i..].chars().next().map_or(1, |c| c.len_utf8()))
            .unwrap_or(0);
        let word = &text[start..];
        if word.len() < 2 || text.ends_with('(') {
            *self.hint_desc.borrow_mut() = String::new();
            return None;
        }

        // A known function completes to its full signature.
        if let Some(sig) = fn_signature(word) {
            *self.hint_desc.borrow_mut() = String::new();
            return Some(sig[word.len()..].to_string());
        }

        // Otherwise fall back to the completion word list, so user-defined
        // variables and builtins without a catalogued signature still get
        // ghost text.
        let (completion, n) = self.common_completion(word)?;
        let full = format!("{word}{completion}");
        *self.hint_desc.borrow_mut() = if n > 1 {
            format!("  ({n} matches — Tab to list)")
        } else if self.user_vars.contains(&full) {
            "  (your variable)".to_string()
        } else {
            String::new()
        };
        if completion.is_empty() && n <= 1 {
            return None;
        }
        Some(completion)
    }
}

impl Highlighter for BioHelper {
    fn highlight_prompt<'b, 's: 'b, 'p: 'b>(
        &'s self,
        prompt: &'p str,
        _default: bool,
    ) -> Cow<'b, str> {
        Cow::Borrowed(prompt)
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        let desc = self.hint_desc.borrow();
        if desc.is_empty() {
            Cow::Owned(format!("{DIM}{hint}{RESET}"))
        } else {
            Cow::Owned(format!("{DIM}{hint}{desc}{RESET}"))
        }
    }

    fn highlight_char(
        &self,
        _line: &str,
        _pos: usize,
        _kind: rustyline::highlight::CmdKind,
    ) -> bool {
        // Force redraw so ANSI codes from hints don't leak into history recall
        true
    }
}

impl Validator for BioHelper {}
impl Helper for BioHelper {}

// ── REPL ─────────────────────────────────────────────────────────

pub struct Repl {
    interpreter: Interpreter,
    api_cache: ApiCache,
}

const CONSOLE_PROTOCOL: &str = "biolang.console/v1";
const CONSOLE_CAPABILITIES: &[&str] = &["export-variable"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleRequest {
    id: u64,
    command: String,
    source: Option<String>,
    name: Option<String>,
    path: Option<String>,
    format: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleVariable {
    name: String,
    type_name: String,
    preview: String,
    size_bytes: usize,
    members: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleEnvironment {
    variables: Vec<ConsoleVariable>,
    total_bytes: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleValue {
    kind: &'static str,
    type_name: String,
    text: String,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    sequence: Option<String>,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleResponse {
    protocol: &'static str,
    capabilities: &'static [&'static str],
    id: u64,
    status: &'static str,
    output: String,
    value: Option<ConsoleValue>,
    error: Option<String>,
    duration_ms: u128,
    environment: ConsoleEnvironment,
}

/// Run a newline-delimited JSON session for editor integrations.
///
/// This protocol intentionally lives beside the interactive REPL so all clients
/// share the same parser, interpreter, last-result binding, and environment rules.
pub fn run_console_protocol() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{self, BufRead, Write};

    let mut interpreter = Interpreter::new();
    let current_file = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".biolang-console.bl");
    interpreter.set_current_file(Some(current_file));

    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let request = match serde_json::from_str::<ConsoleRequest>(&line) {
            Ok(request) => request,
            Err(error) => {
                let response = ConsoleResponse {
                    protocol: CONSOLE_PROTOCOL,
                    capabilities: CONSOLE_CAPABILITIES,
                    id: 0,
                    status: "error",
                    output: String::new(),
                    value: None,
                    error: Some(format!("Invalid console request: {error}")),
                    duration_ms: 0,
                    environment: console_environment(&interpreter),
                };
                serde_json::to_writer(&mut stdout, &response)?;
                writeln!(stdout)?;
                stdout.flush()?;
                continue;
            }
        };

        let response = match request.command.as_str() {
            "evaluate" => evaluate_console_request(
                request.id,
                request.source.as_deref().unwrap_or_default(),
                &mut interpreter,
            ),
            "reset" => {
                interpreter.reset();
                ConsoleResponse {
                    protocol: CONSOLE_PROTOCOL,
                    capabilities: CONSOLE_CAPABILITIES,
                    id: request.id,
                    status: "ok",
                    output: String::new(),
                    value: None,
                    error: None,
                    duration_ms: 0,
                    environment: console_environment(&interpreter),
                }
            }
            "inspect" | "ping" => ConsoleResponse {
                protocol: CONSOLE_PROTOCOL,
                capabilities: CONSOLE_CAPABILITIES,
                id: request.id,
                status: "ok",
                output: String::new(),
                value: None,
                error: None,
                duration_ms: 0,
                environment: console_environment(&interpreter),
            },
            "export" => {
                let started = Instant::now();
                let result = (|| {
                    let name = request
                        .name
                        .as_deref()
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| "Console export requires a variable name".to_string())?;
                    let path = request
                        .path
                        .as_deref()
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| "Console export requires a destination path".to_string())?;
                    let format = bl_runtime::value_export::ValueExportFormat::parse(
                        request.format.as_deref().unwrap_or("json"),
                    )?;
                    let value = interpreter
                        .env()
                        .get(name, None)
                        .map_err(|_| format!("Variable '{name}' is not defined"))?;
                    bl_runtime::value_export::export_value_to_path(
                        value,
                        std::path::Path::new(path),
                        format,
                    )
                    .map(|summary| summary.bytes)
                })();
                match result {
                    Ok(bytes) => ConsoleResponse {
                        protocol: CONSOLE_PROTOCOL,
                        capabilities: CONSOLE_CAPABILITIES,
                        id: request.id,
                        status: "ok",
                        output: format!("Exported {bytes} bytes"),
                        value: None,
                        error: None,
                        duration_ms: started.elapsed().as_millis(),
                        environment: console_environment(&interpreter),
                    },
                    Err(error) => ConsoleResponse {
                        protocol: CONSOLE_PROTOCOL,
                        capabilities: CONSOLE_CAPABILITIES,
                        id: request.id,
                        status: "error",
                        output: String::new(),
                        value: None,
                        error: Some(error),
                        duration_ms: started.elapsed().as_millis(),
                        environment: console_environment(&interpreter),
                    },
                }
            }
            command => ConsoleResponse {
                protocol: CONSOLE_PROTOCOL,
                capabilities: CONSOLE_CAPABILITIES,
                id: request.id,
                status: "error",
                output: String::new(),
                value: None,
                error: Some(format!("Unknown console command '{command}'")),
                duration_ms: 0,
                environment: console_environment(&interpreter),
            },
        };
        serde_json::to_writer(&mut stdout, &response)?;
        writeln!(stdout)?;
        stdout.flush()?;
    }
    Ok(())
}

fn evaluate_console_request(
    id: u64,
    source: &str,
    interpreter: &mut Interpreter,
) -> ConsoleResponse {
    let started = Instant::now();
    let buffer = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    bl_runtime::builtins::set_output_buffer(Some(buffer.clone()));

    let result = Lexer::new(source)
        .tokenize()
        .map_err(|error| error.format_with_source(source))
        .and_then(|tokens| {
            Parser::new(tokens)
                .parse()
                .map_err(|error| error.format_with_source(source))
        })
        .and_then(|parsed| {
            if parsed.has_errors() {
                Err(parsed
                    .errors
                    .iter()
                    .map(|error| error.format_with_source(source))
                    .collect::<Vec<_>>()
                    .join("\n"))
            } else {
                interpreter
                    .run(&parsed.program)
                    .map_err(|error| error.format_with_source(source))
            }
        });

    bl_runtime::builtins::flush_trailing_newline();
    bl_runtime::builtins::set_output_buffer(None);
    let output = buffer.lock().map(|value| value.clone()).unwrap_or_default();
    let duration_ms = started.elapsed().as_millis();

    match result {
        Ok(value) => {
            let console_value = if matches!(value, Value::Nil) {
                None
            } else {
                interpreter.env_mut().define("_".to_string(), value.clone());
                Some(console_value(&value))
            };
            ConsoleResponse {
                protocol: CONSOLE_PROTOCOL,
                capabilities: CONSOLE_CAPABILITIES,
                id,
                status: "ok",
                output,
                value: console_value,
                error: None,
                duration_ms,
                environment: console_environment(interpreter),
            }
        }
        Err(error) => ConsoleResponse {
            protocol: CONSOLE_PROTOCOL,
            capabilities: CONSOLE_CAPABILITIES,
            id,
            status: "error",
            output,
            value: None,
            error: Some(error),
            duration_ms,
            environment: console_environment(interpreter),
        },
    }
}

fn console_environment(interpreter: &Interpreter) -> ConsoleEnvironment {
    let mut variables = interpreter
        .env()
        .list_global_vars()
        .into_iter()
        .filter(|(name, value)| {
            *name != "_"
                && !name.starts_with("__const_")
                && !matches!(value, Value::NativeFunction { .. })
        })
        .map(|(name, value)| ConsoleVariable {
            name: name.to_string(),
            type_name: value.type_of().to_string(),
            preview: value_preview(value),
            size_bytes: estimate_value_bytes(value),
            members: value_members(value),
        })
        .collect::<Vec<_>>();
    variables.sort_by(|left, right| left.name.cmp(&right.name));
    ConsoleEnvironment {
        total_bytes: variables.iter().map(|variable| variable.size_bytes).sum(),
        variables,
    }
}

fn value_members(value: &Value) -> Vec<String> {
    let mut members = match value {
        Value::Record(fields) | Value::Map(fields) => fields.keys().cloned().collect(),
        Value::Table(table) => table.columns.clone(),
        Value::Gene(_) => vec![
            "symbol",
            "gene_id",
            "chrom",
            "start",
            "end",
            "strand",
            "biotype",
            "description",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        Value::Variant(_) => vec![
            "chrom",
            "pos",
            "id",
            "ref_allele",
            "alt_allele",
            "quality",
            "filter",
            "info",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        Value::Genome(_) => vec!["name", "species", "assembly", "chromosomes"]
            .into_iter()
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    members.sort();
    members
}

fn console_value(value: &Value) -> ConsoleValue {
    const MAX_ROWS: usize = 200;
    const MAX_SEQUENCE: usize = 100_000;
    match value {
        Value::Table(table) => ConsoleValue {
            kind: "table",
            type_name: value.type_of().to_string(),
            text: value.to_string(),
            columns: table.columns.clone(),
            rows: table
                .rows
                .iter()
                .take(MAX_ROWS)
                .map(|row| row.iter().map(ToString::to_string).collect())
                .collect(),
            sequence: None,
            truncated: table.rows.len() > MAX_ROWS,
        },
        Value::DNA(sequence) | Value::RNA(sequence) | Value::Protein(sequence) => ConsoleValue {
            kind: "sequence",
            type_name: value.type_of().to_string(),
            text: value_preview(value),
            columns: Vec::new(),
            rows: Vec::new(),
            sequence: Some(sequence.data.chars().take(MAX_SEQUENCE).collect()),
            truncated: sequence.data.chars().count() > MAX_SEQUENCE,
        },
        _ => ConsoleValue {
            kind: "text",
            type_name: value.type_of().to_string(),
            text: value.to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
            sequence: None,
            truncated: false,
        },
    }
}

fn estimate_value_bytes(value: &Value) -> usize {
    let base = std::mem::size_of::<Value>();
    match value {
        Value::Str(value) => base + value.len(),
        Value::List(values) => base + values.iter().map(estimate_value_bytes).sum::<usize>(),
        Value::Map(values) | Value::Record(values) => {
            base + values
                .iter()
                .map(|(key, value)| key.len() + estimate_value_bytes(value))
                .sum::<usize>()
        }
        Value::Table(table) => {
            base + table.columns.iter().map(String::len).sum::<usize>()
                + table
                    .rows
                    .iter()
                    .flatten()
                    .map(estimate_value_bytes)
                    .sum::<usize>()
        }
        Value::DNA(sequence) | Value::RNA(sequence) | Value::Protein(sequence) => {
            base + sequence.data.len()
        }
        Value::Matrix(matrix) => base + matrix.data.len() * std::mem::size_of::<f64>(),
        Value::Set(values) | Value::Tuple(values) => {
            base + values.iter().map(estimate_value_bytes).sum::<usize>()
        }
        Value::Quality(values) => base + values.len(),
        _ => base,
    }
}

impl Repl {
    pub fn new() -> Self {
        Self {
            interpreter: Interpreter::new(),
            api_cache: ApiCache::new(),
        }
    }

    pub fn run(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // CompletionType::List makes Tab print the candidates as a selectable
        // menu instead of silently cycling through them one at a time, so an
        // ambiguous prefix shows what the options actually are.
        let config = Config::builder()
            .bracketed_paste(true)
            .completion_type(rustyline::CompletionType::List)
            .completion_prompt_limit(60)
            .build();
        let mut rl = Editor::with_config(config)?;
        // Bind Esc to clear the current input line
        use rustyline::{Cmd, EventHandler, KeyCode, KeyEvent, Modifiers};
        rl.bind_sequence(
            KeyEvent(KeyCode::Esc, Modifiers::NONE),
            EventHandler::Simple(Cmd::Kill(rustyline::Movement::WholeBuffer)),
        );
        rl.set_helper(Some(BioHelper::new()));

        let history_path = history_path_for(std::io::stdin().is_terminal());
        if let Some(ref path) = history_path {
            let _ = rl.load_history(path);
        }

        // Initialize completion list from builtins
        if let Some(helper) = rl.helper_mut() {
            helper.refresh_from(&self.interpreter);
        }

        print_banner();

        // `println(plot(...))` is output rather than a trailing value, so route
        // it through the same policy as a bare plot expression. Ordinary text
        // passes through byte-for-byte.
        set_output_sink(Some(std::sync::Arc::new(write_cli_output)));

        // Clean up stale temp files from previous crashed sessions
        bl_runtime::tempfiles::cleanup_stale();

        let mut session_inputs: Vec<String> = Vec::new();
        let mut pending_line: Option<String> = None;
        // Track the last `let` binding name so |> can reference it
        // when `_` is not set (let statements produce Nil, not a value)
        let mut last_let_var: Option<String> = None;

        let mut quit_guard = QuitGuard::default();

        // Ctrl+C while a statement is running stops the statement and keeps
        // the session. At the prompt the line editor reads the key itself, so
        // this handler only ever fires during a run. A script piped in on
        // stdin is not a session to keep: there Ctrl+C ends the process as
        // usual.
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        if std::io::stdin().is_terminal() {
            bl_runtime::interrupt::set_interrupt_flag(Some(stop.clone()));
            let handler_flag = stop.clone();
            let _ = ctrlc::set_handler(move || {
                if request_stop(&handler_flag) {
                    // A second press means the first was not seen: one
                    // long-running builtin does not check for it.
                    bl_runtime::tempfiles::cleanup_all();
                    std::process::exit(130);
                }
            });
        }

        loop {
            stop.store(false, Ordering::Relaxed);
            let readline = if let Some(pl) = pending_line.take() {
                Ok(pl)
            } else {
                rl.readline(PROMPT)
            };
            match readline {
                Ok(line) => {
                    quit_guard.reset();
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }

                    // Add single-line commands to history immediately;
                    // multi-line inputs are added after continuation is gathered.
                    if line.starts_with(':') || line.starts_with('?') {
                        let _ = rl.add_history_entry(&line);
                    }

                    // ?function — quick help lookup
                    if trimmed.starts_with('?') {
                        let name = trimmed.strip_prefix('?').unwrap_or("").trim();
                        if !name.is_empty() {
                            cmd_fn_help(name);
                        } else {
                            println!("{DIM}Usage: ?function_name — show function signature{RESET}");
                        }
                        continue;
                    }

                    // REPL commands
                    if trimmed.starts_with(':') {
                        let parts: Vec<&str> = trimmed.splitn(2, ' ').collect();
                        let cmd = parts[0];
                        let arg = parts.get(1).map(|s| s.trim()).unwrap_or("");

                        match cmd {
                            ":quit" | ":q" | ":exit" => break,
                            ":help" | ":h" => {
                                if arg.is_empty() {
                                    self.cmd_help();
                                } else {
                                    cmd_fn_help_extended(arg);
                                }
                            }
                            ":paste" => {
                                // Take lines verbatim until a lone "." and run
                                // the block as one unit.
                                //
                                // The bracket-counting continuation above is a
                                // heuristic, and heuristics on pasted code have
                                // to guess: a comment mentioning an unmatched
                                // brace, a terminal that does not support
                                // bracketed paste, a block whose first line
                                // errors and whose remaining lines should then
                                // not run. Here the reader says where the block
                                // ends, so there is nothing to infer.
                                println!(
                                    "  {}",
                                    "Paste your code, then a single '.' on its own line to run it (Ctrl-C cancels)."
                                );
                                let mut block = String::new();
                                loop {
                                    match rl.readline("  | ") {
                                        Ok(l) => {
                                            if l.trim() == "." {
                                                break;
                                            }
                                            block.push_str(&l);
                                            block.push('\n');
                                        }
                                        // Ctrl-C or Ctrl-D abandons the block
                                        // rather than running a partial paste.
                                        Err(_) => {
                                            block.clear();
                                            println!("  (paste cancelled)");
                                            break;
                                        }
                                    }
                                }
                                let block = block.trim_end().to_string();
                                if !block.is_empty() {
                                    let _ = rl.add_history_entry(block.as_str());
                                    self.eval_and_print(&block);
                                    if let Some(helper) = rl.helper_mut() {
                                        helper.refresh_from(&self.interpreter);
                                    }
                                }
                            }
                            ":env" => self.cmd_env(),
                            ":builtins" | ":fns" => cmd_builtins(arg),
                            ":reset" => {
                                self.cmd_reset();
                                if let Some(helper) = rl.helper_mut() {
                                    helper.refresh_from(&self.interpreter);
                                }
                            }
                            ":workspace" => {
                                self.cmd_workspace_save(arg);
                            }
                            ":restore" => {
                                self.cmd_workspace_load(arg);
                                if let Some(helper) = rl.helper_mut() {
                                    helper.refresh_from(&self.interpreter);
                                }
                            }
                            ":load" => {
                                if arg.is_empty() {
                                    eprintln!("{RED}Usage: :load <file.bl>{RESET}");
                                } else {
                                    self.cmd_load(arg);
                                    if let Some(helper) = rl.helper_mut() {
                                        helper.refresh_from(&self.interpreter);
                                    }
                                }
                            }
                            ":save" => {
                                if arg.is_empty() {
                                    eprintln!("{RED}Usage: :save <file>{RESET}");
                                } else {
                                    self.cmd_save(arg, &session_inputs);
                                }
                            }
                            ":export" => {
                                if arg.is_empty() {
                                    eprintln!("{RED}Usage: :export <variable> <file.json|csv|tsv|txt>{RESET}");
                                } else {
                                    self.cmd_export(arg);
                                }
                            }
                            ":time" => {
                                if arg.is_empty() {
                                    eprintln!("{RED}Usage: :time <expression>{RESET}");
                                } else {
                                    self.cmd_time(arg);
                                }
                            }
                            ":type" => {
                                if arg.is_empty() {
                                    eprintln!("{RED}Usage: :type <expression>{RESET}");
                                } else {
                                    self.cmd_type(arg);
                                }
                            }
                            ":plugins" => self.cmd_plugins(),
                            ":clear" | ":cls" => {
                                // CSI escape: clear screen + move cursor to top-left
                                print!("\x1b[2J\x1b[H");
                                use std::io::Write;
                                let _ = std::io::stdout().flush();
                            }
                            ":history" => {
                                cmd_history(arg, rl.history());
                            }
                            ":plot" => self.cmd_plot(arg),
                            ":profile" => {
                                if arg.is_empty() {
                                    eprintln!("{RED}Usage: :profile <expression>{RESET}");
                                } else {
                                    self.cmd_profile(arg);
                                }
                            }
                            _ => {
                                eprintln!(
                                    "{RED}Unknown command: {cmd}. Type :help for help.{RESET}"
                                );
                            }
                        }
                        continue;
                    }

                    // `quit`, `exit` and `help` typed without the colon mean
                    // what they say, unless the session has given the name
                    // a value of its own.
                    let bound = self.interpreter.env().get(bare_name(trimmed), None).ok();
                    match bare_command(trimmed, bound) {
                        Some(BareCommand::Quit) => break,
                        Some(BareCommand::Help) => {
                            let _ = rl.add_history_entry(&line);
                            self.cmd_help();
                            continue;
                        }
                        None => {}
                    }

                    // ── Build input (R-style: syntactic completeness) ──

                    // Leading pipe operator with no pending context → pipe from last result
                    let piped_from_last = trimmed.starts_with("|>") || trimmed.starts_with('~');
                    let input = if piped_from_last {
                        // Use `_` if defined, else fall back to the last `let` binding
                        let has_underscore = self
                            .interpreter
                            .env()
                            .get("_", None)
                            .map(|v| !matches!(v, Value::Nil))
                            .unwrap_or(false);
                        let Some(pipe_source) =
                            pipe_source(has_underscore, last_let_var.as_deref())
                        else {
                            eprintln!(
                                "{RED}Nothing to pipe from yet. A line that starts with |> continues from the previous result; run an expression first.{RESET}"
                            );
                            continue;
                        };
                        format!("{pipe_source}\n{line}")
                    } else {
                        line
                    };
                    let mut input = input;

                    // Gather continuation lines while input is incomplete
                    // (unclosed delimiters, trailing |>, trailing operators,
                    //  block keywords without { )
                    match gather_continuation(input, &mut |prompt| rl.readline(prompt)) {
                        Gathered::Complete {
                            input: gathered,
                            pending,
                        } => {
                            input = gathered;
                            pending_line = pending;
                        }
                        // Ctrl+C part-way through a statement throws the
                        // statement away; running half of it would only
                        // report a parse error for code the user gave up on.
                        Gathered::Cancelled => {
                            println!("{DIM}(statement discarded){RESET}");
                            continue;
                        }
                    }

                    // Add the user-typed input to history (without the pipe-source prefix)
                    let history_entry = if piped_from_last {
                        // Strip the "varname\n" prefix we added
                        if let Some(idx) = input.find('\n') {
                            input[idx + 1..].to_string()
                        } else {
                            input.clone()
                        }
                    } else {
                        input.clone()
                    };
                    let _ = rl.add_history_entry(&history_entry);
                    session_inputs.push(input.clone());

                    // Track let binding names for pipe-from-last fallback
                    if let Some(var) = extract_let_var(&input) {
                        last_let_var = Some(var);
                    }

                    // ── Auto-detection (Phase B/C) ──
                    let input = detect_and_rewrite(input, &|name| {
                        self.interpreter.env().get(name, None).is_ok()
                    });

                    self.eval_and_print(&input);
                    if let Some(helper) = rl.helper_mut() {
                        helper.refresh_from(&self.interpreter);
                    }
                }
                // Ctrl+C clears the line, as it does in a shell. On its own it
                // also says how to leave, and a second press in a row leaves.
                Err(ReadlineError::Interrupted) => match quit_guard.interrupt() {
                    InterruptAction::Hint => {
                        println!(
                            "{DIM}(To quit, press Ctrl+C again or Ctrl+D, or type :quit){RESET}"
                        );
                        continue;
                    }
                    InterruptAction::Quit => break,
                },
                Err(ReadlineError::Eof) => break,
                Err(err) => {
                    eprintln!("{RED}Error: {err}{RESET}");
                    break;
                }
            }
        }

        if let Some(ref path) = history_path {
            let _ = rl.save_history(path);
        }

        set_output_sink(None);
        bl_runtime::interrupt::set_interrupt_flag(None);

        // Clean up any temp files from disk-backed operations (kmer_count, etc.)
        bl_runtime::tempfiles::cleanup_all();

        Ok(())
    }

    fn eval_and_print(&mut self, input: &str) {
        let is_api_call = is_api_shorthand(input);
        let cache_key = if is_api_call {
            Some(self.api_cache.hash_key(input))
        } else {
            None
        };

        let tokens = match Lexer::new(input).tokenize() {
            Ok(tokens) => tokens,
            Err(e) => {
                eprintln!("{RED}{}{RESET}", e.format_with_source(input));
                return;
            }
        };

        let program = match Parser::new(tokens).parse() {
            Ok(r) => {
                if r.has_errors() {
                    for e in &r.errors {
                        eprintln!("{RED}{}{RESET}", e.format_with_source(input));
                    }
                    return;
                }
                r.program
            }
            Err(e) => {
                eprintln!("{RED}{}{RESET}", e.format_with_source(input));
                return;
            }
        };

        match self.interpreter.run(&program) {
            Ok(value) => {
                flush_trailing_newline();
                if !matches!(value, Value::Nil) {
                    // Cache API results
                    if let Some(ref key) = cache_key {
                        self.api_cache.store(key, &value);
                    }
                    // Store last result as `_` for pipe continuation
                    self.interpreter
                        .env_mut()
                        .define("_".to_string(), value.clone());
                    print_cli_value(&value);
                }
            }
            Err(e) => {
                flush_trailing_newline();
                // Offline fallback: try cache (ignoring TTL)
                if let Some(ref key) = cache_key {
                    if let Some((val, date)) = self.api_cache.load_any(key) {
                        eprintln!("{YELLOW}(offline: using cached result from {date}){RESET}");
                        self.interpreter
                            .env_mut()
                            .define("_".to_string(), val.clone());
                        print_cli_value(&val);
                        return;
                    }
                }
                eprintln!("{RED}{}{RESET}", e.format_with_source(input));
            }
        }
    }

    // ── Command handlers ─────────────────────────────────────────

    fn cmd_help(&self) {
        println!("{BOLD}Commands:{RESET}");
        println!("  {CYAN}:help{RESET}  :h [fn]       Show this help, or details for a function");
        println!("  {CYAN}:quit{RESET}  :q            Exit the REPL (or Ctrl+D, or Ctrl+C twice)");
        println!("  Ctrl+C                Clear the line, or stop a statement that is running");
        println!("  {CYAN}:env{RESET}                 Show user-defined variables");
        println!("  {CYAN}:type{RESET}  <expr>        Show the type of an expression");
        println!("  {CYAN}:builtins{RESET} [category]  List built-in functions (:fns alias)");
        println!("  {CYAN}:load{RESET}  <file>        Load and execute a .bl script");
        println!(
            "  {CYAN}:workspace{RESET} [file]     Save variable VALUES (default ~/.biolang/workspace.json.gz)"
        );
        println!("  {CYAN}:restore{RESET} [file]      Restore variable values saved by :workspace");
        println!(
            "  {CYAN}:save{RESET}  <file>        Export last result (.csv/.tsv/.fasta/.json/.bl)"
        );
        println!(
            "  {CYAN}:export{RESET} <name> <file> Stream a named variable (.csv/.tsv/.json/.txt)"
        );
        println!("  {CYAN}:time{RESET}  <expr>        Evaluate and show elapsed time");
        println!(
            "  {CYAN}:plot{RESET}  [mode|bins]   Plot display: auto, image, unicode, ascii, file, open, raw, none"
        );
        println!("  {CYAN}:reset{RESET}               Clear all user-defined state");
        println!("  {CYAN}:plugins{RESET}             List installed plugins");
        println!("  {CYAN}:profile{RESET} <expr>       Profile function calls in expression");
        println!("  {CYAN}:clear{RESET}  :cls          Clear the screen");
        println!("  {CYAN}:history{RESET} [n|text]     Show last n commands or fuzzy search");
        println!("  {CYAN}?{RESET}name                Show function signature (e.g. ?mean)");
        println!();
        println!("{BOLD}Auto-detection:{RESET}");
        println!(
            "  Paste raw DNA ({CYAN}ATCGATCG{RESET})  → auto-wraps as {CYAN}dna\"...\"{RESET}"
        );
        println!("  Paste FASTA ({CYAN}>header{RESET})     → parses into record");
        println!("  Type {CYAN}P53_HUMAN{RESET}            → calls {CYAN}uniprot_entry(){RESET}");
        println!("  Type {CYAN}6LU7{RESET}                 → calls {CYAN}pdb_entry(){RESET}");
        println!("  Type {CYAN}ncbi \"BRCA1\"{RESET}         → calls {CYAN}ncbi_gene(){RESET}");
        println!();
        println!("{BOLD}Syntax:{RESET}");
        println!("  {CYAN}let{RESET} x = 42           Bind a variable");
        println!("  {CYAN}fn{RESET} f(x) {{ x * 2 }}    Define a function");
        println!("  x {CYAN}|>{RESET} f()              Pipe (passes x as first arg)");
        println!("  {CYAN}|>{RESET} f()                  Pipe from last result ({CYAN}_{RESET})");
        println!("  {CYAN}import{RESET} \"mod\" as m     Load a .bl module");
        println!();
        println!("{BOLD}Quick start:{RESET}");
        println!("  [1, 2, 3] |> mean()          {DIM}# → 2.0{RESET}");
        println!("  |> to_string()               {DIM}# pipe from last result{RESET}");
        println!("  dna\"ATCG\" |> reverse_complement()  {DIM}# → CGAT{RESET}");
        println!("  :builtins stats              {DIM}# list stats functions{RESET}");
    }

    fn cmd_plot(&mut self, arg: &str) {
        if arg.is_empty() {
            match self.interpreter.env().get("_", None) {
                Ok(Value::Str(svg)) if is_svg_document(svg) => print_cli_value(
                    self.interpreter
                        .env()
                        .get("_", None)
                        .expect("last value was just read"),
                ),
                Ok(Value::List(_) | Value::Quality(_)) => self.eval_and_print("_ |> hist()"),
                Ok(value) => eprintln!(
                    "{YELLOW}:plot can redraw an SVG or histogram a List/Quality; `_` is {}.{RESET}",
                    value.type_of()
                ),
                Err(_) => eprintln!(
                    "{YELLOW}No previous value to plot. Evaluate a plot or numeric list first.{RESET}"
                ),
            }
            return;
        }
        if let Ok(bins) = arg.parse::<usize>() {
            self.eval_and_print(&format!("_ |> hist({bins})"));
            return;
        }
        if arg.eq_ignore_ascii_case("status") {
            println!(
                "{DIM}Plot display: {}; directory: {}{RESET}",
                PlotDisplayMode::current().name(),
                std::env::var(PLOT_DIR_ENV).unwrap_or_else(|_| "biolang-plots".to_string())
            );
            return;
        }
        let Some(mode) = PlotDisplayMode::from_name(arg) else {
            eprintln!(
                "{RED}Usage: :plot [auto|image|kitty|iterm|sixel|blocks|unicode|ascii|file|open|raw|none|status|BINS]{RESET}"
            );
            return;
        };
        mode.make_current();
        println!("{DIM}Plot display set to {}.{RESET}", mode.name());

        // Redraw the last plot immediately. `:plot 20` keeps the older
        // histogram-of-last-result behaviour for lists and numeric values.
        if mode != PlotDisplayMode::None {
            if let Ok(value) = self.interpreter.env().get("_", None) {
                if matches!(value, Value::Str(svg) if is_svg_document(svg)) {
                    print_cli_value(value);
                }
            }
        }
    }

    /// :save with format-aware export
    fn cmd_save(&mut self, path: &str, session_inputs: &[String]) {
        let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
        match ext.as_str() {
            "bl" => {
                // Save session inputs
                if session_inputs.is_empty() {
                    eprintln!("{DIM}No inputs to save.{RESET}");
                    return;
                }
                let content = session_inputs.join("\n");
                match std::fs::write(path, content) {
                    Ok(()) => println!(
                        "{DIM}Saved {} inputs to '{path}'.{RESET}",
                        session_inputs.len()
                    ),
                    Err(e) => eprintln!("{RED}Cannot write '{path}': {e}{RESET}"),
                }
            }
            "csv" | "tsv" | "json" | "txt" | "fasta" | "fa" if !self.has_last_result() => {
                eprintln!(
                    "{RED}Nothing to save yet. :save writes the last result; run an expression first, or use :export <name> <file> for a variable.{RESET}"
                );
            }
            "csv" | "tsv" | "json" | "txt" => self.export_named_value("_", path),
            "fasta" | "fa" => {
                let expr = format!("_ |> write_fasta(\"{path}\")");
                self.eval_and_print(&expr);
            }
            _ => {
                // Default: save session inputs
                if session_inputs.is_empty() {
                    eprintln!("{DIM}No inputs to save.{RESET}");
                    return;
                }
                let content = session_inputs.join("\n");
                match std::fs::write(path, content) {
                    Ok(()) => println!(
                        "{DIM}Saved {} inputs to '{path}'.{RESET}",
                        session_inputs.len()
                    ),
                    Err(e) => eprintln!("{RED}Cannot write '{path}': {e}{RESET}"),
                }
            }
        }
    }

    /// Whether an expression has produced a value this session (`_`).
    fn has_last_result(&self) -> bool {
        self.interpreter
            .env()
            .get("_", None)
            .map(|value| !matches!(value, Value::Nil))
            .unwrap_or(false)
    }

    fn cmd_export(&self, arguments: &str) {
        let mut parts = arguments.trim().splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").trim();
        let path = parts.next().unwrap_or("").trim();
        if name.is_empty() || path.is_empty() {
            eprintln!("{RED}Usage: :export <variable> <file.json|csv|tsv|txt>{RESET}");
            return;
        }
        let path = path
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| {
                path.strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
            })
            .unwrap_or(path);
        self.export_named_value(name, path);
    }

    fn export_named_value(&self, name: &str, path: &str) {
        let destination = std::path::Path::new(path);
        let format = match bl_runtime::value_export::ValueExportFormat::from_path(destination) {
            Ok(format) => format,
            Err(error) => {
                eprintln!("{RED}{error}. Use .json, .csv, .tsv, or .txt.{RESET}");
                return;
            }
        };
        let value = match self.interpreter.env().get(name, None) {
            Ok(value) if !matches!(value, Value::Nil) => value,
            Ok(_) => {
                eprintln!("{DIM}'{name}' is nil; there is no value to export.{RESET}");
                return;
            }
            Err(error) => {
                eprintln!("{RED}{}{RESET}", error.message);
                return;
            }
        };
        match bl_runtime::value_export::export_value_to_path(value, destination, format) {
            Ok(summary) => println!(
                "{DIM}Streamed '{name}' to '{}' ({} bytes).{RESET}",
                destination.display(),
                summary.bytes
            ),
            Err(error) => eprintln!("{RED}Cannot export '{name}': {error}{RESET}"),
        }
    }

    fn human_bytes(n: u64) -> String {
        const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
        let mut v = n as f64;
        let mut u = 0;
        while v >= 1024.0 && u < UNITS.len() - 1 {
            v /= 1024.0;
            u += 1;
        }
        if u == 0 {
            format!("{n} B")
        } else {
            format!("{v:.1} {}", UNITS[u])
        }
    }

    /// Default workspace location — the values counterpart to the history file.
    fn default_workspace_path() -> String {
        match dirs_history_path() {
            Some(h) => h.replace("/history", "/workspace.json.gz"),
            None => "workspace.json.gz".to_string(),
        }
    }

    /// `:workspace [file]` — save variable VALUES (not the commands that made
    /// them; that is what `:save` does).
    fn cmd_workspace_save(&mut self, arg: &str) {
        let path = if arg.is_empty() {
            Self::default_workspace_path()
        } else {
            arg.to_string()
        };
        let vars: Vec<(&str, &Value)> = self
            .interpreter
            .env()
            .list_global_vars()
            .into_iter()
            .filter(|(k, v)| *k != "_" && !matches!(v, Value::NativeFunction { .. }))
            .collect();

        if vars.is_empty() {
            eprintln!("{DIM}No user-defined variables to save.{RESET}");
            return;
        }

        match bl_runtime::workspace::save(&path, vars) {
            Ok(report) => {
                println!(
                    "{GREEN}Saved {} variable(s){RESET} to {CYAN}{path}{RESET} ({})",
                    report.saved.len(),
                    Self::human_bytes(report.bytes)
                );
                if !report.skipped.is_empty() {
                    let names: Vec<String> = report
                        .skipped
                        .iter()
                        .map(|(n, t)| format!("{n} ({t})"))
                        .collect();
                    println!(
                        "{DIM}Not saved — functions and handles cannot be serialized: {}{RESET}",
                        names.join(", ")
                    );
                    println!("{DIM}Re-run their definitions, or :load the script that defines them.{RESET}");
                }
            }
            Err(e) => eprintln!("{RED}{e}{RESET}"),
        }
    }

    /// `:restore [file]` — bring saved values back into the session.
    fn cmd_workspace_load(&mut self, arg: &str) {
        let path = if arg.is_empty() {
            Self::default_workspace_path()
        } else {
            arg.to_string()
        };
        match bl_runtime::workspace::load(&path) {
            Ok(vars) => {
                let n = vars.len();
                let mut replaced = Vec::new();
                for (name, value) in vars {
                    if self.interpreter.env().get(&name, None).is_ok() {
                        replaced.push(name.clone());
                    }
                    self.interpreter.env_mut().define(name, value);
                }
                println!("{GREEN}Restored {n} variable(s){RESET} from {CYAN}{path}{RESET}");
                if !replaced.is_empty() {
                    println!("{DIM}Overwrote existing: {}{RESET}", replaced.join(", "));
                }
            }
            Err(e) => eprintln!("{RED}{e}{RESET}"),
        }
    }

    fn cmd_env(&self) {
        let vars = self.interpreter.env().list_global_vars();
        let mut user_vars: Vec<(&str, &Value)> = vars
            .into_iter()
            .filter(|(k, v)| *k != "_" && !matches!(v, Value::NativeFunction { .. }))
            .collect();

        if user_vars.is_empty() {
            println!("{DIM}No user-defined variables.{RESET}");
            return;
        }

        user_vars.sort_by_key(|(name, _)| *name);

        println!("{BOLD}User-defined variables:{RESET}");
        for (name, val) in &user_vars {
            let type_str = format!("{}", val.type_of());
            let preview = value_preview(val);
            println!("  {CYAN}{name:<16}{RESET} {type_str:<12} {preview}");
        }
    }

    fn cmd_reset(&mut self) {
        self.interpreter.reset();
        println!("{DIM}Environment reset.{RESET}");
    }

    fn cmd_load(&mut self, path: &str) {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{RED}Cannot read '{path}': {e}{RESET}");
                return;
            }
        };

        let tokens = match Lexer::new(&content).tokenize() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{RED}{}{RESET}", e.format_with_source(&content));
                return;
            }
        };

        let program = match Parser::new(tokens).parse() {
            Ok(r) => {
                if r.has_errors() {
                    for e in &r.errors {
                        eprintln!("{RED}{}{RESET}", e.format_with_source(&content));
                    }
                    return;
                }
                r.program
            }
            Err(e) => {
                eprintln!("{RED}{}{RESET}", e.format_with_source(&content));
                return;
            }
        };

        // Set current_file so imports in the loaded file resolve relative to it
        let prev_file = self.interpreter.current_file().cloned();
        let file_path = std::path::PathBuf::from(path);
        if let Ok(canonical) = std::fs::canonicalize(&file_path) {
            self.interpreter.set_current_file(Some(canonical));
        } else {
            self.interpreter.set_current_file(Some(file_path));
        }

        match self.interpreter.run(&program) {
            Ok(_) => println!("{DIM}Loaded '{path}'.{RESET}"),
            Err(e) => eprintln!("{RED}{}{RESET}", e.format_with_source(&content)),
        }

        self.interpreter.set_current_file(prev_file);
    }

    fn cmd_time(&mut self, expr: &str) {
        let tokens = match Lexer::new(expr).tokenize() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{RED}{e}{RESET}");
                return;
            }
        };

        let program = match Parser::new(tokens).parse() {
            Ok(r) => {
                if r.has_errors() {
                    for e in &r.errors {
                        eprintln!("{RED}{e}{RESET}");
                    }
                    return;
                }
                r.program
            }
            Err(e) => {
                eprintln!("{RED}{e}{RESET}");
                return;
            }
        };

        let start = Instant::now();
        match self.interpreter.run(&program) {
            Ok(value) => {
                let elapsed = start.elapsed();
                if !matches!(value, Value::Nil) {
                    print_cli_value(&value);
                }
                println!("{DIM}(elapsed: {elapsed:.3?}){RESET}");
            }
            Err(e) => {
                eprintln!("{RED}{}{RESET}", e.format_with_source(expr));
            }
        }
    }

    fn cmd_plugins(&self) {
        let plugins = bl_runtime::plugins::list_installed_plugins();
        if plugins.is_empty() {
            println!("{DIM}No plugins installed.{RESET}");
            println!("{DIM}Use 'bl add <name> --path <dir>' to install a plugin.{RESET}");
            return;
        }
        println!("{BOLD}Installed plugins:{RESET}");
        for p in &plugins {
            println!(
                "  {CYAN}{:<20}{RESET} v{:<8} {DIM}({}){RESET}  {}",
                p.name, p.version, p.kind, p.description
            );
        }
    }

    fn cmd_type(&mut self, expr: &str) {
        let tokens = match Lexer::new(expr).tokenize() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{RED}{e}{RESET}");
                return;
            }
        };

        let program = match Parser::new(tokens).parse() {
            Ok(r) => {
                if r.has_errors() {
                    for e in &r.errors {
                        eprintln!("{RED}{e}{RESET}");
                    }
                    return;
                }
                r.program
            }
            Err(e) => {
                eprintln!("{RED}{e}{RESET}");
                return;
            }
        };

        // Evaluate in a cloned env to avoid side effects
        let mut temp = Interpreter::with_env(self.interpreter.env().clone());
        match temp.run(&program) {
            Ok(val) => println!("{CYAN}{}{RESET}", val.type_of()),
            Err(e) => eprintln!("{RED}{e}{RESET}"),
        }
    }

    fn cmd_profile(&mut self, expr: &str) {
        let tokens = match Lexer::new(expr).tokenize() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{RED}{e}{RESET}");
                return;
            }
        };

        let program = match Parser::new(tokens).parse() {
            Ok(r) => {
                if r.has_errors() {
                    for e in &r.errors {
                        eprintln!("{RED}{e}{RESET}");
                    }
                    return;
                }
                r.program
            }
            Err(e) => {
                eprintln!("{RED}{e}{RESET}");
                return;
            }
        };

        // Enable profiling
        self.interpreter.profiling = Some(HashMap::new());

        let start = Instant::now();
        let result = self.interpreter.run(&program);
        let elapsed = start.elapsed();

        // Grab and disable profiling
        let profile_data = self.interpreter.profiling.take().unwrap_or_default();

        match result {
            Ok(value) => {
                if !matches!(value, Value::Nil) {
                    print_cli_value(&value);
                }
            }
            Err(e) => {
                eprintln!("{RED}{}{RESET}", e.format_with_source(expr));
            }
        }

        // Print profiling results
        println!();
        println!("{BOLD}Profile ({elapsed:.3?} total):{RESET}");

        if profile_data.is_empty() {
            println!("{DIM}  No function calls recorded.{RESET}");
            return;
        }

        // Sort by total time descending
        let mut entries: Vec<(&String, &(u64, u128))> = profile_data.iter().collect();
        entries.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));

        println!(
            "  {BOLD}{:<30} {:>8} {:>12} {:>12}{RESET}",
            "Function", "Calls", "Total", "Avg"
        );
        println!("  {}", "-".repeat(66));

        for (name, (calls, total_ns)) in &entries {
            let total_us = *total_ns as f64 / 1000.0;
            let avg_us = if *calls > 0 {
                total_us / *calls as f64
            } else {
                0.0
            };
            let total_str = if total_us >= 1_000_000.0 {
                format!("{:.2}s", total_us / 1_000_000.0)
            } else if total_us >= 1_000.0 {
                format!("{:.2}ms", total_us / 1_000.0)
            } else {
                format!("{:.1}us", total_us)
            };
            let avg_str = if avg_us >= 1_000.0 {
                format!("{:.2}ms", avg_us / 1_000.0)
            } else {
                format!("{:.1}us", avg_us)
            };
            println!(
                "  {CYAN}{:<30}{RESET} {:>8} {:>12} {:>12}",
                name, calls, total_str, avg_str
            );
        }
    }
}

impl Default for Repl {
    fn default() -> Self {
        Self::new()
    }
}

// ── Helpers ──────────────────────────────────────────────────────

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinArityMetadata {
    pub kind: &'static str,
    pub minimum: usize,
    pub maximum: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinMetadata {
    pub name: String,
    pub signature: String,
    pub category: String,
    pub summary: String,
    pub parameters: Vec<String>,
    pub return_type: Option<String>,
    pub example: Option<String>,
    pub arity: BuiltinArityMetadata,
    pub metadata_quality: &'static str,
    /// For an alias, the name the docs teach. The alias still works; help and
    /// completions point to the canonical name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias_of: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BioLangMetadata {
    pub schema_version: u32,
    pub language: &'static str,
    pub language_version: &'static str,
    pub builtins: Vec<BuiltinMetadata>,
}

fn metadata_arity(arity: &bl_core::value::Arity) -> BuiltinArityMetadata {
    match arity {
        bl_core::value::Arity::Exact(count) => BuiltinArityMetadata {
            kind: "exact",
            minimum: *count,
            maximum: Some(*count),
        },
        bl_core::value::Arity::AtLeast(minimum) => BuiltinArityMetadata {
            kind: "atLeast",
            minimum: *minimum,
            maximum: None,
        },
        bl_core::value::Arity::Range(minimum, maximum) => BuiltinArityMetadata {
            kind: "range",
            minimum: *minimum,
            maximum: Some(*maximum),
        },
    }
}

fn fallback_signature(name: &str, arity: &BuiltinArityMetadata) -> String {
    let parameters = match (arity.minimum, arity.maximum) {
        (0, Some(0)) => String::new(),
        (minimum, Some(maximum)) if minimum == maximum => (1..=minimum)
            .map(|index| format!("arg{index}"))
            .collect::<Vec<_>>()
            .join(", "),
        (minimum, Some(maximum)) => {
            let mut values = (1..=minimum)
                .map(|index| format!("arg{index}"))
                .collect::<Vec<_>>();
            values.extend((minimum + 1..=maximum).map(|index| format!("arg{index}?")));
            values.join(", ")
        }
        (minimum, None) => {
            let mut values = (1..=minimum)
                .map(|index| format!("arg{index}"))
                .collect::<Vec<_>>();
            values.push("...".into());
            values.join(", ")
        }
    };
    format!("{name}({parameters})")
}

/// The parameters between a signature's outer parentheses, split at
/// top-level commas so an options record such as `{sep, header}?` stays one
/// parameter, and the return type after the arrow that follows them.
fn signature_parts(signature: &str) -> (Vec<String>, Option<String>) {
    let mut parameters = Vec::new();
    let mut rest = signature;
    if let Some(open) = signature.find('(') {
        let mut depth = 0usize;
        let mut quote = None;
        let mut current = String::new();
        let mut close = None;
        for (index, character) in signature[open + 1..].char_indices() {
            if let Some(q) = quote {
                current.push(character);
                if character == q {
                    quote = None;
                }
                continue;
            }
            match character {
                '"' | '\'' => {
                    quote = Some(character);
                    current.push(character);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    current.push(character);
                }
                ')' if depth == 0 => {
                    close = Some(open + 1 + index);
                    break;
                }
                ')' | ']' | '}' => {
                    depth = depth.saturating_sub(1);
                    current.push(character);
                }
                ',' if depth == 0 => {
                    parameters.push(current.trim().to_string());
                    current.clear();
                }
                _ => current.push(character),
            }
        }
        if !current.trim().is_empty() {
            parameters.push(current.trim().to_string());
        }
        if let Some(close) = close {
            rest = &signature[close + 1..];
        }
    }
    let arrow = match (rest.find("->"), rest.find('→')) {
        (Some(ascii), Some(unicode)) if ascii < unicode => Some((ascii, 2)),
        (_, Some(unicode)) => Some((unicode, '→'.len_utf8())),
        (Some(ascii), None) => Some((ascii, 2)),
        (None, None) => None,
    };
    let return_type = arrow
        .map(|(at, width)| rest[at + width..].trim().to_string())
        .filter(|value| !value.is_empty());
    (parameters, return_type)
}

/// Versioned metadata used by the CLI, LSP, Desktop, and documentation tooling.
pub fn biolang_metadata() -> BioLangMetadata {
    let arities = bl_runtime::builtins::all_builtin_arities()
        .into_iter()
        .collect::<HashMap<_, _>>();
    let catalog = BUILTIN_CATALOG
        .iter()
        .map(|(name, signature, category)| (*name, (*signature, *category)))
        .collect::<HashMap<_, _>>();
    let examples = BUILTIN_EXAMPLES
        .iter()
        .map(|(name, example, return_type)| (*name, (*example, *return_type)))
        .collect::<HashMap<_, _>>();
    let summaries = BUILTIN_SUMMARIES.iter().copied().collect::<HashMap<_, _>>();

    let mut builtins = all_builtin_names()
        .into_iter()
        .map(|name| {
            let runtime_arity = arities
                .get(name)
                .cloned()
                .unwrap_or(bl_core::value::Arity::AtLeast(0));
            let arity = metadata_arity(&runtime_arity);
            let catalog_entry = catalog.get(name);
            let signature = catalog_entry
                .map(|(signature, _)| (*signature).to_string())
                .unwrap_or_else(|| fallback_signature(name, &arity));
            let (parameters, signature_return) = signature_parts(&signature);
            let example = examples.get(name);
            let category = catalog_entry
                .map(|(_, category)| (*category).to_string())
                .unwrap_or_else(|| "runtime".into());
            let return_type = example
                .map(|(_, return_type)| (*return_type).to_string())
                .or(signature_return);
            BuiltinMetadata {
                name: name.to_string(),
                signature,
                summary: summaries
                    .get(name)
                    .map(|summary| (*summary).to_string())
                    .or_else(|| catalog_entry.map(|_| format!("BioLang {category} builtin.")))
                    .unwrap_or_else(|| {
                        format!(
                            "Registered BioLang builtin accepting {} argument(s).",
                            arity.minimum
                        )
                    }),
                category,
                parameters,
                return_type,
                example: example.map(|(example, _)| (*example).to_string()),
                arity,
                metadata_quality: if catalog_entry.is_some() {
                    "curated"
                } else {
                    "runtime"
                },
                alias_of: None,
            }
        })
        .collect::<Vec<_>>();
    builtins.sort_by(|left, right| left.name.cmp(&right.name));

    // An alias is described by its canonical name's entry, so the two cannot
    // say different things.
    let canonical_entries = builtins
        .iter()
        .filter(|builtin| !bl_runtime::aliases::aliases_of(&builtin.name).is_empty())
        .map(|builtin| (builtin.name.clone(), builtin.clone()))
        .collect::<HashMap<_, _>>();
    for builtin in &mut builtins {
        let Some(canonical) = bl_runtime::aliases::canonical_name(&builtin.name) else {
            continue;
        };
        let Some(target) = canonical_entries.get(canonical) else {
            continue;
        };
        builtin.summary = format!("Alias of `{canonical}`. {}", target.summary);
        builtin.signature = target
            .signature
            .strip_prefix(canonical)
            .map(|rest| format!("{}{rest}", builtin.name))
            .unwrap_or_else(|| target.signature.clone());
        builtin.category = target.category.clone();
        builtin.parameters = target.parameters.clone();
        builtin.return_type = target.return_type.clone();
        builtin.metadata_quality = target.metadata_quality;
        builtin.alias_of = Some(canonical.to_string());
    }

    BioLangMetadata {
        schema_version: 1,
        language: "BioLang",
        language_version: VERSION,
        builtins,
    }
}

fn print_banner() {
    let builtin_count = all_builtin_names().len();
    let ncbi_status = if std::env::var("NCBI_API_KEY").is_ok() {
        "+"
    } else {
        "-"
    };
    let llm_status = if std::env::var("ANTHROPIC_API_KEY").is_ok()
        || std::env::var("OPENAI_API_KEY").is_ok()
        || std::env::var("OLLAMA_MODEL").is_ok()
    {
        "+"
    } else {
        "-"
    };
    let cache_info = cache_dir_path()
        .filter(|p| p.exists())
        .and_then(|p| dir_size(&p).ok())
        .map(|sz| format!("  Cache: {}", format_cache_size(sz)))
        .unwrap_or_default();

    println!(
        r#"
{BOLD}{CYAN}  ____  _       _
 | __ )(_) ___ | |    __ _ _ __   __ _
 |  _ \| |/ _ \| |   / _` | '_ \ / _` |
 | |_) | | (_) | |__| (_| | | | | (_| |
 |____/|_|\___/|_____\__,_|_| |_|\__, |
                                  |___/{RESET}
 {DIM}BioLang — pipe-first bioinformatics DSL{RESET}
 {DIM}v{VERSION}  •  {builtin_count} builtins  •  NCBI[{ncbi_status}] LLM[{llm_status}]{cache_info}{RESET}

 {BOLD}Commands:{RESET}  {CYAN}:help{RESET}  {CYAN}:builtins{RESET}  {CYAN}:quit{RESET}  {CYAN}?{RESET}name  {DIM}Tab for completion  •  Paste DNA/FASTA auto-detected{RESET}
"#
    );
}

fn cache_dir_path() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(|h| PathBuf::from(h).join(".biolang").join("cache"))
}

fn dir_size(path: &std::path::Path) -> std::io::Result<u64> {
    let mut total = 0u64;
    if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_file() {
                total += meta.len();
            }
        }
    }
    Ok(total)
}

fn format_cache_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1}MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0}KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes}B")
    }
}

// ── History search ───────────────────────────────────────────────

fn cmd_history(arg: &str, history: &dyn History) {
    let len = history.len();
    if arg.is_empty() || arg.parse::<usize>().is_ok() {
        // Numeric: show last N entries
        let n: usize = arg.parse().unwrap_or(20);
        let start = len.saturating_sub(n);
        for i in start..len {
            if let Ok(Some(result)) = history.get(i, SearchDirection::Forward) {
                println!("{DIM}{:>4}{RESET}  {}", i + 1, result.entry);
            }
        }
    } else {
        // Fuzzy search: case-insensitive substring match
        let query = arg.to_lowercase();
        let mut count = 0;
        for i in 0..len {
            if let Ok(Some(result)) = history.get(i, SearchDirection::Forward) {
                let entry = &result.entry;
                if let Some(pos) = entry.to_lowercase().find(&query) {
                    let before = &entry[..pos];
                    let matched = &entry[pos..pos + arg.len()];
                    let after = &entry[pos + arg.len()..];
                    println!(
                        "{DIM}{:>4}{RESET}  {before}{BOLD}{YELLOW}{matched}{RESET}{after}",
                        i + 1
                    );
                    count += 1;
                }
            }
        }
        if count == 0 {
            println!("{DIM}No history entries matching '{arg}'.{RESET}");
        }
    }
}

// ── Extended function help ──────────────────────────────────────

/// Curated examples for common builtins
/// One-line purposes for builtins whose category label is not enough on its own.
///
/// Catalogued builtins otherwise summarise as "BioLang <category> builtin.",
/// which is fine for `mean` and useless for `stats_cox_diagnostics`. These are
/// taken from packages/statistics/README.md, so the reference and the package
/// documentation say the same thing.
const BUILTIN_SUMMARIES: &[(&str, &str)] = &[
    // The functions a first script uses (the Core 30 on biolang.dev).
    ("read_fastq", "Read a FASTQ file into a table, one row per read, with columns id, description, seq, length and quality."),
    ("read_fasta", "Read a FASTA file, or FASTA text such as ncbi_sequence() gives, into a table, one row per record, with columns id, description, seq and length."),
    ("read_vcf", "Read a VCF file into a list of variants, each with chrom, pos, ref, alt, qual, info and the first sample's genotype."),
    ("read_bed", "Read a BED file into a table; columns include chrom, start and end."),
    ("read_csv", "Read a comma-separated file into a table, taking column names from the first row. Options: sep, header, skip: 2 to leave out the first two lines, comment: \"#\" to pass lines that start with it, and stream: true to read row by row instead of loading the file. Also reads http(s) URLs."),
    ("read_tsv", "Read a tab-separated file into a table, taking column names from the first row. It takes read_csv's options, such as {header: false} and {stream: true}."),
    ("write_csv", "Write a table to a comma-separated file. Options: sep, header."),
    ("write_tsv", "Write a table to a tab-separated file."),
    ("len", "Number of elements in a list, characters in a string, bases or residues in a sequence, or rows in a table."),
    ("gc_content", "Fraction of known bases that are G or C, from 0.0 to 1.0. S counts as GC and W as not; N, other ambiguity codes and gaps are left out. {ambiguous: \"count\"} divides by the full length instead. With a list of sequences, returns one fraction for each."),
    ("reverse_complement", "Reverse complement of a DNA or RNA sequence: the opposite strand, read in the same direction."),
    ("transcribe", "Transcribe DNA to RNA (T becomes U)."),
    ("translate", "Translate a DNA or RNA coding sequence to protein, three bases per amino acid. It stops at the first stop codon unless {to_stop: false}; {table: n} picks an NCBI genetic code (default 1, the standard code; 2 is vertebrate mitochondrial, 11 bacterial), and {cds: true} checks a whole coding sequence, as Biopython does: a start codon (read as M), whole codons, and one stop at the end."),
    ("kmer_count", "Count the canonical k-mers of length k in DNA or RNA, as a table of kmer and count: a k-mer and its reverse complement count together, under whichever sorts first, and U counts as T. Windows with N or another ambiguity code are skipped. Pass top_n to keep only the most frequent. k is 1 to 32."),
    ("find_motif", "Every position where a pattern occurs in a sequence, counted from 0."),
    ("mean_phred", "Mean Phred quality score of a quality string; with a list of them, one score for each."),
    ("map", "Apply a function to every element of a list, or every row of a table, and return the results as a list; over a stream, a stream that applies it as items are read."),
    ("filter", "Keep the elements of a list, or the rows of a table, for which the function returns true; over a stream, a stream of the items that pass."),
    ("reduce", "Fold a list, or the rows of a table, into one value. The function takes the running value and the next element; it starts from init, or from the first element when init is left out."),
    ("each", "Call a function on every element for its effect, such as printing or writing. Returns nil; use map to collect results."),
    ("sort_by", "A sorted copy of a list, or of a table's rows, ordered by a key function |x| key, or by a comparison |a, b| that returns a negative number, zero or a positive number."),
    ("head", "The first n elements of a list, or rows of a table; 5 when n is left out."),
    ("unique", "A copy of a list without repeated elements, keeping the first of each in order."),
    ("count", "Number of elements in a list, or rows in a table."),
    ("table", "Make a table from a list of records, or from a record of columns, or from a Matrix (its row names, when it has them, become a first column, name); a table comes back as it is. Columns keep the order they were written in."),
    ("mutate", "Add a column, or replace one, computed from each row: mutate(table, \"name\", |row| ...)."),
    ("summarize", "Reduce each group made by group_by to one row: the function gets the group's key and its rows and returns a record."),
    ("join", "Join the elements of a list into one string, with sep between them (none when sep is left out)."),
    ("mean", "Arithmetic mean of a list of numbers."),
    ("median", "Middle value of a list of numbers; the mean of the two middle values when the count is even."),
    ("stdev", "Sample standard deviation of a list of numbers (n - 1 in the denominator)."),
    ("idiv", "Divide two Ints to an Int, rounding toward zero: idiv(7, 2) is 3 and idiv(-7, 2) is -3. `/` always gives a Float (7 / 2 is 3.5); idiv is for a whole-number quotient, such as a middle index. With %, idiv(a, b) * b + a % b == a."),
    ("round", "Round to digits decimal places. With no digits, round to the nearest whole number and return an Int; halves round away from zero. The exact stored value decides: 2.675 is stored as 2.67499..., so round(2.675, 2) is 2.67."),
    ("println", "Print values separated by spaces, then a newline."),
    ("str", "The text form of any value, as println shows it."),
    ("type", "The name of a value's type as a string, such as \"Int\", \"Str\", \"DNA\" or \"Table\"."),
    ("plot", "Draw a table as a chart and return it as SVG text. Options: type (\"line\", \"scatter\"...), x and y columns, title, width, height; theme \"publication\" adds adaptive layout, theme \"dark\" suits a dark page, palette names the colours (okabe_ito, viridis or cividis, all safe for colour blindness), points of a scatter carry their name (`name_col`, or a column such as gene or id) and values when there are up to 1000 (`names` sets another number, true or false), and format \"spec\" or \"data\" returns a record instead."),
    ("histogram", "Histogram of a list of numbers, returned as SVG text: `bins` (default 20, placed as ggplot2 places them; `bin_rule: \"span\"` splits the range evenly) or `breaks` (a count, a rule such as \"sturges\", or a List of edges), `closed` \"left\" or \"right\", and `title`, `xlabel`, `ylabel`, `theme`."),
    ("scatter", "Scatter plot of two lists of numbers, x and y, returned as SVG text."),
    ("push", "A copy of a list with an item added at the end. The list itself is unchanged: write xs = push(xs, item)."),
    ("pop", "A copy of a list without its last element. The list itself is unchanged; use last(xs) to read the element."),
    ("sort", "A sorted copy of a list, smallest first, or ordered by a comparison |a, b| that returns a negative number, zero or a positive number."),
    ("reverse", "A copy of a list, the rows of a table or a string, in reverse order."),
    ("concat", "Lists joined end to end, or strings, tables or sequences of one kind, as many as are given. No input changes."),
    ("merge", "A record with the fields of both inputs; where both have a field, the second one's value wins. Neither input changes."),
    ("tap", "Call a function on a value for its effect, such as printing it partway through a pipeline, and pass the value on unchanged."),
    ("seq_len", "Length of a DNA, RNA or protein sequence. For lists, strings and tables, use len."),
    ("layered_plot", "Table-based ordered point, jitter, boxplot, violin, col, bar, line, text, histogram, density, abline, hline and vline layers, drawn as ggplot draws them. `{geom: \"line\"}` joins the rows of each colour group in order of x (geom_line; coloured by a number, each piece takes its first row's colour); `{geom: \"text\", label}` writes a column at each point, `repel: true` moves the labels clear of the points and of each other (geom_text_repel), `text_size` sets their size; `{geom: \"histogram\", bins, binwidth}` counts x in bins as stat_bin does, stacked by fill_by; `{geom: \"bar\"}` counts the rows of each category of x, stacked by fill_by or color_by (geom_bar); `{geom: \"density\", bandwidth}` draws a Gaussian kernel density estimate of x for each fill or colour group over the range of x, with R's bw.nrd0 bandwidth unless one is given (geom_density), filled when fill is set. Bool values read TRUE and FALSE. `x_levels` orders a categorical x. `{geom: \"col\", fill_by}` draws bars from zero, stacked within a category with the last legend group at the bottom (geom_col); `{geom: \"abline\", intercept, slope}` draws y = intercept + slope * x on the axes as drawn, so on log axes (geom_abline); `{geom: \"hline\", yintercept}` and `{geom: \"vline\", xintercept}` cross the panel at a value or a list of them (geom_hline, geom_vline) and, as bars, count in the axis range; line layers take color, linewidth and linetype (solid, dashed, dotted, dotdash, longdash, twodash). `flip: true` lays x up the left side and y along the bottom (coord_flip). Colour/fill/shape mappings are inherited by the layers; shared scales (x_scale and y_scale \"log10\" for a log axis; oob \"squish\" draws values beyond x_limits and y_limits at the edge; limits are kept exact unless `expand` is given, which widens them as ggplot does) with ggplot's breaks (the extended algorithm) and, with `minor_grid: true`, its minor grid lines; themes (grey, bw, dark, and base for R's base graphics: no grid, pretty() ticks, axes set apart, grey bars), font_family, title_align (left, center), legends (legend_title, a Str or a Record of a title for each mapped column; legend_title_align left or center) and facets (facet_by; facet_layout \"wrap\" with facet_columns, or \"rows\" and \"columns\" as facet_grid); tick labels turn scientific (1e+06) where R's format() would; points and bars carry the row they come from, named by `name_col` or a column such as sample or gene, when there are up to 1000 (`names` sets another number, true or false); palette is a list of colours or okabe_ito, viridis or cividis."),
    ("mosaic_plot", "Contingency-table rectangles whose area is exactly proportional to observed count; optional Pearson-residual shading."),
    ("mosaic_data", "Replayable mosaic geometry with observed and expected counts, proportions, Pearson residuals, colours and rectangle boundaries."),
    ("stats_explore", "Centre, spread, shape, missingness, transformation candidates and review flags for one numeric variable."),
    ("stats_compare", "Per-group evidence and the analyses appropriate to it, without choosing one."),
    ("stats_relationship", "Complete-pair counts, Pearson and Spearman association, and a regression line."),
    ("stats_categories", "Counts, proportions, modes, missingness and rare-level clues for a categorical variable."),
    ("stats_guide", "Attach an explicit scientific question and experimental unit to a report."),
    ("stats_explain", "Render a report as quick, learning or audit text."),
    ("stats_shape", "Skewness, kurtosis, histogram-peak and normal-Q-Q evidence, with no diagnosis."),
    ("stats_uncertainty", "Seeded bootstrap interval for a centre, spread, group difference or correlation."),
    ("stats_means", "Every mean paired with a compatible spread, so neither is quoted alone."),
    ("stats_preprocess", "Observable data-quality issues and non-applied normalisation alternatives."),
    ("stats_transform_preview", "Before-and-after evidence for a transform, without applying it."),
    ("stats_distribution_clues", "Scale-sensitive normal, log-normal, Poisson and negative-binomial fit clues."),
    ("stats_profile", "Whole-table types, summaries, missingness, duplicates and design clues."),
    ("stats_missingness", "Missingness by row, column, pair and optional group."),
    ("stats_design_check", "Repeated units, imbalance, and batch or group confounding."),
    ("stats_associations", "Bounded Pearson, Spearman, Cramer's V and categorical-numeric effect sizes."),
    ("stats_scan", "One-command profile, association screen and prioritised next steps."),
    ("stats_report", "Self-contained HTML or Markdown data-health report with provenance."),
    ("stats_normalization_guide", "Dense or sparse matrix audit and domain-aware normalisation alternatives."),
    ("stats_omics_profile", "Modality-aware matrix profile that preserves sparse semantics."),
    ("stats_linear_diagnostics", "Residual form, spread, Q-Q, order and influence clues for a simple linear model."),
    ("stats_multiple_linear_diagnostics", "Categorical encoding, interactions, VIF, influence and deterministic held-out error."),
    ("stats_robust_linear_diagnostics", "Huber regression as an explicit sensitivity check against the ordinary fit."),
    ("stats_glm_diagnostics", "Binomial or Poisson fit with deviance, dispersion, influence and calibration clues. Check `converged` before reading anything else."),
    ("stats_random_intercept_model", "One random intercept by REML: fixed effects, variance components, ICC and partially pooled intercepts."),
    ("stats_cox_diagnostics", "Multivariable Cox fit with selectable Breslow or Efron ties, hazard-ratio intervals, baseline hazard and martingale residuals. The Schoenfeld screen is descriptive, not cox.zph."),
    ("stats_weighted_summary", "Weighted moments with the weighting scheme and effective sample size disclosed."),
    ("stats_time_series_diagnostics", "Autocorrelation, Ljung-Box and trend evidence for ordered observations."),
    ("stats_cluster_diagnostics", "Quantify declared non-independence without fitting a model."),
    ("stats_decision_map", "The questions that narrow a method, with `automatic_choice` false."),
    ("stats_distribution_plot", "Annotated histogram: observations, mean, median, IQR, SD bands and outlier flags."),
    ("stats_distribution_ascii", "Terminal-safe histogram, with exclusions and review flags stated."),
    ("stats_normal_diagram", "Normal-curve teaching diagram with 1/2/3-SD regions, optional observed coverage and z-tail highlighting."),
    ("stats_visualize", "Render an exploration report's visual guide as SVG or terminal-safe ASCII."),
    ("normal_qq_plot", "Normal-distribution Q-Q diagnostic, distinct from the genomic qq_plot()."),
    ("stats_group_plot", "Group observations and robust summaries, in SVG or ASCII."),
    ("stats_facet_plot", "One panel per level of a factor, sharing scales across panels."),
    ("stats_relationship_plot", "Scatterplot and fitted line, in SVG or ASCII."),
    ("scatterplot_matrix", "Shared-scale scatterplot matrix with diagonal densities, optional boxed panels, and parameterized margin, panel gap, and padding."),
    ("stats_categorical_plot", "Frequency bars, in SVG or ASCII."),
    ("stats_missingness_plot", "Missingness map, in SVG or ASCII."),
    ("stats_linear_diagnostic_plot", "Residual-versus-fitted or residual Q-Q display."),
    ("stats_overview_ascii", "Compact terminal-safe whole-table summary."),
    ("predictive_train", "Deterministic bootstrap tuning and final fitting for random forest, gradient boosting, elastic-net logistic regression, or distance-weighted kNN."),
    ("predictive_predict", "Class labels and/or class probabilities from a serializable model returned by predictive_train()."),
    ("predictive_compare", "Aligned accuracy and Cohen-kappa summaries across predictive models fitted with the same bootstrap seed."),
    ("predictive_importance_plot", "Caret-style scaled permutation-importance lollipop plot."),
    ("predictive_resample_plot", "Side-by-side accuracy and kappa boxplots across aligned bootstrap resamples."),
    ("seasonal_forecast", "Browser-safe additive forecast with piecewise trend, Fourier seasonality, robust residual intervals, and daily or observation-scaled periods."),
    ("seasonal_forecast_plot", "Calendar-scaled forecast line, observed points, and uncertainty band."),
    ("seasonal_components_plot", "Calendar trend and one-year seasonal component panels."),
    ("grouped_density_plot", "Overlaid density curves with grouped fill and an explicit missing-value legend level."),
    ("grouped_bar_plot", "Dodged group counts with optional small-multiple facets."),
    ("grouped_boxplot_plot", "Dodged grouped boxplots with Tukey whiskers, outliers, and a legend."),
    ("event_timeline_plot", "Faceted event histories connecting dated observations within an identifier and colouring by outcome."),
    // Where BioLang deliberately differs from R's default, the summary says so:
    // a reader comparing the two would otherwise conclude BioLang is wrong.
    ("ttest", "Two-sample t test. Welch's test by default, as in R; pass {variance: \"pooled\"} for the Student test. Returns method, interval, and effect size."),
    ("wilcoxon", "Runs a Mann-Whitney rank-sum test of two groups: exact when both have under 50 values and no ties, else normal approximation with continuity correction; `method` overrides. u_statistic is the smaller U; u_group_a is the first group's, as SciPy and R give."),
    ("wilcoxon_paired", "Paired Wilcoxon signed-rank test on a-b differences. Default: tie-corrected normal approximation; options select method: \"exact\" or continuity: true."),
    ("dt", "dt(x, df): Student's t density."),
    ("dchisq", "dchisq(x, df): chi-square density."),
    ("pchisq", "pchisq(x, df): probability that a chi-square variable is at most x. 1 - pchisq(x, df) is a test's p-value."),
    ("qchisq", "qchisq(p, df): chi-square quantile."),
    ("df", "df(x, df1, df2): F density."),
    ("pf", "pf(x, df1, df2): probability that an F variable is at most x."),
    ("qf", "qf(p, df1, df2): F quantile."),
    ("dgamma", "dgamma(x, shape, rate = 1): gamma density."),
    ("pgamma", "pgamma(x, shape, rate = 1): gamma cumulative probability."),
    ("qgamma", "qgamma(p, shape, rate = 1): gamma quantile."),
    ("dbeta", "dbeta(x, a, b): beta density."),
    ("pbeta", "pbeta(x, a, b): beta cumulative probability."),
    ("qbeta", "qbeta(p, a, b): beta quantile; qbeta(0.025, a, b) and qbeta(0.975, a, b) bound a 95% interval."),
    ("dlnorm", "dlnorm(x, meanlog = 0, sdlog = 1): log-normal density."),
    ("plnorm", "plnorm(x, meanlog = 0, sdlog = 1): log-normal cumulative probability."),
    ("qlnorm", "qlnorm(p, meanlog = 0, sdlog = 1): log-normal quantile."),
    ("dweibull", "dweibull(x, shape, scale = 1): Weibull density."),
    ("pweibull", "pweibull(x, shape, scale = 1): Weibull cumulative probability."),
    ("qweibull", "qweibull(p, shape, scale = 1): Weibull quantile."),
    ("qexp", "qexp(p, rate = 1): exponential quantile."),
    ("qunif", "qunif(p, min = 0, max = 1): uniform quantile."),
    ("dgeom", "dgeom(k, prob): probability of k failures before the first success."),
    ("pgeom", "pgeom(k, prob): probability of at most k failures before the first success."),
    ("dnbinom", "dnbinom(k, size, prob): probability of k failures before size successes."),
    ("pnbinom", "pnbinom(k, size, prob): probability of at most k failures before size successes."),
    ("dhyper", "dhyper(x, m, n, k): probability of x marked items in k draws from m marked and n unmarked."),
    ("phyper", "phyper(x, m, n, k): probability of at most x marked items in k draws."),
    ("qbinom", "qbinom(p, size, prob): smallest count whose binomial cumulative probability reaches p."),
    ("qpois", "qpois(p, lambda): smallest count whose Poisson cumulative probability reaches p."),
    ("mad", "mad(x, constant = 1.4826): median absolute deviation, scaled as in R to estimate the SD of normal data. mad(x, 1) is the raw value."),
    ("iqr", "iqr(x): interquartile range, the 75th percentile minus the 25th."),
    ("trimmed_mean", "trimmed_mean(x, trim): mean after dropping the fraction trim (0 to 0.5) from each end."),
    ("winsorize", "winsorize(x, trim): the values with the fraction trim at each end replaced by the nearest value kept."),
    ("geometric_mean", "geometric_mean(x): the mean on the log scale, for ratios and growth. Values must be positive."),
    ("harmonic_mean", "harmonic_mean(x): reciprocal of the mean reciprocal, for rates. Values must be positive."),
    ("cv", "cv(x): coefficient of variation, SD divided by the mean. Meaningful only for positive quantities with a true zero."),
    ("mcnemar_test", "mcnemar_test([[a, b], [c, d]], correct = true): McNemar's test for paired yes/no outcomes; uses only the discordant counts b and c."),
    ("levene_test", "levene_test(groups, center = \"median\"): test of equal spread across groups. The default is the Brown-Forsythe form; pass \"mean\" for Levene's original."),
    ("bartlett_test", "bartlett_test(groups): test of equal variances across groups. Sensitive to non-normal data; levene_test is the robust choice."),
    ("friedman_test", "friedman_test(matrix): rank test for three or more repeated conditions. Rows are subjects, columns conditions."),
    ("shapiro_wilk", "shapiro_wilk(x): Shapiro-Wilk test of normality for 3 to 5000 values. A large p-value does not show the data are normal."),
    ("anova_two_way", "anova_two_way(y, a, b, {type, names}?): two-factor ANOVA with interaction. Type 3 sums of squares by default, as SPSS and Prism report; pass {type: 1} or {type: 2} for R's sequential or marginal forms. They differ only when the cells are unequal."),
    ("anova_rm", "anova_rm(matrix): one-way repeated-measures ANOVA. Rows are subjects, columns conditions. Reports Mauchly's test and the Greenhouse-Geisser and Huynh-Feldt corrected p-values to use when sphericity fails."),
    ("dunn_test", "dunn_test(groups, {method}?): pairwise comparisons of mean ranks after a Kruskal-Wallis test. method is holm (default), bonferroni, bh or none."),
    ("cohen_kappa", "cohen_kappa(rater1, rater2, {weights, conf_level}?): agreement between two raters beyond chance. weights is none (default), linear or quadratic, for ordered categories."),
    ("icc", "icc(matrix, {model, type, unit, conf_level}?): intraclass correlation. Rows are subjects, columns raters. Defaults to two-way, absolute agreement, single rater: ICC(A,1)."),
    ("bland_altman", "bland_altman(a, b, {conf_level}?): bias and 95% limits of agreement between two methods measuring the same subjects, with confidence intervals for each."),
    ("confusion_matrix", "confusion_matrix(actual, predicted): table of actual against predicted class with accuracy, kappa, and per-class precision, recall and F1."),
    ("mahalanobis", "mahalanobis(points, center?, cov?): squared Mahalanobis distance of each row; the centre and covariance default to those of the points."),
    ("hotelling_t2", "hotelling_t2(a, b): two-sample Hotelling T-squared test for several measurements at once. Rows are observations."),
    ("cmdscale", "cmdscale(distances, k = 2): classical multidimensional scaling of a symmetric distance matrix into k dimensions."),
    ("skewness", "skewness(x, type = 2): sample skewness. Type 2 is the adjusted estimator (SAS, SPSS, Excel); 1 the moment ratio; 3 the default of R's e1071."),
    ("kurtosis", "kurtosis(x, type = 2): excess kurtosis (0 for a normal distribution), with the same three types as skewness."),
    ("aic", "aic(log_likelihood, k): Akaike information criterion, 2k - 2 log-likelihood. Lower is better among models of the same data."),
    ("bic", "bic(log_likelihood, k, n): Bayesian information criterion, k ln(n) - 2 log-likelihood."),
    ("kfold", "kfold(n, k): row indices for k-fold cross-validation, as a list of {fold, train, test}. Shuffle the rows first if their order carries information."),
    ("runif", "runif(n, min = 0, max = 1): n uniform random draws. Seed with set_seed."),
    ("rexp", "rexp(n, rate = 1): n exponential random draws."),
    ("rgamma", "rgamma(n, shape, rate = 1): n gamma random draws."),
    ("rbeta", "rbeta(n, a, b): n beta random draws."),
    ("rchisq", "rchisq(n, df): n chi-square random draws."),
    ("rlnorm", "rlnorm(n, meanlog = 0, sdlog = 1): n log-normal random draws."),
    ("rweibull", "rweibull(n, shape, scale = 1): n Weibull random draws."),
    ("fit_distribution", "fit_distribution(x, name): maximum-likelihood fit of normal, lognormal, exponential, gamma, weibull or poisson, with log-likelihood, AIC and BIC for comparing candidates."),
    ("lda", "lda(points, labels, priors?): linear discriminant analysis. Returns class means, the pooled covariance, and the predicted class and posterior probabilities of each row."),
    ("lda_predict", "lda_predict(model, points): classify new rows with a model from lda(); returns predicted classes and posterior probabilities."),
    ("fisher_exact", "Runs a two-sided Fisher exact test on the 2x2 table [[a, b], [c, d]], returning the p-value, the sample odds ratio with a Wald interval, and R's conditional odds ratio with its exact interval."),
    ("anova", "One-way analysis of means. One argument preserves classical equal-variance ANOVA; pass {variance: \"welch\"} for unequal variances. Returns method, effect sizes, and sums of squares."),
    ("kruskal_wallis", "Independent-group Kruskal-Wallis rank-sum test with tie correction; effect size epsilon_squared = H / (n - 1) (Tomczak & Tomczak 2014), and eta_squared_h = (H - k + 1) / (n - k) as rstatix reports it."),
    ("tukey_hsd", "Tukey-Kramer all-pairs comparison using the studentized-range distribution and simultaneous family-wise confidence intervals."),
    ("pairwise_ttest", "Explicit pairwise t-tests. Defaults to Welch tests with Holm correction; options select variance and adjustment."),
    ("cor", "Pearson correlation. Undefined when either input is constant, and NaN is returned; stats_relationship reports the same case as absent."),
    ("odds_ratio", "Odds ratio of a 2x2 table with a Wald interval and a Wald test p-value on the log odds ratio; fisher_exact gives Fisher's exact test. a and b are exposed with and without the outcome; c and d the unexposed."),
    ("risk_ratio", "Risk ratio (relative risk) of a 2x2 cohort table with its interval. a and b are exposed with and without the outcome; c and d the unexposed."),
    ("attributable_risk", "Risk difference between exposed and unexposed, with the attributable fractions and number needed to treat or harm."),
    ("mantel_haenszel", "Odds ratio pooled over strata, each a [a, b, c, d] table, with the Cochran-Mantel-Haenszel test and Woolf's test that the strata agree."),
    ("diagnostic_accuracy", "Sensitivity, specificity, predictive values and likelihood ratios of a test against a reference standard, with intervals."),
    ("incidence_rate", "Events per unit of person-time with an exact Poisson interval. multiplier scales the rate, 1000 for per 1,000 person-years."),
    ("prevalence", "Proportion with the condition and its Wilson interval. multiplier scales it, 100 for a percentage."),
    ("age_standardize", "Directly age-standardised rate: the rate the population would have with the standard population's age structure. One entry per age group."),
    ("survey_mean", "Weighted mean with a design-based standard error. Weights only: strata and clusters are not taken into account."),
    ("survey_prop", "Weighted proportion of 0/1 indicators with a design-based standard error. Weights only: strata and clusters are not taken into account."),
    ("table1", "Baseline characteristics by group: mean (SD) for numeric columns, n (%) for categories, with a test p-value per variable."),
    ("read_sav", "Read an SPSS .sav or .zsav file with its variable labels, value labels, missing codes and measurement levels. Dates come as ISO text."),
    ("read_dta", "Read a Stata .dta file (versions 114 to 119) with its variable and value labels. Dates come as ISO text."),
    ("read_pzfx", "Read one table of a GraphPad Prism .pzfx file, by number (default 1) or title, as R's pzfx does: replicate and mean/SD/N subcolumns become Title_1, Title_MEAN, ... Excluded cells are nil; {strike: \"keep\"} keeps them."),
    ("pzfx_tables", "The titles of the tables in a GraphPad Prism .pzfx file."),
    ("read_xpt", "Read one dataset of a SAS transport file (.xpt, version 5 or 8, as in FDA submissions), by number (default 1) or name, with its variable and dataset labels. Dates and datetimes come as ISO text; SAS's missing values (., .A-.Z, ._) are nil."),
    ("xpt_members", "The names of the datasets in a SAS transport (.xpt) file."),
    ("read_mzml", "Read the spectra of an mzML mass spectrometry file, one row each: MS level, retention time (seconds), polarity, precursor m/z and charge, activation, and the peaks as mz and intensity lists. Options: {ms_level: 2} keeps one level, {peaks: false} reads headers only. Handles zlib, MS-Numpress and gzipped files."),
    ("mzml_chromatograms", "Read the chromatograms of an mzML file (TIC, SRM transitions...), with times in seconds and intensities as lists."),
    ("read_cram", "Read a CRAM alignment file as the table read_bam gives (qname, flag, rname, pos, mapq, cigar, rnext, pnext, tlen, seq, qual). Pass {reference: \"genome.fa\"} (indexed, .fai) for the genome it was compressed against, unless the file carries its own bases. A region such as \"chr17:7661779-7687538\" (needs the .crai) reads only the containers that hold it. CRAM 3.0 and 3.1. Each mapped read has MD and NM, as samtools view gives them (CRAM leaves them out), from the reference given or from the bases a file that embeds its reference carries; a no_ref file has neither."),
    ("cram", "The reads of a CRAM file as a stream of records, decoded a container at a time. Takes what read_cram takes, and {table: true} for a table."),
    ("read_h5ad", "Read an AnnData .h5ad file, as Scanpy and CELLxGENE write it: matrix (X, sparse or dense), genes, barcodes, obs and var tables with every column (categories as their labels, missing values as nil), layers, obsm and raw. {layers: false}, {raw: false} and {obsm: false} leave those out. Files anndata wrote before 0.7 (compound obs and var) read too."),
    ("read_10x_h5", "Read a Cell Ranger .h5 count matrix (version 2 or 3 and later) as read_10x_sparse reads a matrix folder. Like scanpy, it keeps Gene Expression features and names them by symbol: {gex_only: false} keeps antibody and other features, {gene_column: 1} uses IDs, {genome: \"GRCh38\"} chooses a genome."),
    ("read_sas", "Read a SAS dataset (.sas7bdat) from any platform, compressed or not, with its variable labels. Dates and datetimes come as ISO text; SAS's missing values (., .A-.Z, ._) are nil."),
    ("fit_dose_response", "Fit a log-logistic dose-response curve as R's drc does: model \"LL.4\" (default) or \"LL.5\", with {fixed: {c: 0}} to hold parameters. Gives b, c, d, e (the midpoint dose), coefficients with standard errors, rse and ed50."),
    ("effective_dose", "Doses from a fit_dose_response curve with delta-method standard errors and intervals: ED50, ED90... as percentages of the effect, or {type: \"absolute\"} for response values."),
    ("back_calculate", "Read unknowns off a fitted standard curve: the concentration giving each response (an ELISA OD, say), with its standard error and interval; nil beyond the plateaus."),
    ("predict_dose_response", "The fitted dose-response curve at given doses, with a confidence interval."),
    ("set_dataset_label", "Give the table a descriptive label, shown when the table, its codebook or its glimpse is printed."),
    ("set_var_label", "Label one column, or pass a record of {column: label} in place of col to label several."),
    ("set_value_labels", "Name the codes of a column, as in {\"1\": \"Male\", \"2\": \"Female\"}. Summaries and table1 then show the names."),
    ("set_missing", "Declare codes that mean missing in a column, such as 99 or -1. Column summaries then leave them out."),
    ("set_measure", "Mark a column nominal, ordinal or scale, which decides how table1 and describe summarise it."),
    ("apply_missing", "Replace every declared missing code with nil."),
    ("decode_labels", "Replace codes with their value labels, in every labelled column or only those listed."),
    ("codebook", "The variable dictionary: one row per column with its type, label, value labels, missing codes and measurement level."),
    ("col_meta", "The dictionary entry of one column: label, value labels, missing codes and measurement level."),
    ("select", "Keep the named columns, in the order given, named one by one or in one list."),
    ("drop_cols", "Remove the named columns."),
    ("rename", "Rename one column."),
    ("ncol", "Number of columns of a Table, Matrix or SparseMatrix."),
    ("nrow", "Number of rows of a Table, Matrix or SparseMatrix. A Matrix row is m[i], counted from 0 as lists are."),
    ("colnames", "Column names, in order."),
    ("to_records", "The rows as a list of records, one per row."),
    ("from_table", "The rows as a list of records; another name for to_records."),
    ("from_records", "Build a table from a list of records; the fields become columns."),
    ("arrange", "Sort rows by one or more columns. Prefix a name with - or follow it with \"desc\" to sort that column downwards."),
    ("distinct", "Drop repeated rows; with a column, keep the first row for each value of it."),
    ("fill_null", "Replace every nil in the table with a value."),
    ("drop_null", "Drop rows that have a nil, in any column or in the one named."),
    ("group_by", "Split a table, a list or a stream into groups: by the value of one column (or field), or by what a function gives for each item, for a table each row as a record."),
    ("count_by", "Count the rows of a table, or the records of a list, for each value of a column: a list of records {key, count}, most frequent first."),
    ("value_counts", "How often each value of a column occurs, most frequent first."),
    ("filter_by", "Keep rows where a field compares true with a value. op is ==, !=, >, >=, <, <=, contains, starts_with or ends_with."),
    ("multi_filter_by", "filter_by with several conditions at once, each a field, op, value triple; a row must meet all of them."),
    ("count_where", "Count the rows filter_by would keep, without building them."),
    ("describe", "Summary statistics for each numeric column: count, mean, sample standard deviation, minimum and maximum. Declared missing codes are left out."),
    ("glimpse", "One line per column with its type and first values, as text."),
    ("group_stats", "One statistic of a column for each group from group_by, as a Table with columns key and value, groups in the order they first appear. stat is count, sum, mean, stdev, min or max."),
    ("col_values", "The values of one column."),
    ("col_mean", "Mean of a numeric column, leaving out nil and declared missing codes."),
    ("col_sum", "Sum of a numeric column, leaving out nil and declared missing codes."),
    ("col_stdev", "Sample standard deviation of a numeric column, leaving out nil and declared missing codes."),
    ("col_min", "Smallest value of a numeric column, leaving out nil and declared missing codes."),
    ("col_max", "Largest value of a numeric column, leaving out nil and declared missing codes."),
    ("col_width", "Set how many characters wide columns are printed before values are cut short."),
    ("inner_join", "Rows whose key appears in both tables, with the columns of both."),
    ("left_join", "Every row of the left table, with the right table's columns where the key matches and nil where it does not."),
    ("right_join", "Every row of the right table, with the left table's columns where the key matches and nil where it does not."),
    ("outer_join", "Every row of both tables, matched on the key where possible."),
    ("semi_join", "Rows of the left table whose key appears in the right; no columns are added."),
    ("anti_join", "Rows of the left table whose key does not appear in the right."),
    ("cross_join", "Every row of the left paired with every row of the right."),
    ("bio_join", "Join on gene or transcript identifiers, matching them despite case and Ensembl version suffixes, and return the joined rows as a list of records. how is inner, left, right or outer."),
    ("bind_cols", "Put tables with the same number of rows side by side."),
    ("explode", "Give each item of a list-valued column a row of its own. A row whose list is empty is dropped."),
    ("unnest", "Give each item of a list-valued column a row of its own. A row whose list is empty is kept, with nil."),
    ("pivot_longer", "Wide to long: stack the listed columns into two, one holding the old column name and one the value."),
    ("pivot_wider", "Long to wide: each value of one column becomes a column, filled from another."),
    ("cross_tab", "Counts of one column against another. options takes row_order and col_order to fix the order of the categories."),
    ("row_number", "Add a column numbering the rows from 1. With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("lag", "Add a column holding the value from n rows earlier (1 by default). With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("lead", "Add a column holding the value from n rows later (1 by default). With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("cumsum_col", "Add a running total of a column."),
    ("cummax", "Add a running maximum of a column, missing from the first missing value on, as in R. With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("cummin", "Add a running minimum of a column, missing from the first missing value on, as in R. With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("rolling_mean", "Add the mean of a column over a moving window of rows ending at each row; missing when the window is not full or holds a missing value. With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("rolling_sum", "Add the sum of a column over a moving window of rows ending at each row; missing when the window is not full or holds a missing value. With {by: \"col\"} or {by: [\"a\", \"b\"]}, within each group, rows staying in order."),
    ("rank_col", "Add the rank of each value of a column. method settles ties: average (default), min, max or first."),
    ("bed_intersect", "One row for each overlap between an interval of a and an interval of b. Tables need chrom, start and end. Pass {keep_b: true} to add b's columns, named b_chrom, b_start and so on."),
    ("bed_subtract", "The parts of a's intervals that no interval of b covers."),
    ("bed_merge", "Merge intervals that overlap or lie within gap bases of each other."),
    ("bed_closest", "For each interval of a, the nearest interval of b on the same chromosome and the distance to it."),
    ("variant_summary", "Counts of SNPs, indels and other variants per group, with their mean QUAL, by chromosome unless another column or INFO field is named. A vcf_parse table with no field named gives counts by kind instead."),
    ("classify_variants", "Label each variant of a list or table as SNP, INDEL, MNP or OTHER, by its first ALT allele: a list of records {chrom, variant_type}. A * allele is OTHER."),
    ("dnorm", "Normal density at x."),
    ("pnorm", "Probability that a normal variable is at most x."),
    ("qnorm", "Normal quantile: the value a normal variable falls below with probability p. qnorm(0.975) is 1.96."),
    ("rnorm", "n normal random draws. Seed with set_seed."),
    ("pt", "Probability that a Student's t variable with df degrees of freedom is at most t."),
    ("qt", "Student's t quantile. qt(0.975, n - 1) is the multiplier for a 95% interval for a mean."),
    ("dbinom", "Probability of exactly k successes in n trials."),
    ("pbinom", "Probability of at most k successes in n trials."),
    ("rbinom", "n binomial random draws, each the number of successes in the given number of trials."),
    ("dpois", "Probability of exactly k events when lambda are expected."),
    ("ppois", "Probability of at most k events when lambda are expected."),
    ("rpois", "n Poisson random draws."),
    ("dexp", "Exponential density at x."),
    ("pexp", "Probability that an exponential variable is at most x."),
    ("dunif", "Uniform density at x."),
    ("punif", "Probability that a uniform variable is at most x."),
    ("set_seed", "Fix the random number generator so that random draws, samples and bootstraps repeat exactly."),
    ("mode", "The most frequent number of a list; of several as frequent, the smallest."),
    ("spearman", "Spearman rank correlation with its p-value: exact (every permutation) for up to 9 pairs without ties, as R's cor.test, otherwise the t approximation; {exact: true} gives R's exact or Edgeworth p-value up to 1290 pairs, {exact: false} the t approximation. alternative: two.sided (default), greater or less."),
    ("kendall", "Kendall's tau-b rank correlation with its large-sample p-value; {exact: true} gives the exact p-value for fewer than 50 pairs without ties. alternative: two.sided (default), greater or less."),
    ("mutual_information", "How much knowing x tells about y, whatever the shape of the relationship: the mutual information in bits, with each split into ten equal bins."),
    ("ks_test", "Two-sample Kolmogorov-Smirnov test that two samples come from the same distribution."),
    ("glm", "Generalised linear model from a formula such as \"y ~ x1 + x2\". family is binomial (default, logistic regression), gaussian, poisson, quasipoisson or negative_binomial. Text columns, columns declared nominal and factor(x) are categories, compared with the first unless {reference: {col: level}} names another; a:b, a * b and - 1 are read as R reads them. For rates pass {family: \"poisson\", exposure: \"person_years\"}. Every family returns the same record (terms, coefficients, standard_errors, statistics, p_values, deviance, aic, ...); logistic models add odds ratios and count models rate ratios, with Wald intervals, and gaussian models t intervals for the coefficients (conf_lower, conf_upper) and r_squared."),
    ("model_matrix", "The design matrix of a formula of predictors such as \"~ batch + group\", with a row for each row of the table and columns named and coded as R's model.matrix names and codes them: text, nominal columns and factor(x) as categories compared with the first (or with {reference: {col: level}}), a:b and a * b as interactions, 0 + for no intercept. {rows: \"sample\"} names the rows from a column. The design keeps the categories of each column, so a contrast can name the reference. A missing value in a column used is an error."),
    ("lmer", "Linear mixed model, fitted as lme4's lmer() fits it, from a formula as text such as \"score ~ arm * visit + (visit | subject)\": (1 | g) gives each level of g its own intercept, (x | g) correlated intercepts and slopes, (x || g) uncorrelated ones, (1 | site/subject) nested and (1 | a) + (1 | b) crossed groupings. REML by default; {reml: false} for ML. Fixed effects come with Satterthwaite degrees of freedom and p-values as lmerTest computes them, and the record holds the variance components, correlations, conditional modes (random_effects), sigma, log-likelihood, AIC, BIC and whether the fit is singular. Text columns and columns declared nominal are categories, compared with the first unless {reference: {col: level}} names another."),
    ("glmer", "Generalised linear mixed model, fitted as lme4's glmer() fits it (Laplace approximation): family binomial (the default; a 0/1 outcome, or cbind(successes, failures), where the failures may be written trials - successes) or poisson, with random terms written as for lmer(). Gives Wald z tests and intervals, odds or rate ratios, the variance components, conditional modes, log-likelihood, AIC and BIC; deviance is lme4's (the deviance residuals' sum of squares)."),
    ("cox_ph", "Cox proportional hazards regression: hazard ratios with intervals and p-values, and the concordance. Events at the same time are treated as Breslow does; {ties: \"efron\"} is the default of R and lifelines."),
    ("log_rank_test", "Log-rank test that survival is the same across groups. Give a group label per subject, or the second group's times and events."),
    ("meta_analysis", "Pooled effect across studies with its interval and heterogeneity (Q, I-squared). method is fixed (default) or random."),
    ("bootstrap", "Resample x to estimate the standard error and 95% interval of a statistic: mean, median, sd or var."),
    ("power_analysis", "Two-sample t-test planning from a standardised effect size: give power to get n per group, or n to get power."),
    ("power_t_test", "Sample size per group for a two-sample t-test, by the noncentral t as R's power.t.test. Pass {n: 20} to get the power achieved instead."),
    ("power_prop_test", "Comparing two proportions: pass {n: ...} for the power, or {power: ...} for the sample size per group. alpha defaults to 0.05."),
    ("power_anova", "One-way ANOVA with k equal groups and Cohen's f, as R's pwr.anova.test: pass {n: ...} per group for the power, or {power: ...} for n per group."),
    ("power_survival", "Two-arm survival trial by the log-rank test: {power: 0.8} gives the events needed (Schoenfeld, or method: \"freedman\"); add p_event for subjects per arm, or pass events or n_treatment and n_control for the power. ratio is treatment:control."),
    ("power_cluster", "Cluster randomised trial comparing means, as CRTSize's n4means: power_cluster(delta, sd, cluster_size, icc, {power: 0.8}) gives clusters per arm, inflated by the design effect 1 + (m - 1) icc. Below 30 clusters the normal-formula answer is refined with t quantiles on 2(n - 1) degrees of freedom, as n4means does, so it is larger than the normal formula alone; pass {clusters: ...} for the power."),
    ("icd_normalize", "Clean an ICD-10 code: upper case, no spaces, a dot after the category (\"e119\" becomes \"E11.9\"; {dot: false} gives \"E119\"). nil when it is not ICD-10. Takes a code or a list."),
    ("icd_chapter", "The ICD-10 chapter of a code: {chapter, roman, title, range}. Covers WHO ICD-10 and ICD-10-CM; nil for codes in no chapter."),
    ("icd_match", "Case definitions: true when a code falls under any prefix (\"E11\") or range (\"I20-I25\", \"E11.0-E11.5\"). A list of codes gives a list of Bool."),
    ("charlson_index", "Charlson comorbidity index from ICD-10 codes (Quan 2005 coding, checked against R's comorbidity). One patient's codes give {score, conditions, ...}; a long table with id and code columns gives one row per patient. weights: \"charlson\" (default), \"quan\" or \"none\"."),
    ("elixhauser_index", "Elixhauser comorbidities from ICD-10 codes (Quan 2005 coding, checked against R's comorbidity), scored with van Walraven weights (\"vw\", default) or \"none\" to count. Same inputs as charlson_index."),
    ("atc_level", "Truncate an ATC drug code to a level: 1 \"N\", 2 \"N02\", 3 \"N02B\", 4 \"N02BE\", 5 \"N02BE01\". nil when the code is not ATC or too short."),
    ("spatial_gearysc", "Geary's C over the same neighbour table as spatial_moransi: below 1 neighbouring spots are alike, above 1 they differ. NaN when the values do not vary."),
    ("kmeans", "Partition rows into k clusters; returns the cluster of each row, the centroids and the within-cluster sum of squares."),
    ("quantile_norm", "Quantile normalisation: give every sample the same distribution of values, the mean across samples at each rank (as limma's normalizeQuantiles; ties share the mean of their ranks' values). Columns are samples, rows are genes or other features, in a list of rows, a Matrix or a Table."),
    ("batch_correct", "Remove batch differences by shifting each feature's mean in every batch to its overall mean. Rows are samples; batches names the batch of each."),
    ("normalize_counts", "Normalise counts, each row a sample and each column a gene, or a list of the counts of one sample. method is tpm, rpkm, cpm, total (to 10,000), quantile, log1p or zscore (within each sample); tpm and rpkm need {lengths: [...]}, one per gene. A Matrix is read the same way, a row per sample."),
    ("tpm", "Transcripts per million from read counts and gene lengths in bases: lists of counts and lengths give a list, a counts table and a lengths table give a table with a tpm column."),
    ("rpkm", "Reads per kilobase per million mapped reads. total_mapped defaults to the sum of the counts."),
    ("hardy_weinberg", "Chi-square test that genotype counts are in Hardy-Weinberg equilibrium, with the expected counts."),
    ("fst", "Wright's FST between two populations from their allele frequencies at each locus."),
    ("ld_decay", "Mean linkage disequilibrium (r-squared) by distance, in ten bins up to window_bp (1 Mb by default), of variants of one chromosome as records {pos, genotypes}, with 0, 1, 2 or nil for each person. Records {pos, freq} give only the largest r-squared that the frequencies allow."),
    ("choose", "Number of ways to choose k items from n. Exact while it fits an integer."),
    ("factorial", "n factorial. Exact up to 20!, a float beyond."),
    ("argmax", "Position of the largest value, counting from 0."),
    ("argmin", "Position of the smallest value, counting from 0."),
    ("epi_week", "Epidemiological year and week of a date, with the week's first day and a label such as 2025-W52. system is iso (default; Monday start, as WHO and ECDC count) or mmwr (CDC, Sunday start)."),
    ("age_group", "Age band of an age, or of each age in a list, from the lower bound of each band: [0, 5, 15, 45, 65] gives 0-4, 5-14, 15-44, 45-64 and 65+. An age below the first bound gives nil."),
    ("epi_curve", "The epidemic curve: case counts per day, week or month, with every period from the first case to the last including the empty ones. options: interval, system (for weeks), group (one count column per group), from and to."),
    ("attack_rates", "The outbreak food-history table: for each yes/no exposure, the attack rate in the exposed and unexposed, the risk ratio with its interval, and Fisher's exact p-value."),
    ("read_excel", "Read a sheet of an .xlsx, .xls, .xlsb or .ods workbook. options: sheet (name, or position from 1), skip (rows above the header) and header (false when there is none). Dates come as ISO text; empty cells and Excel errors are nil."),
    ("excel_sheets", "The names of a workbook's sheets, in order."),
    ("write_excel", "Write an .xlsx workbook: one Table as one sheet, or a record of Tables as one sheet each, in the order written, named by their keys. The header row is bold and stays in view when scrolling, and columns are sized to fit. options: sheet (the name for a single Table, default Sheet1). Returns the path."),
    // Bio
    ("align", "Aligns two sequences with affine gaps in global, local, semiglobal, overlap or fitting mode and returns score, identity, gaps, CIGAR, the gapped sequences, and the part of each that is aligned (start1, end1, start2, end2, from 0 and half-open); matrix names a substitution matrix such as \"blosum62\". A record in place of the settings changes only those it names: {gap_open: -5}."),
    ("aligned_read", "Returns an AlignedRead built from a record of SAM fields qname, flag (0-4095), rname, pos, mapq, cigar, rnext, pnext, tlen, seq and qual; missing fields default to empty or 0, and seq and qual must have equal length."),
    ("allele_freq", "Returns, for each variant of a list or table, the first number of the INFO field (default AF) as a Float, or nil when the field is absent."),
    ("allele_freq_spectrum", "Returns the folded site frequency spectrum of per-site derived allele counts as a table with count (minor allele count 1..n/2), frequency and n_sites; n_sequences defaults to twice the largest count."),
    ("allele_specific_cn", "Estimates per-bin total_cn (round(2 x 2^ratio), clamped 0-8), major_cn and minor_cn from B-allele frequencies and log2 ratios, returning them with the baf and log2_ratio inputs."),
    ("alpha_diversity", "Returns the alpha diversity of one sample's taxon counts by method: shannon (natural log, default), simpson (1 - sum p^2), chao1 or observed; 0.0 when all counts are zero."),
    ("amino_acid_masses", "Returns the 18 distinct integer amino acid residue masses in daltons, sorted (I/L and K/Q share a mass)."),
    ("annotate_peaks", "Adds nearest_gene_id, nearest_gene_name, distance_to_gene, distance_to_tss and annotation (Promoter within 2 kb of the TSS, Intragenic, Distal) to each peak, using the gene whose strand-aware TSS is nearest the peak midpoint; nil when no gene shares the chromosome."),
    ("atac_filter_peaks", "Keeps peaks whose width (end - start) is strictly between min_width and max_width, that lie on human standard chromosomes (1-22, X, Y, M) unless standard_chromosomes is false, and that overlap no blacklist interval."),
    ("atac_qc", "Summarises a list of fragment lengths: count, fraction under 150 bp (NFR) and 150-299 bp (mono), the NFR/mono ratio, the median length and the fraction of 500 bp or longer."),
    ("auc_response", "Returns the trapezoid area under the dose-response curve over log10 concentration divided by the log10 range (a mean response); 0 when lengths differ or there are fewer than 2 points."),
    ("backbone_angles", "Returns the phi and psi backbone dihedral angles in degrees for each residue of a structure table (read_structure, pdb_parse), as chain, resseq, phi, psi; NaN at chain ends and at gaps. torsion_angles() adds omega and the side chains."),
    ("bam", "Streams the alignments of a BAM file as records (qname, flag, rname, pos 1-based, mapq, cigar, rnext, pnext, tlen, seq, qual); a region like \"chr1:100-200\" (needs a .bai) limits it, and \"table\" or {table: true} returns a Table."),
    ("base_counts", "Returns the counts of A, T (U for RNA), G, C and N in a DNA or RNA sequence, plus GC (fraction of called bases that are G or C) and total length; a protein is an error."),
    ("bed", "Streams a BED file as records with chrom, start, end and any name, score, strand columns, coordinates 0-based half-open as in the file; a region (bgzipped, indexed file) limits it and \"table\" returns a Table."),
    ("bedgraph", "Streams a bedGraph file as records {chrom, start, end, value} (0-based half-open, track lines skipped); pass \"table\" or {table: true} for a Table instead."),
    ("beta_diversity", "Returns a square sample-by-sample distance table (columns sample_0, sample_1, ...) for a table whose rows are samples and columns taxon counts, using bray_curtis (default) or jaccard; non-numeric cells count as 0."),
    ("beta_to_mvalue", "Converts methylation beta values to M-values, log2(beta / (1 - beta)), clamping beta to [1e-6, 1 - 1e-6] first."),
    ("betweenness_centrality", "Returns node and betweenness columns for an undirected graph given as an edge table (first two columns are node names), sorted from highest betweenness (Brandes algorithm)."),
    ("bigwig", "Streams the intervals of a bigWig file as records {chrom, start, end, value} (0-based half-open); a region like \"chr1:1-5000\" (1-based inclusive) limits it and \"table\" returns a Table."),
    ("blast", "Runs a local k-mer search (k = 11) of a query against a list of sequences or {id, sequence} records and returns the top 10 hits {id, score, identity, alignment_length} by score, the shared k-mer fraction. identity and alignment_length come from the best local alignment around the seed, scored with BLAST+ defaults (blastn +2/-3, gaps 5 + 2 per base; BLOSUM62 for a protein query): percent identical columns and columns including gaps. A plain sequence's id is its place in the list, from 0."),
    ("bliss_synergy", "Returns the Bliss excess in percentage points: expected combined viability (a x b / 100, viabilities in percent) minus the observed; positive means synergy."),
    ("bp", "Returns n base pairs as an Int, truncating a Float (bp(1500.7) is 1500); the unit helper beside kb, mb and gb."),
    ("cbs_segment", "Finds where the mean of a list of log2 ratios changes, by circular binary segmentation (Olshen 2004, the method of DNAcopy), and returns one row per segment: start and end (0-based half-open bin indices), mean_ratio and n_bins. Options: alpha (0.01, the p-value for a cut), min_width (2 bins) and seed for its shuffles. Bins that are nil or NaN are left out."),
    ("cdr3_length_dist", "Returns the CDR3 length distribution (length in characters, count, fraction) over non-empty cdr3 values, sorted by length."),
    ("cell_type_correlation", "Returns the Pearson correlation between cell types across samples, from a fractions table with a cell_type column and one numeric column per sample, as a cell type x cell type table."),
    ("clonal_expansion", "Counts clonotypes (distinct cdr3) whose frequency exceeds threshold and returns n_expanded, n_total_clones, expanded_fraction and top_clone_fraction."),
    ("clonotype_diversity", "Returns repertoire diversity over cdr3 clonotypes: Shannon entropy (natural log), Gini-Simpson index, Chao1, richness, distinct barcodes and the number of sequences."),
    ("clump", "Clumps by distance: takes the most significant SNP at or below p_threshold, drops other SNPs on its chromosome within window_kb kb, and repeats; returns the index SNP rows (needs chrom, pos, pval)."),
    ("cn_call", "Adds an integer copy_number column, round(ploidy x 2^mean_ratio) clamped to 0-8, to a segments table with a mean_ratio column."),
    ("cnv_segment", "Segments a list of copy-number log ratios with a sliding-window t-test (window max(min_segment, 3), min_segment default 5) and merges neighbours whose means differ by under 0.1; returns segments with 0-based half-open start and end, n_probes, mean_ratio and segment_id."),
    ("cnv_summary", "Summarises a segments table (start, end, mean_ratio) as the segment count, bins gained or lost relative to 2 copies, the width-weighted mean ratio and the fraction of bins altered."),
    ("codon_usage", "Returns a record mapping each codon to its count, reading the sequence in frame 0 in steps of three and dropping a trailing partial codon."),
    ("complement", "Returns the base-by-base complement of a DNA or RNA sequence without reversing it (A<->T or U, C<->G); use reverse_complement for the opposite strand read 5' to 3'."),
    ("consensus", "The most common letter in each column of aligned sequences (a List of DNA, RNA, protein or strings, or an alignment from read_alignment or msa). Gaps (- and .) do not vote, a column of gaps gives -, and a tie goes to the letter that sorts first."),
    ("consensus_peaks", "Merges the peaks of a list of tables and keeps merged regions overlapped by peaks in at least min_samples samples (capped at the number of samples), returning chrom, start, end, n_samples."),
    ("conservation_scores", "Returns one conservation score per column of an alignment (msa or read_alignment result, read_fasta table, or list of gapped strings): 1 - Shannon entropy / log2(distinct residues), gaps (- and .) ignored, 1.0 for a single residue and 0.0 for an all-gap column."),
    ("contact_map", "Returns every pair of points within cutoff (default 8 angstroms) as i, j (0-based, i < j) and distance; coords is a list of [x, y, z] or a table with x, y, z columns."),
    ("coverage_hist", "Reads, aligned bases and mean coverage from a BAM file, per sequence, or per bin of bin_size bases."),
    ("cpg_density", "Counts CG dinucleotides in a sequence string and returns a one-row table with cpg_count, length and density (CpGs per 100 dinucleotide positions)."),
    ("cpg_islands", "Finds CpG islands by merging 200-base windows (step 100) that meet the GC and CpG observed/expected thresholds, and returns {start, end, length, gc_fraction, obs_cpg, exp_cpg, obs_exp_ratio}, 0-based half-open."),
    ("cpm", "Returns a Table {gene, cpm} of counts per million from a table with gene and count columns (else the first two columns): each count divided by the column total, times 1,000,000."),
    ("crispr_qc", "Summarises a guide count table (guide, gene, then sample columns): guide and gene counts, guides with a zero total and the Gini coefficient of per-guide totals."),
    ("cyclic_spectrum", "Returns the sorted integer masses of every contiguous subpeptide of a cyclic peptide, including pieces that wrap around, plus 0 and the full mass; the peptide is a letter string or a list of masses."),
    ("de_bruijn_graph", "Builds a de Bruijn graph from a list of sequences: nodes are distinct (k-1)-mers and edges are {from, to, label} with one edge per k-mer occurrence."),
    ("decompose_mnp", "Returns the variants as a table with each multi-nucleotide substitution (ref and alt of equal length > 1) split into one SNP row per differing base, pos shifted by the offset; other rows are kept as they are."),
    ("deconvolve", "Estimates cell-type fractions for each numeric sample column of a bulk expression table by non-negative least squares against a reference table of cell-type signatures (same genes, same order); returns cell_type plus one column per sample summing to 1."),
    ("degree_centrality", "Returns node, degree and centrality (degree / (n - 1)) for an undirected graph given as an edge table whose first two columns are node names, sorted by degree descending."),
    ("delta_ct", "Returns sample Ct minus reference Ct, for two numbers or element-wise for two equal-length lists."),
    ("delta_delta_ct", "Returns the 2^-ddCt fold change, 2^-(sample_delta_ct - control_delta_ct), for two numbers or element-wise for two equal-length lists."),
    ("depth", "Read counts, aligned bases and mean depth from a BAM file, over the whole genome or over a region such as \"chr1:1-1000\" (1-based, both ends included)."),
    ("dereplicate", "Greedily clusters a list of sequences by 21-mer Jaccard similarity to each cluster's first member and returns {representative, members, size} using 0-based list indices."),
    ("detect_adapters", "Scans the first 100,000 reads of a FASTQ file for the Illumina Universal, Nextera and Small RNA adapters and returns {adapter, name, count, rate} for each one found, most frequent first."),
    ("diff_expr", "Runs a Welch t-test per gene between samples labelled 0 and 1 in groups and returns a Table {gene, log2fc, pvalue, padj, mean_a, mean_b}; log2fc is log2((mean_b + 1) / (mean_a + 1)), padj Benjamini-Hochberg."),
    ("differential_methylation", "Runs a Welch t-test per CpG (rows) between two groups of 0-based sample column indices and returns cpg_idx, mean_a, mean_b, delta_beta, t_stat, p_value."),
    ("distance_decay", "Returns the mean contact at each diagonal offset of a square contact-matrix table, as columns distance (in bins) and mean_contact."),
    ("distance_matrix", "Returns the pairwise distance Matrix of aligned sequences (msa or read_alignment result, read_fasta table, or list) over the columns where neither has a gap (- or .), named by sequence. model: \"p_distance\" (default), \"hamming\", \"jc\" (Jukes-Cantor), \"k80\" (Kimura two-parameter) or \"tn93\" (Tamura-Nei, with the base frequencies of all the sequences) for DNA; \"poisson\" or \"kimura_protein\" for protein. Sequences too different for the model are at distance infinity."),
    ("dmr_find", "Finds runs of at least min_cpgs consecutive CpG rows whose group mean beta difference (a - b) is at least 0.1 in the same direction; returns start_idx, end_idx (0-based, inclusive), n_cpgs, mean_delta, direction (hyper/hypo)."),
    ("dna", "Returns a DNA sequence from a string, upper-cased; IUPAC codes (N, R, Y, ...) are allowed and any other letter, including U, is an error."),
    ("dose_response_curve", "Evaluates the four-parameter logistic bottom + (top - bottom) / (1 + (c / ic50)^slope) at each concentration; a concentration of 0 or less gives top."),
    ("drug_rank", "Sorts a table by its ic50 column (ascending by default) and appends a 1-based rank column."),
    ("edit_distance", "Returns the Levenshtein distance between two strings or sequences: the fewest single-character insertions, deletions and substitutions turning one into the other."),
    ("entropy", "Returns the Shannon entropy in bits of the letter composition in sliding windows as {pos, end, entropy} (0-based half-open); empty when the sequence is shorter than the window."),
    ("epigenetic_age", "Not available: BioLang ships no epigenetic clock's coefficients, and this raises an error rather than return an age from made-up weights."),
    ("error_rate", "Returns the mean per-base error probability, 10^(-Q/10) averaged over bases, of a Quality value or a Phred+33 quality string; with a list of them, one for each."),
    ("essential_genes", "Returns the first top_n rows (default 20) of a gene score table such as mageck_score output, which is already sorted most depleted first."),
    ("estimate_purity", "Returns the tumor fraction per sample from a deconvolve result: the values of the row whose cell_type is tumor_type, or else of the column with that name."),
    ("expected_contacts", "Returns a contact-matrix table of the same shape in which each cell holds the mean contact at its diagonal distance (the distance-decay expectation)."),
    ("fasta", "Streams a FASTA file (plain or gzip), or FASTA text, as records {id, description, seq, length, gc}; a region like \"chr1:100-200\" (1-based, needs a .fai) reads just that slice and \"table\" or {table: true} returns a Table."),
    ("fasta_stats", "Returns assembly-style statistics for a FASTA file: record count, total bases, min/max/mean/median length, N50, mean GC, and the per-record lengths and GC fractions."),
    ("fastq", "Streams a FASTQ file (plain or gzip) as records {id, description, seq, length, quality}; pass \"table\" or {table: true} for a Table instead."),
    ("fastq_stats", "Returns read-count, length (mean, median, N50, min, max) and mean Phred+33 base quality statistics for FASTQ text (not a path)."),
    ("feature_group", "Groups LC-MS features whose mz agree within mz_tol_ppm (default 5 ppm) and rt within rt_tol (default 0.1), transitively, and returns the table with an added 0-based group_id column."),
    ("filter_low_counts", "Returns the rows of a count table that have at least min_count in at least min_samples columns."),
    ("filter_pass", "Returns the variants whose FILTER is PASS, \".\" or empty, as a table; a table without a FILTER column comes back whole. Takes a list of Variants or a table with a ref column."),
    ("filter_reads", "Writes the FASTQ reads that pass length (36-500), max N (5), mean Phred (20) and dinucleotide-complexity (0.3) filters to output_path, and returns counts {total, passed, too_short, too_long, low_quality, low_complexity, too_many_n}."),
    ("find_orfs", "Returns ATG-to-stop open reading frames in the three forward frames as {start, end, length, frame, protein}; start/end are 0-based half-open and include the stop codon, min_length in nucleotides. The reverse strand is not searched."),
    ("find_pattern", "Returns every match of an IUPAC pattern on both strands with up to max_mismatches mismatches as {pos, strand, matched, mismatches}, pos 0-based on the forward strand, sorted by position."),
    ("fit_ic50", "Fits a four-parameter logistic curve by Levenberg-Marquardt (at least four distinct non-zero concentrations) and returns ic50, slope, top, bottom and r2."),
    ("flagstat", "Counts SAM flag categories over a list of AlignedRead values, like samtools flagstat; mapped_pct and duplicate_pct (percent) appear only when there are reads, and other items are skipped."),
    ("fpkm", "Returns a Table {gene, fpkm}: each count divided by (total_reads / 1e6) times (gene length in bases / 1000); counts and lengths are tables with gene/count and gene/length columns, a gene without a length is an error."),
    ("fragment_size_dist", "Bins fragment lengths into 10 bp bins from 0 to 1000 plus one overflow bin for 1000 and longer, returning bin_start, bin_end, count and fraction; the overflow bin's bin_end is nil, as it has no upper end."),
    ("frip_score", "Fraction of reads in peaks: reads_in_peaks divided by total_reads."),
    ("fst_weir_cockerham", "Returns the Weir-Cockerham Fst between two populations, each given as a list of [n_ref, n_total] allele counts per variant (or a table whose first two columns hold them); can be slightly negative."),
    ("galaxy_to_bl", "Generates BioLang pipeline source from a Galaxy workflow: a .ga file path, the record read_json gives for one, or a record whose steps list has name, tool_id, inputs, outputs and params. One stage per step, inputs first, named from the label, else the name, else the tool; a tool stage records the tool id, version, input connections and settings, and run calls tool() with the BioContainers name and a command to complete. Returns the source as a string; it parses, but is a starting point, not a pipeline that runs unmodified."),
    ("gb", "Returns n gigabases as a whole number of bases (n times 1,000,000,000); a Float is truncated."),
    ("gc_bias", "GC fraction in sliding windows along a sequence, or, given the path of a BAM, SAM or CRAM file (by its extension; a CRAM whose reads decode without a reference), how many reads fall in each GC percentage."),
    ("gc_per_read", "Returns the GC fraction (0-1) of each read in FASTQ text, in file order."),
    ("gc_skew", "Returns (G - C) / (G + C) in consecutive non-overlapping windows as {pos, end, g, c, skew, cumulative_skew}, 0-based half-open; the last window may be shorter."),
    ("gene", "Returns a Gene from a symbol, or from a record with symbol (required), gene_id, chrom, start, end, strand, biotype and description; nothing is looked up."),
    ("gene_bodies", "Collapses annotation rows by gene_id into one span per gene (smallest start to largest end) and returns a table with gene_id, gene_name, chrom, start, end, strand sorted by gene_id."),
    ("gene_id_map", "Returns a gene_id, gene_name table with one row per distinct gene_id (the first name seen), sorted by gene_id."),
    ("genome", "Returns a built-in Genome (GRCh38, GRCh37, T2T-CHM13 or GRCm39) with its chromosome lengths, or a custom one from a record with name, species, assembly and chromosomes (a list of {name, length})."),
    ("genorm_stability", "Returns the geNorm M stability score of each candidate reference gene (0-based rows of a genes-by-samples Ct table, at least 2) as gene_idx, m_score, most stable (lowest M) first."),
    ("read_blast", "Reads BLAST results, plain or gzipped, into a table with a row for each alignment (HSP) in file order: tables (-outfmt 6 and 7) and XML (-outfmt 5, 14 and 16) are told apart by their content. Columns have BLAST's own names: qseqid, sseqid, pident, length, mismatch, gapopen, qstart, qend, sstart, send, evalue, bitscore; XML adds qlen, slen, score, nident, positive, gaps, qframe, sframe, qseq, sseq, midline, sacc, stitle (the first title of a shared hit) and qtitle. Positions are BLAST's: 1-based with the end included, and sstart after send on the minus strand (Biopython swaps them). A table written with other columns needs them named as they were to BLAST, {columns: \"std qlen slen\"}; outfmt 7 names its own. Queries with no hits are left out unless {no_hits: true} asks for a row with only qseqid, which outfmt 6 cannot give. PSI-BLAST rounds get an iteration column."),
    ("parse_blast", "Reads BLAST results in a string, as read_blast() reads a file. For text already in memory, as in a browser."),
    ("read_hmmer", "Reads a table of HMMER3's hmmsearch, hmmscan, phmmer or jackhmmer, plain or gzipped, told apart by its heading. --tblout gives a row for each target: target, target_acc, query, query_acc, evalue, bitscore, bias, the same for the best domain (best_evalue, ...), the domain counts exp, reg, clu, ov, env, dom, rep, inc, and description. --domtblout gives a row for each domain, with target_len, query_len, domain, n_domains, c_evalue, i_evalue, domain_bitscore, domain_bias, hmm_start, hmm_end, ali_start, ali_end, env_start, env_end (1-based with the end included) and acc. An accession or description of - is nil. With hmmscan the target is the profile, as in the file."),
    ("parse_hmmer", "Reads a HMMER3 --tblout or --domtblout table in a string, as read_hmmer() reads a file."),
    ("alignments", "Streams the alignments of a Clustal, Stockholm, PHYLIP or aligned FASTA file, plain or gzipped, each as read_alignment gives it. A Stockholm file is read one alignment at a time, so the whole of Pfam or Rfam can be gone through."),
    ("read_alignment", "Reads the one alignment of a Clustal, Stockholm, PHYLIP or aligned FASTA file, plain or gzipped, as the Record msa() gives: names, sequences (text of equal length, as in the file), n_seqs and length, and the format found. The format is told from the first line; {format: \"clustal\", \"stockholm\", \"phylip\" or \"fasta\"} insists on one. FASTA sequences must be of one length, and their name is the first word. Clustal adds conservation, its line of * : and . (nil without one). Stockholm adds annotations (a Table of the #=GF lines: tag, text), sequence_annotations (#=GS: name, tag, text), residue_annotations (#=GR: name, tag, text) and column_annotations (#=GC, a Record by tag). Stockholm's gaps may be - or . and are kept, where Biopython makes them all -. A PHYLIP file does not say how it is laid out: it is tried with names of ten columns and names ended by a space, in blocks and one sequence at a time, and if two of these give different alignments that is an error, which {names: \"strict\" or \"relaxed\", layout: \"interleaved\" or \"sequential\"} settles. Sequences of unequal length, a wrong letter count and a file cut short are errors, as is more than one alignment; use alignments() for those."),
    ("parse_alignment", "Reads the one alignment in a Clustal, Stockholm, PHYLIP or aligned FASTA string, as read_alignment does for a file."),
    ("parse_alignments", "Reads every alignment in a Clustal, Stockholm, PHYLIP or aligned FASTA string and returns the list of them, each as read_alignment gives it; empty text gives an empty list."),
    ("alignment_text", "Returns an alignment (a Record with names and sequences, from read_alignment or msa, or a List of them) as the text of a file. The format is {format: ...}, or else the one it was read from, or else Clustal. PHYLIP is written in blocks with names ended by a space, unless layout or names says otherwise. Stockholm's . is written as - in Clustal and PHYLIP, which have no other gap. Annotations are written where the format has a place for them: conservation in Clustal, and the annotation tables in Stockholm. Sequences of unequal length, names given twice and names the format cannot hold are errors; nothing is cut short to fit."),
    ("write_alignment", "Writes an alignment, or a List of them, to a file as alignment_text gives it, and returns how many. The format is {format: ...}, or else told from the extension: .aln, .clustal and .clw are Clustal, .sto, .stk and .stockholm Stockholm, .phy and .phylip PHYLIP, .fa, .fasta and .afa FASTA; .gz after it compresses the file."),
    ("protein_properties", "Returns what ExPASy's ProtParam reports for a protein: length, molecular_weight (average, in daltons), isoelectric_point, charge at pH 7 or {ph: ...}, gravy (mean hydropathy), aromaticity, instability_index (above 40 suggests an unstable protein), extinction_reduced and extinction_cystines (per M per cm at 280 nm, without and with disulfide bonds), and helix, turn and sheet (the fractions of residues that favour each; L counts for both helix and sheet). {flexibility: true} adds a list of Vihinen's flexibility over windows of nine, one for each residue from the fifth to the fifth from last (Biopython's flexibility() weights the wrong residue most and leaves out the last window; its protein_scale() agrees). Only the twenty standard amino acids have values, so any other letter is an error; a final * is left out."),
    ("gff", "Streams a GFF3/GTF file as records {seqid, source, type, start, end, score, strand, phase, attributes} with 1-based inclusive coordinates as in the file; a region (bgzipped, indexed) limits it and \"table\" returns a Table."),
    ("genbank", "Streams the records of a GenBank or EMBL flat file, plain or gzipped, one at a time with the fields read_genbank() gives, so a file larger than memory can be gone through."),
    ("read_genbank", "Reads a GenBank or EMBL flat file, plain or gzipped (the two are told apart by their first line), into a list of records: id (accession.version), name, description, seq (nil when the record has a CONTIG line instead), length, molecule_type, topology, division, date, accessions, version, keywords, source, organism, taxonomy, dbxrefs, references, comment, structured_comment, contig, other (header lines with no field of their own) and features. A feature has type, location (as in the file), start, end, strand (+, - or . when mixed), operator (join, order or bond), partial, parts and qualifiers (a List for each name, true for one without a value). Positions are 1-based with the end included, as in the file; start and end are the lowest and highest. A malformed file is an error naming the line."),
    ("parse_genbank", "Reads the GenBank or EMBL records in a string, with the fields read_genbank() gives. For text already in memory, as in a browser."),
    ("write_genbank", "Writes a record, or a List or Stream of them, as a GenBank file, or as EMBL with {format: \"embl\"} or a name ending in .embl, and returns how many were written. Takes records from read_genbank() and ones made by hand with at least id and seq; a feature gives its location, or start, end and strand, 1-based with the end included. Compressed when the name ends in .gz. Long values are broken only at spaces, so a long word can pass column 80 rather than come back altered; a GI number is left out, as NCBI no longer writes one."),
    ("genbank_text", "Returns the text write_genbank() would write, as GenBank or {format: \"embl\"}, for places without a file system."),
    ("feature_seq", "Returns the sequence of a feature of a read_genbank() record, its parts joined in order and read along its strand. The feature may also be a location such as \"complement(join(1..5,8..9))\", 1-based with the end included. A part on another sequence is taken from {references: {\"J00194.1\": sequence}}, and is an error without it."),
    ("feature_translate", "Translates a feature of a read_genbank() record in the genetic code of its /transl_table, from its /codon_start. A CDS gives the protein its /translation states: a start codon at a complete beginning is M, /transl_except residues such as selenocysteine are put in (Biopython leaves them out), and the final stop is dropped; a stop within it stays as *. {cds: true} makes anything but a complete coding sequence an error, {cds: false} translates plainly; table, codon_start, to_stop and references are options too."),
    ("guide_counts", "Parses CSV or TSV guide count text into a table whose first two columns are named guide and gene and whose remaining sample columns hold Int counts."),
    ("guide_gc", "Returns the GC fraction (0-1) of a guide sequence given as a Str."),
    ("hamming_distance", "Returns the number of positions at which two equal-length strings or sequences differ; unequal lengths are an error."),
    ("het_hom_ratio", "Returns heterozygous over homozygous-alternate genotype counts for a list of Variants or a table with a genotype/gt column (or FORMAT plus a sample column); 0/0 is left out and 0.0 is returned when no hom-alt calls exist."),
    ("hmm_baum_welch", "Runs the given number of Baum-Welch (EM) iterations from a starting model record and returns the learned model in the same record shape."),
    ("hmm_emission_probability", "Returns P(observations | hidden path) from the model's emission matrix; observations and path must be the same length."),
    ("hmm_estimate", "Estimates transition and emission matrices from observations and their known hidden path, given a model record that needs only states and symbols, and returns the full model record."),
    ("hmm_likelihood", "Returns P(observations) summed over every hidden path (forward algorithm); the start distribution is uniform unless the model gives initial."),
    ("hmm_path_probability", "Returns the probability of a hidden state path under the model's transitions (uniform start unless initial is given); emissions are not needed."),
    ("hmm_posterior", "Returns, for each position, a record of each state's posterior probability given the whole observation (forward-backward)."),
    ("hmm_profile", "Builds a profile HMM (states S, I0, M1, D1, I1, ..., E) from equal-length aligned strings; columns whose gap fraction is at or above threshold become insertions, and pseudocount smooths the matrices."),
    ("hmm_profile_align", "Returns the most likely state path (M, I and silent D state names) of a sequence through a profile HMM built by hmm_profile."),
    ("hmm_viterbi_learning", "Runs the given number of Viterbi training rounds (decode the best path, re-estimate the matrices) and returns the learned model record."),
    ("hwe_test", "Tests Hardy-Weinberg equilibrium from homozygous-reference, heterozygous and homozygous-alternate genotype counts and returns one row: p_ref, q_alt, expected_aa, expected_ab, expected_bb, chi2, pvalue (chi-square, 1 df)."),
    ("ice_normalize", "Balances a square contact-matrix table by 30 rounds of alternating row and column normalisation (ICE), leaving all-zero rows untouched; the result is scaled so rows sum to about 1."),
    ("impute_minvalue", "Replaces zeros (missing intensities) in each column of a matrix or table's numeric columns with fraction (default 0.5) times that column's smallest positive value and returns the matrix as a list of rows."),
    ("index_file", "Writes an index beside the file and returns its path: .bai for a coordinate-sorted BAM, .fai for FASTA, .tbi for bgzipped VCF/BED/GFF; {format: \"csi\"} writes a .csi instead (not for FASTA)."),
    ("insert_size", "Returns insert-size statistics from the positive template lengths (TLEN) of mapped, primary, paired reads with mapped mates in a BAM file; all zeros when there are none."),
    ("insulation_score", "Returns per-bin insulation scores: log2 of the contact sum in the window x window square across each bin over the mean such sum; nil at edges where the window does not fit."),
    ("interval", "Returns a genomic Interval; chrom must be non-empty, start non-negative and end >= start, and a strand of + or - is kept (anything else is unknown, shown as .)."),
    ("interval_membership", "Merges the intervals of several tables, given as a Record of tables, into regions and says which tables have an interval in each: chrom, start, end, one true/false column per table, n_sets and n_intervals. Intervals that overlap or touch join, as GRanges' reduce() does ({touching: false} joins only overlapping ones), and a cluster of connected intervals is one region, as ChIPpeakAnno's findOverlapsOfPeaks counts with connectedPeaks = \"merge\"."),
    ("interval_overlap", "Joins two tables with chrom, start and end columns on overlapping intervals (start < other end on both sides), returning one row per overlapping pair with the subject columns suffixed _subject."),
    ("is_het", "Returns true if the Variant's genotype (such as 0/1 or 1|2) has two different called alleles; false when no genotype is set; requires a Variant value."),
    ("is_hom_alt", "Returns true if every called allele of the Variant's genotype is the same non-reference allele (such as 1/1); false when no genotype is set."),
    ("is_hom_ref", "Returns true if every called allele of the Variant's genotype is the reference allele (such as 0/0); false when no genotype is set."),
    ("is_indel", "Returns true if the Variant's ref and first alt allele differ in length (an insertion or deletion); requires a Variant value."),
    ("is_multiallelic", "Returns true if the Variant's alt field lists more than one allele (contains a comma); requires a Variant value."),
    ("is_snp", "Returns true if the variant's ref and first alt allele differ at a single base (an SNV); requires a Variant value, not a VCF record."),
    ("is_transition", "Returns true if the variant is an SNV whose first alt allele is a transition (A<->G or C<->T); requires a Variant value."),
    ("is_transversion", "Returns true if the variant is an SNV whose first alt allele is a transversion (purine<->pyrimidine); requires a Variant value."),
    ("isotope_correct", "Corrects an M+0, M+1, M+2, ... isotopologue intensity list for natural 13C abundance (1.109%) given the number of carbons, returning non-negative corrected intensities."),
    ("iupac_match", "Returns true when a sequence matches an IUPAC pattern of the same length position by position (N, R, Y, ...); false for unequal lengths."),
    ("iupac_scan", "Returns the 0-based start positions where an IUPAC pattern (N, R, Y, ...) matches a DNA or RNA sequence, overlapping matches included, case-insensitive; U counts as T."),
    ("kb", "Returns n kilobases as a whole number of bases (n times 1,000); a Float is truncated, so kb(1.5) is 1500."),
    ("lambda_gc", "Returns the genomic inflation factor: the median 1-df chi-square statistic implied by the p-values divided by 0.4549; 1.0 for an empty list."),
    ("ld_r2", "Returns the linkage disequilibrium r^2 between two biallelic loci given as equal-length lists of 0/1 alleles per haplotype (0.0 if either locus is monomorphic)."),
    ("leiden", "Runs deterministic Leiden community detection on a symmetric adjacency Matrix or list of lists and returns one 0-based community label per node; higher resolution gives more, smaller communities."),
    ("lfc_guides", "Returns per-guide mean_ctrl, mean_trt and lfc = log2((trt + 1) / (ctrl + 1)) after median-ratio depth normalisation; ctrl_cols and trt_cols are 0-based column indices."),
    ("linear_spectrum", "Returns the sorted integer masses of every contiguous subpeptide of a linear peptide, plus 0 and the full mass; the peptide is a letter string or a list of masses."),
    ("load_maxquant", "Reads a MaxQuant proteinGroups.txt into a table with columns protein, gene and one per intensity column starting with prefix (prefix removed), dropping contaminant, reverse and site-only rows; blanks become 0."),
    ("load_ppi", "Parses whitespace-separated interaction text (protein1 protein2 [score], STRING style; # lines skipped; not a path) and returns protein1, protein2, score keeping edges scoring at least min_score; a missing score counts as 1000."),
    ("loewe_synergy", "Returns 1 minus the Loewe combination index for an observed percent inhibition (strictly between 0 and 100), assuming slope-1 median-effect curves; positive means synergy."),
    ("log2_ratios", "Returns log2((tumor + pseudocount) / (normal + pseudocount)) for each pair of bin depths; a zero depth with pseudocount 0 is an error."),
    ("log2_transform", "Returns log2(x + 1) of every value of a list-of-rows matrix or of a table's numeric columns, as a list of rows."),
    ("log_transform", "Returns the table with every numeric sample column replaced by log2(x + 1) (values <= 0 become 0); the mz and rt columns and non-numeric columns are left unchanged."),
    ("loh_detect", "Summarises loss of heterozygosity from heterozygous-SNP allele frequencies: counts SNPs with |VAF - 0.5| above 0.2 and returns n_snps, n_loh_snps, loh_fraction, mean_vaf and the median deviation from 0.5."),
    ("maf", "Streams a mutation annotation (MAF) file as records keyed by its header columns (Hugo_Symbol, Chromosome, Start_Position, ...); pass \"table\" or {table: true} for a Table."),
    ("mageck_score", "Ranks guides by normalised log2 fold change and scores each gene by the geometric mean of its guides' rank fractions (a simplified RRA), returning gene, n_guides, rra_score, mean_lfc sorted by rra_score."),
    ("manhattan_data", "Prepares Manhattan plot data from chrom, pos and pval columns: rows in karyotype order with cumulative_pos (1 Mb gap between chromosomes), neg_log10_p and pval, plus snp when present; rows without a p-value are dropped."),
    ("mapping_rate", "Returns flag-based alignment counts for a BAM file; mapping_rate is mapped primary reads divided by all records, secondary and supplementary included."),
    ("marker_score", "Scores each cell type in each sample as the mean expression of its marker genes, from an expression table with a gene column and a record mapping cell type to gene names; returns cell_type plus one column per sample."),
    ("max_phred", "Returns the highest Phred score in a Quality value or a Phred+33 quality string; with a list of them, one for each."),
    ("mb", "Returns n megabases as a whole number of bases (n times 1,000,000); a Float is truncated."),
    ("merge_peaks", "Merges overlapping or touching chrom/start/end intervals and returns chrom, start, end and n_merged, sorted by chrom and start."),
    ("min_phred", "Returns the lowest Phred score in a Quality value or a Phred+33 quality string; with a list of them, one for each."),
    ("motif_consensus", "Returns the IUPAC consensus of a PWM table with A, C, G, T columns (as from pwm_from_seqs), one letter per row coding the bases with a positive weight (N if none)."),
    ("motif_count", "Returns how many times an IUPAC pattern (e.g. NCG) occurs in a DNA, RNA or string sequence, case-insensitive and counting overlapping matches."),
    ("motif_enrichment", "Counts foreground and background sequences containing an IUPAC pattern and returns the counts, odds ratio and two-sided Fisher exact p-value."),
    ("motif_find", "Returns every match of an IUPAC pattern in a sequence, overlapping and case-insensitive, as records with 0-based half-open start and end and the matched text."),
    ("motif_profile", "Returns the position profile of equal-length motifs: one record per position giving the A, C, G, T frequencies, with pseudocount added to each count first (1 gives Laplace smoothing)."),
    ("motif_score", "Returns the number of letters across equal-length motifs that differ from their column's most common base (0 when all motifs are identical)."),
    ("msa", "Aligns two or more sequences with MAFFT or MUSCLE when installed, else by progressive alignment to a consensus, and returns the gapped sequences, names (seq1, seq2, ...), count and alignment length."),
    ("microsatellites", "Finds the short repeats of a FASTA file or its records: units of 1 to 5 bases, repeated at least 10 times for a single base and 5 times for longer units. Positions are 0-based half-open."),
    ("msi_score", "Compares the lengths of short repeats between the reads of a tumor BAM and its normal, and returns the percent of sites that differ (chi-square test, adjusted p-value below 0.05), as MSIsensor does, with a table of the sites. Only sites with 20 reads over them in both samples are tested, too_few_reads counts the others, and the score is nil when none is; sites come from microsatellites() or a BED table."),
    ("mutational_signature", "Fits 96 trinucleotide SBS mutation counts to 10 built-in signatures (SBS1, 2, 3, 4, 5, 13, 17a, 17b, 18, 40) by projected gradient descent and returns contributions (signature, weight; weights sum to 1), r_squared and total_mutations."),
    ("mutation_burden", "Counts the mutations of each tumor sample in a MAF or VCF table and divides them by the size of the sequenced target, given in megabases or as a table of regions. Counts those that change the protein; {count: \"coding\"} adds the silent ones and \"all\" takes every one. Variants outside the regions are left out. The other columns say where the variants of a sample went: outside_target, below_limits, other_effect, effect_unknown (no annotation) and repeated."),
    ("mvalue_to_beta", "Converts methylation M-values to beta values, 2^M / (2^M + 1)."),
    ("mz_match", "Returns the rows of a database table (needs an exact_mz column) whose mass lies within ppm_tol (default 5 ppm) of observed_mz, with an added ppm_error column."),
    ("n50", "Returns the N50 of a list of read or contig lengths: the length at which the longest sequences first cover half of the total bases (0 for an empty list)."),
    ("neighbor_joining", "Builds a neighbor-joining tree from an alignment (msa or read_alignment result, a read_fasta table, or a list of aligned sequences; model as in distance_matrix()), or from a distance Matrix or list of lists. Returns its nodes as {name, distance, children}, children being indices into the list and the root last; leaves use the sequence or matrix row names, or node_i. tree_reroot() and to_newick() take it as it is. The place of the root means nothing, and a branch that comes out negative is 0."),
    ("nexus_trees", "Returns every tree in the text of a Nexus file as {name, rooted, newick}, with Translate-table keys replaced by names and comments removed. rooted is true for [&R], false for [&U] or utree, nil when the file does not say."),
    ("nexus_tree", "Returns the first tree in Nexus or BEAST text as a plain Newick string, with Translate-table tip keys replaced by names and [&...] annotations removed. nexus_trees() gives all of them."),
    ("nf_parse", "Parses a Nextflow .nf file without running it and returns its params, processes (name, inputs, outputs, script, container, conda, cpus, memory, time, file), includes, workflow lines and DSL version. Relative includes (./modules/x, x.nf or x/main.nf) are followed, so their processes are listed too, each with the file it came from."),
    ("nf_to_bl", "Generates BioLang pipeline source from a .nf path or a record returned by nf_parse(): params as let bindings and one stage per process, a record of its directives and script with run, a function running the script with container_run (container), tool (conda package) or shell. Returns the source as a string; it parses, but the inputs are left as a TODO."),
    ("nfr_enrichment", "Returns the ratio of nucleosome-free (<150 bp) to mononucleosomal (150-299 bp) fragment lengths, 0 when there are no mononucleosomal ones."),
    ("nnls", "Solves non-negative least squares of a mixture vector against the numeric columns of a genes x cell-types reference table and returns the coefficients normalised to sum to 1, one per numeric column; a text column such as gene names is skipped."),
    ("normalize_samples", "Normalises each numeric sample column of a feature table (mz and rt excluded) by method: \"median\" or \"sum\" divide by the column's median or total of positive values, \"quantile\" applies quantile normalisation."),
    ("normalize_variant", "Returns the variants as a table with the trailing and then leading bases that ref and every alt share trimmed (keeping at least one base) and pos advanced by the leading bases removed; no reference-based left shift is done."),
    ("nucleosome_fractions", "Returns the fraction of fragment lengths in each class: sub_nfr (<100 bp), nfr (100-149), mono (150-299), di (300-499), tri (500-749) and higher (750 and up)."),
    ("nucleotide_diversity", "Returns nucleotide diversity (pi) of aligned sequences: the mean pairwise number of differences per site, with gap positions not counted as differences."),
    ("nw_parse", "Parses a Newick string into a node table with columns node (0 = root, preorder), parent (-1 for the root), label and branch_length; this table is the tree input of the other tree_ functions."),
    ("nw_to_distance_matrix", "Returns the tip-to-tip (patristic) distance matrix of a tree (nw_parse table, Newick text or neighbor_joining result), one column per labelled tip in the same order as the rows."),
    ("on_target", "Returns how many primary mapped reads in a BAM overlap any region of a BED file (0-based half-open), and the on-target fraction."),
    ("parse_attr", "Parses a GFF3 (key=value;...) or GTF (key \"value\";) attribute string, or the attributes field of a record, into a record; comma lists become lists. With key, returns just that value or nil."),
    ("parse_featurecounts", "Parses featureCounts output text (not a path) into a table with gene_id and one integer count column per sample, dropping the Chr, Start, End, Strand and Length columns."),
    ("parse_gtf", "Parses GTF or GFF3 text (auto-detected; text, not a path) into a table with columns chrom, source, feature, start, end, strand, gene_id, transcript_id, gene_name, gene_type, keeping the file's 1-based coordinates."),
    ("parse_info", "Parses a VCF INFO string such as \"DP=100;AF=0.5;DB\", or a record's info field, into a record with numbers converted, comma lists as lists and flags as true; with key, returns just that value or nil."),
    ("parse_qual", "Returns the Phred+33 scores of a FASTQ quality string, or of a record's quality field, as a list of integers."),
    ("parse_salmon", "Parses Salmon quant.sf text (not a path) into a table with columns name, length, eff_length, tpm, num_reads."),
    ("parse_sumstats", "Parses GWAS summary statistics text (tab, comma or space separated) into standard columns chrom, pos, snp, pval, beta, se, a1, a2, maf, keeping those whose header aliases (CHR, BP, P, ...) are present; NA becomes nil."),
    ("parse_vcf_info", "Returns a VCF INFO string such as DP=10;AF=0.5,0.2;DB as a record: numbers become Int or Float, comma-separated values lists, and flags true; \".\" gives an empty record."),
    ("parse_vdj", "Parses 10x VDJ contig annotation text (CSV or TSV) into a table of the known columns present (barcode, raw_clonotype_id, chain, v_gene, d_gene, j_gene, cdr3, cdr3_nt, reads, umis); None and NA become nil."),
    ("patristic_distance", "Returns the sum of branch lengths on the path between two labelled nodes of a tree (nw_parse table, Newick text or neighbor_joining result)."),
    ("pcr_efficiency", "Fits Ct against log10 dilution and returns one row with efficiency (10^(-1/slope) - 1, as a fraction clamped to 0-1.5) and slope."),
    ("mmcif_parse", "Parses the atoms of mmCIF text (not a path; see read_structure) into the table pdb_parse gives. names says whose chains, residue numbers and names to use: \"author\" (default, as in PDB files) or \"archive\" (label_). Options: model (a number, or \"all\"; the first when not given), altloc (which alternate location of each residue: \"first\", which is A where there is one, \"highest\" for the one with the most occupancy, a letter, or \"all\") and details (adds icode, altloc, occupancy and model; on with \"all\")."),
    ("read_structure", "Reads a PDB or mmCIF file, plain or gzipped, into a table with record, serial, atom, resname, chain, resseq, x, y, z, bfactor, element. The content says which it is, and both give the same rows, but PDB serial numbers also count the ends of chains. Options: model (a number, or \"all\"; the first when not given), altloc (which alternate location of each residue: \"first\", which is A where there is one, \"highest\" for the one with the most occupancy, a letter, or \"all\") and details (adds icode, altloc, occupancy and model; on with \"all\"); and names for mmCIF: \"author\" (default) or \"archive\"."),
    ("torsion_angles", "Returns the torsion angles in degrees of each residue of a structure table: phi, psi, omega (about the bond to the next residue) and chi1 to chi5 of the side chain, with the residue's chain, number and name. NaN where an atom is missing, the residue has no such angle, or the chain has a gap. Give it one alternate location."),
    ("dihedral", "Returns the dihedral angle in degrees, from -180 to 180, of four points [x, y, z]: positive when, seen along the middle pair, the last is turned clockwise from the first. NaN when three of them are on a line."),
    ("solvent_accessibility", "Returns the solvent-accessible surface in square Angstrom of each residue of a structure table (Shrake and Rupley's method with Bondi's radii): sasa, and relative, the share of the most that residue can show (Tien 2013; nil for other than the 20 amino acids). Waters, hydrogens and other HETATM atoms are left out. Options: level (\"residue\" or \"atom\", which adds sasa to the atoms), probe (1.4), points per atom (960), hetero and hydrogens (true to take them in), radii ({FE: 1.5}) for elements without one. Each model is worked out alone."),
    ("plddt", "Returns AlphaFold's confidence per residue, 0 to 100, from the bfactor column of a structure table of a predicted model: plddt, and band, which is very high (90 and up), confident (70), low (50) or very low. The value is that of the alpha carbon. In an experimental structure the column holds B factors, which say something else."),
    ("superpose", "Moves one set of points onto another as a rigid body so that the root mean square distance is least. Returns rmsd, pairs, rotation (three rows) and translation; transform_coords() applies them. Points are lists of [x, y, z] or structure tables, paired in order; {pair: \"residue\"} pairs the atoms both tables have by chain, residue number and atom name, and left_out counts the others of each. Never a mirror image."),
    ("transform_coords", "Turns and shifts points (a list of [x, y, z], or a table, which keeps its other columns) by the rotation and translation of a superpose() result."),
    ("pdb_parse", "Parses the ATOM and HETATM lines of PDB text (not a path; see read_structure) into a table with record, serial, atom, resname, chain, resseq, x, y, z, bfactor, element. Options: model (a number, or \"all\"; the first when not given), altloc (which alternate location of each residue: \"first\", which is A where there is one, \"highest\" for the one with the most occupancy, a letter, or \"all\") and details (adds icode, altloc, occupancy and model; on with \"all\")."),
    ("peak_annotation", "Adds nearest_gene and dist_to_tss columns to each peak, measured from the peak midpoint to the nearest tss in a genes table with chrom, tss and gene_name; '.' and -1 when no gene shares the chromosome."),
    ("peptide_mass", "Returns the total integer residue mass of a peptide given as a letter string or a list of masses."),
    ("pipeline_steps", "Returns a pipeline record's steps list as a table with columns step (0-based), name, plugin, params and depends_on, the last two as text; no steps gives an empty table."),
    ("primer_design", "Picks PCR primers within 200 bases either side of a 0-based target region and returns the top 3 pairs as {forward, reverse, product_size, fwd_tm, rev_tm, fwd_gc, rev_gc}; defaults 18-25 nt, Tm 55-65 C, GC 0.4-0.6."),
    ("profile_most_probable", "Returns the k-mer of text most likely under a motif profile (list of A/C/G/T records, as from motif_profile), the leftmost on ties."),
    ("profile_probability", "Returns the probability a motif profile (list of per-position A/C/G/T records) generates kmer: the product of each position's base frequency."),
    ("promoters", "Returns a promoter window around the strand-aware TSS of each gene row (or each transcript row when there are no gene rows), with columns gene_id, gene_name, chrom, start, end, strand, tss; start is clamped to 1."),
    ("protein", "Returns a protein sequence from a string, upper-cased; the letters are not checked."),
    ("protein_ttest", "Runs a Welch t-test per protein (row) between two lists of 0-based sample column indices and returns protein_idx, mean_a, mean_b, log2fc, t_stat, p_value; logged=true takes log2fc as mean_a - mean_b."),
    ("pwm", "Returns a position frequency matrix of aligned sequences: one record per position with the fraction (0-1) of sequences having A, C, G or T there (U counts as T)."),
    ("pwm_from_seqs", "Builds a position weight matrix from equal-length DNA or RNA sequences and returns a table with pos (0-based) and log2-odds weights A, C, G, T against a uniform background (pseudocount 0.25)."),
    ("pwm_scan", "With a PWM table (as pwm_from_seqs makes), returns a table {start, end, score, fraction, subseq} of the windows scoring at least threshold (default 0.8) of the best possible score; with a list of per-position base frequencies, returns each window whose log2-odds score (frequency over 0.25 per base, floored at 0.001) is at least threshold (default 0), with its 0-based start."),
    ("qc_report", "Returns QC metrics for a list of FASTQ records (seq/sequence and quality fields): total_reads, total_bases, length min/mean/max, mean and median read quality, q20_pct, q30_pct, gc_mean, n_pct and duplicate_pct."),
    ("qq_data", "Returns QQ-plot points as a table of expected (-log10 of rank / (n + 1)) and observed -log10 p-values, sorted most significant first; nil values are dropped."),
    ("quality_filter", "Returns the FASTQ text keeping only reads at least min_length bases long whose mean Phred+33 quality is at least min_quality."),
    ("quantile_normalize", "Quantile-normalises the sample columns of a list-of-rows matrix or a table's numeric columns so every column has the same distribution (ties share the mean of their ranks) and returns a list of rows."),
    ("rarefaction", "Subsamples one sample's taxon counts without replacement to depth reads (fixed seed 42, so repeatable) and returns the rarefied counts; errors if depth exceeds the total."),
    ("read_bam", "Reads a BAM file into a Table with columns qname, flag, rname, pos (1-based), mapq, cigar, rnext, pnext, tlen, seq, qual; a region like \"chr1:100-200\" (needs a .bai) reads only overlapping reads."),
    ("read_bedgraph", "Reads a bedGraph file into a Table with columns chrom, start, end (0-based half-open) and value, skipping track and comment lines."),
    ("read_bigwig", "Reads a bigWig file into a Table {chrom, start, end, value} (0-based half-open); a region like \"chr1:1-5000\" (1-based, both ends included) or a chromosome name limits it."),
    ("read_gff", "Reads a GFF3/GTF file into a Table with columns seqid, source, type, start, end (1-based inclusive), score, strand, phase, attributes; a region needs a bgzipped, indexed file."),
    ("read_gtf", "Reads a GTF file, also one compressed as .gz, into a List of records with seqid, source, type, start, end (1-based inclusive), score, strand, phase and attributes, a Record such as {gene_id, gene_name}; a name that a line gives twice, as tag, has a List. read_gff() gives a Table with the attributes as text."),
    ("read_length_hist", "Bins a list of read lengths into equal-width bins (default 20) between the shortest and longest and returns a table with columns bin_start, bin_end, count."),
    ("read_maf", "Reads a mutation annotation (MAF) file into a Table whose columns are its header fields (Hugo_Symbol, Chromosome, Start_Position, Variant_Classification, ...)."),
    ("read_quality_dist", "Returns a table with columns quality_bin (0-40) and count giving how many reads in FASTQ text have each rounded mean Phred+33 quality; means above 40 go in bin 40."),
    ("read_sam", "Reads a SAM file into a Table with columns qname, flag, rname, pos (1-based), mapq, cigar, rnext, pnext, tlen, seq, qual and the aligned-read fields; a region such as \"chr1:1-1000\" keeps only the reads overlapping it."),
    ("read_stats", "Returns FASTQ QC: read and base totals, length stats (min, max, mean, median, n50), Phred stats (mean, q20_pct, q30_pct, per_position), GC fraction, per-position N fraction, adapter hits and duplication rate."),
    ("ref", "Looks up a reference build in ~/.biolang/references.toml and returns its assets as a record of name to path, or the path of one asset such as fasta or gtf."),
    ("ref_builds", "Returns the names of the reference builds configured in ~/.biolang/references.toml, or an empty list if there are none."),
    ("reference_normalize", "Subtracts, per sample column, the mean Ct of the reference gene rows (0-based indices) from every row of an all-numeric genes-by-samples Ct table and returns the delta Ct table."),
    ("relative_abundance", "Returns each count divided by the total, so the list sums to 1 (all zeros if the total is 0)."),
    ("restriction_sites", "Where an enzyme cuts a DNA sequence. Name the enzyme (EcoRI), say \"all\", or give its recognition site in IUPAC letters (GAATTC, GANTC); a name that is neither is an error, listing the known enzymes."),
    ("reversal_distance", "Returns the fewest reversals that turn one permutation of the integers 1-255 into another of the same values."),
    ("robinson_foulds", "Distance between two trees with the same tips: the number of groups (splits) in one and not the other. Returns distance, normalized (0 to 1), shared, weighted (sum of the differences in branch length), branch_score (Kuhner-Felsenstein, over all branches; ape's \"score\" leaves out those to the tips), and only_first and only_second, the groups each has alone. The root is ignored unless {rooted: true}; {shared_tips: true} compares the tips both trees have."),
    ("rmsd", "Returns the RMSD between two equal-length coordinate sets after optimal superposition (centring plus Kabsch rotation); each is a list of [x, y, z] or a table with x, y, z columns."),
    ("rna", "Returns an RNA sequence from a string, upper-cased; IUPAC codes are allowed and any other letter, including T, is an error."),
    ("sam", "Streams a SAM file as alignment records (qname, flag, rname, pos 1-based, mapq, cigar, rnext, pnext, tlen, seq, qual); pass \"table\" or {table: true} for a Table."),
    ("sam_header", "Returns the @ header lines of a SAM file as a list of records {tag, fields}, where fields is a record of the line's TAG:value pairs (e.g. SN, LN for @SQ)."),
    ("sample_correlation", "Returns the Pearson correlation between every pair of columns of a genes-by-samples count table after log(x + 1), as a square table with columns sample_0, sample_1, ..."),
    ("score_matrix", "Returns the BLOSUM62, BLOSUM45 or PAM250 substitution matrix as a 20x20 Matrix with amino-acid row and column names."),
    ("secondary_structure", "Assigns H (helix), E (strand) or C (coil) per CA atom from CA-CA distance patterns in a pdb_parse table or coordinate list and returns residue (0-based) and ss columns."),
    ("shared_clones", "Returns the CDR3 sequences found in at least two of a list of repertoire tables, with columns cdr3 and n_samples, most shared first."),
    ("six_frame_translate", "Translates a DNA sequence in all six frames up to the first stop and returns {frame (+1..+3, -1..-3), start, protein, length} for each."),
    ("nb_fit", "Negative binomial GLM of raw counts, gene by gene, for a design matrix from model_matrix(): gene-wise dispersions by Cox-Reid adjusted likelihood, a trend over the mean, and shrinkage towards it, as Love, Huber & Anders 2014 (DESeq2's paper) describe. counts is a Matrix or a Table with one text column of gene names. Options: size_factors (default median of ratios), trend \"parametric\" or \"mean\", dispersions to use given ones (nil for a gene without counts), gene_dispersions to start from given gene-wise estimates, such as DESeq2's, and still fit the trend and shrink towards it, replace_outliers (default from 7 replicates), gene_col (the column of genes when it holds numbers). Test the result with nb_test()."),
    ("nb_test", "Wald test of one contrast of an nb_fit(): a coefficient's name, {factor: \"group\", level: \"treated\", versus: \"control\"} (the reference when versus is left out), {coefficient: weight} or a list of weights. `results` has log2fc, se, stat, pvalue, padj and status for each gene. {reduced: design}, with a model_matrix() that leaves terms out, instead makes a likelihood ratio test of all of those at once, for a factor with more than two levels or a time course; its `results` have no log2fc and se. Genes with a count far off the fit (Cook's distance) get no p-value, and genes with a low mean are left out of the adjustment where that finds more. With two or three samples a group more of the genes found are false than alpha says, as with DESeq2. Options: threshold (log2) with alternative \"two_sided\", \"greater\", \"less\" or \"within\"; alpha (0.1), filter, cooks. A gene with no counts in either compared group can show a small log2fc with a very large se, and p near 1."),
    ("nb_shrink", "Shrunken log2 fold changes of one coefficient of an nb_fit(), for ranking and plotting: the posterior mode with a Cauchy prior scaled to all genes (Zhu, Ibrahim & Love 2018), with its standard deviation, the local false sign rate and the s-value. {prior: \"normal\"} is the prior of the 2014 paper; {scale: ...} sets the width."),
    ("vst", "Variance-stabilised log2 counts, for PCA, clustering and heatmaps: a Matrix on which the variance no longer depends on the mean. Give raw counts (the design is ignored unless {design: ...} is given) or the record of nb_fit() to use its trend. {trend: {asymptotic, extra}} uses a curve of its own, such as the one DESeq2 fitted. {gene_col: \"entrez\"} names the column of genes when it holds numbers."),
    ("tmm_factors", "Trimmed mean of M values scaling factors (Robinson & Oshlack 2010): `factors` multiply the library sizes, and `size_factors` are ready for nb_fit(). Options: reference (a sample), trim_m (0.3), trim_a (0.05), gene_col (the column of genes when it holds numbers)."),
    ("gene_lm_fit", "Linear model of log expression, gene by gene, for a design matrix from model_matrix(), with each gene's variance moderated towards a common value by empirical Bayes (Smyth 2004, the method of limma's eBayes). Test the result with gene_lm_test(). Option: gene_col (the column of genes when it holds numbers)."),
    ("gene_lm_test", "Moderated t tests of a contrast of a gene_lm_fit(), written as for nb_test(), or a moderated F test of several when given a list of them. `results` has log2fc, se, stat, pvalue and padj for each gene."),
    ("size_factors", "Returns DESeq-style median-of-ratios size factors, one per column of a genes-by-samples count table; genes with a zero in any sample are skipped."),
    ("sorting_reversals", "Returns one shortest series of reversals turning source into target, each as a [from, to] pair of 1-based inclusive positions."),
    ("spectrum_convolution", "Returns every positive pairwise difference between the masses of a spectrum, sorted, with repeats kept."),
    ("spectrum_score", "Returns the number of masses shared by two spectra, counting multiplicity; either may be a list of masses or a peptide string."),
    ("splice_sites", "Returns every GT/GC donor and AG acceptor dinucleotide on both strands as {pos, end, strand, site_type, dinucleotide, is_canonical}, positions 0-based half-open on the forward strand."),
    ("subseq", "Returns the slice of a sequence from start to end, 0-based and half-open (end defaults to the length), keeping its type; out-of-range bounds are an error."),
    ("substitution_score", "Returns the score for residues a and b (case-insensitive) from a substitution matrix made by score_matrix, such as score_matrix(\"blosum62\")."),
    ("tad_boundaries", "Returns the 0-based indices of local minima in an insulation-score list whose combined drop from both neighbours is at least 2 x min_delta; nil scores are never minima."),
    ("tajima_d", "Returns Tajima's D from a list of per-site pairwise difference counts (non-zero sites are segregating) and the number of sampled sequences; 0.0 when there are no segregating sites."),
    ("taxonomic_collapse", "Sums sample columns by taxon at level (phylum, class, order, family, genus, species or p/c/o/f/g/s) parsed from a semicolon-separated taxonomy column (p__ style prefixes); returns taxon plus samples, missing as Unclassified."),
    ("titv_ratio", "Returns the transition/transversion ratio of the single-base substitutions in a list of Variants or a table (multi-allelic ALTs counted per allele, indels skipped); inf with no transversions."),
    ("tm", "Returns a melting temperature in Celsius: 2(A+T) + 4(G+C) below 14 bases, otherwise 81.5 + 16.6 log10(0.05) + 41 GC/N - 600/N. Options choose a better method. The method \"nn\" (the default once there are options) is the nearest-neighbour model: table is allawi_1997 (default), santalucia_2004, sugimoto_1996 or breslauer_1986 for DNA, xia_1998 (default), chen_2012 or freier_1986 for RNA, or sugimoto_1995 for RNA paired with DNA. conc (25) and template_conc (25) are the strands in nM; na (50), k, tris, mg and dntps are in mM; salt_correction is santalucia_1998 (default), owczarzy_2008 (for magnesium), owczarzy_2004, santalucia_1998_tm, santalucia_1996, wetmur_1991, schildkraut_1965 or none. Mismatches and unpaired ends are counted when complement gives the other strand, written 3' to 5' so that it lies base under base; shift is how many bases the sequence starts after it. self_complementary: true is for a strand that pairs with itself. The method \"gc\" uses length and GC content, with formula 1 to 8 (default 7) as Biopython numbers them, and \"wallace\" is 2(A+T) + 4(G+C) at any length. Agrees with Biopython's MeltingTemp, except that the end of a helix is scored by its last pair and not by an unpaired base beyond it, that RNA never gets DNA values, and that one misprinted enthalpy (a G opposite G after a G at an end) is put right."),
    ("to_nexus", "Writes Nexus text with a taxa block and a trees block from one tree, a List of trees, a Map of names to trees, or a nexus_trees() result. A tree is an nw_parse table, Newick text or a neighbor_joining result. Options: translate (true; number the tips and list their names once) and rooted (mark the trees [&R] or [&U]; each tree's own mark, or rooted, when not given)."),
    ("to_newick", "Returns the Newick text of a neighbor_joining tree or of a tree table from nw_parse or the tree_ functions. A table keeps its inner names, and nw_parse() of the text gives the same table back; a name with spaces or punctuation is written in quotes. Branch lengths are left out when all are 0."),
    ("top_loci", "Returns the rows whose pval is at or below p_threshold (default 5e-8), sorted by pval ascending."),
    ("tpm_matrix", "Converts a genes-by-samples count table to TPM using one gene length in bases per row (lengths below 1 count as 1); identifier columns such as gene_id are kept, not treated as samples."),
    ("tree_ladderize", "Orders the branches at each node by the number of tips below them, fewest first ({largest_first: true} for the other way), and returns an nw_parse table."),
    ("tree_leaves", "Returns the labels of the tips (nodes with no children) of a tree table from nw_parse, in table order."),
    ("tree_reroot", "Puts the root on the branch between an outgroup (a tip name, or a List of tips that a branch separates from the rest) and the other tips, and returns the tree as an nw_parse table. position is the outgroup's share of that branch (0.5). Inner names that are all numbers are taken for support values and stay with their branches."),
    ("tree_midpoint_root", "Puts the root half way between the two tips furthest apart and returns the tree as an nw_parse table. Needs branch lengths, none negative."),
    ("tree_prune", "Removes tips (a name or a List) from a tree, or with {keep: true} all tips but those, and returns an nw_parse table. Nodes left with one child go, and the branch lengths on either side are added."),
    ("tree_mrca", "Returns the ape/ggtree node number of the most recent common ancestor of two or more tip labels in a tree table from nw_parse (tips are 1..N, internal nodes N+1.. in preorder)."),
    ("trim_adapters", "Cuts each read at the earliest match of any adapter (whole, about 1 mismatch per 10 bases, or an 8+ base prefix at the read end), writes reads of at least 36 bases, and returns {total_reads, trimmed_reads, untrimmed_reads, written_reads, adapter_rate, output}."),
    ("trim_quality", "With a quality string or Quality and a Phred threshold, returns it cut where a 5-base window mean falls below it from the 3' end; with a read or a table of reads, trims quality, sequence and length together; with fastq_path, output_path, threshold, trims trailing low bases and returns {total_reads, passed_reads, bases_trimmed, output}."),
    ("trim_reads", "Sliding-window quality trims a FASTQ file (defaults quality 20, window 4, 3' only), drops reads shorter than min_len (36) or with more than n_base_limit Ns (5), writes the rest and returns read and base counts."),
    ("tsne", "Embeds the rows of a Matrix or list of lists with t-SNE (defaults perplexity 30, 1000 iterations, learning rate 200) and returns an n_rows x n_components Matrix."),
    ("tss_enrichment", "Returns the mean of a TSS-centred signal profile near the centre (up to 100 positions each side) over the mean of up to 200 positions at each end; the profile needs at least 2 x flank + 1 values."),
    ("tss_enrichment_score", "Returns the number of nucleosome-free fragments (<150 bp) within 100 bp of a TSS divided by the number in a 100 bp background window starting at -flank (flank at least 100), floored at 1."),
    ("tstv_ratio", "Returns the transition/transversion ratio over the SNP alleles of a list of Variants or a table (multi-allelic ALTs counted per allele); 0.0 when there are no transversions."),
    ("tumor_purity", "Estimates tumor purity as twice the modal somatic variant allele frequency (20 bins of width 0.05, capped at 1); returns estimated_purity, dominant_peak_vaf and n_variants."),
    ("umap", "Embeds the rows of a Matrix or list of lists with UMAP (defaults 15 neighbors, 200 epochs, min_dist 0.1, seed 42, euclidean) and returns an n_rows x n_components Matrix."),
    ("upgma", "Builds an ultrametric UPGMA tree from a list of labels and a square distance table (rows and columns in label order) and returns it as a Newick string with branch lengths."),
    ("vaf_to_ccf", "Converts a variant allele frequency to cancer cell fraction as vaf x (2(1 - purity) + purity x cn_total) / (purity x multiplicity), clamped to 0-1 (cn_total default 2, multiplicity default 1); returns 0 when purity is 0 or less."),
    ("validate", "Checks a FASTA, FASTQ, VCF, BED, GFF, SAM, BAM, MAF or bedGraph file (format from its extension) and returns whether it is valid, the format, a list of errors and lines checked."),
    ("validate_seq", "Returns true when every letter is valid for the sequence's kind, IUPAC codes allowed: a DNA, RNA or protein value is checked against its own alphabet, and a string as DNA or RNA, so \"EFILPQ\" is false while protein\"EFILPQ\" is true."),
    ("variant", "Returns a Variant from chrom, pos, ref and alt (alleles optional, IUPAC letters, . or *) or from a record with chrom, pos, id, ref, alt, quality, filter, info and genotype fields."),
    ("variant_stats", "Returns counts by variant class (per ALT allele), transitions, transversions, Ts/Tv ratio and multi-allelic sites, for a list of Variants or a table with ref and alt columns."),
    ("variant_type", "Returns the class of a Variant from its ref and first alt allele: Snp, Indel, Mnp or Other."),
    ("vcf", "Streams a VCF file as Variant values (chrom, pos 1-based, ref, alt, qual, filter, info, genotype); a region (bgzipped, indexed) limits it and \"table\" or {table: true} returns them as a list."),
    ("vcf_filter", "Returns the variants, a list or a table, with qual at least min_qual and, when require_pass is true, FILTER exactly PASS, as a table; with only the variants, all of them. Needs qual and filter columns."),
    ("vcf_parse", "Parses VCF text (not a path) into a table with columns chrom, pos, id, ref_, alt, qual, filter, info; header lines are skipped and a missing QUAL becomes 0.0."),
    ("viterbi", "Returns the most likely hidden state path for observations (string or list of symbols) as a list of state names; the model is a record with states, symbols, transition, emission and optional initial."),
    ("vj_usage", "Returns gene usage for one segment column (v, d, j or c; default v) as gene, count and fraction, sorted by count descending."),
    ("volcano_data", "Returns a protein_ttest table with an added regulation column: up when p_value < p_threshold and log2fc > fc_threshold, down when log2fc < -fc_threshold, otherwise ns."),
    ("windows", "Returns sliding windows of a sequence or string as {pos, end, seq, length}, 0-based half-open, keeping the sequence type; only whole windows are returned."),
    ("write_bed", "Writes a table or list of records with chrom, start, end (and optional name, score, strand) as tab-separated BED, coordinates unchanged, and returns the number of lines written."),
    ("write_bedgraph", "Writes a table or list of records with chrom, start, end and value (or score/signal) as a bedGraph file and returns the number of lines written."),
    ("write_fasta", "Writes a table or list of records with id, optional description and seq to a FASTA file and returns the number of records written."),
    ("write_fastq", "Writes a table or list of records with id, seq and quality to a FASTQ file (descriptions are dropped) and returns the number of records written."),
    ("write_gff", "Writes a table or list of records with seqid (or chrom), source, type, start, end, score, strand, phase and attributes as GFF3 with a version header, and returns the number of features written."),
    ("write_vcf", "Writes a list of Variants, records or a table with VCF fields to a VCF 4.2 file (header plus one line per variant, genotype column when present) and returns the number written."),
    // Bio APIs
    ("api_endpoints", "Returns a record mapping each database client (ncbi, ensembl, uniprot, kegg, gnomad, gtex, ...) to the base URL it uses, after BIOLANG_<SERVICE>_URL or ~/.biolang/apis.yaml overrides."),
    ("bio_icon", "Returns a record with a bioicons.com search URL for the keyword, the fixed list of BioIcons categories and a tip; it makes no network request."),
    ("biomart_query", "Runs an Ensembl BioMart query on a dataset (e.g. hsapiens_gene_ensembl) with a list of attribute names and a list of [filter, value] pairs, returning each result row as a list of strings."),
    ("blast_remote", "Submits a sequence to NCBI BLAST (blastn for nucleotides, else blastp) and returns {program, database, query_length, rid, submitted, status_url, results_url} or an error field; results are not waited for."),
    ("cbio_clinical", "Returns the clinical data of every sample in a cBioPortal study as records {sample_id, patient_id, attribute, value}, one record per attribute."),
    ("cbio_expression", "Returns mRNA expression of a gene across samples of a cBioPortal study (its <study>_rna_seq_v2_mrna profile) as up to `max` (default 500) records {sample_id, gene, value}."),
    ("cbio_mutations", "Returns the mutations in a gene for a cBioPortal study as records {sample_id, gene, protein_change, mutation_type, chromosome, start_position, ref_allele, alt_allele, variant_classification}."),
    ("cbio_studies", "Lists up to 50 cBioPortal cancer studies, optionally filtered by keyword, as records {study_id, name, description, cancer_type, reference_genome, n_samples}."),
    ("cite", "Fetches a DOI's metadata from CrossRef and returns the citation formatted as apa, vancouver, harvard, bibtex or ris, or with no style a record {title, authors, year, journal, doi} plus all five formats."),
    ("clinvar_gene", "Returns up to `max` (default 20) ClinVar variants in a gene symbol as records {uid, variation_name, gene, clinical_significance, review_status, conditions, accessions}."),
    ("clinvar_lookup", "Searches ClinVar through NCBI E-utilities and returns the first hit as {id, title, clinical_significance, review_status, gene, conditions, variation_type}, or an error field when nothing matches."),
    ("clinvar_pathogenic", "Returns up to `max` (default 20) pathogenic or likely pathogenic ClinVar variants in a gene symbol as records {uid, variation_name, gene, clinical_significance, review_status, conditions, accessions}."),
    ("clinvar_search", "Searches ClinVar with an Entrez query and returns up to `max` (default 20) variants as records {uid, variation_name, gene, clinical_significance, review_status, conditions, accessions}."),
    ("clinvar_variant", "Fetches one ClinVar variant by variation ID and returns its name, gene, clinical significance, review status, conditions and accessions."),
    ("cosmic_gene", "Returns COSMIC mutations in a gene as records {id, gene, cds, aa, primary_site, mutation_type, count}; needs the COSMIC_API_KEY environment variable."),
    ("datasets_gene", "Looks up a gene symbol in NCBI Datasets for a taxon (default human) and returns records {gene_id, symbol, description, taxname, chromosome, gene_type}."),
    ("discord", "Posts a message (Str, or a record with title, status, message and fields) to a Discord webhook given first or in DISCORD_WEBHOOK, retrying once on a non-2xx answer, and returns nil."),
    ("email", "Sends an email over SMTP using SMTP_HOST, SMTP_PORT (default 587), SMTP_USER, SMTP_PASS and SMTP_FROM, with a Str or record body, and returns nil; options {cc} (a Str or list) sends copies. Port 465 uses TLS from the start; any other port must offer STARTTLS, or email() fails before sending the password."),
    ("ensembl_gene", "Looks up an Ensembl gene ID (e.g. ENSG00000141510) and returns its symbol, description, species, biotype, chromosome, 1-based start and end, strand and canonical transcript."),
    ("ensembl_sequence", "Fetches the sequence of an Ensembl ID; type is genomic (default), cdna, cds or protein (cds and protein need a transcript ID), returned as {id, seq, molecule} with seq a Str."),
    ("ensembl_symbol", "Looks up a gene by species (e.g. homo_sapiens) and symbol in Ensembl and returns the same record as ensembl_gene, with 1-based start and end."),
    ("ensembl_vep", "Runs the Ensembl Variant Effect Predictor on a human HGVS notation and returns records {allele_string, most_severe_consequence, transcript_consequences}, each consequence {gene_id, transcript_id, impact, consequences}."),
    ("fetch_sra", "Looks up an SRA accession through NCBI E-utilities and returns {accession, title, platform, strategy, source, organism, total_runs, total_bases, download_cmd}, or an error field when nothing is found."),
    ("galaxy_categories", "Lists the Galaxy ToolShed tool categories as records {name, description}."),
    ("galaxy_popular", "Returns the `limit` (default 20) most-downloaded Galaxy ToolShed repositories as records {name, owner, description, downloads, approved, last_updated, url}."),
    ("galaxy_search", "Searches Galaxy ToolShed repositories and returns up to `limit` (default 25) records {name, owner, description, downloads, approved, last_updated, url}."),
    ("galaxy_tool", "Fetches one Galaxy ToolShed repository by owner and name and returns its description, download count, approval, URL and creation and update times."),
    ("geo_platforms", "Lists up to `max` (default 20) GEO platforms (GPL) for an organism as records {accession, title, organism, technology, n_samples}."),
    ("geo_samples", "Lists up to `max` (default 50) samples (GSM) of a GEO series as records {accession, title, source, organism, characteristics}."),
    ("geo_search", "Searches GEO DataSets with free text and returns up to `max` (default 20) records {accession, title, summary, organism, n_samples, platform, pubmed_ids}."),
    ("geo_series", "Fetches a GEO series by accession (e.g. GSE12345) and returns its title, summary, organism, sample count, platform and PubMed IDs; errors if no series matches."),
    ("gnomad_freq", "Queries myvariant.info for a variant ID and returns its gene, ref and alt alleles and gnomAD genome and exome allele frequencies; fields are nil when there is no hit."),
    ("gnomad_gene", "Returns every gnomAD variant in a gene symbol (GRCh38) for a dataset (default gnomad_r4) as {gene_id, gene_name, variants}, each variant the record gnomad_variant returns."),
    ("gnomad_populations", "Returns per-population allele frequencies of a gnomAD variant (chrom-pos-ref-alt, e.g. 1-55516888-G-GA) as records {population, af, ac, an, n_homozygotes}; dataset defaults to gnomad_r4."),
    ("gnomad_variant", "Fetches a gnomAD variant by chrom-pos-ref-alt ID (e.g. 1-55516888-G-GA) and returns its allele frequency, counts, homozygote count, consequence and LoF call; dataset defaults to gnomad_r4."),
    ("go_ancestors", "Returns every ancestor of a GO term from QuickGO as records {id, name, aspect, definition, is_obsolete}."),
    ("go_annotations", "Returns up to `limit` (default 25) QuickGO annotations for a gene product (UniProt accession, or a human symbol resolved to its reviewed UniProt entry) as records {go_id, go_name, aspect, evidence, gene_product_id}."),
    ("go_children", "Returns the direct children of a GO term from QuickGO as records {id, name, aspect, definition, is_obsolete}."),
    ("go_descendants", "Returns every descendant of a GO term from QuickGO as records {id, name, aspect, definition, is_obsolete}."),
    ("go_parents", "Returns the direct parents of a GO term from QuickGO as records {id, name, aspect, definition, is_obsolete}."),
    ("go_term", "Looks up a GO term by ID (e.g. GO:0008150) in QuickGO and returns its name, aspect, definition and whether it is obsolete."),
    ("gtex_eqtls", "Returns significant GTEx single-tissue eQTLs for a gene (versioned GENCODE ID) in a tissue (e.g. Whole_Blood) as records {gencode_id, gene_symbol, tissue_id, variant_id, rs_id, chr, pos, nes, p_value, q_value}."),
    ("gtex_expression", "Returns the median TPM of a gene in every GTEx tissue as records {gencode_id, gene_symbol, tissue_id, median, unit, dataset_id}; a symbol or unversioned Ensembl ID is resolved to its GENCODE ID first."),
    ("gtex_tissues", "Lists the GTEx tissues as records {tissue_id, tissue_name, tissue_site, sample_count, color_hex}."),
    ("gtex_top_tissues", "Returns the `n` (default 10) GTEx tissues with the highest median TPM for a gene, highest first, as records {gencode_id, gene_symbol, tissue_id, median, unit, dataset_id}."),
    ("http_get", "Sends an HTTP GET with an optional headers record and returns {status, body, headers}; a 4xx or 5xx response is raised as an error."),
    ("http_post", "Sends an HTTP POST with a string body and an optional headers record and returns {status, body, headers}; a 4xx or 5xx response is raised as an error."),
    ("kegg_find", "Searches a KEGG database (e.g. genes, pathway, compound) for a keyword and returns records {id, description}."),
    ("kegg_get", "Fetches a KEGG entry (e.g. hsa:7157 or hsa05200) and returns its flat-file text."),
    ("kegg_link", "Returns KEGG cross-references from a source entry or database (e.g. hsa:7157) to a target database (e.g. pathway) as records {source, target}."),
    ("liftover", "Maps a human region between assemblies with the Ensembl REST map endpoint (1-based coordinates) and returns {input_chrom, input_start, input_end, mapped_chrom, mapped_start, mapped_end, strand, from_build, to_build}, or an error field."),
    ("ncbi_fetch", "Fetches NCBI records by ID (Str, Int or list) from a database with efetch and returns the raw text; rettype defaults to fasta for nucleotide and protein, abstract for pubmed, xml otherwise."),
    ("ncbi_gene", "Searches NCBI Gene (a bare symbol is tried as a human symbol first); one hit gives {id, symbol, name, description, organism, chromosome, location, summary}, otherwise a list of up to `max` (default 10) Gene IDs."),
    ("ncbi_pubmed", "Searches PubMed and returns up to `max` (default 10) matching PMIDs as strings."),
    ("ncbi_search", "Runs an NCBI E-utilities esearch on a database (gene, nucleotide, pubmed, ...) and returns up to `max` (default 20) matching IDs as strings."),
    ("ncbi_sequence", "Fetches a nucleotide record by accession or ID from NCBI and returns it as FASTA text."),
    ("ncbi_summary", "Returns NCBI esummary document summaries for one ID or a list of IDs in a database, one record per ID holding uid and every field NCBI sends."),
    ("nfcore_info", "Fetches an nf-core pipeline's GitHub repository details: description, stars, URL, SPDX license, topics, open issue count and creation and update times."),
    ("nfcore_list", "Lists the non-archived nf-core pipelines sorted by stars (default), name or release (newest first) as records {name, description, stars, topics, latest_release}; limit 0 (default) returns all."),
    ("nfcore_params", "Reads an nf-core pipeline's nextflow_schema.json and returns a record mapping each parameter group to a list of {name, type, description, default}, or the raw schema if it has no definitions."),
    ("nfcore_releases", "Returns every GitHub release of an nf-core pipeline, newest first, as records {tag, published_at}."),
    ("nfcore_search", "Returns nf-core pipelines whose name, description or topics contain the query (case-insensitive), most stars first, as records {name, description, stars, topics, latest_release}; limit 0 (default) returns all."),
    ("notify", "Sends a message through the provider named in BIOLANG_NOTIFY (slack, teams, telegram, discord or email) and returns nil; with BIOLANG_NOTIFY unset it prints [notify] and the message to stderr."),
    ("ot_associations", "Returns up to `max` (default 20) Open Targets disease associations for a target (Ensembl gene ID), highest score first, as records {disease_id, disease_name, score, datatypes_score}."),
    ("ot_drugs", "Returns known drugs for an Open Targets target (Ensembl gene ID) as records {id, name, molecule_type, max_phase, max_stage, indication}; max_phase is 0-4 with approval counted as 4."),
    ("ot_safety", "Returns the Open Targets safety liabilities of a target (Ensembl gene ID) as records {event, effects, sources}."),
    ("ot_target", "Fetches an Open Targets target by Ensembl gene ID (e.g. ENSG00000141510) and returns its approved symbol and name, biotype, chromosome and description."),
    ("paper_score", "Takes a PMID (Int or digit string) or a search query (top hit used; db defaults to pubmed) and returns the paper's metadata plus quality_indicators, the study-design keywords found in its title and publication types."),
    ("pdb_chains", "Returns one record per polymer entity of a PDB entry, {entity_id, description, entity_type, polymer_type, chains, sequence}, where chains lists the author chain IDs that are copies of it."),
    ("pdb_entity", "Fetches one polymer entity of a PDB entry by number and returns its description, entity and polymer type, author chain IDs and one-letter sequence."),
    ("pdb_entry", "Fetches an RCSB PDB entry (e.g. 4HHB) and returns its title, experimental method, resolution in angstroms (nil if none), release date and source organism."),
    ("pdb_search", "Runs an RCSB full-text search over experimental structures and returns up to 25 matching PDB IDs; an empty list when nothing matches."),
    ("pdb_sequence", "Returns the sequence of a PDB polymer entity typed by its polymer: Protein, DNA or RNA, or a Str for a DNA/RNA hybrid; errors if the entity has no sequence."),
    ("pubmed_abstract", "Fetches a PubMed record with efetch (rettype abstract) and returns it as plain text: citation, title, authors and abstract."),
    ("pubmed_search", "Searches PubMed and returns {count, ids}: the total number of hits and up to `max` (default 10) PMIDs as strings."),
    ("reactome_pathways", "Returns the lowest-level Reactome pathways a gene (symbol, UniProt accession or Ensembl gene ID) maps to in a species (default Homo sapiens) as records {id, name, species}."),
    ("reactome_search", "Searches Reactome by text and returns records {id, name, schema_class, species}, with the highlight markup stripped from names."),
    ("resolve", "Resolves a gene symbol, NCBI Gene ID, RefSeq, Ensembl or UniProt ID through NCBI, Ensembl or UniProt (chosen from the ID or by database) and returns a record with input, type, symbol, name and database-specific IDs."),
    ("slack", "Posts a message to a Slack incoming webhook given first or in SLACK_WEBHOOK; a record with title, status, message and fields becomes Block Kit sections. Returns nil."),
    ("string_enrichment", "Runs STRING functional enrichment on a list of protein identifiers for an NCBI taxon ID (e.g. 9606) and returns records {category, term, description, gene_count, p_value, fdr}."),
    ("string_network", "Returns the STRING interactions among a list of protein identifiers for an NCBI taxon ID (e.g. 9606) as records {protein_a, protein_b, score}, score being the combined score from 0 to 1."),
    ("teams", "Posts a message to a Microsoft Teams webhook given first or in TEAMS_WEBHOOK as a MessageCard, a record's fields becoming facts, and returns nil."),
    ("telegram", "Sends a Markdown message through the Telegram Bot API; with one or two arguments the token (and chat ID) come from TELEGRAM_BOT_TOKEN and TELEGRAM_CHAT_ID. Returns nil."),
    ("ucsc_genomes", "Lists the UCSC Genome Browser assemblies as records {name, description, organism}."),
    ("ucsc_sequence", "Returns the DNA of a region (e.g. hg38, chr1, 1000000, 1000100) from the UCSC API as a Str; start is 0-based and end exclusive, the UCSC convention."),
    ("ucsc_tracks", "Lists the annotation tracks of a UCSC assembly, sorted by name, as records {name, short_label, long_label, type}."),
    ("uniprot_entry", "Fetches a UniProtKB entry by accession (e.g. P04637) and returns its protein name, organism, sequence length, gene names and function text."),
    ("uniprot_fasta", "Fetches a UniProtKB entry by accession and returns it as FASTA text."),
    ("uniprot_features", "Returns the sequence features (domains, sites, regions, ...) of a UniProtKB entry as records {type, location, description}, location being a 1-based start..end string."),
    ("uniprot_go", "Returns the GO cross-references of a UniProtKB entry as records {id, term, aspect}."),
    ("uniprot_search", "Searches UniProtKB with a query (e.g. gene:TP53 AND organism_id:9606) and returns up to `limit` (default 10) records {accession, name, organism, sequence_length, gene_names, function}."),
    // Containers
    ("biocontainers_info", "Fetches a BioContainers tool from Quay and returns its name, description, organization, aliases and versions (each {version, images}, highest version first), plus version_count, latest_version and latest_image."),
    ("biocontainers_popular", "Returns up to `limit` (default 20) BioContainers tools ranked by Quay popularity as records {name, description, organization, version_count, latest_version, latest_image}; the version fields are nil because the listing does not fetch versions."),
    ("biocontainers_search", "Searches BioContainers tools on Quay by name and returns up to `limit` (default 25) records {name, description, organization, version_count, latest_version, latest_image}; the version fields are nil because search does not fetch versions."),
    ("biocontainers_versions", "Returns every image tag of a BioContainers tool, highest version first, as records {version, images} where images lists full URIs such as quay.io/biocontainers/samtools:1.19."),
    ("container_available", "Detects the first working container runtime (docker, podman, singularity, apptainer) and returns {runtime, version, image_dir}; runtime is nil when none is installed."),
    ("container_pull", "Pulls a container image with the detected runtime (singularity and apptainer into the image dir), showing progress on stderr, and returns {image, storage, hint}; errors if the pull fails."),
    ("container_run", "Runs a shell command in a container image with the detected runtime, mounting `mount` (default the current directory) at `workdir` (default /data) with `env` variables, and returns {stdout, stderr, exit_code}."),
    ("tool", "Resolves a BioContainers image for a tool name on Quay and runs a shell command in it as container_run does, returning {stdout, stderr, exit_code}."),
    ("tool_available", "Alias of container_available: returns {runtime, version, image_dir} for the first working container runtime, with runtime nil when none is installed."),
    ("tool_info", "Fetches a BioContainers tool from Quay and returns its description, URLs, pulls (Quay's popularity score, not a download count) and versions as records {name, images}."),
    ("tool_list", "Lists the locally available container images as repository:tag strings (docker or podman) or cached .sif names (singularity or apptainer); errors when no runtime is found."),
    ("tool_popular", "Returns up to `limit` (default 20) BioContainers repositories from Quay, sorted by popularity score, as records {name, description, url, organization, pulls, versions}."),
    ("tool_pull", "Pulls quay.io/biocontainers/<name>:<version> (or the resolved image when no version is given) with the detected runtime and returns {image, storage, hint}."),
    ("tool_search", "Searches the BioContainers namespace on Quay and returns up to `limit` (default 10) records after skipping `offset`: {name, description, url, organization, pulls, versions}, ordered by sort (name, pulls or popularity) and order."),
    // Coordinates
    ("add_chr", "Returns a chromosome name with a chr prefix added unless it already starts with chr (1 gives chr1); an Interval gets its chrom prefixed, and a table its chrom, chr or seqid column."),
    ("bulk_overlaps", "Returns the total number of overlaps between an interval_tree and all rows of a query table with chrom, start and end columns (half-open: start < query end and end > query start); warns once on a chr-naming mismatch."),
    ("center_interval", "Returns each interval record replaced by a 2-base interval around its midpoint (start = mid - 1, end = mid + 1, mid = (start + end) / 2 rounded down); other fields are kept."),
    ("closest", "Returns table_a with a distance column: the distance between each interval's midpoint and the nearest midpoint in table_b on the same chromosome (nil if none), so overlapping intervals can be nonzero."),
    ("coord_bed", "Returns a copy of a record, or an Interval converted to a record with chrom, start, end and strand, tagged __coord_system bed (0-based half-open); the coordinates are not changed."),
    ("coord_check", "Returns true if two tagged records use the same coordinate base (both 0-based or both 1-based) or either is untagged; bed against vcf, gff or sam gives false."),
    ("coord_convert", "Returns a copy of a tagged record with start converted to to_system (bed, vcf, gff or sam) and the tag updated: 1-based to bed subtracts 1, bed to 1-based adds 1; end is unchanged and an untagged record counts as bed."),
    ("coord_gff", "Returns a copy of a record, or an Interval converted to a record with chrom, start, end and strand, tagged __coord_system gff (1-based closed); the coordinates are not changed."),
    ("coord_sam", "Returns a copy of a record, or an Interval converted to a record with chrom, start, end and strand, tagged __coord_system sam (1-based closed); the coordinates are not changed."),
    ("coord_system", "Returns the __coord_system tag of a record (bed, vcf, gff or sam), or unknown for an untagged record or any other value."),
    ("coord_vcf", "Returns a copy of a record, or an Interval converted to a record with chrom, start, end and strand, tagged __coord_system vcf (1-based closed); the coordinates are not changed."),
    ("count_overlaps", "Returns how many intervals of an interval_tree on chrom overlap the half-open range start-end (interval start < end and interval end > start); 0 for an unknown chrom."),
    ("coverage", "Returns a table of chrom, start, end and depth for each run of non-zero depth in an interval_tree; given a list of [start, end] pairs it instead prints an ASCII depth sparkline (chrom label and region optional) and returns nil."),
    ("extend_interval", "Returns interval records with start moved upstream and end moved downstream by the given bases, swapped for strand \"-\" so upstream stays 5'; start is clamped at 0 and other fields are kept."),
    ("flank", "Returns flanking intervals of size bases for an interval record or list of records: side \"left\", \"right\", \"5'\" or \"3'\" (strand-aware) gives one, \"both\" two; start is clamped at 0 and other fields are kept."),
    ("genomic_bins", "Splits each chromosome of a size map or list of {chrom, size} records into consecutive bins and returns a Table {chrom, start, end, bin_id}, 0-based half-open, the last bin clipped to the chromosome end."),
    ("intersect", "Returns the rows of table_a whose interval overlaps any interval in table_b (chrom or seqid, start, end; half-open overlap), unclipped; warns when chromosome naming or BED/GFF conventions differ."),
    ("interval_tree", "Indexes a table with chrom (or chr), start and end columns, or a list of Intervals or such records, into an interval_tree record for query_overlaps, count_overlaps, bulk_overlaps, query_nearest and coverage."),
    ("merge_intervals", "Returns a Table {chrom, start, end} with overlapping and book-ended intervals of the input merged per chromosome, sorted; other columns are dropped."),
    ("normalize_chrom", "Returns a chromosome name in UCSC style: any chr/Chr/CHR prefix becomes lowercase chr and MT becomes M (\"1\" gives chr1, \"MT\" gives chrM); an Interval gets its chrom normalized."),
    ("query_nearest", "Returns the k (default 1) rows of an interval_tree's table nearest to pos on chrom, closest first; an interval containing pos has distance 0, and an unknown chrom gives an empty table."),
    ("query_overlaps", "Returns the rows of an interval_tree's table on chrom that overlap the half-open range start-end (interval start < end and interval end > start)."),
    ("strip_chr", "Returns a chromosome name without a leading chr (chr1 gives 1); an Interval gets its chrom stripped, and a table its chrom, chr or seqid column."),
    ("subtract", "Returns the rows of table_a whose interval overlaps no interval in table_b; whole rows are dropped, not trimmed."),
    ("tile_genome", "Tiles each chromosome with windows of tile_size stepped by tile_size - overlap and returns a Table {chrom, start, end, bin_id}, 0-based half-open, tiles clipped at the chromosome end."),
    ("to_interval", "Returns an Interval from a record with chrom (or seqid), start, end and optional strand, or a list of Intervals from such a table; start and end are copied unchanged, with no BED/GFF conversion."),
    // Core
    ("assert", "Raises an AssertionFailed error carrying message when condition is falsy, otherwise does nothing; it is a statement, written assert condition, message with the message optional."),
    ("bool", "Returns the truthiness of a value: false for false, nil, 0, empty strings, lists and records, true for everything else."),
    ("compare", "Returns -1, 0 or 1 as a is less than, equal to or greater than b, for two numbers (Int and Float may mix) or two strings; other types raise an error."),
    ("config", "Returns the settings of the nearest .biolang/config.yaml (searched from the current directory upwards) as a record of its key: value lines, or one key's value (nil if absent); an empty record when there is no file."),
    ("debug", "Prints the value as [Type] value to stderr and returns it unchanged, so it can sit inside a pipe."),
    ("die", "Writes the message to stderr and ends the script with exit status 1, without a stack trace; in a browser or WASM session it raises an error instead."),
    ("doctor", "Checks the environment and returns a table (category, check, status, value, fix) covering container runtimes, the image cache, LLM and API keys, git, curl, wget and BIOLANG_PATH."),
    ("env", "Returns the value of an environment variable as a string, or nil if it is not set."),
    ("error", "Raises a runtime error with the message (a non-string is shown as text); it never returns, and try_call can catch it."),
    ("exit", "Ends the script immediately with the given exit status (default 0); in a browser or WASM session it raises an error instead."),
    ("float", "Converts an Int, a numeric string or a Bool (true is 1.0) to a Float; other values raise an error."),
    ("gen_float", "Returns a pseudo-random Float in [0, 1) from the runtime's xorshift generator."),
    ("gen_int", "Returns a pseudo-random Int from 0 to max, or from min to max, inclusive; a third seed argument makes the result deterministic."),
    ("gen_str", "Returns a pseudo-random string of lowercase letters, 10 long by default."),
    ("help", "Returns help text for a value: a user function's signature and doc comment, a builtin's name and argument count, or the type and value of anything else."),
    ("int", "Converts a Float (truncating toward zero), an integer string or a Bool to an Int; other values raise an error."),
    ("interop_status", "Returns which interpreters py() and r() would use: the python/python3 and Rscript command names found on PATH, or nil for a missing one."),
    ("into", "Converts a value to the named type: List, Set, Table (from a list of records), DNA or RNA (transcribing T and U), Protein, Str, Int, Float or Record; an unknown name or impossible conversion raises an error."),
    ("print", "Writes the values separated by spaces to standard output without a trailing newline and returns nil."),
    ("py", "Runs a Python snippet in a separate python process with the given records as variables (passed as JSON, tables as lists of row dicts) and returns its last expression, or a variable named result."),
    ("r", "Runs an R snippet with Rscript, with the given records as variables (passed as JSON via jsonlite, lists of records as data frames), and returns the snippet's last value."),
    ("range", "Returns the integers from start (default 0) up to but not including end, stepping by step (default 1, may be negative; 0 is an error)."),
    ("run_param", "Returns the typed value passed as bl run --param NAME=VALUE, or default (nil if omitted) when the parameter was not given."),
    ("sleep", "Pauses the script for the given number of milliseconds and returns nil."),
    ("try_call", "Calls a zero-argument function and returns {ok, value, error}: ok true with its result, or ok false with the error message as a string, instead of raising."),
    // Data
    ("add_edge", "Returns a copy of the graph with an edge between node ids from and to appended, creating missing nodes; fields of attrs, such as weight, are stored on the edge."),
    ("add_node", "Returns a copy of the graph with node id added, or its attributes replaced, using attrs (default an empty record)."),
    ("connected_components", "Returns the graph's connected components as lists of node ids, ignoring edge direction."),
    ("degree", "Returns the number of edges at a node; in a directed graph only outgoing edges are counted."),
    ("edge_count", "Returns the number of edges in a graph."),
    ("edges", "Returns a graph's edges as a table with from, to and weight (1.0 when the edge has none)."),
    ("eulerian_cycle", "Returns an Eulerian cycle (first node repeated at the end) through a directed graph given as a record of node to target list, starting at start if given; errors when no cycle exists."),
    ("eulerian_path", "Returns an Eulerian path as node names through a directed graph given as a record of node to target list; errors when no such path exists."),
    ("graph", "Creates an empty graph value; pass true or {directed: true} for a directed graph."),
    ("has_edge", "Returns true when the graph stores an edge from node from to node to."),
    ("has_node", "Returns true when the graph contains node id."),
    ("json_keys", "Returns the keys of a record or map, or of the top-level object in a JSON string, in their stored order."),
    ("json_parse", "Parses a JSON string into BioLang values: objects become records, arrays lists, null nil, and numbers Int or Float."),
    ("json_pretty", "Returns indented JSON text for a value, or re-indents a JSON string; tables become arrays of row objects."),
    ("json_stringify", "Serializes a value to JSON text, indented over several lines; tables become arrays of row objects, matrices arrays of rows without their names, and sequences strings."),
    ("neighbors", "Returns the sorted, unique ids adjacent to a node; in a directed graph only its successors."),
    ("node_attr", "Returns a node's attribute record, or nil when the node is absent."),
    ("node_count", "Returns the number of nodes in a graph."),
    ("nodes", "Returns the graph's node ids, sorted."),
    ("parse_json", "Returns the value a JSON string encodes: objects become records, arrays lists, null nil, and numbers Int or Float. Errors on invalid JSON."),
    ("read_json", "Reads a JSON file, also one compressed as .gz, and returns its contents as BioLang values (objects as records, arrays as lists)."),
    ("remove_edge", "Returns a copy of the graph with the first edge stored as from, to removed."),
    ("remove_node", "Returns a copy of the graph without node id and every edge that touches it."),
    ("shortest_path", "Returns the node ids along a fewest-edges path from node from to node to (breadth-first, edge weights ignored), or nil when to is unreachable."),
    ("sql", "Runs a SQL statement on a SQLite handle with ? placeholders bound from params (a list or one value); SELECT, WITH, PRAGMA and EXPLAIN return a Table, other statements the number of rows changed."),
    ("sql_close", "Returns nil; a no-op kept for clarity, since the connection closes when the last reference to the handle goes away."),
    ("sql_insert", "Inserts the rows of a Table or a list of records into an existing SQLite table in one transaction and returns the number of rows inserted."),
    ("sql_schema", "Returns the columns of a SQLite table as a Table with cid, name, type, notnull and pk."),
    ("sql_tables", "Returns the names of the tables in a SQLite database, sorted."),
    ("sqlite", "Opens or creates a SQLite database file (in memory when no path is given) in WAL mode and returns a handle, a value of type Database, for sql() and friends."),
    ("subgraph", "Returns the subgraph induced by the listed node ids: those nodes and the edges between them."),
    ("topological_sort", "Returns node ids in topological order (Kahn's algorithm, ties broken alphabetically), treating edges as directed; returns an empty list when the graph has a cycle."),
    ("write_json", "Writes a value to a file as indented JSON and returns nil; tables become arrays of row objects. A name ending in .gz is compressed."),
    // Date/Time
    ("date_add", "Add an amount of a unit to a date. Years and months move along the calendar, so 2024-01-31 plus one month is 2024-02-29; weeks, days, hours, minutes and seconds add exact time."),
    ("date_diff", "Returns date1 minus date2 as a whole number of \"days\", \"hours\", \"minutes\" or \"seconds\", truncated toward zero; dates are ISO 8601 / RFC 3339 or YYYY-MM-DD strings."),
    ("date_format", "Formats an ISO 8601 / RFC 3339 date or YYYY-MM-DD string with a strftime pattern such as \"%d/%m/%Y %H:%M\" and returns the text; times are in UTC."),
    ("date_parse", "Parses text with a strftime pattern (date-only patterns give midnight) and returns it as an RFC 3339 UTC string such as 2024-03-05T00:00:00+00:00."),
    ("day", "Returns the day of the month (1-31) of an ISO 8601 / RFC 3339 date or YYYY-MM-DD string."),
    ("month", "Returns the month number (1-12) of an ISO 8601 / RFC 3339 date or YYYY-MM-DD string."),
    ("now", "Returns the current date and time in UTC as an RFC 3339 string with fractional seconds."),
    ("timestamp", "Returns the current Unix time in whole seconds since 1970-01-01 UTC."),
    ("timestamp_ms", "Returns the current Unix time in milliseconds since 1970-01-01 UTC."),
    ("weekday", "Returns the English weekday name (Monday ... Sunday) of an ISO 8601 / RFC 3339 date or YYYY-MM-DD string."),
    ("year", "Returns the year of an ISO 8601 / RFC 3339 date or YYYY-MM-DD string."),
    // Enrichment
    ("enrich", "Tests the genes for over-representation in each gene set (Map, Record or list of {name, genes}) with a hypergeometric test against a background of bg genes, returning term, overlap, p_value, fdr (BH) and genes sorted by p_value."),
    ("enrichment_score", "Returns the mean value of the gene-set members found in a gene-to-value record divided by the mean of all values; 0.0 when the overall mean is 0."),
    ("go_enrichment", "Tests gene symbols against a small built-in term set (GO_Biological_Process_2023 default; GO molecular function, cellular component or KEGG_2021_Human) and returns up to 20 {term_id, term, pvalue, adjusted_pvalue, overlap, genes}, offline."),
    ("gsea", "Runs preranked GSEA on a table with gene and score columns against gene sets (Map or list of {name, genes}) with 1000 permutations (fixed seed unless given), returning term, es, nes, p_value, fdr, leading_edge sorted by abs(nes). A score is compared with the shuffled ones of its own sign, so no p-value is below 1/1001; gsea_multilevel() gives small ones and set size limits."),
    ("gsea_multilevel", "Preranked GSEA whose small p-values are estimated, not cut off at one in the number of permutations: the adaptive multilevel split of fgsea (Korotkevich et al.). The ranking is a Table with gene and score columns (gene_col and score_col name others, such as score_col: \"stat\" for an nb_test result); the sets are a Map or a List of {name, genes}. `results` has term, size, es, nes, p_value, fdr, log2_error (standard error of log2 p) and leading_edge; `left_out` lists sets outside min_size (15) and max_size (500). Options also: weight (1; 0 for an unweighted walk), ties (\"together\" takes genes of equal score as one step, so their order does not matter; \"in_order\"), seed, permutations (1000), sample_size (101, higher for a smaller error), smallest_p (1e-50)."),
    ("running_enrichment", "The running sum of one gene set over a ranking, as numbers: es, at (genes passed at its furthest point), leading_edge, ranks of the set's genes and curve, a Table to plot. Options gene_col, score_col, weight and ties as in gsea_multilevel()."),
    ("gsea_plot", "Draws the running enrichment sum of one gene set, with the places of its genes and the scores of the ranking below it. Returns SVG text. Options gene_col, score_col, weight and ties as in gsea_multilevel(), and title, subtitle, caption, width, height, theme, palette, names, format (svg, html or ascii)."),
    ("parse_gmt", "Reads gene sets from GMT text, as read_gmt() does from a file: a Map of set name to genes."),
    ("gsea_score", "Returns the GSEA enrichment score of a gene set over a ranked gene list: the largest signed deviation of the running sum, between -1 and 1, with unweighted steps (+1/N_H per hit, -1/(N - N_H) per miss; set genes missing from the ranking are not counted)."),
    ("network_enrichment", "Tests whether a gene set is over-represented among the nodes of a graph (edge table) with a hypergeometric test and returns one row: overlap, set_size, network_size, background, pvalue, fold_enrichment."),
    ("ora", "Same as enrich: hypergeometric over-representation of the genes in each gene set against a background of bg genes, returning term, overlap, p_value, fdr (BH) and genes sorted by p_value."),
    ("pathway_enrichment", "Tests each pathway in a table with pathway and metabolite columns for over-representation of the given metabolite names (one-sided Fisher test) and returns pathway, n_pathway, n_hits, p_value sorted by p_value."),
    ("read_gmt", "Reads a GMT file into a Map from gene set name to its list of genes, skipping the description column. A file compressed as .gz is read too."),
    // Filesystem
    ("abs_path", "Returns the canonical absolute path of an existing file or directory, resolving symlinks and .. segments; errors if the path does not exist."),
    ("append_text", "Appends the text to the end of a file, creating the file if it does not exist, and returns nil; no newline is added."),
    ("basename", "Returns the last component of a path (file or directory name with its extension), or an empty string if there is none."),
    ("bgzip", "Compresses the file at input into a BGZF (blocked gzip) file at output, which tabix and index_file can index, and returns the output path."),
    ("copy_file", "Copies the file at src to dst, overwriting dst if it exists, and returns dst."),
    ("cwd", "Returns the current working directory as an absolute path."),
    ("dirname", "Returns the parent directory part of a path, or an empty string if the path has no parent."),
    ("extension", "Returns the last extension of a path without the dot (\"gz\" for reads.fastq.gz), or an empty string if there is none."),
    ("file_exists", "Returns true if a file or directory exists at the path."),
    ("file_size", "Returns the size of a file in bytes; errors if the path does not exist."),
    ("glob", "Returns the paths matching a shell glob pattern such as data/*.fastq.gz or **/*.bed, in sorted order; an empty list if nothing matches."),
    ("gunzip", "Decompresses the gzip or BGZF file at input into output (up to 2 GB) and returns the output path."),
    ("gzip", "Compresses the file at input with plain gzip into output and returns the output path; use bgzip for files that need an index."),
    ("is_dir", "Returns true if the path exists and is a directory."),
    ("is_file", "Returns true if the path exists and is a regular file."),
    ("list_dir", "Returns one record per entry in a directory with its name (not the full path), size in bytes and is_dir flag, in the order the file system reports them."),
    ("mkdir", "Creates a directory and any missing parent directories, and returns nil; does nothing if it already exists."),
    ("path_join", "Joins two or more path segments with the platform separator and returns the path; an absolute later segment replaces what came before."),
    ("read_lines", "Reads a text file and returns its lines as a list of strings, without line endings (handles both LF and CRLF). A file compressed as .gz is read too."),
    ("read_pdf", "Returns the text extracted from a .pdf file; a missing file, another extension or an unparseable PDF is an error. Native builds only."),
    ("read_text", "Returns the whole contents of a text file as a string, decompressed when its name ends in .gz."),
    ("remove", "Deletes a file, or a directory with everything in it, and returns nil; errors if the path does not exist."),
    ("remove_dir", "Deletes a directory and returns nil; it must be empty unless recursive is true, and errors if the path is not a directory."),
    ("rename_file", "Moves or renames the file or directory at src to dst and returns dst."),
    ("temp_dir", "Creates a new empty directory with a unique bl_<nanoseconds> name under the system temp directory and returns its path; it is not removed automatically."),
    ("temp_file", "Creates a new empty file with a unique bl_<nanoseconds> name under the system temp directory and returns its path; it is not removed automatically."),
    ("unzip", "Extracts a zip archive into dest (created if needed) and returns the paths written; with prefix only members whose name starts with it; every file lands under its base name, flattening folders."),
    ("write_html", "Writes the value as a standalone HTML document (as to_html) to a file and returns the path."),
    ("write_lines", "Writes each list item on its own line (values are converted to text) to a file, replacing its contents, and returns nil; every line ends in a newline, the last one too."),
    ("write_markdown", "Writes the value as Markdown (as to_markdown) to a file and returns the path."),
    ("write_text", "Writes the string to a file, creating it or replacing its contents, and returns nil."),
    // Hashing/Encoding
    ("base64_decode", "Decodes standard (padded) Base64 text and returns it as a UTF-8 string; errors on invalid Base64 or non-UTF-8 bytes."),
    ("base64_encode", "Returns the standard (padded) Base64 encoding of a string's UTF-8 bytes."),
    ("crc32", "Returns the CRC-32 checksum of a string's UTF-8 bytes as a non-negative integer."),
    ("hmac_sha256", "Returns the HMAC-SHA256 of the data string under the key string as lowercase hex."),
    ("md5", "Returns the MD5 digest of a string's UTF-8 bytes as 32 lowercase hex characters."),
    ("sha1", "Returns the SHA-1 digest of a string's UTF-8 bytes as 40 lowercase hex characters."),
    ("sha256", "Returns the SHA-256 digest of a string's UTF-8 bytes as 64 lowercase hex characters."),
    ("sha512", "Returns the SHA-512 digest of a string's UTF-8 bytes as 128 lowercase hex characters."),
    ("sketch", "Returns a MinHash sketch of a string or sequence: the n smallest distinct hashes of its uppercased k-mers (k=21, n=1000 by default); empty if the sequence is shorter than k."),
    ("sketch_dist", "Returns the Jaccard distance (1 - shared/union, 0 identical to 1 disjoint) between two MinHash sketches from sketch()."),
    ("verify_checksum", "Hashes a file and returns true if it matches the expected hex digest, picking MD5, SHA-1, SHA-256 or SHA-512 from the digest length (case-insensitive)."),
    // Higher-order
    ("all", "Returns true if fn returns a truthy value for every element of the list (true for an empty list), stopping at the first falsy result."),
    ("any", "Returns true if fn returns a truthy value for at least one element of the list (false for an empty list), stopping at the first match."),
    ("await_all", "Resolves a list of futures (results of calling async functions) on parallel threads and returns their values in the same order; items that are not futures pass through unchanged."),
    ("bench", "Calls fn iterations times with args (a list of arguments, or a single non-list argument) and returns the mean, min and max wall time per call in nanoseconds."),
    ("case_when", "Returns the value paired with the first truthy predicate in (predicate, value) pairs, or nil if none holds; a function predicate is called with the subject, given as an extra leading argument or by a pipe."),
    ("count_if", "Returns how many elements of a list or stream fn returns a truthy value for; a stream is consumed."),
    ("find", "Returns the first element of the list for which fn returns a truthy value, or nil if none does."),
    ("find_index", "Returns the 0-based index of the first element for which fn returns a truthy value, or -1 if none does."),
    ("flat_map", "Calls fn on each list element, table row (as a record) or stream item and joins the results one level deep: lists are spliced in, tables add their rows as records; a stream gives a lazy stream."),
    ("group_apply", "Groups table rows, or a list of records, by the key column and returns a list of fn(key, rows) results, one per group; key is passed as text and group order is not fixed."),
    ("memoize", "A copy of a function that remembers its result for each set of arguments and returns it instead of running again."),
    ("none", "Returns true if the predicate is false for every element of the list (true for an empty list)."),
    ("once", "A copy of a function that runs on its first call and returns that first result on every later call."),
    ("par_filter", "Returns the elements of a list for which the predicate is true, evaluating it in parallel threads over chunks of the list; order is preserved."),
    ("par_map", "Returns the results of applying the function to each element, evaluated in parallel threads over chunks of the list; order is preserved."),
    ("partition", "Returns a two-element list: the elements for which the predicate is true, then the rest, each in original order."),
    ("pipe_fuse", "Each item of a list through every function given, in turn, in one pass: the same as mapping with each, without the lists between."),
    ("prop_test", "Returns {passed: true, iterations} if property_fn holds for generator_fn(i) with i from 0 to iterations-1, else {passed: false, iteration, failing_input} for the first failure."),
    ("scan", "Returns the running accumulations of fn(acc, item) starting from initial, one per element: a list for a list, a lazy stream for a stream; initial and fn may be given in either order."),
    ("scatter_by", "Returns a map from each key_fn result (as a string) to the list of elements with that key, in original order within each group."),
    ("take_while", "Returns the leading elements of the list for which the predicate is true, stopping at the first false."),
    ("time_it", "A copy of a function that reports how long each call took, on stderr, and returns the result unchanged."),
    ("where", "Cannot be called: where is a reserved word, so where(...) is a parse error; use filter instead."),
    // K-mers
    ("ani", "Returns the Jaccard similarity (0-1) of the two sequences' distinct 21-mer sets, a quick ANI proxy; 0.0 when either is shorter than 21 bases."),
    ("containment", "Returns the fraction of the query's distinct 21-mers that also occur in the reference (0-1); 0.0 when either is shorter than 21 bases."),
    ("kmer_canonical", "Returns the canonical form of a Kmer: whichever of the k-mer and its reverse complement sorts first."),
    ("kmer_decode", "Returns the bases of a 2-bit encoded Kmer as a string."),
    ("kmer_distinct", "Returns the number of distinct canonical k-mers in a sequence, list of sequences, table with a seq column, or stream of records; windows containing non-ACGT bases are skipped."),
    ("kmer_encode", "Returns the sequence as one 2-bit encoded Kmer when its length equals k, otherwise a list of every k-mer by sliding window (k up to 32; windows with non-ACGT bases are skipped)."),
    ("kmer_index", "Returns a record mapping each k-mer in the sequence to the list of its 0-based start positions; empty when k is 0 or longer than the sequence."),
    ("kmer_rc", "Returns the reverse complement of a Kmer."),
    ("kmer_spectrum", "Returns the k-mer frequency spectrum of a k-mer count table (its second column): for each occurrence count, how many k-mers occur that many times, sorted by frequency."),
    ("kmers", "Returns every overlapping k-mer of a DNA, RNA or protein sequence in order, duplicates included (step 1); empty when k is 0 or longer than the sequence. A plain Str is an error."),
    ("minimizers", "Returns the canonical minimizer k-mer of each window of w consecutive k-mers, with its 0-based position; consecutive windows sharing a minimizer give one entry."),
    // LLM
    ("chat", "Sends a message, with an optional context value appended (records, lists and tables are formatted as text), to the LLM chosen from environment variables (Anthropic, OpenAI, Ollama or OpenAI-compatible) and returns its reply."),
    ("chat_code", "Asks the configured LLM to write BioLang code for a description, with optional context, and returns only the generated code as a Str."),
    ("llm_models", "Returns the LLM setup detected from environment variables: configured, provider, model, base_url and the env_vars that select one; provider and model are nil and base_url absent when none is set."),
    // List
    ("binary_search", "Returns the 0-based index of a number in an ascending numeric list by binary search, or -1 when it is absent; an unsorted list gives a meaningless answer."),
    ("chunk", "Splits a list, table (as records), string or DNA, RNA or protein sequence into consecutive pieces of size items, the last one shorter if needed; sequences split into sequences of the same type."),
    ("contains", "Returns true if a list or set contains the item, a string contains the substring, or a map or record has the key."),
    ("difference", "Returns a Set of the elements of set1 that are not in set2; both arguments must be Sets (convert a list with set())."),
    ("drop", "Returns a list or table without its first n elements or rows (default 1)."),
    ("enumerate", "Returns a list of [index, value] pairs with 0-based indexes; a table yields its rows as records."),
    ("first", "Returns the first element of a list, the first row of a table as a record, or the next item of a stream (consuming it); nil when empty."),
    ("flatten", "Flattens one level of nesting: inner lists are spliced into the result and other elements kept as they are; a table yields its rows as records."),
    ("frequencies", "Returns a record counting how often each distinct item occurs in a list, table (by row) or stream, keyed by the item's display text."),
    ("intersection", "Returns a Set of the elements of set1 that are also in set2; both arguments must be Sets."),
    ("is_subset", "Returns true if every element of set a is also in set b; both arguments must be Sets."),
    ("is_superset", "Returns true if set a contains every element of set b; both arguments must be Sets."),
    ("jaccard", "Returns the Jaccard index of two lists treated as sets (shared distinct elements divided by all distinct elements, 0-1); elements compare by their printed form, and two empty lists give 0.0."),
    ("last", "Returns the last element of a list, the last row of a table as a record, or the last item of a stream (consuming it); nil when empty."),
    ("permutations", "Returns every ordering of a list as a list of lists (n! results); lists of more than 10 items are refused."),
    ("sample", "A random draw without replacement: n items of a list or n rows of a table, five when n is not given (the whole list when it is shorter). set_seed makes it repeatable."),
    ("set", "Returns a Set of the list's distinct elements in first-seen order; a Set is returned as is."),
    ("slice", "Returns the elements, characters, rows or residues from 0-based start up to but not including end (default the end); indexes past the end are clamped."),
    ("swap", "Returns a copy of the list with the items at 0-based positions i and j exchanged; an out-of-range index is an error."),
    ("symmetric_difference", "Returns a Set of the elements in exactly one of the two Sets."),
    ("tail", "Returns the last n elements of a list or rows of a table (default 5)."),
    ("take", "Returns the first n elements of a list or rows of a table, or the next n items of a stream as a list (consuming them)."),
    ("union", "Returns a Set of the elements in either Set, those of set1 first."),
    ("window", "Returns every run of size consecutive elements of a list, table rows (as records) or sequence (as subsequences), sliding by one; empty when size exceeds the length."),
    ("zip", "Returns a list of [a, b] pairs from two lists (tables become lists of row records), stopping at the shorter one."),
    // Map/Record
    ("has_key", "Returns true if the map or record has the given key."),
    ("keys", "Returns the keys of a map or record as a list of strings, sorted alphabetically."),
    ("remove_key", "Returns a copy of the map or record without the given key; a missing key leaves it unchanged."),
    ("values", "Returns the values of a map or record as a list, ordered by their keys sorted alphabetically."),
    // Math
    ("abs", "Returns the absolute value of a number, keeping its type (an Int stays Int, a Float stays Float)."),
    ("acos", "Returns the arc cosine of x in radians (NaN when x is outside -1 to 1)."),
    ("asin", "Returns the arc sine of x in radians (NaN when x is outside -1 to 1)."),
    ("atan", "Returns the arc tangent of x in radians, between -pi/2 and pi/2."),
    ("atan2", "Returns the angle in radians (-pi to pi) of the point (x, y), taking the quadrant from the signs of both arguments."),
    ("ceil", "Returns the smallest Int greater than or equal to x."),
    ("clamp", "Returns value limited to the range min to max, always as a Float."),
    ("cos", "Returns the cosine of an angle given in radians."),
    ("euler", "Returns Euler's number e (2.718281828...)."),
    ("exp", "Returns e raised to the power x."),
    ("floor", "Returns the largest Int less than or equal to x."),
    ("is_finite", "Returns true when a number is neither infinite nor NaN (always true for an Int)."),
    ("is_nan", "Returns true when a Float is NaN (always false for an Int)."),
    ("log", "Returns the natural logarithm of x (-inf at 0, NaN for negative x)."),
    ("log10", "Returns the base-10 logarithm of x (-inf at 0, NaN for negative x)."),
    ("log2", "Returns the base-2 logarithm of x (-inf at 0, NaN for negative x)."),
    ("max", "Returns the largest element of a list, or of the arguments when given several; Int and Float compare together and strings compare alphabetically. Errors when empty."),
    ("min", "Returns the smallest element of a list, or of the arguments when given several; Int and Float compare together and strings compare alphabetically. Errors when empty."),
    ("ode_solve", "Integrates dy/dt = f(t, y) with fixed-step RK4 from y0 over t_span [start, end] or [start, end, dt] (default 100 steps), returning times t and values y (one list per variable when y0 has several)."),
    ("pi", "Returns the constant pi (3.14159265...)."),
    ("pow", "Returns base raised to the power exponent, as a Float."),
    ("random", "Returns a pseudo-random Float in [0, 1); call set_seed first for a repeatable sequence."),
    ("random_int", "Returns a pseudo-random Int from lo up to but not including hi (lo must be less than hi); set_seed makes it repeatable."),
    ("sign", "Returns -1, 0 or 1 by the sign of x: an Int for an Int argument, a Float for a Float (NaN stays NaN)."),
    ("sin", "Returns the sine of an angle given in radians."),
    ("sqrt", "Returns the square root of x (NaN for negative x)."),
    ("tan", "Returns the tangent of an angle given in radians."),
    // Matrix
    ("col_means", "Returns the mean of each column of a Matrix."),
    ("col_sums", "Returns the sum of each column of a Matrix."),
    ("cor_matrix", "Returns the ncol x ncol Pearson correlation matrix between the columns of a Matrix, named after them on both sides."),
    ("cov_matrix", "Returns the ncol x ncol sample covariance matrix (n - 1 denominator) between the columns of a Matrix, named after them on both sides."),
    ("determinant", "Returns the determinant of a square Matrix (LU decomposition with partial pivoting)."),
    ("diag", "Builds a square Matrix with the given numbers on the diagonal and zeros elsewhere."),
    ("dim", "Returns the dimensions of a Matrix as [nrow, ncol]."),
    ("dist_matrix", "Returns the nrow x nrow pairwise distance matrix between the rows of a Matrix, with method 'euclidean' or 'manhattan'."),
    ("dot", "Returns the matrix product a x b of two matrices (columns of a must equal rows of b); same as mat_mul."),
    ("eigenvalues", "Computes the eigen-decomposition of a symmetric Matrix and returns values (largest first) and vectors as the columns of a Matrix; errors on non-symmetric input."),
    ("eye", "Returns an n x n identity Matrix."),
    ("inverse", "Returns the inverse of a square, non-singular Matrix."),
    ("mat_add", "Adds two matrices of the same shape element-wise and returns a Matrix."),
    ("mat_col", "Returns column j (0-based) of a Matrix as a list of floats."),
    ("mat_map", "Applies fn to every element of a Matrix and returns a Matrix of the results; fn must return a number."),
    ("mat_mul", "Returns the matrix product a x b of two matrices (columns of a must equal rows of b)."),
    ("mat_scale", "Multiplies every element of a Matrix by a number and returns a Matrix."),
    ("mat_sub", "Subtracts b from a element-wise (same shape) and returns a Matrix."),
    ("matrix", "Builds a dense Matrix from a list of equal-length numeric row lists."),
    ("matrix_at", "Returns the value at a 0-based row and column of a Matrix or SparseMatrix (as Float), a list of rows or a table (the stored value); errors when out of range."),
    ("matrix_from_table", "Builds a Matrix from the named columns of a table, one row per table row, keeping the column names; non-numeric cells become NaN."),
    ("matrix_to_table", "Converts a Matrix to a table of floats with its column names, or V1, V2, ... when it has none. to_table() keeps the row names too."),
    ("norm", "Returns the Frobenius norm of a Matrix (square root of the sum of squared elements)."),
    ("ones", "Returns an nrow x ncol Matrix filled with 1.0."),
    ("read_f64_matrix", "Reads a BLMATF64 binary file (8-byte magic, little-endian u64 row and column counts, then row-major f64 values) into a Matrix."),
    ("row", "Returns row i (0-based) of a Matrix as a list of floats."),
    ("row_means", "Returns the mean of each row of a Matrix."),
    ("row_sums", "Returns the sum of each row of a Matrix."),
    ("select_cols", "Returns the given 0-based columns, in order, of a Matrix, SparseMatrix or list of rows, keeping the input's kind; errors on an out-of-range index."),
    ("select_rows", "Returns the given 0-based rows, in order, of a table, SparseMatrix, Matrix or list of rows; tables and sparse matrices keep their type, dense matrices come back as a list of rows."),
    ("solve", "Solves the linear system a x = b for a square Matrix a and a list of numbers b, returning x."),
    ("svd", "Computes the singular value decomposition of a Matrix and returns u, the singular values d (largest first) and vt."),
    ("trace", "Returns the trace (sum of the diagonal) of a square Matrix."),
    ("transpose", "Returns the transpose of a Matrix."),
    ("zeros", "Returns an nrow x ncol Matrix of zeros."),
    // Plotting
    ("alignment_view", "Draws a multiple sequence alignment (from read_alignment or msa, a List of sequences or id/sequence records, or a Table) as coloured cells with a consensus row, up to 100 columns from 0-based `start`; `color_by` is nucleotide, protein or conservation. Returns SVG text."),
    ("bar_chart", "Prints a horizontal ASCII bar chart of a Record of numbers, a Table (label and value columns, default the first two), a List of numbers or records, or the first `limit` (20) items of a Stream, and returns nil."),
    ("boxplot", "Prints an ASCII box plot with n, mean, median, Q1, Q3 and outlier count for a List of numbers or each numeric column of a Table, and returns nil."),
    ("boxplot_data", "Computes box-plot geometry (n, quartiles, IQR, whiskers, outliers) for a List of numbers or each numeric column of a Table; `method` is type7 (default) or tukey and `coef` the whisker multiple (1.5)."),
    ("categorical_data", "Counts each distinct value of a List in first-seen order and returns a Record whose data Table has label, count and proportion; nil values are counted as missing."),
    ("circos", "Draws a circular genome plot from a Record {segments, links?, tracks?} or a segments Table (chrom, end/length), arcs sized by length, with bar/line/point/heatmap tracks and link ribbons. Returns SVG text; format \"spec\" returns a Record."),
    ("circos_plot", "Draws values (records or a Table with chrom/chr, start/pos, end and value/score) as one ring track around the chromosomes present, sized from built-in hg38 lengths; `track` is bar (default), scatter or line. Returns SVG text."),
    ("clustered_heatmap", "Draws a heatmap of a numeric Table (rows labelled by a gene/feature/name column) or Matrix, reordered by nearest-neighbour order or `order: \"hierarchical\"` with dendrograms. Cells carry their row, column and value as in heatmap(), with the same `names` option. `colors: \"rdylbu\"` takes pheatmap's red-yellow-blue colours; `colors` also takes heatmap()'s schemes (viridis, plasma, inferno, rdbu, blues, reds, greens; rdbu centred on zero when the values cross it); `colors` as a list of colours cuts the range into as many equal bins, as pheatmap's color does; `border: false` leaves the cell borders off, or `border` gives their colour; with `palette: \"ggplot\"` the column annotations' groups take ggplot's colours in sorted order; `row_labels_side: \"right\"` and `column_label_angle: 90` place the names as pheatmap does. Returns SVG text; format \"spec\" returns a Record."),
    ("cnv_plot", "Draws copy-number segments along the genome from a Table of chrom, start, end and log2ratio columns, marking gains above `gain_threshold` (0.2) and losses below `loss_threshold` (-0.2). Returns SVG text; format \"spec\" returns the plot spec Record."),
    ("coverage_track", "Draws a genome-browser coverage track for one chromosome from a Table or records with pos points or start/end intervals and a value/coverage/signal/score column, clipped to the region. Returns SVG text; format \"spec\" returns a Record."),
    ("density", "Draws Gaussian kernel density curves (Silverman bandwidth unless `bandwidth` is given) for a List of numbers or each numeric column of a Table, with a key naming the curves when there are several. Returns SVG text."),
    ("density_plot", "Draws a Gaussian kernel density curve for a List of numbers (Silverman bandwidth unless `bandwidth` is given). Returns SVG text."),
    ("dot_plot", "Draws a single-cell marker dot plot from a cells x genes matrix and one cluster label per cell: dot size is the fraction of cells expressing (> 0), colour the per-gene z-scored cluster mean. Returns SVG text; format \"spec\" returns a Record."),
    ("dotplot", "Prints a sequence dot-matrix of two sequences, marking windows of `window` (5) bases with at least `threshold` (3) matches, and returns nil; format \"svg\" returns SVG text instead."),
    ("ecdf_data", "Computes the empirical CDF of a List of numbers with ties merged; the data Table has row, x, count, cumulative, fraction_before and fraction."),
    ("ecdf_plot", "Draws the empirical cumulative distribution step curve of a List of numbers. Returns SVG text."),
    ("elbow_plot", "Draws a scree plot of variance explained per principal component from a List of ratios or the Record sc_pca() returns (explained_variance_ratio). Returns SVG text."),
    ("feature_plot", "Draws a 2-D embedding (the first of x/y, UMAP1/UMAP2, PC1/PC2 and tSNE1/tSNE2 that a Table or List of records has) coloured by the continuous `feature` column, or by a cluster column when none is given. Points carry their name, taken from `name_col`, `label_col` or a column such as cell or barcode, and their values, shown when the pointer rests on them; past 1000 points only those with the highest values do, and `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns a Record."),
    ("forest_plot", "Draws a forest plot of estimates with lower/upper intervals from a Table (label, estimate, lower, upper, optional weight) on a linear or log `scale` with a reference line (0, or 1 on log). Each row carries its label and interval, shown when the pointer rests on it (`names: false` for none). Returns SVG text; format \"spec\" returns a Record."),
    ("genome_track", "Draws genomic features (Table with start, end, optional chrom, name and strand) as strand-aware boxes packed into non-overlapping lanes, clipped to one region. Returns SVG text; format \"spec\" returns the plot spec Record."),
    ("heatmap", "Draws a colour-scaled heatmap of a Table, Matrix, List of Lists or List of records (viridis by default). Cells carry their row, column and value, shown when the pointer rests on them: up to 1000, after which the largest values; `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns a Record freezing order and colour domain."),
    ("heatmap_ascii", "Prints a character-shaded heatmap of a Table (a text column labels the rows), Matrix or List of Lists using `chars` (default \" ░▒▓█\") and returns nil."),
    ("hic_map", "Draws the upper triangle of a square contact Matrix or numeric Table as a heatmap with a linear colour scale over positive values. Returns SVG text."),
    ("hist", "Returns an ASCII histogram of a numeric list as text, with equal-width bins (10 by default) showing a bar and a count per bin."),
    ("histogram_data", "Bins a List of numbers and returns the bin geometry: a bins Table with left, right, count, density and cumulative counts; `breaks` takes a count, explicit edges or sturges/fd/scott, and `closed` picks left- or right-closed bins."),
    ("ideogram", "Draws chromosome ideograms on a shared scale from a cytoband Table (chrom, start, end, plus stain/gieStain and band/name), colouring bands by Giemsa stain. Returns SVG text; format \"spec\" returns the plot spec Record."),
    ("kaplan_meier", "With lists of times and events, returns Kaplan-Meier survival at each event time with Greenwood bounds (`interval`: plain or log); with a table (columns time, event, optional group) returns an SVG survival plot whose steps carry their group, time, survival and numbers, shown when the pointer rests on them (`names: false` for none)."),
    ("linear_fit_data", "Fits an ordinary least-squares line of y on x and returns slope, intercept and a data Table of fitted values with confidence and prediction bands (level `confidence`, 0.95) at each x or at the `at` values."),
    ("lollipop", "Draws a lollipop plot of mutations along a protein or sequence from a Table with position, count/height and optional label columns; `length` fixes the full sequence domain. Returns SVG text; format \"spec\" returns the plot spec Record."),
    ("dispersion_plot", "Draws how much each gene varies against its mean level from what nb_fit returns (or its genes table), as DESeq2's plotDispEsts does: each gene's own estimate in black, the fitted curve in red, the final value in blue, and circled the genes that kept their own; both axes are logarithmic. Genes without reads are left out. Returns SVG text."),
    ("ma_plot", "Draws an MA plot of log2 fold change (`m`, default log2fc) against mean expression (`a`, default baseMean, or the base_mean of `nb_test`) from a Table, marking |M| > 1; with `alpha` it draws as DESeq2's plotMA does, marking the genes whose adjusted p-value (`p`, default padj) is below alpha in blue, `y_limits` draws changes beyond them as triangles at the edge, and `x_scale: \"log10\"` shows the mean in counts. Points carry the gene, taken from `name_col` or a column such as gene, name or id, and its values, shown when the pointer rests on them: up to 1000, after which those that change most; `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns a Record."),
    ("manhattan", "Draws a Manhattan plot of -log10 p-values along the genome from a Table of chrom, pos and pvalue columns (chromosomes in first-seen order), with a significance line at `threshold` (5e-8). Points carry the variant, taken from `name_col` or a column such as snp, rsid or id, and its values, shown when the pointer rests on them: up to 1000, after which the highlighted and most significant; `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns the plot spec Record."),
    ("missingness_data", "Counts missing (nil or non-finite) cells per column and overall in a Table and returns full counts plus a down-sampled cell grid of at most `max_rows` (100) by `max_columns` (40) for display."),
    ("normal_qq_data", "Computes normal Q-Q geometry for a List of numbers: a data Table of probability (R ppoints), theoretical quantile and sorted sample, plus the quartile reference line intercept and slope."),
    ("oncoprint", "Draws a gene-by-sample mutation grid from a Table with sample, gene and optional type columns (missense, nonsense, frameshift, splice), in first-seen order, with the sample names below and a key of the mutation types; other types, or every type with `palette`, take palette colours. Returns SVG text."),
    ("pca_plot", "Runs PCA on the numeric columns of a Table or a Matrix and draws PC1 vs PC2 with percent variance on the axes, coloured by `color`; `precomputed: true` plots existing PC1/PC2 columns, with their shares of the variance on the axes when `pc1_variance_percent` and `pc2_variance_percent` give them. With `palette: \"ggplot\"` the groups take ggplot's colours in sorted order, as ggplot and DESeq2's plotPCA give them. Points carry their name, taken from `name_col` or a column such as sample or id, and their values, shown when the pointer rests on them; past 1000 points none does, and `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns a Record."),
    ("phylo_tree", "Draws a phylogenetic tree from a Newick Str, a tree table from nw_parse(), a List of them (side-by-side facets) or the node list neighbor_joining() returns. Returns SVG text."),
    ("plot_grid", "Arranges a List of plots (SVG strings or plot spec Records) into a multi-panel figure with panel tags and shared axis labels. `widths` and `heights` are weights for the columns and rows; `layout`, such as [\"AAB\", \"CCB\"], gives each panel its cells by letter (`.` for none); `legend: \"shared\"` takes the one legend of groups the panels have and draws it once. Plot spec Records are drawn to the shape of their cell. Returns SVG text; format \"spec\" returns a Record."),
    ("plot_spec", "Builds a renderer-neutral biolang.plot.spec/v1 Record (kind, data, domains, labels, provenance) for a scatter or line chart of a Table without drawing it; pass it to render_plot or save_svg."),
    ("qq_plot", "Draws a genetic Q-Q plot of observed vs expected -log10 p for a List of p-values in (0, 1], annotated with genomic inflation lambda GC; `envelope: true` adds an exact beta confidence band. Returns SVG text; format \"spec\" returns a Record."),
    ("quality_plot", "Prints per-position base quality as a sparkline with n/min/max/mean for a Phred+33 string or List of scores (or per-position medians for a List of reads) and returns nil; format \"svg\" returns SVG text instead."),
    ("rainfall", "Draws a rainfall plot of log10 distance to the previous mutation on the same chromosome, along the genome, from a Table of chrom and pos columns, to show mutation clusters (kataegis). Returns SVG text; format \"spec\" returns the plot spec Record."),
    ("render_plot", "Renders a biolang.plot.spec/v1 Record made by plot_spec or any plot's format \"spec\" output; `format` is svg (default), html, or ascii/unicode for a text terminal preview."),
    ("roc_curve", "Draws a ROC curve with AUC from a Table of score and 0/1 label columns (label >= 1 is positive), or from precomputed fpr and tpr columns. Returns SVG text; format \"spec\" returns a Record with thresholds and confusion counts."),
    ("sashimi", "Draws a sashimi plot of splice junction arcs labelled with read counts from a Table of start, end and count (optional chrom, strand), or a Record {junctions, coverage?} that adds a coverage track. Returns SVG text; format \"spec\" returns a Record."),
    ("save_plot", "Writes an SVG string, or a plot spec Record rendered to SVG, to a file and returns the path; profile \"publication\" embeds a font profile and width_mm/height_mm set the physical size."),
    ("save_pdf", "Writes an SVG string or plot spec Record to a one-page PDF and returns the path. Lines stay lines and text stays text, set in the same fonts as save_png(); the points of a plot drawn as an image stay an image. `width_mm` and `height_mm` set the page: one alone keeps the figure's shape, both fit the figure inside, and neither gives its size at 96 pixels to the inch. Native builds only."),
    ("save_png", "Rasterises an SVG string or plot spec Record to a PNG file and returns the path; `scale` (default 2) or `dpi` (dpi / 96) sets the resolution."),
    ("save_svg", "Writes an SVG string, or a plot spec Record rendered to SVG, to a file and returns the path; profile \"publication\" embeds a sans/serif/mono font profile and width_mm/height_mm (together) set the physical size."),
    ("sequence_logo", "Draws an information-content sequence logo (bits) from a List of equal-length aligned DNA, RNA or protein sequences; the alphabet is DNA if the first sequence is all ACGTU, else protein. Returns SVG text."),
    ("sparkline", "Returns a one-line sparkline of a List of numbers using the block characters ▁ to █, scaled between the minimum and maximum."),
    ("umap_plot", "Draws a 2-D embedding scatter (the first of x/y, UMAP1/UMAP2, PC1/PC2 and tSNE1/tSNE2 that a Table or List of records has), coloured by `color`/`color_col` or an auto-detected cluster/group/label/cell_type column. The axes are named by the columns drawn; x and y are named by the title, and stay x and y when that names no embedding. `xlab` and `ylab` name them yourself. Points carry their name, taken from `name_col`, `label_col` or a column such as cell or barcode, and their values, shown when the pointer rests on them; past 1000 points only the labelled ones do, and `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns a Record."),
    ("upset", "Draws an UpSet plot of exclusive intersection sizes, largest first, from at least 2 sets: a Record of named Lists or Sets, a Record of counts by region such as {a: 10, \"a&b\": 4}, or a Table of true/false columns (sets names them). Returns SVG text."),
    ("upset_plot", "Draws an UpSet plot as UpSetR does: intersection sizes over a matrix of the sets, smallest set at the top, with set-size bars. The sets are a Record of named Lists or Sets, a Record of counts by region as fromExpression takes them ({a: 10, \"a&b\": 4}), or a Table of true/false columns such as interval_membership gives (sets names them). order_by freq (default) or degree; min_size hides smaller intersections; text_scale enlarges the text. Returns SVG text."),
    ("variable_feature_plot", "Draws mean expression against dispersion per gene, highlighting the selected highly variable genes and labelling the top `label` (10), from a cells x genes matrix or a Table of mean, dispersion and gene. Returns SVG text."),
    ("venn", "Draws a Venn diagram of 2 to 4 sets with the count of each region: a Record of Lists or Sets, a Record of counts by region ({a: 10, \"a&b\": 4}), or a Table of true/false columns (sets names and orders them). fill, border and name_colors take a colour or a List with one per set, as VennDiagram's fill, col and cat.col; opacity, line_width, name_size and count_size. Returns SVG text."),
    ("violin", "Draws Gaussian KDE violins for a List of numbers or each numeric column of a Table (wide form). Returns SVG text; format \"spec\" returns a Record with the frozen KDE geometry."),
    ("violin_data", "Computes a Gaussian KDE for a List of numbers (bw.nrd0 bandwidth times `adjust`) and returns violin geometry: a data Table of x, density and scaled density at `points` grid points."),
    ("violin_plot", "Draws one Gaussian KDE violin per group from long-form data (a Table or List of records with value and group columns, or a List of numbers), trimmed to each group's range. Returns SVG text; format \"spec\" returns a Record."),
    ("volcano", "Draws a volcano plot of log2 fold change (`fc`, default log2fc) against -log10 p (`p`, default pvalue) from a Table with dashed `fc_threshold` (1) and `p_threshold` (0.05) lines. Points carry the gene, taken from `name_col` or a column such as gene, name or id, and its values, shown when the pointer rests on them: up to 1000, after which the most significant; `names` sets another number, true for all or false for none. Returns SVG text; format \"spec\" returns a Record."),
    ("volcano_plot", "Draws a volcano plot of log2 fold change (log2fc or log2FoldChange) against -log10 p (pvalue or padj) from a Table or List of records, colouring up/down hits past `fc_cutoff` (1) and `p_cutoff` (0.05) and labelling the top 10 genes. Points carry the gene, taken from `name_col` or a column such as gene, name or id, and its values, shown when the pointer rests on them: up to 1000, after which the most significant; `names` sets another number, true for all or false for none. Returns SVG text."),
    // Provenance
    ("checkpoint", "Saves the value as JSON to ~/.biolang/checkpoints/name.json, for resume_checkpoint to read back, and returns it unchanged. A name is letters, digits, -, _ and .; a write that fails is an error."),
    ("plan_backend", "Chooses a backend (native, tool, python or container) for a named capability such as cluster_leiden, prints a one-line note, appends it to .biolang/provenance.json, and returns the decision."),
    ("provenance", "Returns the __provenance record of a value made by with_provenance, or nil for any other value."),
    ("provenance_chain", "Returns the provenance records of a with_provenance value and its ancestors, following each record's parent field, newest first (at most 100)."),
    ("provenance_log", "Returns the backend decisions recorded by plan_backend() in .biolang/provenance.json under the working directory, each with ts, process_id, capability, backend, reason and warnings."),
    ("resume_checkpoint", "Returns the value saved by checkpoint(name) in ~/.biolang/checkpoints/name.json, or nil if there is no such checkpoint."),
    ("with_provenance", "Returns the value wrapped as {__value, __provenance}, where provenance is the meta record (or a string stored as operation) plus a UTC timestamp; a parent field links to an earlier wrapped value."),
    // Single-cell
    ("atac_batch_mixing", "Scores batch mixing in an embedding as the mean fraction of each cell's k-1 nearest Euclidean neighbours that come from another batch, with the random expectation 1 - sum(p^2) and their ratio."),
    ("atac_depth_cor", "Returns the Pearson correlation between each cell's total counts and each embedding component (all of them, or the first n_components), to spot depth-driven LSI components."),
    ("atac_detected_features", "Returns the 0-based column indices of features with a non-zero count in at least min_cells cells of a sparse cells x features matrix."),
    ("atac_fragment_qc", "Computes the Signac nucleosome signal per barcode from a fragments path or table (mononucleosomal 147-294 bp over nucleosome-free <147 bp fragments) with counts and an ECDF percentile; max_lines caps the fragments read."),
    ("atac_frip", "Returns the per-cell percentage of fragments in peaks (100 x peak_region_fragments / passed_filters), nil where passed_filters is 0."),
    ("atac_ngs101_qc", "Applies the fixed NGS101 scATAC cell filters (3000 < fragments < 100000, TSS > 2, FRiP > 15%, nucleosome signal < 4, blacklist ratio < 0.05) and returns keep flags, kept 0-based indices and per-filter failure counts."),
    ("atac_peak_qc", "Returns per-cell barcode, nCount_peaks, nFeature_peaks, blacklist_peak_counts and blacklist_ratio from a sparse cells x peaks matrix, counting peaks that overlap any blacklist interval."),
    ("atac_tfidf", "Applies Signac RunTFIDF method 1 to a sparse cells x peaks matrix: log1p(count / cell total x n_cells / peak total x scale_factor)."),
    ("atac_top_features", "Returns the 0-based column indices of features whose total count across cells is strictly greater than min_cutoff, as Signac FindTopFeatures does."),
    ("atac_tss_qc", "Computes Signac-compatible per-barcode TSS enrichment from fragment insertion sites around TSSs (table with position/tss or start/end/strand), returning centre and flank insertion counts, TSS.enrichment and TSS.percentile."),
    ("cca", "Runs Seurat-style canonical correlation analysis on two cells x genes matrices with the same genes (SVD of their cross-product) and returns per-cell canonical vectors u and v, raw vectors and singular values d; `k` sets the components (default 20)."),
    ("cell_cycle_score", "Scores each cell for the S-phase and G2/M gene columns (0-based indices) of a cells x genes matrix as scanpy's score_genes does: the set's mean expression less that of control genes, all other genes in the set genes' expression bins (25 bins). Phase is G1 when both scores are below 0, otherwise the larger (S on a tie); returns one record per cell."),
    ("cell_qc", "Computes per-cell QC on a cells x genes matrix (dense or sparse) and returns a table with cell_idx, total_counts, n_genes (detected) and pct_mito, the percent of counts in genes whose name starts with `mito_prefix` (default MT-; 0 without gene_names)."),
    ("diffusion_pseudotime", "Returns each cell's shortest-path distance from start_cell along a kNN edge list (records with source, target, distance, treated as undirected), or -1 for unreachable cells; the embedding only sets the number of cells."),
    ("doublet_score", "Scores each cell of a cells x genes count matrix (dense or sparse) for doublet likelihood as Scrublet does: n_simulated artificial doublets (sums of two different random cells, fixed seed, default 2 x cells), normalised and log1p, then the Scrublet likelihood (expected rate 0.1) from the share of artificial doublets among each cell's nearest neighbours in gene space; 0 to 1."),
    ("find_all_markers", "Finds marker genes for each cluster of a log-normalised cells x genes matrix with a Wilcoxon test against all other cells, using Seurat FindAllMarkers defaults (min_pct 0.01, logfc_threshold 0.1, return_thresh 0.01, Bonferroni p_adj); genes are named from `genes` or gene0, gene1, ..."),
    ("gene_activity", "Counts fragments overlapping each gene body, extended upstream of the strand-aware TSS, into a dense cells x genes matrix returned as a read_10x-style record; fragments is a fragments.tsv[.gz] path or a table."),
    ("gene_qc", "Computes per-gene QC on a cells x genes matrix (dense or sparse) and returns a table with gene_idx, n_cells (cells with a count above 0), mean_expression and pct_dropout."),
    ("harmony_integrate", "Corrects batch effects in a cells x dims embedding (e.g. PCA scores) with Harmony-style soft clustering and per-cluster ridge regression on one batch label per cell (theta 2, sigma 0.1, lambda 1, max_iter 10); returns a list of rows, or a Matrix with `compact: true`."),
    ("highly_variable_genes", "Returns the 0-based column indices of the n most variable genes (default 2000) of a cells x genes matrix, ranked by binned normalised dispersion (method 'dispersion', default) or by Seurat VST standardised variance (method 'vst')."),
    ("knn_graph", "Builds a k-nearest-neighbour graph over the rows of an embedding (Euclidean, k default 15) and returns one directed edge record per neighbour with 0-based source, target and distance."),
    ("leiden_cluster", "Clusters the rows of an embedding with Leiden community detection on a symmetrised kNN graph of k neighbours (edge weight 1/(1 + distance), resolution default 1.0); returns a 0-based cluster label per cell."),
    ("leiden_graph", "Runs Leiden community detection on an undirected edge list of records with source, target and weight (or distance, weighted 1/(1 + d)) over n_nodes nodes; returns a 0-based community label per node."),
    ("log1p_transform", "Applies ln(1 + x) to every value; a SparseMatrix stays sparse (stored values only), while a dense Matrix, list of rows or table comes back as a list of rows."),
    ("louvain_cluster", "Clusters the rows of an embedding with Louvain (10 restarts, resolution default 0.8 as in Seurat) on a symmetrised kNN graph of k neighbours; returns a 0-based cluster label per cell."),
    ("louvain_graph", "Runs Seurat-style Louvain community detection with n_start random restarts (default 10) on an undirected edge list (source, target, weight or distance) over n_nodes nodes, e.g. from snn_graph; returns a 0-based label per node."),
    ("lr_aggregate", "Sums lr_score results per sender, receiver and pathway using a table that maps ligand_idx and receptor_idx to pathway; returns a table with sender, receiver, pathway, total_score and n_pairs, highest total first."),
    ("lr_score", "Scores ligand-receptor signalling between labelled cell groups of a cells x genes matrix as mean ligand expression in the sender times mean receptor expression in the receiver for each [ligand_idx, receptor_idx] pair; returns sender, receiver, ligand_idx, receptor_idx, score rows above 0, highest first."),
    ("module_score", "Returns each cell's mean expression over the given 0-based gene columns of a cells x genes matrix (dense or sparse); an empty gene list gives 0."),
    ("normalize_total", "Scales each cell (row) so its counts sum to target (default 10000), leaving all-zero rows unchanged; a SparseMatrix stays sparse, dense input comes back as a list of rows."),
    ("peak_matrix", "Counts fragments (fragments.tsv[.gz] path or chrom/start/end/barcode table) overlapping each peak into a dense cells x peaks matrix returned as a read_10x-style record; barcodes fixes the cell order."),
    ("peak_matrix_sparse", "Counts fragments (fragments.tsv[.gz] path or chrom/start/end/barcode table) overlapping each peak into a sparse CSR cells x peaks matrix returned as a read_10x-style record; for genome-scale peak sets."),
    ("pseudobulk_aggregate", "Sums a cells x genes count matrix (dense or sparse) per cell-label and sample pair; returns a genes x groups table with one column per group, named label__sample and sorted by name."),
    ("read_10x", "Reads a 10x Genomics folder (barcodes, features or genes, matrix.mtx, optionally gzipped, or peaks.bed for ATAC) or a 10x .h5 file into a single-cell object with a dense cells x genes matrix; gene_column 1 uses feature IDs, 2 (default) symbols."),
    ("read_10x_sparse", "Reads a 10x Genomics folder (barcodes, features, matrix.mtx, optionally gzipped, or peaks.bed) or a 10x .h5 file into a single-cell object whose matrix is a cells x genes CSR SparseMatrix; gene_column 1 uses IDs, 2 (default) symbols."),
    ("read_anndata", "Reads an AnnData .zarr store (dense or CSR/CSC X, obs and var index) or an .h5ad file into a single-cell object; sparse X becomes a cells x genes SparseMatrix, dense X a list of rows."),
    ("reference_classify", "Labels each query cell by majority vote of its 5 most cosine-similar reference cells; both matrices are genes x cells with the same genes in order. Returns a table with cell, label and confidence (share of the 5 votes)."),
    ("sc_anchor_candidates", "Finds mutual nearest-neighbour pairs between two embeddings with the same columns (each among the other's k_anchor nearest, default 5) and returns them as candidate_anchors records with 0-based left and right, plus counts and settings."),
    ("sc_find_all_markers", "Alias of find_all_markers: per-cluster Wilcoxon marker genes from a log-normalised cells x genes matrix with Seurat defaults (min_pct 0.01, logfc_threshold 0.1, return_thresh 0.01, Bonferroni p_adj), one record per marker."),
    ("sc_find_anchors", "Finds Seurat 5-style integration anchors between two cells x features matrices: shared CCA (default) or reciprocal PCA space (reduction 'rpca'), mutual neighbours, filtering and shared-neighbour scoring; returns anchors (left, right, score, raw_score), embeddings and settings."),
    ("sc_integrate", "Removes batch effects by subtracting each batch's per-column mean from that batch's cells (rows), with one integer batch id per cell; returns the corrected matrix as a list of rows."),
    ("sc_integrate_anchors", "Corrects the query matrix toward the reference using an anchor set from sc_find_anchors with Seurat 5 anchor weighting; returns a Matrix of reference rows followed by corrected query rows, or a record with integrated_matrix and weights when return_details is true."),
    ("sc_merge_objects", "Concatenates the cells of two single-cell objects with identical genes (matrix, barcodes, obs, layers), sets batch_ids from the two labels (nil keeps existing batch_ids), drops derived results and resets assays, reductions and graphs."),
    ("sc_pca", "Runs PCA on a cells x genes matrix (dense or sparse) by block subspace iteration, finished by Lanczos where that is slow to settle, or Lanczos alone with solver 'lanczos'; returns scores, loadings, explained_variance, explained_variance_ratio, mean and convergence info. n_components defaults to 50, center to true."),
    ("sc_scale", "Z-scores each gene (column) of a cells x genes matrix using the sample standard deviation and clips results to plus or minus clip (default 10; nil disables clipping); returns a Matrix."),
    ("sc_sctransform", "Normalises a cells x genes count matrix with SCTransform (regularised negative binomial Pearson residuals, optional per-cell latent covariates); returns the residual Matrix, kept 0-based gene indices, ranked_genes and fit details. Genes seen in fewer than 5 cells are dropped."),
    ("sc_subset_cells", "Keeps the given 0-based cells of a single-cell object, subsetting matrices, per-cell lists, obs, layers, assays and reduction embeddings together; drops the knn graph and cell QC table and updates n_cells."),
    ("sc_subset_genes", "Keeps the given 0-based genes of a single-cell object (matrix, norm_matrix, genes, var, layers), drops results that depend on the gene set such as HVGs, PCA, clusters and UMAP, and updates n_genes."),
    ("sc_umap", "Computes a UMAP layout of the rows of an embedding (metric 'cosine' or 'euclidean', default cosine; n_neighbors 30, min_dist 0.3, n_components 2, seed 42); returns one coordinate row per cell as a list of lists."),
    ("sc_validate_object", "Checks a single-cell object's fields and axes (matrix shape, genes, barcodes, obs, var, layers, assays, reductions, graphs) and returns a report with ok, errors and warnings; strict true (or {strict: true}) raises an error instead when invalid."),
    ("snn_graph", "Builds a shared-nearest-neighbour graph over embedding rows: Jaccard overlap of each pair's k-neighbourhoods (self included, k default 15), dropping edges below prune (default 1/15); returns undirected edges with source, target and weight."),
    ("spatial_moransi", "Returns Moran's I spatial autocorrelation of one value per cell over a neighbour table with cell and neighbor columns (e.g. from spatial_neighbors) using binary weights; NaN when the values are constant."),
    ("spatial_neighbors", "Finds each spot's k nearest neighbours (default 6) by Euclidean distance from a table with x and y columns; returns a table with 0-based cell, neighbor and distance."),
    ("velocity_estimate", "Estimates RNA velocity from genes x cells spliced and unspliced matrices with a per-gene steady-state ratio: unspliced x (mean spliced / mean unspliced) - spliced; returns a genes x cells list of rows."),
    ("wnn_graph", "Builds a weighted-nearest-neighbour graph from two modalities' cells x dims matrices: each cell's modality weight is a softmax of negative mean kNN distance; an edge's weight mixes the neighbour's closeness in both modalities (the exponential kernel of Hao et al. 2021, 1 for the nearest cell) by those weights, and the k heaviest of either modality's k neighbours are kept; returns a table with cell, neighbor and weight."),
    ("write_anndata", "Writes a single-cell object's matrix (SparseMatrix as CSR, or a list of rows), genes and barcodes to an AnnData .zarr store and returns the path."),
    // Sparse matrix
    ("nnz", "Returns the number of stored non-zero entries in a SparseMatrix."),
    ("normalize_sparse", "Normalises a SparseMatrix: method 'log1p_cpm' gives ln(1 + value / column total x 1e6) and changes only the stored non-zero values; method 'scale' z-scores each row over all its columns, zeros included (sample SD, as R's scale()), so the zeros become negative and the result is mostly dense; a row with no spread becomes all zeros."),
    ("sparse_col_sums", "Returns the sum of each column of a SparseMatrix."),
    ("sparse_get", "Returns the value at 0-based row i and column j of a SparseMatrix, 0.0 for entries that are not stored."),
    ("sparse_matrix", "Builds a CSR SparseMatrix from nested dense row lists, from a record {rows, cols, vals, nrow, ncol} of triplets, or from nrow, ncol and a list of {row, col, val} records."),
    ("sparse_row_sums", "Returns the sum of each row of a SparseMatrix; with a list of 0-based column numbers, the sum over those columns only (a gene set's counts in each cell, such as the mitochondrial genes')."),
    ("sparse_row_nnz", "How many values in each row of a SparseMatrix are not zero: genes detected in each cell of a cells-by-genes matrix, as scanpy's n_genes_by_counts. A stored zero does not count."),
    ("sparse_col_nnz", "How many values in each column of a SparseMatrix are not zero: cells in which each gene is detected, as scanpy's n_cells_by_counts."),
    ("read_bcf", "Read a BCF file (the binary form of VCF, versions 2.1 and 2.2, as bcftools writes it) into the list of variants read_vcf gives for the same records. Each record is read as the VCF line bcftools view prints for it."),
    ("bcf", "The variants of a BCF file, as read_bcf gives them."),
    ("read_rds", "Read an object R saved with saveRDS (gzip or uncompressed; XDR or native binary; serialization versions 2 and 3): a data frame as a Table (character row names in a first column rownames), a matrix as a Table of its columns, a factor as its labels, a Date as YYYY-MM-DD and a POSIXct time as UTC text, NA as nil, a named list as a record. Environments, functions and S4 objects (SummarizedExperiment, Seurat) are refused with their class; bzip2, xz and ASCII files are refused with how to save them again."),
    ("read_rdata", "Read an .RData or .rda file (R's save()): a record of the objects it holds, by name, each read as read_rds reads one."),
    ("to_dense", "Converts a SparseMatrix to a dense Matrix, keeping row and column names."),
    ("to_sparse", "Converts a dense Matrix to a CSR SparseMatrix, keeping row and column names."),
    // Statistics
    ("ari", "Returns the adjusted Rand index between two equal-length cluster label lists (1 identical partitions, about 0 random agreement, can be negative); labels may be Int or Str."),
    ("bh_adjust", "Returns Benjamini-Hochberg (FDR) adjusted p-values in the original order, capped at 1; the same as p_adjust(p, \"bh\")."),
    ("bonferroni_adjust", "Returns Bonferroni-adjusted p-values: each p-value times the number of tests, capped at 1."),
    ("bootstrap_ci", "Returns a one-row table (mean, lower, upper, std_err) with a percentile bootstrap confidence interval for the mean; resampling uses a fixed seed so results repeat, and n_bootstrap is capped at 10000."),
    ("breslow_day_test", "Tests whether the odds ratio is the same across a list of 2x2 tables (strata); Tarone-adjusted by default, `tarone: false` reports the unadjusted Breslow-Day statistic."),
    ("chi_square", "Runs a chi-square goodness-of-fit test of observed against expected counts (df = k - 1); every expected count must be positive."),
    ("chi_square_contingency", "Runs a chi-square test of independence on a contingency table given as a list of rows; a 2x2 table gets Yates' continuity correction unless `correct: false`."),
    ("cumsum", "Returns the running total of a list of numbers, or a table with a new <column>_cumsum column computed within each {by} group; integers stay Int unless a Float appears."),
    ("genomic_inflation", "Returns the genomic inflation factor lambda: the median 1-df chi-square implied by the p-values divided by 0.4549, its expected value under the null (1.0 for an empty list)."),
    ("lm", "Ordinary least squares: lm(x, y) on numeric lists or lm(\"y ~ x1 + x2\", table). One number as predictor gives slope, intercept, r_squared, p_value, std_error; any other formula gives terms, coefficients, std_errors, t_values, p_values, r_squared, adj_r_squared, f_statistic and the references. In a formula a text column is categories and factor(x) makes a coded one so, a:b is an interaction, a * b both and their interaction, and - 1 leaves out the intercept, all coded as R codes them. Each category is compared with the first unless {reference: {col: level}} names another. A term that cannot be fitted is an error."),
    ("nls", "Fits model(x, params) to y by nonlinear least squares from the starting values in start (a record or list), returning the fitted parameters, standard errors, fitted values, residuals and RSS."),
    ("normalize", "Rescales a numeric list by method: zscore (mean 0, sample SD 1), minmax (0 to 1) or quantile (rank / (n - 1))."),
    ("p_adjust", "Adjusts a list of p-values for multiple testing with method bh (or fdr), by, bonferroni, holm, hochberg or hommel, keeping the original order."),
    ("pca", "Runs principal component analysis on a table or list of rows (samples by features), centred but not scaled, returning scores, loadings, explained variance and its share of the total; up to 50 components by default. A component's sign is arbitrary; BioLang turns each so its loadings sum to a positive number, and `{sign: \"loading\"}` (its largest loading positive, as scikit-learn 1.5 and later) or `{sign: \"score\"}` (its largest score positive, as scikit-learn before 1.5) follow other tools. R's prcomp has no rule: to match a plot of it, turn each component so a chosen sample is positive."),
    ("pearson_correlation", "Returns the Pearson correlation coefficient of two equal-length numeric lists (NaN when either does not vary, 0 for empty lists)."),
    ("permutation_test", "Runs a two-sided two-group permutation test with statistic mean_diff, median_diff, ks or t, returning the observed statistic and the fraction of random relabelings at least as extreme."),
    ("quantile", "The value below which a fraction q of the data lies, as R's quantile(): q may be one probability or a list, and {type: 1..9} picks one of R's nine definitions (default 7, also numpy's default)."),
    ("sum", "Returns the sum of a numeric list: an Int when every value is an Int (0 for an empty list), otherwise a Float."),
    ("summary", "For a numeric list returns count, min, median, mean, max and sample SD; for a table returns one row per column with column, type, non-nil count, min, max and mean."),
    ("ttest_one", "Runs a one-sample t test of the mean against mu (`alternative`: two_sided, less or greater), returning t, p-value, df, the confidence interval for mean - mu and Cohen's d."),
    ("ttest_paired", "Runs a paired t test on the differences a - b of two equal-length lists, returning t, p-value, df, the mean difference with its confidence interval and Cohen's dz."),
    ("variance", "Returns the sample variance (n - 1 denominator) of a numeric list of at least 2 values."),
    // Streaming
    ("collect", "Reads every remaining item of a stream into a list (a stream can be consumed only once); lists, sets and ranges also become lists, and a table is returned unchanged."),
    ("memory_usage", "This process's resident memory now and at its peak, in bytes, as the operating system counts it (the working set on Windows); nil where there is no process to ask, as in the browser."),
    ("next", "Returns the next item of a stream, consuming it, or nil when the stream is exhausted."),
    ("stream_batch", "Returns the results of calling fn on each successive batch of up to n items from a stream or list, consuming the stream."),
    ("stream_chunks", "Returns a lazy stream of lists of n consecutive items from a stream or list; the last list may be shorter."),
    ("stream_concat", "Returns a stream of the items of a followed by the items of b, where each is a Stream or List; streams are read lazily, as items are asked for, so neither has to fit in memory."),
    ("stream_lines", "Opens a text file and returns a lazy stream of its lines as strings, without line endings, so large files are not loaded into memory."),
    ("stream_skip", "Returns a stream of the remaining items after discarding the first n items of a stream or list."),
    ("stream_take", "Returns a list of the first n items of a stream or list (fewer if it ends), consuming them from the stream."),
    ("to_stream", "Returns a stream over a list's elements or a table's rows as records; a stream is returned as is."),
    // String
    ("ascii", "Returns the Unicode code point of the first character of a non-empty string (A gives 65)."),
    ("char_at", "Returns the character at a 0-based index of a string, or nil when the index is past the end."),
    ("chars", "Returns the characters of a string or DNA/RNA/Protein sequence as a list of one-character strings (Unicode characters, not bytes, and no empty ends unlike split(text, \"\"))."),
    ("chr", "Returns the one-character string for a Unicode code point (65 gives A); an invalid code point raises an error."),
    ("ends_with", "Returns true if the string ends with the suffix."),
    ("format", "Returns the template with each {0}, {1}, ... replaced by the value at that position and each remaining {} replaced by the next value in order."),
    ("index_of", "Returns the 0-based position of the first occurrence of a substring in a string, or of an item in a list, or -1 when it is absent."),
    ("is_subsequence", "Returns true when the characters of needle appear in text in the same order, not necessarily adjacent (a subsequence, not a substring)."),
    ("lcp_array", "Returns the longest-common-prefix array of a string or sequence: entry i is the shared prefix length of suffixes i-1 and i in suffix-array order (0 first)."),
    ("lcs", "Returns one longest common subsequence of two strings (characters in order, not necessarily contiguous); ties prefer characters earlier in a."),
    ("lower", "Returns the string converted to lowercase."),
    ("pad_left", "Returns the string padded on the left with the first character of pad_char up to width characters; a string already that long is returned unchanged."),
    ("pad_right", "Returns the string padded on the right with the first character of pad_char up to width characters; a string already that long is returned unchanged."),
    ("repeat", "Returns a string repeated n times, or a list's elements repeated n times in order; negative n gives an empty result."),
    ("replace", "Returns the string with every occurrence of the literal substring from replaced by to."),
    ("split", "Returns the parts of the string between occurrences of the literal separator, keeping empty parts; an empty separator splits into characters."),
    ("starts_with", "Returns true if the string begins with the given prefix."),
    ("str_len", "Returns the number of characters (Unicode scalar values, not bytes) in a string."),
    ("str_repeat", "Returns the string repeated n times."),
    ("str_replace", "Returns the string with every occurrence of from replaced by to."),
    ("substr", "Returns len characters of the string from 0-based start (to the end when len is omitted); out-of-range parts are clamped."),
    ("suffix_array", "Returns the 0-based start positions of all suffixes of a string or sequence in lexicographic order; no end sentinel is added."),
    ("trim", "Returns the string with leading and trailing whitespace removed."),
    ("trim_left", "Returns the string with leading whitespace removed."),
    ("trim_right", "Returns the string with trailing whitespace removed."),
    ("upper", "Returns the string converted to uppercase."),
    // Table
    ("col", "Returns the values of the named table column as a list; a missing column raises an error."),
    ("columns", "Returns the column names of a table, or the keys of a record or map, as a list of strings."),
    ("diff_table", "Compares two tables or lists of records, matched by the key column or else by row position, and returns added and removed rows, changed fields as {key, field, old_value, new_value}, and the unchanged count."),
    ("rank", "Returns the table with a rank column ranking the given column (ties share the lowest rank, nil stays nil; by ranks within groups), or for a Matrix its rank as an Int."),
    ("read_parquet", "Reads a Parquet file into a table, one row per record; integers, floats, booleans and UTF-8 strings convert, dates and timestamps come back as integers."),
    ("table_cast", "Returns the table with column col converted to type Int, Float or Str; values that cannot be converted become nil, and an unknown type leaves the column unchanged."),
    ("table_col_types", "Returns a record mapping each column name to the type of its first non-nil value: Int, Float, Str, Bool, Mixed for other types, or Nil if all values are nil."),
    ("table_schema", "Returns the table's column names, the type name of each column's first non-nil value, and its row and column counts."),
    ("table_set_col_type", "Returns {table, schema} for table_validate: the table unchanged and a schema giving col the type name and every other column Any."),
    ("table_validate", "Returns {valid, errors} for a {table, schema} record: an error message for each non-nil cell whose type name differs from its column's schema type (Any is skipped)."),
    ("write_parquet", "Writes a table or list of records to a Parquet file and returns {rows, cols, output}; compression is snappy (default), gzip, zstd, lz4 or none."),
    // Text
    ("count_lines", "Returns the number of lines in a text file, reading it line by line without loading it into memory."),
    ("cut", "Splits each line of the text on the delimiter and returns the 0-based field per line as a string, or a list of fields per line when fields is a list; missing fields are empty strings."),
    ("grep", "Returns the lines matching a regex from a string, a list, or a file path; options invert the match, return the count, ignore case, or return [line_number, line] pairs (1-based)."),
    ("grep_count", "Returns the number of lines matching a regex in a string, a list, or a file path."),
    ("lines", "Splits a string into lines on LF or CRLF and returns them; a trailing newline does not add an empty line."),
    ("paste", "Joins two lists element by element with a separator (tab by default) and returns the joined strings; the shorter list is padded with empty strings."),
    ("regex_captures", "Returns the first regex match as a list of the whole match followed by each capture group (nil for a group that did not take part), or nil if there is no match."),
    ("regex_find", "Returns every non-overlapping regex match in a string or DNA/RNA/Protein sequence as a list of strings."),
    ("regex_find_all", "Returns every non-overlapping regex match in a string or DNA/RNA/Protein sequence as a list of strings; the same as regex_find."),
    ("regex_match", "Returns true if the regex matches anywhere in the string; anchor with ^ and $ to require a full match."),
    ("regex_replace", "Replaces every regex match in the string with the replacement, where $1 or ${name} insert capture groups, and returns the new string."),
    ("regex_replace_all", "Replaces every regex match in the string with the replacement ($1 or ${name} insert groups) and returns the new string; the same as regex_replace."),
    ("regex_split", "Splits the string at each regex match and returns the pieces."),
    ("scan_bio", "Finds biological mentions in free text: known cancer and disease gene symbols, rsIDs, HGVS and VCV IDs, GEO/SRA/Ensembl/RefSeq/assembly accessions and DOIs, model species, and URLs to bio data files."),
    ("shell", "Runs a command through the system shell (sh -c, or cmd /C on Windows), optionally feeding stdin, waits for it, and returns its stdout, stderr and exit_code. A record {cwd, stdin} in place of the input names the folder to run in."),
    ("tee", "Writes the value's display text to a file (replacing it) and returns the value unchanged, so it can sit in the middle of a pipe."),
    ("to_html", "Renders any value as a standalone styled HTML document (tables up to 100 rows and 30 columns, records as key-value tables, lists as bullets) and returns it."),
    ("to_markdown", "Renders any value as Markdown: a Table as a pipe table, a Record as bold key lines, a List as bullets, sequences in backticks, a Matrix up to 50 rows and 20 columns."),
    ("uniq_count", "Counts occurrences of each distinct value in a list and returns {value, count} records sorted by count, highest first (ties keep first-seen order)."),
    ("wc", "Returns line, word, character and byte counts for a string, or for the file when the string is an existing file path."),
    // Transfer
    ("aspera_download", "Downloads with the Aspera ascp client (e.g. era-fasp@fasp.sra.ebi.ac.uk:/vol1/...) into dest (default ~/.biolang/downloads), using an asperaweb key if found, and returns {path, protocol}."),
    ("bio_fetch", "Downloads a curated dataset by shortcut (e.g. hg38, gencode_human, clinvar, test_bam) to path or ~/.biolang/<category>/, reusing a cached copy, and returns its record; bio_fetch with list returns the bio_sources table."),
    ("bio_sources", "Returns a table (name, category, description) of the data shortcuts bio_fetch accepts, keeping only categories containing the given text (genome, annotation, variants, regions, ...)."),
    ("download", "Downloads a URL to path (default ~/.biolang/downloads/<filename>), streaming with progress on stderr, and returns {path, size, url} with size in bytes."),
    ("ftp_download", "Downloads a file over FTP (user:pass in the URL, else anonymous) to path (default ~/.biolang/downloads/<filename>) and returns {path, size, protocol}, size in bytes."),
    ("ftp_list", "Lists a directory on an FTP server (NLST, anonymous unless the URL has credentials) and returns records {name, path}."),
    ("ftp_upload", "Uploads a local file to an FTP URL and returns {size, protocol}, size in bytes."),
    ("gcs_download", "Copies a gs:// object with gsutil cp to path (default ~/.biolang/downloads/<filename>) and returns {path, size, protocol}."),
    ("gcs_upload", "Copies a local file to a gs:// URL with gsutil cp and returns {size, protocol}."),
    ("ref_genome", "Downloads a reference FASTA (hg38, hg19, t2t, mm39, mm10, dm6, ce11, danrer11, saccer3, ...) as .fa.gz to path or ~/.biolang/genomes/, reusing a cached copy; ref_genome with list returns the names as records."),
    ("rsync", "Runs rsync -av --progress from source to dest, adding -z, --delete, --dry-run or --exclude=<pattern> from the options, and returns {source, dest, protocol}. exclude is a pattern or a list of them."),
    ("s3_download", "Copies an s3:// object with aws s3 cp to path (default ~/.biolang/downloads/<filename>) and returns {path, size, protocol}."),
    ("s3_list", "Lists an s3:// prefix with aws s3 ls (recursive when given true or {recursive: true}) and returns records {entry, name, size} for objects and {entry, name, type} for prefixes."),
    ("s3_upload", "Copies a local file to an s3:// URL with aws s3 cp and returns {size, protocol}."),
    ("scp", "Copies files or directories recursively with scp -r between local paths and user@host:path locations and returns {source, dest, protocol}."),
    ("sftp_download", "Downloads a remote file over SSH (sftp://user@host/path or user@host:path) with scp to path (default ~/.biolang/downloads/<filename>) and returns {path, size, protocol}."),
    ("sftp_upload", "Uploads a local file over SSH with scp to an sftp://user@host/path or user@host:path destination and returns {size, protocol}."),
    ("sra_fastq", "Converts an SRA run to FASTQ with fasterq-dump --split-3 into outdir (default ~/.biolang/fastq) and returns {accession, output_dir, files}, files listing the .fastq paths found."),
    ("sra_prefetch", "Downloads an SRA run with SRA Toolkit prefetch into outdir (default ~/.biolang/sra) and returns {path, accession, output_dir}, path being <outdir>/<accession>/<accession>.sra."),
    ("upload", "Uploads a local file with an HTTP PUT as application/octet-stream (optional headers record) and returns {status, size, body}, size in bytes."),
    // Type predicates
    ("is_aligned_read", "Returns true if the value is an AlignedRead, false otherwise."),
    ("is_bool", "Returns true if the value is a Bool, false otherwise."),
    ("is_db", "Returns true if the value is a SQLite database handle from sqlite()."),
    ("is_dna", "Returns true if the value is a DNA sequence (a plain string gives false)."),
    ("is_enum", "Returns true if the value is a variant of a declared enum, false otherwise."),
    ("is_float", "Returns true if the value is a Float (an Int gives false)."),
    ("is_function", "Returns true if the value is callable: a named function, lambda, builtin or plugin function."),
    ("is_future", "Returns true if the value is a future, as returned by calling an async function."),
    ("is_gene", "Returns true if the value is a Gene (as made by gene()), false otherwise."),
    ("is_genome", "Returns true if the value is a Genome (as made by genome()), false otherwise."),
    ("is_int", "Returns true if the value is an Int (a Float gives false)."),
    ("is_interval", "Returns true if the value is an Interval (as made by interval()), false otherwise; a record with chrom, start and end gives false."),
    ("is_kmer", "Returns true if the value is an encoded k-mer (as made by kmer_encode()), false otherwise."),
    ("is_list", "Returns true if the value is a List, false otherwise."),
    ("is_map", "Returns true if the value is a Map (as made by a map comprehension); a record literal gives false."),
    ("is_matrix", "Returns true if the value is a dense Matrix, false otherwise."),
    ("is_nil", "Returns true if the value is nil, false otherwise."),
    ("is_num", "Returns true if the value is an Int or a Float, false otherwise."),
    ("is_protein", "Returns true if the value is a Protein sequence (a plain string gives false)."),
    ("is_quality", "Returns true if the value is a quality-score sequence (as from a qual literal); a quality string gives false."),
    ("is_range", "Returns true if the value is a Range such as 1..5, false otherwise."),
    ("is_record", "Returns true if the value is a record, false otherwise."),
    ("is_regex", "Returns true if the value is a regex literal such as /a+/, false otherwise (a plain string gives false)."),
    ("is_rna", "Returns true if the value is an RNA sequence, false otherwise (a plain string gives false)."),
    ("is_set", "Returns true if the value is a Set, false otherwise (a list gives false)."),
    ("is_sparse", "Returns true if the value is a sparse matrix, false otherwise."),
    ("is_str", "Returns true if the value is a string, false otherwise."),
    ("is_stream", "Returns true if the value is a stream, false otherwise."),
    ("is_table", "Returns true if the value is a table, false otherwise."),
    ("is_variant", "Returns true if the value is a Variant (as made by variant()), false otherwise; a VCF row record gives false."),
    // Builtins added by the engine rounds.
    ("cor_test", "Test a correlation as R's cor.test() does: the estimate, t statistic, degrees of freedom, p-value and confidence interval (Fisher z) for Pearson. Options: method (pearson, spearman, kendall), alternative (two.sided, less, greater, for every method), conf_level (0.95), exact (spearman and kendall)."),
    ("to_record", "The fields of a value as a record: a Variant, Interval, aligned read, Gene, Quality, Matrix and other values with fields, giving what field access gives."),
];

const BUILTIN_EXAMPLES: &[(&str, &str, &str)] = &[
    ("layered_plot", "let t = table([{treatment: \"A\", response: 2.0}, {treatment: \"A\", response: 3.0}, {treatment: \"B\", response: 5.0}])\nlayered_plot(t, {x: \"treatment\", y: \"response\", color_by: \"treatment\", layers: [{geom: \"jitter\", alpha: 0.3}, {geom: \"boxplot\", fill: \"none\", outliers: false}]})", "Str (SVG) | Record"),
    (
        "gc_content",
        "dna\"ATCGCG\" |> gc_content()  # → 0.667",
        "Float",
    ),
    (
        "reverse_complement",
        "dna\"ATCG\" |> reverse_complement()  # → DNA(CGAT)",
        "DNA|RNA",
    ),
    (
        "transcribe",
        "dna\"ATCG\" |> transcribe()  # → RNA(AUCG)",
        "RNA",
    ),
    (
        "translate",
        "dna\"ATGCCC\" |> translate()  # → Protein(MP)",
        "Protein",
    ),
    ("mean", "[1, 2, 3, 4] |> mean()  # → 2.5", "Float"),
    ("median", "[1, 2, 3, 4, 5] |> median()  # → 3.0", "Float"),
    (
        "stdev",
        "[2, 4, 4, 4, 5, 5, 7, 9] |> stdev()  # → 2.138 (sample; the population SD is 2.0)",
        "Float",
    ),
    ("sum", "[1, 2, 3] |> sum()  # → 6 (Int); [1, 2.5] |> sum()  # → 3.5", "Int|Float"),
    (
        "summary",
        "[1,2,3,4,5] |> summary()  # → {count: 5, max: 5.0, mean: 3.0, median: 3.0, min: 1.0, sd: 1.581} (quantile(xs, 0.25) for a quartile)",
        "Record|Table",
    ),
    ("map", "[1,2,3] |> map(|x| x * 2)  # → [2, 4, 6]", "List|Stream"),
    (
        "filter",
        "[1,2,3,4] |> filter(|x| x > 2)  # → [3, 4]",
        "List|Table|Stream",
    ),
    ("reduce", "[1,2,3] |> reduce(|a,b| a + b)  # → 6", "Value"),
    ("sort", "[3,1,2] |> sort()  # → [1, 2, 3]", "List"),
    ("unique", "[1,1,2,2,3] |> unique()  # → [1, 2, 3]", "List"),
    ("len", "[1,2,3] |> len()  # → 3", "Int"),
    (
        "join",
        "[\"a\",\"b\",\"c\"] |> join(\",\")  # → \"a,b,c\"",
        "Str",
    ),
    (
        "split",
        "\"a,b,c\" |> split(\",\")  # → [\"a\", \"b\", \"c\"]",
        "List",
    ),
    (
        "read_fasta",
        "read_fasta(\"seqs.fa\")  # → Table[id, description, seq, length]",
        "Table",
    ),
    (
        "read_fastq",
        "read_fastq(\"reads.fq\")  # → Table[id, description, seq, length, quality]",
        "Table",
    ),
    (
        "read_vcf",
        "read_vcf(\"variants.vcf\")  # → List[Variant]",
        "List[Variant]",
    ),
    ("read_bed", "read_bed(\"regions.bed\")  # → Table", "Table"),
    (
        "table",
        "table([{a: 1, b: 2}, {a: 3, b: 4}])  # → Table",
        "Table",
    ),
    (
        "hist",
        "[1,2,2,3,3,3] |> hist()  # → ASCII histogram",
        "Str",
    ),
    (
        "scatter",
        "scatter([1,2,3], [4,5,6])  # → ASCII scatter plot",
        "Str",
    ),
    (
        "ncbi_gene",
        "ncbi_gene(\"BRCA1\")  # → gene info record",
        "Record|List[Str]",
    ),
    (
        "ncbi_search",
        "ncbi_search(\"gene\", \"TP53\")  # → search results",
        "List[Str]",
    ),
    (
        "ensembl_gene",
        "ensembl_gene(\"ENSG00000141510\")  # → gene info",
        "Record",
    ),
    (
        "uniprot_entry",
        "uniprot_entry(\"P04637\")  # → protein entry",
        "Record",
    ),
    (
        "uniprot_search",
        "uniprot_search(\"kinase AND organism_id:9606\")  # → results",
        "List[Record]",
    ),
    (
        "pdb_entry",
        "pdb_entry(\"6LU7\")  # → structure info",
        "Record",
    ),
    (
        "kegg_get",
        "kegg_get(\"hsa:7157\")  # → KEGG entry text",
        "Str",
    ),
    (
        "go_term",
        "go_term(\"GO:0006915\")  # → GO term info",
        "Record",
    ),
    (
        "align",
        "align(dna\"ATCG\", dna\"ATGG\")  # → alignment record",
        "Record",
    ),
    (
        "kmer_count",
        "dna\"ATCGATCG\" |> kmer_count(3)  # → k-mer frequency table",
        "Table",
    ),
    (
        "lm",
        "lm([1,2,3], [2,4,6])  # → {slope: 2.0, r2: 1.0, ...}",
        "Record",
    ),
    ("ttest", "ttest([1,2,3], [4,5,9], {variance: \"welch\"})  # → method, p, CI, effect", "Record"),
    ("cor", "cor([1,2,3], [1,2,3])  # → 1.0", "Float"),
    (
        "p_adjust",
        "p_adjust([0.01, 0.04, 0.5], \"bh\")  # → adjusted p-values",
        "List",
    ),
    // Stats builtins that were catalogued with a return type but no example.
    (
        "variance",
        "variance([2.0, 4.0, 4.0, 6.0])  # → 2.6667 (sample, n-1)",
        "Float",
    ),
    (
        "quantile",
        "quantile([1.0, 2.0, 3.0, 4.0], 0.5)  # → 2.5 (type-7, as R)",
        "Float",
    ),
    ("cumsum", "cumsum([1, 2, 3])  # → [1, 3, 6]", "List|Table"),
    (
        "normalize",
        "normalize([1.0, 2.0, 3.0], \"zscore\")  # → [-1.0, 0.0, 1.0]",
        "List",
    ),
    (
        "anova",
        "anova(groups, {variance: \"welch\"})  # → method, F, p, df, eta², omega²",
        "Record",
    ),
    (
        "kruskal_wallis",
        "kruskal_wallis(groups)  # → H, p, tie correction, epsilon²",
        "Record",
    ),
    (
        "tukey_hsd",
        "tukey_hsd(groups)  # → simultaneous all-pairs comparisons",
        "Record",
    ),
    (
        "pairwise_ttest",
        "pairwise_ttest(groups, {variance: \"welch\", adjust: \"holm\"})",
        "Record",
    ),
    (
        "chi_square",
        "chi_square([10, 20, 30], [20, 20, 20])  # → Record{chi2,p_value,df}",
        "Record{chi2,p_value,df}",
    ),
    (
        "chi_square_contingency",
        "chi_square_contingency([[10, 20], [30, 40]])  # → Record{chi2,p_value,df}",
        "Record{chi2,p_value,df,expected}",
    ),
    (
        "breslow_day_test",
        "breslow_day_test([[[4,5],[5,103]], [[10,3],[5,43]]])  # Tarone-adjusted by default",
        "Record{statistic,p_value,df,common_odds_ratio,tarone_statistic}",
    ),
    (
        "permutation_test",
        "permutation_test(a, b, \"mean_diff\", 10000)  # → Record{p_value,observed}",
        "Record{p_value,observed}",
    ),
    (
        "fisher_exact",
        "fisher_exact(8, 2, 1, 5)  # → Record{p_value,odds_ratio,confidence_interval}",
        "Record{p_value,odds_ratio,confidence_interval}",
    ),
    (
        "wilcoxon",
        "wilcoxon([1.0,2.0,3.0], [4.0,5.0,6.0])  # → Record{u_statistic,p_value,effect_size}",
        "Record{u_statistic,p_value,effect_size}",
    ),
    (
        "wilcoxon_paired",
        "wilcoxon_paired(before, after, {method: \"normal\"})",
        "Record{v_statistic,p_value,effect_size}",
    ),
    (
        "ttest_one",
        "ttest_one([5.1, 4.9, 5.0], 5.0)  # → Record{statistic,p_value,df}",
        "Record{statistic,p_value,df}",
    ),
    (
        "ttest_paired",
        "ttest_paired([5.1, 4.9], [4.8, 4.6])  # → Record{statistic,p_value,df,mean_diff}",
        "Record{statistic,p_value,df,mean_diff}",
    ),
    // Guided exploration. Shown as the builtin rather than the `statistics`
    // package wrapper that also exposes it: the builtin is compiled into `bl`
    // and runs anywhere, while `import "statistics" as stat` first needs the
    // package installed, so a wrapper example fails on a clean machine. It is
    // also the name this help entry is titled with.
    (
        "stats_explore",
        "stats_explore([12.1, 12.4, 13.0, 29.0])  # → Record{kind: \"numeric\", ...}",
        "Record",
    ),
    (
        "stats_glm_diagnostics",
        "stats_glm_diagnostics(predictors, outcome, {family: \"binomial\"})  # check .converged first",
        "Record",
    ),
    (
        "stats_cox_diagnostics",
        "stats_cox_diagnostics(time, event, predictors, {ties: \"efron\"})  # or ties: \"breslow\"",
        "Record",
    ),
    (
        "stats_random_intercept_model",
        "stats_random_intercept_model(predictors, outcome, subject_ids, {method: \"reml\"})",
        "Record",
    ),
    (
        "stats_uncertainty",
        "stats_uncertainty(values, {statistic: \"median\", seed: 42})  # seeded, and the seed is returned",
        "Record",
    ),
    (
        "stats_scan",
        "stats_scan(trial)  # profile, association screen and prioritised next steps",
        "Record",
    ),
    (
        "stats_means",
        "stats_means([2.0, 4.0, 8.0])  # → every mean paired with a compatible spread",
        "Record",
    ),
    (
        "stats_shape",
        "stats_shape(values)  # → skewness, kurtosis and Q-Q evidence; no diagnosis",
        "Record",
    ),
    (
        "stats_compare",
        "stats_compare(values, groups)  # → per-group evidence; no test is chosen",
        "Record",
    ),
    (
        "stats_relationship",
        "stats_relationship(x, y)  # → Pearson, Spearman and a fitted line",
        "Record",
    ),
    (
        "stats_categories",
        "stats_categories([\"red\", \"blue\", \"red\"])  # → levels, modes, rare-level clues",
        "Record",
    ),
    (
        "stats_guide",
        "stats_guide(report, {question: \"Does dose shift the median?\", experimental_unit: \"patient\"})",
        "Record",
    ),
    (
        "stats_preprocess",
        "stats_preprocess(values)  # → issues and suggestions; nothing is applied",
        "Record",
    ),
    (
        "stats_transform_preview",
        "stats_transform_preview(values, \"log\")  # → before and after; input unchanged",
        "Record",
    ),
    (
        "stats_distribution_clues",
        "stats_distribution_clues(counts)  # → four candidate families, none selected",
        "Record",
    ),
    (
        "stats_profile",
        "stats_profile(trial, {subject_column: \"patient\"})  # → columns, missingness, design",
        "Record",
    ),
    (
        "stats_missingness",
        "stats_missingness(trial, {group_column: \"arm\"})  # → by column, row, pair and group",
        "Record",
    ),
    (
        "stats_design_check",
        "stats_design_check(trial, {group_column: \"arm\", batch_column: \"run\"})  # blocking if every batch is one arm",
        "Record",
    ),
    (
        "stats_associations",
        "stats_associations(trial)  # → bounded effect sizes; no hypothesis tests",
        "Record",
    ),
    (
        "stats_report",
        "stats_report(trial, {format: \"html\"})  # → .content, .mime_type, .provenance",
        "Record",
    ),
    (
        "stats_normalization_guide",
        "stats_normalization_guide(counts_matrix)  # → audit and alternatives; nothing applied",
        "Record",
    ),
    (
        "stats_omics_profile",
        "stats_omics_profile(counts_matrix, {modality: \"single_cell\"})  # sparse stays sparse",
        "Record",
    ),
    (
        "stats_linear_diagnostics",
        "stats_linear_diagnostics(x, y)  # → residual clues and Cook distances",
        "Record",
    ),
    (
        "stats_multiple_linear_diagnostics",
        "stats_multiple_linear_diagnostics(predictors, y, {validation_folds: 4})",
        "Record",
    ),
    (
        "stats_robust_linear_diagnostics",
        "stats_robust_linear_diagnostics(predictors, y)  # Huber, as an explicit sensitivity check",
        "Record",
    ),
    (
        "stats_weighted_summary",
        "stats_weighted_summary(values, weights)  # → weighted mean and effective sample size",
        "Record",
    ),
    (
        "stats_time_series_diagnostics",
        "stats_time_series_diagnostics(series)  # → autocorrelations, Ljung-Box, trend",
        "Record",
    ),
    (
        "stats_cluster_diagnostics",
        "stats_cluster_diagnostics(values, clusters)  # → ICC and design effect",
        "Record",
    ),
    (
        "stats_decision_map",
        "stats_decision_map()  # → centre/spread/scale/uncertainty paths; chooses nothing",
        "Record",
    ),
    (
        "stats_explain",
        "stats_explain(report, \"audit\")  # detail: \"quick\", \"learning\" or \"audit\"",
        "Str",
    ),
    (
        "stats_overview_ascii",
        "stats_overview_ascii(trial)  # → terminal-safe whole-table summary",
        "Str",
    ),
    (
        "stats_distribution_plot",
        "stats_distribution_plot(values)  # → SVG histogram with mean, median, IQR and SD bands",
        "Str",
    ),
    (
        "stats_distribution_ascii",
        "stats_distribution_ascii(values)  # → terminal-safe histogram",
        "Str",
    ),
    (
        "stats_normal_diagram",
        "stats_normal_diagram()  # → teaching curve with 1/2/3-SD regions",
        "Str",
    ),
    (
        "stats_normal_qq_plot",
        "stats_normal_qq_plot(values)  # distinct from the genomic qq_plot()",
        "Str",
    ),
    (
        "stats_group_plot",
        "stats_group_plot(values, groups, {format: \"ascii\"})",
        "Str",
    ),
    (
        "stats_facet_plot",
        "stats_facet_plot(values, groups, {columns: 3})  # panels share one scale",
        "Str",
    ),
    (
        "stats_relationship_plot",
        "stats_relationship_plot(x, y)  # → scatterplot and fitted line",
        "Str",
    ),
    (
        "scatterplot_matrix",
        "scatterplot_matrix(table, {boxed_panels: true, panel_gap: 8, margin: 45, padding: 5})",
        "Str",
    ),
    (
        "stats_categorical_plot",
        "stats_categorical_plot(labels)  # → frequency bars",
        "Str",
    ),
    (
        "stats_missingness_plot",
        "stats_missingness_plot(trial, {format: \"ascii\"})",
        "Str",
    ),
    (
        "stats_linear_diagnostic_plot",
        "stats_linear_diagnostic_plot(x, y, {view: \"qq\"})  # view: \"residuals\" or \"qq\"",
        "Str",
    ),
    (
        "stats_visualize",
        "stats_visualize(report, {format: \"ascii\"})",
        "Str",
    ),
    ("matrix", "matrix([[1,2],[3,4]])  # → 2x2 Matrix", "Matrix"),
    (
        "dot",
        "dot(matrix([[1,0],[0,1]]), matrix([[5],[6]]))  # → matmul",
        "Matrix",
    ),
    (
        "nb_fit",
        "let fit = nb_fit(counts, model_matrix(samples, \"~ batch + group\", {rows: \"sample\"}))",
        "Record",
    ),
    (
        "nb_test",
        "nb_test(fit, {factor: \"group\", level: \"treated\"}).results  # gene, log2fc, pvalue, padj",
        "Record",
    ),
    (
        "nb_shrink",
        "nb_shrink(fit, \"grouptreated\").results  # log2fc, posterior_sd, lfsr",
        "Record",
    ),
    ("vst", "vst(counts) |> transpose() |> pca(2)", "Matrix"),
    (
        "tmm_factors",
        "nb_fit(counts, design, {size_factors: tmm_factors(counts).size_factors})",
        "Record",
    ),
    (
        "gene_lm_fit",
        "let fit = gene_lm_fit(log_expr, model_matrix(samples, \"~ group\"))",
        "Record",
    ),
    (
        "gene_lm_test",
        "gene_lm_test(fit, [\"groupb\", \"groupc\"])  # F test of both",
        "Record",
    ),
    (
        "gsea_multilevel",
        "gsea_multilevel(test.results, sets, {score_col: \"stat\", min_size: 15}).results",
        "Record",
    ),
    (
        "running_enrichment",
        "running_enrichment(ranked, sets.HALLMARK_HYPOXIA).leading_edge",
        "Record",
    ),
    (
        "gsea_plot",
        "gsea_plot(ranked, sets.HALLMARK_HYPOXIA, {title: \"Hypoxia\"})",
        "Str (SVG)",
    ),
    (
        "parse_gmt",
        "parse_gmt(\"SET_A\\tnote\\tTP53\\tMYC\\n\")  # → {SET_A: [\"TP53\", \"MYC\"]}",
        "Map",
    ),
    (
        "tree_reroot",
        "tree_reroot(\"((a:1,b:1):1,(c:1,d:1):1);\", \"c\") |> to_newick()",
        "Table",
    ),
    (
        "tree_midpoint_root",
        "tree_midpoint_root(\"(a:1,b:2,(c:1,d:6):1);\") |> to_newick()",
        "Table",
    ),
    (
        "tree_prune",
        "tree_prune(\"((a:1,b:1):1,c:2);\", \"b\") |> to_newick()  # → (a:2,c:2);",
        "Table",
    ),
    (
        "tree_ladderize",
        "tree_ladderize(\"(((a,b),c),d);\") |> to_newick()  # → (d,(c,(a,b)));",
        "Table",
    ),
    (
        "robinson_foulds",
        "robinson_foulds(\"((a,b),(c,d));\", \"((a,c),(b,d));\").distance  # → 2",
        "Record",
    ),
    (
        "nexus_trees",
        "nexus_trees(to_nexus(\"((a,b),c);\"))[0].newick  # → ((a,b),c);",
        "List",
    ),
    (
        "to_nexus",
        "to_nexus({before: \"((a,b),c);\", after: \"(a,(b,c));\"})",
        "Str",
    ),
    (
        "read_structure",
        "let atoms = read_structure(\"4hhb.cif\")\natoms |> filter(|a| a.chain == \"A\" and a.atom == \"CA\") |> nrow()",
        "Table",
    ),
    (
        "torsion_angles",
        "torsion_angles(read_structure(\"1crn.cif\")) |> select(\"resseq\", \"phi\", \"psi\")",
        "Table",
    ),
    (
        "dihedral",
        "dihedral([1, 0, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1])  # → 90",
        "Float",
    ),
    (
        "solvent_accessibility",
        "solvent_accessibility(read_structure(\"1crn.cif\")) |> filter(|r| r.relative < 0.2)",
        "Table",
    ),
    (
        "plddt",
        "plddt(read_structure(\"AF-P69905-F1-model_v6.cif\")) |> filter(|r| r.plddt >= 70)",
        "Table",
    ),
    (
        "superpose",
        "let fit = superpose([[0, 0, 0], [1, 0, 0], [0, 2, 0]], [[5, 5, 5], [5, 6, 5], [3, 5, 5]])\nfit.translation  # → [5, 5, 5]",
        "Record",
    ),
    (
        "transform_coords",
        "let mobile = [[0, 0, 0], [1, 0, 0], [0, 2, 0]]\ntransform_coords(mobile, superpose(mobile, [[5, 5, 5], [5, 6, 5], [3, 5, 5]]))",
        "List",
    ),
    (
        "pca",
        "pca(matrix([[1,2],[3,4],[5,6]]), 2)  # → PCA result",
        "Record",
    ),
    (
        "glob",
        "glob(\"*.fasta\")  # → list of matching files",
        "List[Str]",
    ),
    (
        "shell",
        "shell(\"echo hello\")  # → {stdout, stderr, exit_code}",
        "Record",
    ),
    ("md5", "md5(\"hello\")  # → hex digest", "Str"),
    ("now", "now()  # → \"2024-01-15T10:30:00Z\"", "Str"),
    (
        "chat",
        "chat(\"explain GC content\")  # → LLM response",
        "Str",
    ),
    ("doctor", "doctor()  # → environment check table", "Table"),
    (
        "enrich",
        "enrich(genes, gene_sets, background)  # → enrichment table",
        "Table",
    ),
    (
        "diff_expr",
        "diff_expr(counts, [\"A\",\"A\",\"B\",\"B\"])  # → DE results",
        "Table",
    ),
    (
        "idiv",
        "let mid = idiv(len(values), 2)  # → 2 for five values; len(values) / 2 is 2.5",
        "Int",
    ),
    (
        "model_matrix",
        "model_matrix(samples, \"~ batch + group\")  # columns (Intercept), batchb, grouptreated",
        "Matrix",
    ),
    (
        "lmer",
        "let m = lmer(\"score ~ arm * visit + (visit | subject)\", trial)  # m.coefficients, m.df, m.p_values",
        "Record",
    ),
    (
        "glmer",
        "let m = glmer(\"infected ~ vaccinated + (1 | household)\", cohort, \"binomial\")  # m.odds_ratios",
        "Record",
    ),
    (
        "read_10x_sparse",
        "let cells = read_10x_sparse(\"filtered_feature_bc_matrix\")",
        "Record",
    ),
    (
        "read_h5ad",
        "let cells = read_h5ad(\"pbmc3k.h5ad\")  # cells.obs, cells.matrix, cells.layers",
        "Record",
    ),
    ("read_bcf", "let variants = read_bcf(\"calls.bcf\")  # as read_vcf of the same records", "List"),
    ("read_rds", "let counts = read_rds(\"counts.rds\")  # a data frame or matrix as a Table", "Table"),
    ("read_rdata", "let saved = read_rdata(\"session.RData\")  # saved.counts, saved.samples", "Record"),
    ("sparse_row_nnz", "let genes_per_cell = sparse_row_nnz(cells.matrix)", "List"),
    (
        "read_10x_h5",
        "let cells = read_10x_h5(\"filtered_feature_bc_matrix.h5\")",
        "Record",
    ),
    (
        "cell_qc",
        "cell_qc(cells.matrix, cells.genes)  # -> Table",
        "Table",
    ),
    (
        "normalize_total",
        "normalize_total(cells.matrix, 10000.0) |> log1p_transform()",
        "List|SparseMatrix",
    ),
    (
        "sc_pca",
        "let pcs = sc_pca(log_counts, 30)  # pcs.scores is cells x components",
        "Record",
    ),
    ("knn_graph", "let edges = knn_graph(pcs.scores, 15)", "List"),
    (
        "leiden_graph",
        "leiden_graph(edges, cells.n_cells, 0.5)",
        "List",
    ),
    // Readers and everyday helpers people look up first.
    ("round", "round(2.5)  # → 3 (Int)\nround(2.345, 2)  # → 2.35 (Float)", "Int|Float"),
    ("fastq", "fastq(\"reads.fq.gz\") |> map(|r| r.id) |> collect()  # → [\"r1\", \"r2\", ...]", "Stream|Table"),
    ("fasta", "fasta(\"ref.fa\") |> map(|r| r.id) |> collect()  # → [\"chr1\", \"chr2\"]", "Stream|Table"),
    ("vcf", "vcf(\"calls.vcf\") |> filter(|v| v.filter == \"PASS\") |> collect()  # → list of Variants", "Stream|List"),
    ("bed", "bed(\"regions.bed\") |> map(|r| r.end - r.start) |> collect()  # → [10, 30]", "Stream|Table"),
    ("read_blast", "read_blast(\"hits.tsv\", {columns: \"std qlen\"}) |> filter(|h| h.evalue < 1e-10 && h.length > 0.8 * h.qlen)", "Table"),
    ("parse_blast", "let hits = parse_blast(\"q1\\tP1\\t98.2\\t56\\t1\\t0\\t3\\t58\\t11\\t66\\t2e-30\\t104\")\nhits[0].sseqid  # → \"P1\"", "Table"),
    ("read_hmmer", "read_hmmer(\"pfam.domtblout\") |> filter(|d| d.i_evalue < 0.001) |> select(\"query\", \"target\", \"env_start\", \"env_end\")", "Table"),
    ("alignments", "alignments(\"Rfam.seed.gz\") |> filter(|a| a.n_seqs > 50) |> map(|a| a.length) |> take(5)", "Stream"),
    ("read_alignment", "let aln = read_alignment(\"family.sto\")\nconsensus(aln)", "Record"),
    ("parse_alignment", "let aln = parse_alignment(\"CLUSTAL W\\n\\nhuman ACGT\\nmouse AC-T\\n\")\naln.sequences  # → [\"ACGT\", \"AC-T\"]", "Record"),
    ("parse_alignments", "len(parse_alignments(\" 1 4\\na ACGT\\n 1 4\\nb ACGA\\n\"))  # → 2", "List[Record]"),
    ("alignment_text", "let aln = {names: [\"human\", \"mouse\"], sequences: [\"ACGT\", \"AC-T\"]}\nprintln(alignment_text(aln, {format: \"phylip\"}))", "Str"),
    ("write_alignment", "let aln = read_alignment(\"family.sto\")\nwrite_alignment(aln, \"family.phy\")", "Int"),
    ("parse_hmmer", "parse_hmmer(read_text(\"hits.tblout\"))[0].target", "Table"),
    ("tm", "tm(dna\"GATTACA\")  # → 18.0\ntm(dna\"CGTTCCAAAGATGTGGGCATGAGCTTAC\", {method: \"nn\"}) |> round(2)  # → 60.32", "Float"),
    ("protein_properties", "let p = protein_properties(protein\"MVHLTPEEKSAVTALWGKV\")\nround(p.isoelectric_point, 2)  # → 6.51", "Record"),
    ("gff", "gff(\"genes.gff3\") |> filter(|g| g.type == \"gene\") |> collect()", "Stream|Table"),
    ("genbank", "genbank(\"gbvrl1.seq.gz\") |> filter(|r| r.topology == \"circular\") |> map(|r| r.id) |> collect()", "Stream"),
    ("read_genbank", "let rec = read_genbank(\"plasmid.gb\")[0]\nrec.features |> filter(|f| f.type == \"CDS\") |> map(|f| f.qualifiers.product[0])", "List[Record]"),
    ("parse_genbank", "parse_genbank(read_text(\"plasmid.gb\"))[0].organism", "List[Record]"),
    ("write_genbank", "write_genbank([{id: \"MINE.1\", seq: dna\"ATGAAATAG\", features: [{type: \"CDS\", start: 1, end: 9, strand: \"+\", qualifiers: {gene: \"abc\"}}]}], \"mine.gb\")  # → 1", "Int"),
    ("genbank_text", "genbank_text({id: \"MINE.1\", seq: dna\"ATGAAATAG\"}, {format: \"embl\"})", "Str"),
    ("feature_seq", "let rec = {id: \"X\", seq: dna\"ATGAAACCCTAG\"}\nfeature_seq(rec, \"complement(1..6)\")  # → DNA(TTTCAT)", "DNA|RNA|Protein"),
    ("feature_translate", "let rec = {id: \"X\", seq: dna\"GTGAAACCCTAG\"}\nfeature_translate(rec, {type: \"CDS\", location: \"1..12\", qualifiers: {transl_table: \"11\"}})  # → Protein(MKP)", "Protein"),
    ("col", "let t = table([{gene: \"A\", tpm: 5.0}, {gene: \"B\", tpm: 0.0}])\ncol(t, \"tpm\")  # → [5.0, 0.0]", "List"),
    ("tstv_ratio", "vcf(\"calls.vcf\") |> collect() |> tstv_ratio()  # → 2.0 for A>G, T>C and C>A", "Float"),
    ("kmers", "kmers(dna\"ACGTA\", 3)  # → [\"ACG\", \"CGT\", \"GTA\"]", "List[Str]"),
    ("replace", "replace(\"chr1_chr2\", \"chr\", \"\")  # → \"1_2\"", "Str"),
    ("vcf_filter", "read_vcf(\"calls.vcf\") |> table() |> vcf_filter(30.0, true)  # rows with QUAL >= 30 and FILTER PASS", "Table"),
];

fn cmd_fn_help_extended(name: &str) {
    let name = name.trim();
    // Find in catalog
    let entry = BUILTIN_CATALOG.iter().find(|(n, _, _)| *n == name);
    if entry.is_none() {
        if all_builtin_names().contains(&name) {
            println!("{CYAN}{name}(...){RESET}  {DIM}[runtime builtin; detailed metadata unavailable]{RESET}");
        } else {
            println!("{DIM}Unknown function: {name}. Try :builtins to browse.{RESET}");
        }
        return;
    }
    let (_, sig, cat) = entry.unwrap();
    let label = CATEGORIES
        .iter()
        .find(|(k, _)| k == cat)
        .map(|(_, l)| *l)
        .unwrap_or(cat);

    println!("{BOLD}{CYAN}{sig}{RESET}");
    if let Some(summary) = builtin_summary(name) {
        println!("  {summary}");
    }
    println!("  {DIM}Category:{RESET} {label}");

    // Show example if available
    if let Some((_, example, ret)) = BUILTIN_EXAMPLES.iter().find(|(n, _, _)| *n == name) {
        println!("  {DIM}Returns:{RESET}  {ret}");
        println!();
        println!("  {BOLD}Example:{RESET}");
        println!("    {GREEN}{example}{RESET}");
    }
}

// ── Auto-detection (Phase B) ────────────────────────────────────

/// DB shorthand mappings: word → builtin function name
const DB_SHORTHANDS: &[(&str, &str)] = &[
    ("ncbi", "ncbi_gene"),
    ("gene", "ncbi_gene"),
    ("pdb", "pdb_entry"),
    ("uniprot", "uniprot_entry"),
    ("ensembl", "ensembl_gene"),
    ("kegg", "kegg_get"),
    ("go", "go_term"),
];

fn looks_like_raw_dna(s: &str) -> bool {
    s.len() > 10
        && !s.contains(' ')
        && !s.contains('"')
        && s.chars()
            .all(|c| matches!(c.to_ascii_uppercase(), 'A' | 'T' | 'C' | 'G' | 'N'))
}

fn looks_like_fasta(s: &str) -> bool {
    let first_line = s.lines().next().unwrap_or("");
    first_line.starts_with('>')
        && first_line.len() > 1
        // Exclude `>=` operator
        && !first_line.starts_with(">=")
        && s.lines().count() >= 2
}

fn parse_fasta_input(s: &str) -> Option<String> {
    let mut lines = s.lines();
    let header = lines.next()?.strip_prefix('>')?;
    let mut seq = String::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() {
            break;
        }
        seq.push_str(t);
    }
    if seq.is_empty() {
        return None;
    }
    // Detect if it's protein or DNA
    let is_dna = seq
        .chars()
        .all(|c| matches!(c.to_ascii_uppercase(), 'A' | 'T' | 'C' | 'G' | 'N'));
    let seq_expr = if is_dna {
        format!("dna\"{seq}\"")
    } else {
        format!("protein\"{seq}\"")
    };
    let id = header.split_whitespace().next().unwrap_or(header);
    Some(format!("{{id: \"{id}\", seq: {seq_expr}}}"))
}

fn looks_like_uniprot_id(s: &str) -> bool {
    // UniProt accession: [OPQ][0-9][A-Z0-9]{3}[0-9] or [A-NR-Z][0-9][A-Z][A-Z0-9]{2}[0-9]
    // Or entry name with underscore: P53_HUMAN
    // Both forms are upper case, which is what tells them apart from an
    // ordinary snake_case variable name.
    let bytes = s.as_bytes();
    let upper = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    };
    if let Some((protein, species)) = s.split_once('_') {
        return upper(protein) && protein.len() <= 10 && upper(species) && species.len() <= 5;
    }
    if (bytes.len() == 6 || bytes.len() == 10) && upper(s) {
        let first = bytes[0] as char;
        let second = (bytes[1] as char).is_ascii_digit();
        if matches!(first, 'O' | 'P' | 'Q' | 'A'..='N' | 'R'..='Z') && second {
            return s[2..].chars().all(|c| c.is_ascii_alphanumeric());
        }
    }
    false
}

fn looks_like_pdb_id(s: &str) -> bool {
    // PDB ID: 4 characters, first is digit, rest alphanumeric
    s.len() == 4
        && s.as_bytes().first().is_some_and(|c| c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_alphanumeric())
        && s.chars().any(|c| c.is_ascii_alphabetic())
}

fn detect_db_shorthand(input: &str) -> Option<String> {
    // Pattern: `word "string"` or `word 'string'`
    let trimmed = input.trim();
    let parts: Vec<&str> = trimmed.splitn(2, ' ').collect();
    if parts.len() != 2 {
        return None;
    }
    let word = parts[0].to_lowercase();
    let arg = parts[1].trim();

    // Check if arg is a quoted string
    let is_quoted = (arg.starts_with('"') && arg.ends_with('"'))
        || (arg.starts_with('\'') && arg.ends_with('\''));
    if !is_quoted {
        return None;
    }

    for (shorthand, func) in DB_SHORTHANDS {
        if word == *shorthand {
            let inner = &arg[1..arg.len() - 1];
            return Some(format!("{func}(\"{inner}\")"));
        }
    }
    None
}

/// Rewrite the shorthands the REPL accepts (a pasted sequence, a database
/// identifier typed on its own) into the call they stand for. `is_bound`
/// says whether a name already means something in the session: a defined
/// name is always the user's, however much it looks like an identifier.
fn detect_and_rewrite(input: String, is_bound: &dyn Fn(&str) -> bool) -> String {
    let trimmed = input.trim();

    // Skip if it contains assignment, pipe, or looks like normal code
    if trimmed.contains('=') && !trimmed.contains("==")
        || trimmed.starts_with("let ")
        || trimmed.starts_with("fn ")
        || trimmed.starts_with("for ")
        || trimmed.starts_with("while ")
        || trimmed.starts_with("if ")
        || trimmed.starts_with("import ")
        || trimmed.starts_with("match ")
        || trimmed.contains("|>")
        || trimmed.contains('(')
        || trimmed.contains('[')
        || trimmed.contains('{')
    {
        return input;
    }

    // DB shorthand: `ncbi "BRCA1"`, `pdb "6LU7"`, etc.
    if let Some(rewritten) = detect_db_shorthand(trimmed) {
        println!("{DIM}→ {rewritten}{RESET}");
        return rewritten;
    }

    // Single word checks (no spaces, no quotes). A number is a number: every
    // four-digit one has the shape of a PDB id, and so does 1e10.
    let is_number = trimmed.parse::<f64>().is_ok();
    if !trimmed.contains(' ') && !trimmed.contains('"') && !is_number && !is_bound(trimmed) {
        // Raw DNA paste
        if looks_like_raw_dna(trimmed) {
            let rewritten = format!("dna\"{trimmed}\"");
            println!("{DIM}→ {rewritten}{RESET}");
            return rewritten;
        }

        // PDB ID: 4 chars starting with digit
        if looks_like_pdb_id(trimmed) {
            let upper = trimmed.to_uppercase();
            let rewritten = format!("pdb_entry(\"{upper}\")");
            println!("{DIM}→ {rewritten}{RESET}");
            return rewritten;
        }

        // UniProt ID
        if looks_like_uniprot_id(trimmed) {
            let rewritten = format!("uniprot_entry(\"{trimmed}\")");
            println!("{DIM}→ {rewritten}{RESET}");
            return rewritten;
        }
    }

    // FASTA paste
    if looks_like_fasta(trimmed) {
        if let Some(rewritten) = parse_fasta_input(trimmed) {
            println!("{DIM}→ (parsed FASTA){RESET}");
            return rewritten;
        }
    }

    input
}

/// Check if an expression is an API shorthand call (used for caching decisions)
fn is_api_shorthand(input: &str) -> bool {
    let trimmed = input.trim();
    let api_prefixes = [
        "ncbi_gene(",
        "ncbi_search(",
        "ncbi_sequence(",
        "ensembl_gene(",
        "ensembl_vep(",
        "uniprot_search(",
        "uniprot_entry(",
        "pdb_entry(",
        "kegg_get(",
        "kegg_find(",
        "go_term(",
        "go_annotations(",
        "string_network(",
        "reactome_pathways(",
        "cosmic_gene(",
        "datasets_gene(",
    ];
    api_prefixes.iter().any(|p| trimmed.starts_with(p))
}

// ── API Cache (Phase C) ─────────────────────────────────────────

struct ApiCache {
    cache_dir: Option<PathBuf>,
    ttl: Duration,
}

impl ApiCache {
    fn new() -> Self {
        let cache_dir = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .ok()
            .map(|h| {
                let dir = PathBuf::from(h).join(".biolang").join("cache");
                let _ = std::fs::create_dir_all(&dir);
                dir
            });

        let ttl_secs: u64 = std::env::var("BIOLANG_CACHE_TTL")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(86400); // 24h

        Self {
            cache_dir,
            ttl: Duration::from_secs(ttl_secs),
        }
    }

    fn hash_key(&self, expr: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(expr.trim().as_bytes());
        format!("{:x}", hasher.finalize())
    }

    fn store(&self, key: &str, value: &Value) {
        let Some(ref dir) = self.cache_dir else {
            return;
        };
        let json = value_to_json(value);
        let data_path = dir.join(format!("{key}.json"));
        let meta_path = dir.join(format!("{key}.meta"));
        let _ = std::fs::write(&data_path, serde_json::to_string(&json).unwrap_or_default());
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = std::fs::write(&meta_path, now.to_string());
    }

    #[allow(dead_code)]
    fn load(&self, key: &str) -> Option<Value> {
        let dir = self.cache_dir.as_ref()?;
        let meta_path = dir.join(format!("{key}.meta"));
        let data_path = dir.join(format!("{key}.json"));

        let ts: u64 = std::fs::read_to_string(&meta_path)
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if now.saturating_sub(ts) > self.ttl.as_secs() {
            return None; // expired
        }

        let data = std::fs::read_to_string(&data_path).ok()?;
        let json: serde_json::Value = serde_json::from_str(&data).ok()?;
        Some(json_to_value(&json))
    }

    /// Load from cache ignoring TTL (for offline fallback)
    fn load_any(&self, key: &str) -> Option<(Value, String)> {
        let dir = self.cache_dir.as_ref()?;
        let meta_path = dir.join(format!("{key}.meta"));
        let data_path = dir.join(format!("{key}.json"));

        let ts: u64 = std::fs::read_to_string(&meta_path)
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let data = std::fs::read_to_string(&data_path).ok()?;
        let json: serde_json::Value = serde_json::from_str(&data).ok()?;

        // Format date from timestamp
        let date = format_unix_ts(ts);
        Some((json_to_value(&json), date))
    }
}

fn format_unix_ts(ts: u64) -> String {
    // Simple date formatting without chrono
    let secs_per_day: u64 = 86400;
    let days = ts / secs_per_day;
    // Approximate: days since 1970-01-01
    let year = 1970 + (days as f64 / 365.25) as u64;
    let day_of_year = days - ((year - 1970) as f64 * 365.25) as u64;
    let month = (day_of_year / 30).min(11) + 1;
    let day = (day_of_year % 30) + 1;
    format!("{year}-{month:02}-{day:02}")
}

fn value_to_json(val: &Value) -> serde_json::Value {
    match val {
        Value::Nil => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Int(n) => serde_json::json!(*n),
        Value::Float(f) => serde_json::json!(*f),
        Value::Str(s) => serde_json::Value::String(s.clone()),
        Value::List(items) => serde_json::Value::Array(items.iter().map(value_to_json).collect()),
        Value::Record(fields) => {
            let map: serde_json::Map<String, serde_json::Value> = fields
                .iter()
                .map(|(k, v)| (k.clone(), value_to_json(v)))
                .collect();
            serde_json::Value::Object(map)
        }
        Value::Map(m) => {
            let map: serde_json::Map<String, serde_json::Value> = m
                .iter()
                .map(|(k, v)| (k.clone(), value_to_json(v)))
                .collect();
            serde_json::Value::Object(map)
        }
        Value::Table(t) => {
            let rows: Vec<serde_json::Value> = t
                .rows
                .iter()
                .map(|row| {
                    let map: serde_json::Map<String, serde_json::Value> = t
                        .columns
                        .iter()
                        .enumerate()
                        .map(|(i, col)| {
                            let v = row.get(i).cloned().unwrap_or(Value::Nil);
                            (col.clone(), value_to_json(&v))
                        })
                        .collect();
                    serde_json::Value::Object(map)
                })
                .collect();
            serde_json::Value::Array(rows)
        }
        Value::DNA(seq) => serde_json::Value::String(seq.data.clone()),
        Value::RNA(seq) => serde_json::Value::String(seq.data.clone()),
        Value::Protein(seq) => serde_json::Value::String(seq.data.clone()),
        Value::Matrix(_) | Value::SparseMatrix(_) | Value::Set(_) | Value::Quality(_) => {
            bl_runtime::json::numbers_to_json(val)
        }
        _ => serde_json::Value::String(format!("{val}")),
    }
}

fn json_to_value(json: &serde_json::Value) -> Value {
    match json {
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
        serde_json::Value::Object(map) => {
            let fields: RecordMap = map
                .iter()
                .map(|(k, v)| (k.clone(), json_to_value(v)))
                .collect();
            Value::Record(fields.into())
        }
    }
}

fn value_preview(val: &Value) -> String {
    match val {
        Value::Nil => "nil".into(),
        Value::Bool(b) => format!("{b}"),
        Value::Int(n) => format!("{n}"),
        Value::Float(f) => format!("{f}"),
        Value::Str(s) if s.len() <= 30 => format!("\"{s}\""),
        Value::Str(s) => format!("\"{}...\"", &s[..27]),
        Value::List(items) => format!("[{} items]", items.len()),
        Value::Map(m) => format!("{{{} entries}}", m.len()),
        Value::Record(r) => format!("{{{} fields}}", r.len()),
        Value::Table(t) => format!("[{} x {}]", t.num_rows(), t.num_cols()),
        Value::DNA(seq) => format!("{}bp", seq.data.len()),
        Value::RNA(seq) => format!("{}nt", seq.data.len()),
        Value::Protein(seq) => format!("{}aa", seq.data.len()),
        Value::Function(function_) => {
            let bl_core::value::FunctionValue { params, .. } = &**function_;
            let ps: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
            format!("fn({})", ps.join(", "))
        }
        Value::Stream(_) => "Stream(...)".into(),
        Value::Formula(_) => "~expr".into(),
        Value::Interval(iv) => format!("{}:{}-{}", iv.chrom, iv.start, iv.end),
        Value::NativeFunction { name, .. } => format!("<builtin {name}>"),
        Value::PluginFunction(pluginfunction_) => {
            let bl_core::value::PluginFunctionValue {
                plugin_name,
                operation,
                ..
            } = &**pluginfunction_;
            format!("<plugin:{plugin_name}.{operation}>")
        }
        Value::CompiledClosure(h) if h.is::<bl_core::value::DatabaseHandle>() => format!("{val}"),
        Value::CompiledClosure(_) => "<compiled closure>".into(),
        Value::Matrix(m) => format!("Matrix({}x{})", m.nrow, m.ncol),
        Value::Range {
            start,
            end,
            inclusive,
        } => {
            if *inclusive {
                format!("{start}..={end}")
            } else {
                format!("{start}..{end}")
            }
        }
        Value::EnumValue(enumvalue_) => {
            let bl_core::value::EnumInstance {
                enum_name, variant, ..
            } = &**enumvalue_;
            format!("{enum_name}::{variant}")
        }
        Value::Set(items) => format!("#{{{} items}}", items.len()),
        Value::Regex { pattern, flags } => format!("/{pattern}/{flags}"),
        Value::Future(_) => "<future>".into(),
        Value::Kmer(km) => format!("Kmer({})", km.decode()),
        Value::SparseMatrix(sm) => format!("Sparse({}x{}, {} nnz)", sm.nrow, sm.ncol, sm.nnz()),
        Value::Tuple(items) => {
            let parts: Vec<String> = items.iter().map(value_preview).collect();
            format!(
                "({}{})",
                parts.join(", "),
                if items.len() == 1 { "," } else { "" }
            )
        }
        Value::Gene(gene_) => {
            let bl_core::value::GeneValue { symbol, .. } = &**gene_;
            format!("Gene({symbol})")
        }
        Value::Variant(variant_) => {
            let bl_core::value::VariantValue { chrom, pos, .. } = &**variant_;
            format!("Variant({chrom}:{pos})")
        }
        Value::Genome(genome_) => {
            let bl_core::value::GenomeValue { name, .. } = &**genome_;
            format!("Genome({name})")
        }
        Value::Quality(scores) => format!("Quality({}bp)", scores.len()),
        Value::AlignedRead(r) => format!("AlignedRead({} {}:{})", r.qname, r.rname, r.pos),
    }
}

// ── Built-in function catalog ────────────────────────────────────

/// (name, signature, category)
const BUILTIN_CATALOG: &[(&str, &str, &str)] = &[
    // Core
    ("print", "print(values...) → Nil", "core"),
    ("println", "println(values...) → Nil", "core"),
    ("len", "len(collection) → Int", "core"),
    ("type", "type(value) → Str", "core"),
    ("read_csv", "read_csv(path, {sep, header, skip, comment, stream}?) → Table|Stream", "table"),
    ("read_tsv", "read_tsv(path, options?) → Table", "table"),
    ("write_csv", "write_csv(table, path, {sep, header}?) → Record{rows, cols, output}", "table"),
    ("write_tsv", "write_tsv(table, path) → Record{rows, cols, output}", "table"),
    ("find_motif", "find_motif(seq, pattern) → List[Int]", "bio"),
    ("mean_phred", "mean_phred(quality) → Float", "bio"),
    ("seq_len", "seq_len(seq) → Int", "bio"),
    ("each", "each(collection, fn) → Nil", "hof"),
    ("sort_by", "sort_by(list, fn) → List|Table", "hof"),
    ("tap", "tap(value, fn) → Value", "hof"),
    ("normal_qq_plot", "normal_qq_plot(values, {title, width, height, format}?) → Str (SVG)", "plot"),
    ("range", "range(start?, end, step?) → List[Int]", "core"),
    ("int", "int(value) → Int", "core"),
    ("float", "float(value) → Float", "core"),
    ("str", "str(value) → Str", "core"),
    ("bool", "bool(value) → Bool", "core"),
    ("assert", "assert(condition, message) → Nil", "core"),
    ("debug", "debug(value) → Value", "core"),
    ("env", "env(name) → Str|Nil", "core"),
    ("sleep", "sleep(ms) → Nil", "core"),
    ("doctor", "doctor() → Table", "core"),
    ("error", "error(message) → Nil", "core"),
    ("try_call", "try_call(fn) → Record{ok, value, error}", "core"),
    // List
    ("push", "push(list, item) → List", "list"),
    ("pop", "pop(list) → List", "list"),
    ("head", "head(list, n?) → List|Table", "list"),
    ("tail", "tail(list_or_table, n?) → List|Table", "list"),
    ("reverse", "reverse(list) → List|Table|Str", "list"),
    ("contains", "contains(collection, item) → Bool", "list"),
    ("join", "join(list, sep?) → Str", "list"),
    ("split", "split(str, sep) → List[Str]", "string"),
    ("zip", "zip(list1, list2) → List[List]", "list"),
    ("enumerate", "enumerate(list) → List", "list"),
    ("flatten", "flatten(list) → List", "list"),
    ("chunk", "chunk(collection, size) → List", "list"),
    ("slice", "slice(data, start, end?) → List|Str|Table|DNA|RNA|Protein", "list"),
    ("concat", "concat(a, b, more...) → List|Str|Table|DNA|RNA|Protein", "list"),
    ("unique", "unique(list) → List", "list"),
    ("sample", "sample(list_or_table, n?) → List|Table", "list"),
    ("sort", "sort(list, cmp_fn?) → List", "list"),
    // HOF
    ("map", "map(list|table, fn) → List|Stream", "hof"),
    ("filter", "filter(list|table, fn) → List|Table|Stream", "hof"),
    ("reduce", "reduce(list, fn, init?) → Value", "hof"),
    ("any", "any(list, fn) → Bool", "hof"),
    ("all", "all(list, fn) → Bool", "hof"),
    ("find", "find(list, fn) → Value", "hof"),
    ("find_index", "find_index(list, fn) → Int", "hof"),
    ("mutate", "mutate(table, col, fn) → Table", "hof"),
    ("summarize", "summarize(grouped, fn) → Table", "hof"),
    // String
    ("upper", "upper(str) → Str", "string"),
    ("lower", "lower(str) → Str", "string"),
    ("trim", "trim(str) → Str", "string"),
    ("trim_left", "trim_left(str) → Str", "string"),
    ("trim_right", "trim_right(str) → Str", "string"),
    ("starts_with", "starts_with(str, prefix) → Bool", "string"),
    ("ends_with", "ends_with(str, suffix) → Bool", "string"),
    ("str_replace", "str_replace(str, from, to) → Str", "string"),
    ("substr", "substr(str, start, len?) → Str", "string"),
    ("char_at", "char_at(str, index) → Str|Nil", "string"),
    ("index_of", "index_of(str_or_list, item) → Int", "string"),
    ("str_repeat", "str_repeat(str, n) → Str", "string"),
    ("pad_left", "pad_left(str, width, pad_char) → Str", "string"),
    ("pad_right", "pad_right(str, width, pad_char) → Str", "string"),
    ("str_len", "str_len(str) → Int", "string"),
    ("format", "format(template, values...) → Str", "string"),
    // Math
    ("abs", "abs(n) → Int|Float", "math"),
    ("min", "min(values...) → Value", "math"),
    ("max", "max(values...) → Value", "math"),
    ("sqrt", "sqrt(x) → Float", "math"),
    ("pow", "pow(base, exponent) → Float", "math"),
    ("log", "log(x) → Float", "math"),
    ("log2", "log2(x) → Float", "math"),
    ("log10", "log10(x) → Float", "math"),
    ("exp", "exp(x) → Float", "math"),
    ("ceil", "ceil(x) → Int", "math"),
    ("floor", "floor(x) → Int", "math"),
    ("idiv", "idiv(a, b) → Int", "math"),
    ("round", "round(n, digits?) → Int|Float", "math"),
    ("sign", "sign(x) → Int|Float", "math"),
    ("clamp", "clamp(value, min, max) → Float", "math"),
    ("sin", "sin(radians) → Float", "math"),
    ("cos", "cos(radians) → Float", "math"),
    ("tan", "tan(radians) → Float", "math"),
    ("asin", "asin(x) → Float", "math"),
    ("acos", "acos(x) → Float", "math"),
    ("atan", "atan(x) → Float", "math"),
    ("atan2", "atan2(y, x) → Float", "math"),
    ("pi", "pi() → Float", "math"),
    ("euler", "euler() → Float", "math"),
    ("random", "random() → Float", "math"),
    ("random_int", "random_int(lo, hi) → Int", "math"),
    ("run_param", "run_param(name, default?) → Value", "core"),
    ("is_nan", "is_nan(x) → Bool", "math"),
    ("is_finite", "is_finite(x) → Bool", "math"),
    // Stats
    ("mean", "mean(list) → Float", "stats"),
    ("median", "median(list) → Float", "stats"),
    ("stdev", "stdev(list) → Float", "stats"),
    ("variance", "variance(values) → Float", "stats"),
    ("sum", "sum(values) → Int|Float", "stats"),
    ("quantile", "quantile(values, q, options?) → Float|List", "stats"),
    ("cor", "cor(list1, list2) → Float", "stats"),
    ("cumsum", "cumsum(list_or_table, column?, {by}?) → List|Table", "stats"),
    ("summary", "summary(list_or_table) → Record{count, min, median, mean, max, sd}|Table", "stats"),
    ("ttest", "ttest(a, b, {alternative, confidence, variance}?) → Record{statistic, p_value, df, mean_diff, confidence_interval, effect_size, method}", "stats"),
    ("ttest_one", "ttest_one(values, mu, {alternative, confidence}?) → Record{statistic, p_value, df, mean, mean_diff, confidence_interval, effect_size}", "stats"),
    ("ttest_paired", "ttest_paired(a, b, {alternative, confidence}?) → Record{statistic, p_value, df, mean_diff, confidence_interval, effect_size}", "stats"),
    (
        "anova",
        "anova(groups, options?) → Record{method,f_statistic,p_value,df_between,df_within,eta_squared,omega_squared}",
        "stats",
    ),
    (
        "kruskal_wallis",
        "kruskal_wallis(groups) → Record{h_statistic,p_value,epsilon_squared}",
        "stats",
    ),
    (
        "tukey_hsd",
        "tukey_hsd(groups, options?) → Record{comparisons,critical_value}",
        "stats",
    ),
    (
        "pairwise_ttest",
        "pairwise_ttest(groups, options?) → Record{adjustment,comparisons}",
        "stats",
    ),
    ("chi_square", "chi_square(observed, expected) → Record{chi2, statistic, p_value, df}", "stats"),
    ("chi_square_contingency", "chi_square_contingency(table, {correct}?) → Record{statistic, chi2, p_value, df, rows, columns, yates_correction, expected}", "stats"),
    ("breslow_day_test", "breslow_day_test(strata, {tarone}?) → Record{statistic, p_value, df, common_odds_ratio, breslow_day_statistic, tarone_statistic, method}", "stats"),
    ("permutation_test", "permutation_test(a, b, statistic, n_permutations=10000) → Record{observed_statistic, p_value, n_permutations}", "stats"),
    ("fisher_exact", "fisher_exact(a, b, c, d, {confidence}?) → Record{p_value, odds_ratio, confidence_interval, conditional_odds_ratio, conditional_confidence_interval}", "stats"),
    ("wilcoxon", "wilcoxon(a, b, {alternative, method, continuity}?) → Record{u_statistic, u_group_a, p_value, effect_size, rank_biserial, method}", "stats"),
    ("wilcoxon_paired", "wilcoxon_paired(before, after, options?) → Record{v_statistic,p_value,effect_size}", "stats"),
    ("p_adjust", "p_adjust(p_values, method) → List[Float]", "stats"),
    ("normalize", "normalize(values, method) → List[Float]", "stats"),
    ("predictive_train", "predictive_train(table, {target,method,seed,resamples,...}?) → Record{parameters,metrics,tuning,resamples,importance}", "stats"),
    ("predictive_predict", "predictive_predict(model, table, {type: \"class\"|\"prob\"|\"both\"}?) → List|Table", "stats"),
    ("predictive_compare", "predictive_compare(models) → Record{summary,resamples,best_model}", "stats"),
    ("predictive_importance_plot", "predictive_importance_plot(model_or_table, options?) → Str", "stats"),
    ("predictive_resample_plot", "predictive_resample_plot(comparison_or_table, options?) → Str", "stats"),
    ("seasonal_forecast", "seasonal_forecast(table, {date,value,periods,frequency_days,period_days,...}?) → Record{forecast,components}", "stats"),
    ("seasonal_forecast_plot", "seasonal_forecast_plot(forecast, options?) → Str", "stats"),
    ("seasonal_components_plot", "seasonal_components_plot(forecast, options?) → Str", "stats"),
    ("grouped_density_plot", "grouped_density_plot(values, groups, options?) → Str", "stats"),
    ("grouped_bar_plot", "grouped_bar_plot(categories, groups, {facets,...}?) → Str", "stats"),
    ("grouped_boxplot_plot", "grouped_boxplot_plot(values, categories, groups, options?) → Str", "stats"),
    ("event_timeline_plot", "event_timeline_plot(table, {id,date,value,group,facet,...}?) → Str", "stats"),
    // Guided exploration. These are the builtins the `statistics` package wraps;
    // scripts normally reach them as `stats_explore(...)` after
    // `import "statistics" as stat`. Every analysis here returns a Record
    // carrying `kind` and `schema` alongside the evidence, and every plot
    // returns a Str holding SVG or ASCII depending on `options.format`. None of
    // them modify their input or choose a test: `input_modified` and
    // `automatic_choice` are fields you can assert on.
    (
        "stats_explore",
        "stats_explore(values, options?) → Record{kind,summary,shape,outliers,alternatives,limitations}",
        "stats",
    ),
    (
        "stats_compare",
        "stats_compare(values, groups, options?) → Record{kind,groups,alternatives,limitations}",
        "stats",
    ),
    (
        "stats_relationship",
        "stats_relationship(x, y, options?) → Record{kind,pearson,spearman,slope,intercept}",
        "stats",
    ),
    (
        "stats_categories",
        "stats_categories(values, options?) → Record{kind,levels,modes,rare_levels}",
        "stats",
    ),
    (
        "stats_guide",
        "stats_guide(report, context?) → Record",
        "stats",
    ),
    (
        "stats_explain",
        "stats_explain(report, detail?) → Str",
        "stats",
    ),
    (
        "stats_shape",
        "stats_shape(values, options?) → Record{kind,evidence,sensitivity}",
        "stats",
    ),
    (
        "stats_uncertainty",
        "stats_uncertainty(values, options?) → Record{estimate,lower,upper,seed,method}",
        "stats",
    ),
    (
        "stats_means",
        "stats_means(values, options?) → Record{arithmetic_mean,geometric_mean,harmonic_mean,median,centre_spread_pairs}",
        "stats",
    ),
    (
        "stats_preprocess",
        "stats_preprocess(values, options?) → Record{issues,suggestions,automatic_changes}",
        "stats",
    ),
    (
        "stats_transform_preview",
        "stats_transform_preview(values, method, options?) → Record{before,after,input_modified}",
        "stats",
    ),
    (
        "stats_distribution_clues",
        "stats_distribution_clues(values, options?) → Record{candidates,model_selected}",
        "stats",
    ),
    (
        "stats_profile",
        "stats_profile(table, options?) → Record{columns,missingness,duplicate_rows,design}",
        "stats",
    ),
    (
        "stats_missingness",
        "stats_missingness(table, options?) → Record{columns,missing_by_row,co_missing}",
        "stats",
    ),
    (
        "stats_design_check",
        "stats_design_check(table, options?) → Record{groups,repeated_subjects,design_clues,issues}",
        "stats",
    ),
    (
        "stats_associations",
        "stats_associations(table, options?) → Record{pairs,high_association_pairs,threshold}",
        "stats",
    ),
    (
        "stats_scan",
        "stats_scan(table, options?) → Record{profile,associations,recommendations}",
        "stats",
    ),
    (
        "stats_report",
        "stats_report(table, options?) → Record{format,content,provenance}",
        "stats",
    ),
    (
        "stats_normalization_guide",
        "stats_normalization_guide(matrix, options?) → Record{data_type,suggestions,automatic_changes}",
        "stats",
    ),
    (
        "stats_omics_profile",
        "stats_omics_profile(matrix, options?) → Record{modality,suggestions,automatic_changes}",
        "stats",
    ),
    (
        "stats_linear_diagnostics",
        "stats_linear_diagnostics(x, y, options?) → Record{residual_mse,normal_qq_correlation,cook_distances}",
        "stats",
    ),
    (
        "stats_multiple_linear_diagnostics",
        "stats_multiple_linear_diagnostics(predictors, outcome, options?) → Record{coefficients,maximum_vif,validation_rmse}",
        "stats",
    ),
    (
        "stats_robust_linear_diagnostics",
        "stats_robust_linear_diagnostics(predictors, outcome, options?) → Record{coefficients,weights,converged}",
        "stats",
    ),
    (
        "stats_glm_diagnostics",
        "stats_glm_diagnostics(predictors, outcome, options?) → Record{coefficients,residual_deviance,aic,converged,iterations}",
        "stats",
    ),
    (
        "stats_random_intercept_model",
        "stats_random_intercept_model(predictors, outcome, clusters, options?) → Record{fixed_effects,random_intercept_variance,residual_variance,intraclass_correlation}",
        "stats",
    ),
    (
        "stats_cox_diagnostics",
        "stats_cox_diagnostics(time, event, predictors, {ties: \"breslow\"|\"efron\", ...}?) → Record{coefficients,partial_log_likelihood,likelihood_ratio,baseline_hazard,converged}",
        "stats",
    ),
    (
        "stats_weighted_summary",
        "stats_weighted_summary(values, weights, options?) → Record{weighted_mean,effective_sample_size}",
        "stats",
    ),
    (
        "stats_time_series_diagnostics",
        "stats_time_series_diagnostics(values, options?) → Record{autocorrelations,ljung_box_p_value,trend_per_observation}",
        "stats",
    ),
    (
        "stats_cluster_diagnostics",
        "stats_cluster_diagnostics(values, clusters, options?) → Record{intraclass_correlation,approximate_unequal_independence_design_effect}",
        "stats",
    ),
    (
        "stats_decision_map",
        "stats_decision_map(options?) → Record{paths,automatic_choice}",
        "stats",
    ),
    (
        "stats_distribution_plot",
        "stats_distribution_plot(values, options?) → Str",
        "stats",
    ),
    (
        "stats_distribution_ascii",
        "stats_distribution_ascii(values, options?) → Str",
        "stats",
    ),
    (
        "stats_normal_diagram",
        "stats_normal_diagram(values?, options?) → Str",
        "stats",
    ),
    (
        "stats_visualize",
        "stats_visualize(report, options?) → Str",
        "stats",
    ),
    (
        "stats_normal_qq_plot",
        "stats_normal_qq_plot(values, options?) → Str",
        "stats",
    ),
    (
        "stats_group_plot",
        "stats_group_plot(values, groups, options?) → Str",
        "stats",
    ),
    (
        "stats_facet_plot",
        "stats_facet_plot(values, facets, options?) → Str",
        "stats",
    ),
    (
        "stats_relationship_plot",
        "stats_relationship_plot(x, y, options?) → Str",
        "stats",
    ),
    (
        "scatterplot_matrix",
        "scatterplot_matrix(table, options?) → Str",
        "stats",
    ),
    (
        "stats_categorical_plot",
        "stats_categorical_plot(values, options?) → Str",
        "stats",
    ),
    (
        "stats_missingness_plot",
        "stats_missingness_plot(table, options?) → Str",
        "stats",
    ),
    (
        "stats_linear_diagnostic_plot",
        "stats_linear_diagnostic_plot(x, y, options?) → Str",
        "stats",
    ),
    (
        "stats_overview_ascii",
        "stats_overview_ascii(table, options?) → Str",
        "stats",
    ),
    ("lm", "lm(x_or_formula, y_or_table, options?) → Record", "stats"),
    ("model_matrix", "model_matrix(table, formula, options?) → Matrix", "stats"),
    // Map/Record
    ("keys", "keys(map_or_record) → List[Str]", "map"),
    ("values", "values(map_or_record) → List", "map"),
    ("merge", "merge(a, b) → Map|Record", "map"),
    ("has_key", "has_key(map, key) → Bool", "map"),
    ("remove_key", "remove_key(map_or_record, key) → Map|Record", "map"),
    // Table
    ("table", "table(records) → Table", "table"),
    ("collect", "collect(source) → List|Table", "stream"),
    ("count", "count(collection) → Int", "table"),
    ("take", "take(collection, n) → List|Table", "list"),
    ("next", "next(stream) → Value|Nil", "stream"),
    // FS
    ("read_text", "read_text(path) → Str", "fs"),
    ("write_text", "write_text(path, text) → Nil", "fs"),
    ("read_lines", "read_lines(path) → List[Str]", "fs"),
    ("write_lines", "write_lines(path, lines) → Nil", "fs"),
    ("append_text", "append_text(path, text) → Nil", "fs"),
    ("file_exists", "file_exists(path) → Bool", "fs"),
    ("is_dir", "is_dir(path) → Bool", "fs"),
    ("is_file", "is_file(path) → Bool", "fs"),
    ("file_size", "file_size(path) → Int", "fs"),
    ("list_dir", "list_dir(path) → List[Record{name, size, is_dir}]", "fs"),
    ("mkdir", "mkdir(path) → Nil", "fs"),
    ("remove", "remove(path) → Nil", "fs"),
    ("copy_file", "copy_file(src, dst) → Str (path)", "fs"),
    ("rename_file", "rename_file(src, dst) → Str (path)", "fs"),
    ("basename", "basename(path) → Str", "fs"),
    ("dirname", "dirname(path) → Str (path)", "fs"),
    ("extension", "extension(path) → Str", "fs"),
    ("path_join", "path_join(base, part, more...) → Str (path)", "fs"),
    ("abs_path", "abs_path(path) → Str (path)", "fs"),
    ("glob", "glob(pattern) → List[Str]", "fs"),
    ("temp_file", "temp_file() → Str (path)", "fs"),
    ("temp_dir", "temp_dir() → Str (path)", "fs"),
    ("http_get", "http_get(url, headers?) → Record{status, body, headers}", "api"),
    ("http_post", "http_post(url, body, headers?) → Record{status, body, headers}", "api"),
    ("download", "download(url, path?) → Record{path, size, url}", "transfer"),
    ("upload", "upload(path, url, headers?) → Record{status, size, body}", "transfer"),
    ("ref_genome", "ref_genome(name, path?) → Record{path, name, description, cached}", "transfer"),
    ("bio_fetch", "bio_fetch(name, path?) → Record{path, name, category, description, cached}", "transfer"),
    ("bio_sources", "bio_sources(category?) → Table", "transfer"),
    // Plot
    (
        "layered_plot",
        "layered_plot(table, opts?) -> Str (SVG) | Record",
        "plot",
    ),
    ("plot_spec", "plot_spec(table, {type, x, y, title, subtitle, caption, width, height, theme}?) → Record", "plot"),
    ("render_plot", "render_plot(spec, {format, width, height}?) → Str", "plot"),
    ("plot_grid", "plot_grid(plots, {columns, widths, heights, layout, gap, panel_width, panel_height, panel_labels, shared_xlabel, shared_ylabel, legend, title, format}?) → Str (SVG) | Record", "plot"),
    ("boxplot_data", "boxplot_data(list_or_table, {method, coef}?) → Record{schema, kind, method, coefficient, groups, outliers}", "plot"),
    ("ecdf_data", "ecdf_data(values) → Record{schema, kind, n, dropped_non_finite, data}", "plot"),
    ("normal_qq_data", "normal_qq_data(values) → Record{schema, kind, plotting_position, n, line_intercept, line_slope, data}", "plot"),
    ("violin_data", "violin_data(values, {bandwidth, adjust, points}?) → Record{schema, kind, kernel, bandwidth, bandwidth_method, n, data}", "plot"),
    ("linear_fit_data", "linear_fit_data(x, y, {confidence, at}?) → Record{schema, kind, n, slope, intercept, residual_standard_error, data, ...}", "plot"),
    ("categorical_data", "categorical_data(values) → Record{schema, kind, ordering, n_total, n_observed, missing, data}", "plot"),
    ("missingness_data", "missingness_data(table, {max_rows, max_columns}?) → Record{schema, kind, n_rows, n_columns, missing_cells, column_summary, cells, ...}", "plot"),
    (
        "plot",
        "plot(table, opts?) → Str (SVG) | Record",
        "plot",
    ),
    ("heatmap", "heatmap(data, {colors, center, row_labels, col_labels, na_color, cluster, show_values, title, theme, palette, legend_title, names, format}?) → Str (SVG) | Record", "plot"),
    ("histogram", "histogram(list, {bins, breaks, bin_rule, closed, right, include_lowest, title, xlabel, ylabel, theme, width, height}?) → Str (SVG)", "plot"),
    (
        "mosaic_plot",
        "mosaic_plot(table, opts?) -> Str (SVG) | Record",
        "plot",
    ),
    (
        "mosaic_data",
        "mosaic_data(table, opts?) -> Record",
        "plot",
    ),
    ("histogram_data", "histogram_data(values, {bins, breaks, closed, right, include_lowest}?) → Record{schema, kind, method, closure, include_lowest, n_total, n_finite, n_included, bins, ...}", "plot"),
    ("ecdf_plot", "ecdf_plot(values, {title, width, height}?) → Str (SVG)", "plot"),
    ("density_plot", "density_plot(values, {bandwidth, title, width, height}?) → Str (SVG)", "plot"),
    ("volcano", "volcano(table, {fc, p, fc_threshold, p_threshold, title, theme, width, height, names, name_col, format}?) → Str (SVG) | Record", "plot"),
    ("dispersion_plot", "dispersion_plot(fit, {title, xlabel, ylabel, width, height}?) → Str (SVG)", "plot"),
    ("ma_plot", "ma_plot(table, {a, m, alpha, p, y_limits, x_scale, title, theme, width, height, names, name_col, format}?) → Str (SVG) | Record", "plot"),
    ("save_svg", "save_svg(svg_or_spec, path, {profile, width_mm, height_mm, font}?) → Str (path)", "plot"),
    ("save_pdf", "save_pdf(svg_or_spec, path, {width_mm, height_mm}?) → Str (path)", "plot"),
    ("save_png", "save_png(svg_or_spec, path, {scale, dpi}?) → Str (path)", "plot"),
    ("genome_track", "genome_track(table, {chromosome, region_start, region_end, label, max_labels, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("lollipop", "lollipop(table, {pos, label, length, max_labels, title, theme, palette, format}?) → Str (SVG) | Record", "plot"),
    ("sashimi", "sashimi(junctions_or_record, {chromosome, region_start, region_end, max_labels, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("hist", "hist(values, bins=10) → Str", "plot"),
    ("circos", "circos(data, {title, width, height, gap_degrees, start_degrees, track_width, track_gap, max_labels}?) → Str (SVG) | Record", "plot"),
    // SVG, not ASCII: scatter builds the same document plot() does. The comment
    // below claims these were verified against the implementations; this one was
    // not, and the wrong return type is the sort of thing a reader only
    // discovers by printing the first forty characters.
    ("scatter", "scatter(list1, list2) → Str (SVG)", "plot"),
    // Signatures verified against each implementation's argument handling.
    // Without these the metadata falls back to `name(arg1, arg2?)`, which made
    // the whole plot family undocumentable and invisible to the arity checker.
    ("umap_plot", "umap_plot(points, {color, color_col, label_col, feature, point_size, aspect, title, xlab, ylab, theme, palette, names, name_col, format}?) → Str (SVG) | Record | Nil", "plot"),
    ("pca_plot", "pca_plot(data, {color, group_col, labels, precomputed, pc1_col, pc2_col, pc1_variance_percent, pc2_variance_percent, title, theme, palette, names, name_col, format}?) → Str (SVG) | Record | Nil", "plot"),
    // The single-cell figures. Each was added without an entry here, so each
    // was documented as `name(arg1, arg2?)` - which is how the whole plot
    // family became undocumentable the first time.
    ("feature_plot", "feature_plot(points, {feature, color, label_col, point_size, title, theme, palette, names, name_col, format}?) → Str (SVG) | Record | Nil", "plot"),
    ("elbow_plot", "elbow_plot(variance_ratios, {title, x_label, y_label, color, line_width, point_radius, x_breaks, y_breaks, theme, width, height}?) → Str (SVG)", "plot"),
    ("violin_plot", "violin_plot(data, {value, group, title, theme, palette, legend, width, height, format}?) → Str (SVG) | Record", "plot"),
    ("variable_feature_plot", "variable_feature_plot(data, {n, label, genes, highlight, y, mean_col, dispersion_col, gene_col, title, width, height}?) → Str (SVG)", "plot"),
    ("dot_plot", "dot_plot(matrix, clusters, {genes, features, title, width, height, theme, palette, format}?) → Str (SVG) | Record", "plot"),
    ("violin", "violin(data, {ylab, title, subtitle, caption, theme, palette, width, height, format}?) → Str (SVG) | Record | Nil", "plot"),
    ("clustered_heatmap", "clustered_heatmap(data, {order, linkage, distance, dendrogram, row_labels, col_labels, column_annotations, colors, border, column_label_angle, row_labels_side, center, title, theme, palette, names, format}?) → Str (SVG) | Record | Nil", "plot"),
    ("manhattan", "manhattan(table, {chrom, pos, p, threshold, label, highlight, title, theme, palette, names, name_col, format}?) → Str (SVG) | Record", "plot"),
    ("qq_plot", "qq_plot(pvalues, {confidence, envelope, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("rainfall", "rainfall(table, {chrom, pos, short_distance, medium_distance, duplicate_floor, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("ideogram", "ideogram(table, {chrom, start, end, stain, band, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("cnv_plot", "cnv_plot(table, {chrom, start, end, ratio, gain_threshold, loss_threshold, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("coverage_track", "coverage_track(data, {chromosome, region_start, region_end, color, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("kaplan_meier", "kaplan_meier(times_or_table, events_or_options?, options?) → Record{times, survival, ci_lower, ci_upper, at_risk, interval}|Str (SVG)", "plot"),
    ("roc_curve", "roc_curve(table, {score, label, show_auc, title, theme, format}?) → Str (SVG) | Record", "plot"),
    ("forest_plot", "forest_plot(table, {label, estimate, lower, upper, weight, scale, reference, title, theme, names, format}?) → Str (SVG) | Record", "plot"),
    ("density", "density(data, {bandwidth, title, xlab, ylab, width, height, theme, palette, format}?) → Str (SVG) | Nil", "plot"),
    ("boxplot", "boxplot(data, {width, format}?) → Nil", "plot"),
    ("sparkline", "sparkline(values) → Str", "plot"),
    ("heatmap_ascii", "heatmap_ascii(data, {chars, label, format}?) → Nil", "plot"),
    ("quality_plot", "quality_plot(quality, {width, height, format}?) → Nil | Str (SVG)", "plot"),
    ("bar_chart", "bar_chart(data, {width, sort, limit, label, value, format}?) → Nil", "plot"),
    // Sequence dot-matrix, NOT the expression dot plot of scanpy/Seurat.
    ("dotplot", "dotplot(seq1, seq2, {window, threshold, width, height, format}?) → Nil | Str (SVG)", "plot"),
    // Matrix
    ("matrix", "matrix(rows) → Matrix", "matrix"),
    ("zeros", "zeros(nrow, ncol) → Matrix", "matrix"),
    ("eye", "eye(n) → Matrix", "matrix"),
    ("dim", "dim(matrix) → List[Int]", "matrix"),
    ("transpose", "transpose(matrix) → Matrix", "matrix"),
    ("dot", "dot(a, b) → Matrix", "matrix"),
    ("pca", "pca(data, n_components?, {sign}?) → Record{scores, loadings, explained_variance, explained_variance_ratio, mean}", "stats"),
    ("cor_matrix", "cor_matrix(matrix) → Matrix", "matrix"),
    // Enrichment
    ("read_gmt", "read_gmt(path) → Map", "enrich"),
    ("enrich", "enrich(genes, sets, bg) → Table", "enrich"),
    ("gsea", "gsea(ranked, sets, seed?) → Table", "enrich"),
    ("gsea_multilevel", "gsea_multilevel(ranked, sets, {min_size, max_size, weight, ties, seed, permutations, sample_size, smallest_p, gene_col, score_col}?) → Record", "enrich"),
    ("running_enrichment", "running_enrichment(ranked, genes, {weight, ties, gene_col, score_col}?) → Record", "enrich"),
    ("gsea_plot", "gsea_plot(ranked, genes, {title, weight, ties, gene_col, score_col, width, height, theme, format}?) → Str (SVG)", "plot"),
    ("parse_gmt", "parse_gmt(text) → Map", "enrich"),
    // Bio
    ("dna", "dna(text) → DNA", "bio"),
    (
        "reverse_complement",
        "reverse_complement(seq) → DNA|RNA",
        "bio",
    ),
    ("transcribe", "transcribe(dna) → RNA", "bio"),
    ("translate", "translate(rna|dna, options?) → Protein", "bio"),
    ("gc_content", "gc_content(seq, {ambiguous}?) → Float", "bio"),
    ("read_fasta", "read_fasta(path, region?) → Table", "bio"),
    ("fasta_stats", "fasta_stats(path) → Record{count, total_bp, min_length, max_length, mean_length, median_length, n50, mean_gc, lengths, gc_values}", "bio"),
    ("read_fastq", "read_fastq(path) → Table", "bio"),
    ("read_bed", "read_bed(path, region?) → Table", "bio"),
    ("read_gff", "read_gff(path, region?) → Table", "bio"),
    ("read_gtf", "read_gtf(path) → List[Record]", "bio"),
    ("read_vcf", "read_vcf(path, region?) → List[Variant]", "bio"),
    ("write_fasta", "write_fasta(records, path) → Int", "bio"),
    ("write_fastq", "write_fastq(records, path) → Int", "bio"),
    ("write_bed", "write_bed(records, path) → Int", "bio"),
    ("write_vcf", "write_vcf(records, path) → Int", "bio"),
    ("write_gff", "write_gff(records, path) → Int", "bio"),
    ("validate", "validate(path) → Record{valid, format, errors, lines_checked}", "bio"),
    ("vcf_filter", "vcf_filter(table, min_qual?, require_pass?) → Table", "bio"),
    ("align", "align(seq1, seq2, mode=\"global\", match=2, mismatch=-1, gap=-2, gap_open=0, matrix?) → Record{score, identity, gaps, cigar, aligned1, aligned2, aligned_a, aligned_b, start1, end1, start2, end2}", "bio"),
    ("edit_distance", "edit_distance(seq1, seq2) → Int", "bio"),
    ("hamming_distance", "hamming_distance(seq1, seq2) → Int", "bio"),
    ("msa", "msa(sequences) → Record{sequences, names, n_seqs, length}", "bio"),
    ("distance_matrix", "distance_matrix(alignment, {model}?) → Matrix", "bio"),
    ("conservation_scores", "conservation_scores(alignment) → List[Float]", "bio"),
    ("interval", "interval(chrom, start, end, strand?) → Interval", "bio"),
    // API
    ("ncbi_search", "ncbi_search(db, query, max?) → List[Str]", "api"),
    ("ncbi_gene", "ncbi_gene(query, max?) → Record|List[Str]", "api"),
    ("ensembl_gene", "ensembl_gene(id) → Record{id, symbol, description, species, biotype, chromosome, start, end, strand, canonical_transcript}", "api"),
    ("uniprot_entry", "uniprot_entry(accession) → Record{accession, name, organism, sequence_length, gene_names, function}", "api"),
    ("uniprot_search", "uniprot_search(query, limit?) → List[Record]", "api"),
    ("pdb_entry", "pdb_entry(pdb_id) → Record{id, title, method, resolution, release_date, organism}", "api"),
    ("kegg_get", "kegg_get(entry) → Str", "api"),
    ("go_term", "go_term(go_id) → Record{id, name, aspect, definition, is_obsolete}", "api"),
    // Hash
    ("md5", "md5(text) → Str (hex)", "hash"),
    ("sha256", "sha256(text) → Str (hex)", "hash"),
    ("sha512", "sha512(text) → Str (hex)", "hash"),
    ("crc32", "crc32(text) → Int", "hash"),
    ("hmac_sha256", "hmac_sha256(data, key) → Str (hex)", "hash"),
    ("base64_encode", "base64_encode(text) → Str", "hash"),
    ("base64_decode", "base64_decode(text) → Str", "hash"),
    ("sketch", "sketch(seq, k?, n?) → List[Int]", "hash"),
    ("sketch_dist", "sketch_dist(a, b) → Float", "hash"),
    // DateTime
    ("now", "now() → Str", "datetime"),
    ("timestamp", "timestamp() → Int", "datetime"),
    ("timestamp_ms", "timestamp_ms() → Int", "datetime"),
    ("date_format", "date_format(date, fmt) → Str", "datetime"),
    ("date_parse", "date_parse(text, fmt) → Str", "datetime"),
    ("date_add", "date_add(date, amount, unit) → Str", "datetime"),
    ("date_diff", "date_diff(date1, date2, unit) → Int", "datetime"),
    ("year", "year(date) → Int", "datetime"),
    ("month", "month(date) → Int", "datetime"),
    ("day", "day(date) → Int", "datetime"),
    ("weekday", "weekday(date) → Str", "datetime"),
    // Text processing
    ("grep", "grep(input, pattern, {invert, count, ignore_case, line_numbers}?) → List|Int", "text"),
    ("grep_count", "grep_count(input, pattern) → Int", "text"),
    ("lines", "lines(text) → List[Str]", "text"),
    ("cut", "cut(text, delimiter, fields) → List", "text"),
    ("paste", "paste(left, right, sep?) → List[Str]", "text"),
    ("uniq_count", "uniq_count(list) → List[Record{value, count}]", "text"),
    ("wc", "wc(input) → Record{lines, words, chars, bytes}", "text"),
    ("tee", "tee(value, path) → Value", "text"),
    ("shell", "shell(command, stdin?) → Record{stdout, stderr, exit_code}", "text"),
    ("count_lines", "count_lines(path) → Int", "text"),
    ("stream_lines", "stream_lines(path) → Stream", "stream"),
    ("stream_concat", "stream_concat(a, b) → Stream", "stream"),
    // Type predicates
    ("is_nil", "is_nil(value) → Bool", "type"),
    ("is_int", "is_int(value) → Bool", "type"),
    ("is_float", "is_float(value) → Bool", "type"),
    ("is_num", "is_num(value) → Bool", "type"),
    ("is_str", "is_str(value) → Bool", "type"),
    ("is_bool", "is_bool(value) → Bool", "type"),
    ("is_list", "is_list(value) → Bool", "type"),
    ("is_map", "is_map(value) → Bool", "type"),
    ("is_record", "is_record(value) → Bool", "type"),
    ("is_table", "is_table(value) → Bool", "type"),
    ("is_function", "is_function(value) → Bool", "type"),
    ("is_dna", "is_dna(value) → Bool", "type"),
    ("is_rna", "is_rna(value) → Bool", "type"),
    ("is_protein", "is_protein(value) → Bool", "type"),
    ("is_interval", "is_interval(value) → Bool", "type"),
    ("is_matrix", "is_matrix(value) → Bool", "type"),
    ("is_stream", "is_stream(value) → Bool", "type"),
    ("is_range", "is_range(value) → Bool", "type"),
    ("is_enum", "is_enum(value) → Bool", "type"),
    ("is_set", "is_set(value) → Bool", "type"),
    ("is_regex", "is_regex(value) → Bool", "type"),
    ("is_future", "is_future(value) → Bool", "type"),
    // Container
    ("container_available", "container_available() → Record{runtime, version, image_dir}", "container"),
    ("container_run", "container_run(image, cmd, {mount, workdir, env}?) → Record{stdout, stderr, exit_code}", "container"),
    ("container_pull", "container_pull(image) → Record{image, storage, hint}", "container"),
    ("tool", "tool(name, cmd, {mount, workdir, env}?) → Record{stdout, stderr, exit_code}", "container"),
    ("tool_search", "tool_search(query, {limit, offset, sort, order}?) → List[Record]", "container"),
    ("tool_popular", "tool_popular(limit?) → List[Record]", "container"),
    ("tool_info", "tool_info(name) → Record{name, description, organization, url, tool_url, pulls, versions}", "container"),
    ("tool_pull", "tool_pull(name, version?) → Record{image, storage, hint}", "container"),
    ("tool_list", "tool_list() → List[Str]", "container"),
    ("tool_available", "tool_available() → Record{runtime, version, image_dir}", "container"),
    // LLM
    ("chat", "chat(message, context?) → Str", "llm"),
    ("chat_code", "chat_code(description, context?) → Str", "llm"),
    ("llm_models", "llm_models() → Record{configured, provider, model, base_url, env_vars}", "llm"),
    // Units
    ("bp", "bp(n) → Int", "bio"),
    ("kb", "kb(n) → Int", "bio"),
    ("mb", "mb(n) → Int", "bio"),
    ("gb", "gb(n) → Int", "bio"),
    // Generators
    ("help", "help(fn) → Str", "core"),
    ("gen_int", "gen_int(min_or_max, max?, seed?) → Int", "core"),
    ("gen_float", "gen_float() → Float", "core"),
    ("gen_str", "gen_str(length=10) → Str", "core"),
    // Parallel + property testing
    ("par_map", "par_map(list, fn) → List", "hof"),
    ("par_filter", "par_filter(list, predicate) → List", "hof"),
    ("prop_test", "prop_test(property_fn, generator_fn, iterations) → Record", "hof"),
    // Transfer protocols
    ("ftp_download", "ftp_download(url, path?) → Record{path, size, protocol}", "transfer"),
    ("ftp_list", "ftp_list(url) → List[Record]", "transfer"),
    ("ftp_upload", "ftp_upload(path, url) → Record{size, protocol}", "transfer"),
    ("sftp_download", "sftp_download(url, path?) → Record{path, size, protocol}", "transfer"),
    ("sftp_upload", "sftp_upload(path, url) → Record{size, protocol}", "transfer"),
    ("scp", "scp(source, dest) → Record{source, dest, protocol}", "transfer"),
    ("s3_download", "s3_download(s3_url, path?) → Record{path, size, protocol}", "transfer"),
    ("s3_upload", "s3_upload(path, s3_url) → Record{size, protocol}", "transfer"),
    ("s3_list", "s3_list(s3_url, recursive?) → List[Record]", "transfer"),
    ("gcs_download", "gcs_download(gs_url, path?) → Record{path, size, protocol}", "transfer"),
    ("gcs_upload", "gcs_upload(path, gs_url) → Record{size, protocol}", "transfer"),
    ("rsync", "rsync(source, dest, {compress, delete, dry_run, exclude}?) → Record{source, dest, protocol}", "transfer"),
    ("aspera_download", "aspera_download(url, dest?) → Record{path, protocol}", "transfer"),
    ("sra_prefetch", "sra_prefetch(accession, outdir?) → Record{path, accession, output_dir}", "transfer"),
    ("sra_fastq", "sra_fastq(accession, outdir?) → Record{accession, output_dir, files}", "transfer"),
    // Set operations
    ("set", "set(list) → Set", "list"),
    ("union", "union(set1, set2) → Set", "list"),
    ("intersection", "intersection(set1, set2) → Set", "list"),
    ("difference", "difference(set1, set2) → Set", "list"),
    ("symmetric_difference", "symmetric_difference(set1, set2) → Set", "list"),
    ("is_subset", "is_subset(a, b) → Bool", "list"),
    ("is_superset", "is_superset(a, b) → Bool", "list"),
    // Async
    ("await_all", "await_all(futures) → List", "hof"),
    // Decorators
    ("memoize", "memoize(fn) → Function", "hof"),
    ("time_it", "time_it(fn) → Function", "hof"),
    ("once", "once(fn) → Function", "hof"),
    // Genomic range queries
    ("interval_tree", "interval_tree(intervals) → Record", "coord"),
    ("query_overlaps", "query_overlaps(tree, chrom, start, end) → Table", "coord"),
    ("query_nearest", "query_nearest(tree, chrom, pos, k?) → Table", "coord"),
    ("coverage", "coverage(tree_or_intervals, chrom?, start?, end?) → Table|Nil", "coord"),
    // Sequence pattern matching
    ("motif_find", "motif_find(seq, pattern) → List[Record{start, end, match}]", "bio"),
    ("motif_count", "motif_count(seq, pattern) → Int", "bio"),
    ("consensus", "consensus(sequences) → Str", "bio"),
    ("pwm", "pwm(sequences) → List[Record{A, C, G, T}]", "bio"),
    ("pwm_scan", "pwm_scan(seq, pwm, threshold?) → List[Record{pos, score}]|Table", "bio"),
    // Pipeline
    ("pipeline_steps", "pipeline_steps(pipeline) → Table{step, name, plugin, params, depends_on}", "bio"),
    // GAP 1: Coordinate systems
    ("coord_bed", "coord_bed(region) → Record", "coord"),
    ("coord_vcf", "coord_vcf(region) → Record", "coord"),
    ("coord_gff", "coord_gff(region) → Record", "coord"),
    ("coord_sam", "coord_sam(region) → Record", "coord"),
    ("coord_convert", "coord_convert(region, to_system) → Record", "coord"),
    ("coord_system", "coord_system(region) → Str", "coord"),
    ("coord_check", "coord_check(a, b) → Bool", "coord"),
    // GAP 2: K-mers
    ("kmer_encode", "kmer_encode(seq, k) → Kmer|List", "kmer"),
    ("kmer_decode", "kmer_decode(kmer) → Str", "kmer"),
    ("kmer_rc", "kmer_rc(kmer) → Kmer", "kmer"),
    ("kmer_canonical", "kmer_canonical(kmer) → Kmer", "kmer"),
    (
        "kmer_count",
        "kmer_count(seq, k, top_n?) → Table|Stream{kmer, count}",
        "kmer",
    ),
    ("kmer_distinct", "kmer_distinct(seqs, k) → Int", "kmer"),
    ("kmer_spectrum", "kmer_spectrum(counts) → Table{frequency, count}", "kmer"),
    ("minimizers", "minimizers(seq, k, w) → List[Record{kmer, pos}]", "kmer"),
    // GAP 3: Streaming
    ("stream_chunks", "stream_chunks(stream, n) → Stream", "stream"),
    ("stream_take", "stream_take(stream, n) → List", "stream"),
    ("stream_skip", "stream_skip(stream, n) → Stream", "stream"),
    ("stream_batch", "stream_batch(stream, n, fn) → List", "stream"),
    ("memory_usage", "memory_usage() → Record{rss_bytes, peak_rss_bytes}", "stream"),
    // GAP 4: Parallel
    ("scatter_by", "scatter_by(list, key_fn) → Map", "hof"),
    ("bench", "bench(fn, args, iterations) → Record{mean_ns, min_ns, max_ns, iterations}", "hof"),
    // GAP 5: Sparse matrix
    ("sparse_matrix", "sparse_matrix(data_or_nrow, ncol?, entries?) → SparseMatrix", "sparse"),
    ("to_dense", "to_dense(sparse) → Matrix", "sparse"),
    ("to_sparse", "to_sparse(matrix) → SparseMatrix", "sparse"),
    ("sparse_get", "sparse_get(sparse, i, j) → Float", "sparse"),
    ("nnz", "nnz(sparse) → Int", "sparse"),
    ("sparse_row_sums", "sparse_row_sums(sparse, columns?) → List[Float]", "sparse"),
    ("sparse_col_sums", "sparse_col_sums(sparse) → List[Float]", "sparse"),
    ("normalize_sparse", "normalize_sparse(sparse, method) → SparseMatrix", "sparse"),
    // Single-cell RNA-seq
    ("read_10x", "read_10x(path, gene_column?) → Record{matrix, genes, barcodes, obs, var, layers, n_cells, n_genes, is_sparse}", "singlecell"),
    ("read_10x_sparse", "read_10x_sparse(path, gene_column?) → Record{matrix, genes, barcodes, obs, var, layers, n_cells, n_genes, is_sparse}", "singlecell"),
    (
        "read_10x_h5",
        "read_10x_h5(path, options?) → Record (CSR counts, obs, var, layers)",
        "singlecell",
    ),
    ("read_anndata", "read_anndata(path) → Record{matrix, genes, barcodes, obs, var, layers, n_cells, n_genes, is_sparse}", "singlecell"),
    (
        "read_h5ad",
        "read_h5ad(path, options?) → Record (matrix, obs, var, layers, obsm, raw)",
        "singlecell",
    ),
    ("write_anndata", "write_anndata(path, object) → Str (path)", "singlecell"),
    ("normalize_total", "normalize_total(matrix, target?) → List|SparseMatrix", "singlecell"),
    ("log1p_transform", "log1p_transform(matrix) → List|SparseMatrix", "singlecell"),
    ("highly_variable_genes", "highly_variable_genes(matrix, n?, method?) → List[Int]", "singlecell"),
    ("cca", "cca(cells_a, cells_b, {k, solver, sweeps, oversample, seed, tolerance, max_iterations, work_extra, initial}?) → Record{u, v, u_raw, v_raw, d, method}", "singlecell"),
    ("harmony_integrate", "harmony_integrate(embedding, batches, {theta, sigma, lambda, max_iter, n_clusters, compact}?) → List|Matrix", "singlecell"),
    ("find_all_markers", "find_all_markers(matrix, clusters, {genes, min_pct, logfc_threshold, only_pos, return_thresh}?) → List[Record{gene, cluster, p_value, p_adj, avg_log2fc, pct_1, pct_2}]", "singlecell"),
    ("cell_qc", "cell_qc(matrix, gene_names?, mito_prefix?) → Table", "singlecell"),
    ("gene_qc", "gene_qc(matrix, gene_names?) → Table", "singlecell"),
    ("select_rows", "select_rows(data, indices) → Table|SparseMatrix|List", "matrix"),
    ("select_cols", "select_cols(matrix, indices) → Matrix|SparseMatrix|List", "matrix"),
    ("matrix_at", "matrix_at(matrix, row, column) → Value", "matrix"),
    ("sc_subset_cells", "sc_subset_cells(object, indices) → Record", "singlecell"),
    ("sc_subset_genes", "sc_subset_genes(object, indices) → Record", "singlecell"),
    ("sc_merge_objects", "sc_merge_objects(left, right, left_batch, right_batch) → Record", "singlecell"),
    ("sc_validate_object", "sc_validate_object(object, strict?) → Record{schema, ok, error_count, warning_count, errors, warnings, checked_fields, dimensions, axes}", "singlecell"),
    ("sc_pca", "sc_pca(matrix, n_components?, center?, {solver, initial, compact}?) → Record{scores, loadings, explained_variance, explained_variance_ratio, mean, n_components, converged, sweeps}", "singlecell"),
    ("knn_graph", "knn_graph(embedding, k?) → List[Record{source, target, distance}]", "singlecell"),
    ("leiden_cluster", "leiden_cluster(embedding, k, resolution?) → List[Int]", "singlecell"),
    ("leiden_graph", "leiden_graph(edges, n_nodes, resolution) → List[Int]", "singlecell"),
    ("doublet_score", "doublet_score(matrix, n_simulated?) → List[Float]", "singlecell"),
    ("cell_cycle_score", "cell_cycle_score(matrix, s_gene_indices, g2m_gene_indices) → List[Record{s_score, g2m_score, phase}]", "singlecell"),
    ("module_score", "module_score(matrix, gene_indices) → List[Float]", "singlecell"),
    ("sc_sctransform", "sc_sctransform(matrix, n_variable_features?, covariates?) → Record{matrix, genes, ranked_genes, theta, intercept, residual_variance, ...}", "singlecell"),
    ("sc_integrate", "sc_integrate(matrix, batch_ids) → List", "singlecell"),
    ("diffusion_pseudotime", "diffusion_pseudotime(embedding, knn_edges, start_cell) → List[Float]", "singlecell"),
    ("lr_score", "lr_score(matrix, cell_labels, lr_pairs) → Table", "singlecell"),
    ("lr_aggregate", "lr_aggregate(lr_scores, pathway_map) → Table", "singlecell"),
    ("spatial_neighbors", "spatial_neighbors(coords, k?) → Table", "singlecell"),
    ("spatial_moransi", "spatial_moransi(values, neighbors) → Float", "singlecell"),
    (
        "spatial_gearysc",
        "spatial_gearysc(expression, edges) → Float",
        "singlecell",
    ),
    ("reference_classify", "reference_classify(query, reference, ref_labels) → Table", "singlecell"),
    ("pseudobulk_aggregate", "pseudobulk_aggregate(matrix, cell_labels, sample_labels) → Table", "singlecell"),
    ("wnn_graph", "wnn_graph(matrix_a, matrix_b, k) → Table", "singlecell"),
    ("velocity_estimate", "velocity_estimate(spliced, unspliced) → List", "singlecell"),
    // GAP 6: Typed table columns
    ("table_col_types", "table_col_types(table) → Record", "table"),
    ("table_set_col_type", "table_set_col_type(table, col, type) → Record{table, schema}", "table"),
    ("table_validate", "table_validate(typed) → Record{valid, errors}", "table"),
    ("table_schema", "table_schema(table) → Record{columns, types, nrow, ncol}", "table"),
    ("table_cast", "table_cast(table, col, type) → Table", "table"),
    // GAP 7: Pipe fusion
    ("pipe_fuse", "pipe_fuse(list, ops...) → List", "hof"),
    // GAP 8: Provenance
    ("with_provenance", "with_provenance(value, meta) → Record{__value, __provenance}", "provenance"),
    ("provenance", "provenance(wrapped) → Record|Nil", "provenance"),
    ("provenance_chain", "provenance_chain(wrapped) → List[Record]", "provenance"),
    ("checkpoint", "checkpoint(name, value) → Value", "provenance"),
    ("resume_checkpoint", "resume_checkpoint(name) → Value|Nil", "provenance"),
    // GAP 10: Bio operations
    ("de_bruijn_graph", "de_bruijn_graph(sequences, k) → Record{nodes, edges}", "bio"),
    ("neighbor_joining", "neighbor_joining(alignment_or_distances, {model}?) → List[Record{name, distance, children}]", "bio"),
    ("to_newick", "to_newick(tree) → Str", "bio"),
    ("umap", "umap(data, n_components, {n_neighbors, n_epochs, min_dist, spread, seed, negative_sample_rate, metric}?) → Matrix", "bio"),
    ("tsne", "tsne(data, n_components, {perplexity, n_iter, learning_rate}?) → Matrix", "bio"),
    ("leiden", "leiden(adjacency, resolution=1.0) → List[Int]", "bio"),
    ("diff_expr", "diff_expr(counts, groups) → Table", "bio"),
    // Type predicates for new types
    ("is_kmer", "is_kmer(value) → Bool", "type"),
    ("is_sparse", "is_sparse(value) → Bool", "type"),
    // Statistics, epidemiology and the variable dictionary
    ("anova_two_way", "anova_two_way(y, a, b, {type, names}?) → Record{table, type, balanced, n, method}", "stats"),
    ("anova_rm", "anova_rm(matrix) → Record{f, df1, df2, p_value, p_value_gg, p_value_hf, epsilon_gg, epsilon_hf, mauchly_w, mauchly_p_value, partial_eta_squared, ...}", "stats"),
    ("dunn_test", "dunn_test(groups, {method}?) → Table", "stats"),
    ("cohen_kappa", "cohen_kappa(rater1, rater2, {weights, conf_level}?) → Record{kappa, se, z, p_value, ci_lower, ci_upper, observed_agreement, expected_agreement, ...}", "stats"),
    ("icc", "icc(matrix, {model, type, unit, conf_level}?) → Record{icc, name, f, df1, df2, p_value, ci_lower, ci_upper, conf_level, subjects, raters}", "stats"),
    ("bland_altman", "bland_altman(a, b, {conf_level}?) → Record{bias, sd, loa_lower, loa_upper, bias_ci_lower, bias_ci_upper, n, ...}", "stats"),
    ("dt", "dt(x, df) → Float", "stats"),
    ("dchisq", "dchisq(x, df) → Float", "stats"),
    ("pchisq", "pchisq(x, df) → Float", "stats"),
    ("qchisq", "qchisq(p, df) → Float", "stats"),
    ("df", "df(x, df1, df2) → Float", "stats"),
    ("pf", "pf(x, df1, df2) → Float", "stats"),
    ("qf", "qf(p, df1, df2) → Float", "stats"),
    ("dgamma", "dgamma(x, shape, rate = 1) → Float", "stats"),
    ("pgamma", "pgamma(x, shape, rate = 1) → Float", "stats"),
    ("qgamma", "qgamma(p, shape, rate = 1) → Float", "stats"),
    ("dbeta", "dbeta(x, a, b) → Float", "stats"),
    ("pbeta", "pbeta(x, a, b) → Float", "stats"),
    ("qbeta", "qbeta(p, a, b) → Float", "stats"),
    ("dlnorm", "dlnorm(x, meanlog = 0, sdlog = 1) → Float", "stats"),
    ("plnorm", "plnorm(x, meanlog = 0, sdlog = 1) → Float", "stats"),
    ("qlnorm", "qlnorm(p, meanlog = 0, sdlog = 1) → Float", "stats"),
    ("dweibull", "dweibull(x, shape, scale = 1) → Float", "stats"),
    ("pweibull", "pweibull(x, shape, scale = 1) → Float", "stats"),
    ("qweibull", "qweibull(p, shape, scale = 1) → Float", "stats"),
    ("qexp", "qexp(p, rate = 1) → Float", "stats"),
    ("qunif", "qunif(p, min = 0, max = 1) → Float", "stats"),
    ("dgeom", "dgeom(k, prob) → Float", "stats"),
    ("pgeom", "pgeom(k, prob) → Float", "stats"),
    ("dnbinom", "dnbinom(k, size, prob) → Float", "stats"),
    ("pnbinom", "pnbinom(k, size, prob) → Float", "stats"),
    ("dhyper", "dhyper(x, m, n, k) → Float", "stats"),
    ("phyper", "phyper(x, m, n, k) → Float", "stats"),
    ("qbinom", "qbinom(p, size, prob) → Int", "stats"),
    ("qpois", "qpois(p, lambda) → Int", "stats"),
    ("mad", "mad(x, constant = 1.4826) → Float", "stats"),
    ("iqr", "iqr(x) → Float", "stats"),
    ("trimmed_mean", "trimmed_mean(x, trim) → Float", "stats"),
    ("winsorize", "winsorize(x, trim) → List[Float]", "stats"),
    ("geometric_mean", "geometric_mean(x) → Float", "stats"),
    ("harmonic_mean", "harmonic_mean(x) → Float", "stats"),
    ("cv", "cv(x) → Float", "stats"),
    ("mcnemar_test", "mcnemar_test(table, correct = true) → Record{statistic, df, p_value, discordant, method}", "stats"),
    ("bartlett_test", "bartlett_test(groups) → Record{statistic, df, p_value, method}", "stats"),
    ("levene_test", "levene_test(groups, center = \"median\") → Record{statistic, df1, df2, p_value, method}", "stats"),
    ("friedman_test", "friedman_test(matrix) → Record{statistic, df, p_value, rank_sums, method}", "stats"),
    ("shapiro_wilk", "shapiro_wilk(x) → Record{statistic, p_value, n, method}", "stats"),
    ("confusion_matrix", "confusion_matrix(actual, predicted) → Record{matrix, labels, accuracy, kappa, per_class, n}", "stats"),
    ("mahalanobis", "mahalanobis(points, center?, cov?) → List[Float]", "stats"),
    ("hotelling_t2", "hotelling_t2(a, b) → Record{t2, f, df1, df2, p_value, mean_difference, method}", "stats"),
    ("cmdscale", "cmdscale(distances, k = 2) → Record{points, eigenvalues, fit}", "stats"),
    ("skewness", "skewness(x, type = 2) → Float", "stats"),
    ("kurtosis", "kurtosis(x, type = 2) → Float", "stats"),
    ("aic", "aic(log_likelihood, k) → Float", "stats"),
    ("bic", "bic(log_likelihood, k, n) → Float", "stats"),
    ("kfold", "kfold(n, k) → List[Record]", "stats"),
    ("runif", "runif(n, min = 0, max = 1) → List[Float]", "stats"),
    ("rexp", "rexp(n, rate = 1) → List[Float]", "stats"),
    ("rgamma", "rgamma(n, shape, rate = 1) → List[Float]", "stats"),
    ("rbeta", "rbeta(n, a, b) → List[Float]", "stats"),
    ("rchisq", "rchisq(n, df) → List[Float]", "stats"),
    ("rlnorm", "rlnorm(n, meanlog = 0, sdlog = 1) → List[Float]", "stats"),
    ("rweibull", "rweibull(n, shape, scale = 1) → List[Float]", "stats"),
    ("fit_distribution", "fit_distribution(x, name) → Record{distribution, parameters, log_likelihood, aic, bic, n}", "stats"),
    ("lda", "lda(points, labels, priors?) → Record{classes, means, covariance, priors, predicted, posterior, accuracy, n, method}", "stats"),
    ("lda_predict", "lda_predict(model, points) → Record{predicted, posterior}", "stats"),
    ("odds_ratio", "odds_ratio(a, b, c, d, conf_level?) → Record", "stats"),
    ("risk_ratio", "risk_ratio(a, b, c, d, conf_level?) → Record", "stats"),
    ("attributable_risk", "attributable_risk(a, b, c, d, conf_level?) → Record", "stats"),
    ("mantel_haenszel", "mantel_haenszel(strata, conf_level?) → Record", "stats"),
    ("diagnostic_accuracy", "diagnostic_accuracy(tp, fp, fn_count, tn, conf_level?) → Record", "stats"),
    ("incidence_rate", "incidence_rate(events, person_time, multiplier?, conf_level?) → Record", "stats"),
    ("prevalence", "prevalence(cases, total, multiplier?, conf_level?) → Record", "stats"),
    ("age_standardize", "age_standardize(cases, pop, std_pop, multiplier?, conf_level?) → Record", "stats"),
    ("survey_mean", "survey_mean(values, weights, conf_level?) → Record", "stats"),
    ("survey_prop", "survey_prop(indicators, weights, conf_level?) → Record", "stats"),
    ("table1", "table1(table, group_col, vars?) → Table", "stats"),
    ("read_sav", "read_sav(path) → Table", "table"),
    ("read_dta", "read_dta(path) → Table", "table"),
    ("read_pzfx", "read_pzfx(path, table?, options?) → Table", "table"),
    ("pzfx_tables", "pzfx_tables(path) → List[Str]", "table"),
    ("read_xpt", "read_xpt(path, dataset?) → Table", "table"),
    ("xpt_members", "xpt_members(path) → List[Str]", "table"),
    ("read_sas", "read_sas(path) → Table", "table"),
    ("read_mzml", "read_mzml(path, options?) → Table", "table"),
    ("mzml_chromatograms", "mzml_chromatograms(path) → Table", "table"),
    ("read_cram", "read_cram(path, region_or_options?) → Table", "bio"),
    ("read_bcf", "read_bcf(path) → List[Variant]", "bio"),
    ("bcf", "bcf(path) → List[Variant]", "bio"),
    ("read_rds", "read_rds(path) → Table|List|Record|Value", "table"),
    ("read_rdata", "read_rdata(path) → Record", "table"),
    ("sparse_row_nnz", "sparse_row_nnz(sparse) → List[Int]", "sparse"),
    ("sparse_col_nnz", "sparse_col_nnz(sparse) → List[Int]", "sparse"),
    ("cram", "cram(path, region_or_options?) → Stream|Table", "bio"),
    ("fit_dose_response", "fit_dose_response(doses, responses, options?) → Record", "stats"),
    ("effective_dose", "effective_dose(fit, levels, options?) → Table", "stats"),
    ("back_calculate", "back_calculate(fit, responses, options?) → Table", "stats"),
    ("predict_dose_response", "predict_dose_response(fit, doses, options?) → Table", "stats"),
    ("set_dataset_label", "set_dataset_label(table, label) → Table", "table"),
    ("set_var_label", "set_var_label(table, col, label?) → Table", "table"),
    ("set_value_labels", "set_value_labels(table, col, labels) → Table", "table"),
    ("set_missing", "set_missing(table, col, codes) → Table", "table"),
    ("set_measure", "set_measure(table, col, measure) → Table", "table"),
    ("apply_missing", "apply_missing(table) → Table", "table"),
    ("decode_labels", "decode_labels(table, cols?) → Table", "table"),
    ("codebook", "codebook(table) → Table", "table"),
    ("col_meta", "col_meta(table, col) → Record", "table"),
    // Tables
    ("select", "select(table, cols...) → Table", "table"),
    ("drop_cols", "drop_cols(table, cols...) → Table", "table"),
    ("rename", "rename(table, old_name, new_name) → Table", "table"),
    ("ncol", "ncol(table_or_matrix) → Int", "table"),
    ("nrow", "nrow(table_or_matrix) → Int", "table"),
    ("colnames", "colnames(table) → List", "table"),
    ("to_records", "to_records(table) → List", "table"),
    ("from_table", "from_table(table) → List", "table"),
    ("from_records", "from_records(records) → Table", "table"),
    ("arrange", "arrange(table, cols...) → Table", "table"),
    ("distinct", "distinct(table, col?) → Table", "table"),
    ("fill_null", "fill_null(table, value) → Table", "table"),
    ("drop_null", "drop_null(table, col?) → Table", "table"),
    ("group_by", "group_by(collection, key) → Map", "table"),
    ("count_by", "count_by(collection, col) → List[Record{key, count}]", "table"),
    ("value_counts", "value_counts(table, col) → Table", "table"),
    ("filter_by", "filter_by(collection, field, op, value) → Table|List", "table"),
    ("multi_filter_by", "multi_filter_by(collection, field, op, value, more...) → Table|List", "table"),
    ("count_where", "count_where(collection, field, op, value) → Int", "table"),
    ("describe", "describe(table) → Table", "table"),
    ("glimpse", "glimpse(table) → Str", "table"),
    ("group_stats", "group_stats(groups, col, stat) → Table", "table"),
    ("col_values", "col_values(table, col) → List", "table"),
    ("col_mean", "col_mean(table, col) → Float", "table"),
    ("col_sum", "col_sum(table, col) → Float", "table"),
    ("col_stdev", "col_stdev(table, col) → Float", "table"),
    ("col_min", "col_min(table, col) → Float", "table"),
    ("col_max", "col_max(table, col) → Float", "table"),
    ("col_width", "col_width(table, width) → Table", "table"),
    ("inner_join", "inner_join(left, right, key) → Table", "table"),
    ("left_join", "left_join(left, right, key) → Table", "table"),
    ("right_join", "right_join(left, right, key) → Table", "table"),
    ("outer_join", "outer_join(left, right, key) → Table", "table"),
    ("semi_join", "semi_join(left, right, key) → Table", "table"),
    ("anti_join", "anti_join(left, right, key) → Table", "table"),
    ("cross_join", "cross_join(left, right) → Table", "table"),
    ("bio_join", "bio_join(left, right, key?, how?) → List[Record]", "table"),
    ("bind_cols", "bind_cols(table, others...) → Table", "table"),
    ("explode", "explode(table, col) → Table", "table"),
    ("unnest", "unnest(table, list_col) → Table", "table"),
    ("pivot_longer", "pivot_longer(table, cols, names_to, values_to) → Table", "table"),
    ("pivot_wider", "pivot_wider(table, names_from, values_from) → Table", "table"),
    ("cross_tab", "cross_tab(table, row_col, col_col, options?) → Table", "table"),
    ("row_number", "row_number(table, {by}?) → Table", "table"),
    ("lag", "lag(table, col, n?, {by}?) → Table", "table"),
    ("lead", "lead(table, col, n?, {by}?) → Table", "table"),
    ("cumsum_col", "cumsum_col(table, col) → Table", "table"),
    ("cummax", "cummax(table, col, {by}?) → Table", "table"),
    ("cummin", "cummin(table, col, {by}?) → Table", "table"),
    ("rolling_mean", "rolling_mean(table, col, window, {by}?) → Table", "table"),
    ("rolling_sum", "rolling_sum(table, col, window, {by}?) → Table", "table"),
    ("rank_col", "rank_col(table, col, method?) → Table", "table"),
    ("bed_intersect", "bed_intersect(a, b, options?) → Table", "table"),
    ("bed_subtract", "bed_subtract(a, b) → Table", "table"),
    ("bed_merge", "bed_merge(a, gap?) → Table", "table"),
    ("bed_closest", "bed_closest(a, b) → Table", "table"),
    ("variant_summary", "variant_summary(variants, group_field?) → Table", "table"),
    ("classify_variants", "classify_variants(variants) → List[Record{chrom, variant_type}]", "table"),
    // Distributions, tests and models
    ("dnorm", "dnorm(x, mean = 0, sd = 1) → Float", "stats"),
    ("pnorm", "pnorm(x, mean = 0, sd = 1) → Float", "stats"),
    ("qnorm", "qnorm(p, mean = 0, sd = 1) → Float", "stats"),
    ("rnorm", "rnorm(n, mean = 0, sd = 1) → List", "stats"),
    ("pt", "pt(t, df) → Float", "stats"),
    ("qt", "qt(p, df) → Float", "stats"),
    ("dbinom", "dbinom(k, n, prob) → Float", "stats"),
    ("pbinom", "pbinom(k, n, prob) → Float", "stats"),
    ("rbinom", "rbinom(n, trials, prob) → List", "stats"),
    ("dpois", "dpois(k, lambda) → Float", "stats"),
    ("ppois", "ppois(k, lambda) → Float", "stats"),
    ("rpois", "rpois(n, lambda) → List", "stats"),
    ("dexp", "dexp(x, rate = 1) → Float", "stats"),
    ("pexp", "pexp(x, rate = 1) → Float", "stats"),
    ("dunif", "dunif(x, min = 0, max = 1) → Float", "stats"),
    ("punif", "punif(x, min = 0, max = 1) → Float", "stats"),
    ("set_seed", "set_seed(n) → Nil", "stats"),
    ("mode", "mode(x) → Float", "stats"),
    ("spearman", "spearman(x, y, options?) → Record", "stats"),
    ("kendall", "kendall(x, y, options?) → Record", "stats"),
    ("mutual_information", "mutual_information(x, y) → Float", "stats"),
    ("ks_test", "ks_test(a, b) → Record", "stats"),
    ("glm", "glm(formula, table, family_or_options?) → Record", "stats"),
    ("lmer", "lmer(formula, table, options?) → Record", "stats"),
    ("glmer", "glmer(formula, table, family_or_options?) → Record", "stats"),
    ("cox_ph", "cox_ph(times, events, covariates, {ties}?) → Record", "stats"),
    ("log_rank_test", "log_rank_test(times, events, groups_or_times2, events2?) → Record", "stats"),
    ("meta_analysis", "meta_analysis(effects, variances, method?) → Record", "stats"),
    ("bootstrap", "bootstrap(x, statistic, n_samples = 1000) → Record", "stats"),
    ("power_analysis", "power_analysis(effect_size, alpha, power?, n?) → Record", "stats"),
    ("power_t_test", "power_t_test(effect_size, alpha?, power?, options?) → Record", "stats"),
    ("power_prop_test", "power_prop_test(p1, p2, options) → Record", "stats"),
    ("power_anova", "power_anova(k, f, options) → Record", "stats"),
    ("icd_normalize", "icd_normalize(code, options?) → Str|Nil", "clinical"),
    ("icd_chapter", "icd_chapter(code) → Record|Nil", "clinical"),
    ("icd_match", "icd_match(code, patterns) → Bool", "clinical"),
    ("charlson_index", "charlson_index(codes, options?) → Record | Table", "clinical"),
    ("elixhauser_index", "elixhauser_index(codes, options?) → Record | Table", "clinical"),
    ("atc_level", "atc_level(code, level) → Str|Nil", "clinical"),
    ("power_survival", "power_survival(hr, options) → Record", "stats"),
    ("power_cluster", "power_cluster(delta, sd, cluster_size, icc, options) → Record", "stats"),
    ("kmeans", "kmeans(data, k, max_iter?) → Record", "stats"),
    ("quantile_norm", "quantile_norm(matrix) → List", "stats"),
    ("batch_correct", "batch_correct(matrix, batches) → List", "stats"),
    ("normalize_counts", "normalize_counts(counts, method, options?) → List", "stats"),
    ("tpm", "tpm(counts, lengths) → List|Table", "bio"),
    ("rpkm", "rpkm(counts, lengths, total_mapped?) → List", "bio"),
    ("hardy_weinberg", "hardy_weinberg(aa_count, ab_count, bb_count) → Record", "bio"),
    ("fst", "fst(pop_a_freqs, pop_b_freqs) → Record", "bio"),
    ("ld_decay", "ld_decay(variants, window_bp?) → List", "bio"),
    ("choose", "choose(n, k) → Int|Float", "math"),
    ("factorial", "factorial(n) → Int|Float", "math"),
    ("argmax", "argmax(x) → Int", "math"),
    ("argmin", "argmin(x) → Int", "math"),
    // Outbreak investigation
    ("epi_week", "epi_week(date, system?) → Record", "stats"),
    ("age_group", "age_group(age, lower_bounds, labels?) → Str|List|Nil", "stats"),
    ("epi_curve", "epi_curve(table, date_col, options?) → Table", "stats"),
    ("attack_rates", "attack_rates(table, outcome, exposures, options?) → Table", "stats"),
    ("read_excel", "read_excel(path, options?) → Table", "table"),
    ("excel_sheets", "excel_sheets(path) → List", "table"),
    ("write_excel", "write_excel(table_or_sheets, path, options?) → Str", "table"),
    // Bio: described from the implementation
    ("aligned_read", "aligned_read(fields) → AlignedRead", "bio"),
    ("allele_freq", "allele_freq(variants, field=\"AF\") → List", "bio"),
    ("allele_freq_spectrum", "allele_freq_spectrum(allele_counts, n_sequences?) → Table", "bio"),
    ("allele_specific_cn", "allele_specific_cn(baf, log2_ratios) → Table", "bio"),
    ("alpha_diversity", "alpha_diversity(counts, method=\"shannon\") → Float", "bio"),
    ("amino_acid_masses", "amino_acid_masses() → List[Int]", "bio"),
    ("annotate_peaks", "annotate_peaks(peaks, annotation) → Table", "bio"),
    ("atac_filter_peaks", "atac_filter_peaks(peaks, min_width=20, max_width=10000, blacklist?, standard_chromosomes=true) → Table", "bio"),
    ("atac_qc", "atac_qc(lengths) → Record{n_fragments, nfr_fraction, mono_fraction, nfr_enrichment, median_fragment_size, fraction_large}", "bio"),
    ("auc_response", "auc_response(concentrations, responses) → Float", "bio"),
    ("backbone_angles", "backbone_angles(atoms) → Table", "bio"),
    ("bam", "bam(path, region_or_options?) → Stream|Table", "bio"),
    ("base_counts", "base_counts(seq) → Record{A, T, G, C, N, GC, total}", "bio"),
    ("bed", "bed(path, region_or_options?) → Stream|Table", "bio"),
    ("bedgraph", "bedgraph(path, mode?) → Stream|Table", "bio"),
    ("beta_diversity", "beta_diversity(otu_table, method=\"bray_curtis\") → Table", "bio"),
    ("beta_to_mvalue", "beta_to_mvalue(betas) → List[Float]", "bio"),
    ("betweenness_centrality", "betweenness_centrality(graph) → Table", "bio"),
    ("bigwig", "bigwig(path, region_or_options?) → Stream|Table", "bio"),
    ("blast", "blast(query, targets?) → List[Record]", "bio"),
    ("bliss_synergy", "bliss_synergy(viability_a, viability_b, viability_combo) → Float", "bio"),
    ("cbs_segment", "cbs_segment(log2_ratios, {alpha, min_width, seed}?) → Table", "bio"),
    ("cdr3_length_dist", "cdr3_length_dist(repertoire) → Table", "bio"),
    ("cell_type_correlation", "cell_type_correlation(fractions) → Table", "bio"),
    ("clonal_expansion", "clonal_expansion(repertoire, threshold=0.01) → Record{n_expanded, n_total_clones, expanded_fraction, top_clone_fraction}", "bio"),
    ("clonotype_diversity", "clonotype_diversity(repertoire) → Record{shannon, simpson, chao1, richness, total_cells, total_sequences}", "bio"),
    ("clump", "clump(sumstats, p_threshold=5e-8, window_kb=250) → Table", "bio"),
    ("cn_call", "cn_call(segments, ploidy) → Table", "bio"),
    ("cnv_segment", "cnv_segment(log_ratios, min_segment?) → List[Record{start, end, n_probes, mean_ratio, segment_id}]", "bio"),
    ("cnv_summary", "cnv_summary(segments) → Record{n_segments, n_bins_amplified, n_bins_deleted, mean_ratio, fraction_altered}", "bio"),
    ("codon_usage", "codon_usage(seq) → Record", "bio"),
    ("complement", "complement(seq) → DNA|RNA", "bio"),
    ("consensus_peaks", "consensus_peaks(peak_tables, min_samples=2) → Table", "bio"),
    ("contact_map", "contact_map(coords, cutoff=8.0) → Table", "bio"),
    ("coverage_hist", "coverage_hist(bam_path, bin_size?) → Table", "bio"),
    ("cpg_density", "cpg_density(seq) → Table", "bio"),
    ("cpg_islands", "cpg_islands(seq, min_length=200, gc_threshold=0.5, obs_exp_threshold=0.6) → List[Record]", "bio"),
    ("cpm", "cpm(counts) → Table", "bio"),
    ("crispr_qc", "crispr_qc(counts) → Record{n_guides, n_genes, zero_count_guides, gini_coefficient}", "bio"),
    ("cyclic_spectrum", "cyclic_spectrum(peptide) → List[Int]", "bio"),
    ("decompose_mnp", "decompose_mnp(variants) → Table", "bio"),
    ("deconvolve", "deconvolve(bulk, reference) → Table", "bio"),
    ("degree_centrality", "degree_centrality(graph) → Table", "bio"),
    ("delta_ct", "delta_ct(sample_ct, reference_ct) → Float|List[Float]", "bio"),
    ("delta_delta_ct", "delta_delta_ct(sample_delta_ct, control_delta_ct) → Float|List[Float]", "bio"),
    ("depth", "depth(bam_path, region?) → Record{total_reads, mapped_reads, total_aligned_bases, genome_size, mean_depth}", "bio"),
    ("dereplicate", "dereplicate(sequences, threshold) → List[Record]", "bio"),
    ("detect_adapters", "detect_adapters(fastq_path) → List[Record]", "bio"),
    ("differential_methylation", "differential_methylation(beta_matrix, group_a, group_b) → Table", "bio"),
    ("distance_decay", "distance_decay(contacts) → Table", "bio"),
    ("dmr_find", "dmr_find(beta_matrix, group_a, group_b, min_cpgs=3) → Table", "bio"),
    ("dose_response_curve", "dose_response_curve(concentrations, ic50, slope, top, bottom) → List[Float]", "bio"),
    ("drug_rank", "drug_rank(table, ascending=true) → Table", "bio"),
    ("entropy", "entropy(seq, window=100, step=1) → List[Record]", "bio"),
    ("epigenetic_age", "epigenetic_age(beta_matrix, cpg_ids) → error (no clock ships with BioLang)", "bio"),
    ("error_rate", "error_rate(quality) → Float", "bio"),
    ("essential_genes", "essential_genes(scores, top_n=20) → Table", "bio"),
    ("estimate_purity", "estimate_purity(fractions, tumor_type) → List[Float]", "bio"),
    ("expected_contacts", "expected_contacts(contacts) → Table", "bio"),
    ("fasta", "fasta(path, region_or_options?) → Stream|Table", "bio"),
    ("fastq", "fastq(path, mode?) → Stream|Table", "bio"),
    ("fastq_stats", "fastq_stats(fastq_text) → Record{n_reads, total_bases, mean_length, median_length, n50, max_length, min_length, mean_quality}", "bio"),
    ("feature_group", "feature_group(features, mz_tol_ppm=5.0, rt_tol=0.1) → Table", "bio"),
    ("filter_low_counts", "filter_low_counts(counts, min_count=10, min_samples=2) → Table", "bio"),
    ("filter_pass", "filter_pass(variants) → Table", "bio"),
    ("filter_reads", "filter_reads(fastq_path, output_path, {min_len, max_len, min_quality, max_n, complexity}) → Record", "bio"),
    ("find_orfs", "find_orfs(seq, min_length=100) → List[Record]", "bio"),
    ("find_pattern", "find_pattern(seq, pattern, max_mismatches=0) → List[Record]", "bio"),
    ("fit_ic50", "fit_ic50(concentrations, responses) → Record{ic50, slope, top, bottom, r2}", "bio"),
    ("flagstat", "flagstat(reads) → Record{total, mapped, paired, proper_pair, duplicates, secondary, supplementary, read1, read2, mapped_pct, duplicate_pct}", "bio"),
    ("fpkm", "fpkm(counts, lengths, total_reads) → Table", "bio"),
    ("fragment_size_dist", "fragment_size_dist(lengths) → Table", "bio"),
    ("frip_score", "frip_score(reads_in_peaks, total_reads) → Float", "bio"),
    ("fst_weir_cockerham", "fst_weir_cockerham(pop1, pop2) → Float", "bio"),
    ("galaxy_to_bl", "galaxy_to_bl(workflow_or_path) → Str", "bio"),
    ("gc_bias", "gc_bias(seq_or_path, window=100) → Table", "bio"),
    ("gc_per_read", "gc_per_read(fastq_text) → List[Float]", "bio"),
    ("gc_skew", "gc_skew(seq, window=1000) → List[Record]", "bio"),
    ("gene", "gene(symbol_or_fields) → Gene", "bio"),
    ("gene_bodies", "gene_bodies(annotation) → Table", "bio"),
    ("gene_id_map", "gene_id_map(annotation) → Table", "bio"),
    ("genome", "genome(name_or_fields) → Genome", "bio"),
    ("genorm_stability", "genorm_stability(ct_table, ref_rows) → Table", "bio"),
    ("read_blast", "read_blast(path, {columns, no_hits}?) → Table", "bio"),
    ("parse_blast", "parse_blast(text, {columns, no_hits}?) → Table", "bio"),
    ("read_hmmer", "read_hmmer(path) → Table", "bio"),
    ("alignments", "alignments(path, {format, names, layout}?) → Stream[Record{names, sequences, n_seqs, length, format}]", "bio"),
    ("read_alignment", "read_alignment(path, {format, names, layout}?) → Record{names, sequences, n_seqs, length, format}", "bio"),
    ("parse_alignment", "parse_alignment(text, {format, names, layout}?) → Record{names, sequences, n_seqs, length, format}", "bio"),
    ("parse_alignments", "parse_alignments(text, {format, names, layout}?) → List[Record]", "bio"),
    ("alignment_text", "alignment_text(alignment, {format, names, layout}?) → Str", "bio"),
    ("write_alignment", "write_alignment(alignment, path, {format, names, layout}?) → Int", "bio"),
    ("parse_hmmer", "parse_hmmer(text) → Table", "bio"),
    ("protein_properties", "protein_properties(seq, {ph, flexibility}?) → Record{length, molecular_weight, isoelectric_point, charge, gravy, aromaticity, instability_index, extinction_reduced, extinction_cystines, helix, turn, sheet}", "bio"),
    ("gff", "gff(path, region_or_options?) → Stream|Table", "bio"),
    ("genbank", "genbank(path) → Stream", "bio"),
    ("read_genbank", "read_genbank(path) → List[Record]", "bio"),
    ("parse_genbank", "parse_genbank(text) → List[Record]", "bio"),
    ("write_genbank", "write_genbank(records, path, {format}?) → Int", "bio"),
    ("genbank_text", "genbank_text(records, {format}?) → Str", "bio"),
    ("feature_seq", "feature_seq(record, feature, {references}?) → DNA|RNA|Protein", "bio"),
    ("feature_translate", "feature_translate(record, feature, {table, codon_start, to_stop, cds, references}?) → Protein", "bio"),
    ("guide_counts", "guide_counts(text) → Table", "bio"),
    ("guide_gc", "guide_gc(guide) → Float", "bio"),
    ("het_hom_ratio", "het_hom_ratio(variants) → Float", "bio"),
    ("hmm_baum_welch", "hmm_baum_welch(observations, model, iterations) → Record{states, symbols, initial, transition, emission}", "bio"),
    ("hmm_emission_probability", "hmm_emission_probability(observations, path, model) → Float", "bio"),
    ("hmm_estimate", "hmm_estimate(observations, path, model) → Record{states, symbols, initial, transition, emission}", "bio"),
    ("hmm_likelihood", "hmm_likelihood(observations, model) → Float", "bio"),
    ("hmm_path_probability", "hmm_path_probability(path, model) → Float", "bio"),
    ("hmm_posterior", "hmm_posterior(observations, model) → List[Record]", "bio"),
    ("hmm_profile", "hmm_profile(alignment, alphabet, threshold, pseudocount=0) → Record{states, symbols, initial, transition, emission}", "bio"),
    ("hmm_profile_align", "hmm_profile_align(observations, profile) → List[Str]", "bio"),
    ("hmm_viterbi_learning", "hmm_viterbi_learning(observations, model, iterations) → Record{states, symbols, initial, transition, emission}", "bio"),
    ("hwe_test", "hwe_test(n_aa, n_ab, n_bb) → Table", "bio"),
    ("ice_normalize", "ice_normalize(contacts) → Table", "bio"),
    ("impute_minvalue", "impute_minvalue(matrix, fraction=0.5) → List[List[Float]]", "bio"),
    ("index_file", "index_file(path, {format}?) → Str (path)", "bio"),
    ("insert_size", "insert_size(bam_path) → Record{count, mean, median, std_dev, p25, p75, min, max}", "bio"),
    ("insulation_score", "insulation_score(contacts, window) → List", "bio"),
    ("interval_membership", "interval_membership(sets, {touching}?) → Table", "bio"),
    ("interval_overlap", "interval_overlap(query, subject) → Table", "bio"),
    ("is_het", "is_het(variant) → Bool", "bio"),
    ("is_hom_alt", "is_hom_alt(variant) → Bool", "bio"),
    ("is_hom_ref", "is_hom_ref(variant) → Bool", "bio"),
    ("is_indel", "is_indel(variant) → Bool", "bio"),
    ("is_multiallelic", "is_multiallelic(variant) → Bool", "bio"),
    ("is_snp", "is_snp(variant) → Bool", "bio"),
    ("is_transition", "is_transition(variant) → Bool", "bio"),
    ("is_transversion", "is_transversion(variant) → Bool", "bio"),
    ("isotope_correct", "isotope_correct(intensities, n_carbons) → List[Float]", "bio"),
    ("iupac_match", "iupac_match(seq, pattern) → Bool", "bio"),
    ("iupac_scan", "iupac_scan(seq, pattern) → List[Int]", "bio"),
    ("lambda_gc", "lambda_gc(pvalues) → Float", "bio"),
    ("ld_r2", "ld_r2(haplotype_a, haplotype_b) → Float", "bio"),
    ("lfc_guides", "lfc_guides(counts, ctrl_cols, trt_cols) → Table", "bio"),
    ("linear_spectrum", "linear_spectrum(peptide) → List[Int]", "bio"),
    ("load_maxquant", "load_maxquant(path, prefix=\"LFQ intensity \") → Table", "bio"),
    ("load_ppi", "load_ppi(text, min_score=400) → Table", "bio"),
    ("loewe_synergy", "loewe_synergy(ic50_a, ic50_b, conc_a, conc_b, effect) → Float", "bio"),
    ("log2_ratios", "log2_ratios(tumor, normal, pseudocount=1) → List[Float]", "bio"),
    ("log2_transform", "log2_transform(matrix) → List[List[Float]]", "bio"),
    ("log_transform", "log_transform(features) → Table", "bio"),
    ("loh_detect", "loh_detect(vafs) → Record{n_snps, n_loh_snps, loh_fraction, mean_vaf, median_deviation}", "bio"),
    ("maf", "maf(path, mode?) → Stream|Table", "bio"),
    ("mageck_score", "mageck_score(counts, ctrl_cols, trt_cols) → Table", "bio"),
    ("manhattan_data", "manhattan_data(sumstats) → Table", "bio"),
    ("mapping_rate", "mapping_rate(bam_path) → Record{total, mapped, primary_mapped, paired, proper_pair, duplicates, secondary, supplementary, mapping_rate}", "bio"),
    ("marker_score", "marker_score(expression, markers) → Table", "bio"),
    ("max_phred", "max_phred(quality) → Int", "bio"),
    ("merge_peaks", "merge_peaks(peaks) → Table", "bio"),
    ("min_phred", "min_phred(quality) → Int", "bio"),
    ("motif_consensus", "motif_consensus(pwm) → Str", "bio"),
    ("motif_enrichment", "motif_enrichment(fg_seqs, bg_seqs, pattern) → Record{fg_hits, fg_total, bg_hits, bg_total, odds_ratio, p_value}", "bio"),
    ("motif_profile", "motif_profile(motifs, pseudocount=0) → List[Record]", "bio"),
    ("motif_score", "motif_score(motifs) → Int", "bio"),
    ("microsatellites", "microsatellites(reference, {min_homopolymer, min_repeats, max_unit}?) → Table", "bio"),
    ("msi_score", "msi_score(tumor_bam, normal_bam, sites, {min_reads, min_mapq, flank, fdr}?) → Record{score, unstable, tested, too_few_reads, sites}", "bio"),
    ("mutational_signature", "mutational_signature(counts) → Record{contributions, r_squared, total_mutations}", "bio"),
    ("mutation_burden", "mutation_burden(variants, target, {count, min_vaf, min_depth, min_alt}?) → Table", "bio"),
    ("mvalue_to_beta", "mvalue_to_beta(mvalues) → List[Float]", "bio"),
    ("mz_match", "mz_match(observed_mz, database, ppm_tol=5.0) → Table", "bio"),
    ("n50", "n50(lengths) → Int", "bio"),
    ("nexus_tree", "nexus_tree(nexus_text) → Str", "bio"),
    ("nexus_trees", "nexus_trees(text) → List[Record{name, rooted, newick}]", "bio"),
    ("to_nexus", "to_nexus(trees, {translate, rooted}?) → Str", "bio"),
    ("tree_reroot", "tree_reroot(tree, outgroup, {position}?) → Table", "bio"),
    ("tree_midpoint_root", "tree_midpoint_root(tree) → Table", "bio"),
    ("tree_prune", "tree_prune(tree, tips, {keep}?) → Table", "bio"),
    ("tree_ladderize", "tree_ladderize(tree, {largest_first}?) → Table", "bio"),
    ("robinson_foulds", "robinson_foulds(tree_a, tree_b, {rooted, shared_tips}?) → Record", "bio"),
    ("nf_parse", "nf_parse(path) → Record{dsl, params, processes, includes, workflow}", "bio"),
    ("nf_to_bl", "nf_to_bl(pipeline_or_path) → Str", "bio"),
    ("nfr_enrichment", "nfr_enrichment(lengths) → Float", "bio"),
    ("nnls", "nnls(mixture, reference) → List[Float]", "bio"),
    ("normalize_samples", "normalize_samples(features, method=\"median\") → Table", "bio"),
    ("normalize_variant", "normalize_variant(variants) → Table", "bio"),
    ("nucleosome_fractions", "nucleosome_fractions(lengths) → Record{sub_nfr, nfr, mono, di, tri, higher}", "bio"),
    ("nucleotide_diversity", "nucleotide_diversity(seqs) → Float", "bio"),
    ("nw_parse", "nw_parse(newick) → Table", "bio"),
    ("nw_to_distance_matrix", "nw_to_distance_matrix(tree) → Table", "bio"),
    ("on_target", "on_target(bam_path, bed_path) → Record{total_reads, on_target, off_target, on_target_rate}", "bio"),
    ("parse_attr", "parse_attr(attributes, key?) → Record|Value", "bio"),
    ("parse_featurecounts", "parse_featurecounts(text) → Table", "bio"),
    ("parse_gtf", "parse_gtf(text) → Table", "bio"),
    ("parse_info", "parse_info(info, key?) → Record|Value", "bio"),
    ("parse_qual", "parse_qual(quality) → List[Int]", "bio"),
    ("parse_salmon", "parse_salmon(text) → Table", "bio"),
    ("parse_sumstats", "parse_sumstats(text) → Table", "bio"),
    ("parse_vcf_info", "parse_vcf_info(info) → Record", "bio"),
    ("parse_vdj", "parse_vdj(text) → Table", "bio"),
    ("patristic_distance", "patristic_distance(tree, label_a, label_b) → Float", "bio"),
    ("pcr_efficiency", "pcr_efficiency(cts, log10_dilutions) → Table", "bio"),
    ("pdb_parse", "pdb_parse(pdb_text, {model, altloc, details}?) → Table", "bio"),
    ("mmcif_parse", "mmcif_parse(cif_text, {model, altloc, details, names}?) → Table", "bio"),
    ("read_structure", "read_structure(path, {model, altloc, details, names}?) → Table", "bio"),
    ("torsion_angles", "torsion_angles(atoms) → Table", "bio"),
    ("dihedral", "dihedral(a, b, c, d) → Float", "bio"),
    ("solvent_accessibility", "solvent_accessibility(atoms, {level, probe, points, hetero, hydrogens, radii}?) → Table", "bio"),
    ("plddt", "plddt(atoms) → Table", "bio"),
    ("superpose", "superpose(mobile, target, {pair}?) → Record{rmsd, pairs, left_out, rotation, translation}", "bio"),
    ("transform_coords", "transform_coords(points, transform) → List|Table", "bio"),
    ("peak_annotation", "peak_annotation(peaks, genes) → Table", "bio"),
    ("peptide_mass", "peptide_mass(peptide) → Int", "bio"),
    ("primer_design", "primer_design(seq, target_start, target_end, {min_length, max_length, min_tm, max_tm, min_gc, max_gc}?) → List[Record]", "bio"),
    ("profile_most_probable", "profile_most_probable(text, k, profile) → Str", "bio"),
    ("profile_probability", "profile_probability(kmer, profile) → Float", "bio"),
    ("promoters", "promoters(annotation, upstream=2000, downstream=200) → Table", "bio"),
    ("protein", "protein(text) → Protein", "bio"),
    ("protein_ttest", "protein_ttest(matrix, group_a, group_b, logged=false) → Table", "bio"),
    ("pwm_from_seqs", "pwm_from_seqs(seqs) → Table", "bio"),
    ("qc_report", "qc_report(reads) → Record", "bio"),
    ("qq_data", "qq_data(pvalues) → Table", "bio"),
    ("quality_filter", "quality_filter(fastq_text, min_length, min_quality) → Str", "bio"),
    ("quantile_normalize", "quantile_normalize(matrix) → List[List[Float]]", "bio"),
    ("rarefaction", "rarefaction(counts, depth) → List[Int]", "bio"),
    ("read_bam", "read_bam(path, region?) → Table", "bio"),
    ("read_bedgraph", "read_bedgraph(path) → Table", "bio"),
    ("read_bigwig", "read_bigwig(path, region?) → Table", "bio"),
    ("read_length_hist", "read_length_hist(lengths, bins=20) → Table", "bio"),
    ("read_maf", "read_maf(path) → Table", "bio"),
    ("read_quality_dist", "read_quality_dist(fastq_text) → Table", "bio"),
    ("read_sam", "read_sam(path, region?) → Table", "bio"),
    ("read_stats", "read_stats(fastq_path) → Record{total_reads, total_bases, length, quality, gc_content, n_content, adapters, duplication_rate}", "bio"),
    ("ref", "ref(build, asset?) → Record|Str", "bio"),
    ("ref_builds", "ref_builds() → List[Str]", "bio"),
    ("reference_normalize", "reference_normalize(ct_table, ref_rows) → Table", "bio"),
    ("relative_abundance", "relative_abundance(counts) → List[Float]", "bio"),
    ("restriction_sites", "restriction_sites(seq, enzyme) → List[Record]", "bio"),
    ("reversal_distance", "reversal_distance(source, target) → Int", "bio"),
    ("rmsd", "rmsd(coords_a, coords_b) → Float", "bio"),
    ("rna", "rna(text) → RNA", "bio"),
    ("sam", "sam(path, mode?) → Stream", "bio"),
    ("sam_header", "sam_header(path) → List[Record{tag, fields}]", "bio"),
    ("sample_correlation", "sample_correlation(counts) → Table", "bio"),
    ("score_matrix", "score_matrix(name) → Matrix", "bio"),
    ("secondary_structure", "secondary_structure(atoms) → Table", "bio"),
    ("shared_clones", "shared_clones(repertoires) → Table", "bio"),
    ("six_frame_translate", "six_frame_translate(seq) → List[Record]", "bio"),
    ("size_factors", "size_factors(counts) → List[Float]", "bio"),
    ("nb_fit", "nb_fit(counts, design, options?) → Record", "bio"),
    ("nb_test", "nb_test(fit, contrast, options?) → Record", "bio"),
    ("nb_shrink", "nb_shrink(fit, coefficient, options?) → Record", "bio"),
    ("vst", "vst(counts_or_fit, options?) → Matrix", "bio"),
    ("tmm_factors", "tmm_factors(counts, options?) → Record", "bio"),
    ("gene_lm_fit", "gene_lm_fit(log_expr, design, options?) → Record", "bio"),
    ("gene_lm_test", "gene_lm_test(fit, contrast) → Record", "bio"),
    ("sorting_reversals", "sorting_reversals(source, target) → List", "bio"),
    ("spectrum_convolution", "spectrum_convolution(spectrum) → List[Int]", "bio"),
    ("spectrum_score", "spectrum_score(theoretical, observed) → Int", "bio"),
    ("splice_sites", "splice_sites(seq) → List[Record]", "bio"),
    ("subseq", "subseq(seq, start, end?) → DNA|RNA|Protein", "bio"),
    ("substitution_score", "substitution_score(matrix, a, b) → Float", "bio"),
    ("tad_boundaries", "tad_boundaries(scores, min_delta) → List[Int]", "bio"),
    ("tajima_d", "tajima_d(pairwise_diffs, n_sequences) → Float", "bio"),
    ("taxonomic_collapse", "taxonomic_collapse(table, level) → Table", "bio"),
    ("titv_ratio", "titv_ratio(variants) → Float", "bio"),
    ("tm", "tm(seq, {method, table, complement, shift, conc, template_conc, self_complementary, na, k, tris, mg, dntps, salt_correction, formula}?) → Float", "bio"),
    ("top_loci", "top_loci(sumstats, p_threshold=5e-8) → Table", "bio"),
    ("tpm_matrix", "tpm_matrix(counts, lengths) → Table", "bio"),
    ("tree_leaves", "tree_leaves(tree) → List[Str]", "bio"),
    ("tree_mrca", "tree_mrca(tree, tips) → Int", "bio"),
    ("trim_adapters", "trim_adapters(fastq_path, output_path, adapters) → Record", "bio"),
    ("trim_quality", "trim_quality(input, output_or_threshold, threshold?) → Str|Quality|Record", "bio"),
    ("trim_reads", "trim_reads(fastq_path, output_path, {quality, min_len, window, cut_front, cut_tail, n_base_limit}?) → Record", "bio"),
    ("tss_enrichment", "tss_enrichment(signal, flank) → Float", "bio"),
    ("tss_enrichment_score", "tss_enrichment_score(lengths, distances, flank) → Float", "bio"),
    ("tstv_ratio", "tstv_ratio(variants) → Float", "bio"),
    ("tumor_purity", "tumor_purity(vafs) → Record{estimated_purity, dominant_peak_vaf, n_variants}", "bio"),
    ("upgma", "upgma(labels, distances) → Str", "bio"),
    ("vaf_to_ccf", "vaf_to_ccf(vaf, purity, cn_total?, multiplicity?) → Float", "bio"),
    ("validate_seq", "validate_seq(seq) → Bool", "bio"),
    ("variant", "variant(chrom_or_record, pos?, ref?, alt?) → Variant", "bio"),
    ("variant_stats", "variant_stats(variants) → Record{total, snp, indel, mnp, other, transitions, transversions, ts_tv_ratio, multiallelic}", "bio"),
    ("variant_type", "variant_type(variant) → Str", "bio"),
    ("vcf", "vcf(path, region_or_options?) → Stream|List", "bio"),
    ("vcf_parse", "vcf_parse(vcf_text) → Table", "bio"),
    ("viterbi", "viterbi(observations, model) → List[Str]", "bio"),
    ("vj_usage", "vj_usage(repertoire, segment=\"v\") → Table", "bio"),
    ("volcano_data", "volcano_data(ttest, fc_threshold=1.0, p_threshold=0.05) → Table", "bio"),
    ("windows", "windows(seq, size, step=1) → List[Record]", "bio"),
    ("write_bedgraph", "write_bedgraph(records, path) → Int", "bio"),
    // Bio APIs: described from the implementation
    ("api_endpoints", "api_endpoints() → Record", "api"),
    ("bio_icon", "bio_icon(keyword) → Record{name, url, categories, tip}", "api"),
    ("biomart_query", "biomart_query(dataset, attributes, filters) → List[List[Str]]", "api"),
    ("blast_remote", "blast_remote(sequence, database=\"nt\") → Record", "api"),
    ("cbio_clinical", "cbio_clinical(study_id) → List[Record]", "api"),
    ("cbio_expression", "cbio_expression(study_id, gene, max?) → List[Record]", "api"),
    ("cbio_mutations", "cbio_mutations(study_id, gene) → List[Record]", "api"),
    ("cbio_studies", "cbio_studies(keyword?) → List[Record]", "api"),
    ("cite", "cite(doi, style?) → Record|Str", "api"),
    ("clinvar_gene", "clinvar_gene(gene, max?) → List[Record]", "api"),
    ("clinvar_lookup", "clinvar_lookup(query) → Record", "api"),
    ("clinvar_pathogenic", "clinvar_pathogenic(gene, max?) → List[Record]", "api"),
    ("clinvar_search", "clinvar_search(query, max?) → List[Record]", "api"),
    ("clinvar_variant", "clinvar_variant(variation_id) → Record{uid, variation_name, gene, clinical_significance, review_status, conditions, accessions}", "api"),
    ("cosmic_gene", "cosmic_gene(gene) → List[Record]", "api"),
    ("datasets_gene", "datasets_gene(symbol, taxon?) → List[Record]", "api"),
    ("discord", "discord(webhook_url?, message) → Nil", "api"),
    ("email", "email(to, subject, body, {cc}?) → Nil", "api"),
    ("ensembl_sequence", "ensembl_sequence(id, type?) → Record{id, seq, molecule}", "api"),
    ("ensembl_symbol", "ensembl_symbol(species, symbol) → Record{id, symbol, description, species, biotype, chromosome, start, end, strand, canonical_transcript}", "api"),
    ("ensembl_vep", "ensembl_vep(hgvs) → List[Record]", "api"),
    ("fetch_sra", "fetch_sra(accession) → Record", "api"),
    ("galaxy_categories", "galaxy_categories() → List[Record]", "api"),
    ("galaxy_popular", "galaxy_popular(limit?) → List[Record]", "api"),
    ("galaxy_search", "galaxy_search(query, limit?) → List[Record]", "api"),
    ("galaxy_tool", "galaxy_tool(owner, name) → Record{name, owner, description, downloads, approved, url, created, last_updated}", "api"),
    ("geo_platforms", "geo_platforms(organism, max?) → List[Record]", "api"),
    ("geo_samples", "geo_samples(series, max?) → List[Record]", "api"),
    ("geo_search", "geo_search(query, max?) → List[Record]", "api"),
    ("geo_series", "geo_series(accession) → Record{accession, title, summary, organism, n_samples, platform, pubmed_ids}", "api"),
    ("gnomad_freq", "gnomad_freq(rsid) → Record{rsid, gene, ref, alt, genome_af, exome_af}", "api"),
    ("gnomad_gene", "gnomad_gene(gene, dataset?) → Record{gene_id, gene_name, variants}", "api"),
    ("gnomad_populations", "gnomad_populations(variant_id, dataset?) → List[Record]", "api"),
    ("gnomad_variant", "gnomad_variant(variant_id, dataset?) → Record{variant_id, chrom, pos, ref, alt, af, ac, an, n_homozygotes, consequence, lof, gene, dataset}", "api"),
    ("go_ancestors", "go_ancestors(go_id) → List[Record]", "api"),
    ("go_annotations", "go_annotations(gene, limit?) → List[Record]", "api"),
    ("go_children", "go_children(go_id) → List[Record]", "api"),
    ("go_descendants", "go_descendants(go_id) → List[Record]", "api"),
    ("go_parents", "go_parents(go_id) → List[Record]", "api"),
    ("gtex_eqtls", "gtex_eqtls(gencode_id, tissue) → List[Record]", "api"),
    ("gtex_expression", "gtex_expression(gene) → List[Record]", "api"),
    ("gtex_tissues", "gtex_tissues() → List[Record]", "api"),
    ("gtex_top_tissues", "gtex_top_tissues(gene, n?) → List[Record]", "api"),
    ("kegg_find", "kegg_find(db, query) → List[Record]", "api"),
    ("kegg_link", "kegg_link(target_db, source) → List[Record]", "api"),
    ("liftover", "liftover(chrom, start, end, from_build=\"GRCh37\", to_build=\"GRCh38\") → Record", "api"),
    ("ncbi_fetch", "ncbi_fetch(ids, db, rettype?) → Str", "api"),
    ("ncbi_pubmed", "ncbi_pubmed(query, max?) → List[Str]", "api"),
    ("ncbi_sequence", "ncbi_sequence(accession) → Str", "api"),
    ("ncbi_summary", "ncbi_summary(ids, db) → List[Record]", "api"),
    ("nfcore_info", "nfcore_info(pipeline) → Record{name, full_name, description, stars, url, license, topics, open_issues, created, updated}", "api"),
    ("nfcore_list", "nfcore_list(sort_by?, limit?) → List[Record]", "api"),
    ("nfcore_params", "nfcore_params(pipeline) → Record", "api"),
    ("nfcore_releases", "nfcore_releases(pipeline) → List[Record]", "api"),
    ("nfcore_search", "nfcore_search(query, limit?) → List[Record]", "api"),
    ("notify", "notify(message) → Nil", "api"),
    ("ot_associations", "ot_associations(ensembl_id, max?) → List[Record]", "api"),
    ("ot_drugs", "ot_drugs(ensembl_id) → List[Record]", "api"),
    ("ot_safety", "ot_safety(ensembl_id) → List[Record]", "api"),
    ("ot_target", "ot_target(ensembl_id) → Record{id, approved_symbol, approved_name, biotype, chromosome, description}", "api"),
    ("paper_score", "paper_score(query, db?) → Record{pmid, title, journal, pub_date, doi, authors, pub_types, quality_indicators}", "api"),
    ("pdb_chains", "pdb_chains(pdb_id) → List[Record]", "api"),
    ("pdb_entity", "pdb_entity(pdb_id, entity_id) → Record{entity_id, description, entity_type, polymer_type, chains, sequence}", "api"),
    ("pdb_search", "pdb_search(query) → List[Str]", "api"),
    ("pdb_sequence", "pdb_sequence(pdb_id, entity_id) → Protein|DNA|RNA|Str", "api"),
    ("pubmed_abstract", "pubmed_abstract(pmid) → Str", "api"),
    ("pubmed_search", "pubmed_search(query, max?) → Record{count, ids}", "api"),
    ("reactome_pathways", "reactome_pathways(gene, species?) → List[Record]", "api"),
    ("reactome_search", "reactome_search(query) → List[Record]", "api"),
    ("resolve", "resolve(id, database?) → Record", "api"),
    ("slack", "slack(webhook_url?, message) → Nil", "api"),
    ("string_enrichment", "string_enrichment(identifiers, species) → List[Record]", "api"),
    ("string_network", "string_network(identifiers, species) → List[Record]", "api"),
    ("teams", "teams(webhook_url?, message) → Nil", "api"),
    ("telegram", "telegram(token?, chat_id?, message) → Nil", "api"),
    ("ucsc_genomes", "ucsc_genomes() → List[Record]", "api"),
    ("ucsc_sequence", "ucsc_sequence(genome, chrom, start, end) → Str", "api"),
    ("ucsc_tracks", "ucsc_tracks(genome) → List[Record]", "api"),
    ("uniprot_fasta", "uniprot_fasta(accession) → Str", "api"),
    ("uniprot_features", "uniprot_features(accession) → List[Record]", "api"),
    ("uniprot_go", "uniprot_go(accession) → List[Record]", "api"),
    // Containers: described from the implementation
    ("biocontainers_info", "biocontainers_info(name) → Record{name, description, organization, aliases, versions, version_count, latest_version, latest_image}", "container"),
    ("biocontainers_popular", "biocontainers_popular(limit?) → List[Record]", "container"),
    ("biocontainers_search", "biocontainers_search(query, limit?) → List[Record]", "container"),
    ("biocontainers_versions", "biocontainers_versions(name) → List[Record]", "container"),
    // Coordinates: described from the implementation
    ("add_chr", "add_chr(name) → Str|Interval|Table", "coord"),
    ("bulk_overlaps", "bulk_overlaps(tree, queries) → Int", "coord"),
    ("center_interval", "center_interval(intervals) → Record|List", "coord"),
    ("closest", "closest(table_a, table_b) → Table", "coord"),
    ("count_overlaps", "count_overlaps(tree, chrom, start, end) → Int", "coord"),
    ("extend_interval", "extend_interval(intervals, upstream, downstream) → Record|List", "coord"),
    ("flank", "flank(intervals, size, side=\"both\") → Record|List|Table", "coord"),
    ("genomic_bins", "genomic_bins(chrom_sizes, bin_size) → Table", "coord"),
    ("intersect", "intersect(table_a, table_b) → Table", "coord"),
    ("merge_intervals", "merge_intervals(table) → Table", "coord"),
    ("normalize_chrom", "normalize_chrom(name) → Str|Interval", "coord"),
    ("strip_chr", "strip_chr(name) → Str|Interval|Table", "coord"),
    ("subtract", "subtract(table_a, table_b) → Table", "coord"),
    ("tile_genome", "tile_genome(chrom_sizes, tile_size, overlap=0) → Table", "coord"),
    ("to_interval", "to_interval(record_or_table) → Interval|List", "coord"),
    // Core: described from the implementation
    ("compare", "compare(a, b) → Int", "core"),
    ("config", "config(key?) → Record|Value", "core"),
    ("die", "die(message) → Nil", "core"),
    ("exit", "exit(code?) → Nil", "core"),
    ("interop_status", "interop_status() → Record{py, r}", "core"),
    ("into", "into(value, type_name) → Value", "core"),
    ("py", "py(code, bindings...) → Value", "core"),
    ("r", "r(code, bindings...) → Value", "core"),
    // Data: described from the implementation
    ("add_edge", "add_edge(graph, from, to, attrs?) → Record{_graph, nodes, edges, directed}", "data"),
    ("add_node", "add_node(graph, id, attrs?) → Record{_graph, nodes, edges, directed}", "data"),
    ("connected_components", "connected_components(graph) → List[List[Str]]", "data"),
    ("degree", "degree(graph, id) → Int", "data"),
    ("edge_count", "edge_count(graph) → Int", "data"),
    ("edges", "edges(graph) → Table", "data"),
    ("eulerian_cycle", "eulerian_cycle(adjacency, start?) → List[Str]", "data"),
    ("eulerian_path", "eulerian_path(adjacency) → List[Str]", "data"),
    ("graph", "graph(directed?) → Record{_graph, nodes, edges, directed}", "data"),
    ("has_edge", "has_edge(graph, from, to) → Bool", "data"),
    ("has_node", "has_node(graph, id) → Bool", "data"),
    ("json_keys", "json_keys(value) → List[Str]", "data"),
    ("json_parse", "json_parse(text) → Value", "data"),
    ("json_pretty", "json_pretty(value) → Str", "data"),
    ("json_stringify", "json_stringify(value) → Str", "data"),
    ("neighbors", "neighbors(graph, id) → List[Str]", "data"),
    ("node_attr", "node_attr(graph, id) → Value", "data"),
    ("node_count", "node_count(graph) → Int", "data"),
    ("nodes", "nodes(graph) → List[Str]", "data"),
    ("parse_json", "parse_json(text) → Value", "data"),
    ("read_json", "read_json(path) → Value", "data"),
    ("remove_edge", "remove_edge(graph, from, to) → Record{_graph, nodes, edges, directed}", "data"),
    ("remove_node", "remove_node(graph, id) → Record{_graph, nodes, edges, directed}", "data"),
    ("shortest_path", "shortest_path(graph, from, to) → List[Str]|Nil", "data"),
    ("sql", "sql(db, query, params?) → Table|Int", "data"),
    ("sql_close", "sql_close(db) → Nil", "data"),
    ("sql_insert", "sql_insert(db, table_name, rows) → Int", "data"),
    ("sql_schema", "sql_schema(db, table_name) → Table", "data"),
    ("sql_tables", "sql_tables(db) → List[Str]", "data"),
    ("sqlite", "sqlite(path?) → Value (database handle)", "data"),
    ("subgraph", "subgraph(graph, node_ids) → Record{_graph, nodes, edges, directed}", "data"),
    ("topological_sort", "topological_sort(graph) → List[Str]", "data"),
    ("write_json", "write_json(value, path) → Nil", "data"),
    // Enrichment: described from the implementation
    ("enrichment_score", "enrichment_score(values, gene_set) → Float", "enrich"),
    ("go_enrichment", "go_enrichment(genes, library?) → List[Record]", "enrich"),
    ("gsea_score", "gsea_score(ranked_genes, gene_set) → Float", "enrich"),
    ("network_enrichment", "network_enrichment(graph, gene_set, background_size) → Table", "enrich"),
    ("ora", "ora(genes, sets, bg) → Table", "enrich"),
    ("pathway_enrichment", "pathway_enrichment(metabolites, pathway_db) → Table", "enrich"),
    // Filesystem: described from the implementation
    ("bgzip", "bgzip(input, output) → Str (path)", "fs"),
    ("cwd", "cwd() → Str (path)", "fs"),
    ("gunzip", "gunzip(input, output) → Str (path)", "fs"),
    ("gzip", "gzip(input, output) → Str (path)", "fs"),
    ("read_pdf", "read_pdf(path) → Str", "fs"),
    ("remove_dir", "remove_dir(path, recursive?) → Nil", "fs"),
    ("unzip", "unzip(archive, dest, prefix?) → List[Str]", "fs"),
    ("write_html", "write_html(value, path) → Str (path)", "fs"),
    ("write_markdown", "write_markdown(value, path) → Str (path)", "fs"),
    // Hashing/Encoding: described from the implementation
    ("sha1", "sha1(text) → Str (hex)", "hash"),
    ("verify_checksum", "verify_checksum(path, expected) → Bool", "hash"),
    // Higher-order: described from the implementation
    ("case_when", "case_when(predicate, value, more...) → Value", "hof"),
    ("count_if", "count_if(list, fn) → Int", "hof"),
    ("flat_map", "flat_map(collection, fn) → List", "hof"),
    ("group_apply", "group_apply(data, key, fn) → List", "hof"),
    ("none", "none(list, predicate) → Bool", "hof"),
    ("partition", "partition(list, predicate) → List[List]", "hof"),
    ("scan", "scan(collection, initial, fn) → List|Stream", "hof"),
    ("take_while", "take_while(list, predicate) → List", "hof"),
    ("where", "where(collection, predicate) → Value", "hof"),
    // K-mers: described from the implementation
    ("ani", "ani(seq1, seq2) → Float", "kmer"),
    ("containment", "containment(query, reference) → Float", "kmer"),
    ("kmer_index", "kmer_index(seq, k) → Record", "kmer"),
    ("kmers", "kmers(seq, k) → List[Str]", "kmer"),
    // List: described from the implementation
    ("binary_search", "binary_search(sorted_list, value) → Int", "list"),
    ("drop", "drop(collection, n?) → List|Table", "list"),
    ("first", "first(collection) → Value", "list"),
    ("frequencies", "frequencies(items) → Record", "list"),
    ("jaccard", "jaccard(a, b) → Float", "list"),
    ("last", "last(collection) → Value", "list"),
    ("permutations", "permutations(items) → List", "list"),
    ("swap", "swap(list, i, j) → List", "list"),
    ("window", "window(data, size) → List", "list"),
    // Math: described from the implementation
    ("ode_solve", "ode_solve(f, y0, t_span) → Record{t, y}", "math"),
    // Matrix: described from the implementation
    ("col_means", "col_means(matrix) → List[Float]", "matrix"),
    ("col_sums", "col_sums(matrix) → List[Float]", "matrix"),
    ("cov_matrix", "cov_matrix(matrix) → Matrix", "matrix"),
    ("determinant", "determinant(matrix) → Float", "matrix"),
    ("diag", "diag(values) → Matrix", "matrix"),
    ("dist_matrix", "dist_matrix(matrix, method) → Matrix", "matrix"),
    ("eigenvalues", "eigenvalues(matrix) → Record{values, vectors}", "matrix"),
    ("inverse", "inverse(matrix) → Matrix", "matrix"),
    ("mat_add", "mat_add(a, b) → Matrix", "matrix"),
    ("mat_col", "mat_col(matrix, j) → List[Float]", "matrix"),
    ("mat_map", "mat_map(matrix, fn) → Matrix", "matrix"),
    ("mat_mul", "mat_mul(a, b) → Matrix", "matrix"),
    ("mat_scale", "mat_scale(matrix, factor) → Matrix", "matrix"),
    ("mat_sub", "mat_sub(a, b) → Matrix", "matrix"),
    ("matrix_from_table", "matrix_from_table(table, columns) → Matrix", "matrix"),
    ("matrix_to_table", "matrix_to_table(matrix) → Table", "matrix"),
    ("norm", "norm(matrix) → Float", "matrix"),
    ("ones", "ones(nrow, ncol) → Matrix", "matrix"),
    ("read_f64_matrix", "read_f64_matrix(path) → Matrix", "matrix"),
    ("row", "row(matrix, i) → List[Float]", "matrix"),
    ("row_means", "row_means(matrix) → List[Float]", "matrix"),
    ("row_sums", "row_sums(matrix) → List[Float]", "matrix"),
    ("solve", "solve(a, b) → List[Float]", "matrix"),
    ("svd", "svd(matrix) → Record{u, d, vt}", "matrix"),
    ("trace", "trace(matrix) → Float", "matrix"),
    // Plotting: described from the implementation
    ("alignment_view", "alignment_view(sequences, {title, color_by, start, end, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("circos_plot", "circos_plot(data, {track, title, width, format}?) → Str (SVG) | Nil", "plot"),
    ("hic_map", "hic_map(matrix, {title, chars, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("oncoprint", "oncoprint(table, {sample, gene, title, theme, palette, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("phylo_tree", "phylo_tree(tree, {title, layout, branch_length, show_tip_labels, tip_label_size, tip_order, x_max, line_color, tip_color, clade_highlights, columns, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("save_plot", "save_plot(svg_or_spec, path, {profile, width_mm, height_mm, font}?) → Str (path)", "plot"),
    ("sequence_logo", "sequence_logo(sequences, {title, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("upset", "upset(sets, {sets, title, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("upset_plot", "upset_plot(sets, {sets, order_by, min_size, text_scale, max_intersections, title, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("venn", "venn(sets, {sets, fill, border, name_colors, opacity, line_width, name_size, count_size, title, width, height, format}?) → Str (SVG) | Nil", "plot"),
    ("volcano_plot", "volcano_plot(data, {fc_cutoff, p_cutoff, title, width, height, names, name_col, format}?) → Str (SVG) | Nil", "plot"),
    // Provenance: described from the implementation
    ("plan_backend", "plan_backend(capability, {strict, n_cells}?) → Record{capability, backend, ok, reason, warnings}", "provenance"),
    ("provenance_log", "provenance_log() → List[Record]", "provenance"),
    // Single-cell: described from the implementation
    ("atac_batch_mixing", "atac_batch_mixing(embedding, batch_ids, k=30) → Record{mixing_score, expected_random_mixing, fraction_of_random, per_cell, k, n_compared_neighbours, n_batches, metric}", "singlecell"),
    ("atac_depth_cor", "atac_depth_cor(counts, embedding, n_components?) → Record{correlations, n_components, depth_metric}", "singlecell"),
    ("atac_detected_features", "atac_detected_features(matrix, min_cells) → List[Int]", "singlecell"),
    ("atac_fragment_qc", "atac_fragment_qc(fragments, barcodes?, max_lines?) → Table", "singlecell"),
    ("atac_frip", "atac_frip(peak_region_fragments, passed_filters) → List[Float]", "singlecell"),
    ("atac_ngs101_qc", "atac_ngs101_qc(passed_filters, tss_enrichment, pct_reads_in_peaks, nucleosome_signal, blacklist_ratio) → Record{keep, indices, n_before, n_after, failed_low_depth, failed_high_depth, failed_low_tss, failed_low_frip, failed_high_nucleosome, failed_high_blacklist, profile}", "singlecell"),
    ("atac_peak_qc", "atac_peak_qc(matrix, peaks, blacklist?) → Table", "singlecell"),
    ("atac_tfidf", "atac_tfidf(matrix, scale_factor=10000) → SparseMatrix", "singlecell"),
    ("atac_top_features", "atac_top_features(matrix, min_cutoff=0) → List[Int]", "singlecell"),
    ("atac_tss_qc", "atac_tss_qc(fragments, tss, barcodes, region_extension=1000) → Table", "singlecell"),
    ("gene_activity", "gene_activity(fragments, genes, upstream=2000, downstream=0, barcodes?) → Record{matrix, genes, barcodes, n_cells, n_genes, obs, var, layers, is_sparse, n_fragments, n_fragments_in_features}", "singlecell"),
    ("louvain_cluster", "louvain_cluster(embedding, k, resolution?) → List[Int]", "singlecell"),
    ("louvain_graph", "louvain_graph(edges, n_nodes, resolution, n_start?) → List[Int]", "singlecell"),
    ("peak_matrix", "peak_matrix(fragments, peaks, barcodes?) → Record{matrix, genes, barcodes, n_cells, n_genes, obs, var, layers, is_sparse, n_fragments, n_fragments_in_features}", "singlecell"),
    ("peak_matrix_sparse", "peak_matrix_sparse(fragments, peaks, barcodes?) → Record{matrix, genes, barcodes, n_cells, n_genes, obs, var, layers, is_sparse, n_fragments, n_fragments_in_features}", "singlecell"),
    ("sc_anchor_candidates", "sc_anchor_candidates(left_embedding, right_embedding, {k_anchor, k_neighbours}?) → Record{candidate_anchors, left_count, right_count, dims, k_anchor, k_neighbours, compute_method}", "singlecell"),
    ("sc_find_all_markers", "sc_find_all_markers(matrix, clusters, {genes, min_pct, logfc_threshold, only_pos, return_thresh}?) → List[Record{gene, cluster, p_value, p_adj, avg_log2fc, pct_1, pct_2}]", "singlecell"),
    ("sc_find_anchors", "sc_find_anchors(left, right, {reduction, dims, k_anchor, k_filter, k_score, max_features, trace_neighbours}?) → Record{anchors, candidate_anchors, left_embedding, right_embedding, filter_features, ...}", "singlecell"),
    ("sc_integrate_anchors", "sc_integrate_anchors(reference, query, anchor_set, {k_weight, sd_weight, weight_reduction, return_details, diagnostic_weight_cells}?) → Matrix|Record", "singlecell"),
    ("sc_scale", "sc_scale(matrix, clip?) → Matrix", "singlecell"),
    ("sc_umap", "sc_umap(embedding, {n_components, n_neighbors, n_epochs, min_dist, spread, metric, seed, negative_sample_rate}?) → List", "singlecell"),
    ("snn_graph", "snn_graph(embedding, k?, prune?) → List[Record{source, target, weight}]", "singlecell"),
    // Statistics: described from the implementation
    ("ari", "ari(labels_a, labels_b) → Float", "stats"),
    ("bh_adjust", "bh_adjust(p_values) → List[Float]", "stats"),
    ("bonferroni_adjust", "bonferroni_adjust(p_values) → List[Float]", "stats"),
    ("bootstrap_ci", "bootstrap_ci(values, n_bootstrap=1000, confidence=0.95) → Table", "stats"),
    ("genomic_inflation", "genomic_inflation(p_values) → Float", "stats"),
    ("nls", "nls(x, y, model, start, {max_iter, tol}?) → Record{params, std_errors, fitted, residuals, rss, sigma, df, n, iterations, converged}", "stats"),
    ("pearson_correlation", "pearson_correlation(x, y) → Float", "stats"),
    // Streaming: described from the implementation
    ("to_stream", "to_stream(collection) → Stream", "stream"),
    // String: described from the implementation
    ("ascii", "ascii(char) → Int", "string"),
    ("chars", "chars(text) → List[Str]", "string"),
    ("chr", "chr(code) → Str", "string"),
    ("is_subsequence", "is_subsequence(needle, text) → Bool", "string"),
    ("lcp_array", "lcp_array(text) → List[Int]", "string"),
    ("lcs", "lcs(a, b) → Str", "string"),
    ("repeat", "repeat(value, n) → Str|List", "string"),
    ("replace", "replace(str, from, to) → Str", "string"),
    ("suffix_array", "suffix_array(text) → List[Int]", "string"),
    // Table: described from the implementation
    ("col", "col(table, column) → List", "table"),
    ("columns", "columns(table) → List[Str]", "table"),
    ("diff_table", "diff_table(old, new, key?) → Record{added, removed, changed, unchanged}", "table"),
    ("rank", "rank(table_or_matrix, column?, {by}?) → Table|Int", "table"),
    ("read_parquet", "read_parquet(path) → Table", "table"),
    ("write_parquet", "write_parquet(data, path, {compression}?) → Record{rows, cols, output}", "table"),
    // Text: described from the implementation
    ("regex_captures", "regex_captures(text, pattern) → List|Nil", "text"),
    ("regex_find", "regex_find(text, pattern) → List[Str]", "text"),
    ("regex_find_all", "regex_find_all(text, pattern) → List[Str]", "text"),
    ("regex_match", "regex_match(text, pattern) → Bool", "text"),
    ("regex_replace", "regex_replace(text, pattern, replacement) → Str", "text"),
    ("regex_replace_all", "regex_replace_all(text, pattern, replacement) → Str", "text"),
    ("regex_split", "regex_split(text, pattern) → List[Str]", "text"),
    ("scan_bio", "scan_bio(text) → Record{genes, variants, accessions, species, files, total}", "text"),
    ("to_html", "to_html(value) → Str", "text"),
    ("to_markdown", "to_markdown(value) → Str", "text"),
    // Type predicates: described from the implementation
    ("is_aligned_read", "is_aligned_read(value) → Bool", "type"),
    ("is_db", "is_db(value) → Bool", "type"),
    ("is_gene", "is_gene(value) → Bool", "type"),
    ("is_genome", "is_genome(value) → Bool", "type"),
    ("is_quality", "is_quality(value) → Bool", "type"),
    ("is_variant", "is_variant(value) → Bool", "type"),
    // Builtins added by the engine rounds.
    ("to_record", "to_record(value) → Record", "core"),
    ("cor_test", "cor_test(x, y, options?) → Record", "stats"),
];

const CATEGORIES: &[(&str, &str)] = &[
    ("core", "Core"),
    ("list", "List"),
    ("hof", "Higher-Order (map/filter/...)"),
    ("string", "String"),
    ("math", "Math"),
    ("stats", "Statistics"),
    ("map", "Map/Record"),
    ("table", "Table/Stream"),
    ("fs", "Filesystem"),
    ("plot", "Plotting"),
    ("matrix", "Matrix"),
    ("enrich", "Enrichment"),
    ("bio", "Bio (sequences, I/O)"),
    ("api", "Bio APIs"),
    ("hash", "Hashing/Encoding"),
    ("datetime", "Date/Time"),
    ("text", "Text Processing"),
    ("type", "Type Predicates"),
    ("container", "Containers (Docker/Podman/BioContainers)"),
    ("llm", "LLM Chat (Anthropic/OpenAI/Ollama)"),
    ("transfer", "Transfer (FTP/SFTP/S3/GCS/rsync/Aspera/SRA)"),
    ("coord", "Coordinate Systems (BED/VCF/GFF/SAM)"),
    ("kmer", "K-mer Analysis"),
    ("sparse", "Sparse Matrix"),
    ("singlecell", "Single-Cell RNA-seq"),
    ("stream", "Streaming"),
    ("provenance", "Data Provenance"),
    ("data", "Data (JSON, SQLite, graphs)"),
];

fn cmd_builtins(filter: &str) {
    let filter = filter.trim().to_lowercase();
    if filter.is_empty() {
        // Show category summary
        println!("{BOLD}Built-in function categories:{RESET}");
        for (key, label) in CATEGORIES {
            let count = BUILTIN_CATALOG.iter().filter(|(_, _, c)| c == key).count();
            println!("  {CYAN}{key:<12}{RESET} {label} ({count} functions)");
        }
        let runtime_count = all_builtin_names().len();
        let documented_count = BUILTIN_CATALOG.len();
        println!();
        println!(
            "{DIM}{documented_count} functions have detailed REPL metadata; {runtime_count} runtime built-ins are available.{RESET}"
        );
        println!("{DIM}Use :builtins <category> to list functions, e.g. :builtins stats{RESET}");
        println!("{DIM}Use ?name to show signature, e.g. ?mean{RESET}");
        return;
    }
    // Find matching category or search by name
    let matches: Vec<_> = BUILTIN_CATALOG
        .iter()
        .filter(|(name, _, cat)| cat.contains(filter.as_str()) || name.contains(filter.as_str()))
        .collect();
    let mut runtime_matches: Vec<_> = all_builtin_names()
        .into_iter()
        .filter(|name| name.contains(filter.as_str()))
        .filter(|name| !BUILTIN_CATALOG.iter().any(|(n, _, _)| n == name))
        .collect();
    runtime_matches.sort_unstable();
    runtime_matches.dedup();

    if matches.is_empty() && runtime_matches.is_empty() {
        println!("{DIM}No functions matching '{filter}'. Try :builtins for categories.{RESET}");
        return;
    }
    // Group by category
    let mut by_cat: std::collections::BTreeMap<&str, Vec<(&str, &str)>> =
        std::collections::BTreeMap::new();
    for (name, sig, cat) in &matches {
        by_cat.entry(cat).or_default().push((name, sig));
    }
    for (cat, fns) in &by_cat {
        let label = CATEGORIES
            .iter()
            .find(|(k, _)| k == cat)
            .map(|(_, l)| *l)
            .unwrap_or(cat);
        println!("{BOLD}{label}:{RESET}");
        for (_, sig) in fns {
            println!("  {CYAN}{sig}{RESET}");
        }
        println!();
    }
    if !runtime_matches.is_empty() {
        println!("{BOLD}Runtime built-ins without detailed REPL metadata:{RESET}");
        for name in runtime_matches {
            println!("  {CYAN}{name}(...){RESET}");
        }
        println!();
    }
}

fn cmd_fn_help(name: &str) {
    let name = name.trim();
    for (n, sig, cat) in BUILTIN_CATALOG {
        if *n == name {
            let label = CATEGORIES
                .iter()
                .find(|(k, _)| k == cat)
                .map(|(_, l)| *l)
                .unwrap_or(cat);
            println!("{CYAN}{sig}{RESET}  {DIM}[{label}]{RESET}");
            if let Some(summary) = builtin_summary(name) {
                println!("  {summary}");
            }
            return;
        }
    }
    if all_builtin_names().contains(&name) {
        println!("{CYAN}{name}(...){RESET}  {DIM}[runtime builtin; detailed metadata unavailable]{RESET}");
    } else {
        println!("{DIM}Unknown function: {name}. Try :builtins to browse.{RESET}");
    }
}

/// The one-line description of a builtin, or of the builtin an alias stands for.
fn builtin_summary(name: &str) -> Option<&'static str> {
    let name = bl_runtime::aliases::canonical_name(name).unwrap_or(name);
    BUILTIN_SUMMARIES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, summary)| *summary)
}

fn fn_signature(name: &str) -> Option<&'static str> {
    for (n, sig, _) in BUILTIN_CATALOG {
        if *n == name {
            return Some(sig);
        }
    }
    None
}

// ── Continuation detection ──────────────────────────────────────

/// Check if the input needs continuation (unclosed delimiters or trailing pipe).
/// Returns true if the completed input could plausibly be extended with `|>`.
/// Only returns true when there's already a pipe in progress, so that
/// normal one-liners like `let x = 5` execute immediately.
///
/// Multi-line pipe chains are written with the pipe on the first line:
///   let passed = variants |>
///     filter(|v| v.filter == "PASS") |>
///     map(|v| v.chrom)
///
/// Or with a trailing backslash:
///   let passed = variants \
///     |> filter(|v| v.filter == "PASS")
/// What a line starting with `|>` pipes from: the last result if there is
/// one, else the variable the last `let` bound (a `let` has no value of its
/// own). `None` when the session has produced neither.
fn pipe_source(has_last_result: bool, last_let: Option<&str>) -> Option<String> {
    if has_last_result {
        Some("_".to_string())
    } else {
        last_let.map(str::to_string)
    }
}

/// What a Ctrl+C at the prompt should do.
#[derive(Debug, PartialEq, Eq)]
enum InterruptAction {
    /// Say how to quit.
    Hint,
    /// Leave the REPL.
    Quit,
}

/// Counts Ctrl+C presses at the prompt: the first says how to quit, a second
/// one straight after it quits. Any line entered in between starts over.
#[derive(Default)]
struct QuitGuard {
    armed: bool,
}

impl QuitGuard {
    fn interrupt(&mut self) -> InterruptAction {
        if self.armed {
            InterruptAction::Quit
        } else {
            self.armed = true;
            InterruptAction::Hint
        }
    }

    fn reset(&mut self) {
        self.armed = false;
    }
}

/// A REPL command typed as a plain word.
#[derive(Debug, PartialEq, Eq)]
enum BareCommand {
    Quit,
    Help,
}

/// The name a line would look up if it were one of the plain-word commands:
/// the line itself, without an empty call.
fn bare_name(line: &str) -> &str {
    let line = line.trim();
    line.strip_suffix("()").unwrap_or(line).trim_end()
}

/// Read `quit`, `exit` and `help` (and `quit()` / `exit()`) as the commands
/// they name. `bound` is what the name currently holds in the session: a
/// builtin or nothing leaves the word free to be a command, anything else is
/// the user's own variable and is evaluated as usual.
fn bare_command(line: &str, bound: Option<&Value>) -> Option<BareCommand> {
    if !matches!(bound, None | Some(Value::NativeFunction { .. })) {
        return None;
    }
    let called = line.trim().ends_with("()");
    match bare_name(line) {
        "quit" | "exit" => Some(BareCommand::Quit),
        "help" if !called => Some(BareCommand::Help),
        _ => None,
    }
}

/// Record a Ctrl+C that arrived while a statement was running. Returns true
/// when a stop had already been asked for and not acted on.
fn request_stop(flag: &AtomicBool) -> bool {
    flag.swap(true, Ordering::Relaxed)
}

/// The outcome of reading the rest of a multi-line statement.
#[derive(Debug, PartialEq, Eq)]
enum Gathered {
    /// The whole statement, and a line read past its end that belongs to the
    /// next prompt.
    Complete {
        input: String,
        pending: Option<String>,
    },
    /// Ctrl+C: the statement is abandoned.
    Cancelled,
}

/// Keep reading lines while `input` is incomplete (unclosed delimiters, a
/// trailing operator, a block keyword without its brace) or is a pipe chain
/// that may have further stages.
fn gather_continuation(
    mut input: String,
    read: &mut dyn FnMut(&str) -> Result<String, ReadlineError>,
) -> Gathered {
    loop {
        if !needs_continuation(&input) {
            // Input looks complete — but peek for a |> continuation
            // so that multi-line pipe chains work:
            //   let x = expr
            //     |> map(...)
            //     |> filter(...)
            if !could_continue_with_pipe(&input) {
                break;
            }
            match read(CONTINUATION) {
                Ok(cont) => {
                    let ct = cont.trim();
                    if ct.starts_with("|>") || ct.starts_with('~') {
                        input.push('\n');
                        input.push_str(&cont);
                        // keep looping — might be more pipe stages
                    } else if ct.is_empty() {
                        // blank line ends the expression
                        break;
                    } else {
                        // Not a pipe continuation — save for the next prompt
                        return Gathered::Complete {
                            input,
                            pending: Some(cont),
                        };
                    }
                }
                Err(ReadlineError::Interrupted) => return Gathered::Cancelled,
                Err(_) => break,
            }
        } else {
            match read(CONTINUATION) {
                Ok(cont) => {
                    input.push('\n');
                    input.push_str(&cont);
                }
                Err(ReadlineError::Interrupted) => return Gathered::Cancelled,
                Err(_) => break,
            }
        }
    }
    Gathered::Complete {
        input,
        pending: None,
    }
}

fn could_continue_with_pipe(input: &str) -> bool {
    // If we already have a multi-line pipe chain, keep accepting more |> lines
    let line_count = input.lines().count();
    if line_count >= 2 && input.contains("|>") {
        // The input already has pipe(s) across lines — peek for more
        let last_line = input.trim_end().lines().last().unwrap_or("");
        let last = if let Some(idx) = last_line.find('#') {
            last_line[..idx].trim_end()
        } else {
            last_line.trim_end()
        };
        let last_ch = last.chars().last().unwrap_or(' ');
        return last_ch.is_alphanumeric() || last_ch == '_' || matches!(last_ch, ')' | ']' | '}');
    }
    false
}

/// Extract the variable name from a `let name = ...` statement.
fn extract_let_var(input: &str) -> Option<String> {
    let trimmed = input.trim();
    // Check for `let varname = ...`
    if trimmed.starts_with("let ") {
        let rest = trimmed[4..].trim_start();
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            return Some(name);
        }
    }
    // Check for `... |> into varname`
    if let Some(pos) = trimmed.rfind("|> into ") {
        let rest = trimmed[pos + 8..].trim();
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            return Some(name);
        }
    }
    None
}

fn needs_continuation(input: &str) -> bool {
    let mut parens = 0i32;
    let mut braces = 0i32;
    let mut brackets = 0i32;
    let mut in_string = false;
    // Brackets inside a `#` comment are prose, not syntax. Counting them meant a
    // line like
    //     let a = 1  # TODO: wrap this in a { block
    // left the REPL waiting for a closing brace that was never coming: it then
    // swallowed every following line as continuation, including `:quit`, and
    // eventually failed to parse the lot. Comments run to end of line, so the
    // flag resets on the newline. String literals were already handled.
    let mut in_comment = false;
    let mut prev_char = '\0';

    for ch in input.chars() {
        if ch == '\n' {
            in_comment = false;
            prev_char = ch;
            continue;
        }
        if in_comment {
            prev_char = ch;
            continue;
        }
        if in_string {
            if ch == '"' && prev_char != '\\' {
                in_string = false;
            }
        } else {
            match ch {
                '#' => in_comment = true,
                '"' => in_string = true,
                '(' => parens += 1,
                ')' => parens -= 1,
                '{' => braces += 1,
                '}' => braces -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                _ => {}
            }
        }
        prev_char = ch;
    }

    if parens > 0 || braces > 0 || brackets > 0 {
        return true;
    }

    // Check for trailing pipe operator or trailing binary operators
    let trimmed = input.trim_end();
    if trimmed.ends_with("|>") || trimmed.ends_with("|>>") {
        return true;
    }

    // Check if the last non-comment line ends with a token that expects continuation
    // (e.g. `+`, `-`, `*`, `/`, `&&`, `||`, `==`, `,`, `=`, `and`, `or`, `|>`)
    let last_line = trimmed.lines().last().unwrap_or("").trim();
    let last_line_no_comment = if let Some(idx) = last_line.find('#') {
        last_line[..idx].trim_end()
    } else {
        last_line
    };
    if last_line_no_comment.ends_with("and")
        || last_line_no_comment.ends_with("or")
        || last_line_no_comment.ends_with('+')
        || last_line_no_comment.ends_with('\\')
    {
        return true;
    }

    // Block constructs without an opening brace are incomplete.
    // e.g. `for x in list` needs `{ ... }`, `fn foo(x)` needs `{ body }`.
    let first = trimmed.lines().next().unwrap_or("").trim();
    let has_brace = braces_seen(input);
    if (first.starts_with("for ")
        || first.starts_with("while ")
        || first.starts_with("fn ")
        || first.starts_with("match "))
        && !has_brace
    {
        return true;
    }
    // `if` can use either `{ }` blocks or `then` keyword
    if first.starts_with("if ") && !has_brace && !input.contains("then") {
        return true;
    }

    false
}

/// Returns true if the input contains at least one `{` outside of strings.
fn braces_seen(input: &str) -> bool {
    let mut in_string = false;
    let mut prev = '\0';
    for ch in input.chars() {
        if in_string {
            if ch == '"' && prev != '\\' {
                in_string = false;
            }
        } else {
            if ch == '"' {
                in_string = true;
            }
            if ch == '{' {
                return true;
            }
        }
        prev = ch;
    }
    false
}

/// Heuristic: returns true if the input looks like an expression whose result
/// could be piped into a `|>` on the next line.  Returns false for statements
/// (assignments, definitions, control flow, imports) that execute for side
/// effects and produce no meaningful pipeable value.
// ── Colored Value Display ────────────────────────────────────────

/// Maximum column width for table display.
const MAX_COL_WIDTH: usize = 40;
/// Maximum rows shown before truncation.
const MAX_TABLE_ROWS: usize = 20;

static PLOT_FILE_SEQUENCE: AtomicUsize = AtomicUsize::new(1);

fn is_svg_document(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.starts_with("<svg") && trimmed.ends_with("</svg>")
}

fn decode_svg_text(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The opening `<svg ...>` tag, without its closing angle bracket.
///
/// Quote-aware, so an attribute value containing `>` cannot end the tag early.
fn root_svg_tag(svg: &str) -> &str {
    let Some(start) = svg.find("<svg") else {
        return "";
    };
    let rest = &svg[start..];
    let mut inside_quotes = false;
    for (index, character) in rest.char_indices() {
        match character {
            '"' => inside_quotes = !inside_quotes,
            '>' if !inside_quotes => return &rest[..index],
            _ => {}
        }
    }
    rest
}

/// The plot's accessible name, taken from the root `<svg>` element.
///
/// Scoped to the root tag rather than the whole document: searching the whole
/// document picks up an `aria-label` on an inner group and captions the preview
/// with one part of the figure instead of the figure.
fn svg_plot_label(svg: &str) -> String {
    if let Some((_, after)) = root_svg_tag(svg).split_once("aria-label=\"") {
        if let Some(label) = after.split('"').next() {
            if !label.trim().is_empty() {
                return decode_svg_text(label.trim());
            }
        }
    }
    if let Some(title_start) = svg.find("<title") {
        if let Some(content_start) = svg[title_start..].find('>') {
            let content = &svg[title_start + content_start + 1..];
            if let Some(content_end) = content.find("</title>") {
                let title = content[..content_end].trim();
                if !title.is_empty() {
                    return decode_svg_text(title);
                }
            }
        }
    }
    "BioLang plot".to_string()
}

fn save_cli_plot(svg: &str) -> std::result::Result<PathBuf, String> {
    let directory = std::env::var_os(PLOT_DIR_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("biolang-plots"));
    std::fs::create_dir_all(&directory).map_err(|error| {
        format!(
            "cannot create plot directory '{}': {error}",
            directory.display()
        )
    })?;
    loop {
        let sequence = PLOT_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!("plot-{sequence:03}.svg"));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path);
        match file {
            Ok(mut file) => {
                file.write_all(svg.as_bytes())
                    .map_err(|error| format!("cannot write plot '{}': {error}", path.display()))?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot create plot '{}': {error}", path.display())),
        }
    }
}

fn open_cli_plot(path: &std::path::Path) -> std::result::Result<(), String> {
    #[cfg(any(target_os = "windows", target_os = "macos", unix))]
    {
        #[cfg(target_os = "windows")]
        let child = std::process::Command::new("explorer.exe").arg(path).spawn();
        #[cfg(target_os = "macos")]
        let child = std::process::Command::new("open").arg(path).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let child = std::process::Command::new("xdg-open").arg(path).spawn();

        child
            .map(|_| ())
            .map_err(|error| format!("could not open '{}': {error}", path.display()))
    }
    // Written as its own block rather than an early `return`, so this arm is
    // syntactically complete on a target that reaches it instead of falling
    // through to a `child` binding that was never created there.
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        let _ = path;
        Err("opening plots is not supported on this platform; use :plot file".to_string())
    }
}

fn strip_cli_style(text: String, keep_style: bool) -> String {
    // The SVG itself travels through here, and it never carries escapes, so the
    // ten passes below are worth skipping rather than running over a document.
    if keep_style || !text.contains('\x1b') {
        return text;
    }
    [
        RED, GREEN, YELLOW, BLUE, MAGENTA, CYAN, DIM, BOLD, UNDERLINE, RESET,
    ]
    .into_iter()
    .fold(text, |plain, code| plain.replace(code.code(), ""))
}

/// What the CLI writes for one plot, split by stream.
///
/// `stdout` carries the chosen representation of the figure -- terminal art, or
/// the SVG itself. `stderr` carries status and diagnostics: where a file was
/// written, why a preview could not be drawn, that display is suppressed.
/// Keeping them apart is what lets `bl run figure.bl --print-result > out.svg`
/// go on producing an SVG while an interactive terminal gets a picture.
#[derive(Debug)]
struct PlotRender {
    stdout: String,
    stderr: String,
}

fn emit_plot_render(rendered: &PlotRender) {
    if !rendered.stdout.is_empty() {
        println!("{}", rendered.stdout);
    }
    if !rendered.stderr.is_empty() {
        eprintln!("{}", rendered.stderr);
    }
}

fn render_cli_plot(
    svg: &str,
    mode: PlotDisplayMode,
    stdout_is_terminal: bool,
    stderr_is_terminal: bool,
) -> PlotRender {
    render_plot_for(
        svg,
        mode,
        stdout_is_terminal,
        stderr_is_terminal,
        image_protocol(),
    )
}

/// [`render_cli_plot`] for a terminal that takes images by `protocol`.
fn render_plot_for(
    svg: &str,
    mode: PlotDisplayMode,
    stdout_is_terminal: bool,
    stderr_is_terminal: bool,
    protocol: Option<TerminalImage>,
) -> PlotRender {
    let label = svg_plot_label(svg);
    let wants_image = matches!(mode, PlotDisplayMode::Auto | PlotDisplayMode::Image);
    let image = mode
        .image_encoding()
        .or(if wants_image { protocol } else { None })
        // Image codes are for a terminal to read; a file or a pipe never gets
        // them, whatever was asked for.
        .filter(|_| stdout_is_terminal);
    let mut reason = String::new();
    if let Some(encoding) = image {
        match bl_runtime::plot::render_svg_image(svg, image_columns(), 28, encoding) {
            Ok(drawn) => {
                return PlotRender {
                    stdout: strip_cli_style(format!("{BOLD}{label}{RESET}\n"), color_enabled())
                        + &drawn,
                    stderr: String::new(),
                }
            }
            Err(error) => {
                reason = format!("{YELLOW}[plot: {label}; image unavailable: {error}]{RESET}\n")
            }
        }
    } else if mode == PlotDisplayMode::Image && stdout_is_terminal {
        reason = format!(
            "{YELLOW}[plot: this terminal is not known to show images; if it does, use --plot kitty, iterm or sixel]{RESET}\n"
        );
    }
    let mode = match mode {
        PlotDisplayMode::Image
        | PlotDisplayMode::Kitty
        | PlotDisplayMode::Iterm
        | PlotDisplayMode::Sixel
        | PlotDisplayMode::Blocks => PlotDisplayMode::Auto,
        other => other,
    };
    // `auto` means "make a terminal readable", not "change what a pipeline
    // receives". Redirected output therefore keeps the SVG it has always had,
    // so a script that writes a figure to a file is unaffected by this feature.
    let effective = match mode {
        PlotDisplayMode::Auto if stdout_is_terminal => PlotDisplayMode::Unicode,
        PlotDisplayMode::Auto => PlotDisplayMode::Raw,
        other => other,
    };
    let (out, err) = match effective {
        PlotDisplayMode::Unicode | PlotDisplayMode::Ascii => {
            let style = if effective == PlotDisplayMode::Unicode {
                bl_runtime::plot::TerminalPlotStyle::Braille
            } else {
                bl_runtime::plot::TerminalPlotStyle::Ascii
            };
            match bl_runtime::plot::render_svg_terminal(
                svg,
                term_width().saturating_sub(2).min(96),
                28,
                style,
            ) {
                Ok(preview) => (
                    format!(
                        "{BOLD}{label}{RESET}\n{preview}\n{DIM}SVG kept in `_`; use save_plot(_, \"plot.svg\").{RESET}"
                    ),
                    String::new(),
                ),
                // A renderer failure must not destroy the figure. The SVG goes
                // out unchanged and the reason goes to stderr, so the worst
                // case is the old behaviour plus an explanation.
                Err(error) => (
                    svg.to_string(),
                    format!("{YELLOW}[plot: {label}; terminal preview unavailable: {error}]{RESET}"),
                ),
            }
        }
        PlotDisplayMode::File | PlotDisplayMode::Open => match save_cli_plot(svg) {
            Ok(path) => {
                let opened = if effective == PlotDisplayMode::Open {
                    open_cli_plot(&path)
                } else {
                    Ok(())
                };
                let message = match opened {
                    Ok(()) => {
                        let action = if effective == PlotDisplayMode::Open {
                            "Opened"
                        } else {
                            "Saved"
                        };
                        format!("{GREEN}{action} {label}: {}{RESET}", path.display())
                    }
                    Err(error) => format!(
                        "{YELLOW}Saved plot to {} but could not open it: {error}{RESET}",
                        path.display()
                    ),
                };
                (String::new(), message)
            }
            Err(error) => (
                String::new(),
                format!("{RED}Plot export failed: {error}{RESET}"),
            ),
        },
        PlotDisplayMode::Raw => (svg.to_string(), String::new()),
        // Suppressed, but not silent: a REPL that printed nothing at all for a
        // plot expression looks broken rather than quiet. The acknowledgement
        // is on stderr so a redirected stdout still receives nothing.
        PlotDisplayMode::None => (
            String::new(),
            format!("{DIM}[plot: {label}; display suppressed]{RESET}"),
        ),
        // Resolved above.
        _ => (svg.to_string(), String::new()),
    };
    let err = reason + &err;
    let err = err.trim_end().to_string();
    PlotRender {
        // `--color always` keeps the styling on a pipe too.
        stdout: strip_cli_style(out, stdout_is_terminal || color_forced()),
        stderr: strip_cli_style(err, stderr_is_terminal || color_forced()),
    }
}

/// Print a final CLI or REPL value with terminal-aware plot handling.
pub fn print_cli_value(value: &Value) {
    match value {
        Value::Table(t) => print_table(t),
        Value::Str(svg) if is_svg_document(svg) => {
            emit_plot_render(&render_cli_plot(
                svg,
                PlotDisplayMode::current(),
                std::io::stdout().is_terminal(),
                std::io::stderr().is_terminal(),
            ));
        }
        _ => println!("{}", colorize_value(value)),
    }
}

/// Rewrite printed text according to the plot policy.
///
/// Returns what belongs on stdout -- borrowed when nothing had to change, which
/// is every ordinary line a script prints -- and the diagnostics that belong on
/// stderr.
fn transform_cli_output<'a>(
    text: &'a str,
    mode: PlotDisplayMode,
    stdout_is_terminal: bool,
    stderr_is_terminal: bool,
) -> (Cow<'a, str>, String) {
    // `raw`, and `auto` with stdout redirected, both hand the SVG through
    // untouched, so there is nothing to scan for and nothing to copy.
    let passes_through =
        mode == PlotDisplayMode::Raw || (mode == PlotDisplayMode::Auto && !stdout_is_terminal);
    if passes_through || !text.contains("<svg") {
        return (Cow::Borrowed(text), String::new());
    }

    let mut output = String::new();
    let mut diagnostics = String::new();
    let mut cursor = 0usize;
    let mut found_plot = false;
    while let Some(relative_start) = text[cursor..].find("<svg") {
        let start = cursor + relative_start;
        let Some(relative_end) = text[start..].find("</svg>") else {
            break;
        };
        let end = start + relative_end + "</svg>".len();
        let prefix = &text[cursor..start];
        if !prefix.is_empty() && !prefix.ends_with('\n') && !prefix.ends_with('\r') {
            output.push_str(
                prefix.trim_end_matches(|character| character == ' ' || character == '\t'),
            );
            output.push('\n');
        } else {
            output.push_str(prefix);
        }
        let rendered = render_cli_plot(
            &text[start..end],
            mode,
            stdout_is_terminal,
            stderr_is_terminal,
        );
        if !rendered.stdout.is_empty() {
            output.push_str(&rendered.stdout);
            output.push('\n');
        }
        if !rendered.stderr.is_empty() {
            diagnostics.push_str(&rendered.stderr);
            diagnostics.push('\n');
        }
        cursor = end;
        if text[cursor..].starts_with("\r\n") {
            cursor += 2;
        } else if text[cursor..].starts_with('\n') {
            cursor += 1;
        }
        found_plot = true;
    }
    if !found_plot {
        return (Cow::Borrowed(text), String::new());
    }
    output.push_str(&text[cursor..]);
    (Cow::Owned(output), diagnostics)
}

/// Route text printed by a script through the same plot display policy.
/// Ordinary text is byte-for-byte unchanged and is not copied. Complete SVG
/// documents are replaced even when a caller writes a label beside one, so
/// `println("QC", plot(...))` cannot leak markup into a terminal either.
pub fn write_cli_output(text: &str) {
    let (transformed, diagnostics) = transform_cli_output(
        text,
        PlotDisplayMode::current(),
        std::io::stdout().is_terminal(),
        std::io::stderr().is_terminal(),
    );
    print!("{transformed}");
    let _ = std::io::stdout().flush();
    if !diagnostics.is_empty() {
        eprint!("{diagnostics}");
    }
}

fn colorize_value(value: &Value) -> String {
    match value {
        Value::Nil => format!("{DIM}nil{RESET}"),
        Value::Bool(b) => format!("{YELLOW}{b}{RESET}"),
        Value::Int(n) => format!("{CYAN}{n}{RESET}"),
        Value::Float(f) => format!("{CYAN}{f}{RESET}"),
        Value::Str(s) => format!("{GREEN}\"{s}\"{RESET}"),
        Value::DNA(seq) => {
            let colored_bases = colorize_bases(&seq.data, false);
            format!("{BOLD}DNA({RESET}{colored_bases}{BOLD}){RESET}")
        }
        Value::RNA(seq) => {
            let colored_bases = colorize_bases(&seq.data, true);
            format!("{BOLD}RNA({RESET}{colored_bases}{BOLD}){RESET}")
        }
        Value::Protein(seq) => {
            let colored_aa = colorize_protein(&seq.data);
            format!("{BOLD}Protein({RESET}{colored_aa}{BOLD}){RESET}")
        }
        Value::Interval(iv) => format!("{BLUE}{iv}{RESET}"),
        Value::List(items) => {
            if items.is_empty() {
                return format!("{DIM}[]{RESET}");
            }
            if items.len() <= 10 {
                let parts: Vec<String> = items.iter().map(colorize_value).collect();
                format!("[{}]", parts.join(", "))
            } else {
                let parts: Vec<String> = items[..10].iter().map(colorize_value).collect();
                format!(
                    "[{}, {DIM}... {} more{RESET}]",
                    parts.join(", "),
                    items.len() - 10
                )
            }
        }
        Value::Record(fields) => {
            if fields.len() > 3 {
                // Pretty-print with indentation
                let mut out = String::from("{\n");
                for (k, v) in fields.iter() {
                    out.push_str(&format!("  {BOLD}{k}{RESET}: {},\n", colorize_value(v)));
                }
                out.push('}');
                out
            } else {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{BOLD}{k}{RESET}: {}", colorize_value(v)))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
        }
        Value::Map(m) => {
            let parts: Vec<String> = m
                .iter()
                .map(|(k, v)| format!("{BOLD}{k}{RESET}: {}", colorize_value(v)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        Value::Matrix(m) => format!("{BLUE}{m}{RESET}"),
        Value::Stream(s) => format!("{DIM}<stream {}>{RESET}", s.label),
        Value::Function(function_) => {
            let bl_core::value::FunctionValue { name, .. } = &**function_;
            format!(
                "{DIM}<fn {}>{RESET}",
                name.as_deref().unwrap_or("anonymous")
            )
        }
        Value::NativeFunction { name, .. } => format!("{DIM}<builtin {name}>{RESET}"),
        Value::Formula(_) => format!("{DIM}<formula>{RESET}"),
        Value::PluginFunction(pluginfunction_) => {
            let bl_core::value::PluginFunctionValue {
                plugin_name,
                operation,
                ..
            } = &**pluginfunction_;
            format!("{DIM}<plugin:{plugin_name}.{operation}>{RESET}")
        }
        Value::CompiledClosure(h) if h.is::<bl_core::value::DatabaseHandle>() => {
            format!("{DIM}{value}{RESET}")
        }
        Value::CompiledClosure(_) => format!("{DIM}<compiled closure>{RESET}"),
        Value::Table(t) => format!("{DIM}Table: {} x {}{RESET}", t.num_rows(), t.num_cols()),
        Value::Range {
            start,
            end,
            inclusive,
        } => {
            if *inclusive {
                format!("{CYAN}{start}..={end}{RESET}")
            } else {
                format!("{CYAN}{start}..{end}{RESET}")
            }
        }
        Value::EnumValue(enumvalue_) => {
            let bl_core::value::EnumInstance {
                enum_name,
                variant,
                fields,
            } = &**enumvalue_;
            if fields.is_empty() {
                format!("{MAGENTA}{enum_name}::{variant}{RESET}")
            } else {
                let args: Vec<String> = fields.iter().map(colorize_value).collect();
                format!(
                    "{MAGENTA}{enum_name}::{variant}{RESET}({})",
                    args.join(", ")
                )
            }
        }
        Value::Set(items) => {
            let parts: Vec<String> = items.iter().take(10).map(colorize_value).collect();
            if items.len() > 10 {
                format!(
                    "#{{{}, {DIM}... {} more{RESET}}}",
                    parts.join(", "),
                    items.len() - 10
                )
            } else {
                format!("#{{{}}}", parts.join(", "))
            }
        }
        Value::Regex { pattern, flags } => format!("{GREEN}/{pattern}/{flags}{RESET}"),
        Value::Future(_) => format!("{DIM}<future>{RESET}"),
        Value::Kmer(km) => format!("{MAGENTA}Kmer({}{RESET}{MAGENTA}){RESET}", km.decode()),
        Value::SparseMatrix(sm) => format!("{CYAN}{sm}{RESET}"),
        Value::Tuple(items) => {
            let parts: Vec<String> = items.iter().map(colorize_value).collect();
            format!(
                "({}{})",
                parts.join(", "),
                if items.len() == 1 { "," } else { "" }
            )
        }
        Value::Gene(gene_) => {
            let bl_core::value::GeneValue { symbol, .. } = &**gene_;
            format!("{MAGENTA}Gene({symbol}){RESET}")
        }
        Value::Variant(variant_) => {
            let bl_core::value::VariantValue { chrom, pos, .. } = &**variant_;
            format!("{MAGENTA}Variant({chrom}:{pos}){RESET}")
        }
        Value::Genome(genome_) => {
            let bl_core::value::GenomeValue { name, .. } = &**genome_;
            format!("{MAGENTA}Genome({name}){RESET}")
        }
        Value::Quality(scores) => format!("{BLUE}Quality({}bp){RESET}", scores.len()),
        Value::AlignedRead(r) => format!(
            "{MAGENTA}AlignedRead({} {}:{}){RESET}",
            r.qname, r.rname, r.pos
        ),
    }
}

/// Get terminal width from env or fallback.
/// How wide an image may be. Without COLUMNS the width is not known, and 80
/// is what a terminal has at least: one wider than the window is cut or
/// wrapped, which a table survives and an image does not.
fn image_columns() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|columns| columns.parse::<usize>().ok())
        .unwrap_or(80)
        .saturating_sub(2)
        .min(96)
}

fn term_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120)
}

fn print_table(t: &Table) {
    if t.columns.is_empty() || t.rows.is_empty() {
        println!("{DIM}(empty table){RESET}");
        return;
    }

    let ncols = t.columns.len();
    let show_rows = t.rows.len().min(MAX_TABLE_ROWS);
    let available_width = term_width();

    // Format all cell values as strings
    let mut col_cells: Vec<Vec<String>> = Vec::with_capacity(ncols);
    for ci in 0..ncols {
        let mut cells = Vec::with_capacity(show_rows + 1);
        cells.push(t.columns[ci].clone());
        for ri in 0..show_rows {
            let val = t.rows[ri].get(ci).cloned().unwrap_or(Value::Nil);
            // Widths are measured from these strings and the cells are padded
            // to match, so the newlines have to go before either happens.
            cells.push(table_cell(&val));
        }
        col_cells.push(cells);
    }

    // Compute natural column widths
    let natural_widths: Vec<usize> = col_cells
        .iter()
        .map(|cells| {
            cells
                .iter()
                .map(|c| c.chars().count())
                .max()
                .unwrap_or(3)
                .max(3)
        })
        .collect();

    // Adjust widths to fit terminal: borders take 1 + (3 * ncols) + 1 chars
    let border_overhead = 2 + 3 * ncols;
    let max_content = available_width.saturating_sub(border_overhead);
    let total_natural: usize = natural_widths.iter().sum();
    let widths: Vec<usize> = if total_natural <= max_content {
        natural_widths
            .iter()
            .map(|w| (*w).min(MAX_COL_WIDTH))
            .collect()
    } else {
        // Proportionally shrink columns to fit, min 3 chars each
        natural_widths
            .iter()
            .map(|w| {
                let scaled = (*w as f64 / total_natural as f64 * max_content as f64) as usize;
                scaled.max(3).min(MAX_COL_WIDTH)
            })
            .collect()
    };

    // Detect numeric columns (right-align them)
    let is_numeric: Vec<bool> = (0..ncols)
        .map(|ci| {
            t.rows[..show_rows].iter().all(|row| {
                matches!(
                    row.get(ci).unwrap_or(&Value::Nil),
                    Value::Int(_) | Value::Float(_) | Value::Nil
                )
            })
        })
        .collect();

    // Helper: truncate and pad a cell (returns plain text, no ANSI)
    let pad = |s: &str, width: usize, right_align: bool| -> String {
        let chars: Vec<char> = s.chars().collect();
        let display = if chars.len() > width {
            let truncated: String = chars[..width.saturating_sub(1)].iter().collect();
            format!("{truncated}…")
        } else {
            s.to_string()
        };
        let len = display.chars().count();
        if right_align && len < width {
            format!("{}{display}", " ".repeat(width - len))
        } else if len < width {
            format!("{display}{}", " ".repeat(width - len))
        } else {
            display
        }
    };

    // Build horizontal lines
    let line_parts: Vec<String> = widths.iter().map(|w| "─".repeat(*w + 2)).collect();
    let top_line = format!("┌{}┐", line_parts.join("┬"));
    let mid_line = format!("├{}┤", line_parts.join("┼"));
    let bot_line = format!("└{}┘", line_parts.join("┴"));

    // Print header info
    match t.meta.as_ref().and_then(|m| m.dataset_label.as_deref()) {
        Some(label) => println!(
            "{DIM}Table: {} rows × {} cols, dataset label {label:?}{RESET}",
            t.rows.len(),
            ncols
        ),
        None => println!("{DIM}Table: {} rows × {} cols{RESET}", t.rows.len(), ncols),
    }

    // Top border
    println!("{DIM}{top_line}{RESET}");

    // Header row — underline text only, pad with plain spaces
    let header_cells: Vec<String> = (0..ncols)
        .map(|ci| {
            let text = &t.columns[ci];
            let chars: Vec<char> = text.chars().collect();
            let w = widths[ci];
            let display = if chars.len() > w {
                let truncated: String = chars[..w.saturating_sub(1)].iter().collect();
                format!("{truncated}…")
            } else {
                text.to_string()
            };
            let len = display.chars().count();
            let padding = if len < w {
                " ".repeat(w - len)
            } else {
                String::new()
            };
            format!("{BOLD}{UNDERLINE}{display}{RESET}{padding}")
        })
        .collect();
    println!(
        "{DIM}│{RESET} {} {DIM}│{RESET}",
        header_cells.join(&format!(" {DIM}│{RESET} "))
    );

    // Separator
    println!("{DIM}{mid_line}{RESET}");

    // Data rows
    for ri in 0..show_rows {
        let row_cells: Vec<String> = (0..ncols)
            .map(|ci| {
                let val = t.rows[ri].get(ci).cloned().unwrap_or(Value::Nil);
                let raw = table_cell(&val);
                let padded = pad(&raw, widths[ci], is_numeric[ci]);
                colorize_cell(&val, &padded)
            })
            .collect();
        println!(
            "{DIM}│{RESET} {} {DIM}│{RESET}",
            row_cells.join(&format!(" {DIM}│{RESET} "))
        );
    }

    // Bottom border
    println!("{DIM}{bot_line}{RESET}");

    // Truncation notice
    if t.rows.len() > MAX_TABLE_ROWS {
        println!(
            "{DIM}  … {} more rows{RESET}",
            t.rows.len() - MAX_TABLE_ROWS
        );
    }
}

/// Colorize a single table cell based on value type.
fn colorize_cell(val: &Value, text: &str) -> String {
    match val {
        Value::Nil => format!("{DIM}{text}{RESET}"),
        Value::Bool(_) => format!("{YELLOW}{text}{RESET}"),
        Value::Int(_) | Value::Float(_) => format!("{CYAN}{text}{RESET}"),
        Value::Str(_) => format!("{GREEN}{text}{RESET}"),
        Value::DNA(_) | Value::RNA(_) => format!("{BOLD}{CYAN}{text}{RESET}"),
        Value::Protein(_) => format!("{BOLD}{YELLOW}{text}{RESET}"),
        _ => text.to_string(),
    }
}

/// Colorize individual DNA/RNA bases: A=green, T/U=red, G=yellow, C=blue, N=dim.
fn colorize_bases(seq: &str, is_rna: bool) -> String {
    const A_COLOR: Sgr = Sgr("\x1b[32m"); // green
    const T_COLOR: Sgr = Sgr("\x1b[31m"); // red
    const G_COLOR: Sgr = Sgr("\x1b[33m"); // yellow
    const C_COLOR: Sgr = Sgr("\x1b[34m"); // blue
                                          // Truncate long sequences for display
    let max_display = 80;
    let truncated = seq.len() > max_display;
    let display_seq = if truncated { &seq[..max_display] } else { seq };

    let mut out = String::with_capacity(display_seq.len() * 10);
    for ch in display_seq.chars() {
        match ch.to_ascii_uppercase() {
            'A' => {
                out.push_str(A_COLOR.as_str());
                out.push(ch);
                out.push_str(RESET.as_str());
            }
            'T' if !is_rna => {
                out.push_str(T_COLOR.as_str());
                out.push(ch);
                out.push_str(RESET.as_str());
            }
            'U' if is_rna => {
                out.push_str(T_COLOR.as_str());
                out.push(ch);
                out.push_str(RESET.as_str());
            }
            'G' => {
                out.push_str(G_COLOR.as_str());
                out.push(ch);
                out.push_str(RESET.as_str());
            }
            'C' => {
                out.push_str(C_COLOR.as_str());
                out.push(ch);
                out.push_str(RESET.as_str());
            }
            _ => {
                out.push_str(DIM.as_str());
                out.push(ch);
                out.push_str(RESET.as_str());
            }
        }
    }
    if truncated {
        out.push_str(&format!("{DIM}…({} more){RESET}", seq.len() - max_display));
    }
    out
}

/// Colorize protein residues by biochemical property:
/// Hydrophobic (AILMFWV) = yellow, Positive charge (RHK) = red,
/// Negative charge (DE) = blue, Polar (STNQYC) = green, Special (GP) = magenta
fn colorize_protein(seq: &str) -> String {
    const HYDROPHOBIC: Sgr = Sgr("\x1b[33m"); // yellow
    const POS_CHARGE: Sgr = Sgr("\x1b[31m"); // red
    const NEG_CHARGE: Sgr = Sgr("\x1b[34m"); // blue
    const POLAR: Sgr = Sgr("\x1b[32m"); // green
    const SPECIAL: Sgr = Sgr("\x1b[35m"); // magenta

    let max_display = 80;
    let truncated = seq.len() > max_display;
    let display_seq = if truncated { &seq[..max_display] } else { seq };

    let mut out = String::with_capacity(display_seq.len() * 10);
    for ch in display_seq.chars() {
        let color = match ch.to_ascii_uppercase() {
            'A' | 'I' | 'L' | 'M' | 'F' | 'W' | 'V' => HYDROPHOBIC,
            'R' | 'H' | 'K' => POS_CHARGE,
            'D' | 'E' => NEG_CHARGE,
            'S' | 'T' | 'N' | 'Q' | 'Y' | 'C' => POLAR,
            'G' | 'P' => SPECIAL,
            _ => DIM,
        };
        out.push_str(color.as_str());
        out.push(ch);
        out.push_str(RESET.as_str());
    }
    if truncated {
        out.push_str(&format!("{DIM}…({} more){RESET}", seq.len() - max_display));
    }
    out
}

/// Where this session reads and writes its history. Lines fed in on a pipe
/// are a script, not something the user typed, so they stay out of the file
/// that Up-arrow recalls.
fn history_path_for(stdin_is_terminal: bool) -> Option<String> {
    if stdin_is_terminal {
        dirs_history_path()
    } else {
        None
    }
}

fn dirs_history_path() -> Option<String> {
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let dir = format!("{home}/.biolang");
        let _ = std::fs::create_dir_all(&dir);
        Some(format!("{dir}/history"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_are_written_only_while_colour_is_on() {
        // The decision is process-wide; this test is the only one that turns
        // colour on, and it turns it off again before it ends.
        set_color_enabled(true);
        let coloured = format!("{RED}error{RESET} {}", colorize_bases("ACGT", false));
        set_color_enabled(false);
        let plain = format!("{RED}error{RESET} {}", colorize_bases("ACGT", false));
        assert!(coloured.contains('\x1b'), "{coloured:?}");
        assert_eq!(plain, "error ACGT");
        assert_eq!(colorize_protein("MKV"), "MKV");
        assert_eq!(colorize_cell(&Value::Int(3), "3"), "3");
    }
    use std::collections::HashSet;

    const TEST_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" role="img" aria-label="Dose &amp; response"><rect width="120" height="80" fill="white"/><circle cx="60" cy="40" r="20" fill="black"/></svg>"#;

    #[test]
    fn plot_modes_are_explicit_and_keep_raw_svg_opt_in() {
        assert_eq!(
            PlotDisplayMode::from_name("braille"),
            Some(PlotDisplayMode::Unicode)
        );
        assert_eq!(
            PlotDisplayMode::from_name("off"),
            Some(PlotDisplayMode::None)
        );
        assert_eq!(PlotDisplayMode::from_name("surprise"), None);

        // Every mode must survive the round trip through the atomic cache, or
        // `:plot` would silently reset the session to `auto`.
        for name in [
            "auto", "unicode", "ascii", "file", "open", "raw", "none", "image", "kitty", "iterm",
            "sixel", "blocks",
        ] {
            let mode = PlotDisplayMode::from_name(name).expect("known mode");
            assert_eq!(PlotDisplayMode::from_code(mode as u8), Some(mode));
        }

        let raw = render_cli_plot(TEST_SVG, PlotDisplayMode::Raw, true, true);
        assert_eq!(raw.stdout, TEST_SVG);
        assert!(raw.stderr.is_empty());
    }

    #[test]
    fn images_go_to_a_terminal_and_never_to_a_file_or_pipe() {
        let modes = [
            PlotDisplayMode::Auto,
            PlotDisplayMode::Image,
            PlotDisplayMode::Kitty,
            PlotDisplayMode::Iterm,
            PlotDisplayMode::Sixel,
            PlotDisplayMode::Blocks,
        ];
        for mode in modes {
            let piped = render_plot_for(TEST_SVG, mode, false, true, Some(TerminalImage::Kitty));
            assert_eq!(piped.stdout, TEST_SVG, "{mode:?}");
            assert!(piped.stderr.is_empty(), "{mode:?}");
        }
        let starts = |mode, protocol, code: &str| {
            let shown = render_plot_for(TEST_SVG, mode, true, true, protocol);
            assert!(shown.stdout.contains("Dose & response"));
            assert!(shown.stdout.contains(code), "{mode:?}");
            assert!(!shown.stdout.contains("<svg"));
        };
        starts(
            PlotDisplayMode::Auto,
            Some(TerminalImage::Iterm),
            "\x1b]1337;File=",
        );
        starts(
            PlotDisplayMode::Image,
            Some(TerminalImage::Kitty),
            "\x1b_Ga=T,f=100,",
        );
        starts(PlotDisplayMode::Sixel, None, "\x1bP0;1;0q");
        starts(PlotDisplayMode::Blocks, None, "\x1b[38;2;");
        // Not known to take images: the Braille preview, and for `image` why.
        let shown = render_plot_for(TEST_SVG, PlotDisplayMode::Auto, true, true, None);
        assert!(shown.stdout.contains('\u{28ff}') && shown.stderr.is_empty());
        let shown = render_plot_for(TEST_SVG, PlotDisplayMode::Image, true, true, None);
        assert!(shown.stdout.contains('\u{28ff}'));
        assert!(shown.stderr.contains("--plot kitty"));
    }

    #[test]
    fn only_terminals_known_to_take_images_are_detected() {
        let detect = |variables: &[(&str, &str)], windows| {
            detected_image_protocol(
                |name| {
                    variables
                        .iter()
                        .find(|(known, _)| *known == name)
                        .map(|(_, value)| value.to_string())
                },
                windows,
            )
        };
        let on = |variables: &[(&str, &str)]| detect(variables, false);
        assert_eq!(on(&[("TERM", "xterm-kitty")]), Some(TerminalImage::Kitty));
        assert_eq!(
            on(&[("TERM_PROGRAM", "ghostty")]),
            Some(TerminalImage::Kitty)
        );
        assert_eq!(
            on(&[("TERM_PROGRAM", "iTerm.app")]),
            Some(TerminalImage::Iterm)
        );
        assert_eq!(
            on(&[("TERM_PROGRAM", "WezTerm")]),
            Some(TerminalImage::Iterm)
        );
        assert_eq!(detect(&[("TERM_PROGRAM", "WezTerm")], true), None);
        assert_eq!(on(&[("TERM", "foot")]), Some(TerminalImage::Sixel));
        for other in [
            vec![],
            vec![("TERM", "xterm-256color")],
            vec![("TERM_PROGRAM", "vscode")],
            vec![("TERM_PROGRAM", "Apple_Terminal")],
            vec![("WT_SESSION", "1")],
            vec![("TERM", "dumb"), ("TERM_PROGRAM", "iTerm.app")],
            vec![("TERM", "xterm-kitty"), ("NO_COLOR", "1")],
            vec![("TERM", "tmux-256color"), ("KITTY_WINDOW_ID", "1")],
            vec![("TMUX", "/tmp/tmux"), ("TERM_PROGRAM", "iTerm.app")],
        ] {
            assert_eq!(on(&other), None, "{other:?}");
        }
    }

    #[test]
    fn redirected_automatic_output_still_delivers_the_original_svg() {
        // The guarantee that keeps `bl run figure.bl --print-result > out.svg`
        // working: `auto` prettifies a terminal and changes nothing else.
        let rendered = render_cli_plot(TEST_SVG, PlotDisplayMode::Auto, false, true);
        assert_eq!(rendered.stdout, TEST_SVG);
        assert!(rendered.stderr.is_empty());

        let (piped, diagnostics) =
            transform_cli_output(TEST_SVG, PlotDisplayMode::Auto, false, true);
        assert!(matches!(piped, Cow::Borrowed(_)), "redirected auto copies");
        assert_eq!(piped, TEST_SVG);
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn ascii_plot_preview_is_text_and_retains_the_accessible_label() {
        let rendered = render_cli_plot(TEST_SVG, PlotDisplayMode::Ascii, true, true);
        assert!(rendered.stdout.contains("Dose & response"));
        assert!(rendered.stdout.contains("save_plot"));
        assert!(!rendered.stdout.contains("<svg"));
        assert!(rendered.stdout.lines().count() > 3);
        assert!(rendered.stderr.is_empty());

        let redirected = render_cli_plot(TEST_SVG, PlotDisplayMode::Ascii, false, false);
        assert!(!redirected.stdout.contains('\x1b'));
    }

    #[test]
    fn labelled_print_output_replaces_embedded_svg_and_none_reports_on_stderr() {
        let labelled = format!("QC figure: {TEST_SVG}\ndone\n");
        let (output, diagnostics) =
            transform_cli_output(&labelled, PlotDisplayMode::Ascii, true, true);
        assert!(output.starts_with("QC figure:\n"));
        assert!(output.contains("Dose & response"));
        assert!(output.ends_with("done\n"));
        assert!(!output.contains("<svg"));
        assert!(diagnostics.is_empty());

        // Suppressed means nothing on stdout, but the REPL still says so, or a
        // plot expression looks like it did nothing at all.
        let (hidden, note) = transform_cli_output(TEST_SVG, PlotDisplayMode::None, true, true);
        assert!(hidden.is_empty());
        assert!(note.contains("Dose & response"));
        assert!(note.contains("suppressed"));
    }

    #[test]
    fn ordinary_printed_text_is_passed_through_without_copying() {
        for mode in [
            PlotDisplayMode::Auto,
            PlotDisplayMode::Unicode,
            PlotDisplayMode::Ascii,
            PlotDisplayMode::None,
        ] {
            let (output, diagnostics) = transform_cli_output("chr1\t100\t200\n", mode, true, true);
            assert!(
                matches!(output, Cow::Borrowed(_)),
                "{mode:?} copied ordinary output"
            );
            assert_eq!(output, "chr1\t100\t200\n");
            assert!(diagnostics.is_empty());
        }
    }

    #[test]
    fn the_plot_label_comes_from_the_root_element_not_an_inner_group() {
        let nested = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" aria-label="Survival by arm"><g aria-label="legend swatch"><rect width="4" height="4"/></g></svg>"#;
        assert_eq!(svg_plot_label(nested), "Survival by arm");

        // A `>` inside an attribute value must not be mistaken for the end of
        // the opening tag.
        let awkward = r#"<svg xmlns="http://www.w3.org/2000/svg" data-note="a > b" aria-label="Fold change"><rect width="4" height="4"/></svg>"#;
        assert_eq!(svg_plot_label(awkward), "Fold change");

        let untitled = r#"<svg xmlns="http://www.w3.org/2000/svg"><title>Read depth</title></svg>"#;
        assert_eq!(svg_plot_label(untitled), "Read depth");
    }

    #[test]
    fn a_failed_preview_falls_back_to_the_svg_rather_than_dropping_it() {
        // Nothing to rasterise, so the terminal renderer refuses. Losing the
        // figure over a preview failure would be worse than not previewing.
        let empty = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"></svg>"#;
        let rendered = render_cli_plot(empty, PlotDisplayMode::Ascii, true, true);
        assert_eq!(rendered.stdout, empty);
        assert!(rendered.stderr.contains("preview unavailable"));
    }

    #[test]
    fn console_requests_retain_state_and_report_user_environment() {
        let mut interpreter = Interpreter::new();
        let binding = evaluate_console_request(1, "let x = 42", &mut interpreter);
        assert_eq!(binding.status, "ok");
        assert!(binding.value.is_none());
        assert_eq!(binding.environment.variables.len(), 1);
        assert_eq!(binding.environment.variables[0].name, "x");
        assert_eq!(binding.environment.variables[0].preview, "42");

        let expression = evaluate_console_request(2, "x * 2", &mut interpreter);
        assert_eq!(expression.status, "ok");
        let value = expression.value.expect("expression value");
        assert_eq!(value.type_name, "Int");
        assert_eq!(value.text, "84");
    }

    #[test]
    fn console_requests_capture_output_and_structured_errors() {
        let mut interpreter = Interpreter::new();
        let output = evaluate_console_request(1, "println(\"ready\")", &mut interpreter);
        assert_eq!(output.status, "ok");
        assert_eq!(output.output, "ready\n");

        let failure = evaluate_console_request(2, "unknown_name + 1", &mut interpreter);
        assert_eq!(failure.status, "error");
        assert!(failure
            .error
            .as_deref()
            .is_some_and(|error| error.contains("unknown_name")));
    }

    #[test]
    fn common_completion_finds_the_unambiguous_prefix() {
        let mut h = BioHelper::new();
        h.words = ["cluster", "cluster_leiden", "clusters", "normalize"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        h.words.sort();

        // one match -> completes fully
        let (c, n) = h.common_completion("norm").expect("should match");
        assert_eq!((c.as_str(), n), ("alize", 1));

        // several matches sharing a longer prefix -> completes to the shared part
        let (c, n) = h.common_completion("clu").expect("should match");
        assert_eq!(c, "ster");
        assert_eq!(n, 3);

        // ambiguous with nothing further in common -> empty completion, count kept
        let (c, n) = h.common_completion("cluster").expect("should match");
        assert_eq!(c, "");
        assert_eq!(n, 3);

        assert!(h.common_completion("zzz").is_none());
    }

    #[test]
    fn repl_command_list_and_hints_stay_in_sync() {
        // Every hinted command must be completable, or Tab and ghost text disagree.
        for (cmd, _) in REPL_COMMAND_HINTS {
            assert!(
                REPL_COMMANDS.contains(cmd),
                "{cmd} is hinted but missing from REPL_COMMANDS"
            );
        }
        for cmd in [":workspace", ":restore"] {
            assert!(REPL_COMMANDS.contains(&cmd), "{cmd} not registered");
            assert!(
                REPL_COMMAND_HINTS.iter().any(|(c, _)| *c == cmd),
                "{cmd} has no hint"
            );
        }
    }

    #[test]
    fn catalog_and_examples_only_reference_registered_builtins() {
        let runtime: HashSet<_> = all_builtin_names().into_iter().collect();

        let missing_catalog: Vec<_> = BUILTIN_CATALOG
            .iter()
            .map(|(name, _, _)| *name)
            .filter(|name| !runtime.contains(name))
            .collect();
        assert!(
            missing_catalog.is_empty(),
            "REPL catalog references unregistered builtins: {missing_catalog:?}"
        );

        let missing_examples: Vec<_> = BUILTIN_EXAMPLES
            .iter()
            .map(|(name, _, _)| *name)
            .filter(|name| !runtime.contains(name))
            .collect();
        assert!(
            missing_examples.is_empty(),
            "REPL examples reference unregistered builtins: {missing_examples:?}"
        );

        let uncatalogued_examples: Vec<_> = BUILTIN_EXAMPLES
            .iter()
            .map(|(name, _, _)| *name)
            .filter(|name| {
                !BUILTIN_CATALOG
                    .iter()
                    .any(|(catalog_name, _, _)| catalog_name == name)
            })
            .collect();
        assert!(
            uncatalogued_examples.is_empty(),
            "REPL examples missing from the catalog: {uncatalogued_examples:?}"
        );
    }

    #[test]
    fn completion_includes_every_registered_builtin() {
        let helper = BioHelper::new();
        for name in all_builtin_names() {
            assert!(
                helper.words.iter().any(|word| word == name),
                "registered builtin '{name}' is missing from REPL completion"
            );
        }
    }

    #[test]
    fn reverse_complement_metadata_uses_runtime_name() {
        assert_eq!(
            fn_signature("reverse_complement"),
            Some("reverse_complement(seq) → DNA|RNA")
        );
        assert_eq!(fn_signature("rev_comp"), None);
        assert!(BUILTIN_EXAMPLES
            .iter()
            .any(|(name, example, _)| *name == "reverse_complement"
                && example.contains("reverse_complement()")));
    }

    #[test]
    fn structured_metadata_covers_every_registered_builtin() {
        let document = biolang_metadata();
        let runtime = all_builtin_names();
        assert_eq!(document.schema_version, 1);
        assert_eq!(document.builtins.len(), runtime.len());
        assert!(document
            .builtins
            .windows(2)
            .all(|pair| pair[0].name < pair[1].name));
        for name in runtime {
            assert!(
                document.builtins.iter().any(|builtin| builtin.name == name),
                "metadata is missing registered builtin '{name}'"
            );
        }
        let add_chr = document
            .builtins
            .iter()
            .find(|builtin| builtin.name == "add_chr")
            .expect("add_chr metadata");
        assert_eq!(add_chr.arity.minimum, 1);
        assert_eq!(add_chr.arity.maximum, Some(1));
        assert_eq!(add_chr.signature, "add_chr(name) → Str|Interval|Table");
        assert_eq!(add_chr.parameters, vec!["name".to_string()]);
        assert_eq!(add_chr.return_type.as_deref(), Some("Str|Interval|Table"));
    }

    #[test]
    fn an_options_record_is_one_parameter() {
        let (parameters, return_type) =
            signature_parts("read_csv(path, {sep, header, skip, comment, stream}?) → Table|Stream");
        assert_eq!(
            parameters,
            vec!["path", "{sep, header, skip, comment, stream}?"]
        );
        assert_eq!(return_type.as_deref(), Some("Table|Stream"));
        let (parameters, return_type) = signature_parts("f(x) → Record{a, b}");
        assert_eq!(parameters, vec!["x"]);
        assert_eq!(return_type.as_deref(), Some("Record{a, b}"));
    }

    /// Every builtin says what it does, names its parameters, agrees with the
    /// runtime about how many it takes, and says what it returns: this is the
    /// text IDE hover shows in every SDK.
    #[test]
    fn return_types_agree_with_signatures() {
        // The type given with an example is the builtin's, not the example's:
        // `read_structure(...) |> nrow()` had made it Int.
        let names = |text: &str| -> Vec<String> {
            let mut depth = 0;
            let flat: String = text
                .chars()
                .filter(|c| {
                    let inside = depth > 0;
                    match c {
                        '[' | '{' => depth += 1,
                        ']' | '}' => depth -= 1,
                        _ => {}
                    }
                    !inside && depth == 0
                })
                .collect();
            flat.split('|')
                .filter_map(|t| t.split_whitespace().next())
                .map(str::to_lowercase)
                .collect()
        };
        let wrong: Vec<String> = biolang_metadata()
            .builtins
            .iter()
            .filter_map(|b| {
                let given = b.return_type.as_deref()?;
                let (_, declared) = b.signature.rsplit_once('→')?;
                let declared_names = names(declared);
                (!names(given).iter().any(|t| declared_names.contains(t)))
                    .then(|| format!("{}: {given}, but {}", b.name, b.signature))
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn every_builtin_has_real_help() {
        let document = biolang_metadata();
        let mut problems = Vec::new();
        for builtin in &document.builtins {
            let name = &builtin.name;
            if is_placeholder(&builtin.summary) {
                problems.push(format!("{name}: placeholder summary"));
            }
            if builtin.category == "runtime" {
                problems.push(format!("{name}: no category"));
            }
            if builtin.return_type.is_none() {
                problems.push(format!("{name}: no return type"));
            }
            if builtin.parameters.iter().any(|p| {
                p.trim_end_matches(['?', '.'])
                    .strip_prefix("arg")
                    .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
            }) {
                problems.push(format!("{name}: {}", builtin.signature));
            }
            let optional = |p: &&String| p.contains('?') || p.contains('=');
            let required = builtin.parameters.iter().filter(|p| !optional(p)).count();
            let agrees = if builtin.parameters.iter().any(|p| p.ends_with("...")) {
                builtin.arity.maximum.is_none()
                    && (required.saturating_sub(1)..=required).contains(&builtin.arity.minimum)
            } else {
                required == builtin.arity.minimum
                    && Some(builtin.parameters.len()) == builtin.arity.maximum
            };
            if !agrees {
                problems.push(format!(
                    "{name}: {} vs arity {}..{:?}",
                    builtin.signature, builtin.arity.minimum, builtin.arity.maximum
                ));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// A name and a count of arguments is not help. These builtins say what
    /// each argument is, and the signature agrees with what the runtime takes.
    fn metadata_for(document: &BioLangMetadata, name: &str) -> BuiltinMetadata {
        document
            .builtins
            .iter()
            .find(|builtin| builtin.name == name)
            .unwrap_or_else(|| panic!("{name} is not registered"))
            .clone()
    }

    fn is_placeholder(summary: &str) -> bool {
        summary.starts_with("Registered BioLang builtin")
            || (summary.starts_with("BioLang ") && summary.ends_with(" builtin."))
    }

    #[test]
    fn an_alias_says_which_name_it_stands_for() {
        let document = biolang_metadata();
        for (alias, canonical) in bl_runtime::aliases::BUILTIN_ALIASES {
            let entry = metadata_for(&document, alias);
            let target = metadata_for(&document, canonical);
            assert_eq!(entry.alias_of.as_deref(), Some(*canonical), "{alias}");
            assert!(
                entry
                    .summary
                    .starts_with(&format!("Alias of `{canonical}`.")),
                "{alias}: {}",
                entry.summary
            );
            assert!(
                !is_placeholder(&target.summary),
                "{canonical}: {}",
                target.summary
            );
            // The alias's help carries the real description, not just a pointer.
            assert!(
                entry.summary.contains(&target.summary),
                "{alias}: {}",
                entry.summary
            );
            assert_eq!(entry.category, target.category, "{alias}");
            assert!(
                entry.signature.starts_with(&format!("{alias}(")),
                "{alias}: {}",
                entry.signature
            );
            assert!(
                !entry.signature.contains("arg1"),
                "{alias}: {}",
                entry.signature
            );
            assert_eq!(target.alias_of, None, "{canonical}");
        }
    }

    #[test]
    fn the_functions_a_first_script_uses_have_real_help() {
        // The Core 30 the docs teach first, and the names they replace. A
        // summary like "BioLang core builtin." tells a newcomer nothing.
        let document = biolang_metadata();
        for name in [
            "read_fastq",
            "read_fasta",
            "read_vcf",
            "read_bed",
            "read_csv",
            "read_tsv",
            "write_csv",
            "write_tsv",
            "len",
            "gc_content",
            "reverse_complement",
            "transcribe",
            "translate",
            "kmer_count",
            "find_motif",
            "mean_phred",
            "map",
            "filter",
            "reduce",
            "each",
            "sort_by",
            "head",
            "unique",
            "count",
            "table",
            "select",
            "mutate",
            "group_by",
            "summarize",
            "arrange",
            "join",
            "mean",
            "median",
            "stdev",
            "round",
            "println",
            "str",
            "type",
            "plot",
            "histogram",
            "scatter",
            "push",
            "pop",
            "sort",
            "reverse",
            "concat",
            "merge",
            "tap",
            "normal_qq_plot",
            "seq_len",
            "ncol",
            "nrow",
        ] {
            let entry = metadata_for(&document, name);
            assert!(!is_placeholder(&entry.summary), "{name}: {}", entry.summary);
            assert!(
                !entry.signature.contains("arg1"),
                "{name}: {}",
                entry.signature
            );
        }
    }

    #[test]
    fn statistics_builtins_have_real_signatures() {
        let document = biolang_metadata();
        for name in [
            "odds_ratio",
            "risk_ratio",
            "attributable_risk",
            "mantel_haenszel",
            "diagnostic_accuracy",
            "incidence_rate",
            "prevalence",
            "age_standardize",
            "survey_mean",
            "survey_prop",
            "table1",
            "read_sav",
            "read_dta",
            "read_pzfx",
            "pzfx_tables",
            "read_xpt",
            "xpt_members",
            "read_sas",
            "read_mzml",
            "mzml_chromatograms",
            "read_cram",
            "cram",
            "read_h5ad",
            "read_10x_h5",
            "set_dataset_label",
            "set_var_label",
            "set_value_labels",
            "set_missing",
            "set_measure",
            "apply_missing",
            "decode_labels",
            "codebook",
            "col_meta",
            "anova_two_way",
            "anova_rm",
            "dunn_test",
            "cohen_kappa",
            "icc",
            "bland_altman",
            "dt",
            "dchisq",
            "pchisq",
            "qchisq",
            "df",
            "pf",
            "qf",
            "dgamma",
            "pgamma",
            "qgamma",
            "dbeta",
            "pbeta",
            "qbeta",
            "dlnorm",
            "plnorm",
            "qlnorm",
            "dweibull",
            "pweibull",
            "qweibull",
            "qexp",
            "qunif",
            "dgeom",
            "pgeom",
            "dnbinom",
            "pnbinom",
            "dhyper",
            "phyper",
            "qbinom",
            "qpois",
            "mad",
            "iqr",
            "trimmed_mean",
            "winsorize",
            "geometric_mean",
            "harmonic_mean",
            "cv",
            "mcnemar_test",
            "bartlett_test",
            "levene_test",
            "friedman_test",
            "shapiro_wilk",
            "confusion_matrix",
            "mahalanobis",
            "hotelling_t2",
            "cmdscale",
            "skewness",
            "kurtosis",
            "aic",
            "bic",
            "kfold",
            "runif",
            "rexp",
            "rgamma",
            "rbeta",
            "rchisq",
            "rlnorm",
            "rweibull",
            "fit_distribution",
            "lda",
            "lda_predict",
            "select",
            "drop_cols",
            "rename",
            "ncol",
            "nrow",
            "colnames",
            "to_records",
            "from_table",
            "from_records",
            "arrange",
            "distinct",
            "fill_null",
            "drop_null",
            "group_by",
            "count_by",
            "value_counts",
            "filter_by",
            "multi_filter_by",
            "count_where",
            "describe",
            "glimpse",
            "group_stats",
            "col_values",
            "col_mean",
            "col_sum",
            "col_stdev",
            "col_min",
            "col_max",
            "col_width",
            "inner_join",
            "left_join",
            "right_join",
            "outer_join",
            "semi_join",
            "anti_join",
            "cross_join",
            "bio_join",
            "bind_cols",
            "explode",
            "unnest",
            "pivot_longer",
            "pivot_wider",
            "cross_tab",
            "row_number",
            "lag",
            "lead",
            "cumsum_col",
            "cummax",
            "cummin",
            "rolling_mean",
            "rolling_sum",
            "rank_col",
            "bed_intersect",
            "bed_subtract",
            "bed_merge",
            "bed_closest",
            "variant_summary",
            "classify_variants",
            "dnorm",
            "pnorm",
            "qnorm",
            "rnorm",
            "pt",
            "qt",
            "dbinom",
            "pbinom",
            "rbinom",
            "dpois",
            "ppois",
            "rpois",
            "dexp",
            "pexp",
            "dunif",
            "punif",
            "set_seed",
            "mode",
            "spearman",
            "kendall",
            "mutual_information",
            "ks_test",
            "glm",
            "lmer",
            "glmer",
            "cox_ph",
            "log_rank_test",
            "meta_analysis",
            "bootstrap",
            "power_analysis",
            "power_t_test",
            "power_prop_test",
            "power_anova",
            "power_survival",
            "power_cluster",
            "fit_dose_response",
            "effective_dose",
            "back_calculate",
            "predict_dose_response",
            "kmeans",
            "quantile_norm",
            "batch_correct",
            "normalize_counts",
            "tpm",
            "rpkm",
            "hardy_weinberg",
            "fst",
            "ld_decay",
            "choose",
            "factorial",
            "argmax",
            "argmin",
            "epi_week",
            "age_group",
            "epi_curve",
            "attack_rates",
            "read_excel",
            "excel_sheets",
            "write_excel",
        ] {
            let builtin = document
                .builtins
                .iter()
                .find(|builtin| builtin.name == name)
                .unwrap_or_else(|| panic!("{name} is not registered"));
            assert_eq!(builtin.metadata_quality, "curated", "{name}");
            assert!(
                !builtin.signature.contains("arg1"),
                "{name}: {}",
                builtin.signature
            );
            assert!(
                !builtin.summary.starts_with("Registered")
                    && !builtin.summary.ends_with(" builtin."),
                "{name}: {}",
                builtin.summary
            );
            let optional = |parameter: &&String| parameter.contains('?') || parameter.contains('=');
            let repeats = |parameter: &&String| parameter.ends_with("...");
            let required = builtin.parameters.iter().filter(|p| !optional(p)).count();
            if builtin.parameters.iter().any(|p| repeats(&p)) {
                // `cols...` stands for one or more, so it may or may not be
                // among the arguments the runtime insists on.
                assert!(
                    builtin.arity.maximum.is_none(),
                    "{name}: {}",
                    builtin.signature
                );
                assert!(
                    (required - 1..=required).contains(&builtin.arity.minimum),
                    "{name}: {}",
                    builtin.signature
                );
                continue;
            }
            assert_eq!(
                required, builtin.arity.minimum,
                "{name}: {}",
                builtin.signature
            );
            assert_eq!(
                Some(builtin.parameters.len()),
                builtin.arity.maximum,
                "{name}: {}",
                builtin.signature
            );
        }
    }

    // ── multi-line continuation ─────────────────────────────────────────────
    //
    // needs_continuation() decides whether the REPL should keep reading. It
    // counted brackets while skipping string literals but not comments, so a
    // line like `let a = 1  # wrap this in a { block` left the REPL waiting
    // forever - swallowing every later line, including `:quit`, as continuation.

    #[test]
    fn continuation_ignores_brackets_inside_comments() {
        assert!(!needs_continuation("let a = 1  # TODO: wrap in a { block"));
        assert!(!needs_continuation("let a = 1  # see fn(x"));
        assert!(!needs_continuation("let a = 1  # index [0"));
    }

    #[test]
    fn continuation_ignores_brackets_inside_strings() {
        assert!(!needs_continuation("let s = \"a } b\""));
        assert!(!needs_continuation("let s = \"unclosed ( paren\""));
    }

    #[test]
    fn continuation_still_tracks_real_brackets() {
        assert!(needs_continuation("fn f(n) {"));
        assert!(needs_continuation("let xs = ["));
        assert!(needs_continuation("let y = f("));
        assert!(!needs_continuation("fn f(n) { n * 2 }"));
        assert!(!needs_continuation("let a = 1"));
    }

    #[test]
    fn continuation_handles_code_and_comment_together() {
        // A real brace opened on a line whose comment also mentions one.
        assert!(needs_continuation("fn f(n) {  # opens a { here"));
        // Comment closes nothing: the brace count must stay balanced.
        assert!(!needs_continuation("fn f(n) { n }  # closes the } block"));
    }

    #[test]
    fn continuation_resets_comment_state_each_line() {
        // The comment on the first line must not swallow the second.
        assert!(needs_continuation(
            "let a = 1  # note {
fn g() {"
        ));
        assert!(!needs_continuation(
            "let a = 1  # note {
let b = 2"
        ));
    }

    #[test]
    fn named_export_writes_the_selected_variable() {
        let mut repl = Repl::new();
        repl.interpreter.env_mut().define(
            "selected".into(),
            Value::List(vec![Value::Int(2), Value::Int(3)].into()),
        );
        let destination = std::env::temp_dir().join(format!(
            "biolang-repl-export-{}-{}.json",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        repl.export_named_value("selected", destination.to_str().unwrap());
        assert_eq!(std::fs::read_to_string(&destination).unwrap(), "[2,3]");
        std::fs::remove_file(destination).unwrap();
    }

    #[test]
    fn first_ctrl_c_says_how_to_quit_and_a_second_one_quits() {
        let mut guard = QuitGuard::default();
        assert_eq!(guard.interrupt(), InterruptAction::Hint);
        assert_eq!(guard.interrupt(), InterruptAction::Quit);
    }

    #[test]
    fn a_line_typed_between_two_ctrl_c_presses_starts_the_count_again() {
        let mut guard = QuitGuard::default();
        assert_eq!(guard.interrupt(), InterruptAction::Hint);
        guard.reset();
        assert_eq!(guard.interrupt(), InterruptAction::Hint);
    }

    #[test]
    fn quit_exit_and_help_work_without_the_colon() {
        let interpreter = Interpreter::new();
        let builtin_exit = interpreter.env().get("exit", None).ok();
        let builtin_help = interpreter.env().get("help", None).ok();
        assert!(builtin_exit.is_some() && builtin_help.is_some());

        assert_eq!(bare_command("quit", None), Some(BareCommand::Quit));
        assert_eq!(bare_command("  quit  ", None), Some(BareCommand::Quit));
        assert_eq!(bare_command("quit()", None), Some(BareCommand::Quit));
        assert_eq!(bare_command("exit", builtin_exit), Some(BareCommand::Quit));
        assert_eq!(
            bare_command("exit()", builtin_exit),
            Some(BareCommand::Quit)
        );
        assert_eq!(bare_command("help", builtin_help), Some(BareCommand::Help));

        // An exit status is the program's business, and so is anything longer.
        assert_eq!(bare_command("exit(2)", builtin_exit), None);
        assert_eq!(bare_command("quit + 1", None), None);
        assert_eq!(bare_command("helper", None), None);
    }

    #[test]
    fn a_variable_named_quit_is_still_a_variable() {
        let mine = Value::Int(3);
        assert_eq!(bare_command("quit", Some(&mine)), None);
        assert_eq!(bare_command("help", Some(&mine)), None);
    }

    #[test]
    fn ctrl_c_on_a_continuation_line_abandons_the_statement() {
        let mut lines = vec![Err(ReadlineError::Interrupted)].into_iter();
        let gathered = gather_continuation("let x = [1,".to_string(), &mut |_| {
            lines.next().expect("one read")
        });
        assert_eq!(gathered, Gathered::Cancelled);
    }

    #[test]
    fn ctrl_c_while_a_pipe_chain_waits_for_its_next_stage_abandons_it() {
        let mut lines = vec![
            Ok("  |> map(|v| v * 2)".to_string()),
            Err(ReadlineError::Interrupted),
        ]
        .into_iter();
        let gathered = gather_continuation("[1, 2] |>".to_string(), &mut |_| {
            lines.next().expect("two reads")
        });
        assert_eq!(gathered, Gathered::Cancelled);
    }

    #[test]
    fn continuation_lines_join_until_the_statement_is_complete() {
        let mut lines = vec![Ok("2]".to_string())].into_iter();
        let gathered = gather_continuation("let x = [1,".to_string(), &mut |_| {
            lines.next().expect("one read")
        });
        assert_eq!(
            gathered,
            Gathered::Complete {
                input: "let x = [1,\n2]".to_string(),
                pending: None
            }
        );
    }

    #[test]
    fn end_of_input_on_a_continuation_line_runs_what_was_typed() {
        // A script piped in on stdin ends this way; its last statement still runs.
        let mut lines = vec![Err(ReadlineError::Eof)].into_iter();
        let gathered = gather_continuation("let x = [1,".to_string(), &mut |_| {
            lines.next().expect("one read")
        });
        assert_eq!(
            gathered,
            Gathered::Complete {
                input: "let x = [1,".to_string(),
                pending: None
            }
        );
    }

    #[test]
    fn a_line_that_is_not_a_pipe_stage_is_kept_for_the_next_prompt() {
        let mut lines = vec![Ok("  |> sum()".to_string()), Ok("let y = 2".to_string())].into_iter();
        let gathered = gather_continuation("[1, 2] |>".to_string(), &mut |_| {
            lines.next().expect("two reads")
        });
        assert_eq!(
            gathered,
            Gathered::Complete {
                input: "[1, 2] |>\n  |> sum()".to_string(),
                pending: Some("let y = 2".to_string())
            }
        );
    }

    #[test]
    fn ctrl_c_during_a_run_asks_it_to_stop_and_a_second_one_gives_up_waiting() {
        let flag = AtomicBool::new(false);
        assert!(!request_stop(&flag), "the first press only asks");
        assert!(flag.load(Ordering::Relaxed));
        assert!(request_stop(&flag), "the second press ends the process");
    }

    fn rewritten(input: &str, bound: &[&str]) -> String {
        detect_and_rewrite(input.to_string(), &|name| bound.contains(&name))
    }

    #[test]
    fn a_number_typed_alone_is_a_number_and_not_a_database_lookup() {
        // Every four-digit number has the shape of a PDB id, and so does 1e10.
        for number in ["2024", "1000", "1e10", "3.14", "0042"] {
            assert_eq!(rewritten(number, &[]), number);
        }
    }

    #[test]
    fn a_name_the_session_has_defined_is_never_sent_to_a_database() {
        for name in [
            "gene_list",
            "MY_VAR",
            "P53_HUMAN",
            "P12345",
            "ACGTACGTACGTACGT",
        ] {
            assert_eq!(rewritten(name, &[name]), name);
        }
    }

    #[test]
    fn an_ordinary_identifier_is_not_mistaken_for_a_uniprot_name() {
        // UniProt entry names and accessions are upper case.
        for name in ["gene_list", "my_var", "read_count_2", "a1bcd2", "_"] {
            assert_eq!(rewritten(name, &[]), name);
        }
    }

    #[test]
    fn real_identifiers_typed_alone_are_still_looked_up() {
        assert_eq!(rewritten("6LU7", &[]), "pdb_entry(\"6LU7\")");
        assert_eq!(rewritten("6lu7", &[]), "pdb_entry(\"6LU7\")");
        assert_eq!(rewritten("P53_HUMAN", &[]), "uniprot_entry(\"P53_HUMAN\")");
        assert_eq!(rewritten("P04637", &[]), "uniprot_entry(\"P04637\")");
        assert_eq!(rewritten("ATCGATCGATCG", &[]), "dna\"ATCGATCGATCG\"");
    }

    #[test]
    fn a_leading_pipe_needs_something_to_pipe_from() {
        assert_eq!(pipe_source(true, None), Some("_".to_string()));
        assert_eq!(pipe_source(true, Some("x")), Some("_".to_string()));
        assert_eq!(pipe_source(false, Some("x")), Some("x".to_string()));
        assert_eq!(pipe_source(false, None), None);
    }

    #[test]
    fn save_knows_whether_there_is_a_result_to_save() {
        let mut repl = Repl::new();
        assert!(!repl.has_last_result());
        repl.eval_and_print("1 + 1");
        assert!(repl.has_last_result());
    }

    #[test]
    fn a_session_fed_from_a_pipe_leaves_the_history_file_alone() {
        assert_eq!(history_path_for(false), None);
    }
}
