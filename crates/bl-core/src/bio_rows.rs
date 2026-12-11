//! Rows of the bio formats, built the same way by the native readers, the
//! browser readers and anything that turns a value back into a record.

use crate::value::{RecordMap, Value};

/// The fields of a SAM/BAM record as the readers give them: the eleven SAM
/// columns, then what the flag and CIGAR say. `aligned_read()` values answer
/// to the same names, so code reading `r.is_mapped` or `r.end_pos` works on
/// a row of `read_bam`, a record streamed by `bam()` and an AlignedRead.
pub const ALIGNED_READ_FIELDS: [&str; 29] = [
    "qname",
    "flag",
    "rname",
    "pos",
    "mapq",
    "cigar",
    "rnext",
    "pnext",
    "tlen",
    "seq",
    "qual",
    "is_paired",
    "is_proper_pair",
    "is_mapped",
    "is_unmapped",
    "is_reverse",
    "is_mate_unmapped",
    "is_mate_reverse",
    "is_read1",
    "is_read2",
    "is_secondary",
    "is_qc_fail",
    "is_duplicate",
    "is_supplementary",
    "is_primary",
    "aligned_length",
    "query_length",
    "end_pos",
    "interval",
];

/// One read's values in [`ALIGNED_READ_FIELDS`] order. `seq` and `qual` are
/// the text as the file has it, `*` when absent.
pub fn aligned_read_row(read: &bio_core::AlignedRead) -> Vec<Value> {
    let star = |s: &str| {
        if s.is_empty() {
            "*".to_string()
        } else {
            s.to_string()
        }
    };
    vec![
        Value::Str(read.qname.clone()),
        Value::Int(i64::from(read.flag)),
        Value::Str(read.rname.clone()),
        Value::Int(read.pos),
        Value::Int(i64::from(read.mapq)),
        Value::Str(read.cigar.clone()),
        Value::Str(read.rnext.clone()),
        Value::Int(read.pnext),
        Value::Int(read.tlen),
        Value::Str(star(&read.seq)),
        Value::Str(star(&read.qual)),
        Value::Bool(read.is_paired()),
        Value::Bool(read.is_proper_pair()),
        Value::Bool(read.is_mapped()),
        Value::Bool(read.is_unmapped()),
        Value::Bool(read.is_reverse()),
        Value::Bool(read.is_mate_unmapped()),
        Value::Bool(read.is_mate_reverse()),
        Value::Bool(read.is_read1()),
        Value::Bool(read.is_read2()),
        Value::Bool(read.is_secondary()),
        Value::Bool(read.is_qc_fail()),
        Value::Bool(read.is_duplicate()),
        Value::Bool(read.is_supplementary()),
        Value::Bool(read.is_primary()),
        Value::Int(read.aligned_length()),
        Value::Int(read.query_length()),
        Value::Int(read.end_pos()),
        Value::Interval(read.to_interval()),
    ]
}

/// One read as a record with [`ALIGNED_READ_FIELDS`].
pub fn aligned_read_record(read: &bio_core::AlignedRead) -> RecordMap {
    ALIGNED_READ_FIELDS
        .iter()
        .map(|name| name.to_string())
        .zip(aligned_read_row(read))
        .collect()
}

/// The twelve BED columns, under the names the readers give them and
/// `write_bed` reads back.
pub const BED_COLUMNS: [&str; 12] = [
    "chrom",
    "start",
    "end",
    "name",
    "score",
    "strand",
    "thick_start",
    "thick_end",
    "item_rgb",
    "block_count",
    "block_sizes",
    "block_starts",
];

/// The name of BED column `i` (0-based): one of [`BED_COLUMNS`], or `col13`,
/// `col14`, ... for the extra columns of a BED12+N file.
pub fn bed_column_name(i: usize) -> String {
    match BED_COLUMNS.get(i) {
        Some(name) => name.to_string(),
        None => format!("col{}", i + 1),
    }
}

/// One BED line as values: chrom, start and end, then as many of the other
/// columns as the line has. The positions and the block count are Int (text
/// that is not a number stays text), the score a number (`.` is nil);
/// `item_rgb`, `block_sizes` and `block_starts` stay text as the file has
/// them (`255,0,0`, `10,20,`). `None` for a line with fewer than three
/// columns.
pub fn bed_values(line: &str) -> Option<Vec<Value>> {
    let int = |s: &str| {
        s.parse::<i64>()
            .map(Value::Int)
            .unwrap_or_else(|_| Value::Str(s.to_string()))
    };
    let number = |s: &str| {
        if s == "." {
            Value::Nil
        } else if let Ok(n) = s.parse::<i64>() {
            Value::Int(n)
        } else if let Ok(f) = s.parse::<f64>() {
            Value::Float(f)
        } else {
            Value::Str(s.to_string())
        }
    };
    let mut row = Vec::with_capacity(12);
    for (i, field) in line.split('\t').enumerate() {
        row.push(match i {
            1 | 2 | 6 | 7 | 9 => int(field),
            4 => number(field),
            _ => Value::Str(field.to_string()),
        });
    }
    (row.len() >= 3).then_some(row)
}
