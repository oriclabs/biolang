//! The table `bl run --trace` prints: one line per `|>` stage with what went
//! in, what came out and how long it took.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bl_runtime::pipe_trace::{PipeSize, PipeStage};

use crate::events::LineIndex;

/// A stage's source on one line, cut to fit the column.
fn snippet(source: &str, start: usize, end: usize) -> String {
    let text = source.get(start..end.min(source.len())).unwrap_or("");
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 44 {
        let cut: String = flat.chars().take(43).collect();
        format!("{cut}…")
    } else {
        flat
    }
}

fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn size(size: PipeSize) -> String {
    match size {
        PipeSize::Count(n) => grouped(n),
        PipeSize::Stream => "stream".to_string(),
        PipeSize::Other => "-".to_string(),
    }
}

fn duration(seconds: f64) -> String {
    if seconds >= 1.0 {
        format!("{seconds:.2} s")
    } else if seconds >= 0.001 {
        format!("{:.0} ms", seconds * 1000.0)
    } else {
        format!("{:.2} ms", seconds * 1000.0)
    }
}

struct Line {
    place: String,
    stage: String,
    line: usize,
    file: Option<String>,
}

/// Where each stage is written and what it says. Stages inside an imported
/// file are read from that file and carry its name.
fn locate(stages: &[PipeStage], main_path: &Path, main_source: &str) -> Vec<Line> {
    let main = std::fs::canonicalize(main_path).unwrap_or_else(|_| main_path.to_path_buf());
    let mut sources: HashMap<PathBuf, (String, LineIndex)> = HashMap::new();
    let main_lines = LineIndex::new(main_source);
    stages
        .iter()
        .map(|stage| match &stage.file {
            Some(file) if *file != main => {
                let (source, lines) = sources.entry(file.clone()).or_insert_with(|| {
                    let source = std::fs::read_to_string(file).unwrap_or_default();
                    let lines = LineIndex::new(&source);
                    (source, lines)
                });
                let name = file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let line = lines.line_of(stage.span.start);
                Line {
                    place: format!("{name}:{line}"),
                    stage: snippet(source, stage.span.start, stage.span.end),
                    line,
                    file: Some(file.to_string_lossy().into_owned()),
                }
            }
            _ => {
                let line = main_lines.line_of(stage.span.start);
                Line {
                    place: line.to_string(),
                    stage: snippet(main_source, stage.span.start, stage.span.end),
                    line,
                    file: None,
                }
            }
        })
        .collect()
}

/// Print the trace to stderr, after the script's own output.
pub fn print(stages: &[PipeStage], main_path: &Path, main_source: &str) {
    if stages.is_empty() {
        eprintln!("\nPipe trace: no |> stage ran.");
        return;
    }
    let lines = locate(stages, main_path, main_source);
    let repeated = stages.iter().any(|s| s.calls > 1);
    let place = lines
        .iter()
        .map(|l| l.place.len())
        .max()
        .unwrap_or(4)
        .max(4);
    let stage = lines
        .iter()
        .map(|l| l.stage.chars().count())
        .max()
        .unwrap_or(5)
        .max(5);
    let ins: Vec<String> = stages.iter().map(|s| size(s.rows_in)).collect();
    let outs: Vec<String> = stages
        .iter()
        .map(|s| {
            // No run returned, so there is no output to total.
            match s.rows_out {
                Some(out) => size(out),
                None => "failed".to_string(),
            }
        })
        .collect();
    let win = ins.iter().map(|s| s.len()).max().unwrap_or(2).max(2);
    let wout = outs.iter().map(|s| s.len()).max().unwrap_or(3).max(3);

    eprintln!("\nPipe trace");
    let calls_head = if repeated {
        format!("  {:>6}", "runs")
    } else {
        String::new()
    };
    eprintln!(
        "  {:>place$}  {:<stage$}  {:>win$}  {:>wout$}  {:>9}{calls_head}",
        "line", "stage", "in", "out", "time"
    );
    // The first stage that was handed rows and passed none on is where an
    // empty result came from; everything after it only inherits the nothing.
    let emptied = stages.iter().position(|s| {
        matches!(s.rows_in, PipeSize::Count(n) if n > 0)
            && s.rows_out == Some(PipeSize::Count(0))
            && s.failures == 0
    });
    for (i, (s, l)) in stages.iter().zip(&lines).enumerate() {
        let calls = if repeated {
            format!("  {:>6}", grouped(s.calls))
        } else {
            String::new()
        };
        let failed_runs;
        let note = if Some(i) == emptied {
            "  <- nothing left after this stage"
        } else if s.failures > 0 && s.calls > 1 {
            failed_runs = format!(
                "  <- failed on {} of {} runs",
                grouped(s.failures),
                grouped(s.calls)
            );
            failed_runs.as_str()
        } else {
            ""
        };
        eprintln!(
            "  {:>place$}  {:<stage$}  {:>win$}  {:>wout$}  {:>9}{calls}{note}",
            l.place,
            l.stage,
            ins[i],
            outs[i],
            duration(s.elapsed.as_secs_f64()),
        );
    }
    if repeated {
        eprintln!("  A stage that ran more than once shows totals over its runs.");
    }
    if stages
        .iter()
        .any(|s| s.rows_in == PipeSize::Stream || s.rows_out == Some(PipeSize::Stream))
    {
        eprintln!("  A stream is read as it is used: its rows are not counted, and its time is charged to the stage that reads it.");
    }
}

/// The same facts as events, for an editor to place beside each stage.
pub fn emit(stages: &[PipeStage], main_path: &Path, main_source: &str) {
    let count = |size: PipeSize| match size {
        PipeSize::Count(n) => serde_json::json!(n),
        PipeSize::Stream => serde_json::json!("stream"),
        PipeSize::Other => serde_json::Value::Null,
    };
    for (s, l) in stages.iter().zip(locate(stages, main_path, main_source)) {
        crate::events::emit(serde_json::json!({
            "protocol": "biolang.events/v1",
            "event": "pipe_stage",
            "file": l.file,
            "line": l.line,
            "stage": l.stage,
            "runs": s.calls,
            "rows_in": count(s.rows_in),
            "rows_out": s.rows_out.map(count).unwrap_or(serde_json::Value::Null),
            "elapsed_ms": s.elapsed.as_secs_f64() * 1000.0,
            "failed": s.failures > 0,
            "failed_runs": s.failures,
        }));
    }
}
