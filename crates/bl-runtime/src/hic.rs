//! Hi-C chromatin conformation analysis builtins.
//!
//! Functions: ice_normalize, insulation_score, tad_boundaries, distance_decay, expected_contacts.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};

// ── Registry ─────────────────────────────────────────────────────────

pub fn hic_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("ice_normalize", Arity::Exact(1)),
        ("insulation_score", Arity::Exact(2)),
        ("tad_boundaries", Arity::Exact(2)),
        ("distance_decay", Arity::Exact(1)),
        ("expected_contacts", Arity::Exact(1)),
    ]
}

pub fn is_hic_builtin(name: &str) -> bool {
    matches!(
        name,
        "ice_normalize"
            | "insulation_score"
            | "tad_boundaries"
            | "distance_decay"
            | "expected_contacts"
    )
}

pub fn call_hic_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "ice_normalize" => builtin_ice_normalize(args),
        "insulation_score" => builtin_insulation_score(args),
        "tad_boundaries" => builtin_tad_boundaries(args),
        "distance_decay" => builtin_distance_decay(args),
        "expected_contacts" => builtin_expected_contacts(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown hic builtin '{name}'"),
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

/// Extract the contact matrix as Vec<Vec<f64>> from a square Table.
fn table_to_matrix(table: &Table, func: &str) -> Result<Vec<Vec<f64>>> {
    table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|v| bl_core::bio_rows::known_number(v, func))
                .collect()
        })
        .collect()
}

fn matrix_to_table(mat: Vec<Vec<f64>>, col_names: Vec<String>) -> Value {
    let rows: Vec<Vec<Value>> = mat
        .into_iter()
        .map(|row| row.into_iter().map(Value::Float).collect())
        .collect();
    Value::Table(Table::new(col_names, rows))
}

// ── ice_normalize ─────────────────────────────────────────────────────

fn builtin_ice_normalize(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "ice_normalize")?;
    let col_names = table.columns.clone();
    let n = table.rows.len();

    if n == 0 {
        return Ok(Value::Table(table.clone()));
    }

    let mut mat: Vec<Vec<f64>> = table_to_matrix(table, "ice_normalize")?;

    // Identify zero rows/cols (masked)
    let row_sum_initial: Vec<f64> = mat.iter().map(|r| r.iter().sum()).collect();
    let masked: Vec<bool> = row_sum_initial.iter().map(|&s| s == 0.0).collect();

    for _ in 0..30 {
        // Row normalisation
        for i in 0..n {
            if masked[i] {
                continue;
            }
            let row_sum: f64 = mat[i].iter().sum();
            if row_sum > 0.0 {
                for j in 0..mat[i].len().min(n) {
                    mat[i][j] /= row_sum;
                }
            }
        }
        // Column normalisation
        for j in 0..n {
            if masked[j] {
                continue;
            }
            let col_sum: f64 = mat
                .iter()
                .map(|r| if j < r.len() { r[j] } else { 0.0 })
                .sum();
            if col_sum > 0.0 {
                for i in 0..n {
                    if j < mat[i].len() {
                        mat[i][j] /= col_sum;
                    }
                }
            }
        }
    }

    Ok(matrix_to_table(mat, col_names))
}

// ── insulation_score ─────────────────────────────────────────────────

fn builtin_insulation_score(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "insulation_score")?;
    let window = match &args[1] {
        Value::Int(n) => *n as usize,
        Value::Float(f) => *f as usize,
        _ => {
            return Err(BioLangError::type_error(
                "insulation_score() window must be Int",
                None,
            ))
        }
    };

    let mat = table_to_matrix(table, "insulation_score")?;
    let n = mat.len();
    if n == 0 {
        return Ok(Value::List((vec![]).into()));
    }

    // The diamond for bin i is the contacts between the `window` bins before
    // it and the `window` bins from it onward. It exists only where both
    // sides fit inside the matrix.
    let mut diamond_sums: Vec<Option<f64>> = vec![None; n];
    for (i, slot) in diamond_sums.iter_mut().enumerate() {
        if window == 0 || i < window || i + window > n {
            continue;
        }
        let mut s = 0.0;
        for row in mat.iter().take(i).skip(i - window) {
            for value in row.iter().take(i + window).skip(i) {
                s += value;
            }
        }
        *slot = Some(s);
    }

    let computed: Vec<f64> = diamond_sums.iter().flatten().copied().collect();
    let mean_diamond = if computed.is_empty() {
        f64::NAN
    } else {
        computed.iter().sum::<f64>() / computed.len() as f64
    };

    // log2 of each diamond over the mean diamond: negative at a boundary.
    // A bin with no diamond is nil; a diamond with no contacts is -inf.
    let scores: Vec<Value> = diamond_sums
        .iter()
        .map(|sum| match sum {
            None => Value::Nil,
            Some(s) => Value::Float((s / mean_diamond).log2()),
        })
        .collect();

    Ok(Value::List((scores).into()))
}

// ── tad_boundaries ───────────────────────────────────────────────────

fn builtin_tad_boundaries(args: Vec<Value>) -> Result<Value> {
    // A bin with no score (nil from insulation_score) cannot be a minimum
    // or stand beside one; as NaN every comparison with it is false.
    let scores: Vec<f64> = match &args[0] {
        Value::List(l) => l
            .iter()
            .map(|v| {
                if matches!(v, Value::Nil) {
                    Ok(f64::NAN)
                } else {
                    bl_core::bio_rows::known_number(v, "tad_boundaries")
                }
            })
            .collect::<Result<_>>()?,
        _ => {
            return Err(BioLangError::type_error(
                "tad_boundaries() scores must be List",
                None,
            ))
        }
    };
    let min_delta = bl_core::bio_rows::known_number(&args[1], "tad_boundaries")?;

    let n = scores.len();
    let mut boundaries: Vec<Value> = Vec::new();

    for i in 1..(n.saturating_sub(1)) {
        let prev = scores[i - 1];
        let curr = scores[i];
        let next = scores[i + 1];
        if curr < prev && curr < next {
            let delta = (prev - curr) + (next - curr);
            if delta >= 2.0 * min_delta {
                boundaries.push(Value::Int(i as i64));
            }
        }
    }

    Ok(Value::List((boundaries).into()))
}

// ── distance_decay ───────────────────────────────────────────────────

fn builtin_distance_decay(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "distance_decay")?;
    let mat = table_to_matrix(table, "distance_decay")?;
    let n = mat.len();

    let col_names = vec!["distance".to_string(), "mean_contact".to_string()];
    let mut rows: Vec<Vec<Value>> = Vec::new();

    for d in 0..n {
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for i in 0..(n - d) {
            let j = i + d;
            if j < mat[i].len() {
                sum += mat[i][j];
                count += 1;
            }
        }
        let mean_contact = if count > 0 { sum / count as f64 } else { 0.0 };
        rows.push(vec![Value::Int(d as i64), Value::Float(mean_contact)]);
    }

    Ok(Value::Table(Table::new(col_names, rows)))
}

// ── expected_contacts ────────────────────────────────────────────────

fn builtin_expected_contacts(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "expected_contacts")?;
    if table.rows.len() != table.columns.len() {
        return Err(BioLangError::type_error(
            format!(
                "expected_contacts(): a contact matrix is square, got {} rows and {} columns",
                table.rows.len(),
                table.columns.len()
            ),
            None,
        ));
    }
    let col_names = table.columns.clone();
    let mat = table_to_matrix(table, "expected_contacts")?;
    let n = mat.len();

    // Compute distance decay
    let mut decay: Vec<f64> = vec![0.0; n];
    for d in 0..n {
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for i in 0..(n - d) {
            let j = i + d;
            if j < mat[i].len() {
                sum += mat[i][j];
                count += 1;
            }
        }
        decay[d] = if count > 0 { sum / count as f64 } else { 0.0 };
    }

    // Build expected matrix
    let expected: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| {
                    let d = j.abs_diff(i);
                    decay[d]
                })
                .collect()
        })
        .collect();

    Ok(matrix_to_table(expected, col_names))
}
