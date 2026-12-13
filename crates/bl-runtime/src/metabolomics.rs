//! LC-MS metabolomics builtins.
//!
//! Functions: mz_match, isotope_correct, feature_group, log_transform,
//! pathway_enrichment, normalize_samples.

use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};
use std::collections::{HashMap, HashSet};

// ── Registry ─────────────────────────────────────────────────────────

pub fn metabolomics_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("mz_match", Arity::Range(2, 3)),
        ("isotope_correct", Arity::Exact(2)),
        ("feature_group", Arity::Range(1, 3)),
        ("log_transform", Arity::Exact(1)),
        ("pathway_enrichment", Arity::Exact(2)),
        ("normalize_samples", Arity::Range(1, 2)),
    ]
}

pub fn is_metabolomics_builtin(name: &str) -> bool {
    matches!(
        name,
        "mz_match"
            | "isotope_correct"
            | "feature_group"
            | "log_transform"
            | "pathway_enrichment"
            | "normalize_samples"
    )
}

pub fn call_metabolomics_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "mz_match" => builtin_mz_match(args),
        "isotope_correct" => builtin_isotope_correct(args),
        "feature_group" => builtin_feature_group(args),
        "log_transform" => builtin_log_transform(args),
        "pathway_enrichment" => builtin_pathway_enrichment(args),
        "normalize_samples" => builtin_normalize_samples(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown metabolomics builtin '{name}'"),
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

fn to_f64(v: &Value) -> f64 {
    match v {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        _ => 0.0,
    }
}

fn is_numeric(v: &Value) -> bool {
    matches!(v, Value::Float(_) | Value::Int(_))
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

/// Log-factorial for Fisher exact p-value.
fn log_factorial(n: usize) -> f64 {
    (1..=n).map(|i| (i as f64).ln()).sum()
}

fn fisher_log_prob(a: usize, b: usize, c: usize, d: usize) -> f64 {
    let n = a + b + c + d;
    log_factorial(a + b) + log_factorial(c + d) + log_factorial(a + c) + log_factorial(b + d)
        - log_factorial(n)
        - log_factorial(a)
        - log_factorial(b)
        - log_factorial(c)
        - log_factorial(d)
}

/// One-sided Fisher test: the chance of at least `a` hits in the pathway.
fn fisher_enrichment_pvalue(a: usize, b: usize, c: usize, d: usize) -> f64 {
    let n1 = a + b;
    let n2 = c + d;
    let k = a + c;
    let hi = k.min(n1);
    let mut p = 0.0f64;
    for x in a..=hi {
        if k - x <= n2 {
            p += fisher_log_prob(x, n1 - x, k - x, n2 - (k - x)).exp();
        }
    }
    p.min(1.0)
}

/// The columns that hold sample intensities: every numeric column except the
/// feature descriptors `mz` and `rt`, which must not be rescaled.
fn sample_columns(table: &Table) -> Vec<bool> {
    (0..table.columns.len())
        .map(|c| {
            let name = table.columns[c].to_ascii_lowercase();
            name != "mz"
                && name != "rt"
                && !bl_core::bio_rows::names_identifiers(&table.columns[c])
                && table
                    .rows
                    .iter()
                    .all(|row| is_numeric(&row[c]) || matches!(row[c], Value::Nil))
                && table.rows.iter().any(|row| is_numeric(&row[c]))
        })
        .collect()
}

// ── mz_match ─────────────────────────────────────────────────────────

fn builtin_mz_match(args: Vec<Value>) -> Result<Value> {
    let observed_mz = match &args[0] {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        _ => {
            return Err(BioLangError::type_error(
                "mz_match() observed_mz must be Float",
                None,
            ))
        }
    };
    let db = require_table(&args[1], "mz_match")?;
    let ppm_tol = if args.len() > 2 {
        bl_core::bio_rows::known_number(&args[2], "mz_match")?
    } else {
        5.0
    };

    let mz_col = col_index(db, "exact_mz", "mz_match")?;

    let mut out_columns = db.columns.clone();
    out_columns.push("ppm_error".to_string());

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for row in db.rows.iter() {
        let ref_mz = to_f64(&row[mz_col]);
        if ref_mz == 0.0 {
            continue;
        }
        let ppm = (observed_mz - ref_mz).abs() / ref_mz * 1e6;
        if ppm <= ppm_tol {
            let mut new_row = row.clone();
            new_row.push(Value::Float(ppm));
            out_rows.push(new_row);
        }
    }

    Ok(Value::Table(Table::new(out_columns, out_rows)))
}

// ── isotope_correct ───────────────────────────────────────────────────

fn builtin_isotope_correct(args: Vec<Value>) -> Result<Value> {
    let intensities: Vec<f64> = match &args[0] {
        Value::List(l) => l
            .iter()
            .map(|v| bl_core::bio_rows::known_number(v, "isotope_correct"))
            .collect::<Result<_>>()?,
        _ => {
            return Err(BioLangError::type_error(
                "isotope_correct() intensities must be List",
                None,
            ))
        }
    };
    let n_carbons = match &args[1] {
        Value::Int(n) => *n as usize,
        Value::Float(f) => *f as usize,
        _ => {
            return Err(BioLangError::type_error(
                "isotope_correct() n_carbons must be Int",
                None,
            ))
        }
    };

    let m = intensities.len();
    if m == 0 {
        return Ok(Value::List((Vec::new()).into()));
    }

    // Natural abundance of ¹³C
    let p13 = 0.01109f64;
    let p12 = 1.0 - p13;

    // Build lower-triangular correction matrix C[i][j] for i >= j
    // C[i][j] = C(n-j, i-j) * p13^(i-j) * p12^(n-i)
    let binom = |n: usize, k: usize| -> f64 {
        if k > n {
            return 0.0;
        }
        let mut result = 1.0f64;
        for i in 0..k {
            result *= (n - i) as f64 / (i + 1) as f64;
        }
        result
    };

    let n = n_carbons;
    let mut c = vec![vec![0.0f64; m]; m];
    for i in 0..m {
        for j in 0..=i {
            let diff = i - j;
            if diff <= n && n >= i {
                c[i][j] = binom(n - j, diff) * p13.powi(diff as i32) * p12.powi((n - i) as i32);
            }
        }
    }

    // Solve lower-triangular system C * x = b via forward substitution
    let mut corrected = vec![0.0f64; m];
    for i in 0..m {
        let mut s = intensities[i];
        for j in 0..i {
            s -= c[i][j] * corrected[j];
        }
        let diag = c[i][i];
        corrected[i] = if diag.abs() > 1e-12 { s / diag } else { 0.0 };
        corrected[i] = corrected[i].max(0.0);
    }

    Ok(Value::List(
        corrected
            .into_iter()
            .map(Value::Float)
            .collect::<Vec<_>>()
            .into(),
    ))
}

// ── feature_group ─────────────────────────────────────────────────────

fn builtin_feature_group(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "feature_group")?;
    let mz_tol_ppm = if args.len() > 1 {
        bl_core::bio_rows::known_number(&args[1], "feature_group")?
    } else {
        5.0
    };
    let rt_tol = if args.len() > 2 {
        bl_core::bio_rows::known_number(&args[2], "feature_group")?
    } else {
        0.1
    };

    let mz_col = col_index(table, "mz", "feature_group")?;
    let rt_col = col_index(table, "rt", "feature_group")?;

    let n = table.rows.len();
    let numbers = |c: usize| -> Result<Vec<f64>> {
        let rows = table.rows.iter();
        rows.map(|r| bl_core::bio_rows::known_number(&r[c], "feature_group"))
            .collect()
    };
    let mzs = numbers(mz_col)?;
    let rts = numbers(rt_col)?;

    // Union-Find
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut Vec<usize>, i: usize) -> usize {
        if parent[i] != i {
            parent[i] = find(parent, parent[i]);
        }
        parent[i]
    }

    for i in 0..n {
        for j in (i + 1)..n {
            let mz_ok = if mzs[i] > 0.0 {
                (mzs[i] - mzs[j]).abs() / mzs[i] * 1e6 <= mz_tol_ppm
            } else {
                false
            };
            let rt_ok = (rts[i] - rts[j]).abs() <= rt_tol;
            if mz_ok && rt_ok {
                let pi = find(&mut parent, i);
                let pj = find(&mut parent, j);
                if pi != pj {
                    parent[pi] = pj;
                }
            }
        }
    }

    // Compress roots to sequential group IDs
    let mut root_to_id: HashMap<usize, i64> = HashMap::new();
    let mut next_id = 0i64;
    let group_ids: Vec<i64> = (0..n)
        .map(|i| {
            let root = find(&mut parent, i);
            *root_to_id.entry(root).or_insert_with(|| {
                let id = next_id;
                next_id += 1;
                id
            })
        })
        .collect();

    let mut out_columns = table.columns.clone();
    out_columns.push("group_id".to_string());

    let out_rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .zip(group_ids.iter())
        .map(|(row, &gid)| {
            let mut new_row = row.clone();
            new_row.push(Value::Int(gid));
            new_row
        })
        .collect();

    Ok(Value::Table(Table::new(out_columns, out_rows)))
}

// ── log_transform ─────────────────────────────────────────────────────

fn builtin_log_transform(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "log_transform")?.clone();
    let samples = sample_columns(&table);

    let out_rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(c, v)| {
                    if samples[c] && is_numeric(v) {
                        let x = to_f64(v);
                        Value::Float(if x <= 0.0 { 0.0 } else { (x + 1.0).log2() })
                    } else {
                        v.clone()
                    }
                })
                .collect()
        })
        .collect();

    Ok(Value::Table(Table::new(table.columns, out_rows)))
}

// ── pathway_enrichment ────────────────────────────────────────────────

fn builtin_pathway_enrichment(args: Vec<Value>) -> Result<Value> {
    let metabolite_list: HashSet<String> = match &args[0] {
        Value::List(l) => l
            .iter()
            .filter_map(|v| {
                if let Value::Str(s) = v {
                    Some(s.clone())
                } else {
                    None
                }
            })
            .collect(),
        _ => {
            return Err(BioLangError::type_error(
                "pathway_enrichment() metabolite_list must be List",
                None,
            ))
        }
    };

    let pathway_db = require_table(&args[1], "pathway_enrichment")?;
    let pw_col = col_index(pathway_db, "pathway", "pathway_enrichment")?;
    let met_col = col_index(pathway_db, "metabolite", "pathway_enrichment")?;

    // Build pathway → set of metabolites
    let mut pw_map: std::collections::BTreeMap<String, HashSet<String>> =
        std::collections::BTreeMap::new();
    let mut all_metabolites: HashSet<String> = HashSet::new();
    for row in pathway_db.rows.iter() {
        let pw = match &row[pw_col] {
            Value::Str(s) => s.clone(),
            _ => continue,
        };
        let met = match &row[met_col] {
            Value::Str(s) => s.clone(),
            _ => continue,
        };
        all_metabolites.insert(met.clone());
        pw_map.entry(pw).or_default().insert(met);
    }

    // A hit the database has never heard of cannot be in or out of a pathway,
    // so it is not part of the test. Counting it made the table negative.
    let metabolite_list: HashSet<String> = metabolite_list
        .intersection(&all_metabolites)
        .cloned()
        .collect();
    let total_bg = all_metabolites.len();
    let total_hits = metabolite_list.len();

    let mut result_rows: Vec<(String, usize, usize, f64)> = pw_map
        .iter()
        .map(|(pw, pw_mets)| {
            let a = pw_mets.intersection(&metabolite_list).count(); // hits in pathway
            let b = total_hits - a; // hits not in pathway
            let c = pw_mets.len() - a; // non-hits in pathway
            let d = total_bg - pw_mets.len() - b; // non-hits not in pathway
            let p = fisher_enrichment_pvalue(a, b, c, d);
            (pw.clone(), pw_mets.len(), a, p)
        })
        .collect();

    result_rows.sort_by(|x, y| x.3.order(&y.3));

    let out_columns = vec![
        "pathway".to_string(),
        "n_pathway".to_string(),
        "n_hits".to_string(),
        "p_value".to_string(),
    ];
    let out_rows: Vec<Vec<Value>> = result_rows
        .into_iter()
        .map(|(pw, n_pw, n_hits, p)| {
            vec![
                Value::Str(pw),
                Value::Int(n_pw as i64),
                Value::Int(n_hits as i64),
                Value::Float(p),
            ]
        })
        .collect();

    Ok(Value::Table(Table::new(out_columns, out_rows)))
}

// ── normalize_samples ─────────────────────────────────────────────────

fn builtin_normalize_samples(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "normalize_samples")?.clone();
    let method = if args.len() > 1 {
        match &args[1] {
            Value::Str(s) => s.clone(),
            _ => "median".to_string(),
        }
    } else {
        "median".to_string()
    };

    let n_rows = table.rows.len();
    let n_cols = table.columns.len();
    let samples = sample_columns(&table);

    match method.as_str() {
        "median" | "sum" => {
            // Operate per column
            let mut factors = vec![1.0f64; n_cols];
            for col in (0..n_cols).filter(|&c| samples[c]) {
                let vals: Vec<f64> = (0..n_rows)
                    .filter_map(|r| {
                        let v = to_f64(&table.rows[r][col]);
                        if v > 0.0 {
                            Some(v)
                        } else {
                            None
                        }
                    })
                    .collect();
                if vals.is_empty() {
                    factors[col] = 1.0;
                } else if method == "sum" {
                    factors[col] = vals.iter().sum::<f64>();
                } else {
                    // median
                    let mut sorted = vals.clone();
                    sorted.sort_by(|a, b| a.order(b));
                    let mid = sorted.len() / 2;
                    factors[col] = if sorted.len().is_multiple_of(2) {
                        (sorted[mid - 1] + sorted[mid]) / 2.0
                    } else {
                        sorted[mid]
                    };
                }
                if factors[col] == 0.0 {
                    factors[col] = 1.0;
                }
            }

            let out_rows: Vec<Vec<Value>> = table
                .rows
                .iter()
                .map(|row| {
                    row.iter()
                        .enumerate()
                        .map(|(c, v)| {
                            if samples[c] && is_numeric(v) {
                                Value::Float(to_f64(v) / factors[c])
                            } else {
                                v.clone()
                            }
                        })
                        .collect()
                })
                .collect();

            Ok(Value::Table(Table::new(table.columns, out_rows)))
        }
        "quantile" => {
            // Quantile normalization: rank-based per-column normalization
            // 1. For each column, rank values and sort
            // 2. Compute per-rank mean across columns
            // 3. Replace each value with the mean for its rank

            if n_rows == 0 || n_cols == 0 {
                return Ok(Value::Table(table));
            }

            let sample_idx: Vec<usize> = (0..n_cols).filter(|&c| samples[c]).collect();
            if sample_idx.is_empty() {
                return Ok(Value::Table(table));
            }
            for &c in &sample_idx {
                if table.rows.iter().any(|row| !is_numeric(&row[c])) {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!("normalize_samples(): column '{}' has a missing value; quantile normalisation needs every value", table.columns[c]),
                        None,
                    ));
                }
            }
            let col_data: Vec<Vec<f64>> = sample_idx
                .iter()
                .map(|&c| (0..n_rows).map(|r| to_f64(&table.rows[r][c])).collect())
                .collect();
            let argsorts: Vec<Vec<usize>> = col_data
                .iter()
                .map(|col| {
                    let mut idx: Vec<usize> = (0..n_rows).collect();
                    idx.sort_by(|&a, &b| col[a].order(&col[b]));
                    idx
                })
                .collect();
            let rank_means: Vec<f64> = (0..n_rows)
                .map(|rank| {
                    col_data
                        .iter()
                        .zip(&argsorts)
                        .map(|(col, order)| col[order[rank]])
                        .sum::<f64>()
                        / col_data.len() as f64
                })
                .collect();

            // Each value takes the mean for its rank; equal values share the
            // mean over the ranks they tie for.
            let mut out_rows = table.rows.to_vec();
            for ((col, order), &c) in col_data.iter().zip(&argsorts).zip(&sample_idx) {
                let mut rank = 0;
                while rank < n_rows {
                    let mut end = rank + 1;
                    while end < n_rows && col[order[end]] == col[order[rank]] {
                        end += 1;
                    }
                    let shared = rank_means[rank..end].iter().sum::<f64>() / (end - rank) as f64;
                    for &r in &order[rank..end] {
                        out_rows[r][c] = Value::Float(shared);
                    }
                    rank = end;
                }
            }

            Ok(Value::Table(Table::new(table.columns, out_rows)))
        }
        other => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("normalize_samples(): unknown method '{other}'; use median|sum|quantile"),
            None,
        )),
    }
}
