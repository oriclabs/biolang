//! Nextflow DSL2 file parser.
//!
//! Read-only extraction of processes, params, channels, and includes
//! from .nf files. No Nextflow runtime required.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};

// ---------------------------------------------------------------------------
// Public three-function interface
// ---------------------------------------------------------------------------

pub fn nf_parse_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("nf_parse", Arity::Exact(1)),
        ("nf_to_bl", Arity::Exact(1)),
        ("galaxy_to_bl", Arity::Exact(1)),
    ]
}

pub fn is_nf_parse_builtin(name: &str) -> bool {
    matches!(name, "nf_parse" | "nf_to_bl" | "galaxy_to_bl")
}

pub fn call_nf_parse_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "nf_parse" => {
            let path = require_str(&args[0], "nf_parse")?;
            parse_nextflow(path)
        }
        "nf_to_bl" => {
            // A path is parsed first, as nf_parse would.
            let parsed;
            let rec = match &args[0] {
                Value::Str(path) => {
                    parsed = parse_nextflow(path)?;
                    require_record(&parsed, "nf_to_bl")?
                }
                other => require_record(other, "nf_to_bl")?,
            };
            Ok(Value::Str(generate_bl_from_nf(rec)?))
        }
        "galaxy_to_bl" => {
            // A path names a Galaxy .ga file (JSON).
            let loaded;
            let rec = match &args[0] {
                Value::Str(path) => {
                    loaded = read_galaxy_file(path)?;
                    require_record(&loaded, "galaxy_to_bl")?
                }
                other => require_record(other, "galaxy_to_bl")?,
            };
            Ok(Value::Str(generate_bl_from_galaxy(rec)?))
        }
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown nf_parse builtin '{name}'"),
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

fn require_record<'a>(val: &'a Value, func: &str) -> Result<&'a RecordMap> {
    match val {
        Value::Record(r) | Value::Map(r) => Ok(r),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires a Record or a path (Str), got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// A Galaxy workflow file (.ga, JSON) as a Record.
fn read_galaxy_file(path: &str) -> Result<Value> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("galaxy_to_bl: cannot read '{path}': {e}"),
            None,
        )
    })?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("galaxy_to_bl: '{path}' is not a Galaxy workflow (JSON): {e}"),
            None,
        )
    })?;
    Ok(crate::json::json_to_value(json))
}

/// The record inside a Record or Map value.
fn as_record(val: &Value) -> Option<&RecordMap> {
    match val {
        Value::Record(r) | Value::Map(r) => Some(r),
        _ => None,
    }
}

fn get_str<'a>(rec: &'a RecordMap, key: &str) -> Option<&'a str> {
    match rec.get(key) {
        Some(Value::Str(s)) if !s.trim().is_empty() => Some(s.as_str()),
        _ => None,
    }
}

/// Strip surrounding quotes (single or double) from a value string.
fn strip_quotes(s: &str) -> String {
    let trimmed = s.trim();
    if (trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with('\'') && trimmed.ends_with('\''))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Convert a raw value string into an appropriate `Value`.
fn parse_value_str(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed == "true" {
        return Value::Bool(true);
    }
    if trimmed == "false" {
        return Value::Bool(false);
    }
    if trimmed == "null" || trimmed == "nil" {
        return Value::Nil;
    }
    if let Ok(n) = trimmed.parse::<i64>() {
        return Value::Int(n);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return Value::Float(f);
    }
    // Quoted string — strip quotes
    Value::Str(strip_quotes(trimmed))
}

// ---------------------------------------------------------------------------
// Core parser
// ---------------------------------------------------------------------------

/// Parse a Nextflow (.nf) file and return its structure as a BioLang Record.
pub fn parse_nextflow(path: &str) -> Result<Value> {
    let content = std::fs::read_to_string(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("nf_parse: cannot read '{}': {}", path, e),
            None,
        )
    })?;

    let params = extract_params(&content);
    let mut processes = extract_processes(&content, &display_path(std::path::Path::new(path)));
    let mut includes = extract_includes(&content);
    let workflow = extract_workflow(&content);
    let dsl = detect_dsl(&content);

    // Follow `include { X } from './modules/x'`: the processes of included
    // files are listed too, each with the file it came from.
    let mut visited = std::collections::HashSet::new();
    visited.insert(file_key(std::path::Path::new(path)));
    let base = std::path::Path::new(path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    for include in includes.iter_mut() {
        let Value::Record(rec) = include else {
            continue;
        };
        let from = match rec.get("from") {
            Some(Value::Str(s)) => s.clone(),
            _ => continue,
        };
        let file = resolve_module(&base, &from);
        let mut with_file = RecordMap::clone(rec);
        with_file.insert(
            "file".to_string(),
            match &file {
                Some(f) => Value::Str(display_path(f)),
                None => Value::Nil,
            },
        );
        *include = Value::Record(with_file.into());
        if let Some(file) = file {
            collect_module_processes(&file, &mut visited, &mut processes);
        }
    }

    let mut record = RecordMap::new();
    record.insert("params".to_string(), params);
    record.insert("processes".to_string(), Value::List((processes).into()));
    record.insert("includes".to_string(), Value::List((includes).into()));
    record.insert("workflow".to_string(), Value::List((workflow).into()));
    record.insert("dsl".to_string(), Value::Str(dsl));
    Ok(Value::Record((record).into()))
}

/// A path as shown in records and generated comments: `./` steps dropped,
/// forward slashes.
fn display_path(path: &std::path::Path) -> String {
    let mut clean = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
                if matches!(
                    clean.components().next_back(),
                    Some(std::path::Component::Normal(_))
                ) =>
            {
                clean.pop();
            }
            other => clean.push(other.as_os_str()),
        }
    }
    clean.to_string_lossy().replace('\\', "/")
}

/// The key a file is remembered by, so an include cycle stops.
fn file_key(path: &std::path::Path) -> String {
    std::fs::canonicalize(path)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| display_path(path))
}

/// The file an include's `from` names, relative to the including file's
/// folder: `x`, `x.nf` or `x/main.nf`, the first that exists. Only relative
/// paths (`./`, `../`) are followed; plugin and absolute sources are not.
fn resolve_module(base: &std::path::Path, from: &str) -> Option<std::path::PathBuf> {
    if !(from.starts_with("./") || from.starts_with("../")) {
        return None;
    }
    let target = base.join(from);
    let candidates = [
        target.clone(),
        target.with_extension("nf"),
        target.join("main.nf"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

/// The processes of an included file and of the files it includes in turn.
fn collect_module_processes(
    file: &std::path::Path,
    visited: &mut std::collections::HashSet<String>,
    processes: &mut Vec<Value>,
) {
    if !visited.insert(file_key(file)) {
        return;
    }
    let Ok(content) = std::fs::read_to_string(file) else {
        return;
    };
    processes.extend(extract_processes(&content, &display_path(file)));
    let base = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    for include in extract_includes(&content) {
        if let Value::Record(rec) = include {
            if let Some(Value::Str(from)) = rec.get("from") {
                if let Some(next) = resolve_module(&base, from) {
                    collect_module_processes(&next, visited, processes);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Params extraction
// ---------------------------------------------------------------------------

fn extract_params(content: &str) -> Value {
    let mut params: RecordMap = RecordMap::new();

    // Pattern 1: params.NAME = VALUE
    let re = regex::Regex::new(r#"(?m)^\s*params\.(\w+)\s*=\s*(.+?)\s*$"#).unwrap();
    for cap in re.captures_iter(content) {
        let name = cap[1].to_string();
        let raw = cap[2].trim();
        params.insert(name, parse_value_str(raw));
    }

    // Pattern 2: params { NAME = VALUE } blocks
    let block_re = regex::Regex::new(r"(?s)params\s*\{([^}]*)\}").unwrap();
    let line_re = regex::Regex::new(r#"(?m)^\s*(\w+)\s*=\s*(.+?)\s*$"#).unwrap();
    for block in block_re.captures_iter(content) {
        let body = &block[1];
        for cap in line_re.captures_iter(body) {
            let name = cap[1].to_string();
            let raw = cap[2].trim();
            params.insert(name, parse_value_str(raw));
        }
    }

    Value::Record((params).into())
}

// ---------------------------------------------------------------------------
// Process extraction
// ---------------------------------------------------------------------------

fn extract_processes(content: &str, file: &str) -> Vec<Value> {
    let mut processes = Vec::new();

    // Find each "process NAME {" and extract its body via brace matching.
    let proc_re = regex::Regex::new(r"(?m)^\s*process\s+(\w+)\s*\{").unwrap();
    for cap in proc_re.captures_iter(content) {
        let name = cap[1].to_string();
        let start = cap.get(0).unwrap().end(); // position after the opening brace
        if let Some(body) = extract_brace_body(content, start) {
            let inputs = extract_directive_block(&body, "input");
            let outputs = extract_directive_block(&body, "output");
            let script = extract_script_block(&body);
            let container = extract_container(&body);
            let conda = extract_simple_directive(&body, "conda");
            let cpus = extract_simple_directive(&body, "cpus");
            let memory = extract_simple_directive(&body, "memory");
            let time = extract_simple_directive(&body, "time");

            let mut proc = RecordMap::new();
            proc.insert("name".to_string(), Value::Str(name));
            proc.insert(
                "inputs".to_string(),
                Value::List(
                    inputs
                        .into_iter()
                        .map(Value::Str)
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            proc.insert(
                "outputs".to_string(),
                Value::List(
                    outputs
                        .into_iter()
                        .map(Value::Str)
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            proc.insert(
                "script".to_string(),
                match script {
                    Some(s) => Value::Str(s),
                    None => Value::Nil,
                },
            );
            proc.insert("container".to_string(), opt_to_value(container));
            proc.insert("conda".to_string(), opt_to_value(conda));
            proc.insert("file".to_string(), Value::Str(file.to_string()));
            proc.insert("cpus".to_string(), opt_to_value(cpus));
            proc.insert("memory".to_string(), opt_to_value(memory));
            proc.insert("time".to_string(), opt_to_value(time));
            processes.push(Value::Record((proc).into()));
        }
    }

    processes
}

/// Given a position right after an opening `{`, return the body up to the
/// matching `}`. Handles nested braces (but not braces inside strings/comments
/// — good enough for structural parsing).
fn extract_brace_body(content: &str, start: usize) -> Option<String> {
    let bytes = content.as_bytes();
    let mut depth: i32 = 1;
    let mut i = start;
    while i < bytes.len() && depth > 0 {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    if depth == 0 {
        // body is everything between start and the matching `}`
        Some(content[start..i - 1].to_string())
    } else {
        None
    }
}

/// Extract the lines inside a Nextflow directive block (e.g., `input:` or `output:`).
/// Directive blocks end at the next directive label or at end of body.
fn extract_directive_block(body: &str, directive: &str) -> Vec<String> {
    let label = format!("{}:", directive);
    let lines: Vec<&str> = body.lines().collect();
    let mut collecting = false;
    let mut result = Vec::new();
    let directive_re = regex::Regex::new(r"^\s*\w+\s*:").unwrap();

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.starts_with(&label) {
            collecting = true;
            // If there is content after the colon on the same line, include it
            let after = trimmed[label.len()..].trim();
            if !after.is_empty() {
                result.push(after.to_string());
            }
            continue;
        }
        if collecting {
            // Stop at the next directive label
            if directive_re.is_match(trimmed) && !trimmed.is_empty() {
                break;
            }
            if !trimmed.is_empty() {
                result.push(trimmed.to_string());
            }
        }
    }
    result
}

/// Extract the script block content. Nextflow uses triple-quoted strings
/// (`"""..."""` or `'''...'''`) or a bare `script:` section.
fn extract_script_block(body: &str) -> Option<String> {
    // Try triple-double-quote first
    if let Some(s) = extract_between_triple_quotes(body, "\"\"\"") {
        return Some(s);
    }
    // Try triple-single-quote
    if let Some(s) = extract_between_triple_quotes(body, "'''") {
        return Some(s);
    }
    // Fallback: look for `script:` section and grab non-directive lines
    let lines: Vec<&str> = body.lines().collect();
    let directive_re = regex::Regex::new(r"^\s*\w+\s*:").unwrap();
    let mut collecting = false;
    let mut script_lines = Vec::new();
    for line in &lines {
        let trimmed = line.trim();
        if trimmed == "script:" || trimmed.starts_with("script:") {
            collecting = true;
            let after = trimmed.strip_prefix("script:").unwrap_or("").trim();
            if !after.is_empty() {
                script_lines.push(after.to_string());
            }
            continue;
        }
        if collecting {
            if directive_re.is_match(trimmed) && !trimmed.is_empty() {
                break;
            }
            if !trimmed.is_empty() {
                script_lines.push(trimmed.to_string());
            }
        }
    }
    if script_lines.is_empty() {
        None
    } else {
        Some(script_lines.join("\n"))
    }
}

fn extract_between_triple_quotes(body: &str, quote: &str) -> Option<String> {
    let first = body.find(quote)?;
    let start = first + quote.len();
    let rest = &body[start..];
    let end = rest.find(quote)?;
    let inner = rest[..end].trim();
    if inner.is_empty() {
        None
    } else {
        Some(inner.to_string())
    }
}

/// Extract a simple process directive like `container 'image'` or `cpus 4`.
fn extract_simple_directive(body: &str, directive: &str) -> Option<String> {
    let re_str = format!(r"(?m)^\s*{}\s+(.+?)\s*$", regex::escape(directive));
    let re = regex::Regex::new(&re_str).unwrap();
    re.captures(body).map(|cap| strip_quotes(cap[1].trim()))
}

/// The `container` directive. nf-core modules write it as a Groovy choice
/// between a Singularity URL and a Docker image, over several lines:
///
/// ```text
/// container "${ workflow.containerEngine == 'singularity' && ... ?
///     'https://depot.galaxyproject.org/singularity/fastqc:0.12.1--hdfd78af_0' :
///     'biocontainers/fastqc:0.12.1--hdfd78af_0' }"
/// ```
///
/// Of that, the Docker image (the last quoted name) is kept.
fn extract_container(body: &str) -> Option<String> {
    let re = regex::Regex::new(r#"(?m)^\s*container\s+"\$\{"#).unwrap();
    if let Some(m) = re.find(body) {
        let rest = &body[m.end()..];
        let end = rest.find("}\"").unwrap_or(rest.len());
        let quoted = regex::Regex::new(r"'([^']+)'").unwrap();
        let images: Vec<&str> = quoted
            .captures_iter(&rest[..end])
            .map(|c| c.get(1).unwrap().as_str())
            .filter(|s| !s.starts_with("http") && s.contains(':'))
            .collect();
        return images.last().map(|s| s.to_string());
    }
    extract_simple_directive(body, "container")
}

fn opt_to_value(opt: Option<String>) -> Value {
    match opt {
        Some(s) => Value::Str(s),
        None => Value::Nil,
    }
}

// ---------------------------------------------------------------------------
// Includes extraction
// ---------------------------------------------------------------------------

fn extract_includes(content: &str) -> Vec<Value> {
    let mut includes = Vec::new();

    // Pattern: include { NAME } from 'path'
    // Pattern: include { NAME as ALIAS } from 'path'
    // Pattern: include { NAME; NAME2 } from 'path' — multiple imports
    let include_re =
        regex::Regex::new(r#"include\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]"#).unwrap();
    let item_re = regex::Regex::new(r"(\w+)(?:\s+as\s+(\w+))?").unwrap();

    for cap in include_re.captures_iter(content) {
        let items = &cap[1];
        let from = cap[2].to_string();
        for item in item_re.captures_iter(items) {
            let name = item[1].to_string();
            let alias = item.get(2).map(|m| m.as_str().to_string());
            let mut rec = RecordMap::new();
            rec.insert("name".to_string(), Value::Str(name));
            rec.insert(
                "alias".to_string(),
                match alias {
                    Some(a) => Value::Str(a),
                    None => Value::Nil,
                },
            );
            rec.insert("from".to_string(), Value::Str(from.clone()));
            includes.push(Value::Record((rec).into()));
        }
    }

    includes
}

// ---------------------------------------------------------------------------
// Workflow extraction
// ---------------------------------------------------------------------------

fn extract_workflow(content: &str) -> Vec<Value> {
    // Match: workflow { ... } or workflow NAME { ... }
    let wf_re = regex::Regex::new(r"(?m)^\s*workflow\s*(?:\w+\s*)?\{").unwrap();
    if let Some(m) = wf_re.find(content) {
        let start = m.end();
        if let Some(body) = extract_brace_body(content, start) {
            return body
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .map(|l| Value::Str(l.to_string()))
                .collect();
        }
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// DSL detection
// ---------------------------------------------------------------------------

fn detect_dsl(content: &str) -> String {
    // Check for explicit DSL declaration
    let dsl_re = regex::Regex::new(r"(?m)^\s*nextflow\.enable\.dsl\s*=\s*(\d)").unwrap();
    if let Some(cap) = dsl_re.captures(content) {
        return format!("DSL{}", &cap[1]);
    }
    // Heuristic: if there is a `workflow {` block, assume DSL2
    if regex::Regex::new(r"(?m)^\s*workflow\s*\{")
        .unwrap()
        .is_match(content)
    {
        return "DSL2".to_string();
    }
    // Default
    "DSL2".to_string()
}

// ---------------------------------------------------------------------------
// Code generation: nf_to_bl
// ---------------------------------------------------------------------------

/// Generate BioLang pipeline code from a parsed Nextflow Record (output of nf_parse).
///
/// Each process becomes a stage whose value is a record of the process's
/// directives, inputs, outputs and script, with `run`: a function that would
/// run the script, in the process's container (container_run), in the
/// BioContainers image of its conda package (tool), or else on the host
/// (shell). The script still names Nextflow's variables (`${reads}`), so a
/// TODO comment says to fill them in from `inputs`; running the generated
/// file builds the records and runs no command.
fn generate_bl_from_nf(rec: &RecordMap) -> Result<String> {
    let mut out = String::new();

    // Header comment
    out.push_str("# Generated from Nextflow pipeline\n");
    out.push_str(
        "# Each stage's `run` is a starting point: fill in the inputs before calling it.\n\n",
    );

    // Extract params as variables
    if let Some(params) = rec.get("params").and_then(as_record) {
        if !params.is_empty() {
            out.push_str("# Parameters\n");
            let mut keys: Vec<&String> = params.keys().collect();
            keys.sort();
            for key in keys {
                let val = &params[key];
                out.push_str(&format!(
                    "let {} = {}\n",
                    bl_ident(key),
                    value_to_bl_literal(val)
                ));
            }
            out.push('\n');
        }
    }

    // Extract processes as pipeline stages
    let processes = match rec.get("processes") {
        Some(Value::List(l)) => l.clone(),
        _ => (Vec::new()).into(),
    };

    // Extract workflow steps to determine ordering
    let workflow = match rec.get("workflow") {
        Some(Value::List(l)) => l.clone(),
        _ => (Vec::new()).into(),
    };

    if !processes.is_empty() {
        let pipeline_name = match rec.get("name") {
            Some(Value::Str(s)) if !s.is_empty() => bl_ident(&to_snake_case(s)),
            _ => "nextflow_pipeline".to_string(),
        };
        out.push_str(&format!("pipeline {pipeline_name} {{\n"));

        let mut names = StageNames::default();
        for proc_val in processes.iter() {
            let Some(proc) = as_record(proc_val) else {
                continue;
            };
            let name = match proc.get("name") {
                Some(Value::Str(s)) => s.clone(),
                _ => continue,
            };
            let stage = names.unique(&to_snake_case(&name));

            out.push_str(&format!("  # Process {}", comment_text(&name)));
            if let Some(file) = get_str(proc, "file") {
                out.push_str(&format!(" (from {})", comment_text(file)));
            }
            out.push('\n');
            out.push_str(&format!("  stage {stage} -> {{\n"));
            out.push_str(&format!("    process: {},\n", quote_bl(&name)));

            let container = get_str(proc, "container").filter(|c| !c.contains("${"));
            let conda = get_str(proc, "conda");
            if let Some(img) = get_str(proc, "container") {
                out.push_str(&format!("    container: {},\n", quote_bl(img)));
            }
            if let Some(env) = conda {
                out.push_str(&format!("    conda: {},\n", quote_bl(env)));
            }

            // Resources
            if let Some(Value::Str(cpus)) = proc.get("cpus") {
                let cpus = match cpus.trim().parse::<i64>() {
                    Ok(n) => n.to_string(),
                    Err(_) => quote_bl(cpus),
                };
                out.push_str(&format!("    cpus: {},\n", cpus));
            }
            if let Some(Value::Str(mem)) = proc.get("memory") {
                out.push_str(&format!("    memory: {},\n", quote_bl(mem)));
            }

            let inputs = str_list(proc.get("inputs"));
            if !inputs.is_empty() {
                let strs: Vec<String> = inputs.iter().map(|s| quote_bl(s)).collect();
                out.push_str(&format!("    inputs: [{}],\n", strs.join(", ")));
            }
            let outputs = str_list(proc.get("outputs"));
            if !outputs.is_empty() {
                let strs: Vec<String> = outputs.iter().map(|s| quote_bl(s)).collect();
                out.push_str(&format!("    outputs: [{}],\n", strs.join(", ")));
            }

            if let Some(script) = get_str(proc, "script") {
                out.push_str(&format!("    script: {},\n", quote_bl(script)));
                let call = match (container, conda.and_then(conda_package)) {
                    (Some(img), _) => {
                        format!("container_run({}, {})", quote_bl(img), quote_bl(script))
                    }
                    (None, Some((package, version))) => {
                        out.push_str(&format!(
                            "    # conda {}: tool() runs the newest BioContainers image of {package}; \
                             to pin {}, use container_run(\"quay.io/biocontainers/{package}:<tag>\", ...)\n",
                            comment_text(conda.unwrap_or_default()),
                            version.as_deref().unwrap_or("a version"),
                        ));
                        format!("tool({}, {})", quote_bl(&package), quote_bl(script))
                    }
                    (None, None) => format!("shell({})", quote_bl(script)),
                };
                if !inputs.is_empty() {
                    out.push_str(&format!(
                        "    # TODO: the script uses Nextflow's inputs ({}); put their values in \
                         the command, e.g. with an f-string over `inputs`\n",
                        comment_text(&inputs.join("; "))
                    ));
                }
                out.push_str(&format!("    run: |inputs| {call},\n"));
            }

            out.push_str("  }\n\n");
        }

        // Workflow connections
        if !workflow.is_empty() {
            out.push_str("  # Workflow\n");
            for step in workflow.iter() {
                if let Value::Str(s) = step {
                    out.push_str(&format!("  # {}\n", comment_text(s)));
                }
            }
            out.push('\n');
        }

        out.push_str("}\n");
    }

    Ok(out)
}

/// The package and version of a conda directive naming one package:
/// `bioconda::fastqc=0.12.1` gives ("fastqc", Some("0.12.1")). None for an
/// environment file or several packages.
fn conda_package(spec: &str) -> Option<(String, Option<String>)> {
    let mut words = spec.split_whitespace();
    let first = words.next()?;
    if words.next().is_some() || first.ends_with(".yml") || first.ends_with(".yaml") {
        return None;
    }
    let package = first.rsplit("::").next().unwrap_or(first);
    let (name, version) = match package.split_once('=') {
        Some((n, v)) => (n, Some(v.trim_start_matches('=').to_string())),
        None => (package, None),
    };
    let ok = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    ok.then(|| (name.to_string(), version.filter(|v| !v.is_empty())))
}

// ---------------------------------------------------------------------------
// Code generation: galaxy_to_bl
// ---------------------------------------------------------------------------

/// Generate BioLang pipeline code from a Galaxy workflow Record.
///
/// Takes either a Galaxy workflow file as read from JSON (a .ga file: `steps`
/// is a record keyed "0", "1", ..., each step with `type`, `tool_id`,
/// `tool_version`, `label`, `name`, `input_connections`, `tool_state`), or a
/// hand-written record whose `steps` is a list of {name, tool_id, inputs,
/// outputs, params}.
///
/// One stage per step, in step order, so inputs come first. A stage is named
/// from the step's label, else its name, else the tool's short name. An input
/// step is a record with a `path` to fill in; a tool step records the tool
/// id, version, connections and settings, and `run`, a function calling
/// tool() with the BioContainers name of the tool and a command to complete.
fn generate_bl_from_galaxy(rec: &RecordMap) -> Result<String> {
    let mut out = String::new();

    let wf_name = get_str(rec, "name")
        .unwrap_or("galaxy_workflow")
        .to_string();

    out.push_str(&format!(
        "# Generated from Galaxy workflow: {}\n",
        comment_text(&wf_name)
    ));
    if let Some(ann) = get_str(rec, "annotation") {
        for line in ann.lines() {
            out.push_str(&format!("# {}\n", line.trim_end()));
        }
    }
    out.push_str(
        "# A starting point: set each input's path and complete each tool's command before running a stage.\n",
    );
    out.push('\n');

    // Extract parameters/inputs at workflow level
    if let Some(params) = rec.get("params").and_then(as_record) {
        if !params.is_empty() {
            out.push_str("# Parameters\n");
            let mut keys: Vec<&String> = params.keys().collect();
            keys.sort();
            for key in keys {
                let val = &params[key];
                out.push_str(&format!(
                    "let {} = {}\n",
                    bl_ident(key),
                    value_to_bl_literal(val)
                ));
            }
            out.push('\n');
        }
    }

    // Steps: a list, or a .ga record keyed by step number.
    let steps: Vec<(Option<i64>, &RecordMap)> = match rec.get("steps") {
        Some(Value::List(list)) => list
            .iter()
            .filter_map(as_record)
            .map(|s| (None, s))
            .collect(),
        Some(Value::Record(map)) | Some(Value::Map(map)) => {
            let mut steps: Vec<(Option<i64>, &RecordMap)> = map
                .iter()
                .filter_map(|(k, v)| {
                    let step = as_record(v)?;
                    let id = match step.get("id") {
                        Some(Value::Int(n)) => Some(*n),
                        _ => k.parse::<i64>().ok(),
                    };
                    Some((id, step))
                })
                .collect();
            steps.sort_by_key(|(id, _)| id.unwrap_or(i64::MAX));
            steps
        }
        _ => Vec::new(),
    };

    if steps.is_empty() {
        return Ok(out);
    }

    // Stage names first, so a connection can name the stage it comes from.
    let mut names = StageNames::default();
    let stage_names: Vec<String> = steps
        .iter()
        .enumerate()
        .map(|(i, (id, step))| {
            let base = get_str(step, "label")
                .or_else(|| get_str(step, "name"))
                .map(to_snake_case)
                .or_else(|| get_str(step, "tool_id").map(|t| to_snake_case(&galaxy_tool_name(t))))
                .unwrap_or_else(|| format!("step_{}", id.unwrap_or(i as i64)));
            names.unique(&base)
        })
        .collect();
    let stage_of = |id: i64| -> Option<&String> {
        steps
            .iter()
            .position(|(sid, _)| *sid == Some(id))
            .map(|i| &stage_names[i])
    };

    out.push_str(&format!(
        "pipeline {} {{\n",
        bl_ident(&to_snake_case(&wf_name))
    ));

    for ((id, step), stage) in steps.iter().zip(&stage_names) {
        let kind = get_str(step, "type").unwrap_or(if step.contains_key("tool_id") {
            "tool"
        } else {
            "data_input"
        });
        let label = get_str(step, "label").or_else(|| get_str(step, "name"));
        let tool_id = get_str(step, "tool_id");

        // Comment line: step number, what it is.
        out.push_str("  #");
        if let Some(id) = id {
            out.push_str(&format!(" Step {id}:"));
        }
        if let Some(label) = label {
            out.push_str(&format!(" {}", comment_text(label)));
        }
        if let Some(tid) = tool_id {
            out.push_str(&format!(" ({})", comment_text(tid)));
        }
        out.push('\n');
        if let Some(ann) = get_str(step, "annotation") {
            for line in ann.lines() {
                out.push_str(&format!("  # {}\n", line.trim_end()));
            }
        }

        let is_input = tool_id.is_none() && kind != "tool";
        if is_input {
            out.push_str(&format!(
                "  # TODO: set path to the file for this {kind} step\n"
            ));
            out.push_str(&format!("  stage {stage} -> {{\n"));
            out.push_str(&format!(
                "    input: {},\n",
                quote_bl(label.unwrap_or(stage))
            ));
            out.push_str(&format!("    type: {},\n", quote_bl(kind)));
            out.push_str("    path: nil,\n");
            out.push_str("  }\n\n");
            continue;
        }

        out.push_str(&format!("  stage {stage} -> {{\n"));
        if let Some(tid) = tool_id {
            out.push_str(&format!("    tool: {},\n", quote_bl(tid)));
        }
        if let Some(version) = get_str(step, "tool_version") {
            out.push_str(&format!("    version: {},\n", quote_bl(version)));
        }

        // Inputs: the .ga connections ("input name" <- stage.output), or a
        // list of names.
        let connections = step
            .get("input_connections")
            .and_then(as_record)
            .filter(|c| !c.is_empty());
        let mut input_names = Vec::new();
        if let Some(conns) = connections {
            out.push_str("    inputs: {\n");
            for (input, conn) in conns.iter() {
                let sources: Vec<String> = match conn {
                    Value::List(list) => list
                        .iter()
                        .filter_map(|c| connection_source(c, &stage_of))
                        .collect(),
                    other => connection_source(other, &stage_of).into_iter().collect(),
                };
                let value = match sources.as_slice() {
                    [one] => quote_bl(one),
                    many => format!(
                        "[{}]",
                        many.iter()
                            .map(|s| quote_bl(s))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                out.push_str(&format!("      {}: {},\n", record_key(input), value));
                input_names.push(input.clone());
            }
            out.push_str("    },\n");
        } else {
            let inputs = str_list(step.get("inputs"));
            if !inputs.is_empty() {
                let strs: Vec<String> = inputs.iter().map(|s| quote_bl(s)).collect();
                out.push_str(&format!("    inputs: [{}],\n", strs.join(", ")));
                input_names = inputs;
            }
        }

        // Outputs: names, or the .ga's [{name, type}] records.
        let outputs: Vec<String> = match step.get("outputs") {
            Some(Value::List(list)) => list
                .iter()
                .filter_map(|o| match o {
                    Value::Str(s) => Some(s.clone()),
                    other => as_record(other)
                        .and_then(|r| get_str(r, "name"))
                        .map(String::from),
                })
                .collect(),
            _ => Vec::new(),
        };
        if !outputs.is_empty() {
            let strs: Vec<String> = outputs.iter().map(|s| quote_bl(s)).collect();
            out.push_str(&format!("    outputs: [{}],\n", strs.join(", ")));
        }

        // Settings: a hand-written `params` record, or the .ga's tool_state
        // (a JSON string), without Galaxy's own bookkeeping keys.
        let state = match step.get("params") {
            Some(Value::Record(p)) | Some(Value::Map(p)) => Some(RecordMap::clone(p)),
            _ => get_str(step, "tool_state")
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                .and_then(|j| as_record(&crate::json::json_to_value(j)).cloned()),
        };
        if let Some(state) = state {
            let mut kept = RecordMap::new();
            for (k, v) in state.iter() {
                if !k.starts_with("__") && k != "chromInfo" {
                    kept.insert(k.clone(), v.clone());
                }
            }
            if !kept.is_empty() {
                out.push_str(&format!(
                    "    params: {},\n",
                    value_to_bl_literal(&Value::Record(kept.into()))
                ));
            }
        }

        match tool_id.and_then(container_tool_name) {
            Some(name) => {
                out.push_str(&format!(
                    "    # TODO: complete {name}'s command line from `inputs`{}; tool() runs it in the \
                     BioContainers image for {name}\n",
                    if input_names.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", comment_text(&input_names.join(", ")))
                    }
                ));
                out.push_str(&format!(
                    "    run: |inputs| tool({}, {}),\n",
                    quote_bl(&name),
                    quote_bl(&name)
                ));
            }
            None => {
                out.push_str(
                    "    # A Galaxy built-in tool: no container to run; write this step in BioLang\n",
                );
                out.push_str("    run: nil,\n");
            }
        }

        out.push_str("  }\n\n");
    }

    out.push_str("}\n");
    Ok(out)
}

/// "stage.output" for one .ga connection {id, output_name}.
fn connection_source<'a>(
    conn: &Value,
    stage_of: &impl Fn(i64) -> Option<&'a String>,
) -> Option<String> {
    let conn = as_record(conn)?;
    let id = match conn.get("id") {
        Some(Value::Int(n)) => *n,
        _ => return None,
    };
    let stage = stage_of(id)
        .cloned()
        .unwrap_or_else(|| format!("step_{id}"));
    Some(match get_str(conn, "output_name") {
        Some(output) => format!("{stage}.{output}"),
        None => stage,
    })
}

/// The tool's own id from a Galaxy tool id: the toolshed form
/// `host/repos/owner/repo/tool/version` gives `tool`; `fastqc/0.74` gives
/// `fastqc`; a built-in id (`Cut1`) is itself.
fn galaxy_tool_name(tool_id: &str) -> String {
    let parts: Vec<&str> = tool_id.split('/').filter(|p| !p.is_empty()).collect();
    if let Some(pos) = parts.iter().position(|p| *p == "repos") {
        // host/repos/owner/repo/tool/version
        if let Some(tool) = parts.get(pos + 3) {
            return tool.to_string();
        }
    }
    match parts.as_slice() {
        [] => tool_id.to_string(),
        [one] => one.to_string(),
        [first, ..] => first.to_string(),
    }
}

/// The BioContainers name for a Galaxy tool, when it is a packaged tool
/// (a toolshed id, or a short `name/version` id) and not a Galaxy built-in.
/// Galaxy wrapper names that differ from the package name are mapped.
fn container_tool_name(tool_id: &str) -> Option<String> {
    let is_toolshed = tool_id.contains("/repos/");
    let is_short = !is_toolshed && tool_id.contains('/') && !tool_id.starts_with("__");
    if !is_toolshed && !is_short {
        return None;
    }
    let tool = galaxy_tool_name(tool_id).to_lowercase();
    let mapped = match tool.as_str() {
        "rna_star" | "rna_starsolo" => "star",
        "featurecounts" => "subread",
        "bwa_mem" | "bwa_wrapper" => "bwa",
        "bwa_mem2" => "bwa-mem2",
        "trim_galore" => "trim-galore",
        "deseq2" => "bioconductor-deseq2",
        "edger" => "bioconductor-edger",
        "limma_voom" => "bioconductor-limma",
        "htseq_count" => "htseq",
        "hisat2" | "fastqc" | "multiqc" | "cutadapt" | "fastp" | "salmon" | "kallisto" => &tool,
        other => {
            let prefixes = [
                "samtools",
                "bcftools",
                "bedtools",
                "picard",
                "gatk4",
                "seqtk",
                "bamtools",
                "deeptools",
                "macs2",
                "bowtie2",
                "freebayes",
                "snpeff",
                "vcftools",
            ];
            prefixes
                .iter()
                .find(|p| other == **p || other.starts_with(&format!("{p}_")))
                .copied()
                .unwrap_or(other)
        }
    };
    Some(mapped.to_string())
}

// ---------------------------------------------------------------------------
// Codegen helpers
// ---------------------------------------------------------------------------

/// Stage names, each used once: a second "fastqc" becomes "fastqc_2". Names
/// that would hide a builtin the generated `run` calls get "_step".
#[derive(Default)]
struct StageNames {
    used: std::collections::HashSet<String>,
}

impl StageNames {
    fn unique(&mut self, base: &str) -> String {
        let mut base = bl_ident(base);
        if matches!(base.as_str(), "tool" | "shell" | "container_run" | "inputs") {
            base.push_str("_step");
        }
        let mut name = base.clone();
        let mut n = 2;
        while !self.used.insert(name.clone()) {
            name = format!("{base}_{n}");
            n += 1;
        }
        name
    }
}

/// `s` as a BioLang identifier: snake case already applied by the caller;
/// here a keyword gets an underscore after it.
fn bl_ident(s: &str) -> String {
    let mut name = to_snake_case(s);
    if bl_lexer::TokenKind::keyword_from_str(&name).is_some() {
        name.push('_');
    }
    name
}

/// A record key: bare when it is an identifier, else quoted.
fn record_key(key: &str) -> String {
    let ident = !key.is_empty()
        && !key.starts_with(|c: char| c.is_ascii_digit())
        && key.chars().all(|c| c.is_alphanumeric() || c == '_')
        && bl_lexer::TokenKind::keyword_from_str(key).is_none();
    if ident {
        key.to_string()
    } else {
        quote_bl(key)
    }
}

/// Text for a one-line comment: line breaks become spaces.
fn comment_text(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

/// The strings of a list value; anything else gives none.
fn str_list(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `s` as a BioLang string literal.
fn quote_bl(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    )
}

fn value_to_bl_literal(val: &Value) -> String {
    match val {
        Value::Str(s) => quote_bl(s),
        Value::Int(n) => n.to_string(),
        Value::Float(f) if f.is_finite() => format!("{f:?}"),
        Value::Float(_) => "nil".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Nil => "nil".to_string(),
        Value::List(items) => {
            let inner: Vec<String> = items.iter().map(value_to_bl_literal).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Record(map) | Value::Map(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| format!("{}: {}", record_key(k), value_to_bl_literal(&map[*k])))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
        other => quote_bl(&other.to_string()),
    }
}

fn to_snake_case(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut result = String::new();
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '-' || ch == ' ' {
            result.push('_');
        } else if ch.is_uppercase() {
            // Insert underscore before uppercase if:
            // - not at start
            // - previous char is lowercase, OR
            // - next char is lowercase (handles "FastQC" -> "fast_qc")
            if i > 0 && !result.ends_with('_') {
                let prev_lower = chars[i - 1].is_lowercase();
                let next_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
                if prev_lower || next_lower {
                    result.push('_');
                }
            }
            result.push(ch.to_lowercase().next().unwrap());
        } else {
            result.push(ch);
        }
    }
    // A name in generated code: anything else (a dot, a bracket) becomes an
    // underscore, and a leading digit gets one in front.
    let mut name: String = result
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    // "GTN - Quality Control (copy)" would give runs of underscores and one
    // at the end: one at a time, none at the ends.
    while name.contains("__") {
        name = name.replace("__", "_");
    }
    name = name.trim_matches('_').to_string();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert(0, '_');
    }
    name
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Generated code must be BioLang that parses.
    fn assert_parses(code: &str) {
        let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
        let result = bl_parser::Parser::new(tokens).parse().unwrap();
        assert!(result.errors.is_empty(), "{:?}\n{code}", result.errors);
    }

    #[test]
    fn generated_strings_are_escaped() {
        let mut proc = RecordMap::new();
        proc.insert("name".into(), Value::Str("TRIM".into()));
        proc.insert(
            "outputs".into(),
            Value::List(vec![Value::Str("path(\"*.trim.fq.gz\")".into())].into()),
        );
        let mut rec = RecordMap::new();
        rec.insert(
            "processes".into(),
            Value::List(vec![Value::Record(proc.into())].into()),
        );
        let bl = generate_bl_from_nf(&rec).unwrap();
        assert!(
            bl.contains(r#"outputs: ["path(\"*.trim.fq.gz\")"],"#),
            "{bl}"
        );
        assert_parses(&bl);
    }

    fn write_temp_nf(content: &str) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::with_suffix(".nf").unwrap();
        f.write_all(content.as_bytes()).unwrap();
        f.flush().unwrap();
        f
    }

    #[test]
    fn test_parse_params_dot_syntax() {
        let nf = write_temp_nf(
            r#"
params.reads = "data/*.fastq.gz"
params.genome = "GRCh38"
params.threads = 8
params.flag = true
"#,
        );
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let params = match rec.get("params").unwrap() {
            Value::Record(p) => p,
            _ => panic!("expected params Record"),
        };
        assert_eq!(
            params.get("reads").unwrap(),
            &Value::Str("data/*.fastq.gz".to_string())
        );
        assert_eq!(
            params.get("genome").unwrap(),
            &Value::Str("GRCh38".to_string())
        );
        assert_eq!(params.get("threads").unwrap(), &Value::Int(8));
        assert_eq!(params.get("flag").unwrap(), &Value::Bool(true));
    }

    #[test]
    fn test_parse_params_block_syntax() {
        let nf = write_temp_nf(
            r#"
params {
    outdir = "./results"
    min_quality = 20
}
"#,
        );
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let params = match rec.get("params").unwrap() {
            Value::Record(p) => p,
            _ => panic!("expected params Record"),
        };
        assert_eq!(
            params.get("outdir").unwrap(),
            &Value::Str("./results".to_string())
        );
        assert_eq!(params.get("min_quality").unwrap(), &Value::Int(20));
    }

    #[test]
    fn test_parse_process() {
        let nf = write_temp_nf(
            r#"
process ALIGN {
    container 'quay.io/biocontainers/bwa:0.7.17'
    cpus 4
    memory '8 GB'

    input:
    tuple val(sample_id), path(reads)
    path genome

    output:
    tuple val(sample_id), path("*.bam")

    script:
    """
    bwa mem ${genome} ${reads} | samtools sort -o ${sample_id}.bam
    """
}
"#,
        );
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let procs = match rec.get("processes").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(procs.len(), 1);
        let proc = match &procs[0] {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        assert_eq!(proc.get("name").unwrap(), &Value::Str("ALIGN".to_string()));
        assert_eq!(
            proc.get("container").unwrap(),
            &Value::Str("quay.io/biocontainers/bwa:0.7.17".to_string())
        );
        assert_eq!(proc.get("cpus").unwrap(), &Value::Str("4".to_string()));
        assert_eq!(proc.get("memory").unwrap(), &Value::Str("8 GB".to_string()));

        let inputs = match proc.get("inputs").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(inputs.len(), 2);
        assert_eq!(
            inputs[0],
            Value::Str("tuple val(sample_id), path(reads)".to_string())
        );
        assert_eq!(inputs[1], Value::Str("path genome".to_string()));

        let outputs = match proc.get("outputs").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(outputs.len(), 1);

        let script = match proc.get("script").unwrap() {
            Value::Str(s) => s.clone(),
            _ => panic!("expected Str"),
        };
        assert!(script.contains("bwa mem"));
    }

    #[test]
    fn test_parse_includes() {
        let nf = write_temp_nf(
            r#"
include { FASTQC } from './modules/fastqc'
include { TRIMGALORE as TRIM } from './modules/trimgalore'
"#,
        );
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let includes = match rec.get("includes").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(includes.len(), 2);

        let inc0 = match &includes[0] {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        assert_eq!(inc0.get("name").unwrap(), &Value::Str("FASTQC".to_string()));
        assert_eq!(inc0.get("alias").unwrap(), &Value::Nil);
        assert_eq!(
            inc0.get("from").unwrap(),
            &Value::Str("./modules/fastqc".to_string())
        );

        let inc1 = match &includes[1] {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        assert_eq!(
            inc1.get("name").unwrap(),
            &Value::Str("TRIMGALORE".to_string())
        );
        assert_eq!(inc1.get("alias").unwrap(), &Value::Str("TRIM".to_string()));
        assert_eq!(
            inc1.get("from").unwrap(),
            &Value::Str("./modules/trimgalore".to_string())
        );
    }

    #[test]
    fn test_parse_workflow() {
        let nf = write_temp_nf(
            r#"
workflow {
    reads_ch = Channel.fromFilePairs(params.reads)
    FASTQC(reads_ch)
    TRIMGALORE(reads_ch)
}
"#,
        );
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let wf = match rec.get("workflow").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(wf.len(), 3);
        assert_eq!(
            wf[0],
            Value::Str("reads_ch = Channel.fromFilePairs(params.reads)".to_string())
        );
        assert_eq!(wf[1], Value::Str("FASTQC(reads_ch)".to_string()));
        assert_eq!(wf[2], Value::Str("TRIMGALORE(reads_ch)".to_string()));
    }

    #[test]
    fn test_dsl_detection() {
        assert_eq!(detect_dsl("nextflow.enable.dsl = 2\n"), "DSL2");
        assert_eq!(detect_dsl("nextflow.enable.dsl = 1\n"), "DSL1");
        assert_eq!(detect_dsl("workflow {\n  FOO()\n}\n"), "DSL2");
        assert_eq!(detect_dsl("// just a comment"), "DSL2");
    }

    #[test]
    fn test_full_pipeline() {
        let nf = write_temp_nf(
            r#"
nextflow.enable.dsl = 2

params.reads = "data/*.fastq.gz"
params.genome = "GRCh38"
params.outdir = "./results"

include { FASTQC } from './modules/fastqc'
include { TRIMGALORE } from './modules/trimgalore'

process ALIGN {
    input:
    tuple val(sample_id), path(reads)
    path genome

    output:
    tuple val(sample_id), path("*.bam")

    script:
    """
    bwa mem ${genome} ${reads} | samtools sort -o ${sample_id}.bam
    """
}

workflow {
    reads_ch = Channel.fromFilePairs(params.reads)
    FASTQC(reads_ch)
    TRIMGALORE(reads_ch)
    ALIGN(reads_ch, params.genome)
}
"#,
        );
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        assert_eq!(rec.get("dsl").unwrap(), &Value::Str("DSL2".to_string()));

        // Params
        let params = match rec.get("params").unwrap() {
            Value::Record(p) => p,
            _ => panic!("expected Record"),
        };
        assert_eq!(params.len(), 3);

        // Processes
        let procs = match rec.get("processes").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(procs.len(), 1);

        // Includes
        let includes = match rec.get("includes").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(includes.len(), 2);

        // Workflow
        let wf = match rec.get("workflow").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(wf.len(), 4);
    }

    #[test]
    fn test_file_not_found() {
        let result = parse_nextflow("/nonexistent/file.nf");
        assert!(result.is_err());
    }

    #[test]
    fn test_multiple_includes_single_line() {
        let nf = write_temp_nf(r#"include { FOO; BAR } from './modules/shared'"#);
        let result = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match result {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let includes = match rec.get("includes").unwrap() {
            Value::List(l) => l,
            _ => panic!("expected List"),
        };
        assert_eq!(includes.len(), 2);
    }

    #[test]
    fn test_nf_to_bl_basic() {
        let nf = write_temp_nf(
            r#"
params.reads = "data/*.fastq.gz"
params.genome = "GRCh38"

process FASTQC {
    container 'quay.io/biocontainers/fastqc:0.12.1'
    cpus 2

    input:
    path reads

    output:
    path "*.html"

    script:
    """
    fastqc ${reads}
    """
}

workflow {
    FASTQC(params.reads)
}
"#,
        );
        let parsed = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match &parsed {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let bl = generate_bl_from_nf(rec).unwrap();
        assert!(bl.contains("# Generated from Nextflow pipeline"));
        assert!(bl.contains("let reads = \"data/*.fastq.gz\""));
        assert!(bl.contains("let genome = \"GRCh38\""));
        assert!(bl.contains("pipeline nextflow_pipeline {"));
        assert!(bl.contains("stage fastqc -> {"));
        assert!(bl.contains("container: \"quay.io/biocontainers/fastqc:0.12.1\","));
        assert!(bl.contains("cpus: 2,"));
        assert_parses(&bl);
    }

    #[test]
    fn test_nf_to_bl_roundtrip() {
        let nf = write_temp_nf(
            r#"
params.input = "samples.csv"

process ALIGN {
    input:
    tuple val(id), path(reads)

    output:
    path "*.bam"

    script:
    """
    bwa mem ref.fa ${reads} > ${id}.bam
    """
}

process SORT {
    input:
    path bam

    output:
    path "*.sorted.bam"

    script:
    """
    samtools sort ${bam} -o ${bam}.sorted.bam
    """
}

workflow {
    ALIGN(params.input)
    SORT(ALIGN.out)
}
"#,
        );
        let parsed = parse_nextflow(nf.path().to_str().unwrap()).unwrap();
        let rec = match &parsed {
            Value::Record(r) => r,
            _ => panic!("expected Record"),
        };
        let bl = generate_bl_from_nf(rec).unwrap();
        assert!(bl.contains("stage align"));
        assert!(bl.contains("stage sort"));
        assert!(bl.contains("# ALIGN(params.input)"));
        assert!(bl.contains("# SORT(ALIGN.out)"));
    }

    #[test]
    fn test_galaxy_to_bl() {
        let mut wf = RecordMap::new();
        wf.insert(
            "name".to_string(),
            Value::Str("RNA-seq Analysis".to_string()),
        );
        wf.insert(
            "annotation".to_string(),
            Value::Str("Basic RNA-seq pipeline".to_string()),
        );

        let mut step1 = RecordMap::new();
        step1.insert("name".to_string(), Value::Str("FastQC".to_string()));
        step1.insert(
            "tool_id".to_string(),
            Value::Str("toolshed.g2.bx.psu.edu/repos/devteam/fastqc/fastqc/0.74".to_string()),
        );
        step1.insert(
            "inputs".to_string(),
            Value::List((vec![Value::Str("input_file".to_string())]).into()),
        );
        step1.insert(
            "outputs".to_string(),
            Value::List((vec![Value::Str("html_file".to_string())]).into()),
        );

        let mut step2 = RecordMap::new();
        step2.insert("name".to_string(), Value::Str("HISAT2".to_string()));
        step2.insert(
            "tool_id".to_string(),
            Value::Str("toolshed.g2.bx.psu.edu/repos/iuc/hisat2/hisat2/2.2.1".to_string()),
        );
        step2.insert(
            "inputs".to_string(),
            Value::List((vec![Value::Str("input_reads".to_string())]).into()),
        );
        step2.insert(
            "outputs".to_string(),
            Value::List((vec![Value::Str("aligned_bam".to_string())]).into()),
        );

        wf.insert(
            "steps".to_string(),
            Value::List(
                (vec![Value::Record((step1).into()), Value::Record((step2).into())]).into(),
            ),
        );

        let bl = generate_bl_from_galaxy(&wf).unwrap();
        assert!(bl.contains("# Generated from Galaxy workflow: RNA-seq Analysis"));
        assert!(bl.contains("# Basic RNA-seq pipeline"));
        assert!(
            bl.contains("pipeline rna_seq_analysis {") || bl.contains("pipeline rna-seq"),
            "{bl}"
        );
        assert_parses(&bl);
        assert!(
            bl.contains("stage fast_qc") || bl.contains("stage fastqc"),
            "expected stage name, got:\n{}",
            bl
        );
        assert!(bl.contains("stage hisat2"));
        assert!(bl.contains("tool: \"toolshed.g2.bx.psu.edu/repos/devteam/fastqc/fastqc/0.74\","));
    }

    #[test]
    fn test_to_snake_case() {
        assert_eq!(to_snake_case("FASTQC"), "fastqc");
        assert_eq!(to_snake_case("FastQC"), "fast_qc");
        assert_eq!(to_snake_case("align"), "align");
        assert_eq!(to_snake_case("ALIGN"), "align");
        assert_eq!(to_snake_case("MyProcess"), "my_process");
        assert_eq!(to_snake_case("bwa-mem"), "bwa_mem");
        assert_eq!(to_snake_case("RNA-seq Analysis"), "rna_seq_analysis");
    }

    fn workflow_fixture(rel: &str) -> String {
        format!(
            "{}/../../tests/data/workflows/{rel}",
            env!("CARGO_MANIFEST_DIR")
        )
    }

    fn stage_lines(bl: &str) -> Vec<&str> {
        bl.lines()
            .map(str::trim)
            .filter(|l| l.starts_with("stage "))
            .collect()
    }

    /// A real Galaxy export (.ga): steps are a record keyed "0", "1", ...
    /// Every step becomes a stage, inputs first, and the result parses.
    #[test]
    fn galaxy_to_bl_reads_a_ga_file() {
        let path = workflow_fixture("galaxy/qc.ga");
        let bl = call_nf_parse_builtin("galaxy_to_bl", vec![Value::Str(path.clone())]).unwrap();
        let Value::Str(bl) = bl else { panic!() };
        assert_parses(&bl);
        assert_eq!(
            stage_lines(&bl),
            [
                "stage reads_2 -> {",
                "stage reads_1 -> {",
                "stage fast_qc -> {",
                "stage cutadapt -> {",
                "stage fast_qc_2 -> {",
                "stage cutadapt_2 -> {",
                "stage multi_qc -> {",
            ],
            "{bl}"
        );
        assert!(
            bl.contains(
                "pipeline gtn_sequence_analyses_quality_control_imported_from_uploaded_file {"
            ),
            "{bl}"
        );
        assert!(bl.contains("version: \"0.72+galaxy1\","), "{bl}");
        assert!(bl.contains("input_file: \"reads_2.output\","), "{bl}");
        assert!(
            bl.contains("\"library|input_1\": \"reads_1.output\","),
            "{bl}"
        );
        assert!(
            bl.contains("\"results_0|software_cond|output_0|input\": [\"fast_qc_2.text_file\", \"fast_qc.text_file\"],"),
            "{bl}"
        );
        assert!(
            bl.contains("run: |inputs| tool(\"fastqc\", \"fastqc\"),"),
            "{bl}"
        );
        assert!(
            bl.contains("run: |inputs| tool(\"multiqc\", \"multiqc\"),"),
            "{bl}"
        );
        assert!(bl.contains("path: nil,"), "{bl}");

        // The same through read_json's record.
        let text = std::fs::read_to_string(&path).unwrap();
        let rec = crate::json::json_to_value(serde_json::from_str(&text).unwrap());
        let again = call_nf_parse_builtin("galaxy_to_bl", vec![rec]).unwrap();
        assert_eq!(again, Value::Str(bl));
    }

    #[test]
    fn galaxy_tool_names() {
        let id = "toolshed.g2.bx.psu.edu/repos/devteam/fastqc/fastqc/0.74";
        assert_eq!(galaxy_tool_name(id), "fastqc");
        assert_eq!(container_tool_name(id).as_deref(), Some("fastqc"));
        assert_eq!(
            container_tool_name("toolshed.g2.bx.psu.edu/repos/iuc/rgrnastar/rna_star/2.7.10b")
                .as_deref(),
            Some("star")
        );
        assert_eq!(
            container_tool_name(
                "toolshed.g2.bx.psu.edu/repos/devteam/samtools_sort/samtools_sort/2.0.5"
            )
            .as_deref(),
            Some("samtools")
        );
        assert_eq!(
            container_tool_name("hisat2/2.2.1").as_deref(),
            Some("hisat2")
        );
        assert_eq!(container_tool_name("Cut1"), None);
        assert_eq!(container_tool_name("__UNZIP_COLLECTION__"), None);
    }

    /// nf_to_bl takes a path; includes of relative modules are followed and
    /// their processes kept with the file they came from, conda and all.
    #[test]
    fn nf_follows_includes_and_keeps_conda() {
        let path = workflow_fixture("nextflow/main.nf");
        let parsed = parse_nextflow(&path).unwrap();
        let rec = require_record(&parsed, "t").unwrap();
        let Some(Value::List(procs)) = rec.get("processes") else {
            panic!()
        };
        assert_eq!(procs.len(), 1, "{procs:?}");
        let fastqc = as_record(&procs[0]).unwrap();
        assert_eq!(get_str(fastqc, "name"), Some("FASTQC"));
        assert_eq!(get_str(fastqc, "conda"), Some("bioconda::fastqc=0.12.1"));
        assert!(
            get_str(fastqc, "file")
                .unwrap()
                .ends_with("nextflow/modules/fastqc/main.nf"),
            "{fastqc:?}"
        );
        let Some(Value::List(includes)) = rec.get("includes") else {
            panic!()
        };
        let include = as_record(&includes[0]).unwrap();
        assert!(get_str(include, "file")
            .unwrap()
            .ends_with("modules/fastqc/main.nf"));

        let bl = call_nf_parse_builtin("nf_to_bl", vec![Value::Str(path)]).unwrap();
        let Value::Str(bl) = bl else { panic!() };
        assert_parses(&bl);
        assert!(bl.contains("stage fastqc -> {"), "{bl}");
        assert!(bl.contains("conda: \"bioconda::fastqc=0.12.1\","), "{bl}");
        assert!(
            bl.contains("run: |inputs| tool(\"fastqc\", \"fastqc.sh \\\"${id}\\\" \\\"${fastq_1} ${fastq_2}\\\"\"),"),
            "{bl}"
        );
        assert!(
            bl.contains("# TODO: the script uses Nextflow's inputs"),
            "{bl}"
        );
        assert!(bl.contains("modules/fastqc/main.nf)"), "{bl}");
    }

    #[test]
    fn nf_container_runs_in_its_image() {
        let nf = write_temp_nf(
            r#"
process FASTQC {
    container "${ workflow.containerEngine == 'singularity' && !task.ext.singularity_pull_docker_container ?
        'https://depot.galaxyproject.org/singularity/fastqc:0.12.1--hdfd78af_0' :
        'biocontainers/fastqc:0.12.1--hdfd78af_0' }"

    input:
    path reads

    script:
    """
    fastqc ${reads}
    """
}

process LOCAL {
    script:
    """
    echo hi
    """
}
"#,
        );
        let bl = call_nf_parse_builtin(
            "nf_to_bl",
            vec![Value::Str(nf.path().to_str().unwrap().to_string())],
        )
        .unwrap();
        let Value::Str(bl) = bl else { panic!() };
        assert_parses(&bl);
        assert!(
            bl.contains("run: |inputs| container_run(\"biocontainers/fastqc:0.12.1--hdfd78af_0\", \"fastqc ${reads}\"),"),
            "{bl}"
        );
        assert!(bl.contains("run: |inputs| shell(\"echo hi\"),"), "{bl}");
    }

    #[test]
    fn test_value_to_bl_literal() {
        assert_eq!(
            value_to_bl_literal(&Value::Str("hello".into())),
            "\"hello\""
        );
        assert_eq!(value_to_bl_literal(&Value::Int(42)), "42");
        assert_eq!(value_to_bl_literal(&Value::Bool(true)), "true");
        assert_eq!(value_to_bl_literal(&Value::Nil), "nil");
        assert_eq!(
            value_to_bl_literal(&Value::List((vec![Value::Int(1), Value::Int(2)]).into())),
            "[1, 2]"
        );
    }
}
