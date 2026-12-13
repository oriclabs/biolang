//! Bulk RNA-seq analysis builtins.
//!
//! Functions: parse_salmon, parse_featurecounts, size_factors,
//! filter_low_counts, tpm_matrix, sample_correlation.

use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::line_reader::{columns as columns_of, number, whole, Line, LineReader};
use bl_core::value::{Arity, Table, Value};

// ── Registry ─────────────────────────────────────────────────────────

pub fn rnaseq_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("parse_salmon", Arity::Exact(1)),
        ("parse_featurecounts", Arity::Exact(1)),
        ("size_factors", Arity::Exact(1)),
        ("filter_low_counts", Arity::Range(1, 3)),
        ("tpm_matrix", Arity::Exact(2)),
        ("sample_correlation", Arity::Exact(1)),
    ]
}

pub fn is_rnaseq_builtin(name: &str) -> bool {
    matches!(
        name,
        "parse_salmon"
            | "parse_featurecounts"
            | "size_factors"
            | "filter_low_counts"
            | "tpm_matrix"
            | "sample_correlation"
    )
}

pub fn call_rnaseq_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "parse_salmon" => builtin_parse_salmon(args),
        "parse_featurecounts" => builtin_parse_featurecounts(args),
        "size_factors" => builtin_size_factors(args),
        "filter_low_counts" => builtin_filter_low_counts(args),
        "tpm_matrix" => builtin_tpm_matrix(args),
        "sample_correlation" => builtin_sample_correlation(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown rnaseq builtin '{name}'"),
            None,
        )),
    }
}

// ── Helpers ──────────────────────────────────────────────────────────

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Str"),
            None,
        )),
    }
}

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a Table> {
    match val {
        Value::Table(t) => Ok(t),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Table"),
            None,
        )),
    }
}

fn to_f64(v: &Value) -> f64 {
    match v {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        _ => 0.0,
    }
}

fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len()) as f64;
    if n == 0.0 {
        return 0.0;
    }
    let mean_a = a.iter().sum::<f64>() / n;
    let mean_b = b.iter().sum::<f64>() / n;
    let num: f64 = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (x - mean_a) * (y - mean_b))
        .sum();
    let da: f64 = a.iter().map(|x| (x - mean_a).powi(2)).sum::<f64>().sqrt();
    let db: f64 = b.iter().map(|y| (y - mean_b).powi(2)).sum::<f64>().sqrt();
    if da == 0.0 || db == 0.0 {
        0.0
    } else {
        num / (da * db)
    }
}

fn median(vals: &mut Vec<f64>) -> f64 {
    if vals.is_empty() {
        return 1.0;
    }
    vals.sort_by(|a, b| a.order(b));
    let n = vals.len();
    if n.is_multiple_of(2) {
        (vals[n / 2 - 1] + vals[n / 2]) / 2.0
    } else {
        vals[n / 2]
    }
}

/// The columns of a count table that hold counts: every value a number (or
/// missing), at least one present. parse_featurecounts puts `gene_id` first,
/// and reading it as a sample of zeros threw size_factors, tpm_matrix and
/// sample_correlation off.
fn count_columns(table: &Table) -> Vec<usize> {
    (0..table.columns.len())
        .filter(|&c| {
            if bl_core::bio_rows::names_identifiers(&table.columns[c]) {
                return false;
            }
            let mut numbers = 0;
            for row in table.rows.iter() {
                match row.get(c) {
                    Some(Value::Int(_)) | Some(Value::Float(_)) => numbers += 1,
                    None | Some(Value::Nil) => {}
                    Some(_) => return false,
                }
            }
            numbers > 0
        })
        .collect()
}

/// `count_columns`, or an error naming `func` when there are none.
fn require_count_columns(table: &Table, func: &str) -> Result<Vec<usize>> {
    let columns = count_columns(table);
    if columns.is_empty() && !table.rows.is_empty() {
        return Err(BioLangError::type_error(
            format!("{func}() found no numeric sample columns in the count table"),
            None,
        ));
    }
    Ok(columns)
}

// ── parse_salmon ─────────────────────────────────────────────────────

fn builtin_parse_salmon(args: Vec<Value>) -> Result<Value> {
    let text = require_str(&args[0], "parse_salmon")?;
    let columns = ["name", "length", "eff_length", "tpm", "num_reads"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();

    let rows = LineReader::of_text(text, "parse_salmon").all(|line| {
        if line.trim().is_empty() || line.starts_with("Name\t") || line.starts_with('#') {
            return Ok(Line::Skip);
        }
        let [name, length, effective, tpm, reads] = columns_of(line, 5, "a Salmon table")?;
        // A gene's length, in quant.genes.sf, is a mean and has a fraction.
        Ok(Line::Record(vec![
            Value::Str(name.to_string()),
            number(length, "length")?,
            Value::Float(whole(effective, "effective length")?),
            Value::Float(whole(tpm, "TPM")?),
            Value::Float(whole(reads, "number of reads")?),
        ]))
    })?;
    Ok(Value::Table(Table::new(columns, rows)))
}

// ── parse_featurecounts ──────────────────────────────────────────────

fn builtin_parse_featurecounts(args: Vec<Value>) -> Result<Value> {
    let text = require_str(&args[0], "parse_featurecounts")?;
    let mut columns: Option<Vec<String>> = None;
    let rows = LineReader::of_text(text, "parse_featurecounts").all(|line| {
        if line.trim().is_empty() || line.starts_with('#') {
            return Ok(Line::Skip);
        }
        let fields: Vec<&str> = line.split('\t').collect();
        // The header: Geneid Chr Start End Strand Length, then the samples.
        let Some(columns) = &columns else {
            let names = std::iter::once("gene_id").chain(fields.into_iter().skip(6));
            columns = Some(names.map(String::from).collect());
            return Ok(Line::Skip);
        };
        if fields.len() != columns.len() + 5 {
            return Err(format!(
                "it has {} columns, and the header has {}. The text may be cut short",
                fields.len(),
                columns.len() + 5
            ));
        }
        let mut row = vec![Value::Str(fields[0].to_string())];
        // With --fraction the counts have fractions.
        for (text, sample) in fields[6..].iter().zip(&columns[1..]) {
            row.push(number(text, &format!("count of {sample}"))?);
        }
        Ok(Line::Record(row))
    })?;
    let columns = columns.unwrap_or_else(|| vec!["gene_id".to_string()]);
    Ok(Value::Table(Table::new(columns, rows)))
}

// ── size_factors ─────────────────────────────────────────────────────

fn builtin_size_factors(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "size_factors")?;
    if table.rows.is_empty() || table.columns.is_empty() {
        return Ok(Value::List((vec![]).into()));
    }

    let samples = require_count_columns(table, "size_factors")?;
    let n_genes = table.rows.len();
    let n_samples = samples.len();

    // Build genes × samples f64 matrix, from the count columns only.
    let mat: Vec<Vec<f64>> = table
        .rows
        .iter()
        .map(|row| {
            samples
                .iter()
                .map(|&c| bl_core::bio_rows::known_number(&row[c], "size_factors"))
                .collect()
        })
        .collect::<Result<_>>()?;

    // For each gene, compute geometric mean across samples (skip if any zero)
    let geomeans: Vec<Option<f64>> = (0..n_genes)
        .map(|g| {
            let vals: Vec<f64> = (0..n_samples).map(|s| mat[g][s]).collect();
            if vals.iter().any(|&v| v <= 0.0) {
                None
            } else {
                let log_sum: f64 = vals.iter().map(|v| v.ln()).sum();
                Some((log_sum / n_samples as f64).exp())
            }
        })
        .collect();

    // For each sample, compute ratios then take median
    let factors: Vec<Value> = (0..n_samples)
        .map(|s| {
            let mut ratios: Vec<f64> = (0..n_genes)
                .filter_map(|g| geomeans[g].map(|gm| mat[g][s] / gm))
                .collect();
            Value::Float(median(&mut ratios))
        })
        .collect();

    Ok(Value::List((factors).into()))
}

// ── filter_low_counts ────────────────────────────────────────────────

fn builtin_filter_low_counts(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "filter_low_counts")?.clone();
    let min_count =
        crate::arguments::number_or(args.get(1), 10.0, "filter_low_counts", "min_count")?;
    let min_samples =
        crate::arguments::whole_or(args.get(2), 2, "filter_low_counts", "min_samples")?;

    let samples = count_columns(&table);
    let columns = table.columns.clone();
    let rows = table
        .into_rows()
        .into_iter()
        .filter(|row| {
            let passing = samples
                .iter()
                .filter(|&&c| to_f64(&row[c]) >= min_count)
                .count();
            passing >= min_samples
        })
        .collect();

    Ok(Value::Table(Table::new(columns, rows)))
}

// ── tpm_matrix ───────────────────────────────────────────────────────

fn builtin_tpm_matrix(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "tpm_matrix")?;
    let lengths = match &args[1] {
        Value::List(l) => l
            .iter()
            .enumerate()
            .map(|(i, v)| match to_f64(v) {
                length if length > 0.0 && length.is_finite() => Ok(length),
                _ => Err(BioLangError::type_error(
                    format!("tpm_matrix() gene {} has no length, got {v}", i + 1),
                    None,
                )),
            })
            .collect::<Result<Vec<_>>>()?,
        _ => {
            return Err(BioLangError::type_error(
                "tpm_matrix() lengths must be List",
                None,
            ))
        }
    };

    if table.rows.len() != lengths.len() {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            format!(
                "tpm_matrix(): {} genes but {} lengths",
                table.rows.len(),
                lengths.len()
            ),
            None,
        ));
    }

    let samples = require_count_columns(table, "tpm_matrix")?;
    let n_samples = samples.len();
    let n_genes = table.rows.len();

    // Build RPK matrix: genes × samples
    let rpk: Vec<Vec<f64>> = (0..n_genes)
        .map(|g| {
            let len_kb = lengths[g] / 1000.0;
            samples
                .iter()
                .map(|&c| {
                    Ok(bl_core::bio_rows::known_number(&table.rows[g][c], "tpm_matrix")? / len_kb)
                })
                .collect()
        })
        .collect::<Result<_>>()?;

    // Per sample sum of RPK, then scale to TPM
    let tpm_rows: Vec<Vec<Value>> = {
        let col_sums: Vec<f64> = (0..n_samples)
            .map(|s| (0..n_genes).map(|g| rpk[g][s]).sum::<f64>())
            .collect();

        // Identifier columns (gene_id) are kept as they are.
        (0..n_genes)
            .map(|g| {
                let mut row = table.rows[g].clone();
                for (s, &c) in samples.iter().enumerate() {
                    row[c] = Value::Float(if col_sums[s] == 0.0 {
                        0.0
                    } else {
                        rpk[g][s] / col_sums[s] * 1_000_000.0
                    });
                }
                row
            })
            .collect()
    };

    Ok(Value::Table(Table::new(table.columns.clone(), tpm_rows)))
}

// ── sample_correlation ───────────────────────────────────────────────

fn builtin_sample_correlation(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "sample_correlation")?;
    let samples = require_count_columns(table, "sample_correlation")?;
    let n_genes = table.rows.len();

    // Build columns: genes per sample, log1p-transformed
    let cols: Vec<Vec<f64>> = samples
        .iter()
        .map(|&c| {
            (0..n_genes)
                .map(|g| {
                    let count =
                        bl_core::bio_rows::known_number(&table.rows[g][c], "sample_correlation")?;
                    Ok((count + 1.0).ln())
                })
                .collect()
        })
        .collect::<Result<_>>()?;

    // A square table labelled by the samples' own names, the row's name first.
    let names: Vec<String> = samples.iter().map(|&c| table.columns[c].clone()).collect();
    let mut col_names = vec!["sample".to_string()];
    col_names.extend(names.iter().cloned());
    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let mut row = vec![Value::Str(name.clone())];
        row.extend((0..names.len()).map(|j| Value::Float(pearson(&cols[i], &cols[j]))));
        out_rows.push(row);
    }

    Ok(Value::Table(Table::new(col_names, out_rows)))
}
