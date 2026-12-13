//! Drug response and pharmacogenomics builtins.
//!
//! Functions: fit_ic50, dose_response_curve, auc_response,
//! bliss_synergy, loewe_synergy, drug_rank.

use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};

// ── Registry ─────────────────────────────────────────────────────────

pub fn drug_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("fit_ic50", Arity::Exact(2)),
        ("dose_response_curve", Arity::Exact(5)),
        ("auc_response", Arity::Exact(2)),
        ("bliss_synergy", Arity::Exact(3)),
        ("loewe_synergy", Arity::Exact(5)),
        ("drug_rank", Arity::Range(1, 2)),
    ]
}

pub fn is_drug_builtin(name: &str) -> bool {
    matches!(
        name,
        "fit_ic50"
            | "dose_response_curve"
            | "auc_response"
            | "bliss_synergy"
            | "loewe_synergy"
            | "drug_rank"
    )
}

pub fn call_drug_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "fit_ic50" => builtin_fit_ic50(args),
        "dose_response_curve" => builtin_dose_response_curve(args),
        "auc_response" => builtin_auc_response(args),
        "bliss_synergy" => builtin_bliss_synergy(args),
        "loewe_synergy" => builtin_loewe_synergy(args),
        "drug_rank" => builtin_drug_rank(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown drug builtin '{name}'"),
            None,
        )),
    }
}

// ── Helpers ──────────────────────────────────────────────────────────

fn require_f64_list(val: &Value, func: &str) -> Result<Vec<f64>> {
    match val {
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Float(f) => Ok(*f),
                Value::Int(n) => Ok(*n as f64),
                _ => Err(BioLangError::type_error(
                    format!("{func}() requires List<Float|Int>"),
                    None,
                )),
            })
            .collect(),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires List"),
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

/// The four-parameter logistic curve. `top` is the response with no drug and
/// `bottom` the response at saturating dose, so with viability data (top 100,
/// bottom 0) the curve falls as the dose rises and passes halfway at `ic50`.
fn four_pl(conc: f64, ic50: f64, slope: f64, top: f64, bottom: f64) -> f64 {
    if conc <= 0.0 {
        return top;
    }
    bottom + (top - bottom) / (1.0 + (conc / ic50).powf(slope))
}

// ── fit_ic50 ─────────────────────────────────────────────────────────

/// Solve a small linear system by Gaussian elimination with pivoting.
fn solve_small(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().order(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..n {
            let factor = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let mut value = b[row];
        for k in row + 1..n {
            value -= a[row][k] * x[k];
        }
        x[row] = value / a[row][row];
    }
    Some(x)
}

/// Value and gradient of the curve in the parameters
/// [ln ic50, slope, top, bottom]. Fitting ln ic50 keeps ic50 positive.
fn four_pl_gradient(conc: f64, p: &[f64; 4]) -> (f64, [f64; 4]) {
    let (log_ic50, slope, top, bottom) = (p[0], p[1], p[2], p[3]);
    if conc <= 0.0 {
        return (top, [0.0, 0.0, 1.0, 0.0]);
    }
    let distance = conc.ln() - log_ic50;
    let u = (slope * distance).exp();
    if !u.is_finite() {
        return (bottom, [0.0, 0.0, 0.0, 1.0]);
    }
    let d = 1.0 + u;
    let range = top - bottom;
    (
        bottom + range / d,
        [
            range * u * slope / (d * d),
            -range * u * distance / (d * d),
            1.0 / d,
            1.0 - 1.0 / d,
        ],
    )
}

fn builtin_fit_ic50(args: Vec<Value>) -> Result<Value> {
    let concentrations = require_f64_list(&args[0], "fit_ic50")?;
    let responses = require_f64_list(&args[1], "fit_ic50")?;
    let fail = |message: &str| {
        Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("fit_ic50(): {message}"),
            None,
        ))
    };
    if concentrations.len() != responses.len() {
        return fail("concentrations and responses must have the same length");
    }
    if concentrations
        .iter()
        .chain(responses.iter())
        .any(|v| !v.is_finite())
    {
        return fail("concentrations and responses must be numbers, with none missing");
    }
    if concentrations.iter().any(|&c| c < 0.0) {
        return fail("a concentration cannot be negative");
    }
    let mut distinct: Vec<f64> = concentrations
        .iter()
        .copied()
        .filter(|&c| c > 0.0)
        .collect();
    distinct.sort_by(|a, b| a.order(b));
    distinct.dedup();
    if distinct.len() < 4 {
        return fail(
            "a four-parameter curve needs at least four different non-zero concentrations",
        );
    }

    let sse = |p: &[f64; 4]| -> f64 {
        concentrations
            .iter()
            .zip(&responses)
            .map(|(&c, &y)| (y - four_pl_gradient(c, p).0).powi(2))
            .sum()
    };

    // Start from what the data shows: the response at the lowest and highest
    // dose, and the dose whose response is nearest halfway between them.
    let lowest = (0..concentrations.len())
        .min_by(|&i, &j| concentrations[i].order(&concentrations[j]))
        .unwrap();
    let highest = (0..concentrations.len())
        .max_by(|&i, &j| concentrations[i].order(&concentrations[j]))
        .unwrap();
    let (top0, bottom0) = (responses[lowest], responses[highest]);
    let half = (top0 + bottom0) / 2.0;
    let middle = (0..concentrations.len())
        .filter(|&i| concentrations[i] > 0.0)
        .min_by(|&i, &j| {
            (responses[i] - half)
                .abs()
                .order(&(responses[j] - half).abs())
        })
        .unwrap();

    // Levenberg-Marquardt, from a few starting slopes; the best fit is kept.
    let mut best: Option<([f64; 4], f64)> = None;
    for start_slope in [1.0, 0.5, 2.0, 4.0] {
        let mut p = [concentrations[middle].ln(), start_slope, top0, bottom0];
        let mut current = sse(&p);
        let mut damping = 1e-3;
        for _ in 0..1000 {
            let mut jtj = vec![vec![0.0f64; 4]; 4];
            let mut jtr = vec![0.0f64; 4];
            for (&c, &y) in concentrations.iter().zip(&responses) {
                let (value, gradient) = four_pl_gradient(c, &p);
                for i in 0..4 {
                    jtr[i] += gradient[i] * (y - value);
                    for j in 0..4 {
                        jtj[i][j] += gradient[i] * gradient[j];
                    }
                }
            }
            let mut improved = false;
            while damping < 1e12 {
                let mut system = jtj.clone();
                for (i, row) in system.iter_mut().enumerate() {
                    row[i] += damping * jtj[i][i].max(1e-12);
                }
                if let Some(step) = solve_small(system, jtr.clone()) {
                    let trial = [
                        p[0] + step[0],
                        p[1] + step[1],
                        p[2] + step[2],
                        p[3] + step[3],
                    ];
                    let trial_sse = sse(&trial);
                    if trial_sse.is_finite() && trial_sse <= current {
                        let gain = current - trial_sse;
                        p = trial;
                        current = trial_sse;
                        damping = (damping / 10.0).max(1e-12);
                        improved = gain > 1e-15 * (1.0 + current);
                        break;
                    }
                }
                damping *= 10.0;
            }
            if !improved {
                break;
            }
        }
        if current.is_finite() && best.as_ref().is_none_or(|(_, b)| current < *b) {
            best = Some((p, current));
        }
    }
    let (mut p, ss_res) = match best {
        Some(found) => found,
        None => return fail("the curve could not be fitted to these data"),
    };
    // One curve has two descriptions: (slope, top, bottom) and
    // (-slope, bottom, top). Report the one with a positive slope, in which
    // `top` is the response at zero dose.
    if p[1] < 0.0 {
        p = [p[0], -p[1], p[3], p[2]];
    }

    let n = responses.len() as f64;
    let mean_y = responses.iter().sum::<f64>() / n;
    let ss_tot: f64 = responses.iter().map(|&y| (y - mean_y).powi(2)).sum();
    let r2 = if ss_tot == 0.0 {
        1.0
    } else {
        1.0 - ss_res / ss_tot
    };

    let mut rec = RecordMap::new();
    rec.insert("ic50".to_string(), Value::Float(p[0].exp()));
    rec.insert("slope".to_string(), Value::Float(p[1]));
    rec.insert("top".to_string(), Value::Float(p[2]));
    rec.insert("bottom".to_string(), Value::Float(p[3]));
    rec.insert("r2".to_string(), Value::Float(r2));

    Ok(Value::Record((rec).into()))
}

// ── dose_response_curve ──────────────────────────────────────────────

fn builtin_dose_response_curve(args: Vec<Value>) -> Result<Value> {
    let concentrations = require_f64_list(&args[0], "dose_response_curve")?;
    let ic50 = bl_core::bio_rows::known_number(&args[1], "dose_response_curve")?;
    let slope = bl_core::bio_rows::known_number(&args[2], "dose_response_curve")?;
    let top = bl_core::bio_rows::known_number(&args[3], "dose_response_curve")?;
    let bottom = bl_core::bio_rows::known_number(&args[4], "dose_response_curve")?;

    let result: Vec<Value> = concentrations
        .iter()
        .map(|&c| Value::Float(four_pl(c, ic50, slope, top, bottom)))
        .collect();

    Ok(Value::List((result).into()))
}

// ── auc_response ─────────────────────────────────────────────────────

fn builtin_auc_response(args: Vec<Value>) -> Result<Value> {
    let concentrations = require_f64_list(&args[0], "auc_response")?;
    let viabilities = require_f64_list(&args[1], "auc_response")?;

    if concentrations.len() != viabilities.len() || concentrations.len() < 2 {
        return Ok(Value::Float(0.0));
    }

    // Sort by concentration
    let mut pairs: Vec<(f64, f64)> = concentrations
        .iter()
        .zip(viabilities.iter())
        .map(|(&c, &v)| (c, v))
        .collect();
    pairs.sort_by(|a, b| a.0.order(&b.0));

    let min_c = pairs[0].0;
    let max_c = pairs[pairs.len() - 1].0;
    let log_range = if min_c > 0.0 && max_c > min_c {
        (max_c / min_c).log10()
    } else {
        1.0
    };

    // Trapezoidal integration over log10(concentration)
    let mut auc = 0.0f64;
    for i in 1..pairs.len() {
        let lc0 = if pairs[i - 1].0 > 0.0 {
            pairs[i - 1].0.log10()
        } else {
            continue;
        };
        let lc1 = if pairs[i].0 > 0.0 {
            pairs[i].0.log10()
        } else {
            continue;
        };
        let dlc = lc1 - lc0;
        auc += (pairs[i - 1].1 + pairs[i].1) * 0.5 * dlc;
    }

    // Normalize by log range
    let normalized = if log_range > 0.0 {
        auc / log_range
    } else {
        0.0
    };
    Ok(Value::Float(normalized))
}

// ── bliss_synergy ─────────────────────────────────────────────────────

fn builtin_bliss_synergy(args: Vec<Value>) -> Result<Value> {
    let viab_a = bl_core::bio_rows::known_number(&args[0], "bliss_synergy")?;
    let viab_b = bl_core::bio_rows::known_number(&args[1], "bliss_synergy")?;
    let viab_combo = bl_core::bio_rows::known_number(&args[2], "bliss_synergy")?;

    // Under Bliss independence the surviving fractions multiply. The excess
    // is how much more the combination kills than that, in percentage points:
    // positive is synergy, negative antagonism.
    let expected = (viab_a / 100.0) * (viab_b / 100.0) * 100.0;
    Ok(Value::Float(expected - viab_combo))
}

// ── loewe_synergy ────────────────────────────────────────────────────

fn builtin_loewe_synergy(args: Vec<Value>) -> Result<Value> {
    let ic50_a = bl_core::bio_rows::known_number(&args[0], "loewe_synergy")?;
    let ic50_b = bl_core::bio_rows::known_number(&args[1], "loewe_synergy")?;
    let conc_a = bl_core::bio_rows::known_number(&args[2], "loewe_synergy")?;
    let conc_b = bl_core::bio_rows::known_number(&args[3], "loewe_synergy")?;
    let effect = bl_core::bio_rows::known_number(&args[4], "loewe_synergy")?;
    let fail = |message: &str| {
        Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("loewe_synergy(): {message}"),
            None,
        ))
    };
    if !(ic50_a > 0.0 && ic50_b > 0.0) {
        return fail("both IC50 values must be greater than 0");
    }
    if !(effect > 0.0 && effect < 100.0) {
        return fail("the observed effect is a percent inhibition strictly between 0 and 100");
    }

    // The dose of each drug that alone gives the observed effect, from the
    // median-effect equation with slope 1: D = IC50 * fa / (1 - fa). The
    // combination index is the share of those doses actually used; the
    // result is 1 - CI, so positive is synergy.
    let odds = (effect / 100.0) / (1.0 - effect / 100.0);
    let ci = conc_a / (ic50_a * odds) + conc_b / (ic50_b * odds);
    Ok(Value::Float(1.0 - ci))
}

// ── drug_rank ────────────────────────────────────────────────────────

fn builtin_drug_rank(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "drug_rank")?.clone();
    let ascending = if args.len() > 1 {
        match &args[1] {
            Value::Bool(b) => *b,
            _ => true,
        }
    } else {
        true
    };

    let ic50_col = table
        .columns
        .iter()
        .position(|c| c == "ic50")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                "drug_rank(): column 'ic50' not found".to_string(),
                None,
            )
        })?;

    // Collect (row_index, ic50_value) and sort
    let mut indexed: Vec<(usize, f64)> = table
        .rows
        .iter()
        .enumerate()
        .map(|(i, row)| match &row[ic50_col] {
            // A drug without an IC50 comes last, either way round.
            Value::Nil => Ok((i, f64::NAN)),
            Value::Float(f) if f.is_nan() => Ok((i, f64::NAN)),
            ic50 => Ok((i, bl_core::bio_rows::known_number(ic50, "drug_rank")?)),
        })
        .collect::<Result<_>>()?;

    if ascending {
        indexed.sort_by(|a, b| a.1.order(&b.1));
    } else {
        indexed.sort_by(|a, b| a.1.order_down(&b.1));
    }

    let mut out_columns = table.columns.clone();
    out_columns.push("rank".to_string());

    let rows: Vec<Vec<Value>> = indexed
        .iter()
        .enumerate()
        .map(|(rank, (orig_idx, ic50))| {
            let mut row = table.rows[*orig_idx].clone();
            row.push(if ic50.is_nan() {
                Value::Nil
            } else {
                Value::Int((rank + 1) as i64)
            });
            row
        })
        .collect();

    Ok(Value::Table(Table::new(out_columns, rows)))
}
