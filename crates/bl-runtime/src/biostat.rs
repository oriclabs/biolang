//! Classical biostatistics that the study designs of lab and clinical work
//! call for: factorial and repeated-measures ANOVA, a post-hoc test for
//! ranks, and measures of agreement. The assumption checks and the paired
//! tests that go with them (`shapiro_wilk`, `levene_test`, `bartlett_test`,
//! `mcnemar_test`, `friedman_test`) are in `stats_extra`.
//!
//! Each builtin is held to R in `tests/biostat_conformance_tests.rs`.
//!
//! - `anova_rm(matrix)`
//! - `anova_two_way(y, a, b, {type, names}?)`
//! - `dunn_test(groups, {method}?)`
//! - `cohen_kappa(rater1, rater2, {weights, conf_level}?)`
//! - `icc(matrix, {model, type, unit, conf_level}?)`
//! - `bland_altman(a, b, {conf_level}?)`
//!
//! A matrix is a list of rows (one per subject or block) or a table whose
//! columns are all numeric.

use bl_core::bio_core::stats_ops as dist;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

const BUILTINS: &[(&str, usize, usize)] = &[
    ("anova_rm", 1, 1),
    ("anova_two_way", 3, 4),
    ("dunn_test", 1, 2),
    ("cohen_kappa", 2, 3),
    ("icc", 1, 2),
    ("bland_altman", 2, 3),
];

pub fn biostat_builtin_list() -> Vec<(&'static str, Arity)> {
    BUILTINS
        .iter()
        .map(|&(name, lo, hi)| {
            (
                name,
                if lo == hi {
                    Arity::Exact(lo)
                } else {
                    Arity::Range(lo, hi)
                },
            )
        })
        .collect()
}

pub fn is_biostat_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|&(n, _, _)| n == name)
}

pub fn call_biostat_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "anova_rm" => anova_rm(&args),
        "anova_two_way" => anova_two_way(&args),
        "dunn_test" => dunn_test(&args),
        "cohen_kappa" => cohen_kappa(&args),
        "icc" => icc(&args),
        "bland_altman" => bland_altman(&args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown biostatistics builtin '{name}'"),
            None,
        )),
    }
}

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

fn bad(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, message, None)
}

fn number(value: &Value, func: &str, what: &str) -> Result<f64> {
    match value {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) if f.is_finite() => Ok(*f),
        Value::Nil => Err(bad(format!(
            "{func}(): {what} has a missing value; remove it or the whole case first"
        ))),
        other => Err(bad(format!(
            "{func}(): {what} must be numbers, found {}",
            other.type_of()
        ))),
    }
}

fn numbers(value: &Value, func: &str, what: &str) -> Result<Vec<f64>> {
    match value {
        Value::List(items) => items.iter().map(|v| number(v, func, what)).collect(),
        other => Err(bad(format!(
            "{func}(): {what} must be a list of numbers, got {}",
            other.type_of()
        ))),
    }
}

/// Two or more groups, each a list of numbers.
fn groups(value: &Value, func: &str) -> Result<Vec<Vec<f64>>> {
    let Value::List(items) = value else {
        return Err(bad(format!(
            "{func}(): groups must be a list of lists of numbers, got {}",
            value.type_of()
        )));
    };
    let groups: Vec<Vec<f64>> = items
        .iter()
        .map(|g| numbers(g, func, "each group"))
        .collect::<Result<_>>()?;
    if groups.len() < 2 {
        return Err(bad(format!("{func}(): needs at least two groups")));
    }
    Ok(groups)
}

/// Rows of equal length: a list of lists, or a table of numeric columns.
fn matrix(value: &Value, func: &str) -> Result<Vec<Vec<f64>>> {
    let rows: Vec<Vec<f64>> = match value {
        Value::Table(table) => table
            .rows
            .iter()
            .map(|row| row.iter().map(|v| number(v, func, "the table")).collect())
            .collect::<Result<_>>()?,
        Value::List(items) => items
            .iter()
            .map(|row| numbers(row, func, "each row"))
            .collect::<Result<_>>()?,
        other => {
            return Err(bad(format!(
                "{func}(): expected a table of numeric columns or a list of rows, got {}",
                other.type_of()
            )))
        }
    };
    let width = rows.first().map_or(0, Vec::len);
    if rows.len() < 2 || width < 2 {
        return Err(bad(format!(
            "{func}(): needs at least two rows and two columns, got {} by {width}",
            rows.len()
        )));
    }
    if rows.iter().any(|row| row.len() != width) {
        return Err(bad(format!("{func}(): every row must have {width} values")));
    }
    Ok(rows)
}

/// The options record at `index`, with every key checked against `allowed`.
fn options<'a>(
    args: &'a [Value],
    index: usize,
    func: &str,
    allowed: &[&str],
) -> Result<Option<&'a RecordMap>> {
    let Some(value) = args.get(index) else {
        return Ok(None);
    };
    let Value::Record(record) = value else {
        return Err(bad(format!(
            "{func}(): options must be a record such as {{{}: ...}}, got {}",
            allowed[0],
            value.type_of()
        )));
    };
    for key in record.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(bad(format!(
                "{func}(): unknown option '{key}'; the options are {}",
                allowed.join(", ")
            )));
        }
    }
    Ok(Some(record))
}

/// A text option that must be one of `choices`; the first is the default.
fn choice<'a>(
    options: Option<&RecordMap>,
    key: &str,
    func: &str,
    choices: &[&'a str],
) -> Result<&'a str> {
    let Some(value) = options.and_then(|o| o.get(key)) else {
        return Ok(choices[0]);
    };
    let text = match value {
        Value::Str(s) => s.to_string(),
        Value::Int(n) => n.to_string(),
        other => other.type_of().to_string(),
    };
    choices
        .iter()
        .find(|c| **c == text)
        .copied()
        .ok_or_else(|| {
            bad(format!(
                "{func}(): {key} must be one of {}, got '{text}'",
                choices.join(", ")
            ))
        })
}

fn conf_level(options: Option<&RecordMap>, func: &str) -> Result<f64> {
    let Some(value) = options.and_then(|o| o.get("conf_level")) else {
        return Ok(0.95);
    };
    let level = number(value, func, "conf_level")?;
    if level > 0.0 && level < 1.0 {
        Ok(level)
    } else {
        Err(bad(format!(
            "{func}(): conf_level must be between 0 and 1, got {level}"
        )))
    }
}

fn record(fields: Vec<(&str, Value)>) -> Value {
    let mut map = RecordMap::new();
    for (key, value) in fields {
        map.insert(key.to_string(), value);
    }
    Value::Record(map.into())
}

fn float(x: f64) -> Value {
    Value::Float(x)
}

fn text(s: &str) -> Value {
    Value::Str(s.into())
}

// ---------------------------------------------------------------------------
// Distributions
// ---------------------------------------------------------------------------

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

fn sum_sq_about_mean(x: &[f64]) -> f64 {
    let m = mean(x);
    x.iter().map(|v| (v - m) * (v - m)).sum()
}

/// Upper tail of F. The degrees of freedom need not be whole: a sphericity
/// correction multiplies them by an epsilon.
fn f_sf(f: f64, df1: f64, df2: f64) -> f64 {
    if f.is_nan() {
        return f64::NAN;
    }
    if f <= 0.0 {
        return 1.0;
    }
    dist::regularized_incomplete_beta(df2 / (df2 + df1 * f), df2 / 2.0, df1 / 2.0)
}

fn f_quantile(p: f64, df1: f64, df2: f64) -> f64 {
    let mut lo = 0.0;
    let mut hi = 1.0;
    while 1.0 - f_sf(hi, df1, df2) < p {
        hi *= 2.0;
        if !hi.is_finite() {
            return f64::INFINITY;
        }
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if 1.0 - f_sf(mid, df1, df2) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn chi2_sf(x: f64, df: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    dist::regularized_gamma_q(df / 2.0, x / 2.0)
}

/// Mid-ranks, and the sum of t^3 - t over each run of t tied values.
fn ranks(x: &[f64]) -> (Vec<f64>, f64) {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut ranks = vec![0.0; x.len()];
    let mut ties = 0.0;
    let mut i = 0;
    while i < order.len() {
        let mut j = i;
        while j < order.len() && x[order[j]] == x[order[i]] {
            j += 1;
        }
        let rank = (i + j + 1) as f64 / 2.0;
        for &k in &order[i..j] {
            ranks[k] = rank;
        }
        let t = (j - i) as f64;
        ties += t * t * t - t;
        i = j;
    }
    (ranks, ties)
}

// ---------------------------------------------------------------------------
// Repeated-measures ANOVA
// ---------------------------------------------------------------------------

/// Determinant by elimination with partial pivoting.
fn determinant(mut m: Vec<Vec<f64>>) -> f64 {
    let n = m.len();
    let mut det = 1.0;
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))
            .unwrap_or(col);
        if m[pivot][col] == 0.0 {
            return 0.0;
        }
        if pivot != col {
            m.swap(pivot, col);
            det = -det;
        }
        det *= m[col][col];
        for row in col + 1..n {
            let factor = m[row][col] / m[col][col];
            for j in col..n {
                m[row][j] -= factor * m[col][j];
            }
        }
    }
    det
}

fn anova_rm(args: &[Value]) -> Result<Value> {
    let func = "anova_rm";
    let rows = matrix(&args[0], func)?;
    let (n, k) = (rows.len(), rows[0].len());
    let (nf, kf) = (n as f64, k as f64);
    let grand = rows.iter().flatten().sum::<f64>() / (nf * kf);
    let column_means: Vec<f64> = (0..k)
        .map(|j| rows.iter().map(|r| r[j]).sum::<f64>() / nf)
        .collect();
    let ss_total: f64 = rows.iter().flatten().map(|v| (v - grand).powi(2)).sum();
    let ss_subjects: f64 = kf * rows.iter().map(|r| (mean(r) - grand).powi(2)).sum::<f64>();
    let ss_conditions: f64 = nf
        * column_means
            .iter()
            .map(|m| (m - grand).powi(2))
            .sum::<f64>();
    let ss_error = ss_total - ss_subjects - ss_conditions;
    let df1 = kf - 1.0;
    let df2 = (nf - 1.0) * (kf - 1.0);
    if ss_error <= 0.0 {
        return Err(bad(format!(
            "{func}(): the conditions differ by the same amount for every subject, so there is no error to test against"
        )));
    }
    let f = (ss_conditions / df1) / (ss_error / df2);

    // The covariance of the conditions, seen through k - 1 orthonormal
    // contrasts (Helmert). Sphericity says that matrix is a multiple of the
    // identity; epsilon and Mauchly's W measure how far it is from one.
    let mut cov = vec![vec![0.0; k]; k];
    for row in &rows {
        for a in 0..k {
            for b in 0..k {
                cov[a][b] += (row[a] - column_means[a]) * (row[b] - column_means[b]) / (nf - 1.0);
            }
        }
    }
    let p = k - 1;
    let contrasts: Vec<Vec<f64>> = (1..k)
        .map(|i| {
            let norm = ((i * (i + 1)) as f64).sqrt();
            (0..k)
                .map(|j| match j.cmp(&i) {
                    std::cmp::Ordering::Less => 1.0 / norm,
                    std::cmp::Ordering::Equal => -(i as f64) / norm,
                    std::cmp::Ordering::Greater => 0.0,
                })
                .collect()
        })
        .collect();
    let mut u = vec![vec![0.0; p]; p];
    for a in 0..p {
        for b in 0..p {
            for i in 0..k {
                for j in 0..k {
                    u[a][b] += contrasts[a][i] * cov[i][j] * contrasts[b][j];
                }
            }
        }
    }
    let trace: f64 = (0..p).map(|i| u[i][i]).sum();
    let trace_sq: f64 = u.iter().flatten().map(|v| v * v).sum();
    let pf = p as f64;
    let rdf = nf - 1.0;
    let epsilon_gg = (trace * trace / (pf * trace_sq)).min(1.0);
    let epsilon_hf = ((rdf + 1.0) * pf * epsilon_gg - 2.0) / (pf * (rdf - pf * epsilon_gg));
    let corrected = |epsilon: f64| {
        let e = epsilon.min(1.0);
        f_sf(f, df1 * e, df2 * e)
    };

    // Mauchly's test, with the chi-squared approximation R uses.
    let (mauchly_w, mauchly_p) = if p >= 2 && n > p {
        let w = determinant(u.clone()) / (trace / pf).powf(pf);
        let rho = 1.0 - (2.0 * pf * pf + pf + 2.0) / (6.0 * pf * rdf);
        let w2 = (pf + 2.0)
            * (pf - 1.0)
            * (pf - 2.0)
            * (2.0 * pf.powi(3) + 6.0 * pf * pf + 3.0 * pf + 2.0)
            / (288.0 * (rdf * pf * rho).powi(2));
        let z = -rdf * rho * w.ln();
        let df = pf * (pf + 1.0) / 2.0 - 1.0;
        let p1 = chi2_sf(z, df);
        let p2 = chi2_sf(z, df + 4.0);
        (w, p1 + w2 * (p2 - p1))
    } else {
        // Two conditions have one difference, and sphericity always holds.
        (1.0, 1.0)
    };

    Ok(record(vec![
        ("f", float(f)),
        ("df1", float(df1)),
        ("df2", float(df2)),
        ("p_value", float(f_sf(f, df1, df2))),
        ("epsilon_gg", float(epsilon_gg)),
        ("epsilon_hf", float(epsilon_hf)),
        ("p_value_gg", float(corrected(epsilon_gg))),
        ("p_value_hf", float(corrected(epsilon_hf))),
        ("mauchly_w", float(mauchly_w)),
        ("mauchly_p_value", float(mauchly_p)),
        ("ss_conditions", float(ss_conditions)),
        ("ss_subjects", float(ss_subjects)),
        ("ss_error", float(ss_error)),
        (
            "partial_eta_squared",
            float(ss_conditions / (ss_conditions + ss_error)),
        ),
        ("subjects", Value::Int(n as i64)),
        ("conditions", Value::Int(k as i64)),
        ("method", text("repeated_measures_anova")),
    ]))
}

// ---------------------------------------------------------------------------
// Two-way ANOVA
// ---------------------------------------------------------------------------

/// The level of each observation, as an index into the levels in order of
/// first appearance.
fn factor(value: &Value, func: &str, what: &str) -> Result<(Vec<usize>, Vec<String>)> {
    let Value::List(items) = value else {
        return Err(bad(format!(
            "{func}(): {what} must be a list of labels, got {}",
            value.type_of()
        )));
    };
    let mut levels: Vec<String> = Vec::new();
    let mut codes = Vec::with_capacity(items.len());
    for item in items.iter() {
        let label = match item {
            Value::Str(s) => s.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Nil => {
                return Err(bad(format!(
                    "{func}(): {what} has a missing value; remove the case first"
                )))
            }
            other => {
                return Err(bad(format!(
                    "{func}(): {what} must hold labels, found {}",
                    other.type_of()
                )))
            }
        };
        let code = match levels.iter().position(|l| *l == label) {
            Some(code) => code,
            None => {
                levels.push(label);
                levels.len() - 1
            }
        };
        codes.push(code);
    }
    Ok((codes, levels))
}

/// Sum-to-zero columns for a factor: one per level but the last, which is
/// minus one in all of them.
fn effect_columns(codes: &[usize], levels: usize) -> Vec<Vec<f64>> {
    (0..levels - 1)
        .map(|column| {
            codes
                .iter()
                .map(|&code| {
                    if code == column {
                        1.0
                    } else if code == levels - 1 {
                        -1.0
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect()
}

/// Residual sum of squares of `y` on the columns. Gram-Schmidt, applied
/// twice for each column; a column that adds nothing new is left out.
fn residual_ss(y: &[f64], columns: &[&Vec<f64>]) -> f64 {
    let mut basis: Vec<Vec<f64>> = Vec::new();
    for column in columns {
        let mut v = (*column).clone();
        let original = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        for _ in 0..2 {
            for q in &basis {
                let dot: f64 = v.iter().zip(q).map(|(a, b)| a * b).sum();
                for (vi, qi) in v.iter_mut().zip(q) {
                    *vi -= dot * qi;
                }
            }
        }
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm > 1e-9 * original.max(1.0) {
            for vi in &mut v {
                *vi /= norm;
            }
            basis.push(v);
        }
    }
    let mut residual = y.to_vec();
    for _ in 0..2 {
        for q in &basis {
            let dot: f64 = residual.iter().zip(q).map(|(a, b)| a * b).sum();
            for (ri, qi) in residual.iter_mut().zip(q) {
                *ri -= dot * qi;
            }
        }
    }
    residual.iter().map(|r| r * r).sum()
}

fn anova_two_way(args: &[Value]) -> Result<Value> {
    let func = "anova_two_way";
    let y = numbers(&args[0], func, "y")?;
    let (a_codes, a_levels) = factor(&args[1], func, "the first factor")?;
    let (b_codes, b_levels) = factor(&args[2], func, "the second factor")?;
    let options = options(args, 3, func, &["type", "names"])?;
    let kind = choice(options, "type", func, &["3", "1", "2"])?;
    let (name_a, name_b) = match options.and_then(|o| o.get("names")) {
        None => ("a".to_string(), "b".to_string()),
        Some(Value::List(names)) if names.len() == 2 => {
            let name = |v: &Value| match v {
                Value::Str(s) => s.to_string(),
                other => other.to_string(),
            };
            (name(&names[0]), name(&names[1]))
        }
        Some(other) => {
            return Err(bad(format!(
                "{func}(): names must be a list of two names, got {other}"
            )))
        }
    };
    let n = y.len();
    if a_codes.len() != n || b_codes.len() != n {
        return Err(bad(format!(
            "{func}(): y and both factors must be the same length, got {n}, {} and {}",
            a_codes.len(),
            b_codes.len()
        )));
    }
    let (la, lb) = (a_levels.len(), b_levels.len());
    if la < 2 || lb < 2 {
        return Err(bad(format!(
            "{func}(): each factor needs at least two levels"
        )));
    }
    let mut cell_counts = vec![vec![0usize; lb]; la];
    for (&a, &b) in a_codes.iter().zip(&b_codes) {
        cell_counts[a][b] += 1;
    }
    for (i, row) in cell_counts.iter().enumerate() {
        for (j, &cell) in row.iter().enumerate() {
            if cell == 0 {
                return Err(bad(format!(
                    "{func}(): no observation has {name_a} = {} with {name_b} = {}; an interaction cannot be estimated with an empty cell",
                    a_levels[i], b_levels[j]
                )));
            }
        }
    }
    let parameters = la * lb;
    if n <= parameters {
        return Err(bad(format!(
            "{func}(): {n} observations leave nothing to estimate the error from; some cell needs a replicate"
        )));
    }

    let intercept = vec![1.0; n];
    let xa = effect_columns(&a_codes, la);
    let xb = effect_columns(&b_codes, lb);
    let mut xab: Vec<Vec<f64>> = Vec::new();
    for ca in &xa {
        for cb in &xb {
            xab.push(ca.iter().zip(cb).map(|(p, q)| p * q).collect());
        }
    }
    let rss = |parts: &[&Vec<Vec<f64>>]| -> f64 {
        let mut columns: Vec<&Vec<f64>> = vec![&intercept];
        for part in parts {
            columns.extend(part.iter());
        }
        residual_ss(&y, &columns)
    };
    let rss_full = rss(&[&xa, &xb, &xab]);
    let rss_main = rss(&[&xa, &xb]);
    let ss_ab = rss_main - rss_full;
    let (ss_a, ss_b) = match kind {
        "1" => (rss(&[]) - rss(&[&xa]), rss(&[&xa]) - rss_main),
        "2" => (rss(&[&xb]) - rss_main, rss(&[&xa]) - rss_main),
        _ => (rss(&[&xb, &xab]) - rss_full, rss(&[&xa, &xab]) - rss_full),
    };
    let df_a = (la - 1) as f64;
    let df_b = (lb - 1) as f64;
    let df_ab = df_a * df_b;
    let df_error = (n - parameters) as f64;
    let mse = rss_full / df_error;

    let interaction = format!("{name_a}:{name_b}");
    let mut table_rows = Vec::new();
    for (term, ss, df) in [
        (name_a.as_str(), ss_a, df_a),
        (name_b.as_str(), ss_b, df_b),
        (interaction.as_str(), ss_ab, df_ab),
    ] {
        let f = (ss / df) / mse;
        table_rows.push(vec![
            text(term),
            float(ss),
            float(df),
            float(ss / df),
            float(f),
            float(f_sf(f, df, df_error)),
            float(ss / (ss + rss_full)),
        ]);
    }
    table_rows.push(vec![
        text("residual"),
        float(rss_full),
        float(df_error),
        float(mse),
        Value::Nil,
        Value::Nil,
        Value::Nil,
    ]);
    let table = Table::new(
        [
            "term",
            "sum_sq",
            "df",
            "mean_sq",
            "f",
            "p_value",
            "partial_eta_squared",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        table_rows,
    );
    let balanced = cell_counts
        .iter()
        .flatten()
        .all(|&c| c == cell_counts[0][0]);
    Ok(record(vec![
        ("table", Value::Table(table)),
        ("type", Value::Int(kind.parse::<i64>().unwrap_or(3))),
        ("balanced", Value::Bool(balanced)),
        ("n", Value::Int(n as i64)),
        ("method", text("two_way_anova")),
    ]))
}

// ---------------------------------------------------------------------------
// Dunn's test
// ---------------------------------------------------------------------------

/// Adjusted p-values, as R's p.adjust.
fn adjust(p: &[f64], method: &str) -> Vec<f64> {
    let m = p.len();
    let mf = m as f64;
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut out = vec![0.0; m];
    match method {
        "bonferroni" => {
            for (o, v) in out.iter_mut().zip(p) {
                *o = (v * mf).min(1.0);
            }
        }
        "holm" => {
            let mut running: f64 = 0.0;
            for (rank, &i) in order.iter().enumerate() {
                running = running.max((p[i] * (mf - rank as f64)).min(1.0));
                out[i] = running;
            }
        }
        "bh" => {
            let mut running: f64 = 1.0;
            for (rank, &i) in order.iter().enumerate().rev() {
                running = running.min(p[i] * mf / (rank as f64 + 1.0));
                out[i] = running;
            }
        }
        _ => out.copy_from_slice(p),
    }
    out
}

fn dunn_test(args: &[Value]) -> Result<Value> {
    let func = "dunn_test";
    let groups = groups(&args[0], func)?;
    let options = options(args, 1, func, &["method"])?;
    let method = choice(
        options,
        "method",
        func,
        &["holm", "none", "bonferroni", "bh"],
    )?;
    if groups.iter().any(Vec::is_empty) {
        return Err(bad(format!("{func}(): a group is empty")));
    }
    let pooled: Vec<f64> = groups.iter().flatten().copied().collect();
    let total = pooled.len() as f64;
    let (pooled_ranks, ties) = ranks(&pooled);
    let mut mean_ranks = Vec::with_capacity(groups.len());
    let mut start = 0;
    for g in &groups {
        mean_ranks.push(mean(&pooled_ranks[start..start + g.len()]));
        start += g.len();
    }
    let variance = total * (total + 1.0) / 12.0 - ties / (12.0 * (total - 1.0));
    if variance <= 0.0 {
        return Err(bad(format!("{func}(): every value is the same")));
    }
    let mut pairs = Vec::new();
    for i in 0..groups.len() {
        for j in i + 1..groups.len() {
            let se =
                (variance * (1.0 / groups[i].len() as f64 + 1.0 / groups[j].len() as f64)).sqrt();
            let z = (mean_ranks[i] - mean_ranks[j]) / se;
            pairs.push((i, j, z, (2.0 * dist::normal_sf(z.abs())).min(1.0)));
        }
    }
    let raw: Vec<f64> = pairs.iter().map(|p| p.3).collect();
    let adjusted = adjust(&raw, method);
    let rows = pairs
        .iter()
        .zip(adjusted)
        .map(|(&(i, j, z, p), adj)| {
            vec![
                Value::Str(format!("group_{} - group_{}", i + 1, j + 1).into()),
                Value::Int(i as i64),
                Value::Int(j as i64),
                float(mean_ranks[i] - mean_ranks[j]),
                float(z),
                float(p),
                float(adj),
            ]
        })
        .collect();
    Ok(Value::Table(Table::new(
        [
            "contrast",
            "group_a",
            "group_b",
            "mean_rank_difference",
            "z",
            "p_value",
            "p_adjusted",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        rows,
    )))
}

// ---------------------------------------------------------------------------
// Agreement
// ---------------------------------------------------------------------------

/// A rating and how it sorts: numbers by value, text alphabetically.
type Rating = (Option<f64>, String);

fn ratings(value: &Value, func: &str, what: &str) -> Result<Vec<Rating>> {
    let Value::List(items) = value else {
        return Err(bad(format!(
            "{func}(): {what} must be a list of ratings, got {}",
            value.type_of()
        )));
    };
    items
        .iter()
        .map(|item| match item {
            Value::Int(n) => Ok((Some(*n as f64), n.to_string())),
            Value::Float(f) => Ok((Some(*f), f.to_string())),
            Value::Str(s) => Ok((None, s.to_string())),
            Value::Bool(flag) => Ok((None, flag.to_string())),
            other => Err(bad(format!(
                "{func}(): {what} holds a rating that is {}; remove unrated subjects first",
                other.type_of()
            ))),
        })
        .collect()
}

/// Each rater's ratings as category indices, and the number of categories.
/// The order of the categories matters only to a weighted kappa.
fn rating_codes(a: &Value, b: &Value, func: &str) -> Result<(Vec<usize>, Vec<usize>, usize)> {
    let (la, lb) = (ratings(a, func, "rater1")?, ratings(b, func, "rater2")?);
    if la.len() != lb.len() || la.is_empty() {
        return Err(bad(format!(
            "{func}(): both raters must rate the same subjects, got {} and {} ratings",
            la.len(),
            lb.len()
        )));
    }
    let mut categories: Vec<Rating> = Vec::new();
    for item in la.iter().chain(&lb) {
        if !categories.iter().any(|c| c.1 == item.1) {
            categories.push(item.clone());
        }
    }
    categories.sort_by(|x, y| match (x.0, y.0) {
        (Some(p), Some(q)) => p.total_cmp(&q),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => x.1.cmp(&y.1),
    });
    let code = |item: &Rating| categories.iter().position(|c| c.1 == item.1).unwrap_or(0);
    Ok((
        la.iter().map(code).collect(),
        lb.iter().map(code).collect(),
        categories.len(),
    ))
}

fn cohen_kappa(args: &[Value]) -> Result<Value> {
    let func = "cohen_kappa";
    let (a, b, k) = rating_codes(&args[0], &args[1], func)?;
    let options = options(args, 2, func, &["weights", "conf_level"])?;
    let weights = choice(options, "weights", func, &["none", "linear", "quadratic"])?;
    let level = conf_level(options, func)?;
    if k < 2 {
        return Err(bad(format!(
            "{func}(): both raters used a single category, so agreement beyond chance is undefined"
        )));
    }
    let n = a.len() as f64;
    let mut p = vec![vec![0.0; k]; k];
    for (&i, &j) in a.iter().zip(&b) {
        p[i][j] += 1.0 / n;
    }
    let row: Vec<f64> = p.iter().map(|r| r.iter().sum()).collect();
    let col: Vec<f64> = (0..k).map(|j| p.iter().map(|r| r[j]).sum()).collect();
    let w = |i: usize, j: usize| -> f64 {
        let d = (i as f64 - j as f64).abs() / (k as f64 - 1.0);
        match weights {
            "linear" => 1.0 - d,
            "quadratic" => 1.0 - d * d,
            _ => f64::from(u8::from(i == j)),
        }
    };
    let (mut po, mut pe) = (0.0, 0.0);
    for i in 0..k {
        for j in 0..k {
            po += w(i, j) * p[i][j];
            pe += w(i, j) * row[i] * col[j];
        }
    }
    if pe >= 1.0 {
        return Err(bad(format!(
            "{func}(): the raters agree by construction, so agreement beyond chance is undefined"
        )));
    }
    let kappa = (po - pe) / (1.0 - pe);
    // Fleiss, Cohen and Everitt (1969): one variance for the test of no
    // agreement, another for an interval around the estimate.
    let w_row: Vec<f64> = (0..k)
        .map(|i| (0..k).map(|j| col[j] * w(i, j)).sum())
        .collect();
    let w_col: Vec<f64> = (0..k)
        .map(|j| (0..k).map(|i| row[i] * w(i, j)).sum())
        .collect();
    let (mut null_sum, mut alt_sum) = (0.0, 0.0);
    for i in 0..k {
        for j in 0..k {
            let both = w_row[i] + w_col[j];
            null_sum += row[i] * col[j] * (w(i, j) - both).powi(2);
            alt_sum += p[i][j] * (w(i, j) - both * (1.0 - kappa)).powi(2);
        }
    }
    let se_null = ((null_sum - pe * pe) / (n * (1.0 - pe).powi(2))).sqrt();
    let se = ((alt_sum - (kappa - pe * (1.0 - kappa)).powi(2)) / (n * (1.0 - pe).powi(2))).sqrt();
    let z = kappa / se_null;
    let critical = dist::normal_quantile(0.5 + level / 2.0);
    Ok(record(vec![
        ("kappa", float(kappa)),
        ("se", float(se)),
        ("ci_lower", float(kappa - critical * se)),
        ("ci_upper", float(kappa + critical * se)),
        ("z", float(z)),
        ("p_value", float(2.0 * dist::normal_sf(z.abs()))),
        ("observed_agreement", float(po)),
        ("expected_agreement", float(pe)),
        ("categories", Value::Int(k as i64)),
        ("n", Value::Int(a.len() as i64)),
        ("weights", text(weights)),
        ("conf_level", float(level)),
    ]))
}

fn icc(args: &[Value]) -> Result<Value> {
    let func = "icc";
    let rows = matrix(&args[0], func)?;
    let options = options(args, 1, func, &["model", "type", "unit", "conf_level"])?;
    let model = choice(options, "model", func, &["twoway", "oneway"])?;
    let kind = choice(options, "type", func, &["agreement", "consistency"])?;
    let unit = choice(options, "unit", func, &["single", "average"])?;
    let level = conf_level(options, func)?;
    let alpha = 1.0 - level;
    let (ns, nr) = (rows.len() as f64, rows[0].len() as f64);
    let grand = rows.iter().flatten().sum::<f64>() / (ns * nr);
    let ss_total: f64 = rows.iter().flatten().map(|v| (v - grand).powi(2)).sum();
    let ss_rows: f64 = nr * rows.iter().map(|r| (mean(r) - grand).powi(2)).sum::<f64>();
    let ss_cols: f64 = ns
        * (0..rows[0].len())
            .map(|j| (rows.iter().map(|r| r[j]).sum::<f64>() / ns - grand).powi(2))
            .sum::<f64>();
    let ms_r = ss_rows / (ns - 1.0);
    let ms_w = (ss_total - ss_rows) / (ns * (nr - 1.0));
    let ms_c = ss_cols / (nr - 1.0);
    let ms_e = (ss_total - ss_rows - ss_cols) / ((ns - 1.0) * (nr - 1.0));
    let df1 = ns - 1.0;

    let (value, f, df2, lower, upper, name) = if model == "oneway" {
        if ms_w <= 0.0 {
            return Err(bad(format!(
                "{func}(): the raters never differ on a subject"
            )));
        }
        let f = ms_r / ms_w;
        let df2 = ns * (nr - 1.0);
        let fl = f / f_quantile(1.0 - alpha / 2.0, df1, df2);
        let fu = f * f_quantile(1.0 - alpha / 2.0, df2, df1);
        if unit == "single" {
            (
                (ms_r - ms_w) / (ms_r + (nr - 1.0) * ms_w),
                f,
                df2,
                (fl - 1.0) / (fl + nr - 1.0),
                (fu - 1.0) / (fu + nr - 1.0),
                "ICC(1)",
            )
        } else {
            (
                (ms_r - ms_w) / ms_r,
                f,
                df2,
                1.0 - 1.0 / fl,
                1.0 - 1.0 / fu,
                "ICC(k)",
            )
        }
    } else {
        if ms_e <= 0.0 {
            return Err(bad(format!(
                "{func}(): the ratings have no residual variation to compare against"
            )));
        }
        let f = ms_r / ms_e;
        let df2 = (ns - 1.0) * (nr - 1.0);
        if kind == "consistency" {
            let fl = f / f_quantile(1.0 - alpha / 2.0, df1, df2);
            let fu = f * f_quantile(1.0 - alpha / 2.0, df2, df1);
            if unit == "single" {
                (
                    (ms_r - ms_e) / (ms_r + (nr - 1.0) * ms_e),
                    f,
                    df2,
                    (fl - 1.0) / (fl + nr - 1.0),
                    (fu - 1.0) / (fu + nr - 1.0),
                    "ICC(C,1)",
                )
            } else {
                (
                    (ms_r - ms_e) / ms_r,
                    f,
                    df2,
                    1.0 - 1.0 / fl,
                    1.0 - 1.0 / fu,
                    "ICC(C,k)",
                )
            }
        } else {
            // McGraw and Wong (1996): the interval for absolute agreement
            // has its own, fractional, degrees of freedom.
            let single = (ms_r - ms_e) / (ms_r + (nr - 1.0) * ms_e + (nr / ns) * (ms_c - ms_e));
            let fj = ms_c / ms_e;
            let part = nr * single * fj + ns * (1.0 + (nr - 1.0) * single) - nr * single;
            let vn = (nr - 1.0) * (ns - 1.0) * part * part;
            let vd = (ns - 1.0) * nr * nr * single * single * fj * fj
                + (ns * (1.0 + (nr - 1.0) * single) - nr * single).powi(2);
            let v = vn / vd;
            let fl = f_quantile(1.0 - alpha / 2.0, ns - 1.0, v);
            let fu = f_quantile(1.0 - alpha / 2.0, v, ns - 1.0);
            let rest = nr * ms_c + (nr * ns - nr - ns) * ms_e;
            let lower = ns * (ms_r - fl * ms_e) / (fl * rest + ns * ms_r);
            let upper = ns * (fu * ms_r - ms_e) / (rest + ns * fu * ms_r);
            if unit == "single" {
                (single, f, df2, lower, upper, "ICC(A,1)")
            } else {
                let average = (ms_r - ms_e) / (ms_r + (ms_c - ms_e) / ns);
                let a = nr * average / (ns * (1.0 - average));
                let b = 1.0 + nr * average * (ns - 1.0) / (ns * (1.0 - average));
                let v = (a * ms_c + b * ms_e).powi(2)
                    / ((a * ms_c).powi(2) / (nr - 1.0)
                        + (b * ms_e).powi(2) / ((ns - 1.0) * (nr - 1.0)));
                let fl = f_quantile(1.0 - alpha / 2.0, ns - 1.0, v);
                let fu = f_quantile(1.0 - alpha / 2.0, v, ns - 1.0);
                (
                    average,
                    f,
                    df2,
                    ns * (ms_r - fl * ms_e) / (fl * (ms_c - ms_e) + ns * ms_r),
                    ns * (fu * ms_r - ms_e) / (ms_c - ms_e + ns * fu * ms_r),
                    "ICC(A,k)",
                )
            }
        }
    };
    Ok(record(vec![
        ("icc", float(value)),
        ("ci_lower", float(lower)),
        ("ci_upper", float(upper)),
        ("f", float(f)),
        ("df1", float(df1)),
        ("df2", float(df2)),
        ("p_value", float(f_sf(f, df1, df2))),
        ("name", text(name)),
        ("subjects", Value::Int(rows.len() as i64)),
        ("raters", Value::Int(rows[0].len() as i64)),
        ("conf_level", float(level)),
    ]))
}

fn bland_altman(args: &[Value]) -> Result<Value> {
    let func = "bland_altman";
    let a = numbers(&args[0], func, "the first method")?;
    let b = numbers(&args[1], func, "the second method")?;
    let options = options(args, 2, func, &["conf_level"])?;
    let level = conf_level(options, func)?;
    if a.len() != b.len() || a.len() < 3 {
        return Err(bad(format!(
            "{func}(): needs the same subjects measured both ways, at least three; got {} and {}",
            a.len(),
            b.len()
        )));
    }
    let n = a.len() as f64;
    let differences: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
    let bias = mean(&differences);
    let sd = (sum_sq_about_mean(&differences) / (n - 1.0)).sqrt();
    // Bland and Altman's limits are 1.96 standard deviations either side.
    let (lower, upper) = (bias - 1.96 * sd, bias + 1.96 * sd);
    let t = dist::students_t_quantile(0.5 + level / 2.0, n - 1.0);
    let bias_half = t * sd / n.sqrt();
    let limit_half = t * (3.0 * sd * sd / n).sqrt();
    Ok(record(vec![
        ("bias", float(bias)),
        ("sd", float(sd)),
        ("loa_lower", float(lower)),
        ("loa_upper", float(upper)),
        ("bias_ci_lower", float(bias - bias_half)),
        ("bias_ci_upper", float(bias + bias_half)),
        ("loa_lower_ci_lower", float(lower - limit_half)),
        ("loa_lower_ci_upper", float(lower + limit_half)),
        ("loa_upper_ci_lower", float(upper - limit_half)),
        ("loa_upper_ci_upper", float(upper + limit_half)),
        ("n", Value::Int(a.len() as i64)),
        ("conf_level", float(level)),
    ]))
}
