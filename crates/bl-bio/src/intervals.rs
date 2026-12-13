use bio_core::interval_ops::overlaps;
use bio_core::{GenomicInterval, Strand};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Returns interval-related builtin registrations.
pub fn interval_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("intersect", Arity::Exact(2)),
        ("merge_intervals", Arity::Exact(1)),
        ("subtract", Arity::Exact(2)),
        ("closest", Arity::Exact(2)),
        ("flank", Arity::Exact(2)),
    ]
}

pub fn is_interval_builtin(name: &str) -> bool {
    matches!(
        name,
        "intersect" | "merge_intervals" | "subtract" | "closest" | "flank"
    )
}

pub fn call_interval_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "intersect" => builtin_intersect(args),
        "merge_intervals" => builtin_merge_intervals(args),
        "subtract" => builtin_subtract(args),
        "closest" => builtin_closest(args),
        "flank" => builtin_flank(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown interval builtin '{name}'"),
            None,
        )),
    }
}

/// Extract (chrom_idx, start_idx, end_idx) from a table with those columns.
fn get_interval_cols(table: &Table, func: &str) -> Result<(usize, usize, usize)> {
    let ci = table
        .col_index("chrom")
        .or_else(|| table.col_index("seqid"));
    let si = table.col_index("start");
    let ei = table.col_index("end");

    match (ci, si, ei) {
        (Some(c), Some(s), Some(e)) => Ok((c, s, e)),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Table with chrom/start/end columns"),
            None,
        )),
    }
}

/// What is suspicious about combining two interval tables, in words a user can
/// act on. Empty when nothing is.
///
/// Two mistakes are caught, both of which otherwise produce a plausible wrong
/// answer instead of an error:
///
/// - one table says `chr1` where the other says `1`, so nothing overlaps;
/// - one table has BED columns and the other GFF columns, whose starts differ
///   by one for the same base.
///
/// The convention is read from the column names the readers produce (`chrom`
/// from `read_bed`, `seqid` from `read_gff`), which survive `filter`, `sort`
/// and `mutate`. A table whose columns were renamed is not judged.
pub fn mismatch_warnings(func: &str, a: &Table, aci: usize, b: &Table, bci: usize) -> Vec<String> {
    let mut warnings = Vec::new();
    let (a_names, b_names) = (names(a, aci), names(b, bci));
    if let Some(warning) = name_mismatch(func, &distinct(&a_names), &distinct(&b_names)) {
        warnings.push(warning);
    }
    let style = |table: &Table, ci: usize| match table.columns[ci].as_str() {
        "chrom" => Some("BED"),
        "seqid" => Some("GFF"),
        _ => None,
    };
    if let (Some(first), Some(second)) = (style(a, aci), style(b, bci)) {
        if first != second {
            warnings.push(format!(
                "{func}(): the first table has {first} columns and the second has {second} columns. BED starts count from 0 and leave the end out; GFF starts count from 1 and include the end, so the same base has a start one apart in the two and overlaps at the edges will be off by one. Put both tables in one convention first (for GFF to BED, subtract 1 from start)."
            ));
        }
    }
    warnings
}

/// The names in a column.
pub fn names(table: &Table, column: usize) -> Vec<Cow<'_, str>> {
    table
        .rows
        .iter()
        .filter_map(|row| row[column].as_name())
        .collect()
}

/// The different names among `names`, for [`name_mismatch`].
pub fn distinct<'a>(names: &'a [Cow<'a, str>]) -> BTreeSet<&'a str> {
    names.iter().map(|name| name.as_ref()).collect()
}

/// See [`bio_core::chrom_names::name_mismatch`].
pub use bio_core::chrom_names::name_mismatch;

/// Raise each warning once per run, through the front end's warning sink.
pub fn warn_once(warnings: Vec<String>) {
    for warning in warnings {
        bl_core::warnings::warn_once(&warning);
    }
}

/// The interval of every row of a table. A row without a usable one is an
/// error: leaving it out would give an answer with rows missing.
fn table_to_intervals(table: &Table, func: &str) -> Result<Vec<GenomicInterval>> {
    let (ci, si, ei) = get_interval_cols(table, func)?;
    table
        .rows
        .iter()
        .enumerate()
        .map(
            |(i, row)| match (row[ci].as_name(), row[si].as_whole(), row[ei].as_whole()) {
                (Some(chrom), Some(start), Some(end)) => Ok(GenomicInterval {
                    chrom: chrom.into_owned(),
                    start,
                    end,
                    strand: Strand::Unknown,
                }),
                _ => Err(BioLangError::type_error(
                    format!(
                        "{func}(): row {} is not an interval: {} is {}, start is {} and end is {}",
                        i + 1,
                        table.columns[ci],
                        row[ci],
                        row[si],
                        row[ei]
                    ),
                    None,
                )),
            },
        )
        .collect()
}

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a Table> {
    match val {
        Value::Table(t) => Ok(t),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Table, got {}", other.type_of()),
            None,
        )),
    }
}

fn intervals_to_table(intervals: Vec<GenomicInterval>) -> Value {
    let columns = vec!["chrom".to_string(), "start".to_string(), "end".to_string()];
    let rows: Vec<Vec<Value>> = intervals
        .into_iter()
        .map(|iv| {
            vec![
                Value::Str(iv.chrom),
                Value::Int(iv.start),
                Value::Int(iv.end),
            ]
        })
        .collect();
    Value::Table(Table::new(columns, rows))
}

// ── intersect(table_a, table_b) ─────────────────────────────────────

fn builtin_intersect(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "intersect")?;
    let b = require_table(&args[1], "intersect")?;
    let (aci, _, _) = get_interval_cols(a, "intersect")?;
    let (bci, _, _) = get_interval_cols(b, "intersect")?;
    warn_once(mismatch_warnings("intersect", a, aci, b, bci));

    let b_intervals = table_to_intervals(b, "intersect")?;
    let rows = a
        .rows
        .iter()
        .zip(table_to_intervals(a, "intersect")?)
        .filter(|(_, iv)| b_intervals.iter().any(|b| overlaps(iv, b)))
        .map(|(row, _)| row.to_vec())
        .collect();
    Ok(Value::Table(Table::new(a.columns.clone(), rows)))
}

// ── merge_intervals(table) ──────────────────────────────────────────

fn builtin_merge_intervals(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "merge_intervals")?;
    let intervals = table_to_intervals(table, "merge_intervals")?;
    let merged = bio_core::interval_ops::merge(&intervals);
    Ok(intervals_to_table(merged))
}

// ── subtract(table_a, table_b) ──────────────────────────────────────

fn builtin_subtract(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "subtract")?;
    let b = require_table(&args[1], "subtract")?;
    let (aci, _, _) = get_interval_cols(a, "subtract")?;
    let (bci, _, _) = get_interval_cols(b, "subtract")?;
    warn_once(mismatch_warnings("subtract", a, aci, b, bci));

    let b_intervals = table_to_intervals(b, "subtract")?;
    let rows = a
        .rows
        .iter()
        .zip(table_to_intervals(a, "subtract")?)
        .filter(|(_, iv)| !b_intervals.iter().any(|b| overlaps(iv, b)))
        .map(|(row, _)| row.to_vec())
        .collect();
    Ok(Value::Table(Table::new(a.columns.clone(), rows)))
}

// ── closest(table_a, table_b) ───────────────────────────────────────

fn builtin_closest(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "closest")?;
    let b = require_table(&args[1], "closest")?;
    let (aci, _, _) = get_interval_cols(a, "closest")?;
    let (bci, _, _) = get_interval_cols(b, "closest")?;
    warn_once(mismatch_warnings("closest", a, aci, b, bci));

    let a_intervals = table_to_intervals(a, "closest")?;
    let b_intervals = table_to_intervals(b, "closest")?;

    let distances = bio_core::interval_ops::closest_distance(&a_intervals, &b_intervals);

    let mut out_cols = a.columns.clone();
    out_cols.push("distance".to_string());
    let rows = a
        .rows
        .iter()
        .zip(distances)
        .map(|(row, (_, distance))| {
            let mut row = row.to_vec();
            row.push(distance.map_or(Value::Nil, Value::Int));
            row
        })
        .collect();
    Ok(Value::Table(Table::new(out_cols, rows)))
}

// ── flank(table, size) ──────────────────────────────────────────────

fn builtin_flank(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "flank")?;
    let size = args[1].as_whole().ok_or_else(|| {
        BioLangError::type_error(
            format!("flank() size must be Int, got {}", args[1].type_of()),
            None,
        )
    })?;
    let intervals = table_to_intervals(table, "flank")?;
    let flank_pairs = bio_core::interval_ops::flanks(&intervals, size, size);

    let columns = vec!["chrom".to_string(), "start".to_string(), "end".to_string()];
    let mut rows: Vec<Vec<Value>> = Vec::new();

    for (up, down) in flank_pairs {
        // Only include upstream flank if it has positive width
        if up.start < up.end {
            rows.push(vec![
                Value::Str(up.chrom),
                Value::Int(up.start),
                Value::Int(up.end),
            ]);
        }
        rows.push(vec![
            Value::Str(down.chrom),
            Value::Int(down.start),
            Value::Int(down.end),
        ]);
    }

    Ok(Value::Table(Table::new(columns, rows)))
}
