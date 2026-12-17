//! ChIP-seq / ATAC-seq analysis builtins.
//!
//! Functions: merge_peaks, consensus_peaks, interval_membership, frip_score,
//! tss_enrichment, peak_annotation.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

// ── Registry ─────────────────────────────────────────────────────────

pub fn chipseq_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("merge_peaks", Arity::Exact(1)),
        ("consensus_peaks", Arity::Range(1, 2)),
        ("interval_membership", Arity::Range(1, 2)),
        ("frip_score", Arity::Exact(2)),
        ("tss_enrichment", Arity::Exact(2)),
        ("peak_annotation", Arity::Exact(2)),
    ]
}

pub fn is_chipseq_builtin(name: &str) -> bool {
    matches!(
        name,
        "merge_peaks"
            | "consensus_peaks"
            | "interval_membership"
            | "frip_score"
            | "tss_enrichment"
            | "peak_annotation"
    )
}

pub fn call_chipseq_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "merge_peaks" => builtin_merge_peaks(args),
        "consensus_peaks" => builtin_consensus_peaks(args),
        "interval_membership" => builtin_interval_membership(args),
        "frip_score" => builtin_frip_score(args),
        "tss_enrichment" => builtin_tss_enrichment(args),
        "peak_annotation" => builtin_peak_annotation(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown chipseq builtin '{name}'"),
            None,
        )),
    }
}

// ── Helpers ──────────────────────────────────────────────────────────

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a Table> {
    match val {
        Value::Table(t) => Ok(t),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Table"),
            None,
        )),
    }
}

fn col_index(table: &Table, name: &str, func: &str) -> Result<usize> {
    table.columns.iter().position(|c| c == name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("{func}(): column '{name}' not found"),
            None,
        )
    })
}

fn to_i64(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        Value::Float(f) => *f as i64,
        _ => 0,
    }
}

/// Extract peaks as (chrom, start, end) from a Table.
fn extract_peaks(table: &Table, func: &str) -> Result<Vec<(String, i64, i64)>> {
    let chrom_col = col_index(table, "chrom", func)?;
    let start_col = col_index(table, "start", func)?;
    let end_col = col_index(table, "end", func)?;

    Ok(table
        .rows
        .iter()
        .map(|row| {
            let chrom = row[chrom_col].as_name().unwrap_or_default().into_owned();
            let start = to_i64(&row[start_col]);
            let end = to_i64(&row[end_col]);
            (chrom, start, end)
        })
        .collect())
}

/// Merge overlapping/adjacent intervals. Input must be sorted by (chrom, start).
fn merge_intervals(mut peaks: Vec<(String, i64, i64)>) -> Vec<(String, i64, i64, i64)> {
    peaks.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut merged: Vec<(String, i64, i64, i64)> = Vec::new();

    for (chrom, start, end) in peaks {
        if let Some(last) = merged.last_mut() {
            if last.0 == chrom && start <= last.2 {
                last.2 = last.2.max(end);
                last.3 += 1;
                continue;
            }
        }
        merged.push((chrom, start, end, 1));
    }
    merged
}

fn merged_to_table(merged: Vec<(String, i64, i64, i64)>) -> Value {
    let columns = ["chrom", "start", "end", "n_merged"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let rows = merged
        .into_iter()
        .map(|(c, s, e, n)| vec![Value::Str(c), Value::Int(s), Value::Int(e), Value::Int(n)])
        .collect();
    Value::Table(Table::new(columns, rows))
}

// ── merge_peaks ──────────────────────────────────────────────────────

fn builtin_merge_peaks(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "merge_peaks")?;
    let peaks = extract_peaks(table, "merge_peaks")?;
    let merged = merge_intervals(peaks);
    Ok(merged_to_table(merged))
}

// ── consensus_peaks ──────────────────────────────────────────────────

fn builtin_consensus_peaks(args: Vec<Value>) -> Result<Value> {
    let tables = match &args[0] {
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Table(t) => Ok(t.clone()),
                _ => Err(BioLangError::type_error(
                    "consensus_peaks() tables must be List<Table>",
                    None,
                )),
            })
            .collect::<Result<Vec<_>>>()?,
        Value::Table(t) => vec![t.clone()],
        _ => {
            return Err(BioLangError::type_error(
                "consensus_peaks() first arg must be List<Table> or Table",
                None,
            ))
        }
    };

    let min_overlap = crate::arguments::whole_or(args.get(1), 2, "consensus_peaks", "min_overlap")?;

    let n_samples = tables.len();

    // Extract once. The old implementation called extract_peaks inside the
    // merged-peak loop and linearly scanned every sample for every output peak,
    // which is quadratic at scATAC scale (hundreds of thousands of peaks).
    let mut peaks_by_sample: Vec<HashMap<String, Vec<(i64, i64)>>> =
        Vec::with_capacity(tables.len());

    // Collect all peaks across all samples and merge.
    let mut all_peaks: Vec<(String, i64, i64)> = Vec::new();
    for table in &tables {
        let peaks = extract_peaks(table, "consensus_peaks")?;
        all_peaks.extend(peaks.iter().cloned());
        let merged_sample = merge_intervals(peaks);
        let mut by_chrom: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
        for (chrom, start, end, _) in merged_sample {
            by_chrom.entry(chrom).or_default().push((start, end));
        }
        peaks_by_sample.push(by_chrom);
    }
    let merged = merge_intervals(all_peaks);

    // For each merged peak, count how many sample tables have a peak overlapping it
    let columns = ["chrom", "start", "end", "n_samples"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();

    let rows: Vec<Vec<Value>> = merged
        .into_iter()
        .filter_map(|(chrom, start, end, _)| {
            let mut count = 0usize;
            for sample in &peaks_by_sample {
                let Some(peaks) = sample.get(&chrom) else {
                    continue;
                };
                // Per-sample intervals are merged and sorted. Only the last
                // interval whose start is before `end` can overlap `start`.
                let position = peaks.partition_point(|&(peak_start, _)| peak_start < end);
                if position > 0 && peaks[position - 1].1 > start {
                    count += 1;
                }
            }
            if count >= min_overlap.min(n_samples) {
                Some(vec![
                    Value::Str(chrom),
                    Value::Int(start),
                    Value::Int(end),
                    Value::Int(count as i64),
                ])
            } else {
                None
            }
        })
        .collect();

    Ok(Value::Table(Table::new(columns, rows)))
}

// ── interval_membership ──────────────────────────────────────────────

/// The intervals of several named tables merged into regions, and which
/// tables have an interval in each: as ChIPpeakAnno's findOverlapsOfPeaks with
/// connectedPeaks = "merge" counts them, a cluster of connected intervals is
/// one region however many it holds. Intervals that overlap join; so do ones
/// that touch, as GRanges' reduce() joins them, unless {touching: false}.
fn builtin_interval_membership(args: Vec<Value>) -> Result<Value> {
    let func = "interval_membership";
    let Value::Record(sets) = &args[0] else {
        return Err(BioLangError::type_error(
            format!(
                "{func}() takes a Record of tables, one per set, such as {{rep1: a, rep2: b}}; got {}",
                args[0].type_of()
            ),
            None,
        ));
    };
    if sets.is_empty() {
        return Err(BioLangError::type_error(
            format!("{func}() needs at least one table"),
            None,
        ));
    }
    let touching = match args.get(1) {
        None | Some(Value::Nil) => true,
        Some(Value::Record(o)) => {
            crate::options::warn_unknown(func, o, &["touching"]);
            match o.get("touching") {
                None => true,
                Some(Value::Bool(b)) => *b,
                Some(other) => {
                    return Err(BioLangError::type_error(
                        format!(
                            "{func}(): touching must be true or false, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            }
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}(): options must be a Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let names: Vec<String> = sets.keys().cloned().collect();
    if let Some(clash) = names
        .iter()
        .find(|n| ["chrom", "start", "end", "n_sets", "n_intervals"].contains(&n.as_str()))
    {
        return Err(BioLangError::type_error(
            format!("{func}(): a set cannot be called '{clash}', a column of the result"),
            None,
        ));
    }
    let mut pooled: Vec<(String, i64, i64, usize)> = Vec::new();
    for (k, (name, value)) in sets.iter().enumerate() {
        let table = require_table(value, &format!("{func}() set '{name}'"))?;
        pooled.extend(
            extract_peaks(table, func)?
                .into_iter()
                .map(|(chrom, start, end)| (chrom, start, end, k)),
        );
    }
    pooled.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    // Half-open coordinates: a next interval touches when it starts where the
    // region ends, and overlaps when it starts before.
    let mut regions: Vec<(String, i64, i64, Vec<bool>, i64)> = Vec::new();
    for (chrom, start, end, k) in pooled {
        if let Some(last) = regions.last_mut() {
            let joins = if touching {
                start <= last.2
            } else {
                start < last.2
            };
            if last.0 == chrom && joins {
                last.2 = last.2.max(end);
                last.3[k] = true;
                last.4 += 1;
                continue;
            }
        }
        let mut members = vec![false; names.len()];
        members[k] = true;
        regions.push((chrom, start, end, members, 1));
    }
    let mut columns = vec!["chrom".to_string(), "start".into(), "end".into()];
    columns.extend(names.iter().cloned());
    columns.extend(["n_sets".to_string(), "n_intervals".into()]);
    let rows = regions
        .into_iter()
        .map(|(chrom, start, end, members, n)| {
            let mut row = vec![Value::Str(chrom), Value::Int(start), Value::Int(end)];
            let sets = members.iter().filter(|m| **m).count();
            row.extend(members.into_iter().map(Value::Bool));
            row.extend([Value::Int(sets as i64), Value::Int(n)]);
            row
        })
        .collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

// ── frip_score ───────────────────────────────────────────────────────

fn builtin_frip_score(args: Vec<Value>) -> Result<Value> {
    let count = |value: &Value, what: &str| -> Result<f64> {
        match value {
            Value::Int(n) if *n >= 0 => Ok(*n as f64),
            Value::Float(f) if *f >= 0.0 => Ok(*f),
            other => Err(BioLangError::type_error(
                format!("frip_score() {what} must be a count of reads, got {other}"),
                None,
            )),
        }
    };
    let reads_in_peaks = count(&args[0], "reads_in_peaks")?;
    let total = count(&args[1], "total_reads")?;
    if total == 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::DivisionByZero,
            "frip_score(): total_reads is 0".to_string(),
            None,
        ));
    }
    if reads_in_peaks > total {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("frip_score(reads_in_peaks, total_reads): {reads_in_peaks} reads in peaks is more than the {total} in all"),
            None,
        ));
    }
    Ok(Value::Float(reads_in_peaks / total))
}

// ── tss_enrichment ───────────────────────────────────────────────────

fn builtin_tss_enrichment(args: Vec<Value>) -> Result<Value> {
    let signal = match &args[0] {
        Value::List(l) => l
            .iter()
            .map(|v| bl_core::bio_rows::known_number(v, "tss_enrichment"))
            .collect::<Result<Vec<_>>>()?,
        _ => {
            return Err(BioLangError::type_error(
                "tss_enrichment() signal_values must be List",
                None,
            ))
        }
    };

    let flank = match &args[1] {
        Value::Int(n) => *n as usize,
        _ => {
            return Err(BioLangError::type_error(
                "tss_enrichment() flank_size must be Int",
                None,
            ))
        }
    };

    let expected_len = 2 * flank + 1;
    if signal.len() < expected_len {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            format!(
                "tss_enrichment(): signal length {} < expected {}",
                signal.len(),
                expected_len
            ),
            None,
        ));
    }

    // The centre is the TSS (position `flank`) and up to 100 positions either
    // side; the background is up to 200 positions at each end. In a short
    // profile both shrink so that they never share a position.
    let half_centre = 100.min(flank / 4);
    let centre = &signal[flank - half_centre..=flank + half_centre];
    let center_mean = centre.iter().sum::<f64>() / centre.len() as f64;

    let flank_size = 200.min(flank / 2).max(1);
    let left: &[f64] = &signal[..flank_size];
    let right: &[f64] = &signal[signal.len() - flank_size..];
    let flank_mean = left.iter().chain(right.iter()).sum::<f64>() / (2 * flank_size) as f64;

    // No background signal: the ratio is infinite, or undefined when the
    // centre is empty too. Neither is an enrichment of 0.
    Ok(Value::Float(center_mean / flank_mean))
}

// ── peak_annotation ──────────────────────────────────────────────────

fn builtin_peak_annotation(args: Vec<Value>) -> Result<Value> {
    let peaks_table = require_table(&args[0], "peak_annotation")?.clone();
    let genes_table = require_table(&args[1], "peak_annotation")?;

    let peak_chrom_col = col_index(&peaks_table, "chrom", "peak_annotation")?;
    let peak_start_col = col_index(&peaks_table, "start", "peak_annotation")?;
    let peak_end_col = col_index(&peaks_table, "end", "peak_annotation")?;

    let gene_chrom_col = col_index(genes_table, "chrom", "peak_annotation")?;
    let gene_tss_col = col_index(genes_table, "tss", "peak_annotation")?;
    let gene_name_col = col_index(genes_table, "gene_name", "peak_annotation")?;

    let mut out_columns = peaks_table.columns.clone();
    out_columns.push("nearest_gene".to_string());
    out_columns.push("dist_to_tss".to_string());

    let rows = peaks_table
        .into_rows()
        .into_iter()
        .map(|mut peak_row| {
            let chrom = peak_row[peak_chrom_col].as_name().unwrap_or_default();
            let peak_mid =
                (to_i64(&peak_row[peak_start_col]) + to_i64(&peak_row[peak_end_col])) / 2;

            let mut nearest_gene = String::from(".");
            let mut min_dist = i64::MAX;

            for gene_row in genes_table.rows.iter() {
                if gene_row[gene_chrom_col].as_name().unwrap_or_default() != chrom {
                    continue;
                }
                let tss = to_i64(&gene_row[gene_tss_col]);
                let dist = (peak_mid - tss).abs();
                if dist < min_dist {
                    min_dist = dist;
                    nearest_gene = gene_row[gene_name_col]
                        .as_name()
                        .map_or(".".into(), |name| name.into_owned());
                }
            }

            peak_row.push(Value::Str(nearest_gene));
            peak_row.push(Value::Int(if min_dist == i64::MAX { -1 } else { min_dist }));
            peak_row
        })
        .collect();

    Ok(Value::Table(Table::new(out_columns, rows)))
}
