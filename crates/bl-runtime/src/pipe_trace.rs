//! What each `|>` step of a run did: how much went in, how much came out and
//! how long it took. Collected only when a front end asks for it by setting
//! `Interpreter::pipe_trace`, so an ordinary run pays one `is_some()` per pipe.

use std::path::PathBuf;
use std::time::Duration;

use bl_core::span::Span;
use bl_core::value::Value;

/// The size of a value passing between two stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipeSize {
    /// A table's rows or a list's items.
    Count(u64),
    /// A stream: nothing has been read yet, so there is nothing to count
    /// without consuming it.
    Stream,
    /// Anything else: a number, a record, a string.
    Other,
}

impl PipeSize {
    pub fn of(value: &Value) -> Self {
        match value {
            Value::Table(table) => PipeSize::Count(table.rows.len() as u64),
            Value::List(items) => PipeSize::Count(items.len() as u64),
            Value::Stream(_) => PipeSize::Stream,
            _ => PipeSize::Other,
        }
    }

    /// The total over two runs of the same stage.
    fn plus(self, other: PipeSize) -> PipeSize {
        match (self, other) {
            (PipeSize::Count(a), PipeSize::Count(b)) => PipeSize::Count(a + b),
            (a, b) if a == b => a,
            _ => PipeSize::Other,
        }
    }
}

/// One `|>` step in the source, with totals over every time it ran.
#[derive(Debug, Clone)]
pub struct PipeStage {
    /// The right-hand side of the `|>`.
    pub span: Span,
    /// The file the stage is written in, when the run has one.
    pub file: Option<PathBuf>,
    pub calls: u64,
    pub rows_in: PipeSize,
    /// Over the calls that returned; a failed call has no output.
    pub rows_out: PipeSize,
    pub elapsed: Duration,
    pub failed: bool,
}

/// Add one execution of the stage at `span` to `stages`, which stay in the
/// order the stages first ran.
pub(crate) fn record(
    stages: &mut Vec<PipeStage>,
    span: Span,
    file: Option<PathBuf>,
    rows_in: PipeSize,
    rows_out: Option<PipeSize>,
    elapsed: Duration,
) {
    if let Some(stage) = stages.iter_mut().find(|s| s.span == span && s.file == file) {
        stage.calls += 1;
        stage.rows_in = stage.rows_in.plus(rows_in);
        match rows_out {
            Some(out) => stage.rows_out = stage.rows_out.plus(out),
            None => stage.failed = true,
        }
        stage.elapsed += elapsed;
        return;
    }
    stages.push(PipeStage {
        span,
        file,
        calls: 1,
        rows_in,
        rows_out: rows_out.unwrap_or(PipeSize::Other),
        elapsed,
        failed: rows_out.is_none(),
    });
}
