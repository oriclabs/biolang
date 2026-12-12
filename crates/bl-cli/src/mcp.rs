//! Local Model Context Protocol (MCP) JSON-RPC 2.0 stdio server (`bl mcp`).
//!
//! Exposes BioLang's deterministic interpreter, statistical/epidemiology builtins,
//! and SPSS/Stata-style table variable dictionaries (`codebook`, `inspect_table`)
//! to MCP-compatible AI assistants without leaking script prints to `stdout`.

use bl_core::value::{Table, Value};
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;
use serde_json::{json, Value as JsonValue};
use std::collections::HashSet;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Persistent BioLang MCP session state.
pub struct McpServer {
    interpreter: Interpreter,
    builtin_names: HashSet<String>,
    captured_out: Arc<Mutex<String>>,
    captured_warn: Arc<Mutex<String>>,
    /// PNG images (base64) produced by the current tool call.
    images: Vec<String>,
}

impl McpServer {
    pub fn new() -> Self {
        let interpreter = Interpreter::new();
        let builtin_names: HashSet<String> = interpreter
            .env()
            .list_global_vars()
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect();
        let captured_out = Arc::new(Mutex::new(String::new()));
        let captured_warn = Arc::new(Mutex::new(String::new()));
        Self {
            interpreter,
            builtin_names,
            captured_out,
            captured_warn,
            images: Vec::new(),
        }
    }

    fn install_sinks(&self) {
        let out_buf = self.captured_out.clone();
        bl_runtime::builtins::set_output_sink(Some(Arc::new(move |text: &str| {
            if let Ok(mut guard) = out_buf.lock() {
                guard.push_str(text);
            }
        })));
        let warn_buf = self.captured_warn.clone();
        bl_core::warnings::set_sink(Some(Arc::new(move |msg: &str| {
            if let Ok(mut guard) = warn_buf.lock() {
                if !guard.is_empty() {
                    guard.push('\n');
                }
                guard.push_str(msg);
            }
        })));
    }

    fn take_captured(&self) -> (String, String) {
        let out = self
            .captured_out
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        let warn = self
            .captured_warn
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        (out, warn)
    }

    fn reset(&mut self) {
        self.interpreter = Interpreter::new();
        self.builtin_names = self
            .interpreter
            .env()
            .list_global_vars()
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect();
        let _ = self.take_captured();
    }

    /// Handle one JSON-RPC 2.0 request line. Returns `None` for notifications.
    pub fn handle_message(&mut self, msg: &JsonValue) -> Option<JsonValue> {
        let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let id = msg.get("id").cloned();

        // JSON-RPC notifications carry no `id` and expect no response.
        if id.is_none() || method.starts_with("notifications/") {
            return None;
        }
        let id = id.unwrap();
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "initialize" => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "biolang-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })),
            "ping" => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {}
            })),
            "tools/list" => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": tool_definitions()
                }
            })),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                self.images.clear();
                let (payload, is_error) = self.call_tool(name, &arguments);
                let mut content = vec![json!({ "type": "text", "text": payload })];
                for data in self.images.drain(..) {
                    content.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
                }
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": content,
                        "isError": is_error
                    }
                }))
            }
            _ => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("Method not found: {method}")
                }
            })),
        }
    }

    fn call_tool(&mut self, name: &str, args: &JsonValue) -> (String, bool) {
        match name {
            "eval" => {
                let Some(code) = args.get("code").and_then(|v| v.as_str()) else {
                    return ("Missing required string parameter 'code'".into(), true);
                };
                self.eval_code(code)
            }
            "run_file" => {
                let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
                    return ("Missing required string parameter 'path'".into(), true);
                };
                // Reading the script is a file read like read_text(), and is
                // held to the same policy.
                if let Err(e) = bl_runtime::policy::check("read_text", &[Value::Str(path.into())]) {
                    return (e.to_string(), true);
                }
                match std::fs::read_to_string(path) {
                    Ok(src) => {
                        // Imports and relative paths in the script resolve
                        // beside it, as `bl run` resolves them.
                        let file = std::fs::canonicalize(path)
                            .unwrap_or_else(|_| std::path::PathBuf::from(path));
                        let before = self.interpreter.current_file().cloned();
                        self.interpreter.set_current_file(Some(file));
                        let result = self.eval_code(&src);
                        self.interpreter.set_current_file(before);
                        result
                    }
                    Err(e) => (format!("Cannot read '{path}': {e}"), true),
                }
            }
            "codebook" => {
                let Some(var) = args.get("var").and_then(|v| v.as_str()) else {
                    return ("Missing required string parameter 'var'".into(), true);
                };
                self.tool_codebook(var)
            }
            "inspect_table" => {
                let Some(var) = args.get("var").and_then(|v| v.as_str()) else {
                    return ("Missing required string parameter 'var'".into(), true);
                };
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).min(200))
                    .unwrap_or(20);
                self.tool_inspect_table(var, limit)
            }
            "list_variables" => self.tool_list_variables(),
            "builtin_help" => {
                let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
                    return ("Missing required string parameter 'name'".into(), true);
                };
                tool_builtin_help(name)
            }
            "list_builtins" => {
                let filter = args.get("filter").and_then(|v| v.as_str()).unwrap_or("");
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .map(|n| (n as usize).min(500))
                    .unwrap_or(100);
                self.tool_list_builtins(filter, limit)
            }
            "reset_session" => {
                self.reset();
                (json!({ "status": "reset" }).to_string(), false)
            }
            other => (format!("Unknown tool '{other}'"), true),
        }
    }

    fn eval_code(&mut self, code: &str) -> (String, bool) {
        let tokens = match Lexer::new(code).tokenize() {
            Ok(t) => t,
            Err(e) => return (format!("Lexer error: {e}"), true),
        };
        let parsed = match Parser::new(tokens).parse() {
            Ok(p) => p,
            Err(e) => return (format!("Parse error: {e}"), true),
        };
        if parsed.has_errors() {
            let msgs: Vec<String> = parsed.errors.iter().map(|e| e.to_string()).collect();
            return (format!("Parse error:\n{}", msgs.join("\n")), true);
        }

        let program = parsed.program;
        self.run_guarded(|interpreter| interpreter.run(&program))
    }

    /// Runs `body` with script output captured, and reports its value or
    /// error. A panic inside the interpreter is reported as an error instead
    /// of ending the server, and the session is started afresh, since a run
    /// cut off part-way can leave its scopes unbalanced. The output sinks are
    /// removed however the run ends.
    fn run_guarded(
        &mut self,
        body: impl FnOnce(&mut Interpreter) -> bl_core::error::Result<Value>,
    ) -> (String, bool) {
        struct Sinks;
        impl Drop for Sinks {
            fn drop(&mut self) {
                bl_runtime::builtins::set_output_sink(None);
                bl_core::warnings::set_sink(None);
            }
        }

        let _ = self.take_captured();
        self.install_sinks();
        let outcome = {
            let _sinks = Sinks;
            let interpreter = &mut self.interpreter;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(interpreter)))
        };
        let (stdout, warnings) = self.take_captured();

        let (out, failed) = match outcome {
            Ok(Ok(Value::Str(svg))) if svg.trim_start().starts_with("<svg") => {
                // A figure goes back as a picture the assistant can look at;
                // the markup itself would only fill its context.
                let shown = match bl_runtime::plot::svg_to_png(&svg, 1.0) {
                    Ok(png) => {
                        use base64::Engine;
                        self.images
                            .push(base64::engine::general_purpose::STANDARD.encode(png));
                        "a plot, attached as a PNG image"
                    }
                    Err(_) => "a plot (SVG) that could not be rendered as an image here",
                };
                (
                    json!({
                        "type": "Plot",
                        "display": shown,
                        "svg_characters": svg.chars().count(),
                        "stdout": stdout,
                        "warnings": warnings,
                    }),
                    false,
                )
            }
            Ok(Ok(val)) => (
                json!({
                    "type": val.type_of().to_string(),
                    "value": value_to_json(&val, 50),
                    "display": shorten(&format!("{val}"), DISPLAY_LIMIT),
                    "stdout": stdout,
                    "warnings": warnings,
                }),
                false,
            ),
            Ok(Err(e)) => (
                json!({ "error": e.to_string(), "stdout": stdout, "warnings": warnings }),
                true,
            ),
            Err(panic) => {
                let what = panic
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown cause".into());
                self.reset();
                (
                    json!({
                        "error": format!("internal error in BioLang: {what}. The session was reset; variables defined earlier are gone."),
                        "session_reset": true,
                        "stdout": stdout,
                        "warnings": warnings,
                    }),
                    true,
                )
            }
        };
        (
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()),
            failed,
        )
    }

    fn lookup_table(&self, var: &str) -> Result<Table, String> {
        let Ok(val) = self.interpreter.env().get(var, None) else {
            return Err(format!(
                "Variable '{var}' is not defined in the current session"
            ));
        };
        match val {
            Value::Table(t) => Ok(t.clone()),
            other => Err(format!(
                "Variable '{var}' has type {}, expected Table",
                other.type_of()
            )),
        }
    }

    fn tool_codebook(&self, var: &str) -> (String, bool) {
        let table = match self.lookup_table(var) {
            Ok(t) => t,
            Err(e) => return (e, true),
        };
        let dtypes = table.column_types();
        let mut columns = Vec::with_capacity(table.columns.len());
        for (ci, name) in table.columns.iter().enumerate() {
            let cm = table.col_meta(name);
            let mut n_valid = 0usize;
            let mut n_missing = 0usize;
            for row in table.rows.iter() {
                match row.get(ci) {
                    Some(v) if !table.is_missing(ci, v) => n_valid += 1,
                    _ => n_missing += 1,
                }
            }
            let value_labels: serde_json::Map<String, JsonValue> = cm
                .map(|m| {
                    m.value_labels
                        .iter()
                        .map(|(k, v)| (k.clone(), JsonValue::String(v.clone())))
                        .collect()
                })
                .unwrap_or_default();
            let missing_codes: Vec<String> = cm
                .map(|m| m.missing_values.iter().map(|s| s.display_short()).collect())
                .unwrap_or_default();
            columns.push(json!({
                "column": name,
                "dtype": dtypes[ci],
                "measure": cm.and_then(|m| m.measure.map(|lv| lv.as_str())),
                "label": cm.and_then(|m| m.label.clone()),
                "n_valid": n_valid,
                "n_missing": n_missing,
                "missing_codes": missing_codes,
                "value_labels": value_labels,
            }));
        }
        let doc = json!({
            "variable": var,
            "dataset_label": table.meta.as_ref().and_then(|m| m.dataset_label.clone()),
            "nrow": table.num_rows(),
            "ncol": table.num_cols(),
            "columns": columns,
        });
        (
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string()),
            false,
        )
    }

    fn tool_inspect_table(&self, var: &str, limit: usize) -> (String, bool) {
        let table = match self.lookup_table(var) {
            Ok(t) => t,
            Err(e) => return (e, true),
        };
        let doc = table_to_json(&table, limit);
        (
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string()),
            false,
        )
    }

    fn tool_list_variables(&self) -> (String, bool) {
        let mut vars: Vec<JsonValue> = self
            .interpreter
            .env()
            .list_global_vars()
            .into_iter()
            .filter(|(name, _)| !self.builtin_names.contains(*name))
            .map(|(name, val)| {
                let summary = match val {
                    Value::Table(t) => {
                        format!("Table({} rows x {} cols)", t.num_rows(), t.num_cols())
                    }
                    Value::List(items) => format!("List(len={})", items.len()),
                    Value::Record(m) | Value::Map(m) => format!("Record({} keys)", m.len()),
                    other => shorten(&format!("{other}"), 80),
                };
                json!({
                    "name": name,
                    "type": val.type_of().to_string(),
                    "summary": summary,
                })
            })
            .collect();
        vars.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        let doc = json!({ "variables": vars });
        (
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string()),
            false,
        )
    }

    fn tool_list_builtins(&self, filter: &str, limit: usize) -> (String, bool) {
        // Every word of the filter must appear in the name, signature,
        // category or summary, so "epidemic curve" finds epi_curve.
        let words: Vec<String> = filter
            .split_whitespace()
            .map(|w| w.to_lowercase())
            .collect();
        let matches: Vec<&bl_repl::BuiltinMetadata> = builtin_catalog()
            .iter()
            .filter(|b| {
                let haystack = format!("{} {} {} {}", b.name, b.signature, b.category, b.summary)
                    .to_lowercase();
                words.iter().all(|w| haystack.contains(w.as_str()))
            })
            .collect();
        let total = matches.len();
        let builtins: Vec<JsonValue> = matches
            .into_iter()
            .take(limit)
            .map(|b| json!({ "name": b.name, "signature": b.signature, "summary": b.summary }))
            .collect();
        let doc = json!({
            "total_matches": total,
            "returned": builtins.len(),
            "builtins": builtins,
        });
        (
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string()),
            false,
        )
    }
}

/// Every builtin's signature and summary, from the same catalogue as
/// `bl metadata` and the editor help.
fn builtin_catalog() -> &'static [bl_repl::BuiltinMetadata] {
    static CATALOG: std::sync::OnceLock<Vec<bl_repl::BuiltinMetadata>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut builtins = bl_repl::biolang_metadata().builtins;
        builtins.sort_by(|a, b| a.name.cmp(&b.name));
        builtins
    })
}

/// One builtin's signature, parameters, summary and example; for a name that
/// is not a builtin, the nearest names instead.
fn tool_builtin_help(name: &str) -> (String, bool) {
    let catalog = builtin_catalog();
    if let Some(b) = catalog.iter().find(|b| b.name == name) {
        let doc = json!({
            "name": b.name,
            "signature": b.signature,
            "category": b.category,
            "summary": b.summary,
            "parameters": b.parameters,
            "returns": b.return_type,
            "example": b.example,
        });
        return (
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string()),
            false,
        );
    }
    let lower = name.to_lowercase();
    let mut suggestions: Vec<String> = bl_runtime::builtins::suggest_builtin(name)
        .into_iter()
        .collect();
    for b in catalog {
        if suggestions.len() >= 6 {
            break;
        }
        if !lower.is_empty() && b.name.contains(lower.as_str()) && !suggestions.contains(&b.name) {
            suggestions.push(b.name.clone());
        }
    }
    let message = if suggestions.is_empty() {
        format!("'{name}' is not a BioLang builtin. Search with list_builtins, e.g. {{\"filter\": \"odds ratio\"}}.")
    } else {
        format!(
            "'{name}' is not a BioLang builtin. Did you mean: {}?",
            suggestions.join(", ")
        )
    };
    (message, true)
}

/// The most characters of a value's printed form returned as `display`;
/// `value` carries the structure.
const DISPLAY_LIMIT: usize = 4000;

/// At most `limit` characters of `s`, cut on a character boundary and
/// marked with `...` when shortened.
fn shorten(s: &str, limit: usize) -> String {
    match s.char_indices().nth(limit) {
        Some((end, _)) => format!("{}...", &s[..end]),
        None => s.to_string(),
    }
}

fn value_to_json(val: &Value, row_limit: usize) -> JsonValue {
    match val {
        Value::Nil => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Int(i) => json!(*i),
        Value::Float(f) => {
            if f.is_finite() {
                json!(*f)
            } else {
                JsonValue::String(format!("{f}"))
            }
        }
        Value::Str(s) => JsonValue::String(s.clone()),
        Value::List(items) if items.len() > row_limit => json!({
            "items": items
                .iter()
                .take(row_limit)
                .map(|v| value_to_json(v, row_limit))
                .collect::<Vec<_>>(),
            "length": items.len(),
            "truncated": true,
        }),
        Value::List(items) => {
            JsonValue::Array(items.iter().map(|v| value_to_json(v, row_limit)).collect())
        }
        Value::Record(m) | Value::Map(m) => {
            let mut obj = serde_json::Map::new();
            for (k, v) in m.iter() {
                obj.insert(k.clone(), value_to_json(v, row_limit));
            }
            JsonValue::Object(obj)
        }
        Value::Table(t) => table_to_json(t, row_limit),
        Value::Matrix(m) => {
            let rows: Vec<_> = (0..m.nrow.min(row_limit)).map(|row| m.row(row)).collect();
            json!({
                "nrow": m.nrow,
                "ncol": m.ncol,
                "row_names": m.row_names,
                "col_names": m.col_names,
                "rows": rows,
                "truncated": m.nrow > row_limit,
            })
        }
        other => JsonValue::String(format!("{other}")),
    }
}

fn table_to_json(t: &Table, limit: usize) -> JsonValue {
    let dtypes = t.column_types();
    let rows: Vec<JsonValue> = t
        .rows
        .iter()
        .take(limit)
        .map(|row| {
            let mut obj = serde_json::Map::new();
            for (ci, col) in t.columns.iter().enumerate() {
                let cell = row.get(ci).unwrap_or(&Value::Nil);
                obj.insert(col.clone(), value_to_json(cell, 20));
            }
            JsonValue::Object(obj)
        })
        .collect();
    json!({
        "dataset_label": t.meta.as_ref().and_then(|m| m.dataset_label.clone()),
        "nrow": t.num_rows(),
        "ncol": t.num_cols(),
        "columns": t.columns,
        "dtypes": dtypes,
        "rows": rows,
        "truncated": t.num_rows() > limit,
    })
}

fn tool_definitions() -> JsonValue {
    json!([
        {
            "name": "eval",
            "description": "Evaluate BioLang code in a persistent deterministic session and return exact structured results, stdout, and warnings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "BioLang source code to evaluate." }
                },
                "required": ["code"]
            }
        },
        {
            "name": "run_file",
            "description": "Execute a local .bl BioLang script file inside the persistent session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to the .bl script file." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "codebook",
            "description": "Return the SPSS/Stata-style variable dictionary (variable labels, value labels, declared missing codes, measurement levels, valid/missing counts) for a Table variable in the current session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "var": { "type": "string", "description": "Name of a Table variable in the session." }
                },
                "required": ["var"]
            }
        },
        {
            "name": "inspect_table",
            "description": "Inspect a Table variable's schema, dimensions, and sample rows as JSON.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "var": { "type": "string", "description": "Name of a Table variable in the session." },
                    "limit": { "type": "integer", "description": "Maximum number of rows to return (default 20, max 200)." }
                },
                "required": ["var"]
            }
        },
        {
            "name": "list_variables",
            "description": "List all user-defined variables in the current BioLang session with their types and summaries.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "list_builtins",
            "description": "Search BioLang's built-in functions by what they do. Every word of the filter must appear in a function's name, signature, category or summary. Returns each match's signature and one-line summary.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "filter": { "type": "string", "description": "Words to search for, e.g. 'odds ratio', 'epidemic curve', 'read excel'." },
                    "limit": { "type": "integer", "description": "Maximum number of functions to return (default 100, max 500)." }
                }
            }
        },
        {
            "name": "builtin_help",
            "description": "The exact signature, parameters, summary and example of one BioLang builtin. Look a function up here before calling it rather than guessing its arguments; a name that is not a builtin returns the nearest names.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The builtin's name, e.g. 'glm' or 'epi_curve'." }
                },
                "required": ["name"]
            }
        },
        {
            "name": "reset_session",
            "description": "Clear all user variables and restart the BioLang interpreter session.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }
    ])
}

/// Take standard output for the JSON-RPC replies alone.
///
/// The process's standard output is pointed at standard error, and the
/// original is returned as the only handle to it. Anything else that writes
/// to standard output afterwards, a `print!` that bypasses the output sink or
/// a program started with inherited output (`container_run`), then lands on
/// standard error instead of corrupting the reply stream.
#[cfg(unix)]
fn claim_stdout() -> io::Result<Box<dyn Write>> {
    use std::os::fd::FromRawFd;
    // SAFETY: dup and dup2 on the standard descriptors; the duplicate is
    // owned by the returned File and by nothing else.
    unsafe {
        let replies = libc::dup(1);
        if replies < 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::dup2(2, 1) < 0 {
            let error = io::Error::last_os_error();
            libc::close(replies);
            return Err(error);
        }
        Ok(Box::new(std::fs::File::from_raw_fd(replies)))
    }
}

#[cfg(windows)]
fn claim_stdout() -> io::Result<Box<dyn Write>> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    // SAFETY: the standard handles are read and replaced; the original
    // output handle is then owned by the returned File alone. Rust's own
    // stdout and child processes look the handle up again each time, so
    // both follow the replacement.
    unsafe {
        let replies = GetStdHandle(STD_OUTPUT_HANDLE);
        let errors = GetStdHandle(STD_ERROR_HANDLE);
        if replies.is_null() || replies == INVALID_HANDLE_VALUE {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no standard output",
            ));
        }
        if errors.is_null() || errors == INVALID_HANDLE_VALUE {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no standard error"));
        }
        if SetStdHandle(STD_OUTPUT_HANDLE, errors) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Box::new(std::fs::File::from_raw_handle(replies as _)))
    }
}

#[cfg(not(any(unix, windows)))]
fn claim_stdout() -> io::Result<Box<dyn Write>> {
    Ok(Box::new(io::stdout()))
}

/// Run the stdio JSON-RPC 2.0 MCP server loop until `stdin` closes.
pub fn run_stdio() -> io::Result<()> {
    let mut out = match claim_stdout() {
        Ok(replies) => replies,
        Err(error) => {
            eprintln!("bl mcp: replies share standard output with scripts ({error})");
            Box::new(io::stdout())
        }
    };
    let mut server = McpServer::new();
    let stdin = io::stdin();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<JsonValue>(trimmed) {
            Ok(msg) => server.handle_message(&msg),
            Err(e) => Some(json!({
                "jsonrpc": "2.0",
                "id": JsonValue::Null,
                "error": {
                    "code": -32700,
                    "message": format!("Parse error: {e}")
                }
            })),
        };
        if let Some(resp) = response {
            serde_json::to_writer(&mut out, &resp)
                .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_lists_tools_and_evaluates_epi_and_codebook() {
        let mut srv = McpServer::new();

        // 1. initialize
        let init = srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {}
            }))
            .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "biolang-mcp");
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);

        // 2. notification returns None
        assert!(srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }))
            .is_none());

        // 3. tools/list includes eval & codebook
        let list = srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list"
            }))
            .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "eval"));
        assert!(tools.iter().any(|t| t["name"] == "codebook"));

        // 4. eval exact odds_ratio calculation + captured print
        let eval = srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "eval",
                    "arguments": {
                        "code": "print(\"checking\")\nlet res = odds_ratio(30, 70, 10, 90)\nres"
                    }
                }
            }))
            .unwrap();
        assert_eq!(eval["result"]["isError"], false);
        let text = eval["result"]["content"][0]["text"].as_str().unwrap();
        let payload: JsonValue = serde_json::from_str(text).unwrap();
        assert!(payload["stdout"].as_str().unwrap().contains("checking"));
        let or_val = payload["value"]["odds_ratio"].as_f64().unwrap();
        assert!((or_val - (27.0 / 7.0)).abs() < 1e-9);

        // 5. build labelled table in session and fetch codebook via MCP tool
        let mk_tbl = srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "eval",
                    "arguments": {
                        "code": r#"
                            let cohort = from_records([
                                {sex: 1, sbp: 120},
                                {sex: 2, sbp: 140},
                                {sex: 2, sbp: 999}
                            ])
                            |> set_var_label("sbp", "Systolic BP (mmHg)")
                            |> set_missing("sbp", 999)
                            |> set_value_labels("sex", {"1": "Male", "2": "Female"})
                            col_mean(cohort, "sbp")
                        "#
                    }
                }
            }))
            .unwrap();
        assert_eq!(mk_tbl["result"]["isError"], false);
        let mean_payload: JsonValue =
            serde_json::from_str(mk_tbl["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!((mean_payload["value"].as_f64().unwrap() - 130.0).abs() < 1e-9);

        let cb = srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "codebook",
                    "arguments": { "var": "cohort" }
                }
            }))
            .unwrap();
        assert_eq!(cb["result"]["isError"], false);
        let cb_json: JsonValue =
            serde_json::from_str(cb["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let sbp_col = cb_json["columns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["column"] == "sbp")
            .unwrap();
        assert_eq!(sbp_col["label"], "Systolic BP (mmHg)");
        assert_eq!(sbp_col["n_valid"], 2);
        assert_eq!(sbp_col["n_missing"], 1);

        // 6. reset_session clears variables
        let _ = srv.handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": { "name": "reset_session", "arguments": {} }
        }));
        let vars = srv
            .handle_message(&json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": { "name": "list_variables", "arguments": {} }
            }))
            .unwrap();
        let vars_json: JsonValue =
            serde_json::from_str(vars["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(vars_json["variables"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_long_text_with_accents_is_shortened_on_a_character_boundary() {
        let mut srv = McpServer::new();
        let label = "µg/mL χ² é".repeat(20);
        let (_, failed) = srv.eval_code(&format!("let label = \"{label}\""));
        assert!(!failed);
        let (listing, failed) = srv.tool_list_variables();
        assert!(!failed, "{listing}");
        let doc: JsonValue = serde_json::from_str(&listing).unwrap();
        let summary = doc["variables"][0]["summary"].as_str().unwrap();
        assert!(
            summary.ends_with("...") && summary.chars().count() == 83,
            "{summary}"
        );
    }

    #[test]
    fn a_panic_during_evaluation_is_reported_and_the_session_carries_on() {
        let mut srv = McpServer::new();
        let (message, failed) = srv.run_guarded(|_| panic!("simulated runtime fault"));
        assert!(failed, "{message}");
        assert!(message.contains("simulated runtime fault"), "{message}");
        let (out, failed) = srv.eval_code("print(\"after\")\n1 + 1");
        assert!(!failed, "{out}");
        let doc: JsonValue = serde_json::from_str(&out).unwrap();
        assert_eq!(doc["value"], 2);
        assert!(doc["stdout"].as_str().unwrap().contains("after"));
    }

    #[test]
    fn a_large_value_is_displayed_in_part_and_a_long_list_says_it_was_cut() {
        let mut srv = McpServer::new();
        let (out, failed) = srv.eval_code("range(0, 100000)");
        assert!(!failed);
        let doc: JsonValue = serde_json::from_str(&out).unwrap();
        let display = doc["display"].as_str().unwrap();
        assert!(
            display.chars().count() <= DISPLAY_LIMIT + 100,
            "display is {} characters",
            display.chars().count()
        );
        assert_eq!(doc["value"]["truncated"], true);
        assert_eq!(doc["value"]["length"], 100000);
        assert_eq!(doc["value"]["items"].as_array().unwrap().len(), 50);
        // A short list stays a plain array.
        let (out, _) = srv.eval_code("[1, 2, 3]");
        let doc: JsonValue = serde_json::from_str(&out).unwrap();
        assert_eq!(doc["value"], json!([1, 2, 3]));
    }

    #[test]
    fn run_file_resolves_imports_beside_the_script() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("helpers.bl"), "fn double(x) { x * 2 }").unwrap();
        let script = dir.path().join("main.bl");
        std::fs::write(&script, "import \"helpers\"\ndouble(21)").unwrap();
        let mut srv = McpServer::new();
        let (out, failed) = srv.call_tool("run_file", &json!({ "path": script.to_string_lossy() }));
        assert!(!failed, "{out}");
        let doc: JsonValue = serde_json::from_str(&out).unwrap();
        assert_eq!(doc["value"], 42);
    }

    /// The guard is process-wide, so this test runs itself again as a child
    /// with BL_MCP_STDOUT_CHILD set and inspects what reached the child's
    /// standard output.
    #[test]
    fn stray_output_goes_to_stderr_and_only_replies_reach_stdout() {
        if std::env::var_os("BL_MCP_STDOUT_CHILD").is_some() {
            let mut replies = claim_stdout().expect("stdout can be claimed");
            println!("stray print");
            let (shell, flag) = if cfg!(windows) {
                ("cmd", "/C")
            } else {
                ("sh", "-c")
            };
            std::process::Command::new(shell)
                .args([flag, "echo child output"])
                .status()
                .unwrap();
            writeln!(replies, "{{\"reply\":1}}").unwrap();
            replies.flush().unwrap();
            std::process::exit(0);
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "mcp::tests::stray_output_goes_to_stderr_and_only_replies_reach_stdout",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("BL_MCP_STDOUT_CHILD", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        // The test harness's own banner comes before the claim; after it,
        // only the reply may appear.
        assert!(
            stdout.trim_end().ends_with("{\"reply\":1}"),
            "stdout: {stdout}\nstderr: {stderr}"
        );
        assert!(
            !stdout.contains("stray print") && !stdout.contains("child output"),
            "stdout: {stdout}"
        );
        assert!(
            stderr.contains("stray print") && stderr.contains("child output"),
            "stderr: {stderr}"
        );
    }

    fn call(srv: &mut McpServer, name: &str, arguments: JsonValue) -> JsonValue {
        srv.handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }))
        .unwrap()
    }

    #[test]
    fn builtin_help_gives_the_real_signature_and_summary() {
        let mut srv = McpServer::new();
        let (text, failed) = srv.call_tool("builtin_help", &json!({ "name": "odds_ratio" }));
        assert!(!failed, "{text}");
        let doc: JsonValue = serde_json::from_str(&text).unwrap();
        assert!(
            doc["signature"]
                .as_str()
                .unwrap()
                .starts_with("odds_ratio("),
            "{text}"
        );
        assert!(doc["summary"].as_str().unwrap().len() > 20, "{text}");
        assert!(doc["parameters"].is_array(), "{text}");
        let list = srv
            .handle_message(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "builtin_help"));
    }

    #[test]
    fn a_misspelt_builtin_name_gets_suggestions() {
        let mut srv = McpServer::new();
        let (text, failed) = srv.call_tool("builtin_help", &json!({ "name": "odds_ration" }));
        assert!(failed, "{text}");
        assert!(text.contains("odds_ratio"), "{text}");
    }

    #[test]
    fn list_builtins_searches_summaries_and_returns_them() {
        let mut srv = McpServer::new();
        let (text, failed) = srv.call_tool("list_builtins", &json!({ "filter": "epidemic curve" }));
        assert!(!failed, "{text}");
        let doc: JsonValue = serde_json::from_str(&text).unwrap();
        let found = doc["builtins"].as_array().unwrap();
        let curve = found
            .iter()
            .find(|b| b["name"] == "epi_curve")
            .unwrap_or_else(|| panic!("epi_curve not found by its summary: {text}"));
        assert!(
            curve["summary"].as_str().unwrap().contains("case counts"),
            "{text}"
        );
        assert!(
            curve["signature"]
                .as_str()
                .unwrap()
                .starts_with("epi_curve("),
            "{text}"
        );
    }

    #[test]
    fn a_plot_comes_back_as_an_image_not_as_markup() {
        let mut srv = McpServer::new();
        let reply = call(
            &mut srv,
            "eval",
            json!({ "code": "histogram([1, 2, 2, 3, 3, 3, 4])" }),
        );
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let content = reply["result"]["content"].as_array().unwrap();
        let image = content
            .iter()
            .find(|item| item["type"] == "image")
            .unwrap_or_else(|| panic!("no image in {reply}"));
        assert_eq!(image["mimeType"], "image/png");
        use base64::Engine;
        let png = base64::engine::general_purpose::STANDARD
            .decode(image["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);
        let text = content[0]["text"].as_str().unwrap();
        assert!(
            !text.contains("<svg"),
            "the markup was sent as text too: {}",
            &text[..200.min(text.len())]
        );
        // A value that is not a plot has no image.
        let reply = call(&mut srv, "eval", json!({ "code": "1 + 1" }));
        assert_eq!(reply["result"]["content"].as_array().unwrap().len(), 1);
    }
}
