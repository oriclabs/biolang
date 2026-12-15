//! Negative binomial models of counts, gene by gene.
//!
//! Written from Love, Huber & Anders 2014 (doi:10.1186/s13059-014-0550-8),
//! whose notation is kept in the comments: counts K, means mu = s q with
//! size factors s, dispersion alpha (variance = mu + alpha mu^2), design X.

use super::special::*;
use crate::parallel::Run;
use crate::stats_ops::{
    chi_square_sf, f_distribution_quantile, ln_gamma, normal_cdf, normal_quantile, normal_sf,
};

/// The smallest dispersion considered; a gene there varies no more than
/// Poisson counts do.
pub const MIN_DISPERSION: f64 = 1e-8;
/// Fitted means are not taken below this in weights and residuals.
pub const MIN_MEAN: f64 = 0.5;
const LN2: f64 = std::f64::consts::LN_2;
/// The ridge on every coefficient, per (log2 unit)^2, that keeps a fit of a
/// group with no counts finite.
const RIDGE: f64 = 1e-6;

/// Counts, genes by samples, row by row.
#[derive(Clone, Debug)]
pub struct Counts {
    pub genes: usize,
    pub samples: usize,
    pub values: Vec<f64>,
}

impl Counts {
    pub fn row(&self, gene: usize) -> &[f64] {
        &self.values[gene * self.samples..(gene + 1) * self.samples]
    }
}

/// A design matrix, samples by coefficients, row by row.
#[derive(Clone, Debug)]
pub struct Design {
    pub samples: usize,
    pub coefficients: usize,
    pub x: Vec<f64>,
}

impl Design {
    pub fn row(&self, sample: usize) -> &[f64] {
        &self.x[sample * self.coefficients..(sample + 1) * self.coefficients]
    }

    /// The group of each sample: samples whose rows are equal.
    pub fn groups(&self) -> Vec<usize> {
        let mut seen: Vec<usize> = Vec::new();
        (0..self.samples)
            .map(|j| {
                if let Some(at) = seen.iter().position(|&k| self.row(k) == self.row(j)) {
                    at
                } else {
                    seen.push(j);
                    seen.len() - 1
                }
            })
            .collect()
    }

    /// Whether `weights` on the coefficients make a change: something that
    /// stays the same when the level of every sample goes up by one.
    pub fn is_change(&self, weights: &[f64]) -> bool {
        let p = self.coefficients;
        // The coefficients that give every sample the level one, if any do.
        let ones = vec![1.0; self.samples];
        let Some(l) = cholesky(&cross_product(&self.x, &ones, p), p) else {
            return true;
        };
        let mut level = vec![0.0; p];
        for j in 0..self.samples {
            for (sum, x) in level.iter_mut().zip(self.row(j)) {
                *sum += x;
            }
        }
        cholesky_solve(&l, p, &mut level);
        let is_level = (0..self.samples).all(|j| {
            let fitted: f64 = self.row(j).iter().zip(&level).map(|(x, b)| x * b).sum();
            (fitted - 1.0).abs() < 1e-6
        });
        let raised: f64 = weights.iter().zip(&level).map(|(w, b)| w * b).sum();
        !is_level || raised.abs() < 1e-6
    }

    /// Whether every column of `other` can be made from these columns.
    pub fn contains(&self, other: &Design) -> bool {
        let (m, p) = (self.samples, self.coefficients);
        let ones = vec![1.0; m];
        let Some(l) = cholesky(&cross_product(&self.x, &ones, p), p) else {
            return false;
        };
        other.samples == m
            && (0..other.coefficients).all(|c| {
                let mut weights = vec![0.0; p];
                for j in 0..m {
                    for (sum, x) in weights.iter_mut().zip(self.row(j)) {
                        *sum += x * other.row(j)[c];
                    }
                }
                cholesky_solve(&l, p, &mut weights);
                let (mut left, mut whole) = (0.0, 0.0);
                for j in 0..m {
                    let made: f64 = self.row(j).iter().zip(&weights).map(|(x, b)| x * b).sum();
                    left += (other.row(j)[c] - made).powi(2);
                    whole += other.row(j)[c].powi(2);
                }
                left <= 1e-12 * whole
            })
    }

    /// Whether the columns are linearly independent.
    pub fn full_rank(&self) -> bool {
        let p = self.coefficients;
        // Columns scaled to unit length, so units do not decide the answer.
        let mut scaled = self.x.clone();
        for c in 0..p {
            let norm = (0..self.samples)
                .map(|j| self.x[j * p + c].powi(2))
                .sum::<f64>()
                .sqrt();
            if norm == 0.0 {
                return false;
            }
            for j in 0..self.samples {
                scaled[j * p + c] /= norm;
            }
        }
        let ones = vec![1.0; self.samples];
        let Some(l) = cholesky(&cross_product(&scaled, &ones, p), p) else {
            return false;
        };
        (0..p).all(|i| l[i * p + i] > 1e-6)
    }
}

/// The dispersion expected at a mean count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trend {
    /// `extra / mean + asymptotic`.
    Parametric { asymptotic: f64, extra: f64 },
    /// The same at every mean.
    Mean { dispersion: f64 },
}

impl Trend {
    pub fn at(&self, mean: f64) -> f64 {
        match *self {
            Trend::Parametric { asymptotic, extra } => asymptotic + extra / mean,
            Trend::Mean { dispersion } => dispersion,
        }
    }
}

/// Median-of-ratios size factors: each sample's median ratio to the
/// geometric mean over samples, among genes counted in every sample.
pub fn size_factors(counts: &Counts) -> Result<Vec<f64>, String> {
    let m = counts.samples;
    let mut ratios = vec![Vec::new(); m];
    for gene in 0..counts.genes {
        let row = counts.row(gene);
        if row.iter().any(|&k| k <= 0.0) {
            continue;
        }
        let centre = row.iter().map(|k| k.ln()).sum::<f64>() / m as f64;
        for (j, k) in row.iter().enumerate() {
            ratios[j].push(k.ln() - centre);
        }
    }
    if ratios[0].is_empty() {
        return Err("every gene has a zero in some sample, so there is no gene to take size factors from; give size_factors".into());
    }
    Ok(ratios.iter().map(|r| median(r).exp()).collect())
}

/// The logarithm of the negative binomial probability of the counts, less
/// the part that depends on the counts alone.
fn log_likelihood(k: &[f64], mu: &[f64], alpha: f64) -> f64 {
    let r = 1.0 / alpha;
    k.iter()
        .zip(mu)
        .map(|(&k, &mu)| {
            let mut term = ln_rising_over_power(k, r) - (k + r) * (alpha * mu).ln_1p();
            if k > 0.0 {
                term += k * mu.ln();
            }
            term
        })
        .sum()
}

/// `log_likelihood(k, more, alpha) - log_likelihood(k, less, alpha)`, sample by
/// sample. The parts that depend on the counts alone are the same in both and
/// left out, so the difference keeps its digits where the two likelihoods are
/// large and nearly equal.
fn likelihood_gain(k: &[f64], more: &[f64], less: &[f64], alpha: f64) -> f64 {
    let r = 1.0 / alpha;
    k.iter()
        .zip(more.iter().zip(less))
        .map(|(&k, (&more, &less))| {
            let step = more - less;
            let mut term = -(k + r) * (alpha * step / (1.0 + alpha * less)).ln_1p();
            if k > 0.0 {
                term += k * (step / less).ln_1p();
            }
            term
        })
        .sum()
}

/// What the maximisation of one gene's dispersion needs.
struct DispersionProblem<'a> {
    k: &'a [f64],
    mu: &'a [f64],
    design: &'a Design,
}

impl DispersionProblem<'_> {
    /// The Cox-Reid adjusted log-likelihood at log(alpha).
    fn adjusted(&self, log_alpha: f64) -> f64 {
        let alpha = log_alpha.exp();
        let p = self.design.coefficients;
        let w: Vec<f64> = self.mu.iter().map(|mu| 1.0 / (1.0 / mu + alpha)).collect();
        let half_log_det = match cholesky(&cross_product(&self.design.x, &w, p), p) {
            Some(l) => (0..p).map(|i| l[i * p + i].ln()).sum::<f64>(),
            None => 0.0,
        };
        log_likelihood(self.k, self.mu, alpha) - half_log_det
    }

    /// The derivative of `adjusted` by log(alpha).
    fn slope(&self, log_alpha: f64) -> f64 {
        let alpha = log_alpha.exp();
        let r = 1.0 / alpha;
        let p = self.design.coefficients;
        let likelihood: f64 = self
            .k
            .iter()
            .zip(self.mu)
            .map(|(&k, &mu)| {
                let x = alpha * mu;
                rising_over_power_slope(k, r) + r * x.ln_1p() - (k + r) * x / (1.0 + x)
            })
            .sum();
        let w: Vec<f64> = self.mu.iter().map(|mu| 1.0 / (1.0 / mu + alpha)).collect();
        let w2: Vec<f64> = w.iter().map(|w| w * w).collect();
        let adjustment = match cholesky(&cross_product(&self.design.x, &w, p), p) {
            Some(l) => {
                let inverse = cholesky_inverse(&l, p);
                let change = cross_product(&self.design.x, &w2, p);
                0.5 * alpha * inverse.iter().zip(&change).map(|(a, b)| a * b).sum::<f64>()
            }
            None => 0.0,
        };
        likelihood + adjustment
    }

    /// The peak near `at`, to the last digits. Close to a peak the likelihood
    /// is flat: comparing its values finds the place to five digits or so, and
    /// the rest is rounding, which differs between compilers. Its slope is
    /// steep there and goes through nought at the peak.
    fn settle(&self, at: f64, low: f64, high: f64, prior: Option<(f64, f64)>) -> f64 {
        let slope = |a: f64| {
            self.slope(a) - prior.map_or(0.0, |(centre, variance)| (a - centre) / variance)
        };
        let mut width = 1e-5;
        let (mut left, mut right, mut up, mut down);
        loop {
            (left, right) = ((at - width).max(low), (at + width).min(high));
            (up, down) = (slope(left), slope(right));
            if up > 0.0 && down < 0.0 {
                break;
            }
            width *= 10.0;
            if width > 0.2 {
                // No peak here: the highest place is an end of the range.
                return at;
            }
        }
        // False position, with the Illinois rule against one side sticking.
        let mut last = 0;
        for _ in 0..100 {
            let mut middle = (left * down - right * up) / (down - up);
            if !(middle > left && middle < right) {
                middle = 0.5 * (left + right);
            }
            let value = slope(middle);
            if value == 0.0 || right - left <= 1e-13 * (1.0 + middle.abs()) {
                return middle;
            }
            if value > 0.0 {
                let moved = middle - left;
                (left, up) = (middle, value);
                if last == 1 {
                    down *= 0.5;
                }
                last = 1;
                if moved <= 1e-14 * (1.0 + middle.abs()) {
                    return middle;
                }
            } else {
                let moved = right - middle;
                (right, down) = (middle, value);
                if last == -1 {
                    up *= 0.5;
                }
                last = -1;
                if moved <= 1e-14 * (1.0 + middle.abs()) {
                    return middle;
                }
            }
        }
        0.5 * (left + right)
    }

    /// The peak of the adjusted likelihood reached by going uphill from
    /// `start`, as log dispersion. It is not always the highest point: the
    /// adjustment grows with log(alpha) without end, so with few counts the
    /// likelihood climbs again towards absurd dispersions.
    fn climb(&self, start: f64, highest: f64) -> f64 {
        const STEP: f64 = 0.25;
        let score = |a: f64| self.adjusted(a);
        let (low, high) = ((MIN_DISPERSION / 10.0).ln(), highest.ln());
        let mut at = start.ln().clamp(low, high);
        let mut here = score(at);
        for step in [STEP, -STEP] {
            let mut moved = false;
            loop {
                let next = (at + step).clamp(low, high);
                let value = score(next);
                if value <= here || next == at {
                    break;
                }
                (at, here, moved) = (next, value, true);
            }
            if moved {
                break;
            }
        }
        let near = maximise(&score, (at - STEP).max(low), (at + STEP).min(high), 1e-6);
        self.settle(near, low, high, None)
    }

    /// The log dispersion with the highest adjusted likelihood, or
    /// posterior when there is a prior (mean and variance of log alpha).
    fn maximum(&self, highest: f64, prior: Option<(f64, f64)>) -> f64 {
        let score = |a: f64| {
            let mut value = self.adjusted(a);
            if let Some((centre, variance)) = prior {
                value -= (a - centre).powi(2) / (2.0 * variance);
            }
            value
        };
        // A coarse look along the whole range first: the likelihood can have
        // a flat stretch or a second bump towards zero dispersion.
        let low = (MIN_DISPERSION / 10.0).ln();
        let high = highest.ln();
        const STEPS: usize = 32;
        let at = |i: usize| low + (high - low) * i as f64 / STEPS as f64;
        let mut best = 0;
        let mut best_score = f64::NEG_INFINITY;
        for i in 0..=STEPS {
            let value = score(at(i));
            if value > best_score {
                (best, best_score) = (i, value);
            }
        }
        let near = maximise(
            &score,
            at(best.saturating_sub(1)),
            at((best + 1).min(STEPS)),
            1e-6,
        );
        self.settle(near, low, high, prior)
    }
}

/// The result of one gene's fit of the mean.
struct MeanFit {
    /// Coefficients on the natural log scale.
    beta: Vec<f64>,
    /// Means without the lower bound.
    mu: Vec<f64>,
    converged: bool,
}

/// Weights mu / (1 + alpha mu) at means kept above the bound.
fn weights(mu: &[f64], alpha: f64) -> Vec<f64> {
    mu.iter()
        .map(|&mu| {
            let mu = mu.max(MIN_MEAN);
            mu / (1.0 + alpha * mu)
        })
        .collect()
}

/// Iteratively reweighted least squares with a ridge `lambda` on each
/// coefficient, per (natural log unit)^2.
fn fit_means(
    k: &[f64],
    s: &[f64],
    design: &Design,
    alpha: f64,
    lambda: &[f64],
    start: Option<&[f64]>,
) -> MeanFit {
    let p = design.coefficients;
    let linear = |beta: &[f64], j: usize| -> f64 {
        design.row(j).iter().zip(beta).map(|(x, b)| x * b).sum()
    };
    let means =
        |beta: &[f64]| -> Vec<f64> { (0..k.len()).map(|j| s[j] * linear(beta, j).exp()).collect() };
    let solve = |w: &[f64], z: &[f64]| -> Option<Vec<f64>> {
        let mut a = cross_product(&design.x, w, p);
        for r in 0..p {
            a[r * p + r] += lambda[r];
        }
        let l = cholesky(&a, p)?;
        let mut b = vec![0.0; p];
        for j in 0..k.len() {
            for (r, x) in design.row(j).iter().enumerate() {
                b[r] += x * w[j] * z[j];
            }
        }
        cholesky_solve(&l, p, &mut b);
        Some(b)
    };
    // The first guess is an ordinary fit to the logs.
    let mut beta = match start {
        Some(beta) => beta.to_vec(),
        None => {
            let z: Vec<f64> = k.iter().zip(s).map(|(k, s)| (k / s + 0.1).ln()).collect();
            solve(&vec![1.0; k.len()], &z).unwrap_or_else(|| vec![0.0; p])
        }
    };
    let mut converged = false;
    let mut settling = 0;
    let mut deviance = f64::INFINITY;
    for _ in 0..200 {
        let mu: Vec<f64> = means(&beta).iter().map(|mu| mu.max(MIN_MEAN)).collect();
        let w = weights(&mu, alpha);
        let z: Vec<f64> = (0..k.len())
            .map(|j| (mu[j] / s[j]).ln() + (k[j] - mu[j]) / mu[j])
            .collect();
        let Some(next) = solve(&w, &z) else { break };
        if next.iter().any(|b| !b.is_finite() || b.abs() > 30.0) {
            break;
        }
        let change = next
            .iter()
            .zip(&beta)
            .map(|(new, old)| (new - old).abs())
            .fold(0.0, f64::max);
        beta = next;
        let mu: Vec<f64> = means(&beta).iter().map(|mu| mu.max(MIN_MEAN)).collect();
        let now = -2.0 * log_likelihood(k, &mu, alpha);
        // The deviance stops changing while the last digits of the
        // coefficients still do, so a few more rounds settle those.
        if converged && (change < 1e-13 || settling == 20) {
            break;
        }
        if converged {
            settling += 1;
        }
        converged |= (now - deviance).abs() / (now.abs() + 0.1) < 1e-13;
        deviance = now;
    }
    if !converged {
        // Newton steps on the penalised likelihood itself, each halved until
        // it climbs, with the coefficients kept within 30 log2 units.
        let score = |beta: &[f64]| {
            let mu: Vec<f64> = means(beta);
            log_likelihood(k, &mu, alpha)
                - 0.5 * beta.iter().zip(lambda).map(|(b, l)| l * b * b).sum::<f64>()
        };
        if beta.iter().any(|b| !b.is_finite()) {
            beta = vec![0.0; p];
        }
        let mut current = score(&beta);
        for _ in 0..500 {
            let mu = means(&beta);
            let w: Vec<f64> = mu.iter().map(|mu| mu / (1.0 + alpha * mu)).collect();
            let mut a = cross_product(&design.x, &w, p);
            let mut step = vec![0.0; p];
            for j in 0..k.len() {
                let residual = (k[j] - mu[j]) / (1.0 + alpha * mu[j]);
                for (r, x) in design.row(j).iter().enumerate() {
                    step[r] += x * residual;
                }
            }
            for r in 0..p {
                step[r] -= lambda[r] * beta[r];
                a[r * p + r] += lambda[r] + 1e-12;
            }
            let Some(l) = cholesky(&a, p) else { break };
            cholesky_solve(&l, p, &mut step);
            let mut size = 1.0;
            let mut moved = false;
            while size > 1e-10 {
                let next: Vec<f64> = beta
                    .iter()
                    .zip(&step)
                    .map(|(b, d)| (b + size * d).clamp(-30.0 * LN2, 30.0 * LN2))
                    .collect();
                let value = score(&next);
                if value > current {
                    converged = value - current < 1e-12 * (1.0 + current.abs());
                    (beta, current, moved) = (next, value, true);
                    break;
                }
                size *= 0.5;
            }
            if !moved || converged {
                converged = true;
                break;
            }
        }
    }
    let mu = means(&beta);
    MeanFit {
        beta,
        mu,
        converged,
    }
}

/// (XᵗWX + λ)⁻¹ XᵗWX (XᵗWX + λ)⁻¹, on the natural log scale.
fn covariance(design: &Design, mu: &[f64], alpha: f64, lambda: &[f64]) -> Vec<f64> {
    let p = design.coefficients;
    let information = cross_product(&design.x, &weights(mu, alpha), p);
    let mut ridged = information.clone();
    for r in 0..p {
        ridged[r * p + r] += lambda[r];
    }
    let Some(l) = cholesky(&ridged, p) else {
        return vec![f64::NAN; p * p];
    };
    let inverse = cholesky_inverse(&l, p);
    let multiply = |a: &[f64], b: &[f64]| {
        let mut out = vec![0.0; p * p];
        for i in 0..p {
            for j in 0..p {
                out[i * p + j] = (0..p).map(|q| a[i * p + q] * b[q * p + j]).sum();
            }
        }
        out
    };
    multiply(&multiply(&inverse, &information), &inverse)
}

/// How to fit; see [`fit`].
#[derive(Clone, Debug)]
pub struct Options {
    pub size_factors: Option<Vec<f64>>,
    /// Use one dispersion for all means instead of the curve.
    pub mean_trend: bool,
    /// Dispersions to use as they are, one for each gene.
    pub dispersions: Option<Vec<f64>>,
    /// Gene-wise estimates to use instead of searching for them, one for each
    /// gene; the trend and the shrinkage towards it still follow.
    pub gene_dispersions: Option<Vec<f64>>,
    /// Replace outlying counts in groups of this many samples or more.
    pub replace_from: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size_factors: None,
            mean_trend: false,
            dispersions: None,
            gene_dispersions: None,
            replace_from: Some(7),
        }
    }
}

/// Everything the tests need to know about each gene. Coefficients are log2.
#[derive(Clone, Debug)]
pub struct Fit {
    /// The counts the means were fitted to, outliers replaced.
    pub counts: Counts,
    pub size_factors: Vec<f64>,
    pub base_mean: Vec<f64>,
    pub gene_dispersion: Vec<f64>,
    pub trend_dispersion: Vec<f64>,
    pub dispersion: Vec<f64>,
    pub dispersion_outlier: Vec<bool>,
    pub trend: Option<Trend>,
    /// The robust standard deviation of log residuals from the trend.
    pub residual_sd: f64,
    /// The variance of the prior on log dispersion.
    pub prior_variance: f64,
    pub beta: Vec<f64>,
    /// Covariances of the coefficients, p x p for each gene.
    pub covariance: Vec<f64>,
    pub converged: Vec<bool>,
    /// The largest Cook's distance among samples with two or more others
    /// like them; NaN where there is none.
    pub max_cooks: Vec<f64>,
    pub cooks: Vec<f64>,
    /// How many counts were replaced.
    pub replaced: Vec<usize>,
    pub notes: Vec<String>,
}

/// Normalised counts K / s of a gene.
fn normalised(k: &[f64], s: &[f64]) -> Vec<f64> {
    k.iter().zip(s).map(|(k, s)| k / s).collect()
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn variance(values: &[f64]) -> f64 {
    let centre = mean(values);
    values.iter().map(|v| (v - centre).powi(2)).sum::<f64>() / (values.len() - 1) as f64
}

/// The gene-wise dispersions and the means they were found at.
fn gene_dispersions(
    counts: &Counts,
    s: &[f64],
    design: &Design,
    rows: &[usize],
    given: Option<&[f64]>,
    run: &Run,
) -> Result<(Vec<f64>, Vec<Vec<f64>>), String> {
    let (m, p) = (counts.samples, design.coefficients);
    let highest = (m as f64).max(10.0);
    let groups = design.groups();
    let group_count = groups.iter().max().map_or(0, |g| g + 1);
    let mean_inverse = s.iter().map(|s| 1.0 / s).sum::<f64>() / m as f64;
    // The hat matrix of the ordinary least-squares fit to normalised counts.
    let ones = vec![1.0; m];
    let l = cholesky(&cross_product(&design.x, &ones, p), p).expect("a design of full rank");
    let inverse = cholesky_inverse(&l, p);
    let ridge = vec![RIDGE / (LN2 * LN2); p];
    let found = run.each(rows.len(), |at| {
        let k = counts.row(rows[at]);
        let q = normalised(k, s);
        let mut xq = vec![0.0; p];
        for j in 0..m {
            for (r, x) in design.row(j).iter().enumerate() {
                xq[r] += x * q[j];
            }
        }
        let coefficients: Vec<f64> = (0..p)
            .map(|i| (0..p).map(|r| inverse[i * p + r] * xq[r]).sum())
            .collect();
        let fitted: Vec<f64> = (0..m)
            .map(|j| {
                design
                    .row(j)
                    .iter()
                    .zip(&coefficients)
                    .map(|(x, b)| x * b)
                    .sum::<f64>()
            })
            .collect();
        let rough = fitted
            .iter()
            .zip(&q)
            .map(|(mu, q)| {
                let mu = mu.max(1.0);
                ((q - mu).powi(2) - mu) / (mu * mu)
            })
            .sum::<f64>()
            / (m - p) as f64;
        let centre = mean(&q);
        let moments = (variance(&q) - mean_inverse * centre) / (centre * centre);
        let start = rough.max(0.0).min(moments).clamp(MIN_DISPERSION, highest);
        // Counts that vary no more than Poisson counts do, by their variance,
        // say nothing about the trend. Their likelihood can still peak at a
        // small dispersion, and with few samples so many do that they pull
        // the trend down and let too many genes through the test.
        let varies = rough.min(moments) > MIN_DISPERSION;
        let mu = if group_count == p {
            // One mean for each group of samples, which is the exact fit.
            (0..m).map(|j| fitted[j] * s[j]).collect::<Vec<f64>>()
        } else {
            fit_means(k, s, design, start, &ridge, None).mu
        };
        let mu: Vec<f64> = mu.iter().map(|mu| mu.max(MIN_MEAN)).collect();
        let problem = DispersionProblem { k, mu: &mu, design };
        let dispersion = if let Some(given) = given {
            given[rows[at]].clamp(MIN_DISPERSION, highest)
        } else if varies {
            let found = problem
                .climb(start, highest)
                .exp()
                .clamp(MIN_DISPERSION, highest);
            // DESeq2 keeps its first estimate when the search raises the
            // adjusted likelihood by less than a millionth of its size there,
            // the size taken without the terms that do not involve the
            // dispersion (sum of k log mu and of log k!). Seen in its results
            // for 435 of 436 genes of GSE96870; for counts in the thousands
            // that keeps estimates a few per cent from the peak.
            let size = problem.adjusted(start.ln())
                - k.iter()
                    .zip(&mu)
                    .filter(|(k, _)| **k > 0.0)
                    .map(|(k, mu)| k * mu.ln())
                    .sum::<f64>();
            let gain = problem.adjusted(found.ln()) - problem.adjusted(start.ln());
            if gain < size.abs() * 1e-6 {
                start
            } else {
                found
            }
        } else {
            MIN_DISPERSION
        };
        (dispersion, mu)
    })?;
    Ok(found.into_iter().unzip())
}

/// Fit `extra / mean + asymptotic` by gamma regression with an identity
/// link, leaving out genes far from the curve. None when it does not settle
/// on a curve that is positive.
fn parametric_trend(means: &[f64], dispersions: &[f64]) -> Option<Trend> {
    let mut a = [0.1, 1.0];
    for _ in 0..10 {
        let used: Vec<(f64, f64)> = means
            .iter()
            .zip(dispersions)
            .map(|(m, d)| (1.0 / m, *d))
            .filter(|(x, d)| {
                let ratio = d / (a[0] + a[1] * x);
                ratio > 1e-4 && ratio < 15.0
            })
            .collect();
        let previous = a;
        let mut settled = false;
        for _ in 0..100 {
            // Weighted least squares with weights 1 / fitted^2.
            let (mut s0, mut s1, mut s2, mut t0, mut t1) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (x, d) in &used {
                let fitted = a[0] + a[1] * x;
                if fitted <= 0.0 {
                    return None;
                }
                let w = 1.0 / (fitted * fitted);
                s0 += w;
                s1 += w * x;
                s2 += w * x * x;
                t0 += w * d;
                t1 += w * x * d;
            }
            let determinant = s0 * s2 - s1 * s1;
            let mut next = [
                (s2 * t0 - s1 * t1) / determinant,
                (s0 * t1 - s1 * t0) / determinant,
            ];
            if !next.iter().all(|v| v.is_finite()) {
                return None;
            }
            // A step from far away can overshoot to a curve that is negative
            // for some genes, though the best one is not. Half the step, as
            // often as it takes, keeps it positive.
            for _ in 0..60 {
                if used.iter().all(|(x, _)| next[0] + next[1] * x > 0.0) {
                    break;
                }
                next = [(next[0] + a[0]) / 2.0, (next[1] + a[1]) / 2.0];
            }
            let change = (next[0] - a[0]).abs() + (next[1] - a[1]).abs();
            a = next;
            if change < 1e-12 * (a[0].abs() + a[1].abs()) {
                settled = true;
                break;
            }
        }
        if !settled || a[0] <= 0.0 || a[1] <= 0.0 {
            return None;
        }
        let moved: f64 = a
            .iter()
            .zip(previous)
            .map(|(a, b)| (a / b).ln().powi(2))
            .sum();
        if moved < 1e-6 {
            return Some(Trend::Parametric {
                asymptotic: a[0],
                extra: a[1],
            });
        }
    }
    None
}

/// The curve through the dispersions, or their mean when that is asked for
/// or they do not follow a curve.
fn dispersion_trend(means: &[f64], dispersions: &[f64], flat: bool) -> Trend {
    let curve = if flat {
        None
    } else {
        parametric_trend(means, dispersions)
    };
    curve.unwrap_or_else(|| Trend::Mean {
        dispersion: mean(dispersions),
    })
}

/// `n` rows spanning the range of mean normalised counts, as DESeq2's vst
/// chooses the genes it fits its curve to: of the rows whose mean normalised
/// count is above 5, in order of that mean, those at round(seq(1, rows, length.out
/// = n)). Fitting the curve to these is much faster than to every row.
pub fn spanning_rows(
    counts: &Counts,
    size_factors: &[f64],
    n: usize,
) -> Result<Vec<usize>, String> {
    let means: Vec<f64> = (0..counts.genes)
        .map(|g| mean(&normalised(counts.row(g), size_factors)))
        .collect();
    let mut kept: Vec<usize> = (0..counts.genes).filter(|&g| means[g] > 5.0).collect();
    if n < 2 || kept.len() < n {
        return Err(format!(
            "{} rows have a mean normalised count above 5, fewer than the {n} asked for (at least 2); fit the curve to every row instead",
            kept.len()
        ));
    }
    kept.sort_by(|&a, &b| means[a].total_cmp(&means[b]));
    let step = (kept.len() - 1) as f64 / (n - 1) as f64;
    Ok((0..n)
        .map(|k| {
            let at = if k + 1 == n {
                kept.len() as f64
            } else {
                1.0 + k as f64 * step
            };
            kept[at.round_ties_even() as usize - 1]
        })
        .collect())
}

impl Counts {
    /// These rows only, in this order.
    pub fn rows(&self, rows: &[usize]) -> Counts {
        Counts {
            genes: rows.len(),
            samples: self.samples,
            values: rows
                .iter()
                .flat_map(|&g| self.row(g).iter().copied())
                .collect(),
        }
    }
}

/// The dispersion trend of the counts and the size factors, without fitting
/// anything else.
pub fn trend_only(
    counts: &Counts,
    design: &Design,
    given: Option<Vec<f64>>,
    flat: bool,
    run: &Run,
) -> Result<(Trend, Vec<f64>), String> {
    let s = match given {
        Some(s) => s,
        None => size_factors(counts)?,
    };
    if counts.samples <= design.coefficients {
        return Err("there are no more samples than coefficients, so there is nothing to estimate dispersions from".into());
    }
    let means: Vec<f64> = (0..counts.genes)
        .map(|g| mean(&normalised(counts.row(g), &s)))
        .collect();
    let rows: Vec<usize> = (0..counts.genes).filter(|&g| means[g] > 0.0).collect();
    let (gene_wise, _) = gene_dispersions(counts, &s, design, &rows, None, run)?;
    let (x, d): (Vec<f64>, Vec<f64>) = rows
        .iter()
        .zip(&gene_wise)
        .filter(|(_, d)| **d > 10.0 * MIN_DISPERSION)
        .map(|(&g, d)| (means[g], *d))
        .unzip();
    if d.is_empty() {
        return Err("no gene varies more than Poisson counts do, so there is no dispersion to take the variance from".into());
    }
    Ok((dispersion_trend(&x, &d, flat), s))
}

/// The mean of the middle of sorted values, `trim` off each end.
fn trimmed_mean(values: &[f64], trim: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let cut = (sorted.len() as f64 * trim).floor() as usize;
    mean(&sorted[cut..sorted.len() - cut])
}

/// The prior variance when there are too few samples to subtract the
/// sampling variance. The paper takes the one whose predicted residuals, the
/// logarithm of chi-squared/d plus a normal, are nearest the observed ones in
/// Kullback-Leibler divergence, from simulated histograms. The divergence
/// from the observed to a predicted density is least where the predicted
/// density gives the observations the greatest likelihood, so that is what
/// is done here, without a simulation or bins. Residuals outside the range
/// the trend is fitted to (ratios 1e-4 to 15) are left out.
fn matched_prior_variance(residuals: &[f64], df: f64) -> f64 {
    let (low, high) = (1e-4f64.ln(), 15f64.ln());
    let inside: Vec<f64> = residuals
        .iter()
        .copied()
        .filter(|r| *r > low && *r < high)
        .collect();
    if inside.len() < 2 {
        return 0.0;
    }
    // The density of log(chi-squared_d / d) on a fine grid.
    let half = df / 2.0;
    const FINE: f64 = 0.02;
    let points: Vec<(f64, f64)> = (0..((30.0 / FINE) as usize))
        .map(|i| {
            let y = -25.0 + FINE * i as f64;
            let log_q = y + df.ln();
            let density = half * log_q - 0.5 * log_q.exp() - half * 2f64.ln() - ln_gamma(half);
            (y, density.exp() * FINE)
        })
        .filter(|(_, weight)| *weight > 1e-12)
        .collect();
    // Residuals are counted in the same fine steps, so that the cost does
    // not grow with the number of genes.
    let mut counted = vec![0.0; ((high - low) / FINE) as usize + 1];
    for r in &inside {
        counted[((r - low) / FINE) as usize] += 1.0;
    }
    let score = |variance: f64| {
        let sd = variance.sqrt();
        let density = |r: f64| -> f64 {
            points
                .iter()
                .map(|(y, weight)| weight * (-0.5 * ((r - y) / sd).powi(2)).exp())
                .sum::<f64>()
                / (sd * (2.0 * std::f64::consts::PI).sqrt())
        };
        let mass: f64 = points
            .iter()
            .map(|(y, weight)| weight * (normal_cdf((high - y) / sd) - normal_cdf((low - y) / sd)))
            .sum();
        counted
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0.0)
            .map(|(i, n)| n * density(low + FINE * (i as f64 + 0.5)).ln())
            .sum::<f64>()
            - inside.len() as f64 * mass.ln()
    };
    maximise(&score, 0.01, 10.0, 1e-4)
}

/// The final dispersion of one gene: its own when it lies far above the
/// trend, otherwise the most probable given the trend.
#[allow(clippy::too_many_arguments)]
fn final_dispersion(
    k: &[f64],
    mu: &[f64],
    design: &Design,
    gene_wise: f64,
    trend: f64,
    sd: f64,
    prior: f64,
) -> (f64, bool) {
    if gene_wise.ln() > trend.ln() + 2.0 * sd {
        return (gene_wise, true);
    }
    let highest = (design.samples as f64).max(10.0);
    let best = DispersionProblem { k, mu, design }
        .maximum(highest, Some((trend.ln(), prior)))
        .exp();
    (best.clamp(MIN_DISPERSION, highest), false)
}

/// Fit the model to every gene. The result does not depend on the number of
/// threads of `run`.
pub fn fit(counts: &Counts, design: &Design, options: &Options, run: &Run) -> Result<Fit, String> {
    let (n, m, p) = (counts.genes, counts.samples, design.coefficients);
    let s = match &options.size_factors {
        Some(s) => s.clone(),
        None => size_factors(counts)?,
    };
    let mut notes = Vec::new();
    let base_mean: Vec<f64> = (0..n)
        .map(|g| mean(&normalised(counts.row(g), &s)))
        .collect();
    let rows: Vec<usize> = (0..n).filter(|&g| base_mean[g] > 0.0).collect();
    let mut fit = Fit {
        counts: counts.clone(),
        size_factors: s.clone(),
        base_mean,
        gene_dispersion: vec![f64::NAN; n],
        trend_dispersion: vec![f64::NAN; n],
        dispersion: vec![f64::NAN; n],
        dispersion_outlier: vec![false; n],
        trend: None,
        residual_sd: f64::NAN,
        prior_variance: f64::NAN,
        beta: vec![f64::NAN; n * p],
        covariance: vec![f64::NAN; n * p * p],
        converged: vec![true; n],
        max_cooks: vec![f64::NAN; n],
        cooks: vec![f64::NAN; n * m],
        replaced: vec![0; n],
        notes: Vec::new(),
    };
    if let Some(given) = &options.dispersions {
        for &g in &rows {
            fit.dispersion[g] = given[g];
        }
    } else {
        if m <= p {
            return Err(format!("{m} samples and {p} coefficients leave nothing to estimate dispersions from; give dispersions or a smaller design"));
        }
        let given = options.gene_dispersions.as_deref();
        let (gene_wise, means) = gene_dispersions(counts, &s, design, &rows, given, run)?;
        // An estimate at the lower bound says only that the gene varies no
        // more than Poisson counts do, not where its dispersion lies.
        let usable: Vec<usize> = (0..rows.len())
            .filter(|&i| gene_wise[i] > 10.0 * MIN_DISPERSION)
            .collect();
        for (i, &g) in rows.iter().enumerate() {
            fit.gene_dispersion[g] = gene_wise[i];
        }
        if usable.is_empty() {
            notes.push("no gene varies more than Poisson counts do, so the gene-wise dispersions are used as they are".to_string());
            for (i, &g) in rows.iter().enumerate() {
                fit.dispersion[g] = gene_wise[i];
            }
        } else {
            let x: Vec<f64> = usable.iter().map(|&i| fit.base_mean[rows[i]]).collect();
            let d: Vec<f64> = usable.iter().map(|&i| gene_wise[i]).collect();
            let trend = dispersion_trend(&x, &d, options.mean_trend);
            if !options.mean_trend && matches!(trend, Trend::Mean { .. }) {
                notes.push("the dispersions do not follow the curve a/mean + b, so one dispersion, their mean, is the trend".to_string());
            }
            fit.trend = Some(trend);
            for &g in &rows {
                fit.trend_dispersion[g] = trend.at(fit.base_mean[g]);
            }
            let residuals: Vec<f64> = usable
                .iter()
                .map(|&i| gene_wise[i].ln() - fit.trend_dispersion[rows[i]].ln())
                .collect();
            let centre = median(&residuals);
            let deviations: Vec<f64> = residuals.iter().map(|r| (r - centre).abs()).collect();
            let sd = median(&deviations) / normal_quantile(0.75);
            let df = (m - p) as f64;
            fit.residual_sd = sd;
            fit.prior_variance = if df <= 3.0 {
                matched_prior_variance(&residuals, df).max(0.25)
            } else {
                (sd * sd - trigamma(df / 2.0)).max(0.25)
            };
            let last = run.each(rows.len(), |i| {
                let g = rows[i];
                final_dispersion(
                    counts.row(g),
                    &means[i],
                    design,
                    gene_wise[i],
                    fit.trend_dispersion[g],
                    sd,
                    fit.prior_variance,
                )
            })?;
            for (&g, found) in rows.iter().zip(last) {
                (fit.dispersion[g], fit.dispersion_outlier[g]) = found;
            }
        }
    }
    let ridge = vec![RIDGE / (LN2 * LN2); p];
    fit_genes(counts, design, &ridge, &rows, &mut fit, run)?;
    let groups = Replicates::new(design);
    if groups.any(3) && m > p {
        let found = run.each(rows.len(), |i| cooks(design, &groups, rows[i], &fit))?;
        for (&g, found) in rows.iter().zip(found) {
            if let Some((distances, largest)) = found {
                fit.cooks[g * m..(g + 1) * m].copy_from_slice(&distances);
                fit.max_cooks[g] = largest;
            }
        }
        if let Some(from) = options.replace_from {
            replace_outliers(design, options, &groups, from, &ridge, &mut fit, run)?;
        }
    }
    fit.notes = notes;
    Ok(fit)
}

/// Fit the means of the genes `rows` at their dispersions and fill in their
/// rows.
fn fit_genes(
    counts: &Counts,
    design: &Design,
    ridge: &[f64],
    rows: &[usize],
    fit: &mut Fit,
    run: &Run,
) -> Result<(), String> {
    let p = design.coefficients;
    let found = run.each(rows.len(), |i| {
        let (k, alpha) = (counts.row(rows[i]), fit.dispersion[rows[i]]);
        let means = fit_means(k, &fit.size_factors, design, alpha, ridge, None);
        let covariance = covariance(design, &means.mu, alpha, ridge);
        (means.beta, covariance, means.converged)
    })?;
    for (&g, (beta, covariance, converged)) in rows.iter().zip(found) {
        for (slot, b) in fit.beta[g * p..(g + 1) * p].iter_mut().zip(&beta) {
            *slot = b / LN2;
        }
        for (slot, c) in fit.covariance[g * p * p..(g + 1) * p * p]
            .iter_mut()
            .zip(&covariance)
        {
            *slot = c / (LN2 * LN2);
        }
        fit.converged[g] = converged;
    }
    Ok(())
}

/// The samples that share a row of the design.
struct Replicates {
    group: Vec<usize>,
    size: Vec<usize>,
}

impl Replicates {
    fn new(design: &Design) -> Self {
        let group = design.groups();
        let mut size = vec![0; group.iter().max().map_or(0, |g| g + 1)];
        for g in &group {
            size[*g] += 1;
        }
        Self { group, size }
    }

    fn any(&self, smallest: usize) -> bool {
        self.size.iter().any(|n| *n >= smallest)
    }

    fn of(&self, sample: usize) -> usize {
        self.size[self.group[sample]]
    }
}

/// The variance of some values without their extremes: the trimmed mean of
/// the squared distances from their trimmed mean, over what it is for normal
/// values of variance one. A third goes at each end of three values, which
/// leaves the middle one, a quarter of up to 23, and an eighth of more.
fn trimmed_variance(values: &[f64]) -> f64 {
    let trim = match values.len() {
        0..=3 => 1.0 / 3.0,
        4..=23 => 0.25,
        _ => 0.125,
    };
    let centre = trimmed_mean(values, trim);
    let squares: Vec<f64> = values.iter().map(|v| (v - centre).powi(2)).collect();
    // The mean of z^2 between its quantiles `trim` and 1 - `trim`, where z is
    // normal, by parts.
    let (a, b) = (
        normal_quantile((1.0 + trim) / 2.0),
        normal_quantile(1.0 - trim / 2.0),
    );
    let density = |z: f64| (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt();
    let usual = 1.0 - 2.0 * (b * density(b) - a * density(a)) / (1.0 - 2.0 * trim);
    trimmed_mean(&squares, trim) / usual
}

/// A dispersion that one or two outlying counts do not inflate, for Cook's
/// distances: the paper's method of moments, with the largest trimmed
/// variance of the groups of three or more like samples, or that of all
/// samples together when there is no such group. The paper does not say how
/// the variance is made robust; these choices and the least value, 0.04, are
/// those that give DESeq2's published distances back.
fn robust_dispersion(q: &[f64], groups: &Replicates) -> f64 {
    let centre = mean(q);
    let variance = (0..groups.size.len())
        .filter(|&g| groups.size[g] >= 3)
        .map(|g| {
            let values: Vec<f64> = (0..q.len())
                .filter(|&j| groups.group[j] == g)
                .map(|j| q[j])
                .collect();
            trimmed_variance(&values)
        })
        .fold(f64::NAN, f64::max);
    let variance = if variance.is_nan() {
        trimmed_variance(q)
    } else {
        variance
    };
    ((variance - centre) / (centre * centre)).max(0.04)
}

/// Cook's distance of every sample of a gene, and the largest among samples
/// with at least two others like them.
fn cooks(design: &Design, groups: &Replicates, g: usize, fit: &Fit) -> Option<(Vec<f64>, f64)> {
    let (m, p) = (design.samples, design.coefficients);
    let (k, s) = (fit.counts.row(g), &fit.size_factors);
    let mu: Vec<f64> = (0..m)
        .map(|j| {
            let eta: f64 = design
                .row(j)
                .iter()
                .zip(&fit.beta[g * p..(g + 1) * p])
                .map(|(x, b)| x * b)
                .sum();
            (s[j] * eta.exp2()).max(MIN_MEAN)
        })
        .collect();
    let w = weights(&mu, fit.dispersion[g]);
    let l = cholesky(&cross_product(&design.x, &w, p), p)?;
    let alpha = robust_dispersion(&normalised(k, s), groups);
    let mut distances = vec![f64::NAN; m];
    let mut largest = f64::NAN;
    for j in 0..m {
        let mut solved = design.row(j).to_vec();
        cholesky_solve(&l, p, &mut solved);
        let leverage: f64 = w[j]
            * design
                .row(j)
                .iter()
                .zip(&solved)
                .map(|(x, v)| x * v)
                .sum::<f64>();
        let residual = (k[j] - mu[j]).powi(2) / (mu[j] + alpha * mu[j] * mu[j]);
        let distance = residual / p as f64 * leverage / (1.0 - leverage).powi(2);
        distances[j] = distance;
        if groups.of(j) >= 3 {
            largest = largest.max(distance);
        }
    }
    Some((distances, largest))
}

/// The distance above which a count is taken for an outlier.
pub fn cooks_cutoff(samples: usize, coefficients: usize) -> f64 {
    if samples <= coefficients {
        return f64::INFINITY;
    }
    f_distribution_quantile(0.99, coefficients as f64, (samples - coefficients) as f64)
}

/// Put the value expected without any effect, the trimmed mean over all
/// samples, in place of outlying counts of groups large enough to spare one,
/// and fit those genes again.
fn replace_outliers(
    design: &Design,
    options: &Options,
    groups: &Replicates,
    from: usize,
    ridge: &[f64],
    fit: &mut Fit,
    run: &Run,
) -> Result<(), String> {
    let m = design.samples;
    if !groups.any(from.max(3)) {
        return Ok(());
    }
    let cutoff = cooks_cutoff(m, design.coefficients);
    let mut changed = Vec::new();
    let mut counts = fit.counts.clone();
    for g in 0..counts.genes {
        let outlying: Vec<usize> = (0..m)
            .filter(|&j| groups.of(j) >= from.max(3) && fit.cooks[g * m + j] > cutoff)
            .collect();
        if outlying.is_empty() {
            continue;
        }
        let expected = trimmed_mean(&normalised(fit.counts.row(g), &fit.size_factors), 0.2);
        for &j in &outlying {
            counts.values[g * m + j] = (expected * fit.size_factors[j]).round();
        }
        fit.replaced[g] = outlying.len();
        // What is left of the largest distance belongs to smaller groups.
        fit.max_cooks[g] = (0..m)
            .filter(|&j| (3..from.max(3)).contains(&groups.of(j)))
            .map(|j| fit.cooks[g * m + j])
            .fold(f64::NAN, f64::max);
        changed.push(g);
    }
    let (mut alive, mut empty) = (Vec::new(), Vec::new());
    for g in changed {
        fit.base_mean[g] = mean(&normalised(counts.row(g), &fit.size_factors));
        if fit.base_mean[g] > 0.0 {
            alive.push(g);
        } else {
            empty.push(g);
        }
    }
    if options.dispersions.is_none() {
        let (gene_wise, means) =
            gene_dispersions(&counts, &fit.size_factors, design, &alive, None, run)?;
        for (i, &g) in alive.iter().enumerate() {
            fit.gene_dispersion[g] = gene_wise[i];
            (fit.dispersion[g], fit.dispersion_outlier[g]) = match fit.trend {
                Some(trend) => {
                    fit.trend_dispersion[g] = trend.at(fit.base_mean[g]);
                    final_dispersion(
                        counts.row(g),
                        &means[i],
                        design,
                        gene_wise[i],
                        fit.trend_dispersion[g],
                        fit.residual_sd,
                        fit.prior_variance,
                    )
                }
                None => (gene_wise[i], false),
            };
        }
    }
    fit_genes(&counts, design, ridge, &alive, fit, run)?;
    let p = design.coefficients;
    for g in empty {
        fit.beta[g * p..(g + 1) * p].fill(f64::NAN);
        fit.covariance[g * p * p..(g + 1) * p * p].fill(f64::NAN);
        fit.dispersion[g] = f64::NAN;
    }
    fit.counts = counts;
    Ok(())
}

/// What a test of a log2 fold change asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alternative {
    /// The change is further from nought than the threshold.
    Beyond,
    /// The change is nearer to nought than the threshold.
    Within,
    /// The change is above the threshold.
    Greater,
    /// The change is below minus the threshold.
    Less,
}

/// What [`test`] needs beside the fit; the parts a caller keeps between
/// fitting and testing.
pub struct Tested<'a> {
    pub counts: &'a Counts,
    pub design: &'a Design,
    pub base_mean: &'a [f64],
    pub beta: &'a [f64],
    pub covariance: &'a [f64],
    pub max_cooks: &'a [f64],
}

/// How to test; see [`test`].
#[derive(Clone, Debug)]
pub struct TestOptions {
    pub threshold: f64,
    pub alternative: Alternative,
    /// The false discovery rate the filter is chosen for.
    pub alpha: f64,
    /// Filter on the mean count before adjusting.
    pub filter: bool,
    /// Genes with a larger Cook's distance get no p-value.
    pub cooks_cutoff: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct TestResult {
    pub change: Vec<f64>,
    pub se: Vec<f64>,
    pub statistic: Vec<f64>,
    pub p: Vec<f64>,
    pub adjusted: Vec<f64>,
    /// Why a gene has no adjusted p-value: "" when it has one, otherwise
    /// "no counts", "outlier" or "low mean".
    pub status: Vec<&'static str>,
    /// Genes with a mean below this were not adjusted.
    pub filter_threshold: f64,
}

/// Wald tests of one contrast of the coefficients.
pub fn test(fit: &Tested, contrast: &[f64], options: &TestOptions) -> TestResult {
    let (n, p) = (fit.counts.genes, fit.design.coefficients);
    let theta = options.threshold;
    let involved = involved_samples(fit.design, contrast);
    let mut out = TestResult {
        change: vec![f64::NAN; n],
        se: vec![f64::NAN; n],
        statistic: vec![f64::NAN; n],
        p: vec![f64::NAN; n],
        adjusted: vec![f64::NAN; n],
        status: vec![""; n],
        filter_threshold: 0.0,
    };
    for g in 0..n {
        let beta = &fit.beta[g * p..(g + 1) * p];
        if beta.iter().any(|b| !b.is_finite()) {
            out.status[g] = "no counts";
            continue;
        }
        let cov = &fit.covariance[g * p * p..(g + 1) * p * p];
        let mut change: f64 = beta.iter().zip(contrast).map(|(b, c)| b * c).sum();
        let mut variance = 0.0;
        for i in 0..p {
            for j in 0..p {
                variance += contrast[i] * contrast[j] * cov[i * p + j];
            }
        }
        let se = variance.sqrt();
        let row = fit.counts.row(g);
        if !involved.is_empty() && involved.iter().all(|&j| row[j] == 0.0) {
            // Nothing was counted in any sample compared; what the fit says
            // of them is the trace of where it stopped.
            change = 0.0;
        }
        let tail = |z: f64| normal_sf(z);
        let (statistic, value) = match options.alternative {
            Alternative::Beyond => {
                let z = (change.abs() - theta).max(0.0) / se;
                let direct = (change.abs() - theta) / se;
                // How often an estimate this far out, on either side, would
                // be seen were the change just at the threshold. The 2014
                // paper doubles the first part, which comes to the same
                // without a threshold and is more cautious with one.
                let other = (change.abs() + theta) / se;
                (change.signum() * z, (tail(direct) + tail(other)).min(1.0))
            }
            Alternative::Within => {
                let (above, below) = ((theta - change) / se, (change + theta) / se);
                (above.min(below), tail(above).max(tail(below)))
            }
            Alternative::Greater => {
                let z = (change - theta) / se;
                (z, tail(z))
            }
            Alternative::Less => {
                let z = (change + theta) / se;
                (z, tail(-z))
            }
        };
        out.change[g] = change;
        out.se[g] = se;
        out.statistic[g] = if change == 0.0 && theta == 0.0 {
            0.0
        } else {
            statistic
        };
        if options
            .cooks_cutoff
            .is_some_and(|cutoff| fit.max_cooks[g] > cutoff)
        {
            out.status[g] = "outlier";
        } else {
            out.p[g] = value;
        }
    }
    adjust(&mut out, fit.base_mean, options);
    out
}

/// Likelihood ratio tests: how much worse the counts fit a `reduced` design,
/// with the dispersions of the fit. Twice the difference of the
/// log-likelihoods is chi-squared with as many degrees of freedom as the
/// reduced design has coefficients fewer. Of the options only `alpha`,
/// `filter` and `cooks_cutoff` have a say.
pub fn likelihood_ratio(
    fit: &Tested,
    size_factors: &[f64],
    dispersion: &[f64],
    reduced: &Design,
    options: &TestOptions,
    run: &Run,
) -> Result<TestResult, String> {
    let (n, p) = (fit.counts.genes, fit.design.coefficients);
    if reduced.coefficients >= p {
        return Err(format!(
            "the reduced design has {} coefficients and the fit {p}; it must have fewer",
            reduced.coefficients
        ));
    }
    if !fit.design.contains(reduced) {
        return Err("the reduced design is not part of the design of the fit: leave terms out of that one and add none".into());
    }
    let df = p - reduced.coefficients;
    let ridge = vec![RIDGE / (LN2 * LN2); reduced.coefficients];
    let found = run.each(n, |g| {
        let beta = &fit.beta[g * p..(g + 1) * p];
        if beta.iter().any(|b| !b.is_finite()) {
            return None;
        }
        let k = fit.counts.row(g);
        let full: Vec<f64> = (0..fit.design.samples)
            .map(|j| {
                let eta: f64 = fit.design.row(j).iter().zip(beta).map(|(x, b)| x * b).sum();
                (size_factors[j] * (eta * LN2).exp()).max(f64::MIN_POSITIVE)
            })
            .collect();
        let less = fit_means(k, size_factors, reduced, dispersion[g], &ridge, None).mu;
        Some((2.0 * likelihood_gain(k, &full, &less, dispersion[g])).max(0.0))
    })?;
    let mut out = TestResult {
        change: vec![f64::NAN; n],
        se: vec![f64::NAN; n],
        statistic: vec![f64::NAN; n],
        p: vec![f64::NAN; n],
        adjusted: vec![f64::NAN; n],
        status: vec![""; n],
        filter_threshold: 0.0,
    };
    for (g, found) in found.into_iter().enumerate() {
        let Some(statistic) = found else {
            out.status[g] = "no counts";
            continue;
        };
        out.statistic[g] = statistic;
        if options
            .cooks_cutoff
            .is_some_and(|cutoff| fit.max_cooks[g] > cutoff)
        {
            out.status[g] = "outlier";
        } else {
            out.p[g] = chi_square_sf(statistic, df);
        }
    }
    adjust(&mut out, fit.base_mean, options);
    Ok(out)
}

/// Leave out genes with a low mean where that finds more, and adjust the
/// p-values of the others.
fn adjust(out: &mut TestResult, base_mean: &[f64], options: &TestOptions) {
    let n = out.p.len();
    if options.filter {
        out.filter_threshold = filter_threshold(base_mean, &out.p, options.alpha);
    }
    let kept: Vec<usize> = (0..n)
        .filter(|&g| out.p[g].is_finite() && base_mean[g] >= out.filter_threshold)
        .collect();
    for g in 0..n {
        if out.p[g].is_finite() && base_mean[g] < out.filter_threshold {
            out.status[g] = "low mean";
        }
    }
    let adjusted = benjamini_hochberg(&kept.iter().map(|&g| out.p[g]).collect::<Vec<_>>());
    for (g, value) in kept.into_iter().zip(adjusted) {
        out.adjusted[g] = value;
    }
}

/// The samples whose counts bear on a comparison: those with a weight in the
/// least-squares estimate of it. Empty when the contrast is a level and not
/// a difference, which is not nought for want of counts, and when the design
/// has fewer coefficients than groups of samples, as then every sample has a
/// say in every coefficient.
fn involved_samples(design: &Design, contrast: &[f64]) -> Vec<usize> {
    let p = design.coefficients;
    if design.groups().iter().max().map_or(0, |g| g + 1) != p {
        return Vec::new();
    }
    let ones = vec![1.0; design.samples];
    let Some(l) = cholesky(&cross_product(&design.x, &ones, p), p) else {
        return (0..design.samples).collect();
    };
    let mut solved = contrast.to_vec();
    cholesky_solve(&l, p, &mut solved);
    let weights: Vec<f64> = (0..design.samples)
        .map(|j| design.row(j).iter().zip(&solved).map(|(x, v)| x * v).sum())
        .collect();
    if weights.iter().sum::<f64>().abs() > 1e-9 {
        return Vec::new();
    }
    (0..design.samples)
        .filter(|&j| weights[j].abs() > 1e-9)
        .collect()
}

/// Benjamini-Hochberg adjusted p-values, in the order given.
pub fn benjamini_hochberg(p: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&a, &b| p[b].total_cmp(&p[a]));
    let n = p.len() as f64;
    let mut smallest: f64 = 1.0;
    let mut out = vec![0.0; p.len()];
    for (i, &g) in order.iter().enumerate() {
        smallest = smallest.min(p[g] * n / (n - i as f64));
        out[g] = smallest;
    }
    out
}

/// The mean count to filter at: over a grid of quantiles of the mean, a
/// smooth curve is put through the number of genes found at `alpha`, and the
/// lowest quantile that finds as many as the curve's peak, less one standard
/// deviation of the counts about the curve, is taken. With ten genes found or
/// fewer nothing is filtered.
fn filter_threshold(base_mean: &[f64], p: &[f64], alpha: f64) -> f64 {
    const STEPS: usize = 50;
    let mut sorted = base_mean.to_vec();
    sorted.sort_by(f64::total_cmp);
    let empty = sorted.iter().filter(|m| **m == 0.0).count() as f64 / sorted.len() as f64;
    let highest = if empty < 0.95 { 0.95 } else { 1.0 };
    let theta: Vec<f64> = (0..STEPS)
        .map(|i| empty + (highest - empty) * i as f64 / (STEPS - 1) as f64)
        .collect();
    let cutoffs: Vec<f64> = theta.iter().map(|t| quantile_sorted(&sorted, *t)).collect();
    // Sorted once; each step keeps the genes above its cutoff.
    let mut tested: Vec<(f64, f64)> = p
        .iter()
        .zip(base_mean)
        .filter(|(p, _)| p.is_finite())
        .map(|(p, m)| (*p, *m))
        .collect();
    tested.sort_by(|a, b| a.0.total_cmp(&b.0));
    let found: Vec<f64> = cutoffs
        .iter()
        .map(|cutoff| {
            let kept: Vec<f64> = tested
                .iter()
                .filter(|(_, m)| m >= cutoff)
                .map(|(p, _)| *p)
                .collect();
            let n = kept.len() as f64;
            (0..kept.len())
                .rev()
                .find(|&i| kept[i] * n / (i + 1) as f64 <= alpha)
                .map_or(0.0, |i| (i + 1) as f64)
        })
        .collect();
    if found.iter().copied().fold(0.0, f64::max) <= 10.0 {
        return cutoffs[0];
    }
    let curve = smooth(&theta, &found);
    let used: Vec<usize> = (0..STEPS).filter(|&i| found[i] > 0.0).collect();
    let spread = (used
        .iter()
        .map(|&i| (found[i] - curve[i]).powi(2))
        .sum::<f64>()
        / used.len() as f64)
        .sqrt();
    let enough = curve.iter().copied().fold(f64::NEG_INFINITY, f64::max) - spread;
    (0..STEPS)
        .find(|&i| found[i] > enough)
        .map_or(cutoffs[0], |i| cutoffs[i])
}

/// A local straight line through the nearest fifth of the points, with
/// tricube weights, and three times again with points far from it counting
/// less (Cleveland 1979), as R's `lowess(x, y, f = 1/5)` does. Weights next to
/// 1 and 0 are taken as 1 and 0, as there.
fn smooth(x: &[f64], y: &[f64]) -> Vec<f64> {
    let n = x.len();
    let near = (n / 5).max(3);
    let mut trust = vec![1.0; n];
    let mut curve = vec![0.0; n];
    for round in 0..4 {
        for i in 0..n {
            let mut distance: Vec<f64> = x.iter().map(|v| (v - x[i]).abs()).collect();
            let all = distance.clone();
            distance.sort_by(f64::total_cmp);
            let reach = distance[near - 1].max(f64::MIN_POSITIVE);
            let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for j in 0..n {
                if all[j] > 0.999 * reach {
                    continue;
                }
                let tricube = if all[j] > 0.001 * reach {
                    (1.0 - (all[j] / reach).powi(3)).powi(3)
                } else {
                    1.0
                };
                let w = tricube * trust[j];
                let d = x[j] - x[i];
                sw += w;
                sx += w * d;
                sy += w * y[j];
                sxx += w * d * d;
                sxy += w * d * y[j];
            }
            let determinant = sw * sxx - sx * sx;
            curve[i] = if sw <= 0.0 {
                y[i]
            } else if determinant > 1e-12 * sw * sxx {
                (sxx * sy - sx * sxy) / determinant
            } else {
                sy / sw
            };
        }
        if round < 3 {
            let residuals: Vec<f64> = y.iter().zip(&curve).map(|(y, c)| (y - c).abs()).collect();
            let scale = 6.0 * median(&residuals);
            if scale <= 0.0 {
                break;
            }
            for j in 0..n {
                let u = residuals[j] / scale;
                trust[j] = if u > 0.999 {
                    0.0
                } else if u > 0.001 {
                    (1.0 - u * u).powi(2)
                } else {
                    1.0
                };
            }
        }
    }
    curve
}

/// The prior a fold change is shrunk with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prior {
    /// Zhu, Ibrahim & Love 2018 (doi:10.1093/bioinformatics/bty895).
    Cauchy,
    /// Love, Huber & Anders 2014.
    Normal,
}

#[derive(Clone, Debug)]
pub struct Shrunk {
    /// The scale of the Cauchy prior or the standard deviation of the normal
    /// one, in log2 units.
    pub scale: f64,
    pub change: Vec<f64>,
    /// The standard deviation of the posterior, in log2 units.
    pub sd: Vec<f64>,
    /// The probability that the change has the other sign.
    pub false_sign: Vec<f64>,
    pub s_value: Vec<f64>,
}

/// The scale of the prior, by solving equation 3 of Zhu et al. 2018 for the
/// variance of the true changes given the estimates and their errors.
fn prior_scale(estimates: &[(f64, f64)]) -> f64 {
    let excess = |a: f64| {
        let (mut top, mut bottom) = (0.0, 0.0);
        for (b, e) in estimates {
            let weight = 1.0 / (2.0 * (a + e * e).powi(2));
            top += (b * b - e * e) * weight;
            bottom += weight;
        }
        top / bottom - a
    };
    let (mut low, mut high) = (1e-8, 1.0);
    if excess(low) <= 0.0 {
        return low.sqrt();
    }
    while excess(high) > 0.0 && high < 1e6 {
        high *= 2.0;
    }
    for _ in 0..200 {
        let middle = 0.5 * (low + high);
        if excess(middle) > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    (0.5 * (low + high)).sqrt()
}

/// Shrink one coefficient of every gene; the others keep a prior so wide that
/// it does nothing (a variance of 1000 in log2 units).
#[allow(clippy::too_many_arguments)]
pub fn shrink(
    fit: &Tested,
    size_factors: &[f64],
    dispersion: &[f64],
    coefficient: usize,
    prior: Prior,
    scale: Option<f64>,
    run: &Run,
) -> Result<Shrunk, String> {
    let (n, p) = (fit.counts.genes, fit.design.coefficients);
    let of = |g: usize| {
        (
            fit.beta[g * p + coefficient],
            fit.covariance[g * p * p + coefficient * (p + 1)].sqrt(),
        )
    };
    let usable: Vec<(f64, f64)> = (0..n)
        .map(of)
        .filter(|(b, e)| b.is_finite() && e.is_finite())
        .collect();
    if usable.is_empty() {
        return Err("no gene has an estimate to shrink".into());
    }
    let scale = scale.unwrap_or_else(|| match prior {
        Prior::Cauchy => prior_scale(&usable),
        Prior::Normal => {
            let mut sizes: Vec<f64> = usable
                .iter()
                .map(|(b, _)| b.abs())
                .filter(|b| *b < 10.0)
                .collect();
            sizes.sort_by(f64::total_cmp);
            quantile_sorted(&sizes, 0.95) / normal_quantile(0.975)
        }
    });
    if !(scale.is_finite() && scale > 0.0) {
        return Err("the estimates are all nought, so there is no scale to shrink to".into());
    }
    let natural = scale * LN2;
    let wide = 1.0 / (1000.0 * LN2 * LN2);
    let mut out = Shrunk {
        scale,
        change: vec![f64::NAN; n],
        sd: vec![f64::NAN; n],
        false_sign: vec![f64::NAN; n],
        s_value: vec![f64::NAN; n],
    };
    let found = run.each(n, |g| {
        let (estimate, _) = of(g);
        if !estimate.is_finite() || !dispersion[g].is_finite() {
            return None;
        }
        let start: Vec<f64> = fit.beta[g * p..(g + 1) * p]
            .iter()
            .map(|b| b * LN2)
            .collect();
        let posterior = Posterior {
            k: fit.counts.row(g),
            s: size_factors,
            design: fit.design,
            alpha: dispersion[g],
            coefficient,
            prior,
            scale: natural,
            wide,
        };
        // A heavy-tailed prior can leave two peaks, one near nought and one
        // near the estimate: climb from both and keep the higher.
        let mut from_nought = start.clone();
        from_nought[coefficient] = 0.0;
        let (a, b) = (posterior.climb(start), posterior.climb(from_nought));
        let best = if posterior.value(&a) >= posterior.value(&b) {
            a
        } else {
            b
        };
        Some((best[coefficient], posterior.sd(&best)))
    })?;
    for (g, found) in found.into_iter().enumerate() {
        let Some((change, sd)) = found else { continue };
        out.change[g] = change / LN2;
        out.sd[g] = sd / LN2;
        out.false_sign[g] = normal_sf(change.abs() / sd);
    }
    let mut order: Vec<usize> = (0..n).filter(|&g| out.false_sign[g].is_finite()).collect();
    order.sort_by(|&a, &b| out.false_sign[a].total_cmp(&out.false_sign[b]));
    let mut total = 0.0;
    let mut i = 0;
    while i < order.len() {
        // Genes with the same rate share the mean over all of them.
        let mut end = i;
        while end < order.len() && out.false_sign[order[end]] == out.false_sign[order[i]] {
            total += out.false_sign[order[end]];
            end += 1;
        }
        for &g in &order[i..end] {
            out.s_value[g] = total / end as f64;
        }
        i = end;
    }
    Ok(out)
}

/// The posterior of one gene's coefficients, on the natural log scale.
struct Posterior<'a> {
    k: &'a [f64],
    s: &'a [f64],
    design: &'a Design,
    alpha: f64,
    coefficient: usize,
    prior: Prior,
    scale: f64,
    wide: f64,
}

impl Posterior<'_> {
    fn means(&self, beta: &[f64]) -> Vec<f64> {
        (0..self.k.len())
            .map(|j| {
                let eta: f64 = self
                    .design
                    .row(j)
                    .iter()
                    .zip(beta)
                    .map(|(x, b)| x * b)
                    .sum();
                self.s[j] * eta.exp()
            })
            .collect()
    }

    fn value(&self, beta: &[f64]) -> f64 {
        let mut value = log_likelihood(self.k, &self.means(beta), self.alpha);
        for (r, b) in beta.iter().enumerate() {
            value -= if r != self.coefficient {
                0.5 * self.wide * b * b
            } else {
                match self.prior {
                    Prior::Cauchy => (b / self.scale).powi(2).ln_1p(),
                    Prior::Normal => 0.5 * (b / self.scale).powi(2),
                }
            };
        }
        value
    }

    /// The first and second derivative of the prior's share of `value`,
    /// negated, and a second derivative that is never negative.
    fn penalty(&self, r: usize, b: f64) -> (f64, f64, f64) {
        if r != self.coefficient {
            return (self.wide * b, self.wide, self.wide);
        }
        let s2 = self.scale * self.scale;
        match self.prior {
            Prior::Normal => (b / s2, 1.0 / s2, 1.0 / s2),
            Prior::Cauchy => {
                let d = s2 + b * b;
                (2.0 * b / d, 2.0 * (s2 - b * b) / (d * d), 2.0 / d)
            }
        }
    }

    /// The gradient of `value` and minus its second derivatives.
    fn slopes(&self, beta: &[f64], safe: bool) -> (Vec<f64>, Vec<f64>) {
        let p = beta.len();
        let mu = self.means(beta);
        let a = self.alpha;
        // Observed information: mu (1 + alpha k) / (1 + alpha mu)^2.
        let w: Vec<f64> = mu
            .iter()
            .zip(self.k)
            .map(|(mu, k)| mu * (1.0 + a * k) / (1.0 + a * mu).powi(2))
            .collect();
        let mut information = cross_product(&self.design.x, &w, p);
        let mut gradient = vec![0.0; p];
        for j in 0..mu.len() {
            let residual = (self.k[j] - mu[j]) / (1.0 + a * mu[j]);
            for (r, x) in self.design.row(j).iter().enumerate() {
                gradient[r] += x * residual;
            }
        }
        for r in 0..p {
            let (first, second, bound) = self.penalty(r, beta[r]);
            gradient[r] -= first;
            information[r * p + r] += if safe { bound } else { second };
        }
        (gradient, information)
    }

    /// Climb to a peak by Newton steps, each halved until it goes up.
    fn climb(&self, mut beta: Vec<f64>) -> Vec<f64> {
        let p = beta.len();
        let mut current = self.value(&beta);
        for _ in 0..300 {
            let (gradient, information) = self.slopes(&beta, false);
            let l = match cholesky(&information, p) {
                Some(l) => l,
                None => match cholesky(&self.slopes(&beta, true).1, p) {
                    Some(l) => l,
                    None => break,
                },
            };
            let mut step = gradient;
            cholesky_solve(&l, p, &mut step);
            if step.iter().all(|d| d.abs() < 1e-11) {
                break;
            }
            // Close to the peak a step gains less than the rounding of the
            // value, so the value cannot tell whether it went up; there the
            // full step is taken, and the climb ends where the slope is 0,
            // the same on every machine, not wherever the rounding stops it.
            if step.iter().all(|d| d.abs() < 1e-6) {
                let next: Vec<f64> = beta.iter().zip(&step).map(|(b, d)| b + d).collect();
                let value = self.value(&next);
                if value.is_finite() && value >= current - 1e-9 * current.abs().max(1.0) {
                    (beta, current) = (next, value.max(current));
                    continue;
                }
            }
            let mut size = 1.0;
            let mut moved = false;
            while size > 1e-12 {
                let next: Vec<f64> = beta.iter().zip(&step).map(|(b, d)| b + size * d).collect();
                let value = self.value(&next);
                if value >= current && value.is_finite() {
                    moved = value > current;
                    (beta, current) = (next, value);
                    break;
                }
                size *= 0.5;
            }
            if !moved {
                break;
            }
        }
        beta
    }

    /// The standard deviation of the coefficient by Laplace's approximation.
    fn sd(&self, beta: &[f64]) -> f64 {
        let p = beta.len();
        let (_, information) = self.slopes(beta, false);
        match cholesky(&information, p) {
            Some(l) => cholesky_inverse(&l, p)[self.coefficient * (p + 1)].sqrt(),
            None => f64::NAN,
        }
    }
}

/// Counts on a log2 scale on which the variance does not depend on the mean
/// when the dispersion follows the trend: the integral of one over the
/// standard deviation, put on the log2 scale for large counts.
pub fn variance_stabilised(counts: &Counts, size_factors: &[f64], trend: Trend) -> Vec<f64> {
    let (a0, a1) = match trend {
        Trend::Parametric { asymptotic, extra } => (asymptotic, extra),
        Trend::Mean { dispersion } => (dispersion, 0.0),
    };
    let mut out = Vec::with_capacity(counts.values.len());
    for g in 0..counts.genes {
        for (k, s) in counts.row(g).iter().zip(size_factors) {
            let q = k / s;
            let b = 1.0 + a1;
            out.push(
                ((b + 2.0 * a0 * q + 2.0 * (a0 * q * (b + a0 * q)).sqrt()) / (4.0 * a0)).log2(),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanning_rows_are_deseq2s_choice_for_its_vst() {
        // Rows with means 100 down to 1, in no order; those of 5 and less are
        // left out, and of the 95 others R's round(seq(1, 95, length.out = 10))
        // picks the 1st, 11th, 22nd, ..., in order of mean: means 6, 16, 27, ...
        let means: Vec<f64> = (1..=100).map(|k| ((k * 37) % 100 + 1) as f64).collect();
        let counts = Counts {
            genes: 100,
            samples: 2,
            values: means.iter().flat_map(|&m| [m, m]).collect(),
        };
        let rows = spanning_rows(&counts, &[1.0, 1.0], 10).unwrap();
        let picked: Vec<f64> = rows.iter().map(|&g| means[g]).collect();
        assert_eq!(picked, [6., 16., 27., 37., 48., 58., 69., 79., 90., 100.]);
        assert!(
            spanning_rows(&counts, &[1.0, 1.0], 96).is_err(),
            "only 95 rows are above 5"
        );
        assert_eq!(counts.rows(&rows[..2]).values, [6., 6., 16., 16.]);
    }

    /// Counts that vary more than Poisson counts do, with an outlier here
    /// and there, from a fixed recipe.
    fn some_counts(genes: usize, samples: usize) -> Counts {
        let mut state = 7u64;
        let values = (0..genes * samples)
            .map(|i| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let u = (state >> 40) as f64 / (1u64 << 24) as f64;
                let level = 5.0 + (i / samples % 97) as f64 * 6.0;
                let outlier = if (state >> 8) % 400 == 0 { 60.0 } else { 1.0 };
                (level * (0.4 + 1.2 * u) * outlier).round()
            })
            .collect();
        Counts {
            genes,
            samples,
            values,
        }
    }

    /// Well expressed genes hardly vary and rare ones vary more than the
    /// curve says, as in study GSE50499: the first step from the start goes
    /// below 0, and the curve is still there to be found.
    #[test]
    fn the_trend_is_found_when_a_step_overshoots() {
        let means: Vec<f64> = (0..500)
            .map(|i| 0.3 * 10f64.powf(5.5 * i as f64 / 499.0))
            .collect();
        let dispersions: Vec<f64> = means
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let rare = if *m < 3.0 { 2.0 } else { 1.0 };
                (0.0016 + 1.47 / m) * rare * [0.6, 1.0, 1.4][i % 3]
            })
            .collect();
        match parametric_trend(&means, &dispersions) {
            Some(Trend::Parametric { asymptotic, extra }) => {
                assert!((asymptotic - 1.49116e-3).abs() < 1e-7, "{asymptotic}");
                assert!((extra - 1.944710).abs() < 1e-5, "{extra}");
            }
            other => panic!("no curve: {other:?}"),
        }
    }

    /// The peaks by mpmath with 40 digits. Every computer and compiler must
    /// find them to nearly all digits, or the SDKs give different results.
    #[test]
    fn the_dispersion_is_the_peak_to_the_last_digits() {
        let x = [[1.0, 1.0, 0.0]; 2]
            .iter()
            .chain(&[[1.0, 0.0, 1.0]; 3])
            .chain(&[[1.0, 0.0, 0.0]; 3])
            .flatten()
            .copied()
            .collect();
        let design = Design {
            samples: 8,
            coefficients: 3,
            x,
        };
        let genes = [
            (
                [
                    1596.0, 1044.0, 71279.0, 65140.0, 31998.0, 1733.0, 1476.0, 1366.0,
                ],
                -2.3913427781347091,
                0.9064443332947565,
            ),
            (
                [16.0, 9.0, 1.0, 0.0, 0.0, 6.0, 7.0, 3.0],
                -3.1737991844062296,
                0.023453898791325772,
            ),
            (
                [
                    4309.0, 2674.0, 3301.0, 2799.0, 2215.0, 2702.0, 2322.0, 1677.0,
                ],
                -2.8122673809237116,
                0.88406878765407978,
            ),
        ];
        for (k, peak, slope_before) in genes {
            let mean = |a: usize, b: usize| k[a..b].iter().sum::<f64>() / (b - a) as f64;
            let (kd, oe, control) = (mean(0, 2), mean(2, 5), mean(5, 8));
            let mu: Vec<f64> = [kd, kd, oe, oe, oe, control, control, control]
                .iter()
                .map(|mu: &f64| mu.max(MIN_MEAN))
                .collect();
            let problem = DispersionProblem {
                k: &k,
                mu: &mu,
                design: &design,
            };
            for start in [0.001, 0.05, 0.5] {
                let found = problem.climb(start, 10.0);
                assert!((found - peak).abs() < 1e-11, "{start}: {found} {peak}");
            }
            let found = problem.maximum(10.0, None);
            assert!((found - peak).abs() < 1e-11, "{found} {peak}");
            let slope = problem.slope(peak - 0.3);
            assert!((slope - slope_before).abs() < 1e-11, "{slope}");
        }
    }

    /// DESeq2 1.50 on GSE96870 (~ sex + time, not one mean per group):
    /// Xkr4's search gains less than a millionth, so its estimate stays at
    /// the start, 2% from the peak; Asl's moves to the peak.
    #[test]
    fn a_search_that_gains_almost_nothing_keeps_its_start() {
        let s = [
            0.90943423278295288,
            0.85661293213471712,
            1.04231553255237253,
            1.10654003480375818,
            1.11850773992812891,
            1.01604922404809250,
            0.97923049726772304,
            0.91496248071754505,
            0.93106535521518397,
            1.21708476146004552,
            1.08336207285465380,
            0.92911293542014739,
            0.93508090347795636,
            1.15448814920235687,
            1.00028994216285860,
            1.13436937621577805,
            0.87557575895040862,
            1.04345219708651360,
            1.13368301343297762,
            0.88496926427091327,
            0.93412555204917758,
            1.00793737315610210,
        ];
        let groups = [
            0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5,
        ];
        let x = groups
            .iter()
            .flat_map(|g| {
                // sexMale, timeDay4, timeDay8 for Female/Male at Day0, 4, 8.
                let (male, day) = (g % 2, g / 2);
                [
                    1.0,
                    male as f64,
                    (day == 1) as u8 as f64,
                    (day == 2) as u8 as f64,
                ]
            })
            .collect();
        let design = Design {
            samples: 22,
            coefficients: 4,
            x,
        };
        let xkr4 = [
            2410., 2159., 2275., 1910., 2235., 1881., 1771., 1980., 1779., 1890., 2315., 1977.,
            1528., 2584., 1645., 1891., 1757., 1837., 1723., 1945., 1644., 1585.,
        ];
        let asl = [
            361., 400., 494., 541., 535., 481., 473., 586., 586., 803., 748., 626., 597., 666.,
            576., 1170., 836., 937., 1192., 988., 938., 1035.,
        ];
        let counts = Counts {
            genes: 2,
            samples: 22,
            values: xkr4.iter().chain(&asl).copied().collect(),
        };
        let run = Run {
            threads: 1,
            stop: &|| false,
        };
        let (found, _) = gene_dispersions(&counts, &s, &design, &[0, 1], None, &run).unwrap();
        for (found, r, close) in [
            (found[0], 0.023054345028920332, 1e-9),
            (found[1], 0.0033360157096566294, 1e-3),
        ] {
            assert!((found / r - 1.0).abs() < close, "{found} {r}");
        }
    }

    /// R 4.5.2: lowess(x, y, f = 1/5)$y, with one point far off.
    #[test]
    fn smooth_is_the_lowess_of_r() {
        let x: Vec<f64> = (0..50).map(|i| i as f64 / 49.0).collect();
        let y: Vec<f64> = (0..50)
            .map(|i| {
                let t = i as f64;
                let off = if i == 17 { 40.0 } else { 0.0 };
                100.0 + 3.0 * t - 0.09 * t * t + (t * t * 0.7) % 5.0 + off
            })
            .collect();
        let curve = smooth(&x, &y);
        for (i, want) in [
            (0, 101.026130139038),
            (1, 103.796206707649),
            (9, 121.771504631973),
            (16, 127.203467504526),
            (17, 127.079047108530),
            (18, 126.903010067254),
            (30, 110.923963967640),
            (48, 38.057481925101),
            (49, 32.572304857839),
        ] {
            assert!((curve[i] - want).abs() < 1e-8, "{i}: {} {want}", curve[i]);
        }
    }

    /// The gain of the likelihood ratio test is the difference of the two
    /// likelihoods, and nought where the means are the same, also for counts
    /// so large that the likelihoods themselves have lost those digits.
    #[test]
    fn the_likelihood_gain_is_the_difference_without_its_loss() {
        let k = [3.0, 0.0, 12.0, 7.0];
        let (more, less) = ([2.5, 0.4, 11.0, 8.0], [4.0, 1.0, 9.0, 7.5]);
        let gain = likelihood_gain(&k, &more, &less, 0.2);
        let difference = log_likelihood(&k, &more, 0.2) - log_likelihood(&k, &less, 0.2);
        assert!((gain - difference).abs() < 1e-12, "{gain} {difference}");
        let big = [2.0e6, 3.1e6, 2.9e6];
        assert_eq!(likelihood_gain(&big, &big, &big, 0.01), 0.0);
        let near: Vec<f64> = big.iter().map(|m| m * (1.0 + 1e-9)).collect();
        // The exact gain, to first order: the sum of k e - (k + r) a m e / (1 + a m).
        let want: f64 = big
            .iter()
            .map(|&m| m * 1e-9 - (m + 100.0) * 0.01 * m * 1e-9 / (1.0 + 0.01 * m))
            .sum();
        let gain = likelihood_gain(&big, &near, &big, 0.01);
        assert!(
            (gain - want).abs() < 1e-9 * want.abs() + 1e-12,
            "{gain} {want}"
        );
    }

    /// Another machine's exp and log may differ in the last bit. The shrunken
    /// changes must not move with it: a dispersion one bit off moves them by
    /// next to nothing, not by the 1e-7 a climb stopped by rounding gave.
    #[test]
    fn shrinking_does_not_hang_on_the_last_bit() {
        let counts = some_counts(200, 8);
        let x = (0..8).flat_map(|j| [1.0, (j % 2) as f64]).collect();
        let design = Design {
            samples: 8,
            coefficients: 2,
            x,
        };
        let run = Run {
            threads: 1,
            stop: &|| false,
        };
        let fit = fit(&counts, &design, &Options::default(), &run).unwrap();
        let tested = Tested {
            counts: &fit.counts,
            design: &design,
            base_mean: &fit.base_mean,
            beta: &fit.beta,
            covariance: &fit.covariance,
            max_cooks: &fit.max_cooks,
        };
        let s = &fit.size_factors;
        let scale = Some(0.3);
        let one = shrink(&tested, s, &fit.dispersion, 1, Prior::Cauchy, scale, &run).unwrap();
        let nudged: Vec<f64> = fit
            .dispersion
            .iter()
            .map(|d| f64::from_bits(d.to_bits() + 1))
            .collect();
        let two = shrink(&tested, s, &nudged, 1, Prior::Cauchy, scale, &run).unwrap();
        let worst = one
            .change
            .iter()
            .zip(&two.change)
            .filter(|(a, b)| a.is_finite() && b.is_finite())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(worst < 1e-10, "{worst}");
    }

    #[test]
    fn the_number_of_threads_changes_nothing() {
        let counts = some_counts(200, 32);
        let x = (0..32)
            .flat_map(|j| [1.0, (j % 2) as f64, (j / 16) as f64])
            .collect();
        let design = Design {
            samples: 32,
            coefficients: 3,
            x,
        };
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        let answer = |threads: usize| {
            let run = Run {
                threads,
                stop: &|| false,
            };
            let fit = fit(&counts, &design, &Options::default(), &run).unwrap();
            assert!(fit.replaced.iter().any(|n| *n > 0));
            let tested = Tested {
                counts: &fit.counts,
                design: &design,
                base_mean: &fit.base_mean,
                beta: &fit.beta,
                covariance: &fit.covariance,
                max_cooks: &fit.max_cooks,
            };
            let s = &fit.size_factors;
            let shrunk = shrink(&tested, s, &fit.dispersion, 2, Prior::Cauchy, None, &run).unwrap();
            [
                bits(&fit.gene_dispersion),
                bits(&fit.dispersion),
                bits(&fit.beta),
                bits(&fit.covariance),
                bits(&fit.cooks),
                bits(&fit.max_cooks),
                bits(&shrunk.change),
                bits(&shrunk.sd),
                bits(&shrunk.s_value),
            ]
        };
        let one = answer(1);
        for threads in [2, 5, 16] {
            assert!(answer(threads) == one, "{threads} threads");
        }
        let stopped = Run {
            threads: 3,
            stop: &|| true,
        };
        assert_eq!(
            fit(&counts, &design, &Options::default(), &stopped).unwrap_err(),
            crate::parallel::STOPPED
        );
    }
}
