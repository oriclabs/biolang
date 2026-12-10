//! Log-logistic dose-response models, as R's drc fits them: LL.4
//!
//!   f(x) = c + (d - c) / (1 + exp(b (log x - log e)))
//!
//! and LL.5, the same with the denominator raised to the power f. `d` is the
//! response with no drug when b > 0 (a falling curve) and the upper plateau
//! when b < 0 (a rising curve such as an ELISA standard); `e` is the dose
//! halfway between the plateaus.
//!
//! Least squares by Levenberg-Marquardt from drc's self-starting values and a
//! few spread-out starts. Standard errors use the full Hessian of the
//! residual sum of squares, as drc's vcov does, so they match drc and not
//! nls. Effective doses and back-calculated concentrations get delta-method
//! standard errors over every estimated parameter.

use bl_core::bio_core::stats_ops::{students_t_quantile, students_t_sf};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::matrix::Matrix;
use bl_core::value::{Arity, RecordMap, Table, Value};
use std::sync::Arc;

pub fn dose_response_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("fit_dose_response", Arity::Range(2, 3)),
        ("effective_dose", Arity::Range(2, 3)),
        ("back_calculate", Arity::Range(2, 3)),
        ("predict_dose_response", Arity::Range(2, 3)),
    ]
}

pub fn is_dose_response_builtin(name: &str) -> bool {
    matches!(
        name,
        "fit_dose_response" | "effective_dose" | "back_calculate" | "predict_dose_response"
    )
}

pub fn call_dose_response_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "fit_dose_response" => builtin_fit(args),
        "effective_dose" => builtin_effective_dose(args),
        "back_calculate" => builtin_back_calculate(args),
        "predict_dose_response" => builtin_predict(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown dose-response builtin '{name}'"),
            None,
        )),
    }
}

const NAMES: [&str; 5] = ["b", "c", "d", "e", "f"];

fn error(message: impl Into<String>) -> BioLangError {
    BioLangError::type_error(message.into(), None)
}

// ── The model ───────────────────────────────────────────────────────────────

/// log(1 + exp(t)) without overflow.
fn log1p_exp(t: f64) -> f64 {
    if t > 30.0 {
        t + (-t).exp().ln_1p()
    } else {
        t.exp().ln_1p()
    }
}

fn model_value(x: f64, p: &[f64; 5]) -> f64 {
    let [b, c, d, e, f] = *p;
    if x <= 0.0 {
        return if b > 0.0 {
            d
        } else if b < 0.0 {
            c
        } else {
            c + (d - c) * 2f64.powf(-f)
        };
    }
    let t = b * (x.ln() - e.ln());
    c + (d - c) * (-f * log1p_exp(t)).exp()
}

/// Gradient of the model in (b, c, d, e, f), computed in logs so that a very
/// steep or very flat point cannot overflow.
fn model_gradient(x: f64, p: &[f64; 5]) -> [f64; 5] {
    let [b, c, d, e, f] = *p;
    if x <= 0.0 {
        return if b > 0.0 {
            [0.0, 0.0, 1.0, 0.0, 0.0]
        } else if b < 0.0 {
            [0.0, 1.0, 0.0, 0.0, 0.0]
        } else {
            let half = 2f64.powf(-f);
            [0.0, 1.0 - half, half, 0.0, -(d - c) * half * 2f64.ln()]
        };
    }
    let lx = x.ln() - e.ln();
    let t = b * lx;
    let log_g = log1p_exp(t);
    let g_f = (-f * log_g).exp();
    // (d - c) f u / g^(f + 1)
    let common = (d - c) * f * (t - (f + 1.0) * log_g).exp();
    [
        -common * lx,
        1.0 - g_f,
        g_f,
        common * b / e,
        -(d - c) * g_f * log_g,
    ]
}

struct Data {
    x: Vec<f64>,
    y: Vec<f64>,
}

impl Data {
    fn rss(&self, p: &[f64; 5]) -> f64 {
        self.x
            .iter()
            .zip(&self.y)
            .map(|(x, y)| (y - model_value(*x, p)).powi(2))
            .sum()
    }
}

// ── Fitting ─────────────────────────────────────────────────────────────────

/// Which parameters are estimated, and the values of the others.
struct Spec {
    free: Vec<usize>,
    fixed: [Option<f64>; 5],
}

impl Spec {
    /// Internal coordinates: e and f on the log scale, which keeps them
    /// positive and makes the search better behaved.
    fn to_internal(&self, p: &[f64; 5]) -> Vec<f64> {
        self.free
            .iter()
            .map(|&i| if i >= 3 { p[i].ln() } else { p[i] })
            .collect()
    }

    fn from_internal(&self, theta: &[f64], base: &[f64; 5]) -> [f64; 5] {
        let mut p = *base;
        for (k, &i) in self.free.iter().enumerate() {
            p[i] = if i >= 3 { theta[k].exp() } else { theta[k] };
        }
        for (i, value) in self.fixed.iter().enumerate() {
            if let Some(v) = value {
                p[i] = *v;
            }
        }
        p
    }
}

/// Solve a small symmetric system by Gaussian elimination with pivoting.
fn solve(mut a: Vec<Vec<f64>>, mut rhs: Vec<f64>) -> Option<Vec<f64>> {
    let n = rhs.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        rhs.swap(col, pivot);
        for row in (col + 1)..n {
            let factor = a[row][col] / a[col][col];
            for k in col..n {
                a[row][k] -= factor * a[col][k];
            }
            rhs[row] -= factor * rhs[col];
        }
    }
    let mut out = vec![0.0; n];
    for row in (0..n).rev() {
        let mut sum = rhs[row];
        for k in (row + 1)..n {
            sum -= a[row][k] * out[k];
        }
        out[row] = sum / a[row][row];
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn invert(a: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    let mut columns = Vec::with_capacity(n);
    for j in 0..n {
        let mut unit = vec![0.0; n];
        unit[j] = 1.0;
        columns.push(solve(a.to_vec(), unit)?);
    }
    Some(
        (0..n)
            .map(|i| (0..n).map(|j| columns[j][i]).collect())
            .collect(),
    )
}

/// Levenberg-Marquardt from one start. Returns the parameters and the RSS.
fn levenberg_marquardt(data: &Data, spec: &Spec, start: &[f64; 5]) -> Option<([f64; 5], f64)> {
    let k = spec.free.len();
    let mut theta = spec.to_internal(start);
    if theta.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut p = spec.from_internal(&theta, start);
    let mut rss = data.rss(&p);
    if !rss.is_finite() {
        return None;
    }
    let mut lambda = 1e-3;
    let mut quiet = 0;
    for _ in 0..2000 {
        // J in internal coordinates, and J'J, J'r.
        let mut jtj = vec![vec![0.0; k]; k];
        let mut jtr = vec![0.0; k];
        for (x, y) in data.x.iter().zip(&data.y) {
            let gradient = model_gradient(*x, &p);
            let row: Vec<f64> = spec
                .free
                .iter()
                .map(|&i| {
                    if i >= 3 {
                        gradient[i] * p[i]
                    } else {
                        gradient[i]
                    }
                })
                .collect();
            let r = y - model_value(*x, &p);
            for a in 0..k {
                jtr[a] += row[a] * r;
                for b in 0..k {
                    jtj[a][b] += row[a] * row[b];
                }
            }
        }
        let mut improved = false;
        for _ in 0..60 {
            let mut damped = jtj.clone();
            for a in 0..k {
                damped[a][a] += lambda * jtj[a][a].max(1e-12);
            }
            let Some(step) = solve(damped, jtr.clone()) else {
                lambda *= 10.0;
                continue;
            };
            let candidate: Vec<f64> = theta.iter().zip(&step).map(|(t, s)| t + s).collect();
            let q = spec.from_internal(&candidate, &p);
            let new_rss = data.rss(&q);
            if new_rss.is_finite() && new_rss <= rss {
                let gain = rss - new_rss;
                let small_step = step
                    .iter()
                    .zip(&theta)
                    .all(|(s, t)| s.abs() <= 1e-12 * (1.0 + t.abs()));
                theta = candidate;
                p = q;
                quiet = if gain <= 1e-15 * rss.max(1e-300) || small_step {
                    quiet + 1
                } else {
                    0
                };
                rss = new_rss;
                lambda = (lambda / 3.0).max(1e-12);
                improved = true;
                break;
            }
            lambda *= 4.0;
        }
        if !improved || quiet >= 3 {
            break;
        }
    }
    Some((p, rss))
}

/// drc's self-starter: plateaus from the extreme mean responses, then b and e
/// from regressing log((d - y) / (y - c)) on log dose.
fn self_start(data: &Data, spec: &Spec) -> [f64; 5] {
    let mut doses: Vec<f64> = data.x.clone();
    doses.sort_by(f64::total_cmp);
    doses.dedup();
    let means: Vec<(f64, f64)> = doses
        .iter()
        .map(|d| {
            let ys: Vec<f64> = data
                .x
                .iter()
                .zip(&data.y)
                .filter(|(x, _)| *x == d)
                .map(|(_, y)| *y)
                .collect();
            (*d, ys.iter().sum::<f64>() / ys.len() as f64)
        })
        .collect();
    let low = means.iter().map(|m| m.1).fold(f64::INFINITY, f64::min);
    let high = means.iter().map(|m| m.1).fold(f64::NEG_INFINITY, f64::max);
    let slack = 0.001 * (high - low).abs().max(1e-12);
    let c = spec.fixed[1].unwrap_or(low - slack);
    let d = spec.fixed[2].unwrap_or(high + slack);
    let points: Vec<(f64, f64)> = data
        .x
        .iter()
        .zip(&data.y)
        .filter(|(x, y)| **x > 0.0 && **y > c.min(d) && **y < c.max(d))
        .map(|(x, y)| (x.ln(), ((d - y) / (y - c)).ln()))
        .filter(|(_, z)| z.is_finite())
        .collect();
    let positive: Vec<f64> = doses.iter().copied().filter(|d| *d > 0.0).collect();
    let median_dose = positive.get(positive.len() / 2).copied().unwrap_or(1.0);
    let (mut b, mut e) = (1.0, median_dose);
    if points.len() >= 2 {
        let n = points.len() as f64;
        let mx = points.iter().map(|p| p.0).sum::<f64>() / n;
        let mz = points.iter().map(|p| p.1).sum::<f64>() / n;
        let sxx: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
        let sxz: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - mz)).sum();
        if sxx > 0.0 && sxz != 0.0 {
            b = sxz / sxx;
            e = (mx - mz / b).exp();
        }
    }
    if !e.is_finite() || e <= 0.0 {
        e = median_dose;
    }
    let mut p = [b, c, d, e, 1.0];
    for (i, value) in spec.fixed.iter().enumerate() {
        if let Some(v) = value {
            p[i] = *v;
        }
    }
    p
}

fn best_fit(data: &Data, spec: &Spec, starts: Vec<[f64; 5]>) -> Option<([f64; 5], f64)> {
    let mut best: Option<([f64; 5], f64)> = None;
    for start in starts {
        if let Some((p, rss)) = levenberg_marquardt(data, spec, &start) {
            if best.as_ref().is_none_or(|(_, r)| rss < *r) {
                best = Some((p, rss));
            }
        }
    }
    best
}

/// Gradient of the RSS in the original free parameters.
fn rss_gradient(data: &Data, spec: &Spec, p: &[f64; 5]) -> Vec<f64> {
    let mut out = vec![0.0; spec.free.len()];
    for (x, y) in data.x.iter().zip(&data.y) {
        let r = y - model_value(*x, p);
        let gradient = model_gradient(*x, p);
        for (k, &i) in spec.free.iter().enumerate() {
            out[k] -= 2.0 * r * gradient[i];
        }
    }
    out
}

/// The full Hessian of the RSS, by central differences of its analytic
/// gradient.
fn rss_hessian(data: &Data, spec: &Spec, p: &[f64; 5]) -> Vec<Vec<f64>> {
    let k = spec.free.len();
    let mut h = vec![vec![0.0; k]; k];
    for (a, &i) in spec.free.iter().enumerate() {
        let step = 1e-5 * p[i].abs().max(1e-3);
        let mut up = *p;
        let mut down = *p;
        up[i] += step;
        down[i] -= step;
        let gu = rss_gradient(data, spec, &up);
        let gd = rss_gradient(data, spec, &down);
        for b in 0..k {
            h[a][b] = (gu[b] - gd[b]) / (2.0 * step);
        }
    }
    for a in 0..k {
        for b in (a + 1)..k {
            let mean = 0.5 * (h[a][b] + h[b][a]);
            h[a][b] = mean;
            h[b][a] = mean;
        }
    }
    h
}

fn numbers(value: &Value, func: &str, what: &str) -> Result<Vec<Option<f64>>> {
    match value {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Nil => Ok(None),
                other => other
                    .as_float()
                    .filter(|f| f.is_finite())
                    .map(Some)
                    .ok_or_else(|| {
                        error(format!(
                            "{func}() {what} must be numbers, got {}",
                            other.type_of()
                        ))
                    }),
            })
            .collect(),
        other => Err(error(format!(
            "{func}() {what} must be a List of numbers, got {}",
            other.type_of()
        ))),
    }
}

/// fit_dose_response(dose, response, {model, fixed}) — drc's drm(response ~
/// dose, fct = LL.4()) or LL.5(). `fixed` holds parameters to keep at a value,
/// such as {c: 0} for a curve that falls to zero. Missing responses are
/// dropped with their dose.
fn builtin_fit(args: Vec<Value>) -> Result<Value> {
    let func = "fit_dose_response";
    let dose = numbers(&args[0], func, "doses")?;
    let response = numbers(&args[1], func, "responses")?;
    if dose.len() != response.len() {
        return Err(error(format!(
            "{func}() doses and responses must be the same length ({} and {})",
            dose.len(),
            response.len()
        )));
    }
    let empty = RecordMap::new();
    let opts = match args.get(2) {
        None => &empty,
        Some(Value::Record(r)) => r.as_ref(),
        Some(other) => {
            return Err(error(format!(
                "{func}() options must be Record, got {}",
                other.type_of()
            )))
        }
    };
    for key in opts.keys() {
        if !matches!(key.as_str(), "model" | "fixed") {
            return Err(error(format!(
                "{func}() unknown option '{key}' (expected: model, fixed)"
            )));
        }
    }
    let model = match opts.get("model") {
        None => "LL.4",
        Some(Value::Str(m)) if m == "LL.4" || m == "LL.5" => m.as_str(),
        Some(other) => {
            return Err(error(format!(
                "{func}() model must be \"LL.4\" or \"LL.5\", got {other}"
            )))
        }
    };
    let mut fixed: [Option<f64>; 5] = [None; 5];
    if model == "LL.4" {
        fixed[4] = Some(1.0);
    }
    match opts.get("fixed") {
        None => {}
        Some(Value::Record(values)) => {
            for (key, value) in values.iter() {
                let Some(i) = NAMES.iter().position(|n| n == key) else {
                    return Err(error(format!(
                        "{func}() fixed parameters are b, c, d, e and f, not '{key}'"
                    )));
                };
                if i == 4 && model == "LL.4" {
                    return Err(error(format!("{func}() f belongs to LL.5; LL.4 has f = 1")));
                }
                let v = value
                    .as_float()
                    .ok_or_else(|| error(format!("{func}() fixed {key} must be a number")))?;
                if i >= 3 && v <= 0.0 {
                    return Err(error(format!("{func}() fixed {key} must be positive")));
                }
                fixed[i] = Some(v);
            }
        }
        Some(other) => {
            return Err(error(format!(
                "{func}() fixed must be Record, got {}",
                other.type_of()
            )))
        }
    }
    let spec = Spec {
        free: (0..5).filter(|i| fixed[*i].is_none()).collect(),
        fixed,
    };
    let (x, y): (Vec<f64>, Vec<f64>) = dose
        .iter()
        .zip(&response)
        .filter_map(|(d, r)| Some(((*d)?, (*r)?)))
        .unzip();
    if x.iter().any(|d| *d < 0.0) {
        return Err(error(format!("{func}() doses cannot be negative")));
    }
    let k = spec.free.len();
    if x.len() <= k {
        return Err(error(format!(
            "{func}() needs at least {} complete dose-response pairs to estimate {k} parameters, got {}",
            k + 1,
            x.len()
        )));
    }
    let data = Data { x, y };

    // Starts: drc's self-start, then slopes and midpoints spread around it.
    let four = Spec {
        free: (0..4).filter(|i| fixed[*i].is_none()).collect(),
        fixed: {
            let mut f = fixed;
            f[4] = Some(1.0);
            f
        },
    };
    let base = self_start(&data, &four);
    let mut starts = vec![base];
    for b_scale in [1.0, 2.0, 0.5, -1.0] {
        for e_scale in [1.0, 10.0, 0.1] {
            let mut s = base;
            if four.fixed[0].is_none() {
                s[0] = base[0] * b_scale;
            }
            if four.fixed[3].is_none() {
                s[3] = base[3] * e_scale;
            }
            starts.push(s);
        }
    }
    let (mut p, mut rss) = best_fit(&data, &four, starts)
        .ok_or_else(|| error(format!("{func}() the fit failed to start")))?;
    // LL.4 gives the same curve with b negated and c and d swapped. drc
    // reports the one with d above c, so a rising curve has b < 0.
    if p[1] > p[2] && fixed[1].is_none() && fixed[2].is_none() {
        p.swap(1, 2);
        p[0] = -p[0];
    }
    if model == "LL.5" {
        let mut starts = Vec::new();
        for f0 in [1.0, 0.5, 2.0, 0.25, 4.0] {
            let mut s = p;
            s[4] = fixed[4].unwrap_or(f0);
            starts.push(s);
        }
        let (p5, rss5) = best_fit(&data, &spec, starts)
            .ok_or_else(|| error(format!("{func}() the LL.5 fit failed")))?;
        p = p5;
        rss = rss5;
    }

    let n = data.x.len();
    let df = (n - k) as f64;
    let sigma2 = rss / df;
    let hessian = rss_hessian(&data, &spec, &p);
    let vcov = invert(&hessian)
        .map(|inv| {
            inv.iter()
                .map(|row| row.iter().map(|v| 2.0 * sigma2 * v).collect::<Vec<f64>>())
                .collect::<Vec<_>>()
        })
        .filter(|v: &Vec<Vec<f64>>| (0..k).all(|i| v[i][i].is_finite() && v[i][i] >= 0.0));
    let converged = vcov.is_some() && rss_gradient(&data, &spec, &p).iter().all(|g| g.is_finite());

    let mut rows = Vec::with_capacity(k);
    for (a, &i) in spec.free.iter().enumerate() {
        let se = vcov.as_ref().map(|v| v[a][a].sqrt()).unwrap_or(f64::NAN);
        let t = p[i] / se;
        rows.push(vec![
            Value::Str(NAMES[i].into()),
            Value::Float(p[i]),
            Value::Float(se),
            Value::Float(t),
            Value::Float(2.0 * students_t_sf(t.abs(), df)),
        ]);
    }
    let coefficients = Table::new(
        ["term", "estimate", "std_error", "t_value", "p_value"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        rows,
    );
    let names: Vec<String> = spec.free.iter().map(|&i| NAMES[i].to_string()).collect();
    let flat: Vec<f64> = vcov
        .clone()
        .unwrap_or_else(|| vec![vec![f64::NAN; k]; k])
        .into_iter()
        .flatten()
        .collect();
    let mut matrix = Matrix::new(flat, k, k).map_err(error)?;
    matrix.row_names = Some(names.clone());
    matrix.col_names = Some(names);

    let mut record = RecordMap::new();
    record.insert("model".into(), Value::Str(model.into()));
    for (i, name) in NAMES.iter().enumerate() {
        if i < 4 || model == "LL.5" {
            record.insert((*name).into(), Value::Float(p[i]));
        }
    }
    record.insert("ed50".into(), Value::Float(relative_ed(&p, 50.0)));
    record.insert("coefficients".into(), Value::Table(coefficients));
    record.insert("rse".into(), Value::Float(sigma2.sqrt()));
    record.insert("df".into(), Value::Int(df as i64));
    record.insert("rss".into(), Value::Float(rss));
    record.insert("n".into(), Value::Int(n as i64));
    record.insert("converged".into(), Value::Bool(converged));
    record.insert("vcov".into(), Value::Matrix(Arc::new(matrix)));
    Ok(Value::Record(record.into()))
}

// ── Using a fit ─────────────────────────────────────────────────────────────

struct Fitted {
    p: [f64; 5],
    free: Vec<usize>,
    vcov: Vec<Vec<f64>>,
    df: f64,
}

fn fitted(value: &Value, func: &str) -> Result<Fitted> {
    let not_a_fit = || {
        error(format!(
            "{func}() takes the record fit_dose_response() returns"
        ))
    };
    let Value::Record(record) = value else {
        return Err(not_a_fit());
    };
    let get = |key: &str| record.get(key).and_then(Value::as_float);
    let mut p = [0.0, 0.0, 0.0, 0.0, 1.0];
    for (i, name) in NAMES.iter().enumerate().take(4) {
        p[i] = get(name).ok_or_else(not_a_fit)?;
    }
    if let Some(f) = get("f") {
        p[4] = f;
    }
    let Some(Value::Matrix(m)) = record.get("vcov") else {
        return Err(not_a_fit());
    };
    let names = m.row_names.clone().unwrap_or_default();
    let free: Vec<usize> = names
        .iter()
        .filter_map(|n| NAMES.iter().position(|x| x == n))
        .collect();
    if free.len() != m.nrow {
        return Err(not_a_fit());
    }
    let vcov = (0..m.nrow)
        .map(|i| (0..m.ncol).map(|j| m.data[i * m.ncol + j]).collect())
        .collect();
    let df = get("df").ok_or_else(not_a_fit)?;
    Ok(Fitted { p, free, vcov, df })
}

fn relative_ed(p: &[f64; 5], percent: f64) -> f64 {
    let [b, _, _, e, f] = *p;
    let percent = if b < 0.0 { 100.0 - percent } else { percent };
    e * ((1.0 - percent / 100.0).powf(-1.0 / f) - 1.0).powf(1.0 / b)
}

/// The dose at which the curve reaches the response `y`, or NaN outside it.
fn absolute_ed(p: &[f64; 5], y: f64) -> f64 {
    let [b, c, d, e, f] = *p;
    let q = (y - c) / (d - c);
    if !(q > 0.0 && q < 1.0) {
        return f64::NAN;
    }
    e * (q.powf(-1.0 / f) - 1.0).powf(1.0 / b)
}

/// Delta-method standard error of `g` at the fit, with the gradient by
/// central differences in the estimated parameters.
fn delta_se(fit: &Fitted, g: &dyn Fn(&[f64; 5]) -> f64) -> f64 {
    let gradient: Vec<f64> = fit
        .free
        .iter()
        .map(|&i| {
            let step = 1e-6 * fit.p[i].abs().max(1e-6);
            let mut up = fit.p;
            let mut down = fit.p;
            up[i] += step;
            down[i] -= step;
            (g(&up) - g(&down)) / (2.0 * step)
        })
        .collect();
    let mut variance = 0.0;
    for a in 0..gradient.len() {
        for b in 0..gradient.len() {
            variance += gradient[a] * fit.vcov[a][b] * gradient[b];
        }
    }
    variance.max(0.0).sqrt()
}

fn level_option(
    args: &[Value],
    index: usize,
    func: &str,
    allowed: &[&str],
) -> Result<(f64, RecordMap)> {
    let opts = match args.get(index) {
        None => RecordMap::new(),
        Some(Value::Record(r)) => r.as_ref().clone(),
        Some(other) => {
            return Err(error(format!(
                "{func}() options must be Record, got {}",
                other.type_of()
            )))
        }
    };
    for key in opts.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(error(format!(
                "{func}() unknown option '{key}' (expected: {})",
                allowed.join(", ")
            )));
        }
    }
    let level = match opts.get("level") {
        None => 0.95,
        Some(v) => v
            .as_float()
            .filter(|l| *l > 0.0 && *l < 1.0)
            .ok_or_else(|| error(format!("{func}() level must be between 0 and 1")))?,
    };
    Ok((level, opts))
}

fn interval_rows(
    fit: &Fitted,
    inputs: &[f64],
    level: f64,
    value: &dyn Fn(&[f64; 5], f64) -> f64,
) -> Vec<Vec<Value>> {
    let t = students_t_quantile(1.0 - (1.0 - level) / 2.0, fit.df);
    inputs
        .iter()
        .map(|&input| {
            let estimate = value(&fit.p, input);
            if !estimate.is_finite() {
                return vec![
                    Value::Float(input),
                    Value::Nil,
                    Value::Nil,
                    Value::Nil,
                    Value::Nil,
                ];
            }
            let se = delta_se(fit, &|p| value(p, input));
            vec![
                Value::Float(input),
                Value::Float(estimate),
                Value::Float(se),
                Value::Float(estimate - t * se),
                Value::Float(estimate + t * se),
            ]
        })
        .collect()
}

fn required_numbers(value: &Value, func: &str, what: &str) -> Result<Vec<f64>> {
    let values = match value {
        Value::Int(_) | Value::Float(_) => vec![value.as_float()],
        other => numbers(other, func, what)?,
    };
    values
        .into_iter()
        .map(|v| v.ok_or_else(|| error(format!("{func}() {what} cannot be nil"))))
        .collect()
}

fn columns(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

/// effective_dose(fit, levels, {type, level}) — drc's ED(): the dose giving
/// each percentage of the full effect (type "relative", the default; counted
/// from the no-drug end) or each response value (type "absolute"), with
/// delta-method standard errors and t intervals.
fn builtin_effective_dose(args: Vec<Value>) -> Result<Value> {
    let func = "effective_dose";
    let fit = fitted(&args[0], func)?;
    let levels = required_numbers(&args[1], func, "levels")?;
    let (level, opts) = level_option(&args, 2, func, &["type", "level"])?;
    let absolute = match opts.get("type") {
        None => false,
        Some(Value::Str(t)) if t == "relative" => false,
        Some(Value::Str(t)) if t == "absolute" => true,
        Some(other) => {
            return Err(error(format!(
                "{func}() type must be \"relative\" or \"absolute\", got {other}"
            )))
        }
    };
    if !absolute && levels.iter().any(|p| !(*p > 0.0 && *p < 100.0)) {
        return Err(error(format!(
            "{func}() relative levels are percentages between 0 and 100"
        )));
    }
    let rows = if absolute {
        interval_rows(&fit, &levels, level, &absolute_ed)
    } else {
        interval_rows(&fit, &levels, level, &relative_ed)
    };
    Ok(Value::Table(Table::new(
        columns(&["level", "estimate", "std_error", "lower", "upper"]),
        rows,
    )))
}

/// back_calculate(fit, responses, {level}) — concentrations of unknowns read
/// off a standard curve, such as ODs on an ELISA standard. A response beyond
/// the curve's plateaus has no concentration (nil).
fn builtin_back_calculate(args: Vec<Value>) -> Result<Value> {
    let func = "back_calculate";
    let fit = fitted(&args[0], func)?;
    let responses = required_numbers(&args[1], func, "responses")?;
    let (level, _) = level_option(&args, 2, func, &["level"])?;
    Ok(Value::Table(Table::new(
        columns(&["response", "concentration", "std_error", "lower", "upper"]),
        interval_rows(&fit, &responses, level, &absolute_ed),
    )))
}

/// predict_dose_response(fit, doses, {level}) — the fitted curve at each dose
/// with a confidence interval, as drc's predict(interval = "confidence").
fn builtin_predict(args: Vec<Value>) -> Result<Value> {
    let func = "predict_dose_response";
    let fit = fitted(&args[0], func)?;
    let doses = required_numbers(&args[1], func, "doses")?;
    if doses.iter().any(|d| *d < 0.0) {
        return Err(error(format!("{func}() doses cannot be negative")));
    }
    let (level, _) = level_option(&args, 2, func, &["level"])?;
    Ok(Value::Table(Table::new(
        columns(&["dose", "prediction", "std_error", "lower", "upper"]),
        interval_rows(&fit, &doses, level, &|p, x| model_value(x, p)),
    )))
}
