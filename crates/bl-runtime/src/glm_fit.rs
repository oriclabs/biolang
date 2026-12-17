//! Generalised linear models other than the normal one: logistic regression
//! for yes/no outcomes, and Poisson, quasi-Poisson and negative binomial
//! models for counts and rates, with an optional offset.
//!
//! A rate is a count over an amount of exposure: cases per person-year,
//! visits per patient-month. The exposure enters as an offset, a term in the
//! linear predictor whose coefficient is fixed at one, so that the other
//! coefficients are log rate ratios. `glm()` reaches this through
//! `{family, exposure}` or `{family, offset}`.
//!
//! Held to R's `glm` and `MASS::glm.nb` in
//! `tests/glm_count_conformance_tests.rs` and `tests/glm_factor_conformance_tests.rs`.

use bl_core::bio_core::stats_ops as dist;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Family {
    /// A yes/no outcome with a logit link; coefficients are log odds ratios.
    Binomial,
    Poisson,
    /// Poisson means, with the variance a multiple of the mean that the data
    /// estimate. Standard errors are scaled by it and tests use Student's t.
    QuasiPoisson,
    /// Variance `mu + mu^2 / theta`, with theta estimated by maximum likelihood.
    NegativeBinomial,
    /// Normal errors and the identity link: least squares, as R's
    /// `glm(family = gaussian)`. Its `ratios` are the coefficients themselves
    /// and their bounds a t interval, as nothing is exponentiated.
    Gaussian,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Binomial => "binomial",
            Family::Poisson => "poisson",
            Family::QuasiPoisson => "quasipoisson",
            Family::NegativeBinomial => "negative_binomial",
            Family::Gaussian => "gaussian",
        }
    }
}

pub struct GlmFit {
    pub coefficients: Vec<f64>,
    pub standard_errors: Vec<f64>,
    /// z for Poisson and negative binomial, t for quasi-Poisson.
    pub statistics: Vec<f64>,
    pub p_values: Vec<f64>,
    /// exp of each coefficient and of its Wald interval: odds ratios for
    /// the binomial family, rate ratios for the count families.
    pub ratios: Vec<f64>,
    pub ratio_lower: Vec<f64>,
    pub ratio_upper: Vec<f64>,
    pub deviance: f64,
    /// The deviance of the model with only an intercept (and the offset).
    pub null_deviance: f64,
    pub log_likelihood: Option<f64>,
    pub aic: Option<f64>,
    pub dispersion: f64,
    pub theta: Option<(f64, f64)>,
    pub df_residual: usize,
    pub iterations: usize,
    pub converged: bool,
    /// What the user should know before trusting the estimates.
    pub warnings: Vec<String>,
}

/// The mean and variance a fit iterates with.
#[derive(Clone, Copy)]
enum Model {
    Binomial,
    Poisson,
    NegativeBinomial(f64),
}

/// Fit `y ~ x`, with an intercept before the columns of `x` or without one.
/// `offset` is on the scale of the linear
/// predictor: the log of the exposure.
pub fn fit(
    y: &[f64],
    x: &[Vec<f64>],
    intercept: bool,
    offset: Option<&[f64]>,
    family: Family,
    conf_level: f64,
) -> Result<GlmFit, String> {
    if family == Family::Gaussian {
        return fit_gaussian(y, x, intercept, conf_level);
    }
    let n = y.len();
    let p = x.first().map_or(0, Vec::len) + usize::from(intercept);
    if family == Family::Binomial {
        if let Some(value) = y.iter().find(|v| **v != 0.0 && **v != 1.0) {
            return Err(format!(
                "a binomial model needs an outcome coded 0 (no) and 1 (yes), or true and false; the outcome holds {value}"
            ));
        }
    } else if let Some((row, value)) = y
        .iter()
        .enumerate()
        .find(|(_, v)| **v < 0.0 || v.fract() != 0.0)
    {
        return Err(format!(
            "the response must be counts (0, 1, 2, ...); row {} holds {value}",
            row + 1
        ));
    }
    if n <= p {
        return Err(format!(
            "{n} complete rows cannot estimate {p} coefficients; more rows than coefficients are needed"
        ));
    }
    let zeros = vec![0.0; n];
    let offset = offset.unwrap_or(&zeros);
    let design: Vec<Vec<f64>> = x
        .iter()
        .map(|row| {
            let first = intercept.then_some(1.0);
            first.into_iter().chain(row.iter().copied()).collect()
        })
        .collect();

    let base = if family == Family::Binomial {
        Model::Binomial
    } else {
        Model::Poisson
    };
    let mut state = irls(y, &design, offset, base, None)?;
    let mut theta = None;
    if family == Family::NegativeBinomial {
        // MASS::glm.nb: a Poisson fit, then theta given the means and the
        // means given theta in turn, here until neither moves.
        let mut t = theta_ml(y, &state.mu, None)?;
        let mut settled = false;
        for _ in 0..200 {
            state = irls(
                y,
                &design,
                offset,
                Model::NegativeBinomial(t),
                Some(&state.mu),
            )?;
            let next = theta_ml(y, &state.mu, Some(t))?;
            let moved = (next - t).abs();
            t = next;
            if moved <= 1e-13 * t {
                settled = true;
                break;
            }
        }
        state = irls(
            y,
            &design,
            offset,
            Model::NegativeBinomial(t),
            Some(&state.mu),
        )?;
        state.converged &= settled;
        theta = Some((t, 1.0 / theta_information(y, &state.mu, t).sqrt()));
    }

    let model = match theta {
        Some((t, _)) => Model::NegativeBinomial(t),
        None => base,
    };
    // The model with nothing in it but the intercept, if there is one.
    let null_means = if intercept {
        let intercept_only: Vec<Vec<f64>> = vec![vec![1.0]; n];
        irls(y, &intercept_only, offset, model, None)?.mu
    } else {
        offset
            .iter()
            .map(|eta| match model {
                Model::Binomial => 1.0 / (1.0 + (-eta).exp()),
                _ => eta.exp(),
            })
            .collect()
    };
    let null_deviance = deviance(y, &null_means, model);
    let mut warnings = Vec::new();
    if !state.converged {
        warnings.push(
            "the fit did not converge; the estimates are where the search stopped, not a maximum"
                .to_string(),
        );
    }
    if family == Family::Binomial {
        // R's test: a fitted probability within 10 machine epsilons of 0 or 1.
        let edge = 10.0 * f64::EPSILON;
        if state.mu.iter().any(|m| *m < edge || *m > 1.0 - edge) {
            warnings.push(
                "some fitted probabilities are 0 or 1: a predictor separates the outcomes completely, so its odds ratio is infinite in truth and the estimate and interval shown for it mean nothing".to_string(),
            );
        }
    }
    let df_residual = n - p;
    let dispersion = match family {
        Family::QuasiPoisson => {
            y.iter()
                .zip(&state.mu)
                .map(|(y, mu)| (y - mu).powi(2) / mu)
                .sum::<f64>()
                / df_residual as f64
        }
        _ => 1.0,
    };
    let standard_errors: Vec<f64> = (0..p)
        .map(|j| (state.covariance[j][j] * dispersion).sqrt())
        .collect();
    let statistics: Vec<f64> = state
        .coefficients
        .iter()
        .zip(&standard_errors)
        .map(|(b, se)| b / se)
        .collect();
    let tail = (1.0 - conf_level) / 2.0;
    let (p_values, quantile): (Vec<f64>, f64) = if family == Family::QuasiPoisson {
        let df = df_residual as f64;
        (
            statistics
                .iter()
                .map(|t| 2.0 * dist::students_t_sf(t.abs(), df))
                .collect(),
            dist::students_t_quantile(1.0 - tail, df),
        )
    } else {
        (
            statistics
                .iter()
                .map(|z| 2.0 * dist::normal_sf(z.abs()))
                .collect(),
            dist::normal_quantile(1.0 - tail),
        )
    };
    let bound = |sign: f64| -> Vec<f64> {
        state
            .coefficients
            .iter()
            .zip(&standard_errors)
            .map(|(b, se)| (b + sign * quantile * se).exp())
            .collect()
    };

    let log_likelihood = match (family, theta) {
        (Family::Binomial, _) => Some(
            y.iter()
                .zip(&state.mu)
                .map(|(y, mu)| if *y == 1.0 { mu.ln() } else { (1.0 - mu).ln() })
                .sum::<f64>(),
        ),
        (Family::Poisson, _) => Some(
            y.iter()
                .zip(&state.mu)
                .map(|(y, mu)| y * mu.ln() - mu - dist::ln_gamma(y + 1.0))
                .sum::<f64>(),
        ),
        (Family::NegativeBinomial, Some((t, _))) => Some(
            y.iter()
                .zip(&state.mu)
                .map(|(y, mu)| {
                    dist::ln_gamma(t + y) - dist::ln_gamma(t) - dist::ln_gamma(y + 1.0)
                        + t * t.ln()
                        + y * mu.ln()
                        - (t + y) * (t + mu).ln()
                })
                .sum::<f64>(),
        ),
        _ => None,
    };
    // Theta is a parameter too.
    let parameters = p + usize::from(family == Family::NegativeBinomial);
    Ok(GlmFit {
        ratios: state.coefficients.iter().map(|b| b.exp()).collect(),
        ratio_lower: bound(-1.0),
        ratio_upper: bound(1.0),
        deviance: deviance(y, &state.mu, model),
        null_deviance,
        warnings,
        aic: log_likelihood.map(|ll| -2.0 * ll + 2.0 * parameters as f64),
        log_likelihood,
        coefficients: state.coefficients,
        standard_errors,
        statistics,
        p_values,
        dispersion,
        theta,
        df_residual,
        iterations: state.iterations,
        converged: state.converged,
    })
}

/// Least squares with normal errors, reported as R's `glm(family = gaussian)`
/// reports it: t statistics on n - p degrees of freedom, the residual sum of
/// squares as the deviance, and an AIC that counts the variance as a parameter.
fn fit_gaussian(
    y: &[f64],
    x: &[Vec<f64>],
    intercept: bool,
    conf_level: f64,
) -> Result<GlmFit, String> {
    let n = y.len();
    let p = x.first().map_or(0, Vec::len) + usize::from(intercept);
    if n <= p {
        return Err(format!(
            "{n} complete rows cannot estimate {p} coefficients; more rows than coefficients are needed"
        ));
    }
    let design: Vec<Vec<f64>> = x
        .iter()
        .map(|row| {
            let first = intercept.then_some(1.0);
            first.into_iter().chain(row.iter().copied()).collect()
        })
        .collect();
    let xtx: Vec<Vec<f64>> = (0..p)
        .map(|i| {
            (0..p)
                .map(|j| design.iter().map(|r| r[i] * r[j]).sum())
                .collect()
        })
        .collect();
    let xty: Vec<f64> = (0..p)
        .map(|i| design.iter().zip(y).map(|(r, y)| r[i] * y).sum())
        .collect();
    let covariance = invert(&xtx).ok_or_else(|| {
        "the predictors are collinear: one is a combination of the others, or is constant"
            .to_string()
    })?;
    let coefficients: Vec<f64> = (0..p)
        .map(|i| (0..p).map(|j| covariance[i][j] * xty[j]).sum())
        .collect();
    let fitted: Vec<f64> = design
        .iter()
        .map(|r| r.iter().zip(&coefficients).map(|(x, b)| x * b).sum())
        .collect();
    let deviance: f64 = y.iter().zip(&fitted).map(|(y, f)| (y - f).powi(2)).sum();
    let null_deviance = if intercept {
        let mean = y.iter().sum::<f64>() / n as f64;
        y.iter().map(|y| (y - mean).powi(2)).sum()
    } else {
        y.iter().map(|y| y * y).sum()
    };
    let df_residual = n - p;
    let df = df_residual as f64;
    let dispersion = deviance / df;
    let standard_errors: Vec<f64> = (0..p)
        .map(|j| (covariance[j][j] * dispersion).sqrt())
        .collect();
    let statistics: Vec<f64> = coefficients
        .iter()
        .zip(&standard_errors)
        .map(|(b, se)| b / se)
        .collect();
    let p_values = statistics
        .iter()
        .map(|t| 2.0 * dist::students_t_sf(t.abs(), df))
        .collect();
    let quantile = dist::students_t_quantile(1.0 - (1.0 - conf_level) / 2.0, df);
    let bound = |sign: f64| -> Vec<f64> {
        coefficients
            .iter()
            .zip(&standard_errors)
            .map(|(b, se)| b + sign * quantile * se)
            .collect()
    };
    let nf = n as f64;
    let log_likelihood = -0.5 * nf * ((2.0 * std::f64::consts::PI * deviance / nf).ln() + 1.0);
    Ok(GlmFit {
        ratios: coefficients.clone(),
        ratio_lower: bound(-1.0),
        ratio_upper: bound(1.0),
        deviance,
        null_deviance,
        log_likelihood: Some(log_likelihood),
        aic: Some(-2.0 * log_likelihood + 2.0 * (p + 1) as f64),
        coefficients,
        standard_errors,
        statistics,
        p_values,
        dispersion,
        theta: None,
        df_residual,
        iterations: 1,
        converged: true,
        warnings: Vec::new(),
    })
}

struct Irls {
    coefficients: Vec<f64>,
    covariance: Vec<Vec<f64>>,
    mu: Vec<f64>,
    iterations: usize,
    converged: bool,
}

/// Iteratively reweighted least squares: a logit link for the binomial
/// model, a log link with the Poisson or negative binomial variance otherwise.
fn irls(
    y: &[f64],
    design: &[Vec<f64>],
    offset: &[f64],
    model: Model,
    start: Option<&[f64]>,
) -> Result<Irls, String> {
    let n = y.len();
    let p = design[0].len();
    let mut mu: Vec<f64> = match (start, model) {
        (Some(mu), _) => mu.to_vec(),
        // R's starting values: a mean cannot start at 0, or a probability at 0 or 1.
        (None, Model::Binomial) => y.iter().map(|y| (y + 0.5) / 2.0).collect(),
        (None, _) => y.iter().map(|y| y + 0.1).collect(),
    };
    let mut coefficients = vec![0.0; p];
    let mut covariance = vec![vec![0.0; p]; p];
    let mut previous = deviance(y, &mu, model);
    let mut converged = false;
    let mut iterations = 0;
    for iteration in 1..=200 {
        iterations = iteration;
        let mut xtwx = vec![vec![0.0; p]; p];
        let mut xtwz = vec![0.0; p];
        for i in 0..n {
            // The working weight and response, less the offset, which is not estimated.
            let (z, weight) = match model {
                Model::Binomial => {
                    let w = mu[i] * (1.0 - mu[i]);
                    (
                        (mu[i] / (1.0 - mu[i])).ln() - offset[i] + (y[i] - mu[i]) / w,
                        w,
                    )
                }
                Model::Poisson => (mu[i].ln() - offset[i] + (y[i] - mu[i]) / mu[i], mu[i]),
                Model::NegativeBinomial(t) => (
                    mu[i].ln() - offset[i] + (y[i] - mu[i]) / mu[i],
                    mu[i] / (1.0 + mu[i] / t),
                ),
            };
            for a in 0..p {
                xtwz[a] += design[i][a] * weight * z;
                for b in 0..=a {
                    xtwx[a][b] += design[i][a] * weight * design[i][b];
                }
            }
        }
        for a in 0..p {
            for b in a + 1..p {
                xtwx[a][b] = xtwx[b][a];
            }
        }
        covariance = invert(&xtwx).ok_or_else(|| {
            "the predictors are collinear: one is a combination of the others, or is constant"
                .to_string()
        })?;
        coefficients = (0..p)
            .map(|a| (0..p).map(|b| covariance[a][b] * xtwz[b]).sum())
            .collect();
        for i in 0..n {
            let eta: f64 = offset[i]
                + design[i]
                    .iter()
                    .zip(&coefficients)
                    .map(|(x, b)| x * b)
                    .sum::<f64>();
            mu[i] = match model {
                // R's logit inverse (C_logit_linkinv): past |eta| = 30 the odds
                // are held at machine epsilon or its inverse, which is what
                // its test for fitted probabilities of 0 or 1 then catches.
                Model::Binomial => {
                    let odds = if eta < -30.0 {
                        f64::EPSILON
                    } else if eta > 30.0 {
                        1.0 / f64::EPSILON
                    } else {
                        eta.exp()
                    };
                    odds / (1.0 + odds)
                }
                _ => eta.exp(),
            };
        }
        if mu.iter().any(|m| !m.is_finite() || *m <= 0.0) {
            return Err(
                "the fit diverged: a fitted mean overflowed. Predictors on very different scales are the usual cause; rescale them"
                    .into(),
            );
        }
        let current = deviance(y, &mu, model);
        if (current - previous).abs() / (current.abs() + 0.1) < 1e-14 {
            converged = true;
            break;
        }
        previous = current;
    }
    Ok(Irls {
        coefficients,
        covariance,
        mu,
        iterations,
        converged,
    })
}

fn deviance(y: &[f64], mu: &[f64], model: Model) -> f64 {
    2.0 * y
        .iter()
        .zip(mu)
        .map(|(&y, &mu)| {
            let log_ratio = if y > 0.0 { y * (y / mu).ln() } else { 0.0 };
            match model {
                Model::Binomial => {
                    if y == 1.0 {
                        -mu.ln()
                    } else {
                        -(1.0 - mu).ln()
                    }
                }
                Model::NegativeBinomial(t) => log_ratio - (y + t) * ((y + t) / (mu + t)).ln(),
                Model::Poisson => log_ratio - (y - mu),
            }
        })
        .sum::<f64>()
}

/// The theta that maximises the negative binomial likelihood for these means,
/// by Newton's method on the score.
fn theta_ml(y: &[f64], mu: &[f64], start: Option<f64>) -> Result<f64, String> {
    let not_overdispersed = || {
        "the counts are no more spread out than a Poisson model allows, so the negative binomial has nothing to estimate; use family \"poisson\"".to_string()
    };
    let mut t = match start {
        Some(t) => t,
        None => {
            let spread: f64 = y.iter().zip(mu).map(|(y, mu)| (y / mu - 1.0).powi(2)).sum();
            y.len() as f64 / spread
        }
    };
    for _ in 0..200 {
        let score: f64 = y
            .iter()
            .zip(mu)
            .map(|(&y, &mu)| {
                digamma(y + t) - digamma(t) + t.ln() + 1.0 - (t + mu).ln() - (y + t) / (mu + t)
            })
            .sum();
        let step = score / theta_information(y, mu, t);
        let mut next = t + step;
        // A step past zero is halved back into the positive numbers.
        while next <= 0.0 {
            next = (t + next) / 2.0 + f64::MIN_POSITIVE;
        }
        if !next.is_finite() || next > 1e7 {
            return Err(not_overdispersed());
        }
        let moved = (next - t).abs();
        t = next;
        if moved <= 1e-14 * t {
            return Ok(t);
        }
    }
    Ok(t)
}

fn theta_information(y: &[f64], mu: &[f64], t: f64) -> f64 {
    y.iter()
        .zip(mu)
        .map(|(&y, &mu)| {
            -trigamma(y + t) + trigamma(t) - 1.0 / t + 2.0 / (mu + t) - (y + t) / (mu + t).powi(2)
        })
        .sum()
}

/// The derivative of ln gamma: by recurrence up to 10, then the asymptotic series.
fn digamma(mut x: f64) -> f64 {
    let mut shift = 0.0;
    while x < 10.0 {
        shift -= 1.0 / x;
        x += 1.0;
    }
    let r = 1.0 / (x * x);
    shift + x.ln()
        - 0.5 / x
        - r * (1.0 / 12.0
            - r * (1.0 / 120.0
                - r * (1.0 / 252.0 - r * (1.0 / 240.0 - r * (1.0 / 132.0 - r * 691.0 / 32760.0)))))
}

/// The second derivative of ln gamma.
fn trigamma(mut x: f64) -> f64 {
    let mut shift = 0.0;
    while x < 10.0 {
        shift += 1.0 / (x * x);
        x += 1.0;
    }
    let r = 1.0 / (x * x);
    shift
        + 1.0 / x
        + r / 2.0
        + (r / x)
            * (1.0 / 6.0
                - r * (1.0 / 30.0
                    - r * (1.0 / 42.0 - r * (1.0 / 30.0 - r * (5.0 / 66.0 - r * 691.0 / 2730.0)))))
}

/// The inverse of a symmetric positive definite matrix by Gauss-Jordan
/// elimination with pivoting; `None` when it is singular.
/// The inverse of a symmetric positive semi-definite matrix, or None when it
/// is singular: a predictor is a combination of the others.
///
/// The matrix is first scaled to a unit diagonal, so each predictor's pivot is
/// judged against its own size, as R's QR does. Judged against the largest
/// diagonal instead, a predictor that separates a binomial outcome looked
/// singular: its rows' weights fall toward zero as their fitted probabilities
/// reach 0 or 1, though it is no combination of the others.
fn invert(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let p = matrix.len();
    if (0..p).any(|i| !matrix[i][i].is_finite() || matrix[i][i] <= 0.0) {
        return None;
    }
    let root: Vec<f64> = (0..p).map(|i| matrix[i][i].sqrt()).collect();
    let scaled: Vec<Vec<f64>> = (0..p)
        .map(|i| (0..p).map(|j| matrix[i][j] / (root[i] * root[j])).collect())
        .collect();
    let inverse = invert_scaled(&scaled)?;
    Some(
        (0..p)
            .map(|i| {
                (0..p)
                    .map(|j| inverse[i][j] / (root[i] * root[j]))
                    .collect()
            })
            .collect(),
    )
}

/// Gauss-Jordan inversion with partial pivoting, for a matrix whose diagonal
/// is all ones.
fn invert_scaled(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let p = matrix.len();
    let mut a: Vec<Vec<f64>> = matrix
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut wide = row.clone();
            wide.extend((0..p).map(|j| if i == j { 1.0 } else { 0.0 }));
            wide
        })
        .collect();
    for col in 0..p {
        let pivot = (col..p).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() <= 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let divisor = a[col][col];
        for value in a[col].iter_mut() {
            *value /= divisor;
        }
        for row in 0..p {
            if row != col {
                let factor = a[row][col];
                if factor != 0.0 {
                    for k in 0..2 * p {
                        a[row][k] -= factor * a[col][k];
                    }
                }
            }
        }
    }
    Some(a.into_iter().map(|row| row[p..].to_vec()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digamma_and_trigamma_match_known_values() {
        // psi(1) = -gamma, psi'(1) = pi^2 / 6, and R's digamma(0.3), trigamma(25.5).
        // std::f64::consts::EULER_GAMMA is newer than the Rust 1.82 we support.
        #[allow(clippy::approx_constant)]
        const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;
        assert!((digamma(1.0) + EULER_GAMMA).abs() < 1e-14);
        assert!((trigamma(1.0) - std::f64::consts::PI.powi(2) / 6.0).abs() < 1e-14);
        assert!((digamma(0.3) + 3.502_524_222_200_133).abs() < 1e-13);
        assert!((trigamma(25.5) - 0.039_994_669_649_562_93).abs() < 1e-14);
    }
}
