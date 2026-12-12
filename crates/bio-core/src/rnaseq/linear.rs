//! Linear models gene by gene with moderated tests, and TMM scaling factors.
//!
//! The moderation is that of Smyth 2004 (doi:10.2202/1544-6115.1027): the
//! genes' residual variances follow a scaled inverse chi-squared prior whose
//! two parameters are estimated from all of them. TMM is from Robinson &
//! Oshlack 2010 (doi:10.1186/gb-2010-11-3-r25).

use super::nb::{Counts, Design};
use super::special::*;
use crate::stats_ops::{f_distribution_sf, students_t_sf};

#[derive(Clone, Debug)]
pub struct LinearFit {
    /// Genes by coefficients, row by row.
    pub beta: Vec<f64>,
    /// Residual standard deviation of each gene.
    pub sigma: Vec<f64>,
    /// (XᵗX)⁻¹, the same for every gene.
    pub unscaled: Vec<f64>,
    pub mean: Vec<f64>,
    pub residual_df: f64,
    /// The prior: its degrees of freedom (infinite when the variances differ
    /// no more than chance allows) and its variance.
    pub prior_df: f64,
    pub prior_variance: f64,
    /// Each gene's variance after moderation.
    pub posterior_variance: Vec<f64>,
}

/// Least squares for every row of `values`, with the moderated variances.
pub fn fit(values: &Counts, design: &Design) -> Result<LinearFit, String> {
    let (n, m, p) = (values.genes, values.samples, design.coefficients);
    if m <= p {
        return Err(format!(
            "{m} samples and {p} coefficients leave nothing to estimate the variance from"
        ));
    }
    let ones = vec![1.0; m];
    let l = cholesky(&cross_product(&design.x, &ones, p), p)
        .ok_or("the columns of the design are not independent")?;
    let unscaled = cholesky_inverse(&l, p);
    let mut beta = Vec::with_capacity(n * p);
    let mut sigma = Vec::with_capacity(n);
    let mut mean = Vec::with_capacity(n);
    let df = (m - p) as f64;
    for g in 0..n {
        let y = values.row(g);
        // Centred first: a large mean would cost digits of the residuals.
        let centre = y.iter().sum::<f64>() / m as f64;
        let solve = |y: &[f64]| {
            let mut b = vec![0.0; p];
            for (j, v) in y.iter().enumerate() {
                for (r, x) in design.row(j).iter().enumerate() {
                    b[r] += x * v;
                }
            }
            cholesky_solve(&l, p, &mut b);
            b
        };
        let mut b = solve(y);
        let left = |b: &[f64]| -> Vec<f64> {
            (0..m)
                .map(|j| y[j] - design.row(j).iter().zip(b).map(|(x, b)| x * b).sum::<f64>())
                .collect()
        };
        // One more solve on what is left over takes away the rounding.
        for (b, d) in b.iter_mut().zip(solve(&left(&solve(y)))) {
            *b += d;
        }
        let rss: f64 = left(&b).iter().map(|r| r * r).sum();
        beta.extend(b);
        sigma.push((rss / df).sqrt());
        mean.push(centre);
    }
    let variances: Vec<f64> = sigma.iter().map(|s| s * s).collect();
    let (prior_df, prior_variance) = variance_prior(&variances, df)?;
    let posterior_variance = variances
        .iter()
        .map(|v| {
            if prior_df.is_infinite() {
                prior_variance
            } else {
                (prior_df * prior_variance + df * v) / (prior_df + df)
            }
        })
        .collect();
    Ok(LinearFit {
        beta,
        sigma,
        unscaled,
        mean,
        residual_df: df,
        prior_df,
        prior_variance,
        posterior_variance,
    })
}

/// The prior of the variances, from the mean and variance of their
/// logarithms (Smyth 2004, section 6.2).
fn variance_prior(variances: &[f64], df: f64) -> Result<(f64, f64), String> {
    let typical = median(variances);
    if !(typical > 0.0) {
        return Err("half of the genes or more do not vary at all; leave out genes that are the same in every sample".into());
    }
    let e: Vec<f64> = variances
        .iter()
        .filter(|v| v.is_finite())
        // A gene that does not vary would have a logarithm of minus infinity.
        .map(|v| v.max(1e-5 * typical).ln() - digamma(df / 2.0) + (df / 2.0).ln())
        .collect();
    if e.len() < 2 {
        return Ok((0.0, typical));
    }
    let centre = e.iter().sum::<f64>() / e.len() as f64;
    let spread = e.iter().map(|v| (v - centre).powi(2)).sum::<f64>() / (e.len() - 1) as f64
        - trigamma(df / 2.0);
    if spread > 0.0 {
        let d0 = 2.0 * trigamma_inverse(spread);
        Ok((d0, (centre + digamma(d0 / 2.0) - (d0 / 2.0).ln()).exp()))
    } else {
        Ok((f64::INFINITY, centre.exp()))
    }
}

#[derive(Clone, Debug)]
pub struct Moderated {
    pub change: Vec<f64>,
    pub se: Vec<f64>,
    pub t: Vec<f64>,
    pub p: Vec<f64>,
    pub df: f64,
}

/// The degrees of freedom of the moderated tests: the prior's and the
/// gene's, never more than all genes have together.
pub fn total_df(fit: &LinearFit) -> f64 {
    (fit.prior_df + fit.residual_df).min(fit.sigma.len() as f64 * fit.residual_df)
}

/// Moderated t tests of one contrast.
pub fn t_test(fit: &LinearFit, contrast: &[f64]) -> Moderated {
    let p = contrast.len();
    let mut scale = 0.0;
    for i in 0..p {
        for j in 0..p {
            scale += contrast[i] * contrast[j] * fit.unscaled[i * p + j];
        }
    }
    let df = total_df(fit);
    let mut out = Moderated {
        change: Vec::new(),
        se: Vec::new(),
        t: Vec::new(),
        p: Vec::new(),
        df,
    };
    for g in 0..fit.sigma.len() {
        let change: f64 = fit.beta[g * p..(g + 1) * p]
            .iter()
            .zip(contrast)
            .map(|(b, c)| b * c)
            .sum();
        let se = (scale * fit.posterior_variance[g]).sqrt();
        let t = change / se;
        out.change.push(change);
        out.se.push(se);
        out.t.push(t);
        out.p.push(2.0 * students_t_sf(t.abs(), df));
    }
    out
}

/// Moderated F tests that all `contrasts` are nought: the statistic, its
/// p-value and the first degrees of freedom.
pub fn f_test(
    fit: &LinearFit,
    contrasts: &[Vec<f64>],
) -> Result<(Vec<f64>, Vec<f64>, f64), String> {
    let p = contrasts[0].len();
    let q = contrasts.len();
    let mut covariance = vec![0.0; q * q];
    for (a, ca) in contrasts.iter().enumerate() {
        for (b, cb) in contrasts.iter().enumerate() {
            for i in 0..p {
                for j in 0..p {
                    covariance[a * q + b] += ca[i] * cb[j] * fit.unscaled[i * p + j];
                }
            }
        }
    }
    let l = cholesky(&covariance, q)
        .filter(|l| (0..q).all(|i| l[i * q + i] > 1e-7 * covariance[i * q + i].sqrt()))
        .ok_or("the contrasts are not independent: one follows from the others")?;
    let df = total_df(fit);
    let (mut statistics, mut values) = (Vec::new(), Vec::new());
    for g in 0..fit.sigma.len() {
        let b: Vec<f64> = contrasts
            .iter()
            .map(|c| {
                fit.beta[g * p..(g + 1) * p]
                    .iter()
                    .zip(c)
                    .map(|(b, c)| b * c)
                    .sum()
            })
            .collect();
        let mut solved = b.clone();
        cholesky_solve(&l, q, &mut solved);
        let f = b.iter().zip(&solved).map(|(a, b)| a * b).sum::<f64>()
            / q as f64
            / fit.posterior_variance[g];
        statistics.push(f);
        values.push(f_distribution_sf(f, q as f64, df));
    }
    Ok((statistics, values, q as f64))
}

/// The weighted trimmed mean of M values of sample `k` against the reference.
pub fn tmm_pair(
    y: &[f64],
    reference: &[f64],
    total: f64,
    reference_total: f64,
    trim_m: f64,
    trim_a: f64,
) -> f64 {
    // M, A and the variance of M, for genes counted in both.
    let genes: Vec<(f64, f64, f64)> = y
        .iter()
        .zip(reference)
        .filter(|(y, r)| **y > 0.0 && **r > 0.0)
        .map(|(y, r)| {
            let (a, b) = (y / total, r / reference_total);
            let variance =
                (total - y) / (total * y) + (reference_total - r) / (reference_total * r);
            // As the paper writes them, so that equal ratios stay equal.
            ((a / b).log2(), 0.5 * (a * b).log2(), variance)
        })
        .collect();
    if genes.iter().all(|(m, _, _)| m.abs() < 1e-6) {
        return 1.0;
    }
    let n = genes.len();
    let kept = |trim: f64, value: &dyn Fn(usize) -> f64| -> Vec<bool> {
        // Equal values are kept or trimmed together, by their mean rank.
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| value(a).total_cmp(&value(b)));
        let cut = (n as f64 * trim).floor();
        let mut keep = vec![false; n];
        let mut i = 0;
        while i < n {
            let mut end = i;
            while end < n && value(order[end]) == value(order[i]) {
                end += 1;
            }
            let rank = (i + 1 + end) as f64 / 2.0;
            for &g in &order[i..end] {
                keep[g] = rank >= cut + 1.0 && rank <= n as f64 - cut;
            }
            i = end;
        }
        keep
    };
    let (by_m, by_a) = (kept(trim_m, &|g| genes[g].0), kept(trim_a, &|g| genes[g].1));
    let (mut top, mut bottom) = (0.0, 0.0);
    for g in 0..n {
        if by_m[g] && by_a[g] {
            top += genes[g].0 / genes[g].2;
            bottom += 1.0 / genes[g].2;
        }
    }
    if bottom > 0.0 {
        (top / bottom).exp2()
    } else {
        1.0
    }
}

/// TMM factors, which multiply to one, the library sizes and the sample used
/// as reference: unless given, the one whose upper quartile of proportions is
/// nearest the mean of all.
pub fn tmm(
    counts: &Counts,
    reference: Option<usize>,
    trim_m: f64,
    trim_a: f64,
) -> Result<(Vec<f64>, Vec<f64>, usize), String> {
    let m = counts.samples;
    let column = |j: usize| -> Vec<f64> { (0..counts.genes).map(|g| counts.row(g)[j]).collect() };
    let totals: Vec<f64> = (0..m).map(|j| column(j).iter().sum()).collect();
    if let Some(j) = totals.iter().position(|t| *t <= 0.0) {
        return Err(format!("sample {} has no counts", j + 1));
    }
    let reference = reference.unwrap_or_else(|| {
        let used: Vec<usize> = (0..counts.genes)
            .filter(|&g| counts.row(g).iter().any(|k| *k > 0.0))
            .collect();
        let quartiles: Vec<f64> = (0..m)
            .map(|j| {
                let mut values: Vec<f64> =
                    used.iter().map(|&g| counts.row(g)[j] / totals[j]).collect();
                values.sort_by(f64::total_cmp);
                quantile_sorted(&values, 0.75)
            })
            .collect();
        let centre = quartiles.iter().sum::<f64>() / m as f64;
        (0..m)
            .min_by(|&a, &b| {
                (quartiles[a] - centre)
                    .abs()
                    .total_cmp(&(quartiles[b] - centre).abs())
            })
            .unwrap_or(0)
    });
    let standard = column(reference);
    let mut factors: Vec<f64> = (0..m)
        .map(|j| {
            tmm_pair(
                &column(j),
                &standard,
                totals[j],
                totals[reference],
                trim_m,
                trim_a,
            )
        })
        .collect();
    let centre = (factors.iter().map(|f| f.ln()).sum::<f64>() / m as f64).exp();
    for f in &mut factors {
        *f /= centre;
    }
    Ok((factors, totals, reference))
}
