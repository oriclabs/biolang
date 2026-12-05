//! Nonlinear least squares by Levenberg-Marquardt.
//!
//! The caller supplies the residuals at a parameter vector; derivatives are
//! taken numerically by central differences. Each step solves the damped
//! problem by Householder QR on the stacked matrix `[J; sqrt(lambda) D]`,
//! never forming `J^T J`, which would square the condition number and cost
//! half the digits on the collinear problems (sums of exponentials, rational
//! functions) that nonlinear fitting is full of.

/// How long to keep going and how close is close enough.
#[derive(Debug, Clone)]
pub struct NlsOptions {
    pub max_iter: usize,
    /// Stop when no parameter moves by more than this fraction of itself.
    pub tol: f64,
    /// How large a change in a residual can be and still be rounding: about
    /// machine epsilon times the largest value the model predicts. Zero when
    /// not known. It tells a slope that is really nothing from one measured
    /// with a step too small to register.
    pub noise: f64,
}

impl Default for NlsOptions {
    fn default() -> Self {
        Self {
            max_iter: 1000,
            tol: 1e-12,
            noise: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NlsFit {
    pub params: Vec<f64>,
    /// NaN where the data do not determine a parameter.
    pub std_errors: Vec<f64>,
    pub residuals: Vec<f64>,
    pub rss: f64,
    /// Residual standard deviation, `sqrt(rss / df)`.
    pub sigma: f64,
    pub df: usize,
    pub iterations: usize,
    pub converged: bool,
}

/// Why the residuals could not be had at a parameter vector.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// The model has no value here: a logarithm of a negative number, a
    /// division by zero. A trial step that lands on one is shortened.
    Undefined(String),
    /// Something that trying elsewhere will not cure: the run was
    /// interrupted, a permission was refused, the model has a mistake in it.
    /// The fit ends at once and reports it.
    Abort(String),
}

/// Why there is no fit.
#[derive(Debug, Clone, PartialEq)]
pub enum FitError {
    /// The model could not be evaluated: at the starting values, or because
    /// it asked to stop. Carries the model's own message.
    Model(String),
    /// The problem as posed cannot be fitted.
    Problem(String),
}

impl std::fmt::Display for FitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FitError::Model(message) | FitError::Problem(message) => f.write_str(message),
        }
    }
}

/// The residuals at `at`, `None` where the model is undefined or not finite
/// there, and an error only when the model asked for the fit to stop.
fn attempt<F>(residuals: &mut F, at: &[f64], n: usize) -> Result<Option<Vec<f64>>, FitError>
where
    F: FnMut(&[f64]) -> Result<Vec<f64>, Stop>,
{
    match residuals(at) {
        Ok(r) if r.len() == n && finite(&r) => Ok(Some(r)),
        Ok(_) | Err(Stop::Undefined(_)) => Ok(None),
        Err(Stop::Abort(message)) => Err(FitError::Model(message)),
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}

/// Least-squares solution of `a x = b` by Householder QR, for at least as
/// many rows as columns. Leaves R in the upper triangle of `a`. `None` when a
/// column is entirely zero below the rows already eliminated.
fn qr_solve(a: &mut [Vec<f64>], b: &mut [f64]) -> Option<Vec<f64>> {
    let m = a.len();
    let n = a.first().map(|row| row.len()).unwrap_or(0);
    let mut v = vec![0.0; m];
    for k in 0..n {
        let norm = (k..m).map(|i| a[i][k] * a[i][k]).sum::<f64>().sqrt();
        if norm == 0.0 || !norm.is_finite() {
            return None;
        }
        let alpha = if a[k][k] > 0.0 { -norm } else { norm };
        for i in k..m {
            v[i] = a[i][k];
        }
        v[k] -= alpha;
        let vnorm2: f64 = (k..m).map(|i| v[i] * v[i]).sum();
        if vnorm2 > 0.0 {
            for j in (k + 1)..n {
                let f = 2.0 * (k..m).map(|i| v[i] * a[i][j]).sum::<f64>() / vnorm2;
                for i in k..m {
                    a[i][j] -= f * v[i];
                }
            }
            let f = 2.0 * (k..m).map(|i| v[i] * b[i]).sum::<f64>() / vnorm2;
            for i in k..m {
                b[i] -= f * v[i];
            }
        }
        a[k][k] = alpha;
        for row in a.iter_mut().take(m).skip(k + 1) {
            row[k] = 0.0;
        }
    }
    let mut x = vec![0.0; n];
    for k in (0..n).rev() {
        let tail: f64 = ((k + 1)..n).map(|j| a[k][j] * x[j]).sum();
        x[k] = (b[k] - tail) / a[k][k];
    }
    finite(&x).then_some(x)
}

/// d(residual i)/d(parameter j) by central differences, falling back to a
/// one-sided difference where the model is undefined on one side.
fn jacobian<F>(
    residuals: &mut F,
    params: &[f64],
    at: &[f64],
    noise: f64,
) -> Result<Vec<Vec<f64>>, FitError>
where
    F: FnMut(&[f64]) -> Result<Vec<f64>, Stop>,
{
    let n = at.len();
    let mut jac = vec![vec![0.0; params.len()]; n];
    let mut probe = params.to_vec();
    // The step for a parameter that is exactly zero, and the most a step is
    // widened to for one that is nearly zero.
    let widest = f64::EPSILON.cbrt() * 1e-3;
    for j in 0..params.len() {
        let size = if params[j] != 0.0 {
            params[j].abs()
        } else {
            1e-3
        };
        let mut h = f64::EPSILON.cbrt() * size;
        // A parameter that has shrunk to a subnormal makes the step underflow
        // to nothing, and a zero-width difference is 0/0 in every row.
        if params[j] + h == params[j] - h {
            h = widest;
        }
        loop {
            probe[j] = params[j] + h;
            let up = probe[j];
            let plus = attempt(residuals, &probe, n)?;
            probe[j] = params[j] - h;
            let down = probe[j];
            let minus = attempt(residuals, &probe, n)?;
            probe[j] = params[j];
            // The largest change the step made to any residual.
            let moved = |far: &[f64], near: &[f64]| {
                far.iter()
                    .zip(near)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max)
            };
            let change = match (&plus, &minus) {
                (Some(plus), Some(minus)) => moved(plus, minus),
                (Some(plus), None) => moved(plus, at),
                (None, Some(minus)) => moved(at, minus),
                (None, None) => {
                    return Err(FitError::Problem(format!(
                        "the model cannot be evaluated around parameter {} = {}",
                        j + 1,
                        params[j]
                    )))
                }
            };
            // A parameter whose answer is zero ends a search a rounding error
            // away from it, at 1e-12 say, and a step sized by that is too
            // small to change the model's output by one bit: the parameter
            // then looks as if it has no effect. When a step changes nothing
            // above rounding, take a wider one, up to the step a parameter
            // of exactly zero gets. A parameter that really has no effect
            // still shows none.
            if change <= 1e4 * noise && h < widest {
                h = (h * 10.0).min(widest);
                continue;
            }
            match (plus, minus) {
                (Some(plus), Some(minus)) => {
                    for i in 0..n {
                        jac[i][j] = (plus[i] - minus[i]) / (up - down);
                    }
                }
                (Some(plus), None) => {
                    for i in 0..n {
                        jac[i][j] = (plus[i] - at[i]) / (up - params[j]);
                    }
                }
                (None, Some(minus)) => {
                    for i in 0..n {
                        jac[i][j] = (at[i] - minus[i]) / (params[j] - down);
                    }
                }
                (None, None) => unreachable!("handled above"),
            }
            break;
        }
    }
    Ok(jac)
}

/// The largest cosine between the residual vector and a Jacobian column: zero
/// at a minimum, where the residuals are orthogonal to every direction the
/// parameters can move the fit.
fn gradient_cosine(jac: &[Vec<f64>], r: &[f64]) -> f64 {
    let rnorm = dot(r, r).sqrt();
    if rnorm == 0.0 {
        return 0.0;
    }
    let p = jac.first().map(|row| row.len()).unwrap_or(0);
    (0..p)
        .map(|j| {
            let norm = jac.iter().map(|row| row[j] * row[j]).sum::<f64>().sqrt();
            if norm == 0.0 {
                0.0
            } else {
                (jac.iter().zip(r).map(|(row, ri)| row[j] * ri).sum::<f64>() / (norm * rnorm)).abs()
            }
        })
        .fold(0.0, f64::max)
}

/// Standard errors from `sigma^2 (J^T J)^-1`, computed as `R^-1 R^-T` from a
/// QR of the column-scaled Jacobian.
fn standard_errors(jac: &[Vec<f64>], sigma: f64) -> Vec<f64> {
    let p = jac.first().map(|row| row.len()).unwrap_or(0);
    let nan = vec![f64::NAN; p];
    let scale: Vec<f64> = (0..p)
        .map(|j| jac.iter().map(|row| row[j] * row[j]).sum::<f64>().sqrt())
        .collect();
    if scale.iter().any(|s| *s == 0.0 || !s.is_finite()) {
        return nan;
    }
    let mut a: Vec<Vec<f64>> = jac
        .iter()
        .map(|row| row.iter().zip(&scale).map(|(v, s)| v / s).collect())
        .collect();
    let mut b = vec![0.0; a.len()];
    if qr_solve(&mut a, &mut b).is_none() {
        return nan;
    }
    let largest = (0..p).map(|k| a[k][k].abs()).fold(0.0, f64::max);
    if (0..p).any(|k| a[k][k].abs() <= 1e-14 * largest) {
        return nan;
    }
    let mut inv = vec![vec![0.0; p]; p];
    for j in 0..p {
        inv[j][j] = 1.0 / a[j][j];
        for i in (0..j).rev() {
            let sum: f64 = ((i + 1)..=j).map(|k| a[i][k] * inv[k][j]).sum();
            inv[i][j] = -sum / a[i][i];
        }
    }
    (0..p)
        .map(|i| {
            let var: f64 = (i..p).map(|k| inv[i][k] * inv[i][k]).sum();
            sigma * var.sqrt() / scale[i]
        })
        .collect()
}

/// Minimise the sum of squared residuals from `start`.
///
/// `residuals` may return `Err` where the model is undefined (a logarithm of
/// a negative number, say): a trial step that lands there is shortened. It
/// must succeed at `start`.
pub fn fit<F>(mut residuals: F, start: &[f64], options: &NlsOptions) -> Result<NlsFit, FitError>
where
    F: FnMut(&[f64]) -> Result<Vec<f64>, Stop>,
{
    let p = start.len();
    if p == 0 {
        return Err(FitError::Problem("there are no parameters to fit".into()));
    }
    if !finite(start) {
        return Err(FitError::Problem(
            "the starting values must be finite numbers".into(),
        ));
    }
    let mut params = start.to_vec();
    let mut r = match residuals(&params) {
        Ok(r) => r,
        Err(Stop::Undefined(message)) | Err(Stop::Abort(message)) => {
            return Err(FitError::Model(message))
        }
    };
    let n = r.len();
    if n <= p {
        return Err(FitError::Problem(format!(
            "{n} observations cannot determine {p} parameters: more observations than parameters are needed"
        )));
    }
    if !finite(&r) {
        return Err(FitError::Problem(
            "the model is not a finite number at the starting values".into(),
        ));
    }
    let mut rss = dot(&r, &r);
    if !rss.is_finite() {
        // Each residual is finite and their squares are not: every later
        // comparison would be between infinities.
        return Err(FitError::Problem(
            "the residuals at the starting values are too large to square: rescale y, or start nearer the answer"
                .into(),
        ));
    }
    let mut lambda: f64 = 1e-3;
    let mut growth: f64 = 2.0;
    let mut scale = vec![0.0f64; p];
    let mut step_converged = false;
    let mut iterations = 0;
    let mut jac = jacobian(&mut residuals, &params, &r, options.noise)?;

    'outer: while iterations < options.max_iter && rss > 0.0 {
        iterations += 1;
        for j in 0..p {
            let norm = jac.iter().map(|row| row[j] * row[j]).sum::<f64>().sqrt();
            scale[j] = scale[j].max(norm);
        }
        loop {
            let mut a: Vec<Vec<f64>> = jac.clone();
            let mut b: Vec<f64> = r.iter().map(|v| -v).collect();
            for j in 0..p {
                let mut row = vec![0.0; p];
                row[j] = lambda.sqrt() * if scale[j] > 0.0 { scale[j] } else { 1.0 };
                a.push(row);
                b.push(0.0);
            }
            let Some(delta) = qr_solve(&mut a, &mut b) else {
                lambda *= growth;
                growth *= 2.0;
                if lambda > 1e30 {
                    break 'outer;
                }
                continue;
            };
            let trial: Vec<f64> = params.iter().zip(&delta).map(|(v, d)| v + d).collect();
            let moved = params
                .iter()
                .zip(&trial)
                .map(|(old, new)| {
                    let size = old.abs().max(new.abs());
                    if size == 0.0 {
                        0.0
                    } else {
                        (new - old).abs() / size
                    }
                })
                .fold(0.0, f64::max);
            // What the linear model promised this step would save, against
            // what it saved: the ratio says how far to trust the next one.
            let linear: Vec<f64> = jac
                .iter()
                .zip(&r)
                .map(|(row, ri)| ri + dot(row, &delta))
                .collect();
            let promised = rss - dot(&linear, &linear);
            let better = attempt(&mut residuals, &trial, n)?
                .map(|rt| (dot(&rt, &rt), rt))
                .filter(|(trial_rss, _)| *trial_rss < rss);
            match better {
                Some((trial_rss, rt)) => {
                    // A tiny accepted step means the minimum only when the
                    // damping is light; under heavy damping every step is tiny.
                    let near_newton = lambda <= 1e-2;
                    let gain = if promised > 0.0 {
                        (rss - trial_rss) / promised
                    } else {
                        1.0
                    };
                    params = trial;
                    r = rt;
                    rss = trial_rss;
                    lambda =
                        (lambda * (1.0 - (2.0 * gain - 1.0).powi(3)).max(1.0 / 3.0)).max(1e-15);
                    growth = 2.0;
                    jac = jacobian(&mut residuals, &params, &r, options.noise)?;
                    if moved <= options.tol && near_newton {
                        step_converged = true;
                        break 'outer;
                    }
                    continue 'outer;
                }
                None => {
                    // No smaller sum of squares within tolerance of here.
                    if moved <= options.tol {
                        step_converged = true;
                        break 'outer;
                    }
                    lambda *= growth;
                    growth *= 2.0;
                    if lambda > 1e30 {
                        break 'outer;
                    }
                }
            }
        }
    }

    // A step that can no longer move the parameters is a minimum whether it
    // was accepted or refused: a refused step that small means not even an
    // infinitesimal move downhill lowers the sum of squares. The gradient test
    // covers a run that used up its iterations while already there.
    let converged = rss == 0.0 || step_converged || gradient_cosine(&jac, &r) < 1e-9;
    let df = n - p;
    let sigma = (rss / df as f64).sqrt();
    Ok(NlsFit {
        std_errors: standard_errors(&jac, sigma),
        params,
        residuals: r,
        rss,
        sigma,
        df,
        iterations,
        converged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exact_exponential_is_recovered() {
        let xs: Vec<f64> = (0..20).map(|i| i as f64 * 0.25).collect();
        let ys: Vec<f64> = xs.iter().map(|x| 3.5 * (-0.7 * x).exp() + 1.25).collect();
        let fit = fit(
            |p| {
                Ok(xs
                    .iter()
                    .zip(&ys)
                    .map(|(x, y)| y - (p[0] * (-p[1] * x).exp() + p[2]))
                    .collect())
            },
            &[1.0, 0.1, 0.0],
            &NlsOptions::default(),
        )
        .unwrap();
        assert!(fit.converged);
        for (got, want) in fit.params.iter().zip([3.5, 0.7, 1.25]) {
            assert!((got - want).abs() < 1e-9, "{got} vs {want}");
        }
        assert!(fit.rss < 1e-18);
    }

    #[test]
    fn a_step_into_undefined_territory_is_shortened_not_fatal() {
        // sqrt(p) is undefined for p < 0, and the first full step overshoots.
        let xs = [1.0, 2.0, 3.0, 4.0, 5.0];
        let ys: Vec<f64> = xs.iter().map(|x| 2.0f64.sqrt() * x).collect();
        let fit = fit(
            |p| {
                if p[0] < 0.0 {
                    return Err(Stop::Undefined("negative".into()));
                }
                Ok(xs
                    .iter()
                    .zip(&ys)
                    .map(|(x, y)| y - p[0].sqrt() * x)
                    .collect())
            },
            &[50.0],
            &NlsOptions::default(),
        )
        .unwrap();
        assert!(fit.converged);
        assert!((fit.params[0] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_parameter_the_data_cannot_see_has_no_standard_error() {
        let xs = [1.0, 2.0, 3.0, 4.0];
        let ys = [2.1, 3.9, 6.2, 7.8];
        // p[1] does not appear in the model.
        let fit = fit(
            |p| Ok(xs.iter().zip(&ys).map(|(x, y)| y - p[0] * x).collect()),
            &[1.0, 5.0],
            &NlsOptions::default(),
        )
        .unwrap();
        assert!((fit.params[0] - 1.99).abs() < 0.01);
        assert!(fit.std_errors[1].is_nan());
    }

    /// A model that is exactly right for its data, with an intercept whose
    /// answer is zero. A search ends a rounding error away from zero, not on
    /// it: here at the -1.2e-12 a Linux run stopped at.
    fn intercept_of_zero(noise: f64) -> NlsFit {
        let dose = [1.0, 2.0, 4.0, 8.0, 16.0];
        let hours = [1.0, 1.0, 2.0, 2.0, 3.0];
        let y = [3.0, 5.0, 10.0, 18.0, 35.0];
        fit(
            |p| {
                Ok((0..5)
                    .map(|i| y[i] - (p[0] + p[1] * dose[i] + p[2] * hours[i]))
                    .collect())
            },
            &[
                -1.2475213596018622e-12,
                1.9999999999998745,
                1.0000000000010862,
            ],
            &NlsOptions {
                noise,
                ..NlsOptions::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn a_parameter_whose_answer_is_zero_is_still_seen_by_the_data() {
        // A step sized by the parameter itself is 7e-18 here: too small to
        // change a prediction of 3 or 35 by even one bit, so the intercept
        // looked as if it had no effect and the fit was refused as a flat
        // region. With the size of the data known, and without.
        for noise in [f64::EPSILON * 35.0, 0.0] {
            let fit = intercept_of_zero(noise);
            assert!(fit.converged);
            assert!(fit.params[0].abs() < 1e-9, "{:?}", fit.params);
            assert!((fit.params[1] - 2.0).abs() < 1e-9 && (fit.params[2] - 1.0).abs() < 1e-9);
            assert!(
                fit.std_errors.iter().all(|e| e.is_finite()),
                "noise {noise}: {:?}",
                fit.std_errors
            );
        }
    }

    #[test]
    fn the_slope_at_a_parameter_near_zero_is_the_true_slope() {
        let x = [1.0, 2.0, 3.0];
        let mut residuals = |p: &[f64]| {
            Ok(x.iter()
                .map(|x| 10.0 * x - (p[0] + p[1] * x))
                .collect::<Vec<f64>>())
        };
        let at = [-1.0e-12, 10.0];
        let r = residuals(&at).unwrap();
        let jac = jacobian(&mut residuals, &at, &r, f64::EPSILON * 30.0).unwrap();
        for row in &jac {
            assert!((row[0] + 1.0).abs() < 1e-3, "{jac:?}");
        }
    }

    #[test]
    fn too_few_observations_is_an_error() {
        let error = fit(
            |p| Ok(vec![p[0] - 1.0, p[1] - 2.0]),
            &[0.0, 0.0],
            &NlsOptions::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("more observations"), "{error}");
    }

    #[test]
    fn a_request_to_stop_ends_the_fit_at_once() {
        let xs = [1.0, 2.0, 3.0, 4.0, 5.0];
        let ys: Vec<f64> = xs.iter().map(|x| 2.0f64.sqrt() * x).collect();
        let mut calls = 0;
        let error = fit(
            |p| {
                calls += 1;
                if calls == 6 {
                    return Err(Stop::Abort("stopped".into()));
                }
                // Undefined territory on the way, to prove the two differ.
                if p[0] < 0.0 {
                    return Err(Stop::Undefined("negative".into()));
                }
                Ok(xs
                    .iter()
                    .zip(&ys)
                    .map(|(x, y)| y - p[0].sqrt() * x)
                    .collect())
            },
            &[50.0],
            &NlsOptions::default(),
        )
        .unwrap_err();
        assert_eq!(error, FitError::Model("stopped".into()));
        assert_eq!(calls, 6, "nothing is evaluated after the request to stop");
    }

    #[test]
    fn a_parameter_that_shrinks_to_almost_nothing_does_not_poison_the_fit() {
        // The best value of p[1] is zero, approached through ever smaller numbers.
        let xs = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let ys: Vec<f64> = xs.iter().map(|x| 3.0 * x).collect();
        for start in [1e-320, 1e-300, 0.0] {
            let fit = fit(
                |p| {
                    Ok(xs
                        .iter()
                        .zip(&ys)
                        .map(|(x, y)| y - (p[0] * x + p[1] * x * x))
                        .collect())
                },
                &[1.0, start],
                &NlsOptions::default(),
            )
            .unwrap();
            assert!(fit.converged, "start {start:e}");
            assert!(fit.params.iter().all(|v| v.is_finite()), "{:?}", fit.params);
            assert!(
                (fit.params[0] - 3.0).abs() < 1e-8 && fit.params[1].abs() < 1e-8,
                "{:?}",
                fit.params
            );
        }
    }

    #[test]
    fn residuals_too_large_to_square_are_an_error_not_a_fit() {
        let error = fit(
            |p| {
                Ok(vec![
                    1e200 * (p[0] - 1.0),
                    1e200 * (p[0] - 2.0),
                    1e200 * (p[0] - 3.0),
                ])
            },
            &[10.0],
            &NlsOptions::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("too large to square"), "{error}");
    }
}
