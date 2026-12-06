//! Regression for counts and rates: Poisson, quasi-Poisson and negative
//! binomial models with a log link and an optional offset.
//!
//! A rate is a count over an amount of exposure: cases per person-year,
//! visits per patient-month. The exposure enters as an offset, a term in the
//! linear predictor whose coefficient is fixed at one, so that the other
//! coefficients are log rate ratios. `glm()` reaches this through
//! `{family, exposure}` or `{family, offset}`.
//!
//! Held to R's `glm` and `MASS::glm.nb` in
//! `tests/glm_count_conformance_tests.rs`.

use bl_core::bio_core::stats_ops as dist;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Family {
    Poisson,
    /// Poisson means, with the variance a multiple of the mean that the data
    /// estimate. Standard errors are scaled by it and tests use Student's t.
    QuasiPoisson,
    /// Variance `mu + mu^2 / theta`, with theta estimated by maximum likelihood.
    NegativeBinomial,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Poisson => "poisson",
            Family::QuasiPoisson => "quasipoisson",
            Family::NegativeBinomial => "negative_binomial",
        }
    }
}

pub struct CountFit {
    pub coefficients: Vec<f64>,
    pub standard_errors: Vec<f64>,
    /// z for Poisson and negative binomial, t for quasi-Poisson.
    pub statistics: Vec<f64>,
    pub p_values: Vec<f64>,
    pub rate_ratios: Vec<f64>,
    pub rate_ratio_lower: Vec<f64>,
    pub rate_ratio_upper: Vec<f64>,
    pub deviance: f64,
    pub log_likelihood: Option<f64>,
    pub aic: Option<f64>,
    pub dispersion: f64,
    pub theta: Option<(f64, f64)>,
    pub df_residual: usize,
    pub iterations: usize,
    pub converged: bool,
}

/// Fit `y ~ x` with an intercept. `offset` is on the scale of the linear
/// predictor: the log of the exposure.
pub fn fit(
    y: &[f64],
    x: &[Vec<f64>],
    offset: Option<&[f64]>,
    family: Family,
    conf_level: f64,
) -> Result<CountFit, String> {
    let n = y.len();
    let p = x.first().map_or(0, Vec::len) + 1;
    if let Some((row, value)) = y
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
        .map(|row| std::iter::once(1.0).chain(row.iter().copied()).collect())
        .collect();

    let mut state = irls(y, &design, offset, None, None)?;
    let mut theta = None;
    if family == Family::NegativeBinomial {
        // MASS::glm.nb: a Poisson fit, then theta given the means and the
        // means given theta in turn, here until neither moves.
        let mut t = theta_ml(y, &state.mu, None)?;
        let mut settled = false;
        for _ in 0..200 {
            state = irls(y, &design, offset, Some(t), Some(&state.mu))?;
            let next = theta_ml(y, &state.mu, Some(t))?;
            let moved = (next - t).abs();
            t = next;
            if moved <= 1e-13 * t {
                settled = true;
                break;
            }
        }
        state = irls(y, &design, offset, Some(t), Some(&state.mu))?;
        state.converged &= settled;
        theta = Some((t, 1.0 / theta_information(y, &state.mu, t).sqrt()));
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
    Ok(CountFit {
        rate_ratios: state.coefficients.iter().map(|b| b.exp()).collect(),
        rate_ratio_lower: bound(-1.0),
        rate_ratio_upper: bound(1.0),
        deviance: deviance(y, &state.mu, theta.map(|(t, _)| t)),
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

struct Irls {
    coefficients: Vec<f64>,
    covariance: Vec<Vec<f64>>,
    mu: Vec<f64>,
    iterations: usize,
    converged: bool,
}

/// Iteratively reweighted least squares for a log link. With `theta` the
/// variance is the negative binomial's, otherwise the Poisson's.
fn irls(
    y: &[f64],
    design: &[Vec<f64>],
    offset: &[f64],
    theta: Option<f64>,
    start: Option<&[f64]>,
) -> Result<Irls, String> {
    let n = y.len();
    let p = design[0].len();
    let mut mu: Vec<f64> = match start {
        Some(mu) => mu.to_vec(),
        // R's starting values: a zero count cannot start at a mean of zero.
        None => y.iter().map(|y| y + 0.1).collect(),
    };
    let mut coefficients = vec![0.0; p];
    let mut covariance = vec![vec![0.0; p]; p];
    let mut previous = deviance(y, &mu, theta);
    let mut converged = false;
    let mut iterations = 0;
    for iteration in 1..=200 {
        iterations = iteration;
        let mut xtwx = vec![vec![0.0; p]; p];
        let mut xtwz = vec![0.0; p];
        for i in 0..n {
            let weight = match theta {
                Some(t) => mu[i] / (1.0 + mu[i] / t),
                None => mu[i],
            };
            // The working response, less the offset, which is not estimated.
            let z = mu[i].ln() - offset[i] + (y[i] - mu[i]) / mu[i];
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
            mu[i] = eta.exp();
        }
        if mu.iter().any(|m| !m.is_finite() || *m <= 0.0) {
            return Err(
                "the fit diverged: a fitted mean overflowed. Predictors on very different scales are the usual cause; rescale them"
                    .into(),
            );
        }
        let current = deviance(y, &mu, theta);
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

fn deviance(y: &[f64], mu: &[f64], theta: Option<f64>) -> f64 {
    2.0 * y
        .iter()
        .zip(mu)
        .map(|(&y, &mu)| {
            let log_ratio = if y > 0.0 { y * (y / mu).ln() } else { 0.0 };
            match theta {
                Some(t) => log_ratio - (y + t) * ((y + t) / (mu + t)).ln(),
                None => log_ratio - (y - mu),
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
fn invert(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let p = matrix.len();
    let scale = (0..p).map(|i| matrix[i][i].abs()).fold(0.0, f64::max);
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
        if a[pivot][col].abs() <= 1e-12 * scale {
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
        assert!((digamma(1.0) + 0.577_215_664_901_532_9).abs() < 1e-14);
        assert!((trigamma(1.0) - std::f64::consts::PI.powi(2) / 6.0).abs() < 1e-14);
        assert!((digamma(0.3) + 3.502_524_222_200_133).abs() < 1e-13);
        assert!((trigamma(25.5) - 0.039_994_669_649_562_93).abs() < 1e-14);
    }
}
