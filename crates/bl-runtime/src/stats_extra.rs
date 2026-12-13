//! Distributions, robust summaries, tests and multivariate measures that a
//! general statistics text covers and `stats.rs` does not.
//!
//! Parameters follow R: `pgamma(x, shape, rate)`, `pbeta(x, a, b)`,
//! `plnorm(x, meanlog, sdlog)`, `pweibull(x, shape, scale)`,
//! `pnbinom(k, size, prob)`, `phyper(x, m, n, k)`. Every function is checked
//! against R in `tests/stats_gaps_tests.rs`.

use bl_core::bio_core::number_order::NumberOrder;
use bl_core::bio_core::stats_ops as core;
use bl_core::error::{BioLangError, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

const BUILTINS: &[(&str, usize, usize)] = &[
    ("dt", 2, 2),
    ("dchisq", 2, 2),
    ("pchisq", 2, 2),
    ("qchisq", 2, 2),
    ("df", 3, 3),
    ("pf", 3, 3),
    ("qf", 3, 3),
    ("dgamma", 2, 3),
    ("pgamma", 2, 3),
    ("qgamma", 2, 3),
    ("dbeta", 3, 3),
    ("pbeta", 3, 3),
    ("qbeta", 3, 3),
    ("dlnorm", 1, 3),
    ("plnorm", 1, 3),
    ("qlnorm", 1, 3),
    ("dweibull", 2, 3),
    ("pweibull", 2, 3),
    ("qweibull", 2, 3),
    ("qexp", 1, 2),
    ("qunif", 1, 3),
    ("dgeom", 2, 2),
    ("pgeom", 2, 2),
    ("dnbinom", 3, 3),
    ("pnbinom", 3, 3),
    ("dhyper", 4, 4),
    ("phyper", 4, 4),
    ("qbinom", 3, 3),
    ("qpois", 2, 2),
    ("mad", 1, 2),
    ("iqr", 1, 1),
    ("trimmed_mean", 2, 2),
    ("winsorize", 2, 2),
    ("geometric_mean", 1, 1),
    ("harmonic_mean", 1, 1),
    ("cv", 1, 1),
    ("mcnemar_test", 1, 2),
    ("bartlett_test", 1, 1),
    ("levene_test", 1, 2),
    ("friedman_test", 1, 1),
    ("shapiro_wilk", 1, 1),
    ("confusion_matrix", 2, 2),
    ("mahalanobis", 1, 3),
    ("hotelling_t2", 2, 2),
    ("cmdscale", 1, 2),
    ("skewness", 1, 2),
    ("kurtosis", 1, 2),
    ("aic", 2, 2),
    ("bic", 3, 3),
    ("kfold", 2, 2),
    ("runif", 1, 3),
    ("rexp", 1, 2),
    ("rgamma", 2, 3),
    ("rbeta", 3, 3),
    ("rchisq", 2, 2),
    ("rlnorm", 1, 3),
    ("rweibull", 2, 3),
    ("fit_distribution", 2, 2),
    ("lda", 2, 3),
    ("lda_predict", 2, 2),
];

pub fn stats_extra_builtin_list() -> Vec<(&'static str, Arity)> {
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

pub fn is_stats_extra_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|&(n, _, _)| n == name)
}

pub fn call_stats_extra_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    let a = &args;
    let f = |v: f64| Ok(Value::Float(v));
    match name {
        "dt" => {
            let (x, v) = (num(a, 0, name)?, positive(a, 1, name, "df")?);
            f((ln_gamma((v + 1.0) / 2.0)
                - ln_gamma(v / 2.0)
                - 0.5 * (v * std::f64::consts::PI).ln()
                - (v + 1.0) / 2.0 * (x * x / v).ln_1p())
            .exp())
        }
        "dchisq" => f(gamma_pdf(
            num(a, 0, name)?,
            positive(a, 1, name, "df")? / 2.0,
            0.5,
        )),
        "pchisq" => f(gamma_cdf(
            num(a, 0, name)?,
            positive(a, 1, name, "df")? / 2.0,
            0.5,
        )),
        "qchisq" => {
            let (p, shape) = (probability(a, 0, name)?, positive(a, 1, name, "df")? / 2.0);
            f(quantile_positive(p, |x| gamma_cdf(x, shape, 0.5)))
        }
        "df" | "pf" | "qf" => {
            let (d1, d2) = (positive(a, 1, name, "df1")?, positive(a, 2, name, "df2")?);
            match name {
                "df" => f(f_pdf(num(a, 0, name)?, d1, d2)),
                "pf" => f(f_cdf(num(a, 0, name)?, d1, d2)),
                _ => {
                    let p = probability(a, 0, name)?;
                    f(quantile_positive(p, |x| f_cdf(x, d1, d2)))
                }
            }
        }
        "dgamma" | "pgamma" | "qgamma" => {
            let shape = positive(a, 1, name, "shape")?;
            let rate = if a.len() > 2 {
                positive(a, 2, name, "rate")?
            } else {
                1.0
            };
            match name {
                "dgamma" => f(gamma_pdf(num(a, 0, name)?, shape, rate)),
                "pgamma" => f(gamma_cdf(num(a, 0, name)?, shape, rate)),
                _ => {
                    let p = probability(a, 0, name)?;
                    f(quantile_positive(p, |x| gamma_cdf(x, shape, rate)))
                }
            }
        }
        "dbeta" | "pbeta" | "qbeta" => {
            let (s1, s2) = (
                positive(a, 1, name, "shape1")?,
                positive(a, 2, name, "shape2")?,
            );
            match name {
                "dbeta" => f(beta_pdf(num(a, 0, name)?, s1, s2)),
                "pbeta" => f(beta_cdf(num(a, 0, name)?, s1, s2)),
                _ => {
                    let p = probability(a, 0, name)?;
                    f(bisect(p, 0.0, 1.0, |x| beta_cdf(x, s1, s2)))
                }
            }
        }
        "dlnorm" | "plnorm" | "qlnorm" => {
            let mu = if a.len() > 1 { num(a, 1, name)? } else { 0.0 };
            let sd = if a.len() > 2 {
                positive(a, 2, name, "sdlog")?
            } else {
                1.0
            };
            match name {
                "dlnorm" => {
                    let x = num(a, 0, name)?;
                    f(if x <= 0.0 {
                        0.0
                    } else {
                        core::normal_pdf((x.ln() - mu) / sd) / (x * sd)
                    })
                }
                "plnorm" => {
                    let x = num(a, 0, name)?;
                    f(if x <= 0.0 {
                        0.0
                    } else {
                        core::normal_cdf((x.ln() - mu) / sd)
                    })
                }
                _ => {
                    let p = probability(a, 0, name)?;
                    f(if p == 0.0 {
                        0.0
                    } else if p == 1.0 {
                        f64::INFINITY
                    } else {
                        (mu + sd * core::normal_quantile(p)).exp()
                    })
                }
            }
        }
        "dweibull" | "pweibull" | "qweibull" => {
            let shape = positive(a, 1, name, "shape")?;
            let scale = if a.len() > 2 {
                positive(a, 2, name, "scale")?
            } else {
                1.0
            };
            match name {
                "dweibull" => {
                    let x = num(a, 0, name)?;
                    f(if x < 0.0 {
                        0.0
                    } else {
                        let z = x / scale;
                        shape / scale * z.powf(shape - 1.0) * (-z.powf(shape)).exp()
                    })
                }
                "pweibull" => {
                    let x = num(a, 0, name)?;
                    f(if x <= 0.0 {
                        0.0
                    } else {
                        -(-(x / scale).powf(shape)).exp_m1()
                    })
                }
                _ => {
                    let p = probability(a, 0, name)?;
                    f(scale * (-(-p).ln_1p()).powf(1.0 / shape))
                }
            }
        }
        "qexp" => {
            let p = probability(a, 0, name)?;
            let rate = if a.len() > 1 {
                positive(a, 1, name, "rate")?
            } else {
                1.0
            };
            f(-(-p).ln_1p() / rate)
        }
        "qunif" => {
            let p = probability(a, 0, name)?;
            let lo = if a.len() > 1 { num(a, 1, name)? } else { 0.0 };
            let hi = if a.len() > 2 { num(a, 2, name)? } else { 1.0 };
            if hi < lo {
                return Err(bad(name, "max must not be below min"));
            }
            f(lo + p * (hi - lo))
        }
        "dgeom" | "pgeom" => {
            let p = success_probability(a, 1, name)?;
            match count(a, 0, name)? {
                None => f(0.0),
                Some(k) if name == "dgeom" => f(p * (1.0 - p).powf(k)),
                Some(k) => f(1.0 - (1.0 - p).powf(k + 1.0)),
            }
        }
        "dnbinom" | "pnbinom" => {
            let size = positive(a, 1, name, "size")?;
            let p = success_probability(a, 2, name)?;
            match count(a, 0, name)? {
                None => f(0.0),
                Some(k) if name == "dnbinom" => {
                    f((ln_gamma(k + size) - ln_gamma(size) - ln_gamma(k + 1.0)
                        + size * p.ln()
                        + if k > 0.0 { k * (1.0 - p).ln() } else { 0.0 })
                    .exp())
                }
                Some(k) => f(beta_cdf(p, size, k + 1.0)),
            }
        }
        "dhyper" | "phyper" => {
            let m = whole(a, 1, name, "m")?;
            let n = whole(a, 2, name, "n")?;
            let k = whole(a, 3, name, "k")?;
            if k > m + n {
                return Err(bad(name, "k cannot exceed m + n"));
            }
            let pmf = |x: f64| -> f64 {
                if x < 0.0 || x > m || k - x > n || x > k {
                    0.0
                } else {
                    (ln_choose(m, x) + ln_choose(n, k - x) - ln_choose(m + n, k)).exp()
                }
            };
            match count(a, 0, name)? {
                None => f(0.0),
                Some(x) if name == "dhyper" => f(pmf(x)),
                Some(x) => {
                    let (first, last) = ((k - n).max(0.0), k.min(m));
                    if x < first || x >= last {
                        return f(if x < first { 0.0 } else { 1.0 });
                    }
                    // Add up the shorter tail, from its largest term outwards,
                    // until the terms no longer count.
                    let lower = x <= k * m / (m + n);
                    let mut i = if lower { x } else { x + 1.0 };
                    let mut term = pmf(i);
                    let mut sum = term;
                    while term > sum * 1e-17 && if lower { i > first } else { i < last } {
                        if lower {
                            term *= i * (n - k + i) / ((m - i + 1.0) * (k - i + 1.0));
                            i -= 1.0;
                        } else {
                            term *= (m - i) * (k - i) / ((i + 1.0) * (n - k + i + 1.0));
                            i += 1.0;
                        }
                        sum += term;
                    }
                    f(if lower { sum } else { 1.0 - sum }.clamp(0.0, 1.0))
                }
            }
        }
        "qbinom" => {
            let p = probability(a, 0, name)?;
            let n = whole(a, 1, name, "size")?;
            let prob = unit_interval(a, 2, name)?;
            if p == 1.0 {
                return Ok(Value::Int(n as i64));
            }
            let n = n as u64;
            let cdf = |k| core::binom_cdf(k, n, prob);
            Ok(Value::Int(smallest_count(p, Some(n), cdf) as i64))
        }
        "qpois" => {
            let p = probability(a, 0, name)?;
            let lambda = num(a, 1, name)?;
            if lambda < 0.0 {
                return Err(bad(name, "lambda must not be negative"));
            }
            if p == 1.0 && lambda > 0.0 {
                return f(f64::INFINITY);
            }
            let cdf = |k| core::poisson_cdf_exact(k, lambda);
            Ok(Value::Int(smallest_count(p, None, cdf) as i64))
        }
        "mad" => {
            let x = sample(a, 0, name, 1)?;
            let constant = if a.len() > 1 {
                num(a, 1, name)?
            } else {
                1.4826
            };
            let centre = median(&x);
            let deviations: Vec<f64> = x.iter().map(|v| (v - centre).abs()).collect();
            f(constant * median(&deviations))
        }
        "iqr" => {
            let x = sorted(sample(a, 0, name, 1)?);
            f(quantile7(&x, 0.75) - quantile7(&x, 0.25))
        }
        "trimmed_mean" => {
            let x = sorted(sample(a, 0, name, 1)?);
            let g = trim_count(a, 1, name, x.len())?;
            // Trimming a half from each end leaves the median, as in R.
            if 2 * g >= x.len() {
                return f(median(&x));
            }
            let kept = &x[g..x.len() - g];
            f(kept.iter().sum::<f64>() / kept.len() as f64)
        }
        "winsorize" => {
            let x = sample(a, 0, name, 1)?;
            let s = sorted(x.clone());
            let g = trim_count(a, 1, name, x.len())?.min((x.len() - 1) / 2);
            let (lo, hi) = (s[g], s[s.len() - 1 - g]);
            Ok(Value::List(
                x.iter()
                    .map(|v| Value::Float(v.clamp(lo, hi)))
                    .collect::<Vec<_>>()
                    .into(),
            ))
        }
        "geometric_mean" | "harmonic_mean" => {
            let x = sample(a, 0, name, 1)?;
            if x.iter().any(|v| *v <= 0.0) {
                return Err(bad(name, "every value must be greater than zero"));
            }
            let n = x.len() as f64;
            f(if name == "geometric_mean" {
                (x.iter().map(|v| v.ln()).sum::<f64>() / n).exp()
            } else {
                n / x.iter().map(|v| 1.0 / v).sum::<f64>()
            })
        }
        "cv" => {
            let x = sample(a, 0, name, 2)?;
            f(variance(&x).sqrt() / mean(&x))
        }
        "mcnemar_test" => mcnemar(a),
        "bartlett_test" => bartlett(a),
        "levene_test" => levene(a),
        "friedman_test" => friedman(a),
        "shapiro_wilk" => shapiro_wilk(a),
        "confusion_matrix" => confusion_matrix(a),
        "mahalanobis" => mahalanobis(a),
        "hotelling_t2" => hotelling(a),
        "cmdscale" => cmdscale(a),
        "skewness" | "kurtosis" => shape_measure(name, a),
        "aic" => f(
            2.0 * positive_count(a, 1, name, "the number of parameters")? - 2.0 * num(a, 0, name)?,
        ),
        "bic" => {
            let k = positive_count(a, 1, name, "the number of parameters")?;
            let n = positive_count(a, 2, name, "the number of observations")?;
            f(k * n.ln() - 2.0 * num(a, 0, name)?)
        }
        "kfold" => kfold(a),
        "runif" | "rexp" | "rgamma" | "rbeta" | "rchisq" | "rlnorm" | "rweibull" => {
            random_draws(name, a)
        }
        "fit_distribution" => fit_distribution(a),
        "lda" => lda(a),
        "lda_predict" => lda_predict(a),
        _ => Err(bad(name, "is not a statistics builtin")),
    }
}

// ── Arguments ───────────────────────────────────────────────────────────

fn bad(func: &str, what: &str) -> BioLangError {
    BioLangError::type_error(format!("{func}(): {what}"), None)
}

fn as_number(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) if !f.is_nan() => Some(*f),
        Value::Int(n) => Some(*n as f64),
        _ => None,
    }
}

fn num(args: &[Value], i: usize, func: &str) -> Result<f64> {
    as_number(&args[i]).ok_or_else(|| bad(func, &format!("argument {} must be a number", i + 1)))
}

fn positive(args: &[Value], i: usize, func: &str, what: &str) -> Result<f64> {
    let v = num(args, i, func)?;
    if v > 0.0 && v.is_finite() {
        Ok(v)
    } else {
        Err(bad(
            func,
            &format!("{what} must be greater than zero, got {v}"),
        ))
    }
}

fn probability(args: &[Value], i: usize, func: &str) -> Result<f64> {
    let p = num(args, i, func)?;
    if (0.0..=1.0).contains(&p) {
        Ok(p)
    } else {
        Err(bad(
            func,
            &format!("the probability must lie between 0 and 1, got {p}"),
        ))
    }
}

fn unit_interval(args: &[Value], i: usize, func: &str) -> Result<f64> {
    let p = num(args, i, func)?;
    if (0.0..=1.0).contains(&p) {
        Ok(p)
    } else {
        Err(bad(
            func,
            &format!("prob must lie between 0 and 1, got {p}"),
        ))
    }
}

/// A success probability for a waiting-time distribution: 0 never succeeds.
fn success_probability(args: &[Value], i: usize, func: &str) -> Result<f64> {
    let p = num(args, i, func)?;
    if p > 0.0 && p <= 1.0 {
        Ok(p)
    } else {
        Err(bad(
            func,
            &format!("prob must be greater than 0 and at most 1, got {p}"),
        ))
    }
}

/// A count where the distribution is evaluated; `None` below zero, where
/// the probability is 0.
fn count(args: &[Value], i: usize, func: &str) -> Result<Option<f64>> {
    let k = num(args, i, func)?;
    if k.fract() != 0.0 {
        return Err(bad(
            func,
            &format!("a count must be a whole number, got {k}"),
        ));
    }
    Ok(if k < 0.0 { None } else { Some(k) })
}

fn whole(args: &[Value], i: usize, func: &str, what: &str) -> Result<f64> {
    let k = num(args, i, func)?;
    if k < 0.0 || k.fract() != 0.0 {
        return Err(bad(
            func,
            &format!("{what} must be a whole number of zero or more, got {k}"),
        ));
    }
    // Past 2^53 a Float no longer tells one count from the next.
    if k > 9_007_199_254_740_992.0 {
        return Err(bad(func, &format!("{what} is too large, got {k}")));
    }
    Ok(k)
}

fn numbers(v: &Value, func: &str) -> Result<Vec<f64>> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|x| {
                as_number(x).ok_or_else(|| bad(func, "values must be numbers, with none missing"))
            })
            .collect(),
        _ => Err(bad(func, "requires a List of numbers")),
    }
}

fn sample(args: &[Value], i: usize, func: &str, at_least: usize) -> Result<Vec<f64>> {
    let x = numbers(&args[i], func)?;
    if x.len() < at_least {
        return Err(bad(
            func,
            &format!("needs at least {at_least} value(s), got {}", x.len()),
        ));
    }
    Ok(x)
}

/// A list of lists (or the rows of a Table's numeric columns) as numbers.
fn rows_of(v: &Value, func: &str) -> Result<Vec<Vec<f64>>> {
    match v {
        Value::List(items) => items.iter().map(|row| numbers(row, func)).collect(),
        Value::Table(t) => {
            let cols: Vec<usize> = (0..t.columns.len())
                .filter(|&c| {
                    !t.rows
                        .iter()
                        .any(|r| matches!(r.get(c), Some(Value::Str(_))))
                })
                .collect();
            t.rows
                .iter()
                .map(|r| {
                    cols.iter()
                        .map(|&c| {
                            as_number(&r[c]).ok_or_else(|| {
                                bad(func, "values must be numbers, with none missing")
                            })
                        })
                        .collect()
                })
                .collect()
        }
        _ => Err(bad(func, "requires a List of Lists or a Table")),
    }
}

fn rectangular(v: &Value, func: &str) -> Result<Vec<Vec<f64>>> {
    let rows = rows_of(v, func)?;
    if rows.is_empty() || rows[0].is_empty() {
        return Err(bad(func, "needs at least one row and one column"));
    }
    if rows.iter().any(|r| r.len() != rows[0].len()) {
        return Err(bad(func, "every row must have the same number of values"));
    }
    Ok(rows)
}

fn trim_count(args: &[Value], i: usize, func: &str, n: usize) -> Result<usize> {
    let trim = num(args, i, func)?;
    if !(0.0..=0.5).contains(&trim) {
        return Err(bad(
            func,
            &format!("the fraction trimmed from each end must lie between 0 and 0.5, got {trim}"),
        ));
    }
    Ok((n as f64 * trim).floor() as usize)
}

fn record(fields: Vec<(&str, Value)>) -> Value {
    let mut rec = RecordMap::new();
    for (k, v) in fields {
        rec.insert(k.to_string(), v);
    }
    Value::Record(rec.into())
}

fn float_list(values: &[f64]) -> Value {
    Value::List(
        values
            .iter()
            .map(|v| Value::Float(*v))
            .collect::<Vec<_>>()
            .into(),
    )
}

// ── Basic summaries ─────────────────────────────────────────────────────

fn sorted(mut x: Vec<f64>) -> Vec<f64> {
    x.sort_by(|a, b| a.order(b));
    x
}

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

fn variance(x: &[f64]) -> f64 {
    let m = mean(x);
    x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (x.len() as f64 - 1.0)
}

fn median(x: &[f64]) -> f64 {
    quantile7(&sorted(x.to_vec()), 0.5)
}

/// R's default quantile (type 7) of sorted data, as `quantile()` uses.
fn quantile7(s: &[f64], q: f64) -> f64 {
    let pos = q * (s.len() - 1) as f64;
    let lower = pos.floor() as usize;
    let upper = pos.ceil() as usize;
    s[lower] + (pos - lower as f64) * (s[upper] - s[lower])
}

/// Mid-ranks: tied values share the mean of the ranks they span.
fn ranks(x: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| x[a].order(&x[b]));
    let mut out = vec![0.0; x.len()];
    let mut at = 0;
    while at < order.len() {
        let mut end = at + 1;
        while end < order.len() && x[order[end]] == x[order[at]] {
            end += 1;
        }
        let shared = (at + 1 + end) as f64 / 2.0;
        for &i in &order[at..end] {
            out[i] = shared;
        }
        at = end;
    }
    out
}

// ── Special functions and distributions ─────────────────────────────────

/// ln Γ(x) for x > 0 (Lanczos, g = 7), good to about 15 digits.
fn ln_gamma(x: f64) -> f64 {
    const G: f64 = 7.0;
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        // Reflection: Γ(x) Γ(1 - x) = π / sin(π x)
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut sum = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        sum += c / (x + i as f64);
    }
    let t = x + G + 0.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + sum.ln()
}

fn ln_choose(n: f64, k: f64) -> f64 {
    ln_gamma(n + 1.0) - ln_gamma(k + 1.0) - ln_gamma(n - k + 1.0)
}

fn ln_beta(a: f64, b: f64) -> f64 {
    ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b)
}

fn gamma_pdf(x: f64, shape: f64, rate: f64) -> f64 {
    if x < 0.0 {
        return 0.0;
    }
    if x == 0.0 {
        return if shape < 1.0 {
            f64::INFINITY
        } else if shape == 1.0 {
            rate
        } else {
            0.0
        };
    }
    (shape * rate.ln() + (shape - 1.0) * x.ln() - rate * x - ln_gamma(shape)).exp()
}

fn gamma_cdf(x: f64, shape: f64, rate: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else if x.is_infinite() {
        1.0
    } else {
        core::regularized_gamma_p(shape, rate * x)
    }
}

/// Upper tail of the chi-square distribution, for any positive df.
fn chisq_sf(x: f64, df: f64) -> f64 {
    if x <= 0.0 {
        1.0
    } else {
        core::regularized_gamma_q(df / 2.0, x / 2.0)
    }
}

fn beta_pdf(x: f64, a: f64, b: f64) -> f64 {
    if !(0.0..=1.0).contains(&x) {
        return 0.0;
    }
    if x == 0.0 {
        return if a < 1.0 {
            f64::INFINITY
        } else if a == 1.0 {
            b
        } else {
            0.0
        };
    }
    if x == 1.0 {
        return if b < 1.0 {
            f64::INFINITY
        } else if b == 1.0 {
            a
        } else {
            0.0
        };
    }
    ((a - 1.0) * x.ln() + (b - 1.0) * (-x).ln_1p() - ln_beta(a, b)).exp()
}

fn beta_cdf(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else if x >= 1.0 {
        1.0
    } else {
        core::regularized_incomplete_beta(x, a, b)
    }
}

fn f_pdf(x: f64, d1: f64, d2: f64) -> f64 {
    if x < 0.0 {
        return 0.0;
    }
    if x == 0.0 {
        return if d1 < 2.0 {
            f64::INFINITY
        } else if d1 == 2.0 {
            1.0
        } else {
            0.0
        };
    }
    (0.5 * (d1 * (d1 * x).ln() + d2 * d2.ln() - (d1 + d2) * (d1 * x + d2).ln())
        - x.ln()
        - ln_beta(d1 / 2.0, d2 / 2.0))
    .exp()
}

fn f_cdf(x: f64, d1: f64, d2: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else if x.is_infinite() {
        1.0
    } else {
        beta_cdf(d1 * x / (d1 * x + d2), d1 / 2.0, d2 / 2.0)
    }
}

/// Upper tail of F, computed directly so that small p-values keep their digits.
fn f_sf(x: f64, d1: f64, d2: f64) -> f64 {
    if x <= 0.0 {
        1.0
    } else {
        beta_cdf(d2 / (d2 + d1 * x), d2 / 2.0, d1 / 2.0)
    }
}

/// The x in [lo, hi] at which an increasing `cdf` reaches `p`.
fn bisect(p: f64, mut lo: f64, mut hi: f64, cdf: impl Fn(f64) -> f64) -> f64 {
    if p <= 0.0 {
        return lo;
    }
    if p >= 1.0 {
        return hi;
    }
    for _ in 0..400 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        if cdf(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Quantile of a distribution on [0, ∞).
fn quantile_positive(p: f64, cdf: impl Fn(f64) -> f64) -> f64 {
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    let mut hi = 1.0;
    while cdf(hi) < p && hi < 1e300 {
        hi *= 2.0;
    }
    bisect(p, 0.0, hi, cdf)
}

/// The smallest count whose cumulative probability reaches `p`, at most `top`.
pub(crate) fn smallest_count(p: f64, top: Option<u64>, cdf: impl Fn(u64) -> f64) -> u64 {
    // The distribution carries rounding error; allow for it as R does.
    let target = p * (1.0 - 64.0 * f64::EPSILON);
    if cdf(0) >= target {
        return 0;
    }
    let last = top.unwrap_or(1 << 62);
    let (mut below, mut reached) = (0, 1.min(last));
    while reached < last && cdf(reached) < target {
        below = reached;
        reached = reached.saturating_mul(2).min(last);
    }
    while reached - below > 1 {
        let middle = below + (reached - below) / 2;
        if cdf(middle) < target {
            below = middle;
        } else {
            reached = middle;
        }
    }
    reached
}

// ── Tests ───────────────────────────────────────────────────────────────

fn mcnemar(args: &[Value]) -> Result<Value> {
    let func = "mcnemar_test";
    let t = rows_of(&args[0], func)?;
    if t.len() != 2 || t.iter().any(|r| r.len() != 2) {
        return Err(bad(
            func,
            "needs a 2 x 2 table of paired counts: [[both yes, yes then no], [no then yes, both no]]",
        ));
    }
    if t.iter().flatten().any(|v| *v < 0.0) {
        return Err(bad(func, "counts must not be negative"));
    }
    let correct = match args.get(1) {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return Err(bad(
                func,
                "the second argument (continuity correction) must be true or false",
            ))
        }
    };
    let (b, c) = (t[0][1], t[1][0]);
    let diff = if correct && b != c {
        (b - c).abs() - 1.0
    } else {
        (b - c).abs()
    };
    let statistic = diff * diff / (b + c);
    let method = if correct {
        "McNemar's chi-squared test with continuity correction"
    } else {
        "McNemar's chi-squared test"
    };
    Ok(record(vec![
        ("statistic", Value::Float(statistic)),
        ("df", Value::Int(1)),
        (
            "p_value",
            Value::Float(if statistic.is_nan() {
                f64::NAN
            } else {
                chisq_sf(statistic, 1.0)
            }),
        ),
        ("discordant", Value::Int((b + c) as i64)),
        ("method", Value::Str(method.into())),
    ]))
}

fn groups_of(v: &Value, func: &str, at_least: usize) -> Result<Vec<Vec<f64>>> {
    let groups = match v {
        Value::List(items) => items
            .iter()
            .map(|row| numbers(row, func))
            .collect::<Result<Vec<_>>>()?,
        _ => {
            return Err(bad(
                func,
                "requires a List of groups, each a List of numbers",
            ))
        }
    };
    if groups.len() < 2 {
        return Err(bad(func, "needs at least two groups"));
    }
    if let Some(g) = groups.iter().position(|g| g.len() < at_least) {
        return Err(bad(
            func,
            &format!("group {} needs at least {at_least} values", g + 1),
        ));
    }
    Ok(groups)
}

fn bartlett(args: &[Value]) -> Result<Value> {
    let func = "bartlett_test";
    let groups = groups_of(&args[0], func, 2)?;
    let k = groups.len() as f64;
    let total: f64 = groups.iter().map(|g| g.len() as f64).sum();
    let variances: Vec<f64> = groups.iter().map(|g| variance(g)).collect();
    if variances.iter().any(|v| *v == 0.0) {
        return Err(bad(
            func,
            "a group has no spread, so the statistic is undefined",
        ));
    }
    let pooled = groups
        .iter()
        .zip(&variances)
        .map(|(g, v)| (g.len() as f64 - 1.0) * v)
        .sum::<f64>()
        / (total - k);
    let numerator = (total - k) * pooled.ln()
        - groups
            .iter()
            .zip(&variances)
            .map(|(g, v)| (g.len() as f64 - 1.0) * v.ln())
            .sum::<f64>();
    let correction = 1.0
        + (groups
            .iter()
            .map(|g| 1.0 / (g.len() as f64 - 1.0))
            .sum::<f64>()
            - 1.0 / (total - k))
            / (3.0 * (k - 1.0));
    let statistic = numerator / correction;
    Ok(record(vec![
        ("statistic", Value::Float(statistic)),
        ("df", Value::Int(k as i64 - 1)),
        ("p_value", Value::Float(chisq_sf(statistic, k - 1.0))),
        (
            "method",
            Value::Str("Bartlett test of homogeneity of variances".into()),
        ),
    ]))
}

fn levene(args: &[Value]) -> Result<Value> {
    let func = "levene_test";
    let groups = groups_of(&args[0], func, 2)?;
    let centre = match args.get(1) {
        None => "median",
        Some(Value::Str(s)) if s == "median" || s == "mean" => s.as_str(),
        Some(_) => return Err(bad(func, "the centre must be \"median\" or \"mean\"")),
    };
    let spread: Vec<Vec<f64>> = groups
        .iter()
        .map(|g| {
            let c = if centre == "median" {
                median(g)
            } else {
                mean(g)
            };
            g.iter().map(|v| (v - c).abs()).collect()
        })
        .collect();
    let k = spread.len() as f64;
    let total: f64 = spread.iter().map(|g| g.len() as f64).sum();
    let grand = spread.iter().flatten().sum::<f64>() / total;
    let between: f64 = spread
        .iter()
        .map(|g| g.len() as f64 * (mean(g) - grand).powi(2))
        .sum();
    let within: f64 = spread
        .iter()
        .map(|g| {
            let m = mean(g);
            g.iter().map(|v| (v - m).powi(2)).sum::<f64>()
        })
        .sum();
    let (df1, df2) = (k - 1.0, total - k);
    let statistic = (between / df1) / (within / df2);
    let method = if centre == "median" {
        "Levene's test, centred at the median (Brown-Forsythe)"
    } else {
        "Levene's test, centred at the mean"
    };
    Ok(record(vec![
        ("statistic", Value::Float(statistic)),
        ("df1", Value::Int(df1 as i64)),
        ("df2", Value::Int(df2 as i64)),
        (
            "p_value",
            Value::Float(if statistic.is_nan() {
                f64::NAN
            } else {
                f_sf(statistic, df1, df2)
            }),
        ),
        ("method", Value::Str(method.into())),
    ]))
}

fn friedman(args: &[Value]) -> Result<Value> {
    let func = "friedman_test";
    let blocks = rectangular(&args[0], func)?;
    let (n, k) = (blocks.len() as f64, blocks[0].len());
    if blocks.len() < 2 || k < 2 {
        return Err(bad(
            func,
            "needs at least two blocks (rows) and two treatments (columns)",
        ));
    }
    let mut sums = vec![0.0; k];
    let mut ties = 0.0;
    for block in &blocks {
        for (j, v) in ranks(block).iter().enumerate() {
            sums[j] += v;
        }
        let s = sorted(block.clone());
        let mut at = 0;
        while at < s.len() {
            let mut end = at + 1;
            while end < s.len() && s[end] == s[at] {
                end += 1;
            }
            let t = (end - at) as f64;
            ties += t * t * t - t;
            at = end;
        }
    }
    let kf = k as f64;
    let statistic = 12.0
        * sums
            .iter()
            .map(|s| (s - n * (kf + 1.0) / 2.0).powi(2))
            .sum::<f64>()
        / (n * kf * (kf + 1.0) - ties / (kf - 1.0));
    Ok(record(vec![
        ("statistic", Value::Float(statistic)),
        ("df", Value::Int(k as i64 - 1)),
        (
            "p_value",
            Value::Float(if statistic.is_nan() {
                f64::NAN
            } else {
                chisq_sf(statistic, kf - 1.0)
            }),
        ),
        ("rank_sums", float_list(&sums)),
        ("method", Value::Str("Friedman rank sum test".into())),
    ]))
}

/// c[0] + c[1] x + c[2] x^2 + ...
fn poly(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, v| acc * x + v)
}

/// Shapiro-Wilk by Royston's algorithm AS R94 (1995), as in R's shapiro.test.
fn shapiro_wilk(args: &[Value]) -> Result<Value> {
    let func = "shapiro_wilk";
    let x = sorted(sample(args, 0, func, 3)?);
    let n = x.len();
    if n > 5000 {
        return Err(bad(func, "is defined for 3 to 5000 values"));
    }
    if x[n - 1] - x[0] < 1e-19 {
        return Err(bad(
            func,
            "all values are the same, so the statistic is undefined",
        ));
    }
    let half = n / 2;
    // Weights for the upper half; the lower half takes the same with a minus.
    let mut a = vec![0.0; half];
    if n == 3 {
        a[0] = std::f64::consts::FRAC_1_SQRT_2;
    } else {
        // Expected normal order statistics of the lower half (negative).
        let m: Vec<f64> = (1..=half)
            .map(|i| core::normal_quantile((i as f64 - 0.375) / (n as f64 + 0.25)))
            .collect();
        let summ2 = 2.0 * m.iter().map(|v| v * v).sum::<f64>();
        let ssumm2 = summ2.sqrt();
        let rsn = 1.0 / (n as f64).sqrt();
        let a1 = poly(
            &[0.0, 0.221157, -0.147981, -2.07119, 4.434685, -2.706056],
            rsn,
        ) - m[0] / ssumm2;
        let (first, fac) = if n > 5 {
            let a2 = -m[1] / ssumm2
                + poly(
                    &[0.0, 0.042981, -0.293762, -1.752461, 5.682633, -3.582633],
                    rsn,
                );
            a[1] = a2;
            (
                2,
                ((summ2 - 2.0 * m[0] * m[0] - 2.0 * m[1] * m[1])
                    / (1.0 - 2.0 * a1 * a1 - 2.0 * a2 * a2))
                    .sqrt(),
            )
        } else {
            (
                1,
                ((summ2 - 2.0 * m[0] * m[0]) / (1.0 - 2.0 * a1 * a1)).sqrt(),
            )
        };
        a[0] = a1;
        for i in first..half {
            a[i] = -m[i] / fac;
        }
    }
    let centre = mean(&x);
    let numerator: f64 = (0..half).map(|i| a[i] * (x[n - 1 - i] - x[i])).sum();
    let w = (numerator * numerator / x.iter().map(|v| (v - centre).powi(2)).sum::<f64>()).min(1.0);

    let p_value = if n == 3 {
        (6.0 / std::f64::consts::PI * (w.sqrt().asin() - std::f64::consts::FRAC_PI_3)).max(0.0)
    } else {
        let nf = n as f64;
        let y = (1.0 - w).ln();
        if n <= 11 {
            let gamma = poly(&[-2.273, 0.459], nf);
            if y >= gamma {
                0.0
            } else {
                let m = poly(&[0.544, -0.39978, 0.025054, -6.714e-4], nf);
                let s = poly(&[1.3822, -0.77857, 0.062767, -0.0020322], nf).exp();
                core::normal_sf((-(gamma - y).ln() - m) / s)
            }
        } else {
            let ln_n = nf.ln();
            let m = poly(&[-1.5861, -0.31082, -0.083751, 0.0038915], ln_n);
            let s = poly(&[-0.4803, -0.082676, 0.0030302], ln_n).exp();
            core::normal_sf((y - m) / s)
        }
    };
    Ok(record(vec![
        ("statistic", Value::Float(w)),
        ("p_value", Value::Float(p_value)),
        ("n", Value::Int(n as i64)),
        ("method", Value::Str("Shapiro-Wilk normality test".into())),
    ]))
}

// ── Classification ──────────────────────────────────────────────────────

fn confusion_matrix(args: &[Value]) -> Result<Value> {
    let func = "confusion_matrix";
    let labels_of = |v: &Value| -> Result<Vec<String>> {
        match v {
            Value::List(items) => items
                .iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    Value::Nil => Err(bad(func, "a label is missing")),
                    other => Ok(format!("{other}")),
                })
                .collect(),
            _ => Err(bad(
                func,
                "requires two Lists of labels: actual, then predicted",
            )),
        }
    };
    let actual = labels_of(&args[0])?;
    let predicted = labels_of(&args[1])?;
    if actual.len() != predicted.len() {
        return Err(bad(
            func,
            &format!(
                "has {} actual labels and {} predicted",
                actual.len(),
                predicted.len()
            ),
        ));
    }
    if actual.is_empty() {
        return Err(bad(func, "needs at least one pair of labels"));
    }
    let mut labels: Vec<String> = actual.iter().chain(&predicted).cloned().collect();
    labels.sort();
    labels.dedup();
    let k = labels.len();
    let index = |s: &String| labels.binary_search(s).unwrap();
    let mut counts = vec![vec![0i64; k]; k];
    for (a, p) in actual.iter().zip(&predicted) {
        counts[index(a)][index(p)] += 1;
    }
    let n = actual.len() as f64;
    let row_total = |i: usize| counts[i].iter().sum::<i64>() as f64;
    let col_total = |j: usize| counts.iter().map(|r| r[j]).sum::<i64>() as f64;
    let accuracy = (0..k).map(|i| counts[i][i]).sum::<i64>() as f64 / n;
    let chance = (0..k).map(|i| row_total(i) * col_total(i)).sum::<f64>() / (n * n);
    let kappa = if chance < 1.0 {
        (accuracy - chance) / (1.0 - chance)
    } else {
        f64::NAN
    };

    let mut columns = vec!["actual".to_string()];
    columns.extend(labels.iter().cloned());
    let matrix_rows = (0..k)
        .map(|i| {
            let mut row = vec![Value::Str(labels[i].clone())];
            row.extend(counts[i].iter().map(|c| Value::Int(*c)));
            row
        })
        .collect();
    let ratio = |top: f64, bottom: f64| {
        if bottom > 0.0 {
            Some(top / bottom)
        } else {
            None
        }
    };
    let cell = |v: Option<f64>| v.map(Value::Float).unwrap_or(Value::Nil);
    let per_class = (0..k)
        .map(|i| {
            let hit = counts[i][i] as f64;
            let precision = ratio(hit, col_total(i));
            let recall = ratio(hit, row_total(i));
            let f1 = match (precision, recall) {
                (Some(p), Some(r)) if p + r > 0.0 => Some(2.0 * p * r / (p + r)),
                _ => None,
            };
            vec![
                Value::Str(labels[i].clone()),
                cell(precision),
                cell(recall),
                cell(f1),
                Value::Int(row_total(i) as i64),
            ]
        })
        .collect();
    Ok(record(vec![
        (
            "labels",
            Value::List(
                labels
                    .iter()
                    .map(|l| Value::Str(l.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        ("matrix", Value::Table(Table::new(columns, matrix_rows))),
        ("accuracy", Value::Float(accuracy)),
        ("kappa", Value::Float(kappa)),
        (
            "per_class",
            Value::Table(Table::new(
                ["label", "precision", "recall", "f1", "support"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                per_class,
            )),
        ),
        ("n", Value::Int(actual.len() as i64)),
    ]))
}

// ── Multivariate ────────────────────────────────────────────────────────

fn column_means(rows: &[Vec<f64>]) -> Vec<f64> {
    let p = rows[0].len();
    (0..p)
        .map(|j| rows.iter().map(|r| r[j]).sum::<f64>() / rows.len() as f64)
        .collect()
}

/// Sum of squares and cross-products about `centre`.
fn scatter(rows: &[Vec<f64>], centre: &[f64]) -> Vec<Vec<f64>> {
    let p = centre.len();
    let mut s = vec![vec![0.0; p]; p];
    for r in rows {
        for i in 0..p {
            for j in 0..p {
                s[i][j] += (r[i] - centre[i]) * (r[j] - centre[j]);
            }
        }
    }
    s
}

/// Inverse by Gauss-Jordan elimination with partial pivoting; `None` when
/// the matrix is singular to working precision.
fn invert(m: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = m.len();
    let scale = m.iter().flatten().fold(0.0f64, |acc, v| acc.max(v.abs()));
    let mut a: Vec<Vec<f64>> = m
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut r = row.clone();
            r.extend((0..n).map(|j| if i == j { 1.0 } else { 0.0 }));
            r
        })
        .collect();
    for col in 0..n {
        let pivot = (col..n).max_by(|&x, &y| a[x][col].abs().order(&a[y][col].abs()))?;
        if a[pivot][col].abs() <= 1e-12 * scale.max(f64::MIN_POSITIVE) {
            return None;
        }
        a.swap(col, pivot);
        let d = a[col][col];
        for v in a[col].iter_mut() {
            *v /= d;
        }
        let pivot_row = a[col].clone();
        for (r, row) in a.iter_mut().enumerate() {
            if r != col {
                let factor = row[col];
                if factor != 0.0 {
                    for (v, p) in row.iter_mut().zip(&pivot_row) {
                        *v -= factor * p;
                    }
                }
            }
        }
    }
    Some(a.into_iter().map(|r| r[n..].to_vec()).collect())
}

fn quadratic_form(d: &[f64], inv: &[Vec<f64>]) -> f64 {
    let p = d.len();
    (0..p)
        .map(|i| (0..p).map(|j| d[i] * inv[i][j] * d[j]).sum::<f64>())
        .sum()
}

fn mahalanobis(args: &[Value]) -> Result<Value> {
    let func = "mahalanobis";
    let points = rectangular(&args[0], func)?;
    let p = points[0].len();
    let centre = match args.get(1) {
        Some(v) => numbers(v, func)?,
        None => column_means(&points),
    };
    let cov = match args.get(2) {
        Some(v) => rectangular(v, func)?,
        None => {
            if points.len() < 2 {
                return Err(bad(
                    func,
                    "needs at least two points to estimate a covariance",
                ));
            }
            let means = column_means(&points);
            let mut s = scatter(&points, &means);
            for v in s.iter_mut().flatten() {
                *v /= points.len() as f64 - 1.0;
            }
            s
        }
    };
    if centre.len() != p || cov.len() != p || cov[0].len() != p {
        return Err(bad(
            func,
            &format!("the points have {p} coordinates; the centre and covariance must match"),
        ));
    }
    let inv = invert(&cov).ok_or_else(|| {
        bad(
            func,
            "the covariance matrix is singular: a variable is constant or a combination of the others",
        )
    })?;
    let out: Vec<f64> = points
        .iter()
        .map(|r| {
            let d: Vec<f64> = r.iter().zip(&centre).map(|(x, c)| x - c).collect();
            quadratic_form(&d, &inv)
        })
        .collect();
    Ok(float_list(&out))
}

fn hotelling(args: &[Value]) -> Result<Value> {
    let func = "hotelling_t2";
    let a = rectangular(&args[0], func)?;
    let b = rectangular(&args[1], func)?;
    let p = a[0].len();
    if b[0].len() != p {
        return Err(bad(func, "both samples must have the same variables"));
    }
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    let df2 = n1 + n2 - p as f64 - 1.0;
    if df2 < 1.0 {
        return Err(bad(
            func,
            &format!(
                "needs more than {} observations in total for {p} variables",
                p + 1
            ),
        ));
    }
    let (ma, mb) = (column_means(&a), column_means(&b));
    let (sa, sb) = (scatter(&a, &ma), scatter(&b, &mb));
    let pooled: Vec<Vec<f64>> = (0..p)
        .map(|i| {
            (0..p)
                .map(|j| (sa[i][j] + sb[i][j]) / (n1 + n2 - 2.0))
                .collect()
        })
        .collect();
    let inv =
        invert(&pooled).ok_or_else(|| bad(func, "the pooled covariance matrix is singular"))?;
    let d: Vec<f64> = ma.iter().zip(&mb).map(|(x, y)| x - y).collect();
    let t2 = n1 * n2 / (n1 + n2) * quadratic_form(&d, &inv);
    let f = df2 / (p as f64 * (n1 + n2 - 2.0)) * t2;
    Ok(record(vec![
        ("t2", Value::Float(t2)),
        ("f", Value::Float(f)),
        ("df1", Value::Int(p as i64)),
        ("df2", Value::Int(df2 as i64)),
        ("p_value", Value::Float(f_sf(f, p as f64, df2))),
        ("mean_difference", float_list(&d)),
        (
            "method",
            Value::Str("Hotelling's two-sample T-squared test".into()),
        ),
    ]))
}

/// Eigenvalues and eigenvectors of a symmetric matrix by cyclic Jacobi
/// rotations. Column `j` of the returned matrix belongs to eigenvalue `j`.
fn symmetric_eigen(m: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = m.len();
    let mut a: Vec<Vec<f64>> = m.to_vec();
    let mut v: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    for _ in 0..100 {
        let mut off = 0.0;
        let mut diag = 0.0;
        for i in 0..n {
            diag += a[i][i] * a[i][i];
            for j in i + 1..n {
                off += a[i][j] * a[i][j];
            }
        }
        if off <= 1e-30 * diag.max(f64::MIN_POSITIVE) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = if theta == 0.0 {
                    1.0
                } else {
                    theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt())
                };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (akp, akq) = (row[p], row[q]);
                    row[p] = c * akp - s * akq;
                    row[q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c * vp - s * vq;
                    row[q] = s * vp + c * vq;
                }
            }
        }
    }
    ((0..n).map(|i| a[i][i]).collect(), v)
}

fn cmdscale(args: &[Value]) -> Result<Value> {
    let func = "cmdscale";
    let d = rectangular(&args[0], func)?;
    let n = d.len();
    if d[0].len() != n {
        return Err(bad(func, "needs a square matrix of distances"));
    }
    let k = match args.get(1) {
        None => 2,
        Some(Value::Int(k)) if *k >= 1 => *k as usize,
        Some(_) => {
            return Err(bad(
                func,
                "the number of dimensions must be a whole number of 1 or more",
            ))
        }
    };
    if k >= n {
        return Err(bad(
            func,
            &format!(
                "{n} points fit in at most {} dimension(s); {k} were asked for",
                n.saturating_sub(1)
            ),
        ));
    }
    let scale = d.iter().flatten().fold(0.0f64, |acc, v| acc.max(v.abs()));
    for i in 0..n {
        for j in 0..n {
            if (d[i][j] - d[j][i]).abs() > 1e-9 * scale.max(1.0) {
                return Err(bad(
                    func,
                    &format!(
                        "the distance from {i} to {j} differs from the distance back; the matrix must be symmetric"
                    ),
                ));
            }
        }
    }
    // Double-centre the squared distances.
    let sq: Vec<Vec<f64>> = d
        .iter()
        .map(|r| r.iter().map(|v| v * v).collect())
        .collect();
    let row_mean: Vec<f64> = sq.iter().map(|r| mean(r)).collect();
    let grand = mean(&row_mean);
    let b: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| -0.5 * (0.5 * (sq[i][j] + sq[j][i]) - row_mean[i] - row_mean[j] + grand))
                .collect()
        })
        .collect();
    let (values, vectors) = symmetric_eigen(&b);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&x, &y| values[y].order(&values[x]));
    let floor = 1e-10 * values[order[0]].max(f64::MIN_POSITIVE);
    if order[..k].iter().any(|&j| values[j] <= floor) {
        let usable = order.iter().filter(|&&j| values[j] > floor).count();
        return Err(bad(
            func,
            &format!("these distances fit in {usable} dimension(s); {k} were asked for"),
        ));
    }
    let points: Vec<Value> = (0..n)
        .map(|i| {
            float_list(
                &order[..k]
                    .iter()
                    .map(|&j| vectors[i][j] * values[j].sqrt())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let eigenvalues: Vec<f64> = order.iter().map(|&j| values[j]).collect();
    let positive: f64 = eigenvalues.iter().filter(|v| **v > 0.0).sum();
    Ok(record(vec![
        ("points", Value::List(points.into())),
        ("eigenvalues", float_list(&eigenvalues)),
        (
            "fit",
            Value::Float(eigenvalues[..k].iter().sum::<f64>() / positive),
        ),
    ]))
}

// ── Shape, model comparison and resampling splits ───────────────────────

fn positive_count(args: &[Value], i: usize, func: &str, what: &str) -> Result<f64> {
    let k = num(args, i, func)?;
    if k < 1.0 || k.fract() != 0.0 {
        return Err(bad(
            func,
            &format!("{what} must be a whole number of 1 or more, got {k}"),
        ));
    }
    Ok(k)
}

/// Skewness and excess kurtosis. Type 2 (the default) is the adjusted
/// estimator of SAS, SPSS and Excel; type 1 is the plain moment ratio and
/// type 3 the one R's e1071 uses by default.
fn shape_measure(func: &str, args: &[Value]) -> Result<Value> {
    let kind = match args.get(1) {
        None => 2,
        Some(Value::Int(t)) if (1..=3).contains(t) => *t,
        Some(_) => return Err(bad(func, "the type must be 1, 2 or 3")),
    };
    let skew = func == "skewness";
    let needed = if kind == 2 {
        if skew {
            3
        } else {
            4
        }
    } else {
        2
    };
    let x = sample(args, 0, func, needed)?;
    let n = x.len() as f64;
    let m = mean(&x);
    let moment = |k: i32| x.iter().map(|v| (v - m).powi(k)).sum::<f64>() / n;
    let m2 = moment(2);
    if m2 == 0.0 {
        return Err(bad(
            func,
            "all values are the same, so the shape is undefined",
        ));
    }
    let value = if skew {
        let g1 = moment(3) / m2.powf(1.5);
        match kind {
            1 => g1,
            2 => g1 * (n * (n - 1.0)).sqrt() / (n - 2.0),
            _ => g1 * ((n - 1.0) / n).powf(1.5),
        }
    } else {
        let g2 = moment(4) / (m2 * m2) - 3.0;
        match kind {
            1 => g2,
            2 => ((n + 1.0) * g2 + 6.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0)),
            _ => (g2 + 3.0) * (1.0 - 1.0 / n).powi(2) - 3.0,
        }
    };
    Ok(Value::Float(value))
}

/// Row indices for k-fold cross-validation: row i is held out in fold i mod k.
/// Shuffle the rows first if their order carries information.
fn kfold(args: &[Value]) -> Result<Value> {
    let func = "kfold";
    let n = positive_count(args, 0, func, "the number of rows")? as usize;
    let k = positive_count(args, 1, func, "the number of folds")? as usize;
    if k < 2 || k > n {
        return Err(bad(
            func,
            &format!(
                "the number of folds must lie between 2 and the number of rows ({n}), got {k}"
            ),
        ));
    }
    let values = n
        .saturating_mul(k)
        .saturating_mul(std::mem::size_of::<Value>());
    bl_core::memory::ensure(values, "kfold()")?;
    let folds: Vec<Value> = (0..k)
        .map(|fold| {
            let pick = |held_out: bool| {
                Value::List(
                    (0..n)
                        .filter(|i| (i % k == fold) == held_out)
                        .map(|i| Value::Int(i as i64))
                        .collect::<Vec<_>>()
                        .into(),
                )
            };
            record(vec![
                ("fold", Value::Int(fold as i64)),
                ("train", pick(false)),
                ("test", pick(true)),
            ])
        })
        .collect();
    Ok(Value::List(folds.into()))
}

// ── Random draws ────────────────────────────────────────────────────────

/// A uniform draw strictly inside (0, 1), from the generator `set_seed` seeds.
fn uniform() -> f64 {
    ((crate::stats::xorshift_next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
}

fn standard_normal() -> f64 {
    (-2.0 * uniform().ln()).sqrt() * (2.0 * std::f64::consts::PI * uniform()).cos()
}

/// Gamma(shape, 1) by Marsaglia and Tsang's method.
fn gamma_draw(shape: f64) -> f64 {
    if shape < 1.0 {
        return gamma_draw(shape + 1.0) * uniform().powf(1.0 / shape);
    }
    let d = shape - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let z = standard_normal();
        let v = (1.0 + c * z).powi(3);
        if v > 0.0 && uniform().ln() < 0.5 * z * z + d - d * v + d * v.ln() {
            return d * v;
        }
    }
}

fn random_draws(func: &str, args: &[Value]) -> Result<Value> {
    let n = match &args[0] {
        Value::Int(n) if *n >= 0 => *n as usize,
        _ => {
            return Err(bad(
                func,
                "the number of draws must be a whole number of zero or more",
            ))
        }
    };
    crate::arguments::draws(&args[0], func)?;
    let optional = |i: usize, fallback: f64, what: &str| -> Result<f64> {
        if args.len() > i {
            positive(args, i, func, what)
        } else {
            Ok(fallback)
        }
    };
    let draw: Box<dyn Fn() -> f64> = match func {
        "runif" => {
            let lo = if args.len() > 1 {
                num(args, 1, func)?
            } else {
                0.0
            };
            let hi = if args.len() > 2 {
                num(args, 2, func)?
            } else {
                1.0
            };
            if hi < lo {
                return Err(bad(func, "max must not be below min"));
            }
            Box::new(move || lo + (hi - lo) * uniform())
        }
        "rexp" => {
            let rate = optional(1, 1.0, "rate")?;
            Box::new(move || -uniform().ln() / rate)
        }
        "rgamma" => {
            let shape = positive(args, 1, func, "shape")?;
            let rate = optional(2, 1.0, "rate")?;
            Box::new(move || gamma_draw(shape) / rate)
        }
        "rbeta" => {
            let (a, b) = (
                positive(args, 1, func, "shape1")?,
                positive(args, 2, func, "shape2")?,
            );
            Box::new(move || {
                let x = gamma_draw(a);
                x / (x + gamma_draw(b))
            })
        }
        "rchisq" => {
            let df = positive(args, 1, func, "df")?;
            Box::new(move || 2.0 * gamma_draw(df / 2.0))
        }
        "rlnorm" => {
            let mu = if args.len() > 1 {
                num(args, 1, func)?
            } else {
                0.0
            };
            let sd = optional(2, 1.0, "sdlog")?;
            Box::new(move || (mu + sd * standard_normal()).exp())
        }
        _ => {
            let shape = positive(args, 1, func, "shape")?;
            let scale = optional(2, 1.0, "scale")?;
            Box::new(move || scale * (-uniform().ln()).powf(1.0 / shape))
        }
    };
    Ok(Value::List(
        (0..n)
            .map(|_| Value::Float(draw()))
            .collect::<Vec<_>>()
            .into(),
    ))
}

// ── Fitting a distribution by maximum likelihood ────────────────────────

/// ψ(x), the derivative of ln Γ(x), for x > 0.
fn digamma(mut x: f64) -> f64 {
    let mut shift = 0.0;
    while x < 6.0 {
        shift -= 1.0 / x;
        x += 1.0;
    }
    let i = 1.0 / (x * x);
    shift + x.ln()
        - 0.5 / x
        - i * (1.0 / 12.0 - i * (1.0 / 120.0 - i * (1.0 / 252.0 - i * (1.0 / 240.0 - i / 132.0))))
}

/// ψ'(x) for x > 0.
fn trigamma(mut x: f64) -> f64 {
    let mut shift = 0.0;
    while x < 6.0 {
        shift += 1.0 / (x * x);
        x += 1.0;
    }
    let i = 1.0 / (x * x);
    shift
        + 1.0 / x
        + 0.5 * i
        + (1.0 / x) * i * (1.0 / 6.0 - i * (1.0 / 30.0 - i * (1.0 / 42.0 - i / 30.0)))
}

fn fit_distribution(args: &[Value]) -> Result<Value> {
    let func = "fit_distribution";
    let x = sample(args, 0, func, 2)?;
    let name = match &args[1] {
        Value::Str(s) => s.to_lowercase(),
        _ => {
            return Err(bad(
                func,
                "the second argument names the distribution, for example \"gamma\"",
            ))
        }
    };
    let n = x.len() as f64;
    let m = mean(&x);
    let need_positive = |what: &str| -> Result<()> {
        if x.iter().any(|v| *v <= 0.0) {
            Err(bad(
                func,
                &format!("a {what} distribution needs every value above zero"),
            ))
        } else {
            Ok(())
        }
    };
    let logs = || -> Vec<f64> { x.iter().map(|v| v.ln()).collect() };
    let (label, parameters, log_likelihood): (&str, Vec<(&str, f64)>, f64) = match name.as_str() {
        "normal" | "gaussian" => {
            let sd = (x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / n).sqrt();
            if sd == 0.0 {
                return Err(bad(func, "all values are the same"));
            }
            let ll = -0.5 * n * ((2.0 * std::f64::consts::PI).ln() + 2.0 * sd.ln() + 1.0);
            ("normal", vec![("mean", m), ("sd", sd)], ll)
        }
        "lognormal" | "log-normal" | "lnorm" => {
            need_positive("log-normal")?;
            let l = logs();
            let mu = mean(&l);
            let sd = (l.iter().map(|v| (v - mu).powi(2)).sum::<f64>() / n).sqrt();
            if sd == 0.0 {
                return Err(bad(func, "all values are the same"));
            }
            let ll = -0.5 * n * ((2.0 * std::f64::consts::PI).ln() + 2.0 * sd.ln() + 1.0) - l.iter().sum::<f64>();
            ("lognormal", vec![("meanlog", mu), ("sdlog", sd)], ll)
        }
        "exponential" | "exp" => {
            if x.iter().any(|v| *v < 0.0) || m <= 0.0 {
                return Err(bad(func, "an exponential distribution needs values of zero or more, not all zero"));
            }
            let rate = 1.0 / m;
            ("exponential", vec![("rate", rate)], n * rate.ln() - n)
        }
        "gamma" => {
            need_positive("gamma")?;
            let l = logs();
            let s = m.ln() - mean(&l);
            if s <= 0.0 {
                return Err(bad(func, "all values are the same"));
            }
            // Solve ln(a) - digamma(a) = s by Newton's method.
            let mut shape = (3.0 - s + ((s - 3.0).powi(2) + 24.0 * s).sqrt()) / (12.0 * s);
            for _ in 0..100 {
                let step = (shape.ln() - digamma(shape) - s) / (1.0 / shape - trigamma(shape));
                let next = if shape - step > 0.0 { shape - step } else { shape / 2.0 };
                let done = (next - shape).abs() <= 1e-14 * shape;
                shape = next;
                if done {
                    break;
                }
            }
            let rate = shape / m;
            let ll = n * (shape * rate.ln() - ln_gamma(shape)) + (shape - 1.0) * l.iter().sum::<f64>() - rate * m * n;
            ("gamma", vec![("shape", shape), ("rate", rate)], ll)
        }
        "weibull" => {
            need_positive("Weibull")?;
            let l = logs();
            let mean_log = mean(&l);
            // The shape solves sum(x^k ln x) / sum(x^k) - 1/k = mean(ln x);
            // the left side increases with k.
            let gap = |k: f64| -> f64 {
                let top: f64 = x.iter().zip(&l).map(|(v, lv)| v.powf(k) * lv).sum();
                let bottom: f64 = x.iter().map(|v| v.powf(k)).sum();
                top / bottom - 1.0 / k - mean_log
            };
            let (mut lo, mut hi) = (1e-3, 1.0);
            while gap(hi) < 0.0 && hi < 1e6 {
                hi *= 2.0;
            }
            if gap(hi) < 0.0 {
                return Err(bad(func, "all values are the same"));
            }
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if mid == lo || mid == hi {
                    break;
                }
                if gap(mid) < 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let shape = 0.5 * (lo + hi);
            let scale = (x.iter().map(|v| v.powf(shape)).sum::<f64>() / n).powf(1.0 / shape);
            let ll = n * (shape.ln() - shape * scale.ln()) + (shape - 1.0) * l.iter().sum::<f64>()
                - x.iter().map(|v| (v / scale).powf(shape)).sum::<f64>();
            ("weibull", vec![("shape", shape), ("scale", scale)], ll)
        }
        "poisson" => {
            if x.iter().any(|v| *v < 0.0 || v.fract() != 0.0) {
                return Err(bad(func, "a Poisson distribution needs whole counts of zero or more"));
            }
            if m == 0.0 {
                return Err(bad(func, "every count is zero"));
            }
            let ll = x.iter().map(|v| v * m.ln() - m - ln_gamma(v + 1.0)).sum::<f64>();
            ("poisson", vec![("lambda", m)], ll)
        }
        _ => {
            return Err(bad(
                func,
                &format!("does not know the distribution \"{name}\"; use normal, lognormal, exponential, gamma, weibull or poisson"),
            ))
        }
    };
    let k = parameters.len() as f64;
    Ok(record(vec![
        ("distribution", Value::Str(label.into())),
        (
            "parameters",
            record(
                parameters
                    .into_iter()
                    .map(|(key, v)| (key, Value::Float(v)))
                    .collect(),
            ),
        ),
        ("log_likelihood", Value::Float(log_likelihood)),
        ("aic", Value::Float(2.0 * k - 2.0 * log_likelihood)),
        ("bic", Value::Float(k * n.ln() - 2.0 * log_likelihood)),
        ("n", Value::Int(x.len() as i64)),
    ]))
}

// ── Linear discriminant analysis ────────────────────────────────────────

fn labels(v: &Value, func: &str) -> Result<Vec<String>> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|x| match x {
                Value::Str(s) => Ok(s.clone()),
                Value::Nil => Err(bad(func, "a class label is missing")),
                other => Ok(format!("{other}")),
            })
            .collect(),
        _ => Err(bad(func, "the class labels must be a List")),
    }
}

/// Posterior class probabilities for each row under a shared covariance.
fn discriminate(
    points: &[Vec<f64>],
    priors: &[f64],
    means: &[Vec<f64>],
    inverse: &[Vec<f64>],
) -> Vec<Vec<f64>> {
    let p = means[0].len();
    // weights[k] = Σ⁻¹ μ_k, constants[k] = ln π_k - μ_k' Σ⁻¹ μ_k / 2
    let weights: Vec<Vec<f64>> = means
        .iter()
        .map(|mu| {
            (0..p)
                .map(|i| (0..p).map(|j| inverse[i][j] * mu[j]).sum())
                .collect()
        })
        .collect();
    let constants: Vec<f64> = (0..means.len())
        .map(|k| priors[k].ln() - 0.5 * (0..p).map(|i| means[k][i] * weights[k][i]).sum::<f64>())
        .collect();
    points
        .iter()
        .map(|x| {
            let scores: Vec<f64> = (0..means.len())
                .map(|k| constants[k] + (0..p).map(|i| x[i] * weights[k][i]).sum::<f64>())
                .collect();
            let top = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let total: f64 = scores.iter().map(|v| (v - top).exp()).sum();
            scores.iter().map(|v| (v - top).exp() / total).collect()
        })
        .collect()
}

fn classification(classes: &[String], posterior: &[Vec<f64>]) -> (Value, Value) {
    let chosen: Vec<Value> = posterior
        .iter()
        .map(|row| {
            let best = (0..row.len()).fold(0, |b, k| if row[k] > row[b] { k } else { b });
            Value::Str(classes[best].clone())
        })
        .collect();
    let table: Vec<Value> = posterior.iter().map(|row| float_list(row)).collect();
    (Value::List(chosen.into()), Value::List(table.into()))
}

fn lda(args: &[Value]) -> Result<Value> {
    let func = "lda";
    let points = rectangular(&args[0], func)?;
    let class_of = labels(&args[1], func)?;
    if class_of.len() != points.len() {
        return Err(bad(
            func,
            &format!(
                "has {} rows and {} class labels",
                points.len(),
                class_of.len()
            ),
        ));
    }
    let mut classes = class_of.clone();
    classes.sort();
    classes.dedup();
    let (n, k, p) = (points.len(), classes.len(), points[0].len());
    if k < 2 {
        return Err(bad(func, "needs at least two classes"));
    }
    if n <= k {
        return Err(bad(func, "needs more rows than classes"));
    }
    let members: Vec<Vec<Vec<f64>>> = classes
        .iter()
        .map(|c| {
            points
                .iter()
                .zip(&class_of)
                .filter(|(_, l)| *l == c)
                .map(|(r, _)| r.clone())
                .collect()
        })
        .collect();
    let priors = match args.get(2) {
        None => members
            .iter()
            .map(|g| g.len() as f64 / n as f64)
            .collect::<Vec<_>>(),
        Some(v) => {
            let given = numbers(v, func)?;
            if given.len() != k
                || given.iter().any(|q| *q <= 0.0)
                || (given.iter().sum::<f64>() - 1.0).abs() > 1e-8
            {
                return Err(bad(
                    func,
                    &format!(
                        "the priors must be {k} positive numbers adding to 1, in the order {}",
                        classes.join(", ")
                    ),
                ));
            }
            given
        }
    };
    let means: Vec<Vec<f64>> = members.iter().map(|g| column_means(g)).collect();
    let mut pooled = vec![vec![0.0; p]; p];
    for (g, mu) in members.iter().zip(&means) {
        let s = scatter(g, mu);
        for i in 0..p {
            for j in 0..p {
                pooled[i][j] += s[i][j] / (n - k) as f64;
            }
        }
    }
    let inverse = invert(&pooled).ok_or_else(|| {
        bad(func, "the pooled covariance is singular: a variable is constant within every class or a combination of the others")
    })?;
    let posterior = discriminate(&points, &priors, &means, &inverse);
    let (predicted, posterior_value) = classification(&classes, &posterior);
    let correct = match &predicted {
        Value::List(items) => items
            .iter()
            .zip(&class_of)
            .filter(|(got, want)| matches!(got, Value::Str(s) if s == *want))
            .count(),
        _ => 0,
    };
    Ok(record(vec![
        (
            "classes",
            Value::List(
                classes
                    .iter()
                    .map(|c| Value::Str(c.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        ("priors", float_list(&priors)),
        (
            "means",
            Value::List(
                means
                    .iter()
                    .map(|m| float_list(m))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "covariance",
            Value::List(
                pooled
                    .iter()
                    .map(|r| float_list(r))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        ("predicted", predicted),
        ("posterior", posterior_value),
        ("accuracy", Value::Float(correct as f64 / n as f64)),
        ("n", Value::Int(n as i64)),
        (
            "method",
            Value::Str(
                "Linear discriminant analysis; accuracy is on the rows the rule was fitted to"
                    .into(),
            ),
        ),
    ]))
}

fn lda_predict(args: &[Value]) -> Result<Value> {
    let func = "lda_predict";
    let model = match &args[0] {
        Value::Record(m) | Value::Map(m) => m,
        _ => return Err(bad(func, "the first argument must be the result of lda()")),
    };
    let field = |name: &str| {
        model.get(name).ok_or_else(|| {
            bad(
                func,
                &format!("the model has no `{name}`; pass the result of lda()"),
            )
        })
    };
    let classes = labels(field("classes")?, func)?;
    let priors = numbers(field("priors")?, func)?;
    let means = rectangular(field("means")?, func)?;
    let covariance = rectangular(field("covariance")?, func)?;
    let points = rectangular(&args[1], func)?;
    if points[0].len() != means[0].len() {
        return Err(bad(
            func,
            &format!(
                "the model was fitted on {} variables; the new rows have {}",
                means[0].len(),
                points[0].len()
            ),
        ));
    }
    let inverse =
        invert(&covariance).ok_or_else(|| bad(func, "the model's covariance is singular"))?;
    let posterior = discriminate(&points, &priors, &means, &inverse);
    let (predicted, posterior_value) = classification(&classes, &posterior);
    Ok(record(vec![
        ("predicted", predicted),
        ("posterior", posterior_value),
    ]))
}
