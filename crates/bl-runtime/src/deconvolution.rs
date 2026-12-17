//! Cell-type deconvolution builtins.
//!
//! Functions: nnls, deconvolve, marker_score, estimate_purity,
//! cell_type_correlation.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

// ── Registry ─────────────────────────────────────────────────────────

pub fn deconvolution_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("nnls", Arity::Exact(2)),
        ("deconvolve", Arity::Exact(2)),
        ("marker_score", Arity::Exact(2)),
        ("estimate_purity", Arity::Exact(2)),
        ("cell_type_correlation", Arity::Exact(1)),
    ]
}

pub fn is_deconvolution_builtin(name: &str) -> bool {
    matches!(
        name,
        "nnls" | "deconvolve" | "marker_score" | "estimate_purity" | "cell_type_correlation"
    )
}

pub fn call_deconvolution_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "nnls" => builtin_nnls(args),
        "deconvolve" => builtin_deconvolve(args),
        "marker_score" => builtin_marker_score(args),
        "estimate_purity" => builtin_estimate_purity(args),
        "cell_type_correlation" => builtin_cell_type_correlation(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown deconvolution builtin '{name}'"),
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

/// A number as a Float; anything else is missing.
fn float_or_nil(v: &Value) -> Value {
    match v {
        Value::Float(f) => Value::Float(*f),
        Value::Int(n) => Value::Float(*n as f64),
        _ => Value::Nil,
    }
}

fn require_float_list(val: &Value, func: &str) -> Result<Vec<f64>> {
    match val {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Float(f) => Ok(*f),
                Value::Int(n) => Ok(*n as f64),
                _ => Err(BioLangError::type_error(
                    format!("{func}() list must contain numbers"),
                    None,
                )),
            })
            .collect(),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires a List of numbers"),
            None,
        )),
    }
}

/// Extract column j from a Table as Vec<f64>.

/// Pearson correlation between two equal-length slices.
fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    if n == 0.0 {
        return f64::NAN;
    }
    let ma = a.iter().sum::<f64>() / n;
    let mb = b.iter().sum::<f64>() / n;
    let num: f64 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let da: f64 = a.iter().map(|x| (x - ma).powi(2)).sum::<f64>().sqrt();
    let db: f64 = b.iter().map(|y| (y - mb).powi(2)).sum::<f64>().sqrt();
    // A cell type whose fraction never changes has no correlation.
    if da == 0.0 || db == 0.0 {
        f64::NAN
    } else {
        num / (da * db)
    }
}

// ── nnls ─────────────────────────────────────────────────────────────

/// The numeric columns of a table: the samples of a mixture, or the cell
/// types of a reference. A column of names (gene, cell_type) is not data.
fn numeric_columns(table: &Table) -> Vec<usize> {
    (0..table.columns.len())
        .filter(|&c| {
            !table
                .rows
                .iter()
                .any(|row| matches!(row.get(c), Some(Value::Str(_))))
        })
        .collect()
}

/// One numeric column as numbers. A missing value is an error: read as 0 it
/// would be fitted as a gene with no expression.
fn numeric_column(table: &Table, col: usize, func: &str) -> Result<Vec<f64>> {
    table
        .rows
        .iter()
        .map(|row| match row.get(col) {
            Some(Value::Float(f)) if !f.is_nan() => Ok(*f),
            Some(Value::Int(n)) => Ok(*n as f64),
            _ => Err(BioLangError::type_error(
                format!(
                    "{func}(): column '{}' has a missing value",
                    table.columns[col]
                ),
                None,
            )),
        })
        .collect()
}

/// A table restricted to some of its columns.
fn select_columns(table: &Table, cols: &[usize]) -> Table {
    Table::new(
        cols.iter().map(|&c| table.columns[c].clone()).collect(),
        table
            .rows
            .iter()
            .map(|row| cols.iter().map(|&c| row[c].clone()).collect())
            .collect(),
    )
}

/// Non-negative least squares by coordinate descent.
/// reference: Table with rows = genes, columns = cell types.
/// mixture: List<Float> with one value per gene (row).
fn nnls_solve(mixture: &[f64], reference: &Table, func: &str) -> Result<Vec<f64>> {
    let n_genes = mixture.len();
    let n_types = reference.columns.len();

    // Build A matrix: A[gene][type] = reference.rows[gene][type_col]
    // A is n_genes × n_types
    let a: Vec<Vec<f64>> = (0..n_genes)
        .map(|g| {
            (0..n_types)
                .map(|t| match reference.rows.get(g).and_then(|row| row.get(t)) {
                    Some(value) => bl_core::bio_rows::known_cell(value, func),
                    None => Ok(0.0),
                })
                .collect()
        })
        .collect::<Result<_>>()?;

    // Precompute AᵀA and Aᵀb
    let mut ata = vec![vec![0.0f64; n_types]; n_types];
    let mut atb = vec![0.0f64; n_types];
    for g in 0..n_genes {
        for i in 0..n_types {
            atb[i] += a[g][i] * mixture[g];
            for j in 0..n_types {
                ata[i][j] += a[g][i] * a[g][j];
            }
        }
    }

    // Coordinate descent on the normal equations: each coefficient in turn
    // is set to its best non-negative value given the others. Unlike a fixed
    // gradient step this does not depend on the units of the data, and it
    // runs until the answer stops moving.
    let mut x = vec![0.0f64; n_types];
    for _ in 0..100_000 {
        let mut largest_change = 0.0f64;
        let mut largest_value = 0.0f64;
        for i in 0..n_types {
            if ata[i][i] <= 0.0 {
                continue;
            }
            let mut rest = atb[i];
            for j in 0..n_types {
                if j != i {
                    rest -= ata[i][j] * x[j];
                }
            }
            let updated = (rest / ata[i][i]).max(0.0);
            largest_change = largest_change.max((updated - x[i]).abs());
            largest_value = largest_value.max(updated.abs());
            x[i] = updated;
        }
        if largest_change <= 1e-14 * largest_value.max(f64::MIN_POSITIVE) {
            break;
        }
    }

    // Normalize to sum 1
    let total: f64 = x.iter().sum();
    if total > 0.0 {
        x.iter_mut().for_each(|v| *v /= total);
    }
    Ok(x)
}

fn builtin_nnls(args: Vec<Value>) -> Result<Value> {
    let mixture = require_float_list(&args[0], "nnls")?;
    let reference = require_table(&args[1], "nnls")?;

    if mixture.len() != reference.rows.len() {
        return Err(BioLangError::type_error(
            format!(
                "nnls(): the mixture has {} genes and the reference {}; they must list the same genes in the same order",
                mixture.len(),
                reference.rows.len()
            ),
            None,
        ));
    }
    // As in deconvolve(): a column of names (gene) is not a cell type.
    let type_cols = numeric_columns(reference);
    for &c in &type_cols {
        numeric_column(reference, c, "nnls")?;
    }
    let fracs = nnls_solve(&mixture, &select_columns(reference, &type_cols), "nnls")?;
    Ok(Value::List(
        fracs
            .into_iter()
            .map(Value::Float)
            .collect::<Vec<_>>()
            .into(),
    ))
}

// ── deconvolve ───────────────────────────────────────────────────────

fn builtin_deconvolve(args: Vec<Value>) -> Result<Value> {
    let bulk = require_table(&args[0], "deconvolve")?;
    let reference = require_table(&args[1], "deconvolve")?;

    let sample_cols = numeric_columns(bulk);
    let type_cols = numeric_columns(reference);
    if bulk.rows.len() != reference.rows.len() {
        return Err(BioLangError::type_error(
            format!(
                "deconvolve(): the mixture has {} genes and the reference {}; they must list the same genes in the same order",
                bulk.rows.len(),
                reference.rows.len()
            ),
            None,
        ));
    }
    for &c in &type_cols {
        numeric_column(reference, c, "deconvolve")?;
    }
    let reference_matrix = select_columns(reference, &type_cols);

    // One row per cell type, named in `cell_type`, one column per sample.
    let mut result_rows: Vec<Vec<Value>> = type_cols
        .iter()
        .map(|&c| vec![Value::Str(reference.columns[c].clone())])
        .collect();
    for &s in &sample_cols {
        let mixture = numeric_column(bulk, s, "deconvolve")?;
        for (t, fraction) in nnls_solve(&mixture, &reference_matrix, "deconvolve")?
            .into_iter()
            .enumerate()
        {
            result_rows[t].push(Value::Float(fraction));
        }
    }

    let mut columns = vec!["cell_type".to_string()];
    columns.extend(sample_cols.iter().map(|&s| bulk.columns[s].clone()));
    Ok(Value::Table(Table::new(columns, result_rows)))
}

// ── marker_score ─────────────────────────────────────────────────────

fn builtin_marker_score(args: Vec<Value>) -> Result<Value> {
    let bulk = require_table(&args[0], "marker_score")?;
    let markers = match &args[1] {
        Value::Record(r) => r,
        _ => {
            return Err(BioLangError::type_error(
                "marker_score() markers must be Record",
                None,
            ))
        }
    };

    // bulk: one row per gene, a `gene` column of names, one column per sample.
    let gene_col = bulk
        .columns
        .iter()
        .position(|c| c == "gene")
        .ok_or_else(|| {
            BioLangError::type_error(
                "marker_score() needs a 'gene' column naming each row of the expression table",
                None,
            )
        })?;
    let gene_row: HashMap<String, usize> = bulk
        .rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| match &row[gene_col] {
            Value::Str(name) => Some((name.clone(), i)),
            _ => None,
        })
        .collect();
    let sample_cols: Vec<usize> = (0..bulk.columns.len()).filter(|&c| c != gene_col).collect();

    let mut cell_types: Vec<String> = markers.keys().cloned().collect();
    cell_types.sort();

    let mut result_rows: Vec<Vec<Value>> = Vec::new();
    for ct in &cell_types {
        let marker_genes: Vec<String> = match markers.get(ct) {
            Some(Value::List(l)) => l
                .iter()
                .filter_map(|v| match v {
                    Value::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        if marker_genes.is_empty() {
            return Err(BioLangError::type_error(
                format!("marker_score() has no marker genes for '{ct}'"),
                None,
            ));
        }
        // The score is the mean expression of the cell type's markers in each
        // sample. A marker missing from the table is an error: leaving it out
        // would change what the score means without saying so.
        let mut scores = vec![0.0f64; sample_cols.len()];
        for gene in &marker_genes {
            let row = *gene_row.get(gene).ok_or_else(|| {
                BioLangError::type_error(
                    format!("marker_score(): marker gene '{gene}' for '{ct}' is not in the expression table"),
                    None,
                )
            })?;
            for (s, &col) in sample_cols.iter().enumerate() {
                match &bulk.rows[row][col] {
                    Value::Float(v) if !v.is_nan() => scores[s] += *v,
                    Value::Int(v) => scores[s] += *v as f64,
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("marker_score(): gene '{gene}' has a missing or non-numeric value in column '{}'", bulk.columns[col]),
                            None,
                        ))
                    }
                }
            }
        }
        let mut row = vec![Value::Str(ct.clone())];
        row.extend(
            scores
                .iter()
                .map(|s| Value::Float(s / marker_genes.len() as f64)),
        );
        result_rows.push(row);
    }

    let mut columns = vec!["cell_type".to_string()];
    columns.extend(sample_cols.iter().map(|&c| bulk.columns[c].clone()));
    Ok(Value::Table(Table::new(columns, result_rows)))
}

// ── estimate_purity ───────────────────────────────────────────────────

fn builtin_estimate_purity(args: Vec<Value>) -> Result<Value> {
    let fractions = require_table(&args[0], "estimate_purity")?;
    let tumor_col = match &args[1] {
        Value::Str(s) => s.clone(),
        _ => {
            return Err(BioLangError::type_error(
                "estimate_purity() tumor_col must be Str",
                None,
            ))
        }
    };

    // fractions: rows = cell types (as rows), columns = samples
    // Find the row whose cell-type name matches tumor_col
    // Actually fractions table doesn't embed row labels — use column index trick:
    // Try finding tumor_col in the *columns* of fractions (samples as columns with row = cell types)
    // Since our deconvolve returns rows=cell types, cols=samples, we don't embed cell type names
    // Return all values in the matching row index by checking if nrows matches
    // Simpler: find tumor_col in fractions.columns as a sample name — that is purity for that sample
    // Or: treat fractions as rows=cell types indexed by position, user picks row by name via marker
    // Best approach: if fractions has a "cell_type" column, find the tumor row there;
    // otherwise fall back to returning list of 1.0

    // Look for a "cell_type" or first-string column
    let ct_col_idx = fractions.columns.iter().position(|c| c == "cell_type");

    if let Some(ct_idx) = ct_col_idx {
        for row in fractions.rows.iter() {
            if let Value::Str(name) = &row[ct_idx] {
                if name == &tumor_col {
                    let vals: Vec<Value> = row
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != ct_idx)
                        .map(|(_, v)| float_or_nil(v))
                        .collect();
                    return Ok(Value::List((vals).into()));
                }
            }
        }
        return Err(BioLangError::type_error(
            format!("estimate_purity(): no cell type named '{tumor_col}' in the cell_type column"),
            None,
        ));
    }

    // No cell_type column: check if tumor_col is a column name (sample column)
    if let Some(col_idx) = fractions.columns.iter().position(|c| c == &tumor_col) {
        let vals: Vec<Value> = fractions
            .rows
            .iter()
            .map(|r| float_or_nil(&r[col_idx]))
            .collect();
        return Ok(Value::List((vals).into()));
    }

    Err(BioLangError::type_error(
        format!("estimate_purity(): no cell type or column named '{tumor_col}'"),
        None,
    ))
}

// ── cell_type_correlation ─────────────────────────────────────────────

fn builtin_cell_type_correlation(args: Vec<Value>) -> Result<Value> {
    let fractions = require_table(&args[0], "cell_type_correlation")?;

    let n_types = fractions.rows.len();
    let label_col = fractions.columns.iter().position(|c| c == "cell_type");
    let sample_cols = numeric_columns(fractions);

    // Build vectors per cell type
    let mut vecs: Vec<Vec<f64>> = vec![Vec::new(); n_types];
    for &c in &sample_cols {
        for (t, value) in numeric_column(fractions, c, "cell_type_correlation")?
            .into_iter()
            .enumerate()
        {
            vecs[t].push(value);
        }
    }

    // Compute pairwise Pearson
    // With a cell_type column (as deconvolve returns) the matrix is labelled
    // by cell type on both sides; without one the types are numbered.
    let names: Vec<String> = (0..n_types)
        .map(|i| match label_col.map(|c| &fractions.rows[i][c]) {
            Some(Value::Str(name)) => name.clone(),
            _ => format!("type_{i}"),
        })
        .collect();
    let mut col_names: Vec<String> = Vec::new();
    if label_col.is_some() {
        col_names.push("cell_type".to_string());
    }
    col_names.extend(names.iter().cloned());
    let rows: Vec<Vec<Value>> = (0..n_types)
        .map(|i| {
            let mut row = Vec::new();
            if label_col.is_some() {
                row.push(Value::Str(names[i].clone()));
            }
            row.extend((0..n_types).map(|j| Value::Float(pearson(&vecs[i], &vecs[j]))));
            row
        })
        .collect();

    Ok(Value::Table(Table::new(col_names, rows)))
}
