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
    /// Times the stage finished, whether it returned or failed.
    pub calls: u64,
    /// Over every call.
    pub rows_in: PipeSize,
    /// Over the calls that returned: a failed call has no output. `None`
    /// when no call has returned.
    pub rows_out: Option<PipeSize>,
    pub elapsed: Duration,
    /// How many of the calls failed.
    pub failures: u64,
}

fn add(total: Option<PipeSize>, one: PipeSize) -> Option<PipeSize> {
    Some(match total {
        Some(total) => total.plus(one),
        None => one,
    })
}

/// The index in `stages` of the stage at `span`, added if this is its first
/// run. Called as a stage starts, so stages are in the order they first
/// started and one that contains others comes before them.
pub(crate) fn enter(stages: &mut Vec<PipeStage>, span: Span, file: Option<PathBuf>) -> usize {
    if let Some(index) = stages.iter().position(|s| s.span == span && s.file == file) {
        return index;
    }
    stages.push(PipeStage {
        span,
        file,
        calls: 0,
        rows_in: PipeSize::Other,
        rows_out: None,
        elapsed: Duration::ZERO,
        failures: 0,
    });
    stages.len() - 1
}

/// Add one finished execution to the stage [`enter`] returned.
pub(crate) fn finish(
    stages: &mut [PipeStage],
    index: usize,
    rows_in: PipeSize,
    rows_out: Option<PipeSize>,
    elapsed: Duration,
) {
    let Some(stage) = stages.get_mut(index) else {
        return;
    };
    stage.rows_in = if stage.calls == 0 {
        rows_in
    } else {
        stage.rows_in.plus(rows_in)
    };
    stage.calls += 1;
    match rows_out {
        Some(out) => stage.rows_out = add(stage.rows_out, out),
        None => stage.failures += 1,
    }
    stage.elapsed += elapsed;
}
