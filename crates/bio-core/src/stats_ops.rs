//! Pure statistical functions. No framework dependencies.

use crate::number_order::NumberOrder;
use serde::Serialize;

// ── Result Types ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct TTestResult {
    pub statistic: f64,
    pub p_value: f64,
    pub df: f64,
    pub mean_a: f64,
    pub mean_b: f64,
    pub variance_a: f64,
    pub variance_b: f64,
    pub standard_error: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MannWhitneyResult {
    pub statistic: f64,
    pub u_a: f64,
    pub p_value: f64,
    pub n_a: usize,
    pub n_b: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnovaResult {
    pub f_statistic: f64,
    pub p_value: f64,
    pub df_between: f64,
    pub df_within: f64,
    pub group_means: Vec<f64>,
    pub group_variances: Vec<f64>,
    pub group_sizes: Vec<usize>,
    pub ss_between: f64,
    pub ss_within: f64,
    pub ss_total: f64,
    pub eta_squared: f64,
    pub omega_squared: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TukeyComparison {
    pub group_a: usize,
    pub group_b: usize,
    pub mean_difference: f64,
    pub standard_error: f64,
    pub q_statistic: f64,
    pub p_value: f64,
    pub confidence_lower: f64,
    pub confidence_upper: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TukeyHsdResult {
    pub confidence_level: f64,
    pub df_within: f64,
    pub mean_square_within: f64,
    pub critical_value: f64,
    pub comparisons: Vec<TukeyComparison>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CorrelationResult {
    pub correlation: f64,
    pub p_value: f64,
    pub n: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChiSquareResult {
    pub chi_square: f64,
    pub p_value: f64,
    pub df: usize,
    pub expected: Vec<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BreslowDayResult {
    pub common_odds_ratio: f64,
    pub breslow_day_statistic: f64,
    pub breslow_day_p_value: f64,
    pub tarone_adjustment: f64,
    pub tarone_statistic: f64,
    pub tarone_p_value: f64,
    pub df: usize,
    pub expected_exposed_cases: Vec<f64>,
    pub variances: Vec<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FishersResult {
    pub odds_ratio: f64,
    pub p_value: f64,
    pub confidence_interval: (f64, f64),
}

#[derive(Debug, Clone, Serialize)]
pub struct DescriptiveStats {
    pub count: usize,
    pub mean: f64,
    pub median: f64,
    pub std_dev: f64,
    pub min: f64,
    pub max: f64,
    pub q25: f64,
    pub q75: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinearRegressionResult {
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
    pub p_value: f64,
    pub std_error: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogisticRegressionResult {
    pub coefficients: Vec<f64>,
    pub standard_errors: Vec<f64>,
    pub p_values: Vec<f64>,
    pub log_likelihood: f64,
    pub aic: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WilcoxonResult {
    pub statistic: f64,
    pub p_value: f64,
    pub n_pairs: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairedWilcoxonResult {
    /// Sum of the ranks whose paired difference (a - b) is positive. This is
    /// the V statistic reported by R's paired wilcox.test.
    pub statistic: f64,
    pub w_positive: f64,
    pub w_negative: f64,
    pub p_value: f64,
    pub n_pairs: usize,
    pub n_nonzero: usize,
    pub rank_biserial: f64,
    pub has_ties: bool,
    pub has_zero_differences: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct KruskalWallisResult {
    pub h_statistic: f64,
    pub p_value: f64,
    pub df: usize,
    pub group_ranks: Vec<f64>,
    pub tie_correction: f64,
    pub epsilon_squared: f64,
    /// (H - k + 1) / (n - k), rstatix's eta squared; can be negative.
    pub eta_squared_h: f64,
    pub total_n: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PcaResult {
    pub explained_variance: Vec<f64>,
    pub explained_variance_ratio: Vec<f64>,
    pub components: Vec<Vec<f64>>,
    pub transformed_data: Vec<Vec<f64>>,
    /// The mean of each feature, taken off before the analysis.
    pub mean: Vec<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FactorAnalysisResult {
    pub loadings: Vec<Vec<f64>>,
    pub communalities: Vec<f64>,
    pub uniqueness: Vec<f64>,
    pub factor_scores: Vec<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArimaResult {
    pub forecasts: Vec<f64>,
    pub residuals: Vec<f64>,
    pub aic: f64,
    pub bic: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForecastResult {
    pub forecasts: Vec<f64>,
    pub confidence_intervals: Vec<(f64, f64)>,
    pub method: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MultipleTestingResult {
    pub adjusted_p_values: Vec<f64>,
    pub rejected: Vec<usize>,
    pub threshold: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct KsTestResult {
    pub statistic: f64,
    pub p_value: f64,
    pub n1: usize,
    pub n2: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct KaplanMeierResult {
    pub times: Vec<f64>,
    pub survival: Vec<f64>,
    pub ci_lower: Vec<f64>,
    pub ci_upper: Vec<f64>,
    pub at_risk: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoxPhResult {
    pub coefficients: Vec<f64>,
    pub standard_errors: Vec<f64>,
    pub hazard_ratios: Vec<f64>,
    pub p_values: Vec<f64>,
    pub concordance: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MultipleRegressionResult {
    pub coefficients: Vec<f64>,
    pub std_errors: Vec<f64>,
    pub t_values: Vec<f64>,
    pub p_values: Vec<f64>,
    pub r_squared: f64,
    pub adj_r_squared: f64,
    pub f_statistic: f64,
    pub f_p_value: f64,
}

// ── Helper Functions ─────────────────────────────────────────────────────────

/// Neumaier compensated summation: preserves precision when adding many values
/// or values with large constant leading digits (e.g. NIST StRD NumAcc/SmLs).
fn neumaier_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut sum = 0.0;
    let mut comp = 0.0;
    for x in values {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            comp += (sum - t) + x;
        } else {
            comp += (x - t) + sum;
        }
        sum = t;
    }
    // An infinite or NaN term makes the correction NaN (inf - inf) even where
    // the plain sum is a well-defined infinity, so the plain sum answers then.
    let compensated = sum + comp;
    if compensated.is_finite() {
        compensated
    } else {
        sum
    }
}

/// `x`, or 0 when rounding left it a hair below zero. Unlike `x.max(0.0)` this
/// keeps NaN: `f64::max` returns the other operand for NaN, which reported a
/// sum of squares that could not be computed as exactly zero.
fn non_negative(x: f64) -> f64 {
    if x < 0.0 {
        0.0
    } else {
        x
    }
}

pub fn mean(data: &[f64]) -> f64 {
    if data.is_empty() {
        return f64::NAN;
    }
    // Shift by the first element so large constant offsets cancel before summing.
    let anchor = data[0];
    let n = data.len() as f64;
    let shifted = anchor + neumaier_sum(data.iter().map(|&x| x - anchor)) / n;
    if shifted.is_finite() {
        return shifted;
    }
    // The shift overflowed (values of opposite sign near the largest float),
    // or the data holds an infinity or NaN. Averaging x/n cannot overflow, and
    // a plain sum gives non-finite inputs the answer IEEE 754 defines.
    data.iter().map(|&x| x / n).sum()
}

pub fn variance(data: &[f64], mean_val: f64) -> f64 {
    // Corrected two-pass algorithm (Chan, Golub, LeVeque 1983): subtracts the
    // residual mean-shift error `(sum(x - m))^2 / n` for full precision.
    let mut ss = 0.0;
    let mut ss_comp = 0.0;
    let mut corr = 0.0;
    let mut corr_comp = 0.0;
    for &x in data {
        let d = x - mean_val;
        let d2 = d * d;
        let t = ss + d2;
        if ss.abs() >= d2.abs() {
            ss_comp += (ss - t) + d2;
        } else {
            ss_comp += (d2 - t) + ss;
        }
        ss = t;

        let tc = corr + d;
        if corr.abs() >= d.abs() {
            corr_comp += (corr - tc) + d;
        } else {
            corr_comp += (d - tc) + corr;
        }
        corr = tc;
    }
    // As in `neumaier_sum`: a non-finite total makes the correction NaN.
    let sum_sq = if (ss + ss_comp).is_finite() {
        ss + ss_comp
    } else {
        ss
    };
    let sum_d = if (corr + corr_comp).is_finite() {
        corr + corr_comp
    } else {
        0.0
    };
    let adjusted = non_negative(sum_sq - (sum_d * sum_d) / data.len() as f64);
    adjusted / (data.len() - 1) as f64
}

pub fn pearson_correlation(x: &[f64], y: &[f64]) -> f64 {
    if x.is_empty() || x.len() != y.len() {
        return f64::NAN;
    }
    // Centered two-pass formulation avoids the catastrophic cancellation of
    // `n * sum(x^2) - (sum(x))^2` on inputs with large constant offsets.
    let mx = mean(x);
    let my = mean(y);
    let sxy = neumaier_sum(x.iter().zip(y.iter()).map(|(&a, &b)| (a - mx) * (b - my)));
    let sxx = neumaier_sum(x.iter().map(|&a| {
        let d = a - mx;
        d * d
    }));
    let syy = neumaier_sum(y.iter().map(|&b| {
        let d = b - my;
        d * d
    }));

    let denominator = (sxx * syy).sqrt();

    if denominator == 0.0 {
        // A constant input has no variance, so the correlation is undefined
        // rather than zero. Returning zero asserted "no linear relationship",
        // which `correlation()` then turned into t = 0 and p = 1.0 -- a
        // confident, and wrong, "definitely not significant". NaN matches the
        // `cor` builtin, which has always reported this case that way.
        f64::NAN
    } else {
        (sxy / denominator).clamp(-1.0, 1.0)
    }
}

pub fn spearman_correlation(x: &[f64], y: &[f64]) -> f64 {
    let x_ranks = rank_transform(x);
    let y_ranks = rank_transform(y);
    pearson_correlation(&x_ranks, &y_ranks)
}

pub fn rank_transform(data: &[f64]) -> Vec<f64> {
    let mut indexed: Vec<(f64, usize)> = data.iter().enumerate().map(|(i, &v)| (v, i)).collect();
    indexed.sort_by(|a, b| a.0.order(&b.0));

    let mut ranks = vec![0.0; data.len()];
    let mut i = 0;
    while i < indexed.len() {
        let mut j = i;
        while j < indexed.len() && (indexed[j].0 - indexed[i].0).abs() < 1e-10 {
            j += 1;
        }
        let avg_rank = (i + j + 1) as f64 / 2.0;
        for k in i..j {
            ranks[indexed[k].1] = avg_rank;
        }
        i = j;
    }
    ranks
}

// ── Distribution Functions ───────────────────────────────────────────────────

/// Φ(x), the standard normal CDF.
///
/// This used to be the Abramowitz & Stegun rational approximation, good to
/// about seven significant figures — fine for reporting, and not fine for a
/// tail. `Q(1/2, x²/2)` is the same function computed by the series and
/// continued fraction already here for the gamma distribution, which converges
/// to machine precision, and it costs nothing extra to maintain because it is
/// not a second approximation.
///
/// The tail is taken from whichever side is small, so no digits are lost to
/// the subtraction that `1 - Φ(x)` performs at large x.
pub fn normal_cdf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let half_square = 0.5 * x * x;
    if x >= 0.0 {
        0.5 * (1.0 + regularized_gamma_p(0.5, half_square))
    } else {
        0.5 * regularized_gamma_q(0.5, half_square)
    }
}

/// The upper tail of the standard normal: the probability of exceeding `x`.
///
/// `1.0 - normal_cdf(x)` cannot express this. Past about x = 8 the CDF is 1 to
/// every bit a double has, so the subtraction gives exactly 0 — and a p-value
/// of zero is not a stronger result, it is a missing one. It also breaks
/// anything that takes a logarithm, which is the y axis of every volcano plot.
pub fn normal_sf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    normal_cdf(-x)
}

/// The genomic inflation factor of two-sided p-values: the median of their
/// chi-squares on one degree of freedom, as a share of qchisq(0.5, 1).
pub fn genomic_inflation(p_values: &[f64]) -> f64 {
    if p_values.is_empty() {
        return 1.0;
    }
    let chi_square = |p: &f64| normal_quantile((p / 2.0).clamp(1e-300, 0.5)).powi(2);
    let mut values: Vec<f64> = p_values.iter().map(chi_square).collect();
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    let median = if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) / 2.0
    } else {
        values[middle]
    };
    median / 0.454_936_423_119_572_7
}

pub fn normal_quantile(p: f64) -> f64 {
    if p <= 0.0 || p >= 1.0 {
        return 0.0;
    }
    if p == 0.5 {
        return 0.0;
    }
    // The rational approximation is good to about 1e-9; one Halley step
    // against the exact distribution function takes it to full precision.
    let x = normal_quantile_approximation(p);
    let error = normal_cdf(x) - p;
    let u = error * (2.0 * std::f64::consts::PI).sqrt() * (0.5 * x * x).exp();
    let refined = x - u / (1.0 + 0.5 * x * u);
    if refined.is_finite() {
        refined
    } else {
        x
    }
}

fn normal_quantile_approximation(p: f64) -> f64 {
    // Peter Acklam's rational approximation (|error| < 1.15e-9)
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285104469687e+02,
        1.383_577_518_672_69e2,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580409e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];
    let p_low = 0.02425;
    let p_high = 1.0 - p_low;
    if p < p_low {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= p_high {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

pub fn students_t_cdf(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if t.is_infinite() {
        return if t > 0.0 { 1.0 } else { 0.0 };
    }
    if t >= 0.0 {
        1.0 - students_t_sf(t, df)
    } else {
        students_t_sf(-t, df)
    }
}

/// CDF of Student's noncentral t distribution.
///
/// This uses the standard Poisson/incomplete-beta expansion for positive
/// ordinates and the symmetry F(t; nu, delta) = 1 - F(-t; nu, -delta).
/// It is independent of R's implementation and is accurate in the parameter
/// range needed by ordinary power calculations.
pub fn noncentral_students_t_cdf(t: f64, df: f64, noncentrality: f64) -> f64 {
    if t.is_nan() || !df.is_finite() || df <= 0.0 || !noncentrality.is_finite() {
        return f64::NAN;
    }
    if t.is_infinite() {
        return if t.is_sign_positive() { 1.0 } else { 0.0 };
    }
    if t == 0.0 {
        return normal_cdf(-noncentrality);
    }
    if t < 0.0 {
        return 1.0 - noncentral_students_t_cdf(-t, df, -noncentrality);
    }

    // For enormous noncentralities the target tail is already beyond f64's
    // useful probability resolution. Avoid an exp(-delta^2/2) underflow that
    // would otherwise make every series weight zero.
    if noncentrality > 40.0 {
        return 0.0;
    }
    if noncentrality < -40.0 {
        return 1.0;
    }

    let lambda = 0.5 * noncentrality * noncentrality;
    let x = t * t / (t * t + df);
    let mut p = (-lambda).exp();
    let mut q = p * noncentrality * (2.0 / std::f64::consts::PI).sqrt();
    let mut sum = 0.0;

    // The weights peak around lambda. Starting at zero is stable for the
    // power-analysis range (delta is normally near z_alpha + z_power), and
    // this generous limit also covers much more extreme inputs.
    for j in 0..10_000usize {
        let jf = j as f64;
        let beta_half = regularized_incomplete_beta(x, jf + 0.5, df / 2.0);
        let beta_one = regularized_incomplete_beta(x, jf + 1.0, df / 2.0);
        let contribution = p * beta_half + q * beta_one;
        sum += contribution;

        p *= lambda / (jf + 1.0);
        q *= lambda / (jf + 1.5);
        if j > lambda as usize + 12 && contribution.abs() < 1e-15 && (p.abs() + q.abs()) < 1e-15 {
            break;
        }
    }

    (normal_cdf(-noncentrality) + 0.5 * sum).clamp(0.0, 1.0)
}

/// Power of an equal-size, two-sided, two-sample t test for a standardized
/// mean difference and a possibly non-integer sample size per group.
pub fn two_sample_t_power(n_per_group: f64, effect_size: f64, alpha: f64) -> f64 {
    two_sample_t_power_strict(n_per_group, effect_size, alpha, true)
}

/// Power of an equal-size, two-sided, two-sample t test. When `strict` is
/// false, only rejection in the direction of the supplied positive effect is
/// counted, matching the default behavior of R's `power.t.test()`.
pub fn two_sample_t_power_strict(
    n_per_group: f64,
    effect_size: f64,
    alpha: f64,
    strict: bool,
) -> f64 {
    if n_per_group <= 1.0
        || effect_size <= 0.0
        || !(0.0..1.0).contains(&alpha)
        || !n_per_group.is_finite()
        || !effect_size.is_finite()
    {
        return f64::NAN;
    }
    let df = 2.0 * (n_per_group - 1.0);
    let critical = students_t_quantile(1.0 - alpha / 2.0, df);
    let noncentrality = effect_size * (n_per_group / 2.0).sqrt();
    let lower = noncentral_students_t_cdf(-critical, df, noncentrality);
    let upper = 1.0 - noncentral_students_t_cdf(critical, df, noncentrality);
    (if strict { lower + upper } else { upper }).clamp(0.0, 1.0)
}

/// Required (continuous) sample size per group for an equal-size, two-sided,
/// two-sample t test, solved against the noncentral-t power distribution.
pub fn two_sample_t_required_n(effect_size: f64, alpha: f64, target_power: f64) -> f64 {
    two_sample_t_required_n_strict(effect_size, alpha, target_power, true)
}

/// Required sample size using the same `strict` tail convention as
/// [`two_sample_t_power_strict`].
pub fn two_sample_t_required_n_strict(
    effect_size: f64,
    alpha: f64,
    target_power: f64,
    strict: bool,
) -> f64 {
    if effect_size <= 0.0
        || !(0.0..1.0).contains(&alpha)
        || !(0.0..1.0).contains(&target_power)
        || !effect_size.is_finite()
    {
        return f64::NAN;
    }

    let mut lower = 1.0 + 1e-7;
    let mut upper = 2.0;
    while two_sample_t_power_strict(upper, effect_size, alpha, strict) < target_power && upper < 1e9
    {
        lower = upper;
        upper *= 2.0;
    }
    if upper >= 1e9 && two_sample_t_power_strict(upper, effect_size, alpha, strict) < target_power {
        return f64::INFINITY;
    }

    for _ in 0..100 {
        let midpoint = (lower + upper) / 2.0;
        if two_sample_t_power_strict(midpoint, effect_size, alpha, strict) < target_power {
            lower = midpoint;
        } else {
            upper = midpoint;
        }
    }
    (lower + upper) / 2.0
}

/// The upper tail of Student's t: P(T > t).
///
/// Two things were wrong with computing this as `1 - students_t_cdf(t, df)`.
///
/// The subtraction cancels, in the tail, which is where a p-value lives. And
/// above 100 degrees of freedom the CDF used to hand the question to
/// `normal_cdf` outright — the t distribution has heavier tails than the normal
/// at every finite df, so that returned a p-value too small in the direction
/// that overstates significance: at df = 101 and t = 5 the normal gives
/// 2.87e-7 against the true 1.21e-6, a factor of four. The incomplete beta
/// costs a few dozen iterations and is right at any df, so there is no reason
/// to approximate.
pub fn students_t_sf(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if t.is_infinite() {
        return if t > 0.0 { 0.0 } else { 1.0 };
    }
    if t < 0.0 {
        return 1.0 - students_t_sf(-t, df);
    }
    let x = df / (df + t * t);
    0.5 * regularized_incomplete_beta(x, df / 2.0, 0.5)
}

/// Inverse of [`students_t_cdf`] for finite positive degrees of freedom.
///
/// A bracketed binary search is deliberately used here: confidence intervals
/// are not a hot loop, and monotonic inversion avoids adding another numerical
/// approximation whose tails could disagree with the CDF used for p-values.
pub fn students_t_quantile(probability: f64, df: f64) -> f64 {
    if !probability.is_finite() || probability <= 0.0 || probability >= 1.0 || df <= 0.0 {
        return f64::NAN;
    }
    if (probability - 0.5).abs() < f64::EPSILON {
        return 0.0;
    }
    if probability < 0.5 {
        return -students_t_quantile(1.0 - probability, df);
    }

    let mut lower = 0.0;
    let mut upper = 1.0;
    while students_t_cdf(upper, df) < probability && upper < 1.0e12 {
        upper *= 2.0;
    }
    for _ in 0..120 {
        let midpoint = 0.5 * (lower + upper);
        if students_t_cdf(midpoint, df) < probability {
            lower = midpoint;
        } else {
            upper = midpoint;
        }
    }
    0.5 * (lower + upper)
}

pub fn f_distribution_cdf(f: f64, df1: f64, df2: f64) -> f64 {
    if f <= 0.0 {
        return 0.0;
    }
    let x = df1 * f / (df1 * f + df2);
    regularized_incomplete_beta(x, df1 / 2.0, df2 / 2.0)
}

/// The probability of an F value above `f`, exact to the smallest tails.
pub fn f_distribution_sf(f: f64, df1: f64, df2: f64) -> f64 {
    if f <= 0.0 {
        return 1.0;
    }
    if df2.is_infinite() {
        return regularized_gamma_q(df1 / 2.0, f * df1 / 2.0);
    }
    regularized_incomplete_beta(df2 / (df2 + df1 * f), df2 / 2.0, df1 / 2.0)
}

/// The p quantile of the F distribution, by bisection on its CDF.
pub fn f_distribution_quantile(p: f64, df1: f64, df2: f64) -> f64 {
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    let mut lower = 0.0;
    let mut upper = 1.0;
    while f_distribution_cdf(upper, df1, df2) < p {
        upper *= 2.0;
        if !upper.is_finite() {
            return f64::INFINITY;
        }
    }
    for _ in 0..200 {
        let midpoint = 0.5 * (lower + upper);
        if midpoint <= lower || midpoint >= upper {
            break;
        }
        if f_distribution_cdf(midpoint, df1, df2) < p {
            lower = midpoint;
        } else {
            upper = midpoint;
        }
    }
    0.5 * (lower + upper)
}

/// CDF of the noncentral F distribution: a Poisson(ncp / 2) mixture of
/// regularized incomplete betas, summed outward from the Poisson mode until
/// the remaining weight is negligible.
pub fn noncentral_f_cdf(f: f64, df1: f64, df2: f64, noncentrality: f64) -> f64 {
    if f <= 0.0 {
        return 0.0;
    }
    if noncentrality <= 0.0 {
        return f_distribution_cdf(f, df1, df2);
    }
    let x = df1 * f / (df1 * f + df2);
    let half = noncentrality / 2.0;
    let weight = |j: f64| (-half + j * half.ln() - ln_gamma(j + 1.0)).exp();
    let term = |j: f64| weight(j) * regularized_incomplete_beta(x, df1 / 2.0 + j, df2 / 2.0);
    let mode = half.floor();
    let mut total = term(mode);
    let mut j = mode + 1.0;
    loop {
        let w = weight(j);
        total += w * regularized_incomplete_beta(x, df1 / 2.0 + j, df2 / 2.0);
        if w < 1e-17 && j > mode + 10.0 {
            break;
        }
        j += 1.0;
    }
    let mut j = mode - 1.0;
    while j >= 0.0 {
        let w = weight(j);
        total += w * regularized_incomplete_beta(x, df1 / 2.0 + j, df2 / 2.0);
        if w < 1e-17 {
            break;
        }
        j -= 1.0;
    }
    total.clamp(0.0, 1.0)
}

// ── Tukey's studentized range distribution ─────────────────────────────────
//
// Q = R / s, where R is the range of k independent standard normals and
// s^2 ~ chi-square(df) / df independently. Conditional on s, Q exceeds q when
// R exceeds q s, so
//
//   P(Q > q) = integral over s of  f(s) P(R > q s) ds.
//
// Both integrals are evaluated by adaptive Gauss-Kronrod quadrature. The two
// tails are computed separately and neither as one minus the other: the
// old version integrated the CDF and subtracted it from 1, which lost every
// digit below about 1e-7 and returned p = 0 where the answer is 4e-8.

/// Standard normal upper tail, accurate in relative terms far into the tail.
fn normal_upper(x: f64) -> f64 {
    0.5 * libm::erfc(x / std::f64::consts::SQRT_2)
}

// Gauss-Kronrod 7/15 abscissae and weights (QUADPACK, public domain).
const KRONROD_NODES: [f64; 8] = [
    0.991_455_371_120_812_6,
    0.949_107_912_342_758_5,
    0.864_864_423_359_769_1,
    0.741_531_185_599_394_4,
    0.586_087_235_467_691_1,
    0.405_845_151_377_397_2,
    0.207_784_955_007_898_5,
    0.0,
];
const KRONROD_WEIGHTS: [f64; 8] = [
    0.022_935_322_010_529_22,
    0.063_092_092_629_978_55,
    0.104_790_010_322_250_18,
    0.140_653_259_715_525_92,
    0.169_004_726_639_267_9,
    0.190_350_578_064_785_4,
    0.204_432_940_075_298_9,
    0.209_482_141_084_727_83,
];
const GAUSS_WEIGHTS: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_7,
    0.381_830_050_505_118_9,
    0.417_959_183_673_469_4,
];

/// One Gauss-Kronrod 7/15 panel: the Kronrod estimate and its distance from
/// the embedded Gauss estimate, an upper bound on the error.
fn kronrod_panel<F: Fn(f64) -> f64>(function: &F, lower: f64, upper: f64) -> (f64, f64) {
    let centre = 0.5 * (lower + upper);
    let half = 0.5 * (upper - lower);
    let middle = function(centre);
    let mut kronrod = middle * KRONROD_WEIGHTS[7];
    let mut gauss = middle * GAUSS_WEIGHTS[3];
    for (index, node) in KRONROD_NODES.iter().take(7).enumerate() {
        let offset = half * node;
        let pair = function(centre - offset) + function(centre + offset);
        kronrod += KRONROD_WEIGHTS[index] * pair;
        if index % 2 == 1 {
            gauss += GAUSS_WEIGHTS[index / 2] * pair;
        }
    }
    (kronrod * half, ((kronrod - gauss) * half).abs())
}

/// Globally adaptive Gauss-Kronrod quadrature: starts from `panels` equal
/// panels and keeps halving the one with the largest error until the summed
/// error is below `relative` of the total (or `absolute`).
fn adaptive_integral<F: Fn(f64) -> f64>(
    function: F,
    lower: f64,
    upper: f64,
    panels: usize,
    relative: f64,
    absolute: f64,
) -> f64 {
    let width = (upper - lower) / panels as f64;
    let mut parts: Vec<(f64, f64, f64, f64)> = (0..panels)
        .map(|index| {
            let a = lower + index as f64 * width;
            let b = if index + 1 == panels {
                upper
            } else {
                a + width
            };
            let (value, error) = kronrod_panel(&function, a, b);
            (a, b, value, error)
        })
        .collect();
    for _ in 0..2_000 {
        let total: f64 = parts.iter().map(|part| part.2).sum();
        let error: f64 = parts.iter().map(|part| part.3).sum();
        if error <= absolute.max(relative * total.abs()) {
            break;
        }
        let worst = (0..parts.len())
            .max_by(|&i, &j| parts[i].3.total_cmp(&parts[j].3))
            .unwrap_or(0);
        let (a, b, _, _) = parts[worst];
        let middle = 0.5 * (a + b);
        if middle <= a || middle >= b {
            break;
        }
        let (left, left_error) = kronrod_panel(&function, a, middle);
        let (right, right_error) = kronrod_panel(&function, middle, b);
        parts[worst] = (a, middle, left, left_error);
        parts.push((middle, b, right, right_error));
    }
    parts.iter().map(|part| part.2).sum()
}

/// The two tails of the range of `groups` independent standard normals:
/// `upper` false gives P(R <= r), true gives P(R > r).
///
/// With a = P(Z > x), b = P(x < Z <= x + r) and m = k - 1, the range is at most
/// r when the smallest value is at x and the others fall within r of it:
/// P(R <= r) = k integral phi(x) b^m dx. Since k integral phi(x) a^m dx = 1,
/// P(R > r) = k integral phi(x) (a^m - b^m) dx, and a^m - b^m is written as
/// -a^m expm1(m ln(1 - c / a)) with c = a - b = P(Z > x + r), so no digits
/// cancel however small the tail is.
fn normal_range_tail(range: f64, groups: usize, upper: bool) -> f64 {
    if groups < 2 || range <= 0.0 {
        return if upper { 1.0 } else { 0.0 };
    }
    if range.is_infinite() {
        return if upper { 0.0 } else { 1.0 };
    }
    let k = groups as f64;
    let m = (groups - 1) as i32;
    let integrand = |x: f64| -> f64 {
        let density = k * normal_pdf(x);
        if density == 0.0 {
            return 0.0;
        }
        if upper {
            let a = normal_upper(x);
            if a <= 0.0 {
                return 0.0;
            }
            let ratio = (normal_upper(x + range) / a).min(1.0);
            density * a.powi(m) * -(m as f64 * (-ratio).ln_1p()).exp_m1()
        } else {
            let b = if x >= 0.0 {
                normal_upper(x) - normal_upper(x + range)
            } else if x + range <= 0.0 {
                normal_upper(-(x + range)) - normal_upper(-x)
            } else {
                1.0 - normal_upper(x + range) - normal_upper(-x)
            };
            density * b.max(0.0).powi(m)
        }
    };
    // Both integrands are bounded by a Gaussian in x centred on -r/2 with
    // standard deviation 1/sqrt(2); eight units either side leave out less
    // than exp(-64) of it.
    let centre = -range / 2.0;
    let result = adaptive_integral(integrand, centre - 8.0, centre + 8.0, 10, 1e-12, 1e-300);
    result.clamp(0.0, 1.0)
}

/// One tail of the studentized range distribution (see `normal_range_tail`).
fn studentized_range_tail(q: f64, groups: usize, df: f64, upper: bool) -> f64 {
    if df > 1e6 {
        return normal_range_tail(q, groups, upper);
    }
    // s = sqrt(chi-square / df) = e^t. In t the density of the chi-square
    // part is smooth over many orders of magnitude of s, which the tails need.
    let half = df / 2.0;
    let log_constant = std::f64::consts::LN_2 + half * half.ln() - ln_gamma(half);
    // Limits on the chi-square value with less than 1e-25 of its mass beyond:
    // P(X < x) <= (x/2)^(df/2) / Gamma(df/2 + 1) below, and the exact upper tail above.
    let lowest = 2.0 * ((ln_gamma(half + 1.0) - 25.0 * std::f64::consts::LN_10) / half).exp();
    let mut highest = df + 10.0 * (2.0 * df).sqrt() + 60.0;
    while regularized_gamma_q(half, highest / 2.0) > 1e-25 {
        highest *= 1.5;
    }
    let lower = 0.5 * (lowest / df).ln();
    let upper_limit = 0.5 * (highest / df).ln();
    let integrand = |t: f64| -> f64 {
        let log_density = log_constant + df * t - half * (2.0 * t).exp();
        let density = log_density.exp();
        if density == 0.0 {
            return 0.0;
        }
        density * normal_range_tail(q * t.exp(), groups, upper)
    };
    let result = adaptive_integral(integrand, lower, upper_limit, 24, 1e-11, 1e-300);
    result.clamp(0.0, 1.0)
}

/// Upper tail of Tukey's studentized-range distribution, P(Q > q), as R's
/// `ptukey(q, k, df, lower.tail = FALSE)`; accurate in relative terms in
/// the far tail, where the p-values of strong Tukey HSD comparisons lie.
pub fn studentized_range_sf(q: f64, groups: usize, df: f64) -> f64 {
    if q.is_nan() || df.is_nan() || groups < 2 || df <= 0.0 {
        return f64::NAN;
    }
    if q <= 0.0 {
        return 1.0;
    }
    if q.is_infinite() {
        return 0.0;
    }
    let tail = studentized_range_tail(q, groups, df, true);
    if tail > 0.5 {
        1.0 - studentized_range_tail(q, groups, df, false)
    } else {
        tail
    }
}

/// CDF of Tukey's studentized-range distribution, P(Q <= q), as R's
/// `ptukey(q, k, df)`.
pub fn studentized_range_cdf(q: f64, groups: usize, df: f64) -> f64 {
    if q.is_nan() || df.is_nan() || groups < 2 || df <= 0.0 {
        return f64::NAN;
    }
    if q <= 0.0 {
        return 0.0;
    }
    if q.is_infinite() {
        return 1.0;
    }
    let tail = studentized_range_tail(q, groups, df, true);
    if tail > 0.5 {
        studentized_range_tail(q, groups, df, false)
    } else {
        1.0 - tail
    }
}

/// The q with P(Q <= q) = probability, as R's `qtukey`.
pub fn studentized_range_quantile(probability: f64, groups: usize, df: f64) -> f64 {
    if !probability.is_finite()
        || probability <= 0.0
        || probability >= 1.0
        || groups < 2
        || df <= 0.0
    {
        return f64::NAN;
    }
    // Root of P(Q > q) - (1 - p), solved on the upper tail so a probability
    // near 1 keeps its digits; Illinois false position on a bracket.
    let target = 1.0 - probability;
    let excess = |q: f64| studentized_range_sf(q, groups, df) - target;
    let (mut low, mut low_value) = (0.0, 1.0 - target);
    let mut high = 4.0;
    let mut high_value = excess(high);
    while high_value > 0.0 && high < 1.0e4 {
        low = high;
        low_value = high_value;
        high *= 2.0;
        high_value = excess(high);
    }
    for _ in 0..100 {
        if high_value == 0.0 || (high - low).abs() <= 1e-12 * high {
            break;
        }
        let next = high - high_value * (high - low) / (high_value - low_value);
        let next = if next > low.min(high) && next < low.max(high) {
            next
        } else {
            0.5 * (low + high)
        };
        let value = excess(next);
        if (value > 0.0) == (high_value > 0.0) {
            low_value *= 0.5;
        } else {
            low = high;
            low_value = high_value;
        }
        high = next;
        high_value = value;
    }
    high
}

/// The upper tail of the chi-square distribution: P(X > chi2).
///
/// Computed from the incomplete gamma's own upper branch rather than as
/// `1 - chi_square_cdf(...)`. That subtraction lost precision below about
/// 1e-15 and underflowed to exactly zero past it: chi2 = 81 with one degree of
/// freedom returned 0.0 where the answer is 2.2571e-19.
pub fn chi_square_sf(chi2: f64, df: usize) -> f64 {
    if chi2.is_nan() {
        return f64::NAN;
    }
    if chi2 <= 0.0 {
        return 1.0;
    }
    regularized_gamma_q(df as f64 / 2.0, chi2 / 2.0)
}

pub fn chi_square_cdf(chi2: f64, df: usize) -> f64 {
    if chi2 <= 0.0 {
        return 0.0;
    }
    gamma_cdf(chi2, df as f64 / 2.0, 2.0)
}

/// The natural logarithm of the beta function. The log-gammas of two large
/// numbers are not subtracted, as that would leave few digits.
fn ln_beta(a: f64, b: f64) -> f64 {
    let (small, large) = if a < b { (a, b) } else { (b, a) };
    if large < 10.0 {
        return ln_gamma(small) + ln_gamma(large) - ln_gamma(small + large);
    }
    // ln gamma(large + small) - ln gamma(large), by Stirling's series.
    let rise = small * large.ln() + (large + small - 0.5) * (small / large).ln_1p() - small
        + stirling_tail(large + small)
        - stirling_tail(large);
    ln_gamma(small) - rise
}

/// How many steps a series may take: about the root of a large shape, and
/// never so many that the call does not come back.
fn root_steps(shape: f64, least: usize) -> usize {
    least + (10.0 * shape.abs().sqrt()).min(50_000_000.0) as usize
}

pub fn regularized_incomplete_beta(x: f64, a: f64, b: f64) -> f64 {
    if x.is_nan() || a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }

    // Use the symmetry relation for numerical stability
    if x > (a + 1.0) / (a + b + 2.0) {
        return 1.0 - regularized_incomplete_beta(1.0 - x, b, a);
    }

    let ln_beta = ln_beta(a, b);

    // Front factor: x^a * (1-x)^b / (a * Beta(a,b))
    let front = (a * x.ln() + b * (1.0 - x).ln() - ln_beta).exp() / a;

    // Evaluate continued fraction using modified Lentz's algorithm
    // cf = 1 + d1/(1+ d2/(1+ d3/(1+ ...)))
    // where d_{2m+1} = -(a+m)(a+b+m) x / ((a+2m)(a+2m+1))
    //       d_{2m}   =  m(b-m) x / ((a+2m-1)(a+2m))
    let tiny = 1e-30_f64;
    let eps = 1e-15_f64;
    let mut c = 1.0_f64;
    let mut d = 1.0 - (a + b) * x / (a + 1.0);
    if d.abs() < tiny {
        d = tiny;
    }
    d = 1.0 / d;
    let mut result = d;

    // Large shapes near the middle take about the root of the shape.
    for m in 1..=root_steps(a + b, 20_000) {
        let mf = m as f64;
        // Even step: d_{2m}
        let num_even = mf * (b - mf) * x / ((a + 2.0 * mf - 1.0) * (a + 2.0 * mf));
        d = 1.0 + num_even * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + num_even / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        result *= d * c;

        // Odd step: d_{2m+1}
        let num_odd = -((a + mf) * (a + b + mf) * x) / ((a + 2.0 * mf) * (a + 2.0 * mf + 1.0));
        d = 1.0 + num_odd * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + num_odd / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let delta = d * c;
        result *= delta;

        if (delta - 1.0).abs() < eps {
            break;
        }
    }

    (front * result).clamp(0.0, 1.0)
}

/// Regularized lower incomplete gamma, P(a, x).
///
/// This is the function every chi-square p-value is built on, so it is worth
/// stating what the two branches are for. The series converges quickly while
/// x < a+1 and badly after it; the continued fraction is the mirror image. Using
/// one of them everywhere is the usual way this goes wrong.
///
/// The previous implementation here had two independent faults. For integer
/// shapes it returned `poisson_cdf(x/scale, shape)`, but the Poisson identity
/// for a gamma CDF is `1 - poisson_cdf(shape-1, x/scale)` - different argument,
/// different rate, and missing the complement. Otherwise it summed the right
/// series but never divided by gamma(a), so results came out a factor of
/// gamma(a) too large and were then hidden by a clamp to 1.0. Together those
/// made `chi_square` report p = 0.000000 for chi2 = 2 on 1 df, where the answer
/// is 0.1573, and p = 0.114 for chi2 = 20 on 3 df, where it is 0.00017 - large
/// statistics coming back with large p-values, which inverts every conclusion
/// drawn from them.
/// P(a, x), the regularized lower incomplete gamma function.
pub fn regularized_gamma_p(a: f64, x: f64) -> f64 {
    if a <= 0.0 || x.is_nan() || a.is_nan() {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        incomplete_gamma_series(a, x)
    } else {
        (1.0 - incomplete_gamma_continued_fraction(a, x)).clamp(0.0, 1.0)
    }
}

/// Q(a, x) = 1 - P(a, x), the regularized *upper* incomplete gamma function.
///
/// Worth having as its own function rather than as `1.0 - P`: the two branches
/// each compute one tail well and the other by subtraction, so taking whichever
/// branch computes the tail you asked for keeps the digits. Past the point
/// where P rounds to 1, subtraction has none left to keep.
pub fn regularized_gamma_q(a: f64, x: f64) -> f64 {
    if a <= 0.0 || x.is_nan() || a.is_nan() {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    if x < a + 1.0 {
        (1.0 - incomplete_gamma_series(a, x)).clamp(0.0, 1.0)
    } else {
        incomplete_gamma_continued_fraction(a, x)
    }
}

/// ln of x^a e^-x / gamma(a), in logs so that a large `a` does not overflow.
/// For a large `a` the three terms are huge and nearly cancel, so the part
/// that is left is worked out on its own.
fn ln_gamma_prefactor(a: f64, x: f64) -> f64 {
    if a < 10.0 {
        return -x + a * x.ln() - ln_gamma(a);
    }
    0.5 * (a / (2.0 * std::f64::consts::PI)).ln() - stirling_tail(a) - deviance_part(a, x)
}

/// P(a, x) by the series, which converges quickly for x below about a + 1.
fn incomplete_gamma_series(a: f64, x: f64) -> f64 {
    let ln_prefactor = ln_gamma_prefactor(a, x);
    let mut ap = a;
    let mut del = 1.0 / a;
    let mut sum = del;
    for _ in 0..root_steps(a, 100_000) {
        ap += 1.0;
        del *= x / ap;
        sum += del;
        if del.abs() < sum.abs() * 1e-15 {
            break;
        }
    }
    (sum * ln_prefactor.exp()).clamp(0.0, 1.0)
}

/// Q(a, x) by continued fraction (modified Lentz), for x above about a + 1.
fn incomplete_gamma_continued_fraction(a: f64, x: f64) -> f64 {
    let ln_prefactor = ln_gamma_prefactor(a, x);
    let tiny = 1e-300_f64;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / tiny;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..root_steps(a, 100_000) {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < tiny {
            d = tiny;
        }
        c = b + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < 1e-15 {
            break;
        }
    }
    (ln_prefactor.exp() * h).clamp(0.0, 1.0)
}

fn gamma_cdf(x: f64, shape: f64, scale: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    regularized_gamma_p(shape, x / scale)
}

// ── Fisher's Exact Test Helpers ──────────────────────────────────────────────

pub fn hypergeometric_prob(k: u64, n1: u64, n2: u64, n: u64) -> f64 {
    if k > n1 || k > n2 || n2 - k > n - n1 {
        return 0.0;
    }
    let log_prob = log_binomial(n1, k) + log_binomial(n - n1, n2 - k) - log_binomial(n, n2);
    log_prob.exp()
}

pub fn log_binomial(n: u64, k: u64) -> f64 {
    if k > n || k == 0 || n == 0 {
        return 0.0;
    }
    let k = k.min(n - k);
    let mut result = 0.0;
    for i in 1..=k {
        result += ((n - k + i) as f64).ln() - (i as f64).ln();
    }
    result
}

/// The most tables with the observed margins an exact test will go through.
pub const FISHER_TABLE_LIMIT: u64 = 10_000_000;

fn fishers_exact_p_value(a: u64, b: u64, c: u64, d: u64) -> f64 {
    let (lo, log_weights) = noncentral_log_weights(a + b, c + d, a + c);
    let peak = log_weights
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    // A table as unlikely as the observed one counts even when rounding puts
    // it a little above; the allowance is R's.
    let observed = log_weights[(a - lo) as usize] + 1e-7;
    let (mut total, mut as_unlikely) = (0.0, 0.0);
    for &weight in &log_weights {
        let p = exp_below_peak(weight - peak);
        total += p;
        if weight <= observed {
            as_unlikely += p;
        }
    }
    (as_unlikely / total).min(1.0)
}

/// `exp` of a number that is zero or less, without the cost of working out
/// the ones too small to hold.
fn exp_below_peak(x: f64) -> f64 {
    if x < -745.0 {
        0.0
    } else {
        x.exp()
    }
}

fn odds_ratio_confidence_interval(a: u64, b: u64, c: u64, d: u64, confidence: f64) -> (f64, f64) {
    if a == 0 || b == 0 || c == 0 || d == 0 {
        return (0.0, f64::INFINITY);
    }
    let or = (a as f64 * d as f64) / (b as f64 * c as f64);
    let log_or = or.ln();
    let se_log_or =
        ((1.0 / a as f64) + (1.0 / b as f64) + (1.0 / c as f64) + (1.0 / d as f64)).sqrt();
    let z = normal_quantile((1.0 + confidence) / 2.0);
    let margin = z * se_log_or;
    ((log_or - margin).exp(), (log_or + margin).exp())
}

// ── Statistical Tests ────────────────────────────────────────────────────────

pub fn t_test(group_a: &[f64], group_b: &[f64], alternative: &str) -> Result<TTestResult, String> {
    t_test_with_variance(group_a, group_b, alternative, true)
}

/// Two-sample t-test with an explicit variance convention.
///
/// `equal_variance = true` is the historical pooled Student test used by
/// [`t_test`]. `false` applies Welch's standard error and Satterthwaite degrees
/// of freedom, matching R's `t.test()` default.
pub fn t_test_with_variance(
    group_a: &[f64],
    group_b: &[f64],
    alternative: &str,
    equal_variance: bool,
) -> Result<TTestResult, String> {
    if group_a.len() < 2 || group_b.len() < 2 {
        return Err("groups must have at least 2 observations".into());
    }
    let mean_a = mean(group_a);
    let mean_b = mean(group_b);
    let var_a = variance(group_a, mean_a);
    let var_b = variance(group_b, mean_b);
    let n_a = group_a.len() as f64;
    let n_b = group_b.len() as f64;

    let (se, df) = if equal_variance {
        let pooled_var = ((n_a - 1.0) * var_a + (n_b - 1.0) * var_b) / (n_a + n_b - 2.0);
        (
            (pooled_var / n_a + pooled_var / n_b).sqrt(),
            n_a + n_b - 2.0,
        )
    } else {
        let component_a = var_a / n_a;
        let component_b = var_b / n_b;
        let squared_se = component_a + component_b;
        let denominator =
            component_a * component_a / (n_a - 1.0) + component_b * component_b / (n_b - 1.0);
        let welch_df = if denominator > 0.0 {
            squared_se * squared_se / denominator
        } else {
            n_a + n_b - 2.0
        };
        (squared_se.sqrt(), welch_df)
    };
    // When both groups have zero variance, se=0 and t is undefined.
    // If means are equal → t=0, p=1; if means differ → t=±inf, p=0.
    let t_stat = if se == 0.0 {
        if (mean_a - mean_b).abs() < f64::EPSILON {
            0.0
        } else {
            f64::INFINITY * (mean_a - mean_b).signum()
        }
    } else {
        (mean_a - mean_b) / se
    };

    let p_value = match alternative {
        "two_sided" => 2.0 * students_t_sf(t_stat.abs(), df),
        "less" => students_t_cdf(t_stat, df),
        "greater" => students_t_sf(t_stat, df),
        _ => return Err("invalid alternative hypothesis".into()),
    };
    Ok(TTestResult {
        statistic: t_stat,
        p_value,
        df,
        mean_a,
        mean_b,
        variance_a: var_a,
        variance_b: var_b,
        standard_error: se,
    })
}

/// Mann-Whitney U, normal approximation, without a continuity correction.
///
/// This is Scanpy's convention in `rank_genes_groups`. R's `wilcox.test`
/// shifts the statistic half a unit toward the mean before standardising,
/// which is a real and visible difference - on a Seurat marker fixture it was
/// the whole of a 1.4% median discrepancy in the p-values. Neither is wrong;
/// they are different conventions, so the choice is made explicit rather than
/// baked in. Use `mann_whitney_u` to select.
pub fn mann_whitney_test(
    group_a: &[f64],
    group_b: &[f64],
    alternative: &str,
) -> Result<MannWhitneyResult, String> {
    mann_whitney_u(group_a, group_b, alternative, false)
}

/// Mann-Whitney U with the continuity correction selectable.
///
/// `continuity = true` reproduces R's `wilcox.test(..., correct = TRUE)`, which
/// is what Seurat's `FindAllMarkers` reports.
pub fn mann_whitney_u(
    group_a: &[f64],
    group_b: &[f64],
    alternative: &str,
    continuity: bool,
) -> Result<MannWhitneyResult, String> {
    let n_a = group_a.len();
    let n_b = group_b.len();
    if n_a < 1 || n_b < 1 {
        return Err("groups must have at least 1 observation".into());
    }

    let mut combined: Vec<(f64, usize)> = group_a.iter().map(|&v| (v, 0)).collect();
    combined.extend(group_b.iter().map(|&v| (v, 1)));
    combined.sort_by(|a, b| a.0.order(&b.0));

    let mut ranks = vec![0.0; combined.len()];
    let mut tie_correction = 0.0f64;
    let mut i = 0;
    while i < combined.len() {
        let mut j = i;
        while j < combined.len() && (combined[j].0 - combined[i].0).abs() < 1e-10 {
            j += 1;
        }
        let avg_rank = (i + j - 1) as f64 / 2.0 + 1.0;
        for rank in &mut ranks[i..j] {
            *rank = avg_rank;
        }
        // Tied values share an averaged rank, which shrinks the variance of the
        // rank sum. Sizes are collected here so that shrinkage can be applied
        // below; without it the variance is overstated and every p-value from
        // tied data comes out too large.
        let tied = (j - i) as f64;
        if tied > 1.0 {
            tie_correction += tied * tied * tied - tied;
        }
        i = j;
    }

    let mut u_a = 0.0;
    for (i, &(_, group)) in combined.iter().enumerate() {
        if group == 0 {
            u_a += ranks[i];
        }
    }

    let u = u_a - (n_a * (n_a + 1)) as f64 / 2.0;
    let u_stat = u.min((n_a * n_b) as f64 - u);
    let mean_u = (n_a * n_b) as f64 / 2.0;
    // Signed deviation of the *unfolded* statistic, which is what the
    // correction has to act on: folding to min(U, n_a n_b - U) first would
    // always shift toward zero and change the answer's direction.
    let deviation = u - mean_u;
    let shift = if continuity {
        // Half a unit toward the mean, never past it.
        if deviation > 0.0 {
            -0.5
        } else if deviation < 0.0 {
            0.5
        } else {
            0.0
        }
    } else {
        0.0
    };
    // Tie-corrected variance of U, the form both R's wilcox.test and Scanpy's
    // rank_genes_groups use:
    //
    //   sigma^2 = (n_a n_b / 12) * ((N + 1) - sum(t^3 - t) / (N (N - 1)))
    //
    // The correction vanishes when every value is distinct, so this leaves
    // untied data exactly where it was. It matters here because expression
    // data is mostly zeros: on a Seurat marker fixture the uncorrected form
    // disagreed with the reference on 46 of 72 tests.
    let total = (n_a + n_b) as f64;
    let var_u = if total > 1.0 {
        ((n_a * n_b) as f64 / 12.0) * ((total + 1.0) - tie_correction / (total * (total - 1.0)))
    } else {
        0.0
    };
    let sigma = var_u.sqrt();
    let z = if sigma > 0.0 {
        (deviation + shift) / sigma
    } else {
        0.0
    };

    let p_value = match alternative {
        "two_sided" => 2.0 * normal_sf(z.abs()),
        "less" => normal_cdf(z),
        "greater" => normal_sf(z),
        _ => return Err("invalid alternative hypothesis".into()),
    };
    Ok(MannWhitneyResult {
        statistic: u_stat,
        u_a: u,
        p_value,
        n_a,
        n_b,
    })
}

/// Exact Mann-Whitney U distribution for untied observations.
///
/// R also falls back from its exact calculation when ties are present. The
/// explicit error keeps callers from believing they received an exact p-value
/// when the rank distribution used here is not valid for their data.
pub fn mann_whitney_exact_test(
    group_a: &[f64],
    group_b: &[f64],
    alternative: &str,
) -> Result<MannWhitneyResult, String> {
    let n_a = group_a.len();
    let n_b = group_b.len();
    if n_a < 1 || n_b < 1 {
        return Err("groups must have at least 1 observation".into());
    }
    let total = n_a + n_b;
    // R's limit for its exact test, and the rule wilcoxon() uses to choose
    // it; the counts are f64, as in R, so they stay accurate this far.
    if n_a >= 50 || n_b >= 50 {
        return Err(
            "exact Mann-Whitney needs fewer than 50 observations in each group; use method='normal'"
                .into(),
        );
    }

    let mut combined = group_a.to_vec();
    combined.extend_from_slice(group_b);
    combined.sort_by(|a, b| a.order(b));
    if combined.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(
            "exact Mann-Whitney requires untied observations; use method='normal' for ties".into(),
        );
    }

    let u_a = group_a
        .iter()
        .map(|a| group_b.iter().filter(|b| a > *b).count() as f64)
        .sum::<f64>();
    let observed_u = u_a.round() as usize;
    let maximum_rank_sum = n_a * (2 * total - n_a + 1) / 2;
    let minimum_rank_sum = n_a * (n_a + 1) / 2;
    let mut counts = vec![vec![0.0_f64; maximum_rank_sum + 1]; n_a + 1];
    counts[0][0] = 1.0;
    for rank in 1..=total {
        for selected in (1..=n_a.min(rank)).rev() {
            for sum in (rank..=maximum_rank_sum).rev() {
                counts[selected][sum] += counts[selected - 1][sum - rank];
            }
        }
    }
    let distribution = &counts[n_a];
    let total_count = distribution.iter().sum::<f64>();
    let lower_count = distribution
        .iter()
        .enumerate()
        .filter(|(rank_sum, _)| rank_sum.saturating_sub(minimum_rank_sum) <= observed_u)
        .map(|(_, count)| *count)
        .sum::<f64>();
    let upper_count = distribution
        .iter()
        .enumerate()
        .filter(|(rank_sum, _)| rank_sum.saturating_sub(minimum_rank_sum) >= observed_u)
        .map(|(_, count)| *count)
        .sum::<f64>();
    let p_value = match alternative {
        "two_sided" => (2.0 * lower_count.min(upper_count) / total_count).min(1.0),
        "less" => lower_count / total_count,
        "greater" => upper_count / total_count,
        _ => return Err("invalid alternative hypothesis".into()),
    };
    Ok(MannWhitneyResult {
        statistic: u_a.min((n_a * n_b) as f64 - u_a),
        u_a,
        p_value,
        n_a,
        n_b,
    })
}

pub fn anova(groups: &[Vec<f64>]) -> Result<AnovaResult, String> {
    if groups.len() < 2 {
        return Err("ANOVA requires at least 2 groups".into());
    }
    let mut all_values = Vec::new();
    let mut group_means = Vec::new();
    let mut group_variances = Vec::new();
    let mut group_sizes = Vec::new();
    for group in groups {
        if group.is_empty() {
            return Err("ANOVA groups cannot be empty".into());
        }
        if group.iter().any(|value| !value.is_finite()) {
            return Err("ANOVA groups must contain only finite values".into());
        }
        let group_mean = mean(group);
        group_means.push(group_mean);
        group_variances.push(if group.len() > 1 {
            variance(group, group_mean)
        } else {
            f64::NAN
        });
        group_sizes.push(group.len());
        all_values.extend_from_slice(group);
    }
    let grand_mean = mean(&all_values);
    let total_n = all_values.len() as f64;

    let ssb = neumaier_sum(
        group_sizes
            .iter()
            .zip(&group_means)
            .map(|(&size, &gm)| size as f64 * (gm - grand_mean).powi(2)),
    );
    let ssw = neumaier_sum(groups.iter().zip(&group_means).map(|(group, &gm)| {
        let ss = neumaier_sum(group.iter().map(|&x| (x - gm).powi(2)));
        let corr = neumaier_sum(group.iter().map(|&x| x - gm));
        non_negative(ss - (corr * corr) / group.len() as f64)
    }));

    let df_between = groups.len() as f64 - 1.0;
    let df_within = total_n - groups.len() as f64;
    let msb = ssb / df_between;
    let msw = ssw / df_within;
    // Groups that do not vary at all differ for certain or not at all; with
    // the same value everywhere, or one value a group, there is no test.
    let constant = groups.iter().all(|g| g.iter().all(|x| *x == g[0]));
    let f_stat = if df_within <= 0.0 || (constant && groups.iter().all(|g| g[0] == groups[0][0])) {
        f64::NAN
    } else if constant || msw <= 0.0 {
        f64::INFINITY
    } else {
        msb / msw
    };
    let p_value = if f_stat.is_nan() {
        f64::NAN
    } else {
        f_distribution_sf(f_stat, df_between, df_within)
    };
    let sst = ssb + ssw;
    let eta_squared = if sst > 0.0 { ssb / sst } else { f64::NAN };
    let omega_squared = if sst + msw > 0.0 {
        (ssb - df_between * msw) / (sst + msw)
    } else {
        f64::NAN
    };

    Ok(AnovaResult {
        f_statistic: f_stat,
        p_value,
        df_between,
        df_within,
        group_means,
        group_variances,
        group_sizes,
        ss_between: ssb,
        ss_within: ssw,
        ss_total: sst,
        eta_squared,
        omega_squared,
    })
}

/// Welch's heteroscedastic one-way analysis of means.
///
/// This is Welch's 1951 weighted-means statistic with the usual approximate
/// F distribution.  The sums of squares and effect sizes in the returned
/// record remain descriptive raw-data quantities; they are not used to form
/// the heteroscedastic test statistic.
pub fn welch_anova(groups: &[Vec<f64>]) -> Result<AnovaResult, String> {
    let descriptive = anova(groups)?;
    let k = groups.len() as f64;
    let weights = descriptive
        .group_sizes
        .iter()
        .zip(&descriptive.group_variances)
        .map(|(&size, &sample_variance)| {
            if size < 2 {
                Err("Welch ANOVA requires at least 2 observations in every group".to_string())
            } else if sample_variance <= 0.0 || !sample_variance.is_finite() {
                Err("Welch ANOVA requires positive sample variance in every group".to_string())
            } else {
                Ok(size as f64 / sample_variance)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let weight_sum = weights.iter().sum::<f64>();
    let weighted_mean = weights
        .iter()
        .zip(&descriptive.group_means)
        .map(|(weight, group_mean)| weight * group_mean)
        .sum::<f64>()
        / weight_sum;
    let numerator = weights
        .iter()
        .zip(&descriptive.group_means)
        .map(|(weight, group_mean)| weight * (group_mean - weighted_mean).powi(2))
        .sum::<f64>()
        / (k - 1.0);
    let correction_sum = weights
        .iter()
        .zip(&descriptive.group_sizes)
        .map(|(weight, &size)| {
            let relative_weight = weight / weight_sum;
            (1.0 - relative_weight).powi(2) / (size as f64 - 1.0)
        })
        .sum::<f64>();
    let denominator = 1.0 + 2.0 * (k - 2.0) * correction_sum / (k * k - 1.0);
    let f_statistic = numerator / denominator;
    let df_between = k - 1.0;
    let df_within = (k * k - 1.0) / (3.0 * correction_sum);
    let p_value = f_distribution_sf(f_statistic, df_between, df_within);

    Ok(AnovaResult {
        f_statistic,
        p_value,
        df_between,
        df_within,
        ..descriptive
    })
}

/// Tukey HSD with the Tukey-Kramer standard error for unequal group sizes.
pub fn tukey_hsd(groups: &[Vec<f64>], confidence: f64) -> Result<TukeyHsdResult, String> {
    if !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return Err("Tukey HSD confidence must be between 0 and 1".into());
    }
    if groups.iter().any(|group| group.len() < 2) {
        return Err("Tukey HSD requires at least 2 observations in every group".into());
    }
    let analysis = anova(groups)?;
    if analysis.df_within <= 0.0 {
        return Err("Tukey HSD requires positive residual degrees of freedom".into());
    }
    let mean_square_within = analysis.ss_within / analysis.df_within;
    if mean_square_within <= 0.0 || !mean_square_within.is_finite() {
        return Err("Tukey HSD requires positive within-group variance".into());
    }
    let critical_value = studentized_range_quantile(confidence, groups.len(), analysis.df_within);
    let mut comparisons = Vec::new();
    for group_a in 0..groups.len() {
        for group_b in (group_a + 1)..groups.len() {
            let mean_difference = analysis.group_means[group_a] - analysis.group_means[group_b];
            let standard_error = (mean_square_within
                * 0.5
                * (1.0 / analysis.group_sizes[group_a] as f64
                    + 1.0 / analysis.group_sizes[group_b] as f64))
                .sqrt();
            let q_statistic = mean_difference.abs() / standard_error;
            let p_value = studentized_range_sf(q_statistic, groups.len(), analysis.df_within);
            comparisons.push(TukeyComparison {
                group_a,
                group_b,
                mean_difference,
                standard_error,
                q_statistic,
                p_value,
                confidence_lower: mean_difference - critical_value * standard_error,
                confidence_upper: mean_difference + critical_value * standard_error,
            });
        }
    }
    Ok(TukeyHsdResult {
        confidence_level: confidence,
        df_within: analysis.df_within,
        mean_square_within,
        critical_value,
        comparisons,
    })
}

pub fn correlation(x: &[f64], y: &[f64], method: &str) -> Result<CorrelationResult, String> {
    if x.len() != y.len() || x.len() < 2 {
        return Err("x and y must have same length and at least 2 observations".into());
    }
    let n = x.len();
    let corr = match method {
        "pearson" => pearson_correlation(x, y),
        "spearman" => spearman_correlation(x, y),
        _ => return Err("invalid correlation method".into()),
    };
    let t_stat = corr * ((n as f64 - 2.0) / (1.0 - corr.powi(2))).sqrt();
    let p_value = 2.0 * students_t_sf(t_stat.abs(), n as f64 - 2.0);
    Ok(CorrelationResult {
        correlation: corr,
        p_value,
        n,
    })
}

/// Chi-square test of independence on an r x c contingency table.
///
/// Distinct from a goodness-of-fit test, and the distinction is the degrees of
/// freedom. Goodness of fit compares k counts against k proportions fixed in
/// advance and has k - 1 of them. Here the expected counts are estimated from
/// the table's own margins, which uses up r - 1 and c - 1 more, leaving
/// (r - 1)(c - 1). Reaching for the goodness-of-fit entry point on a 2x2 table
/// gives df = 3 where the answer is 1.
///
/// `yates` applies the continuity correction, which R's `chisq.test` does by
/// default on 2x2 tables and never on larger ones.
pub fn chi_square_contingency(table: &[Vec<f64>], yates: bool) -> Result<ChiSquareResult, String> {
    let rows = table.len();
    if rows < 2 {
        return Err("contingency table needs at least 2 rows".into());
    }
    let cols = table[0].len();
    if cols < 2 {
        return Err("contingency table needs at least 2 columns".into());
    }
    if table.iter().any(|row| row.len() != cols) {
        return Err("contingency table rows must all have the same length".into());
    }
    if table.iter().flatten().any(|count| *count < 0.0) {
        return Err("contingency table counts cannot be negative".into());
    }

    let row_totals: Vec<f64> = table.iter().map(|row| row.iter().sum()).collect();
    let col_totals: Vec<f64> = (0..cols)
        .map(|j| table.iter().map(|row| row[j]).sum())
        .collect();
    let total: f64 = row_totals.iter().sum();
    if total <= 0.0 {
        return Err("contingency table is empty".into());
    }

    let mut expected = vec![vec![0.0; cols]; rows];
    let mut chi_sq = 0.0;
    // Yates applies only to 2x2, which is the only shape where the correction
    // was derived and the only one R applies it to.
    let apply_yates = yates && rows == 2 && cols == 2;
    for i in 0..rows {
        for j in 0..cols {
            let e = row_totals[i] * col_totals[j] / total;
            expected[i][j] = e;
            if e <= 0.0 {
                return Err(
                    "contingency table has a row or column of zeros, so an expected count is zero"
                        .into(),
                );
            }
            let mut deviation = (table[i][j] - e).abs();
            if apply_yates {
                // Never past zero: subtracting half from a deviation smaller
                // than half would move the statistic away from its own null.
                deviation = (deviation - 0.5).max(0.0);
            }
            chi_sq += deviation * deviation / e;
        }
    }

    let df = (rows - 1) * (cols - 1);
    Ok(ChiSquareResult {
        chi_square: chi_sq,
        p_value: chi_square_sf(chi_sq, df),
        df,
        expected,
    })
}

/// Breslow-Day homogeneity test for a common odds ratio, with Tarone's
/// efficient-score adjustment.
///
/// Each stratum is `[a, b, c, d]`, corresponding to `[[a, b], [c, d]]`.
/// Margins are treated as fixed. Expected exposed-case counts are obtained
/// from the quadratic equation under the Mantel-Haenszel common odds ratio.
/// The adjustment follows Tarone, "On heterogeneity tests based on efficient
/// scores", Biometrika 72(1), 1985, pp. 91-95.
pub fn breslow_day_test(strata: &[[f64; 4]]) -> Result<BreslowDayResult, String> {
    if strata.len() < 2 {
        return Err("Breslow-Day test needs at least two 2x2 strata".into());
    }
    if strata
        .iter()
        .flatten()
        .any(|count| !count.is_finite() || *count < 0.0)
    {
        return Err("Breslow-Day strata must contain finite non-negative counts".into());
    }

    let mut mh_numerator = 0.0;
    let mut mh_denominator = 0.0;
    for &[a, b, c, d] in strata {
        let total = a + b + c + d;
        let row_one = a + b;
        let row_two = c + d;
        let col_one = a + c;
        let col_two = b + d;
        if total <= 0.0 || row_one <= 0.0 || row_two <= 0.0 || col_one <= 0.0 || col_two <= 0.0 {
            return Err(
                "each Breslow-Day stratum must have positive row and column margins".into(),
            );
        }
        mh_numerator += a * d / total;
        mh_denominator += b * c / total;
    }
    if mh_numerator <= 0.0 || mh_denominator <= 0.0 {
        return Err("the Mantel-Haenszel common odds ratio is zero or undefined".into());
    }
    let common_odds_ratio = mh_numerator / mh_denominator;

    let mut expected_exposed_cases = Vec::with_capacity(strata.len());
    let mut variances = Vec::with_capacity(strata.len());
    let mut residual_sum = 0.0;
    let mut variance_sum = 0.0;
    let mut breslow_day_statistic = 0.0;

    for &[observed_a, b, c, d] in strata {
        let row_one = observed_a + b;
        let row_two = c + d;
        let col_one = observed_a + c;
        let total = row_one + row_two;
        let expected_a = if (common_odds_ratio - 1.0).abs() <= 1e-12 {
            row_one * col_one / total
        } else {
            let coefficient = common_odds_ratio * (row_one + col_one) + (row_two - col_one);
            let raw_discriminant = coefficient * coefficient
                - 4.0 * row_one * col_one * common_odds_ratio * (common_odds_ratio - 1.0);
            let scale = coefficient.abs().max(1.0).powi(2);
            if raw_discriminant < -1e-12 * scale {
                return Err("Breslow-Day fitted-count quadratic has no real solution".into());
            }
            (coefficient - raw_discriminant.max(0.0).sqrt()) / (2.0 * (common_odds_ratio - 1.0))
        };
        let expected_b = row_one - expected_a;
        let expected_c = col_one - expected_a;
        let expected_d = row_two - expected_c;
        if [expected_a, expected_b, expected_c, expected_d]
            .iter()
            .any(|cell| !cell.is_finite() || *cell <= 0.0)
        {
            return Err("Breslow-Day fitted table contains a non-positive cell".into());
        }
        let variance =
            1.0 / (1.0 / expected_a + 1.0 / expected_b + 1.0 / expected_c + 1.0 / expected_d);
        let residual = observed_a - expected_a;
        breslow_day_statistic += residual * residual / variance;
        residual_sum += residual;
        variance_sum += variance;
        expected_exposed_cases.push(expected_a);
        variances.push(variance);
    }

    let tarone_adjustment = residual_sum * residual_sum / variance_sum;
    let tarone_statistic = (breslow_day_statistic - tarone_adjustment).max(0.0);
    let df = strata.len() - 1;
    Ok(BreslowDayResult {
        common_odds_ratio,
        breslow_day_statistic,
        breslow_day_p_value: chi_square_sf(breslow_day_statistic, df),
        tarone_adjustment,
        tarone_statistic,
        tarone_p_value: chi_square_sf(tarone_statistic, df),
        df,
        expected_exposed_cases,
        variances,
    })
}

pub fn chi_square_test(table: &[Vec<f64>]) -> Result<ChiSquareResult, String> {
    if table.len() != 2 || table[0].len() != 2 {
        return Err("contingency table must be 2x2".into());
    }
    chi_square_contingency(table, false)
}

// ── Conditional odds ratio for a 2x2 table ───────────────────────────────────
//
// The cross-product ad/bc is the sample odds ratio, and it is what this module
// reported. R's `fisher.test` reports something else: the value of the odds
// ratio that maximises the likelihood of the observed table given its margins,
// under the noncentral hypergeometric distribution. Both are standard, they
// answer slightly different questions, and they do not agree -- on the Titanic
// 2x2 the sample ratio is 10.147 and the conditional MLE 10.1319. Anyone
// cross-checking against R finds the mismatch and has to work out which is
// wrong, so both are now reported, each under its own name.

/// The support of `a` given the margins, and the log weights over it.
///
/// Kept in logs because the binomial coefficients overflow long before the
/// probabilities become interesting.
fn noncentral_log_weights(row1: u64, row2: u64, col1: u64) -> (u64, Vec<f64>) {
    let lo = col1.saturating_sub(row2);
    let hi = row1.min(col1);
    // Each weight follows from the one before it. They are used only next to
    // one another, so the first can be anything.
    let mut weights = Vec::with_capacity((hi - lo + 1) as usize);
    let mut weight = 0.0;
    weights.push(weight);
    for k in lo..hi {
        weight += ((row1 - k) as f64).ln() + ((col1 - k) as f64).ln()
            - ((k + 1) as f64).ln()
            - ((row2 + k + 1 - col1) as f64).ln();
        weights.push(weight);
    }
    (lo, weights)
}

/// E[a | psi], the mean of the noncentral hypergeometric distribution.
fn noncentral_mean(lo: u64, log_weights: &[f64], log_psi: f64) -> f64 {
    let terms: Vec<f64> = log_weights
        .iter()
        .enumerate()
        .map(|(i, w)| w + (lo + i as u64) as f64 * log_psi)
        .collect();
    let peak = terms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !peak.is_finite() {
        return f64::NAN;
    }
    let mut total = 0.0;
    let mut weighted = 0.0;
    for (i, term) in terms.iter().enumerate() {
        let p = (term - peak).exp();
        total += p;
        weighted += p * (lo + i as u64) as f64;
    }
    weighted / total
}

/// P(a <= observed | psi) and P(a >= observed | psi).
fn noncentral_tails(lo: u64, log_weights: &[f64], log_psi: f64, observed: u64) -> (f64, f64) {
    let terms: Vec<f64> = log_weights
        .iter()
        .enumerate()
        .map(|(i, w)| w + (lo + i as u64) as f64 * log_psi)
        .collect();
    let peak = terms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut total = 0.0;
    let mut at_or_below = 0.0;
    let mut at_or_above = 0.0;
    for (i, term) in terms.iter().enumerate() {
        let p = (term - peak).exp();
        let k = lo + i as u64;
        total += p;
        if k <= observed {
            at_or_below += p;
        }
        if k >= observed {
            at_or_above += p;
        }
    }
    (at_or_below / total, at_or_above / total)
}

/// Solve a monotone function of log(psi) for the value where it hits `target`.
///
/// Bisection on the log scale rather than Newton: the odds ratio spans many
/// orders of magnitude, the functions here are monotone but not always
/// smoothly so at the ends of the support, and a hundred halvings of a
/// [-100, 100] bracket is exact to well past what a double can hold.
fn solve_log_psi(target: f64, increasing: bool, evaluate: impl Fn(f64) -> f64) -> f64 {
    let (mut low, mut high) = (-100.0_f64, 100.0_f64);
    for _ in 0..200 {
        let middle = 0.5 * (low + high);
        // Nothing lies between them any more.
        if middle <= low || middle >= high {
            break;
        }
        let value = evaluate(middle);
        let below = if increasing {
            value < target
        } else {
            value > target
        };
        if below {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

/// The conditional maximum likelihood odds ratio, as R's `fisher.test` reports.
///
/// It is the psi at which the observed count is the expected count. At either
/// end of the support no finite psi does that -- the likelihood is still
/// climbing -- and the answer is 0 or infinity, which is also what R gives.
pub fn conditional_odds_ratio(a: u64, b: u64, c: u64, d: u64) -> f64 {
    let (row1, row2, col1) = (a + b, c + d, a + c);
    let (lo, log_weights) = noncentral_log_weights(row1, row2, col1);
    let hi = lo + log_weights.len() as u64 - 1;
    if a == lo {
        return 0.0;
    }
    if a == hi {
        return f64::INFINITY;
    }
    solve_log_psi(a as f64, true, |log_psi| {
        noncentral_mean(lo, &log_weights, log_psi)
    })
    .exp()
}

/// The exact confidence interval for the conditional odds ratio.
///
/// Obtained by inverting the test, as R does: the bounds are the odds ratios at
/// which the observed table sits exactly at the tail probability. Not the same
/// interval as the Wald one on the log of the sample ratio, and not centred on
/// anything -- which is the point, since the sampling distribution is not
/// symmetric.
pub fn conditional_odds_ratio_interval(
    a: u64,
    b: u64,
    c: u64,
    d: u64,
    confidence: f64,
) -> (f64, f64) {
    let (row1, row2, col1) = (a + b, c + d, a + c);
    let (lo, log_weights) = noncentral_log_weights(row1, row2, col1);
    let hi = lo + log_weights.len() as u64 - 1;
    let alpha = (1.0 - confidence) / 2.0;

    // P(X >= a | psi) climbs from 0 to 1 as psi grows, so the lower bound is
    // where it first reaches alpha; P(X <= a | psi) falls the other way, and
    // the upper bound is where it drops to alpha.
    let lower = if a == lo {
        0.0
    } else {
        solve_log_psi(alpha, true, |log_psi| {
            noncentral_tails(lo, &log_weights, log_psi, a).1
        })
        .exp()
    };
    let upper = if a == hi {
        f64::INFINITY
    } else {
        solve_log_psi(alpha, false, |log_psi| {
            noncentral_tails(lo, &log_weights, log_psi, a).0
        })
        .exp()
    };
    (lower, upper)
}

pub fn fishers_exact_test(table: &[Vec<f64>]) -> Result<FishersResult, String> {
    fishers_exact_test_with_confidence(table, 0.95)
}

pub fn fishers_exact_test_with_confidence(
    table: &[Vec<f64>],
    confidence: f64,
) -> Result<FishersResult, String> {
    if table.len() != 2 || table[0].len() != 2 {
        return Err("contingency table must be 2x2".into());
    }
    if !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return Err("confidence must be between 0 and 1".into());
    }
    let a = table[0][0] as u64;
    let b = table[0][1] as u64;
    let c = table[1][0] as u64;
    let d = table[1][1] as u64;
    let odds_ratio = if b == 0 || c == 0 {
        if a == 0 || d == 0 {
            f64::NAN
        } else {
            f64::INFINITY
        }
    } else {
        (a as f64 * d as f64) / (b as f64 * c as f64)
    };
    let p_value = fishers_exact_p_value(a, b, c, d);
    let confidence_interval = odds_ratio_confidence_interval(a, b, c, d, confidence);
    Ok(FishersResult {
        odds_ratio,
        p_value,
        confidence_interval,
    })
}

pub fn descriptive_statistics(data: &[f64]) -> DescriptiveStats {
    if data.is_empty() {
        return DescriptiveStats {
            count: 0,
            mean: 0.0,
            median: 0.0,
            std_dev: 0.0,
            min: 0.0,
            max: 0.0,
            q25: 0.0,
            q75: 0.0,
        };
    }
    let count = data.len();
    let mean_val = mean(data);
    let mut sorted = data.to_vec();
    sorted.sort_by(|a, b| a.order(b));
    let median = if count.is_multiple_of(2) {
        (sorted[count / 2 - 1] + sorted[count / 2]) / 2.0
    } else {
        sorted[count / 2]
    };
    let q25 = sorted[(count as f64 * 0.25) as usize];
    let q75 = sorted[(count as f64 * 0.75) as usize];
    let std_dev = variance(data, mean_val).sqrt();
    DescriptiveStats {
        count,
        mean: mean_val,
        median,
        std_dev,
        min: *sorted.first().unwrap(),
        max: *sorted.last().unwrap(),
        q25,
        q75,
    }
}

// ── Regression ───────────────────────────────────────────────────────────────

pub fn linear_regression(x: &[f64], y: &[f64]) -> Result<LinearRegressionResult, String> {
    if x.len() != y.len() || x.len() < 2 {
        return Err("insufficient data for regression".into());
    }
    let n = x.len() as f64;
    let x_mean = mean(x);
    let y_mean = mean(y);
    let numerator: f64 = x
        .iter()
        .zip(y.iter())
        .map(|(&xi, &yi)| (xi - x_mean) * (yi - y_mean))
        .sum();
    let denominator: f64 = x.iter().map(|&xi| (xi - x_mean).powi(2)).sum();
    if denominator == 0.0 {
        return Err("no variance in x values".into());
    }

    let slope = numerator / denominator;
    let intercept = y_mean - slope * x_mean;
    let y_pred: Vec<f64> = x.iter().map(|&xi| slope * xi + intercept).collect();
    let ss_res: f64 = y
        .iter()
        .zip(&y_pred)
        .map(|(&yi, &yp)| (yi - yp).powi(2))
        .sum();
    let ss_tot: f64 = y.iter().map(|&yi| (yi - y_mean).powi(2)).sum();
    let r_squared = if ss_tot > 0.0 {
        1.0 - ss_res / ss_tot
    } else {
        0.0
    };
    let mse = ss_res / (n - 2.0);
    let se_slope = (mse / denominator).sqrt();
    let t_stat = slope / se_slope;
    let p_value = 2.0 * students_t_sf(t_stat.abs(), n - 2.0);
    Ok(LinearRegressionResult {
        slope,
        intercept,
        r_squared,
        p_value,
        std_error: se_slope,
    })
}

pub fn logistic_regression(x: &[f64], y: &[f64]) -> Result<LogisticRegressionResult, String> {
    if x.len() != y.len() || x.len() < 2 {
        return Err("insufficient data for logistic regression".into());
    }
    for &yi in y {
        if yi != 0.0 && yi != 1.0 {
            return Err("y values must be binary (0 or 1) for logistic regression".into());
        }
    }

    // Newton-Raphson on both coefficients together. Stepping each coefficient
    // by its own diagonal term ignores how strongly the intercept and slope
    // trade off, so it crept towards the maximum and met its stopping rule
    // early. The predictor is centred because that trade-off is what makes the
    // 2 by 2 system ill-conditioned; the intercept is shifted back afterwards.
    let n = x.len() as f64;
    let centre = x.iter().sum::<f64>() / n;
    let mut beta = [0.0f64; 2];
    let information = |beta: &[f64; 2]| {
        let mut gradient = [0.0f64; 2];
        let mut h = [0.0f64; 3];
        for (&xi, &yi) in x.iter().zip(y) {
            let z = xi - centre;
            let p = 1.0 / (1.0 + (-(beta[0] + beta[1] * z)).exp());
            let w = p * (1.0 - p);
            gradient[0] += yi - p;
            gradient[1] += (yi - p) * z;
            h[0] += w;
            h[1] += w * z;
            h[2] += w * z * z;
        }
        (gradient, h)
    };
    for _ in 0..100 {
        let (gradient, h) = information(&beta);
        let det = h[0] * h[2] - h[1] * h[1];
        if det.abs() <= 1e-300 {
            break;
        }
        let delta = [
            (h[2] * gradient[0] - h[1] * gradient[1]) / det,
            (h[0] * gradient[1] - h[1] * gradient[0]) / det,
        ];
        beta[0] += delta[0];
        beta[1] += delta[1];
        if delta[0].abs() < 1e-12 && delta[1].abs() < 1e-12 {
            break;
        }
    }

    let (_, h) = information(&beta);
    let det = h[0] * h[2] - h[1] * h[1];
    let slope = beta[1];
    let intercept = beta[0] - slope * centre;

    let mut log_likelihood = 0.0;
    for (&xi, &yi) in x.iter().zip(y) {
        // log(p) and log(1 - p) written so that a fitted probability of
        // exactly 0 or 1 contributes 0, not 0 * -infinity. Perfectly separated
        // data drives the fit there, and the log likelihood became NaN.
        let eta = intercept + slope * xi;
        let t = if yi == 1.0 { -eta } else { eta };
        log_likelihood -= t.max(0.0) + (-t.abs()).exp().ln_1p();
    }
    let aic = 2.0 * 2.0 - 2.0 * log_likelihood;

    // Covariance of (centred intercept, slope) is the inverse information; the
    // uncentred intercept is a0 - b * centre.
    let (standard_errors, p_values) = if det.abs() > 1e-300 {
        let var_a = h[2] / det;
        let var_b = h[0] / det;
        let cov_ab = -h[1] / det;
        let var_intercept = var_a - 2.0 * centre * cov_ab + centre * centre * var_b;
        let se0 = var_intercept.max(0.0).sqrt();
        let se1 = var_b.max(0.0).sqrt();
        let z0 = if se0 > 0.0 { intercept / se0 } else { 0.0 };
        let z1 = if se1 > 0.0 { slope / se1 } else { 0.0 };
        (
            vec![se0, se1],
            vec![2.0 * normal_sf(z0.abs()), 2.0 * normal_sf(z1.abs())],
        )
    } else {
        (vec![f64::NAN; 2], vec![f64::NAN; 2])
    };
    Ok(LogisticRegressionResult {
        coefficients: vec![intercept, slope],
        standard_errors,
        p_values,
        log_likelihood,
        aic,
    })
}

// ── Non-parametric Tests ─────────────────────────────────────────────────────

pub fn wilcoxon_signed_rank_test(
    group_a: &[f64],
    group_b: &[f64],
    alternative: &str,
) -> Result<WilcoxonResult, String> {
    if group_a.len() != group_b.len() {
        return Err("paired test requires equal group sizes".into());
    }
    let n = group_a.len();
    if n < 1 {
        return Err("insufficient data for paired test".into());
    }

    let differences: Vec<f64> = group_a
        .iter()
        .zip(group_b.iter())
        .map(|(&a, &b)| a - b)
        .filter(|&d| d != 0.0)
        .collect();
    if differences.is_empty() {
        return Ok(WilcoxonResult {
            statistic: 0.0,
            p_value: 1.0,
            n_pairs: n,
        });
    }

    let mut abs_diffs: Vec<(f64, usize)> = differences
        .iter()
        .enumerate()
        .map(|(i, &d)| (d.abs(), i))
        .collect();
    abs_diffs.sort_by(|a, b| a.0.order(&b.0));
    let mut ranks = vec![0.0; differences.len()];
    let mut i = 0;
    while i < abs_diffs.len() {
        let mut j = i;
        while j < abs_diffs.len() && (abs_diffs[j].0 - abs_diffs[i].0).abs() < 1e-10 {
            j += 1;
        }
        let avg_rank = (i + j + 1) as f64 / 2.0;
        for k in i..j {
            ranks[abs_diffs[k].1] = avg_rank;
        }
        i = j;
    }

    let signed_ranks: Vec<f64> = differences
        .iter()
        .zip(&ranks)
        .map(|(&d, &r)| if d > 0.0 { r } else { -r })
        .collect();
    let w_positive: f64 = signed_ranks.iter().filter(|&&r| r > 0.0).sum();
    let w_negative: f64 = signed_ranks
        .iter()
        .filter(|&&r| r < 0.0)
        .map(|r| r.abs())
        .sum();
    let w_stat = w_positive.min(w_negative);
    let nd = differences.len() as f64;
    let mean_w = nd * (nd + 1.0) / 4.0;
    let var_w = nd * (nd + 1.0) * (2.0 * nd + 1.0) / 24.0;
    let z = (w_stat - mean_w) / var_w.sqrt();

    let p_value = match alternative {
        "two_sided" => 2.0 * normal_sf(z.abs()),
        "less" => normal_cdf(z),
        "greater" => normal_sf(z),
        _ => return Err("invalid alternative hypothesis".into()),
    };
    Ok(WilcoxonResult {
        statistic: w_stat,
        p_value,
        n_pairs: n,
    })
}

/// Paired Wilcoxon signed-rank test with an explicit inference backend.
///
/// `exact = true` uses the finite null distribution and therefore requires
/// distinct, non-zero absolute differences. The normal backend applies the
/// standard tie correction; `continuity` moves the statistic half a rank
/// toward its null mean. Differences are defined as `group_a - group_b`.
pub fn paired_wilcoxon_signed_rank_test(
    group_a: &[f64],
    group_b: &[f64],
    alternative: &str,
    exact: bool,
    continuity: bool,
) -> Result<PairedWilcoxonResult, String> {
    if group_a.len() != group_b.len() {
        return Err("paired Wilcoxon test requires equal group sizes".into());
    }
    if group_a.is_empty() {
        return Err("paired Wilcoxon test requires at least one pair".into());
    }
    if group_a
        .iter()
        .chain(group_b.iter())
        .any(|value| !value.is_finite())
    {
        return Err("paired Wilcoxon test requires finite values".into());
    }
    if !matches!(alternative, "two_sided" | "less" | "greater") {
        return Err("invalid alternative hypothesis".into());
    }
    if exact && continuity {
        return Err("continuity correction applies only to the normal method".into());
    }

    let differences: Vec<f64> = group_a
        .iter()
        .zip(group_b.iter())
        .map(|(&a, &b)| a - b)
        .filter(|difference| *difference != 0.0)
        .collect();
    let has_zero_differences = differences.len() != group_a.len();
    if differences.is_empty() {
        if exact {
            return Err("exact paired Wilcoxon test is undefined with zero differences".into());
        }
        return Ok(PairedWilcoxonResult {
            statistic: 0.0,
            w_positive: 0.0,
            w_negative: 0.0,
            p_value: 1.0,
            n_pairs: group_a.len(),
            n_nonzero: 0,
            rank_biserial: 0.0,
            has_ties: false,
            has_zero_differences,
        });
    }

    let mut ordered: Vec<(f64, usize)> = differences
        .iter()
        .enumerate()
        .map(|(index, difference)| (difference.abs(), index))
        .collect();
    ordered.sort_by(|left, right| left.0.total_cmp(&right.0));
    let mut ranks = vec![0.0; differences.len()];
    let mut tie_sizes = Vec::new();
    let mut start = 0;
    while start < ordered.len() {
        let mut end = start + 1;
        while end < ordered.len() && ordered[end].0 == ordered[start].0 {
            end += 1;
        }
        let average_rank = (start + end + 1) as f64 / 2.0;
        for item in &ordered[start..end] {
            ranks[item.1] = average_rank;
        }
        if end - start > 1 {
            tie_sizes.push(end - start);
        }
        start = end;
    }
    let has_ties = !tie_sizes.is_empty();
    if exact && (has_ties || has_zero_differences) {
        return Err(
            "exact paired Wilcoxon test requires distinct, non-zero absolute differences; use method='normal'"
                .into(),
        );
    }
    if exact && differences.len() > 50 {
        return Err("exact paired Wilcoxon test supports at most 50 non-zero pairs".into());
    }

    let w_positive: f64 = differences
        .iter()
        .zip(ranks.iter())
        .filter_map(|(difference, rank)| (*difference > 0.0).then_some(*rank))
        .sum();
    let total_rank: f64 = ranks.iter().sum();
    let w_negative = total_rank - w_positive;
    let rank_biserial = if total_rank > 0.0 {
        (w_positive - w_negative) / total_rank
    } else {
        0.0
    };

    let p_value = if exact {
        let total_rank_integer = differences.len() * (differences.len() + 1) / 2;
        let observed = w_positive.round() as usize;
        let mut counts = vec![0_u128; total_rank_integer + 1];
        counts[0] = 1;
        let mut reachable = 0;
        for rank in 1..=differences.len() {
            for sum in (0..=reachable).rev() {
                counts[sum + rank] = counts[sum + rank].saturating_add(counts[sum]);
            }
            reachable += rank;
        }
        let outcomes = 2_f64.powi(differences.len() as i32);
        let lower = counts[..=observed]
            .iter()
            .map(|count| *count as f64)
            .sum::<f64>()
            / outcomes;
        let upper = counts[observed..]
            .iter()
            .map(|count| *count as f64)
            .sum::<f64>()
            / outcomes;
        match alternative {
            "two_sided" => (2.0 * lower.min(upper)).min(1.0),
            "less" => lower,
            "greater" => upper,
            _ => unreachable!(),
        }
    } else {
        let n = differences.len() as f64;
        let mean = n * (n + 1.0) / 4.0;
        let tie_term: f64 = tie_sizes
            .iter()
            .map(|size| {
                let size = *size as f64;
                size.powi(3) - size
            })
            .sum();
        let variance = n * (n + 1.0) * (2.0 * n + 1.0) / 24.0 - tie_term / 48.0;
        if variance <= 0.0 {
            1.0
        } else {
            let correction = if continuity {
                match alternative {
                    "two_sided" => 0.5 * (w_positive - mean).signum(),
                    "less" => -0.5,
                    "greater" => 0.5,
                    _ => unreachable!(),
                }
            } else {
                0.0
            };
            let z = (w_positive - mean - correction) / variance.sqrt();
            match alternative {
                "two_sided" => (2.0 * normal_sf(z.abs())).min(1.0),
                "less" => normal_cdf(z),
                "greater" => normal_sf(z),
                _ => unreachable!(),
            }
        }
    };

    Ok(PairedWilcoxonResult {
        statistic: w_positive,
        w_positive,
        w_negative,
        p_value,
        n_pairs: group_a.len(),
        n_nonzero: differences.len(),
        rank_biserial,
        has_ties,
        has_zero_differences,
    })
}

pub fn kruskal_wallis_test(groups: &[Vec<f64>]) -> Result<KruskalWallisResult, String> {
    if groups.len() < 2 {
        return Err("Kruskal-Wallis requires at least 2 groups".into());
    }
    let mut all_values: Vec<(f64, usize)> = Vec::new();
    for (gi, group) in groups.iter().enumerate() {
        if group.is_empty() {
            return Err("Kruskal-Wallis groups cannot be empty".into());
        }
        for &v in group {
            if !v.is_finite() {
                return Err("Kruskal-Wallis groups must contain only finite values".into());
            }
            all_values.push((v, gi));
        }
    }
    if all_values.is_empty() {
        return Err("no data in groups".into());
    }

    all_values.sort_by(|a, b| a.0.order(&b.0));
    let mut ranks = vec![0.0; all_values.len()];
    let mut tie_sum = 0.0;
    let mut i = 0;
    while i < all_values.len() {
        let mut j = i;
        while j < all_values.len() && (all_values[j].0 - all_values[i].0).abs() < 1e-10 {
            j += 1;
        }
        let avg_rank = (i + j + 1) as f64 / 2.0;
        let tie_size = (j - i) as f64;
        tie_sum += tie_size.powi(3) - tie_size;
        for rank in &mut ranks[i..j] {
            *rank = avg_rank;
        }
        i = j;
    }

    let mut group_ranks = vec![0.0; groups.len()];
    let mut group_sizes = vec![0usize; groups.len()];
    for ((_, gi), &rank) in all_values.iter().zip(&ranks) {
        group_ranks[*gi] += rank;
        group_sizes[*gi] += 1;
    }

    let n = all_values.len() as f64;
    let mean_rank = (n + 1.0) / 2.0;
    let uncorrected_h = (12.0 / (n * (n + 1.0)))
        * group_ranks
            .iter()
            .zip(&group_sizes)
            .map(|(&r, &size)| (r - size as f64 * mean_rank).powi(2) / size as f64)
            .sum::<f64>();
    let tie_correction = 1.0 - tie_sum / (n.powi(3) - n);
    if tie_correction <= 0.0 {
        return Err("Kruskal-Wallis is undefined when every observation is tied".into());
    }
    let h_stat = uncorrected_h / tie_correction;
    let df = groups.len() - 1;
    let p_value = chi_square_sf(h_stat, df);
    // Epsilon squared as Tomczak & Tomczak (2014) give it: H / ((n^2 - 1) /
    // (n + 1)) = H / (n - 1). It lies in [0, 1]. The form used before,
    // (H - k + 1) / (n - k), is the eta squared of rstatix's
    // kruskal_effsize and goes below zero when H < k - 1; it is still
    // reported, as eta_squared_h.
    let n = all_values.len() as f64;
    let k = groups.len() as f64;
    let epsilon_squared = if n > 1.0 {
        h_stat / (n - 1.0)
    } else {
        f64::NAN
    };
    let eta_squared_h = if n > k {
        (h_stat - k + 1.0) / (n - k)
    } else {
        f64::NAN
    };
    Ok(KruskalWallisResult {
        h_statistic: h_stat,
        p_value,
        df,
        group_ranks,
        tie_correction,
        epsilon_squared,
        eta_squared_h,
        total_n: all_values.len(),
    })
}

// ── Multivariate Analysis ────────────────────────────────────────────────────

/// Eigenvalues and eigenvectors of a real symmetric matrix, by cyclic Jacobi
/// rotations, which converge for every symmetric matrix, repeated eigenvalues
/// included. Only the upper triangle is read, and its entries must be finite:
/// callers check, since a NaN would stop the rotations and come back as an
/// eigenvalue.
///
/// Eigenvalues come largest first, and `vectors[k]` is the unit eigenvector
/// of `values[k]`. An eigenvector's sign is arbitrary, so each is turned to
/// make its components sum to a positive number (or, when they sum to about
/// zero, to make its largest component positive). That keeps results the same
/// from run to run.
// Rows p and q of `a` are updated together, which reads best by index.
#[allow(clippy::needless_range_loop)]
pub fn symmetric_eigen(matrix: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = matrix.len();
    let mut a: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| if j >= i { matrix[i][j] } else { matrix[j][i] })
                .collect()
        })
        .collect();
    let mut v: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();

    let scale: f64 = a.iter().flatten().map(|x| x * x).sum::<f64>().sqrt();
    if scale > 0.0 {
        for _sweep in 0..100 {
            let off: f64 = (0..n)
                .flat_map(|i| ((i + 1)..n).map(move |j| (i, j)))
                .map(|(i, j)| a[i][j] * a[i][j])
                .sum::<f64>()
                .sqrt();
            if off <= 1e-15 * scale {
                break;
            }
            for p in 0..n {
                for q in (p + 1)..n {
                    let apq = a[p][q];
                    if apq.abs() <= f64::MIN_POSITIVE {
                        continue;
                    }
                    // The rotation that zeroes a[p][q] (Numerical Recipes, 11.1).
                    let (app, aqq) = (a[p][p], a[q][q]);
                    let theta = (aqq - app) / (2.0 * apq);
                    let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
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
                    // The new diagonal, written directly as Numerical Recipes
                    // does: rounding in the rotation leaves [[2, 1], [1, 2]]
                    // with 2.9999999999999996 where this gives 3.
                    a[p][p] = app - t * apq;
                    a[q][q] = aqq + t * apq;
                    a[p][q] = 0.0;
                    a[q][p] = 0.0;
                    for row in v.iter_mut() {
                        let (vkp, vkq) = (row[p], row[q]);
                        row[p] = c * vkp - s * vkq;
                        row[q] = s * vkp + c * vkq;
                    }
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
    let values = order.iter().map(|&k| a[k][k]).collect();
    let vectors = order
        .iter()
        .map(|&k| {
            let mut column: Vec<f64> = v.iter().map(|row| row[k]).collect();
            set_sign(&mut column);
            column
        })
        .collect();
    (values, vectors)
}

/// How to choose each component's sign, which the data leave open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcaSign {
    /// BioLang's own: its loadings sum to a positive number.
    Sum,
    /// Its largest loading positive, as scikit-learn 1.5 and later.
    Loading,
    /// Its largest score positive, as scikit-learn before 1.5.
    Score,
}

impl PcaSign {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "sum" => Some(Self::Sum),
            "loading" => Some(Self::Loading),
            "score" => Some(Self::Score),
            _ => None,
        }
    }
}

/// Turn each component of `result` by `rule`: its loadings and its scores
/// together, so the analysis stays the same.
pub fn orient_components(result: &mut PcaResult, rule: PcaSign) {
    // The entry largest in size, the first of equals, as numpy's argmax.
    let largest = |values: &mut dyn Iterator<Item = f64>| {
        values.fold(0.0_f64, |m, x| if x.abs() > m.abs() { x } else { m })
    };
    for c in 0..result.components.len() {
        let pick = match rule {
            PcaSign::Sum => continue,
            PcaSign::Loading => largest(&mut result.components[c].iter().copied()),
            PcaSign::Score => largest(&mut result.transformed_data.iter().map(|row| row[c])),
        };
        if pick < 0.0 {
            for x in &mut result.components[c] {
                *x = -*x;
            }
            for row in &mut result.transformed_data {
                row[c] = -row[c];
            }
        }
    }
}

/// An eigenvector's sign is arbitrary. This makes its entries sum to a
/// positive number or, when they sum to about zero, its largest one positive.
fn set_sign(column: &mut [f64]) {
    let sum: f64 = column.iter().sum();
    let flip = if sum.abs() > 1e-8 {
        sum < 0.0
    } else {
        let largest = column
            .iter()
            .copied()
            .fold(0.0_f64, |m, x| if x.abs() > m.abs() { x } else { m });
        largest < 0.0
    };
    if flip {
        for x in column {
            *x = -*x;
        }
    }
}

/// Principal components of `matrix` (a row for each sample), as R's `prcomp`
/// finds them: centred, not scaled, and exact also when two components explain
/// nearly the same share. The components are the eigenvectors of the features'
/// covariance. With more features than samples, as in a table of genes, they
/// are found through the samples' own cross product, which is much smaller.
pub fn principal_component_analysis(
    matrix: &[Vec<f64>],
    n_components: usize,
) -> Result<PcaResult, String> {
    if matrix.is_empty() || matrix[0].is_empty() {
        return Err("empty data matrix".into());
    }
    let n_samples = matrix.len();
    let n_features = matrix[0].len();
    if let Some(row) = matrix.iter().position(|row| row.len() != n_features) {
        return Err(format!(
            "PCA needs rows of one length: the first has {n_features} values, row {} has {}",
            row + 1,
            matrix[row].len()
        ));
    }
    if matrix.iter().flatten().any(|x| !x.is_finite()) {
        return Err("PCA needs finite values; the data has NaN or infinity".into());
    }
    let n_comp = n_components.min(n_features);

    let mut mean = vec![0.0; n_features];
    for row in matrix {
        for (sum, &v) in mean.iter_mut().zip(row) {
            *sum += v;
        }
    }
    for m in &mut mean {
        *m /= n_samples as f64;
    }
    let centered: Vec<Vec<f64>> = matrix
        .iter()
        .map(|row| row.iter().zip(&mean).map(|(&v, m)| v - m).collect())
        .collect();

    // The share of each component is of the total variance, over every
    // feature, not just of the components asked for: R's prcomp and
    // scikit-learn report it so.
    let denom = (n_samples - 1).max(1) as f64;
    let total_var = centered.iter().flatten().map(|x| x * x).sum::<f64>() / denom;
    if !total_var.is_finite() {
        return Err("PCA needs smaller values; their squares are too large to add".into());
    }

    let wide = n_samples < n_features;
    let side = n_samples.min(n_features);
    let wanted = n_comp.min(side);
    let (values, vectors) = if side <= PCA_WHOLE {
        symmetric_eigen(&cross_product(&centered, wide))
    } else {
        leading_eigen(&centered, wide, wanted)
    };

    // A covariance can't have negative eigenvalues; any below zero are
    // rounding error, as is anything this small beside the largest.
    let smallest = values.first().copied().unwrap_or(0.0) * side as f64 * 1e-15;
    let mut explained_variance = Vec::with_capacity(n_comp);
    let mut components: Vec<Vec<f64>> = Vec::with_capacity(n_comp);
    for (value, vector) in values.into_iter().zip(vectors).take(wanted) {
        if value <= smallest {
            break;
        }
        let mut component = if wide {
            combine_rows(&centered, &vector)
        } else {
            vector
        };
        if take_off(&mut component, &components) == 0.0 {
            break;
        }
        set_sign(&mut component);
        explained_variance.push(value / denom);
        components.push(component);
    }
    // Components that explain nothing: any directions across the others.
    let mut feature = 0;
    while components.len() < n_comp {
        let mut component = vec![0.0; n_features];
        component[feature] = 1.0;
        feature += 1;
        if take_off(&mut component, &components) > 1e-6 {
            set_sign(&mut component);
            explained_variance.push(0.0);
            components.push(component);
        }
    }

    let explained_variance_ratio = explained_variance
        .iter()
        .map(|&e| if total_var > 0.0 { e / total_var } else { 0.0 })
        .collect();
    let transformed_data = centered
        .iter()
        .map(|row| components.iter().map(|c| inner(row, c)).collect())
        .collect();
    Ok(PcaResult {
        explained_variance,
        explained_variance_ratio,
        components,
        transformed_data,
        mean,
    })
}

/// The largest cross product that is solved whole, for all its eigenvectors.
const PCA_WHOLE: usize = 200;

fn inner(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `x`'s rows added together, each `weights` times.
fn combine_rows(x: &[Vec<f64>], weights: &[f64]) -> Vec<f64> {
    let mut sum = vec![0.0; x[0].len()];
    for (row, w) in x.iter().zip(weights) {
        for (s, v) in sum.iter_mut().zip(row) {
            *s += w * v;
        }
    }
    sum
}

/// Makes `vector` a unit vector at right angles to the unit vectors `others`.
/// Gives the share of its length that was left, or 0 if there was none.
fn take_off(vector: &mut [f64], others: &[Vec<f64>]) -> f64 {
    let before = inner(vector, vector).sqrt();
    // Twice: the first pass leaves rounding error behind.
    for _ in 0..2 {
        for other in others {
            let along = inner(vector, other);
            for (v, o) in vector.iter_mut().zip(other) {
                *v -= along * o;
            }
        }
    }
    let length = inner(vector, vector).sqrt();
    if length <= before * 1e-12 {
        return 0.0;
    }
    for v in vector.iter_mut() {
        *v /= length;
    }
    length / before
}

/// X'X or, for a wide X, XX'. Only the upper triangle is filled.
#[allow(clippy::needless_range_loop)]
fn cross_product(x: &[Vec<f64>], wide: bool) -> Vec<Vec<f64>> {
    let side = if wide { x.len() } else { x[0].len() };
    let mut cross = vec![vec![0.0; side]; side];
    if wide {
        for i in 0..side {
            for j in i..side {
                cross[i][j] = inner(&x[i], &x[j]);
            }
        }
    } else {
        for row in x {
            for i in 0..side {
                for j in i..side {
                    cross[i][j] += row[i] * row[j];
                }
            }
        }
    }
    cross
}

/// Eigenvalues, largest first, and eigenvectors of the symmetric matrix with
/// `diagonal` and, beside it, `beside`, by the implicit QL method. With
/// `last_only` each vector is only its last entry, which is much quicker.
fn tridiagonal_eigen(
    diagonal: &[f64],
    beside: &[f64],
    last_only: bool,
) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = diagonal.len();
    let mut d = diagonal.to_vec();
    let mut e = beside[..n].to_vec();
    e[n - 1] = 0.0;
    let mut vectors: Vec<Vec<f64>> = (0..n)
        .map(|k| {
            if last_only {
                vec![if k + 1 == n { 1.0 } else { 0.0 }]
            } else {
                (0..n).map(|i| if i == k { 1.0 } else { 0.0 }).collect()
            }
        })
        .collect();
    for low in 0..n {
        // A few rounds each are enough; the limit only guards against a hang.
        for _ in 0..200 {
            let high = (low..n - 1)
                .find(|&i| e[i].abs() <= f64::EPSILON * (d[i].abs() + d[i + 1].abs()))
                .unwrap_or(n - 1);
            if high == low {
                break;
            }
            let shift = (d[low + 1] - d[low]) / (2.0 * e[low]);
            let root = shift.hypot(1.0);
            let mut g = d[high] - d[low] + e[low] / (shift + root.copysign(shift));
            let (mut sine, mut cosine, mut moved) = (1.0, 1.0, 0.0);
            let mut split = false;
            for i in (low..high).rev() {
                let f = sine * e[i];
                let b = cosine * e[i];
                let length = f.hypot(g);
                e[i + 1] = length;
                if length == 0.0 {
                    d[i + 1] -= moved;
                    e[high] = 0.0;
                    split = true;
                    break;
                }
                sine = f / length;
                cosine = g / length;
                g = d[i + 1] - moved;
                let turn = (d[i] - g) * sine + 2.0 * cosine * b;
                moved = sine * turn;
                d[i + 1] = g + moved;
                g = cosine * turn - b;
                let (left, right) = vectors.split_at_mut(i + 1);
                for (x, y) in left[i].iter_mut().zip(right[0].iter_mut()) {
                    let was = *y;
                    *y = sine * *x + cosine * was;
                    *x = cosine * *x - sine * was;
                }
            }
            if split {
                continue;
            }
            d[low] -= moved;
            e[low] = g;
            e[high] = 0.0;
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| d[j].total_cmp(&d[i]));
    (
        order.iter().map(|&k| d[k]).collect(),
        order
            .iter()
            .map(|&k| std::mem::take(&mut vectors[k]))
            .collect(),
    )
}

/// The `wanted` largest eigenvalues of X'X (XX' for a wide X) and their
/// vectors, by the Lanczos method with every step kept at right angles to all
/// earlier ones. It only multiplies by X, so a large table stays quick, and it
/// goes on until the vectors have settled.
fn leading_eigen(x: &[Vec<f64>], wide: bool, wanted: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
    let side = if wide { x.len() } else { x[0].len() };
    let apply = |v: &[f64]| -> Vec<f64> {
        if wide {
            let y = combine_rows(x, v);
            x.iter().map(|row| inner(row, &y)).collect()
        } else {
            let y: Vec<f64> = x.iter().map(|row| inner(row, v)).collect();
            combine_rows(x, &y)
        }
    };
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = || -> Vec<f64> {
        (0..side)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5
            })
            .collect()
    };

    let mut basis: Vec<Vec<f64>> = Vec::new();
    let (mut diagonal, mut beside): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut next = random();
    take_off(&mut next, &basis);
    let mut check = (2 * wanted + 30).min(side);
    loop {
        let mut w = apply(&next);
        let size = inner(&w, &w).sqrt();
        diagonal.push(inner(&next, &w));
        basis.push(next);
        let left = take_off(&mut w, &basis);
        let mut link = left * size;
        if left == 0.0 && basis.len() < side {
            // Nothing new in this direction: go on from another one.
            link = 0.0;
            loop {
                w = random();
                if take_off(&mut w, &basis) > 0.0 {
                    break;
                }
            }
        }
        beside.push(link);
        next = w;

        let m = basis.len();
        if m < check {
            continue;
        }
        // How much a vector can still change is told by its last entry alone.
        let (values, last) = tridiagonal_eigen(&diagonal, &beside, true);
        let settled = last
            .iter()
            .take(wanted)
            .all(|v| (link * v[0]).abs() <= 1e-11 * values[0].abs());
        if m == side || settled {
            let (values, vectors) = tridiagonal_eigen(&diagonal, &beside, false);
            let found = vectors
                .iter()
                .take(wanted)
                .map(|v| combine_rows(&basis, v))
                .collect();
            return (values[..wanted].to_vec(), found);
        }
        check = (m + wanted / 2 + 10).min(side);
    }
}

pub fn factor_analysis(
    matrix: &[Vec<f64>],
    n_factors: usize,
) -> Result<FactorAnalysisResult, String> {
    if matrix.is_empty() || matrix[0].is_empty() {
        return Err("empty data matrix".into());
    }
    let n_variables = matrix[0].len();
    let pca = principal_component_analysis(matrix, n_factors)?;

    let loadings: Vec<Vec<f64>> = (0..n_variables)
        .map(|var_idx| {
            (0..n_factors.min(pca.components.len()))
                .map(|f| {
                    let ev = pca
                        .components
                        .get(f)
                        .and_then(|c| c.get(var_idx))
                        .copied()
                        .unwrap_or(0.0);
                    let eigenval = pca.explained_variance.get(f).copied().unwrap_or(0.0);
                    ev * eigenval.sqrt()
                })
                .collect()
        })
        .collect();

    let communalities: Vec<f64> = loadings
        .iter()
        .map(|row| row.iter().map(|l| l * l).sum::<f64>().min(1.0))
        .collect();
    let uniqueness: Vec<f64> = communalities.iter().map(|c| (1.0 - c).max(0.0)).collect();
    Ok(FactorAnalysisResult {
        loadings,
        communalities,
        uniqueness,
        factor_scores: pca.transformed_data,
    })
}

// ── Time Series ──────────────────────────────────────────────────────────────

pub fn arima_forecast(
    time_series: &[f64],
    p: usize,
    d: usize,
    q: usize,
) -> Result<ArimaResult, String> {
    if time_series.len() < p.max(q) + d + 2 {
        return Err("insufficient data for ARIMA".into());
    }

    let mut diffed = time_series.to_vec();
    for _ in 0..d {
        let prev = diffed.clone();
        diffed = prev.windows(2).map(|w| w[1] - w[0]).collect();
    }

    let n = diffed.len();
    let mean_d = diffed.iter().sum::<f64>() / n as f64;
    let centered: Vec<f64> = diffed.iter().map(|&x| x - mean_d).collect();

    let ar_order = p.max(1);
    let mut ar_coeffs = vec![0.0; ar_order];

    if ar_order > 0 && n > ar_order {
        let var: f64 = centered.iter().map(|x| x * x).sum::<f64>() / n as f64;
        if var > 1e-15 {
            let mut acf = vec![0.0; ar_order + 1];
            for lag in 0..=ar_order {
                let mut s = 0.0;
                for i in lag..n {
                    s += centered[i] * centered[i - lag];
                }
                acf[lag] = s / n as f64;
            }
            let mut a = vec![0.0; ar_order];
            let mut e = acf[0];
            for m in 0..ar_order {
                let mut lambda = acf[m + 1];
                for j in 0..m {
                    lambda -= a[j] * acf[m - j];
                }
                if e.abs() < 1e-15 {
                    break;
                }
                let k = lambda / e;
                let mut new_a = a.clone();
                new_a[m] = k;
                for j in 0..m {
                    new_a[j] = a[j] - k * a[m - 1 - j];
                }
                a = new_a;
                e *= 1.0 - k * k;
            }
            ar_coeffs = a;
        }
    }

    let mut residuals = vec![0.0; n];
    for i in ar_order..n {
        let mut pred = mean_d;
        for j in 0..ar_order {
            pred += ar_coeffs[j] * centered[i - 1 - j];
        }
        residuals[i] = diffed[i] - pred;
    }

    let ma_order = q.min(n.saturating_sub(ar_order + 1));
    let mut ma_coeffs = vec![0.0; ma_order];
    if ma_order > 0 {
        let res_var: f64 =
            residuals[ar_order..].iter().map(|r| r * r).sum::<f64>() / (n - ar_order).max(1) as f64;
        if res_var > 1e-15 {
            for lag in 1..=ma_order {
                let mut s = 0.0;
                for i in (ar_order + lag)..n {
                    s += residuals[i] * residuals[i - lag];
                }
                ma_coeffs[lag - 1] = s / ((n - ar_order - lag).max(1) as f64 * res_var);
            }
        }
    }

    let n_forecast = 5;
    let mut extended = centered.clone();
    let mut ext_resid = residuals.clone();
    for _ in 0..n_forecast {
        let mut pred = mean_d;
        let m = extended.len();
        for j in 0..ar_order.min(m) {
            pred += ar_coeffs[j] * extended[m - 1 - j];
        }
        for j in 0..ma_order.min(ext_resid.len()) {
            pred += ma_coeffs[j] * ext_resid[ext_resid.len() - 1 - j];
        }
        extended.push(pred);
        ext_resid.push(0.0);
    }

    let mut forecasts: Vec<f64> = extended[n..].iter().map(|&x| x + mean_d).collect();
    for _ in 0..d {
        let mut prev = *time_series.last().unwrap();
        for f in &mut forecasts {
            prev += *f;
            *f = prev;
        }
    }

    let ss_res: f64 = residuals[ar_order..].iter().map(|r| r * r).sum();
    let n_eff = (n - ar_order) as f64;
    let k_params = (p + q + 1) as f64;
    let sigma2 = ss_res / n_eff.max(1.0);
    let ll = -0.5 * n_eff * (2.0 * std::f64::consts::PI * sigma2).ln()
        - ss_res / (2.0 * sigma2.max(1e-15));
    let aic = -2.0 * ll + 2.0 * k_params;
    let bic = -2.0 * ll + k_params * n_eff.ln();

    Ok(ArimaResult {
        forecasts,
        residuals,
        aic,
        bic,
    })
}

pub fn time_series_forecast(time_series: &[f64], steps: usize) -> Result<ForecastResult, String> {
    if time_series.is_empty() {
        return Err("empty time series".into());
    }
    let alpha = 0.3;
    let mut level = time_series[0];
    for &value in &time_series[1..] {
        level = alpha * value + (1.0 - alpha) * level;
    }
    let forecasts = vec![level; steps];
    let confidence_intervals = forecasts.iter().map(|&f| (f * 0.9, f * 1.1)).collect();
    Ok(ForecastResult {
        forecasts,
        confidence_intervals,
        method: "Exponential Smoothing".to_string(),
    })
}

// ── Multiple Testing Corrections ─────────────────────────────────────────────

pub fn benjamini_hochberg_correction(p_values: &[f64], alpha: f64) -> MultipleTestingResult {
    let mut indexed_p: Vec<(f64, usize)> =
        p_values.iter().enumerate().map(|(i, &p)| (p, i)).collect();
    indexed_p.sort_by(|a, b| a.0.order(&b.0));
    let m = p_values.len() as f64;
    let mut adjusted = vec![0.0; p_values.len()];
    // Compute raw BH values (p * m / rank) and enforce the step-up monotonicity:
    // adjusted p-values must be non-decreasing in rank, so sweep from the largest
    // rank down, carrying a running minimum. Without this, tied p-values diverge
    // and a smaller raw p can receive a larger adjusted p than a larger one.
    let mut running_min = 1.0_f64;
    for (rank, (p_value, original_idx)) in indexed_p.iter().enumerate().rev() {
        let rank_f = (rank + 1) as f64;
        let raw = (p_value * m / rank_f).min(1.0);
        running_min = running_min.min(raw);
        adjusted[*original_idx] = running_min;
    }
    let rejected: Vec<usize> = indexed_p
        .iter()
        .filter(|(_, idx)| adjusted[*idx] <= alpha)
        .map(|(_, idx)| *idx)
        .collect();
    MultipleTestingResult {
        adjusted_p_values: adjusted,
        rejected,
        threshold: alpha,
    }
}

pub fn bonferroni_correction(p_values: &[f64]) -> MultipleTestingResult {
    let m = p_values.len() as f64;
    let adjusted_p_values: Vec<f64> = p_values.iter().map(|&p| (p * m).min(1.0)).collect();
    let rejected: Vec<usize> = adjusted_p_values
        .iter()
        .enumerate()
        .filter(|(_, &p)| p <= 0.05)
        .map(|(i, _)| i)
        .collect();
    MultipleTestingResult {
        adjusted_p_values,
        rejected,
        threshold: 0.05,
    }
}

pub fn holm_bonferroni_correction(p_values: &[f64]) -> MultipleTestingResult {
    let mut indexed_p: Vec<(f64, usize)> =
        p_values.iter().enumerate().map(|(i, &p)| (p, i)).collect();
    indexed_p.sort_by(|a, b| a.0.order(&b.0));
    let m = p_values.len() as f64;
    let mut adjusted = vec![0.0; p_values.len()];
    let mut running_max = 0.0_f64;
    for (rank, (p_value, original_idx)) in indexed_p.iter().enumerate() {
        let rank_f = (rank + 1) as f64;
        let raw_adjusted = (p_value * (m - rank_f + 1.0)).min(1.0);
        // Holm adjusted p-values must be monotone in sorted-p order. Without
        // the cumulative maximum, tied or closely spaced p-values can receive
        // a smaller adjusted value at a later rank (for example 0.03, 0.02).
        running_max = running_max.max(raw_adjusted);
        adjusted[*original_idx] = running_max;
    }
    let rejected = indexed_p
        .iter()
        .filter(|(_, original_idx)| adjusted[*original_idx] <= 0.05)
        .map(|(_, original_idx)| *original_idx)
        .collect();
    MultipleTestingResult {
        adjusted_p_values: adjusted,
        rejected,
        threshold: 0.05,
    }
}

pub fn kendall_tau(x: &[f64], y: &[f64]) -> Result<CorrelationResult, String> {
    kendall_tau_alternative(x, y, "two.sided")
}

/// Kendall's tau-b with its large-sample p-value for `alternative`
/// "two.sided", "greater" (positive association) or "less".
pub fn kendall_tau_alternative(
    x: &[f64],
    y: &[f64],
    alternative: &str,
) -> Result<CorrelationResult, String> {
    if x.len() != y.len() || x.len() < 2 {
        return Err("x and y must have same length and at least 2 observations".into());
    }
    let n = x.len();
    let mut concordant = 0i64;
    let mut discordant = 0i64;
    for i in 0..n {
        for j in (i + 1)..n {
            let x_diff = x[i] - x[j];
            let y_diff = y[i] - y[j];
            let product = x_diff * y_diff;
            if product > 0.0 {
                concordant += 1;
            } else if product < 0.0 {
                discordant += 1;
            }
        }
    }
    // Tau-b, and the variance of S corrected for ties (Kendall 1970), which is
    // what R's cor.test(method = "kendall", exact = FALSE) and SciPy's
    // kendalltau report. Dividing by all pairs (tau-a) and using the no-ties
    // variance understated tau and overstated p whenever either side had ties;
    // without ties the two agree.
    let tie_groups = |values: &[f64]| -> Vec<f64> {
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.order(b));
        let mut groups = Vec::new();
        let mut run = 1.0;
        for pair in sorted.windows(2) {
            if pair[0] == pair[1] {
                run += 1.0;
            } else {
                if run > 1.0 {
                    groups.push(run);
                }
                run = 1.0;
            }
        }
        if run > 1.0 {
            groups.push(run);
        }
        groups
    };
    let (ties_x, ties_y) = (tie_groups(x), tie_groups(y));
    let nf = n as f64;
    let n0 = nf * (nf - 1.0) / 2.0;
    let pairs = |t: &[f64]| t.iter().map(|t| t * (t - 1.0) / 2.0).sum::<f64>();
    let (n1, n2) = (pairs(&ties_x), pairs(&ties_y));
    let s = (concordant - discordant) as f64;
    let denominator = ((n0 - n1) * (n0 - n2)).sqrt();
    let tau = if denominator > 0.0 {
        s / denominator
    } else {
        f64::NAN
    };
    let sum = |t: &[f64], f: &dyn Fn(f64) -> f64| t.iter().map(|&t| f(t)).sum::<f64>();
    let v0 = nf * (nf - 1.0) * (2.0 * nf + 5.0);
    let vt = sum(&ties_x, &|t| t * (t - 1.0) * (2.0 * t + 5.0));
    let vu = sum(&ties_y, &|t| t * (t - 1.0) * (2.0 * t + 5.0));
    let v1 = sum(&ties_x, &|t| t * (t - 1.0)) * sum(&ties_y, &|t| t * (t - 1.0));
    let v2 =
        sum(&ties_x, &|t| t * (t - 1.0) * (t - 2.0)) * sum(&ties_y, &|t| t * (t - 1.0) * (t - 2.0));
    let mut var_s = (v0 - vt - vu) / 18.0 + v1 / (2.0 * nf * (nf - 1.0));
    if n > 2 {
        var_s += v2 / (9.0 * nf * (nf - 1.0) * (nf - 2.0));
    }
    let p_value = if var_s > 0.0 {
        let z = s / var_s.sqrt();
        match alternative {
            "greater" => normal_sf(z),
            "less" => normal_sf(-z),
            _ => (2.0 * normal_sf(z.abs())).min(1.0),
        }
    } else {
        f64::NAN
    };
    Ok(CorrelationResult {
        correlation: tau,
        p_value,
        n,
    })
}

pub fn kolmogorov_smirnov(sample1: &[f64], sample2: &[f64]) -> Result<KsTestResult, String> {
    if sample1.is_empty() || sample2.is_empty() {
        return Err("samples must be non-empty".into());
    }
    let n1 = sample1.len();
    let n2 = sample2.len();
    let mut sorted1 = sample1.to_vec();
    let mut sorted2 = sample2.to_vec();
    sorted1.sort_by(|a, b| a.order(b));
    sorted2.sort_by(|a, b| a.order(b));

    let mut d_max: f64 = 0.0;
    let mut i = 0usize;
    let mut j = 0usize;
    while i < n1 || j < n2 {
        let v1 = if i < n1 { sorted1[i] } else { f64::INFINITY };
        let v2 = if j < n2 { sorted2[j] } else { f64::INFINITY };
        // Step past every copy of the next value in both samples before
        // measuring. Stepping one copy at a time measured the gap partway
        // through a run of equal values, which overstated the statistic.
        let v = v1.min(v2);
        while i < n1 && sorted1[i] == v {
            i += 1;
        }
        while j < n2 && sorted2[j] == v {
            j += 1;
        }
        let f1 = i as f64 / n1 as f64;
        let f2 = j as f64 / n2 as f64;
        let d = (f1 - f2).abs();
        if d > d_max {
            d_max = d;
        }
    }

    // Exact for small samples, as in R's ks.test; otherwise the limiting
    // Kolmogorov distribution. The limiting form was used for every sample
    // before, with a small-sample correction that put p at 0.007 for two
    // samples of ten whose exact value is 0.012.
    let p_value = if n1 * n2 < 10_000 {
        // Count the paths of the two empirical distributions that never
        // separate by as much as the observed statistic. Within a run of
        // equal values the order is arbitrary, so the distance is only
        // checked where a run ends.
        let mut pooled: Vec<f64> = sorted1.iter().chain(sorted2.iter()).copied().collect();
        pooled.sort_by(|a, b| a.order(b));
        let total = n1 + n2;
        let run_ends = |k: usize| k == total || (k > 0 && pooled[k - 1] != pooled[k]);
        let (mf, nf) = (n1 as f64, n2 as f64);
        let q = (0.5 + (d_max * mf * nf - 1e-7).floor()) / (mf * nf);
        let mut u = vec![0.0f64; n2 + 1];
        u[0] = 1.0;
        for j in 1..=n2 {
            u[j] = if j as f64 / nf > q && run_ends(j) {
                0.0
            } else {
                u[j - 1]
            };
        }
        for i in 1..=n1 {
            let w = i as f64 / (i + n2) as f64;
            u[0] = if i as f64 / mf > q && run_ends(i) {
                0.0
            } else {
                w * u[0]
            };
            for j in 1..=n2 {
                u[j] = if (i as f64 / mf - j as f64 / nf).abs() > q && run_ends(i + j) {
                    0.0
                } else {
                    w * u[j] + u[j - 1]
                };
            }
        }
        (1.0 - u[n2]).clamp(0.0, 1.0)
    } else {
        let lambda = ((n1 * n2) as f64 / (n1 + n2) as f64).sqrt() * d_max;
        let mut tail = 0.0;
        for k in 1..=100 {
            let term = (-2.0 * (k as f64 * lambda).powi(2)).exp();
            if k % 2 == 0 {
                tail -= term;
            } else {
                tail += term;
            }
            if term.abs() < 1e-15 {
                break;
            }
        }
        (2.0 * tail).clamp(0.0, 1.0)
    };
    Ok(KsTestResult {
        statistic: d_max,
        p_value,
        n1,
        n2,
    })
}

pub fn kaplan_meier(times: &[f64], events: &[bool]) -> Result<KaplanMeierResult, String> {
    kaplan_meier_with_interval(times, events, "plain")
}

/// Kaplan-Meier with a chosen 95% interval: "plain" (survival plus or minus
/// z standard errors), "log" (R's default) or "log-log". The last two keep
/// the limits inside 0 to 1 without clipping.
pub fn kaplan_meier_with_interval(
    times: &[f64],
    events: &[bool],
    interval: &str,
) -> Result<KaplanMeierResult, String> {
    if !matches!(interval, "plain" | "log" | "log-log") {
        return Err(format!(
            "unknown interval '{interval}'; expected \"plain\", \"log\" or \"log-log\""
        ));
    }
    if times.len() != events.len() || times.is_empty() {
        return Err("times and events must have same non-zero length".into());
    }
    let mut data: Vec<(f64, bool)> = times
        .iter()
        .zip(events.iter())
        .map(|(&t, &e)| (t, e))
        .collect();
    data.sort_by(|a, b| a.0.order(&b.0));

    let mut result_times = Vec::new();
    let mut survival = Vec::new();
    let mut ci_lower = Vec::new();
    let mut ci_upper = Vec::new();
    let mut at_risk_vec = Vec::new();
    let mut n_at_risk = data.len();
    let mut s = 1.0;
    let mut var_sum = 0.0; // Greenwood's formula

    let mut i = 0;
    while i < data.len() {
        let t = data[i].0;
        let mut d = 0usize; // events at this time
        let mut c = 0usize; // censored at this time
        while i < data.len() && (data[i].0 - t).abs() < 1e-10 {
            if data[i].1 {
                d += 1;
            } else {
                c += 1;
            }
            i += 1;
        }
        if d > 0 {
            let n = n_at_risk as f64;
            let d_f = d as f64;
            s *= 1.0 - d_f / n;
            if n > d_f {
                var_sum += d_f / (n * (n - d_f));
            }
            let se = s * var_sum.sqrt();
            let z = normal_quantile(0.975);
            result_times.push(t);
            survival.push(s);
            // Standard error of log(S), from Greenwood's sum.
            let log_se = var_sum.sqrt();
            let (lower, upper) = if s <= 0.0 {
                // Once the curve reaches zero the log-scale intervals are
                // undefined (log of zero), so they are reported as NaN, as
                // R reports NA. The plain interval collapses to zero.
                if interval == "plain" {
                    (0.0, 0.0)
                } else {
                    (f64::NAN, f64::NAN)
                }
            } else {
                match interval {
                    "log" => (s * (-z * log_se).exp(), (s * (z * log_se).exp()).min(1.0)),
                    "log-log" if s < 1.0 => {
                        let shift = z * log_se / s.ln();
                        let centre = (-s.ln()).ln();
                        (
                            (-(centre - shift).exp()).exp(),
                            (-(centre + shift).exp()).exp(),
                        )
                    }
                    "log-log" => (1.0, 1.0),
                    _ => ((s - z * se).max(0.0), (s + z * se).min(1.0)),
                }
            };
            ci_lower.push(lower);
            ci_upper.push(upper);
            at_risk_vec.push(n_at_risk);
        }
        n_at_risk -= d + c;
    }

    Ok(KaplanMeierResult {
        times: result_times,
        survival,
        ci_lower,
        ci_upper,
        at_risk: at_risk_vec,
    })
}

fn invert_square_matrix(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = matrix.len();
    if n == 0 || matrix.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut augmented = (0..n)
        .map(|row| {
            let mut values = Vec::with_capacity(2 * n);
            values.extend_from_slice(&matrix[row]);
            values.extend((0..n).map(|column| if row == column { 1.0 } else { 0.0 }));
            values
        })
        .collect::<Vec<_>>();
    for column in 0..n {
        let pivot_row = (column..n).max_by(|left, right| {
            augmented[*left][column]
                .abs()
                .total_cmp(&augmented[*right][column].abs())
        })?;
        if augmented[pivot_row][column].abs() <= 1e-14 {
            return None;
        }
        augmented.swap(column, pivot_row);
        let pivot = augmented[column][column];
        for value in &mut augmented[column] {
            *value /= pivot;
        }
        for row in 0..n {
            if row == column {
                continue;
            }
            let factor = augmented[row][column];
            for entry in 0..(2 * n) {
                augmented[row][entry] -= factor * augmented[column][entry];
            }
        }
    }
    Some(augmented.into_iter().map(|row| row[n..].to_vec()).collect())
}

/// How `cox_ph` treats events at the same time. With few of them the two agree;
/// with many, Efron's is nearer to the exact likelihood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoxTies {
    Breslow,
    Efron,
}

/// The gradient and the information matrix of the Cox partial likelihood.
///
/// `order` lists the subjects from the latest time to the earliest, so that the
/// sums over those still at risk only grow. They are kept relative to the
/// largest `eta` among them, which keeps `exp` from overflowing.
fn cox_score(
    time: &[f64],
    event: &[bool],
    rows: &[Vec<f64>],
    order: &[usize],
    beta: &[f64],
    ties: CoxTies,
) -> (Vec<f64>, Vec<Vec<f64>>) {
    let p = beta.len();
    let eta: Vec<f64> = rows
        .iter()
        .map(|row| row.iter().zip(beta).map(|(x, b)| x * b).sum())
        .collect();
    let mut gradient = vec![0.0; p];
    let mut information = vec![vec![0.0; p]; p];
    let mut highest = f64::NEG_INFINITY;
    let (mut sum, mut sum_x, mut sum_xx) = (0.0, vec![0.0; p], vec![vec![0.0; p]; p]);
    let mut from = 0;
    while from < order.len() {
        let now = time[order[from]];
        let until = from
            + order[from..]
                .iter()
                .take_while(|&&i| time[i] == now)
                .count();
        let tied = &order[from..until];
        let top = tied.iter().map(|&i| eta[i]).fold(highest, f64::max);
        if top > highest {
            let shrink = (highest - top).exp();
            sum *= shrink;
            for k in 0..p {
                sum_x[k] *= shrink;
                sum_xx[k].iter_mut().for_each(|value| *value *= shrink);
            }
            highest = top;
        }
        // The same sums over the subjects whose event this is.
        let mut events = 0usize;
        let (mut died, mut died_x, mut died_xx) = (0.0, vec![0.0; p], vec![vec![0.0; p]; p]);
        for &i in tied {
            let weight = (eta[i] - highest).exp();
            let x = &rows[i];
            sum += weight;
            for k in 0..p {
                sum_x[k] += weight * x[k];
                for l in 0..p {
                    sum_xx[k][l] += weight * x[k] * x[l];
                }
            }
            if event[i] {
                events += 1;
                died += weight;
                for k in 0..p {
                    gradient[k] += x[k];
                    died_x[k] += weight * x[k];
                    for l in 0..p {
                        died_xx[k][l] += weight * x[k] * x[l];
                    }
                }
            }
        }
        for nth in 0..events {
            // Efron (1977): of the subjects with an event now, the nth has a
            // share of those before it already gone.
            let gone = match ties {
                CoxTies::Breslow => 0.0,
                CoxTies::Efron => nth as f64 / events as f64,
            };
            let total = sum - gone * died;
            let mean: Vec<f64> = (0..p)
                .map(|k| (sum_x[k] - gone * died_x[k]) / total)
                .collect();
            for k in 0..p {
                gradient[k] -= mean[k];
                for l in 0..p {
                    information[k][l] +=
                        (sum_xx[k][l] - gone * died_xx[k][l]) / total - mean[k] * mean[l];
                }
            }
        }
        from = until;
    }
    (gradient, information)
}

pub fn cox_ph(
    time: &[f64],
    event: &[bool],
    covariates: &[Vec<f64>],
    ties: CoxTies,
) -> Result<CoxPhResult, String> {
    if time.len() != event.len() || time.is_empty() {
        return Err("time and event must have same non-zero length".into());
    }
    let n = time.len();
    let p = if covariates.is_empty() {
        0
    } else {
        covariates[0].len()
    };
    if p == 0 {
        return Err("at least one covariate required".into());
    }
    for cov in covariates {
        if cov.len() != p {
            return Err("all covariate vectors must have same length".into());
        }
    }
    if covariates.len() != n {
        return Err("number of covariate rows must match number of observations".into());
    }

    // Centre the model matrix to keep exp(x beta) numerically stable. The Cox
    // partial likelihood is invariant to this column-wise shift.
    let means = (0..p)
        .map(|column| covariates.iter().map(|row| row[column]).sum::<f64>() / n as f64)
        .collect::<Vec<_>>();
    let model_covariates = covariates
        .iter()
        .map(|row| {
            row.iter()
                .zip(&means)
                .map(|(value, mean)| value - mean)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();

    // Full multivariable Newton-Raphson.
    let mut beta = vec![0.0; p];
    let max_iter = 50;
    let tol = 1e-8;

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| time[b].order(&time[a]));

    for _ in 0..max_iter {
        let (gradient, information) =
            cox_score(time, event, &model_covariates, &order, &beta, ties);
        let covariance = invert_square_matrix(&information)
            .ok_or_else(|| "Cox information matrix is singular".to_string())?;
        let delta = covariance
            .iter()
            .map(|row| row.iter().zip(&gradient).map(|(a, b)| a * b).sum::<f64>())
            .collect::<Vec<_>>();
        let max_change = delta.iter().map(|value| value.abs()).fold(0.0, f64::max);
        for k in 0..p {
            beta[k] += delta[k];
        }
        if max_change < tol {
            break;
        }
    }

    let hazard_ratios: Vec<f64> = beta.iter().map(|&b| b.exp()).collect();

    // Standard errors from diagonal of information matrix
    let mut se = vec![0.0; p];
    let (_, information) = cox_score(time, event, &model_covariates, &order, &beta, ties);
    let covariance = invert_square_matrix(&information)
        .ok_or_else(|| "fitted Cox information matrix is singular".to_string())?;
    for k in 0..p {
        se[k] = covariance[k][k].max(0.0).sqrt();
    }

    let p_values: Vec<f64> = beta
        .iter()
        .zip(&se)
        .map(|(&b, &s)| {
            if s.is_nan() || s == 0.0 {
                f64::NAN
            } else {
                2.0 * normal_sf((b / s).abs())
            }
        })
        .collect();

    // Concordance index (Harrell's C). A pair is comparable when the subject
    // with the shorter time had the event. Two subjects given the same
    // predicted risk count as half concordant, as in R's
    // `survival::concordance`; counting them as wrong put any model with a
    // tied predictor, such as a single yes/no covariate, below one half.
    let eta: Vec<f64> = covariates
        .iter()
        .map(|row| (0..p).map(|k| beta[k] * row[k]).sum())
        .collect();
    let mut concordant = 0.0f64;
    let mut total = 0u64;
    for i in 0..n {
        if !event[i] {
            continue;
        }
        for j in 0..n {
            // A subject still being followed at the moment i has the event
            // outlived i, whether they left later or were censored then.
            if time[j] > time[i] || (time[j] == time[i] && !event[j]) {
                total += 1;
                if eta[i] > eta[j] {
                    concordant += 1.0;
                } else if eta[i] == eta[j] {
                    concordant += 0.5;
                }
            }
        }
    }
    let concordance = if total > 0 {
        concordant / total as f64
    } else {
        0.5
    };

    Ok(CoxPhResult {
        coefficients: beta,
        standard_errors: se,
        hazard_ratios,
        p_values,
        concordance,
    })
}

pub fn multiple_linear_regression(
    y: &[f64],
    x_matrix: &[Vec<f64>],
) -> Result<MultipleRegressionResult, String> {
    linear_model(y, x_matrix, true)
}

/// Least squares on the columns of `x_matrix`, with an intercept before them
/// or without one. Without one R squared and F compare the fit with nought
/// instead of the mean, as R's summary.lm does.
pub fn linear_model(
    y: &[f64],
    x_matrix: &[Vec<f64>],
    intercept: bool,
) -> Result<MultipleRegressionResult, String> {
    let n = y.len();
    if n < 3 || x_matrix.len() != n {
        return Err("insufficient data for multiple regression".into());
    }
    let p = x_matrix[0].len(); // number of predictors (without intercept)
    let k = p + usize::from(intercept);
    if n <= k {
        return Err("need more observations than predictors".into());
    }

    // Solve via Householder QR decomposition with column scaling and column
    // pivoting (the same numerical strategy used by LAPACK `dgeqp3` and R's
    // `lm()`). Forming the normal equations X'X squares the condition number,
    // which destroys accuracy on collinear or high-degree polynomial problems
    // such as NIST StRD Longley, Wampler, and Filip.
    //
    // Store design matrix column-major: cols[0] = intercept (all 1s),
    // cols[j+1][i] = x_matrix[i][j]. Without an intercept they start at 0.
    let mut cols: Vec<Vec<f64>> = Vec::with_capacity(k);
    if intercept {
        cols.push(vec![1.0; n]);
    }
    for j in 0..p {
        cols.push((0..n).map(|i| x_matrix[i][j]).collect());
    }

    // Scale each column to unit Euclidean norm so predictors of wildly
    // different magnitudes (e.g. 1 vs x^10) are equilibrated before QR.
    let mut scales = vec![1.0; k];
    for j in 0..k {
        let norm = neumaier_sum(cols[j].iter().map(|&v| v * v)).sqrt();
        if norm == 0.0 {
            return Err("singular matrix — collinear predictors".into());
        }
        scales[j] = norm;
        for v in &mut cols[j] {
            *v /= norm;
        }
    }

    let mut perm: Vec<usize> = (0..k).collect();
    let mut qty: Vec<f64> = y.to_vec();

    for col in 0..k {
        // Column pivoting: choose remaining column with largest remaining L2 norm.
        let mut best_col = col;
        let mut best_norm2 = -1.0;
        for c in col..k {
            let norm2 = neumaier_sum(cols[c][col..n].iter().map(|&v| v * v));
            if norm2 > best_norm2 {
                best_norm2 = norm2;
                best_col = c;
            }
        }
        cols.swap(col, best_col);
        perm.swap(col, best_col);

        let norm = best_norm2.sqrt();
        if norm == 0.0 {
            return Err("singular matrix — collinear predictors".into());
        }

        // Householder vector v for cols[col][col..n]
        let x0 = cols[col][col];
        let sign = if x0 >= 0.0 { 1.0 } else { -1.0 };
        let r_diag = -sign * norm;
        let v0 = x0 - r_diag;
        let mut v = vec![0.0; n - col];
        v[0] = v0;
        for i in 1..(n - col) {
            v[i] = cols[col][col + i];
        }
        let v_norm2 = neumaier_sum(v.iter().map(|&x| x * x));
        if v_norm2 == 0.0 {
            continue;
        }
        let beta_h = 2.0 / v_norm2;

        // Apply reflection to pivot column (diagonal becomes r_diag, below becomes 0)
        cols[col][col] = r_diag;
        for i in (col + 1)..n {
            cols[col][i] = 0.0;
        }

        // Apply reflection to remaining columns
        for c in (col + 1)..k {
            let dot = neumaier_sum((0..(n - col)).map(|i| v[i] * cols[c][col + i]));
            let factor = beta_h * dot;
            for i in 0..(n - col) {
                cols[c][col + i] -= factor * v[i];
            }
        }

        // Apply reflection to rhs y -> Q^T y
        let dot_y = neumaier_sum((0..(n - col)).map(|i| v[i] * qty[col + i]));
        let factor_y = beta_h * dot_y;
        for i in 0..(n - col) {
            qty[col + i] -= factor_y * v[i];
        }
    }

    // Rank deficiency check relative to largest diagonal entry of R
    let max_diag = cols[0][0].abs();
    for col in 0..k {
        if cols[col][col].abs() <= 1e-13 * max_diag {
            return Err("singular matrix — collinear predictors".into());
        }
    }

    // Back-substitution for scaled, pivoted coefficients: R * b_piv = qty[0..k]
    let mut b_piv = vec![0.0; k];
    for i in (0..k).rev() {
        let mut acc = qty[i];
        for j in (i + 1)..k {
            acc -= cols[j][i] * b_piv[j];
        }
        b_piv[i] = acc / cols[i][i];
    }

    // Un-pivot and un-scale to original predictor ordering
    let mut coefficients = vec![0.0; k];
    for j in 0..k {
        let orig = perm[j];
        coefficients[orig] = b_piv[j] / scales[orig];
    }

    // Residual sum of squares from the orthogonal tail of Q^T y (exact to
    // machine precision without subtracting two large sums of squares).
    let ss_res = neumaier_sum(qty[k..n].iter().map(|&r| r * r));
    let y_mean = mean(y);
    let ss_tot_raw = neumaier_sum(y.iter().map(|&yi| (yi - y_mean).powi(2)));
    let y_corr = neumaier_sum(y.iter().map(|&yi| yi - y_mean));
    let ss_tot = if intercept {
        non_negative(ss_tot_raw - (y_corr * y_corr) / n as f64)
    } else {
        neumaier_sum(y.iter().map(|&yi| yi * yi))
    };

    let r_squared = if ss_tot > 0.0 {
        (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let adj_r_squared =
        1.0 - (1.0 - r_squared) * (n - usize::from(intercept)) as f64 / (n - k) as f64;
    let mse = ss_res / (n - k) as f64;

    // Compute R^{-1} directly from upper-triangular R (no X'X formation).
    // Column `col` of R^{-1} solves R * w = e_col.
    let mut r_inv = vec![vec![0.0; k]; k]; // r_inv[row][col]
    for col in 0..k {
        r_inv[col][col] = 1.0 / cols[col][col];
        for row in (0..col).rev() {
            let mut acc = 0.0;
            for m in (row + 1)..=col {
                acc -= cols[m][row] * r_inv[m][col];
            }
            r_inv[row][col] = acc / cols[row][row];
        }
    }

    // diag((X'X)^{-1})_orig = (1 / scale_orig^2) * ||row `piv` of R^{-1}||_2^2
    let mut std_errors = vec![0.0; k];
    for piv in 0..k {
        let orig = perm[piv];
        let row_norm2 = neumaier_sum(r_inv[piv][piv..k].iter().map(|&v| v * v));
        let var_beta = mse * row_norm2 / (scales[orig] * scales[orig]);
        std_errors[orig] = non_negative(var_beta).sqrt();
    }

    let t_values: Vec<f64> = coefficients
        .iter()
        .zip(&std_errors)
        .map(|(&b, &se)| if se > 0.0 { b / se } else { 0.0 })
        .collect();
    let p_values: Vec<f64> = t_values
        .iter()
        .map(|&t| 2.0 * students_t_sf(t.abs(), (n - k) as f64))
        .collect();

    let f_statistic = if p > 0 && mse > 0.0 {
        non_negative(ss_tot - ss_res) / p as f64 / mse
    } else if p > 0 && ss_tot > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };
    let f_p_value = f_distribution_sf(f_statistic, p as f64, (n - k) as f64);

    Ok(MultipleRegressionResult {
        coefficients,
        std_errors,
        t_values,
        p_values,
        r_squared,
        adj_r_squared,
        f_statistic,
        f_p_value,
    })
}

// ── K-Means Clustering ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct KMeansResult {
    pub clusters: Vec<usize>,
    pub centroids: Vec<Vec<f64>>,
    pub iterations: usize,
    pub inertia: f64,
}

/// K-means clustering using Lloyd's algorithm with k-means++ initialization.
pub fn kmeans(data: &[Vec<f64>], k: usize, max_iter: usize) -> Result<KMeansResult, String> {
    let n = data.len();
    if n == 0 {
        return Err("empty data".into());
    }
    if k == 0 || k > n {
        return Err(format!("k must be in [1, {n}]"));
    }
    let d = data[0].len();
    if d == 0 {
        return Err("zero-dimensional data".into());
    }

    let mut centroids = Vec::with_capacity(k);
    let first = data
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            let na: f64 = a.iter().map(|x| x * x).sum();
            let nb: f64 = b.iter().map(|x| x * x).sum();
            na.order(&nb)
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    centroids.push(data[first].clone());

    for _ in 1..k {
        let dists: Vec<f64> = data
            .iter()
            .map(|p| {
                centroids
                    .iter()
                    .map(|c| euclidean_dist_sq(p, c))
                    .fold(f64::MAX, f64::min)
            })
            .collect();
        let total: f64 = dists.iter().sum();
        if total == 0.0 {
            centroids.push(data[0].clone());
            continue;
        }
        let idx = dists
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.order(b))
            .map(|(i, _)| i)
            .unwrap_or(0);
        centroids.push(data[idx].clone());
    }

    let mut assignments = vec![0usize; n];
    let mut iterations = 0;

    for _ in 0..max_iter {
        iterations += 1;
        let mut changed = false;
        for i in 0..n {
            let nearest = centroids
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    euclidean_dist_sq(&data[i], a).order(&euclidean_dist_sq(&data[i], b))
                })
                .map(|(j, _)| j)
                .unwrap_or(0);
            if assignments[i] != nearest {
                assignments[i] = nearest;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        for j in 0..k {
            let mut new_centroid = vec![0.0; d];
            let mut count = 0usize;
            for i in 0..n {
                if assignments[i] == j {
                    for dim in 0..d {
                        new_centroid[dim] += data[i][dim];
                    }
                    count += 1;
                }
            }
            if count > 0 {
                for dim in 0..d {
                    new_centroid[dim] /= count as f64;
                }
                centroids[j] = new_centroid;
            }
        }
    }

    let inertia: f64 = (0..n)
        .map(|i| euclidean_dist_sq(&data[i], &centroids[assignments[i]]))
        .sum();

    Ok(KMeansResult {
        clusters: assignments,
        centroids,
        iterations,
        inertia,
    })
}

fn euclidean_dist_sq(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

// ── Distribution Functions ──────────────────────────────────────────────────

/// Normal PDF: φ(x) = (1/√(2π)) * exp(-x²/2)
pub fn normal_pdf(x: f64) -> f64 {
    (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// The tail of Stirling's series: ln Γ(x) - ((x - ½) ln x - x + ½ ln 2π).
pub(crate) fn stirling_tail(x: f64) -> f64 {
    let r = 1.0 / (x * x);
    (1.0 / 12.0
        - r * (1.0 / 360.0
            - r * (1.0 / 1260.0 - r * (1.0 / 1680.0 - r * (1.0 / 1188.0 - r * 691.0 / 360360.0)))))
        / x
}

/// The natural logarithm of Γ(x) for x > 0, to the last digits.
pub fn ln_gamma(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = x;
    let mut product = 1.0;
    while y < 10.0 {
        product *= y;
        y += 1.0;
    }
    (y - 0.5) * y.ln() - y + 0.5 * (2.0 * std::f64::consts::PI).ln() + stirling_tail(y)
        - product.ln()
}

/// Binomial coefficient: C(n, k)
pub fn binomial_coeff(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    (ln_gamma(n as f64 + 1.0) - ln_gamma(k as f64 + 1.0) - ln_gamma((n - k) as f64 + 1.0)).exp()
}

/// What Stirling's approximation of ln n! leaves out.
fn stirling_error(n: f64) -> f64 {
    if n < 10.0 {
        ln_gamma(n + 1.0) - (n + 0.5) * n.ln() + n - 0.5 * (2.0 * std::f64::consts::PI).ln()
    } else {
        stirling_tail(n)
    }
}

/// x ln(x/m) + m - x, without losing the digits when x is close to m.
fn deviance_part(x: f64, m: f64) -> f64 {
    if (x - m).abs() >= 0.1 * (x + m) {
        return x * (x / m).ln() + m - x;
    }
    let v = (x - m) / (x + m);
    let mut sum = (x - m) * v;
    let mut term = 2.0 * x * v;
    for j in 1..1000 {
        term *= v * v;
        let next = sum + term / (2 * j + 1) as f64;
        if next == sum {
            break;
        }
        sum = next;
    }
    sum
}

/// Binomial PMF: P(X = k) = C(n,k) * p^k * (1-p)^(n-k)
///
/// By the saddle-point expansion of Loader (2000), "Fast and accurate
/// computation of binomial probabilities". Multiplying the three factors
/// gives infinity or NaN past about a thousand trials, where C(n,k) no
/// longer fits.
pub fn binomial_pmf(k: u64, n: u64, p: f64) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if k > n {
        return 0.0;
    }
    if p == 0.0 || p == 1.0 {
        return if (p == 0.0 && k == 0) || (p == 1.0 && k == n) {
            1.0
        } else {
            0.0
        };
    }
    let (trials, hits, misses) = (n as f64, k as f64, (n - k) as f64);
    if k == 0 {
        return (trials * (-p).ln_1p()).exp();
    }
    if k == n {
        return (trials * p.ln()).exp();
    }
    let log = stirling_error(trials)
        - stirling_error(hits)
        - stirling_error(misses)
        - deviance_part(hits, trials * p)
        - deviance_part(misses, trials * (1.0 - p));
    log.exp() * (trials / (2.0 * std::f64::consts::PI * hits * misses)).sqrt()
}

/// Binomial CDF: P(X <= k)
pub fn binom_cdf(k: u64, n: u64, p: f64) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if k >= n {
        return 1.0;
    }
    regularized_incomplete_beta(1.0 - p, (n - k) as f64, k as f64 + 1.0)
}

/// Poisson PMF: P(X = k) = λ^k * e^(-λ) / k!
pub fn poisson_pmf_exact(k: u64, lambda: f64) -> f64 {
    if lambda <= 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    if k == 0 {
        return (-lambda).exp();
    }
    let k = k as f64;
    (-stirling_error(k) - deviance_part(k, lambda)).exp() / (2.0 * std::f64::consts::PI * k).sqrt()
}

/// Poisson CDF: P(X <= k)
pub fn poisson_cdf_exact(k: u64, lambda: f64) -> f64 {
    if lambda <= 0.0 {
        return 1.0;
    }
    regularized_gamma_q(k as f64 + 1.0, lambda)
}

/// Uniform PDF on [a, b]
pub fn uniform_pdf(x: f64, a: f64, b: f64) -> f64 {
    if b <= a {
        return 0.0;
    }
    if x >= a && x <= b {
        1.0 / (b - a)
    } else {
        0.0
    }
}

/// Uniform CDF on [a, b]
pub fn uniform_cdf(x: f64, a: f64, b: f64) -> f64 {
    if b <= a {
        return 0.0;
    }
    if x < a {
        0.0
    } else if x > b {
        1.0
    } else {
        (x - a) / (b - a)
    }
}

/// Exponential PDF: f(x) = rate * exp(-rate * x)
pub fn exponential_pdf(x: f64, rate: f64) -> f64 {
    if x < 0.0 || rate <= 0.0 {
        0.0
    } else {
        rate * (-rate * x).exp()
    }
}

/// Exponential CDF: F(x) = 1 - exp(-rate * x)
pub fn exponential_cdf(x: f64, rate: f64) -> f64 {
    if x < 0.0 || rate <= 0.0 {
        0.0
    } else {
        1.0 - (-rate * x).exp()
    }
}

fn has_ties(values: &[f64]) -> bool {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.order(b));
    sorted.windows(2).any(|pair| pair[0] == pair[1])
}

/// Exact two-sided p-value for Kendall's tau, as R's `cor.test` reports for
/// fewer than 50 pairs without ties. Under independence the number of
/// concordant pairs is distributed as the number of inversions of a random
/// permutation, which is built up one element at a time.
pub fn kendall_exact_p_value(x: &[f64], y: &[f64]) -> Result<f64, String> {
    kendall_exact_p_value_alternative(x, y, "two.sided")
}

/// The exact Kendall p-value for `alternative` "two.sided", "greater"
/// (many concordant pairs) or "less".
pub fn kendall_exact_p_value_alternative(
    x: &[f64],
    y: &[f64],
    alternative: &str,
) -> Result<f64, String> {
    let n = x.len();
    if n != y.len() || n < 2 {
        return Err("x and y must have the same length and at least 2 observations".into());
    }
    if has_ties(x) || has_ties(y) {
        return Err("an exact p-value needs data without ties".into());
    }
    if n >= 50 {
        return Err("an exact p-value is available for fewer than 50 pairs".into());
    }
    let mut concordant = 0usize;
    for i in 0..n {
        for j in (i + 1)..n {
            if (x[i] - x[j]) * (y[i] - y[j]) > 0.0 {
                concordant += 1;
            }
        }
    }
    let pairs = n * (n - 1) / 2;
    let mut probability = vec![0.0f64; pairs + 1];
    probability[0] = 1.0;
    let mut top = 0usize;
    for size in 2..=n {
        let mut next = vec![0.0f64; pairs + 1];
        for (k, &p) in probability.iter().enumerate().take(top + 1) {
            if p > 0.0 {
                for extra in 0..size {
                    next[k + extra] += p / size as f64;
                }
            }
        }
        top += size - 1;
        probability = next;
    }
    let at_most: f64 = probability[..=concordant].iter().sum();
    let at_least: f64 = probability[concordant..].iter().sum();
    Ok(match alternative {
        "greater" => at_least.min(1.0),
        "less" => at_most.min(1.0),
        _ => (2.0 * at_most.min(at_least)).min(1.0),
    })
}

/// P(sum of squared rank differences >= `threshold`) for `n` pairs under
/// independence: by counting every permutation up to n = 9, and by the
/// Edgeworth series of Best and Roberts (Algorithm AS 89) beyond, which is
/// what R's `cor.test` uses.
fn spearman_upper_tail(n: usize, threshold: f64) -> f64 {
    let n_f = n as f64;
    let maximum = (n_f * n_f * n_f - n_f) / 3.0;
    if threshold <= 0.0 {
        return 1.0;
    }
    if threshold > maximum {
        return 0.0;
    }
    if n <= 9 {
        // Heap's algorithm over the permutations of 0..n.
        let mut perm: Vec<usize> = (0..n).collect();
        let mut counters = vec![0usize; n];
        let mut total = 0u64;
        let mut hits = 0u64;
        let mut score = |perm: &[usize]| {
            let d2: usize = perm
                .iter()
                .enumerate()
                .map(|(i, &p)| (i as isize - p as isize).pow(2) as usize)
                .sum();
            total += 1;
            if d2 as f64 >= threshold {
                hits += 1;
            }
        };
        score(&perm);
        let mut i = 0;
        while i < n {
            if counters[i] < i {
                if i % 2 == 0 {
                    perm.swap(0, i);
                } else {
                    perm.swap(counters[i], i);
                }
                score(&perm);
                counters[i] += 1;
                i = 0;
            } else {
                counters[i] = 0;
                i += 1;
            }
        }
        return hits as f64 / total as f64;
    }
    let b = 1.0 / n_f;
    let x = (6.0 * (threshold - 1.0) * b / (n_f * n_f - 1.0) - 1.0) * (1.0 / b - 1.0).sqrt();
    let y = x * x;
    let u = x
        * b
        * (0.2274
            + b * (0.2531 + 0.1745 * b)
            + y * (-0.0758 + b * (0.1033 + 0.3932 * b)
                - y * b
                    * (0.0879 + 0.0151 * b
                        - y * (0.0072 - 0.0831 * b + y * b * (0.0131 - 0.00046 * y)))));
    (u / (y / 2.0).exp() + normal_sf(x)).clamp(0.0, 1.0)
}

/// Exact two-sided p-value for Spearman's rho, as R's `cor.test` reports for
/// small samples without ties.
pub fn spearman_exact_p_value(x: &[f64], y: &[f64]) -> Result<f64, String> {
    spearman_exact_p_value_alternative(x, y, "two.sided")
}

/// The exact Spearman p-value for `alternative` "two.sided", "greater"
/// (positive association: a small sum of squared rank differences) or "less".
pub fn spearman_exact_p_value_alternative(
    x: &[f64],
    y: &[f64],
    alternative: &str,
) -> Result<f64, String> {
    let n = x.len();
    if n != y.len() || n < 2 {
        return Err("x and y must have the same length and at least 2 observations".into());
    }
    if has_ties(x) || has_ties(y) {
        return Err("an exact p-value needs data without ties".into());
    }
    if n > 1290 {
        return Err("an exact p-value is available for at most 1290 pairs".into());
    }
    let rx = rank_transform(x);
    let ry = rank_transform(y);
    let q: f64 = rx
        .iter()
        .zip(&ry)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .round();
    let n_f = n as f64;
    // The statistic moves in steps of 2, so P(S <= q) = 1 - P(S >= q + 2).
    let at_most = || 1.0 - spearman_upper_tail(n, q + 2.0);
    Ok(match alternative {
        "greater" => at_most(),
        "less" => spearman_upper_tail(n, q),
        _ => {
            let tail = if q > (n_f * n_f * n_f - n_f) / 6.0 {
                spearman_upper_tail(n, q)
            } else {
                at_most()
            };
            (2.0 * tail).min(1.0)
        }
    })
}

#[cfg(test)]
mod kendall_tests {
    use super::*;

    #[test]
    fn ties_give_tau_b_and_the_tie_corrected_p_value() {
        // R: cor.test(1:5, c(5, 6, 7, 8, 7), method = "kendall", exact = FALSE)
        // gives tau 0.7378647873726218 and p 0.07697417298126674, as does
        // SciPy's kendalltau.
        let r = kendall_tau(&[1.0, 2.0, 3.0, 4.0, 5.0], &[5.0, 6.0, 7.0, 8.0, 7.0]).unwrap();
        assert!(
            (r.correlation - 0.7378647873726218).abs() < 1e-12,
            "{}",
            r.correlation
        );
        assert!(
            (r.p_value - 0.07697417298126674).abs() < 1e-12,
            "{}",
            r.p_value
        );
    }

    #[test]
    fn without_ties_nothing_changes() {
        // R: cor.test(1:6, c(2, 1, 4, 3, 6, 5), method = "kendall", exact = FALSE)
        let r = kendall_tau(
            &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            &[2.0, 1.0, 4.0, 3.0, 6.0, 5.0],
        )
        .unwrap();
        assert!((r.correlation - 0.6).abs() < 1e-12, "{}", r.correlation);
        assert!(
            (r.p_value - 0.090873939986249).abs() < 1e-12,
            "{}",
            r.p_value
        );
    }
}

#[cfg(test)]
mod non_finite_tests {
    use super::*;

    #[test]
    fn a_mean_of_huge_values_does_not_become_nan() {
        // Shifting by the first element overflows when values of opposite
        // sign are near the largest float.
        assert_eq!(mean(&[1e308, -1e308]), 0.0);
        assert!((mean(&[-1e308, 1e308, 1e308]) - 1e308 / 3.0).abs() < 1e293);
        assert_eq!(mean(&[1e308, 1e308]), 1e308);
    }

    #[test]
    fn an_infinite_value_gives_an_infinite_mean() {
        assert_eq!(mean(&[f64::INFINITY, 1.0]), f64::INFINITY);
        assert_eq!(mean(&[1.0, f64::INFINITY]), f64::INFINITY);
        assert_eq!(mean(&[1.0, f64::NEG_INFINITY]), f64::NEG_INFINITY);
        assert!(mean(&[f64::INFINITY, f64::NEG_INFINITY]).is_nan());
        assert!(mean(&[1.0, f64::NAN]).is_nan());
    }

    #[test]
    fn a_variance_that_cannot_be_computed_is_not_reported_as_zero() {
        let data = [1e308, -1e308];
        assert_eq!(variance(&data, mean(&data)), f64::INFINITY);
        let with_nan = [1.0, f64::NAN, 3.0];
        assert!(variance(&with_nan, mean(&with_nan)).is_nan());
        let with_inf = [1.0, f64::INFINITY, 3.0];
        assert!(!variance(&with_inf, mean(&with_inf)).is_finite());
    }

    #[test]
    fn ordinary_results_are_unchanged() {
        let data = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0];
        assert_eq!(mean(&data), 5.0);
        assert!((variance(&data, 5.0) - 32.0 / 7.0).abs() < 1e-14);
        // Large constant offset: the case the compensated sums were added for.
        let offset: Vec<f64> = [0.1, 0.2, 0.3, 0.4].iter().map(|v| 1e12 + v).collect();
        assert!((mean(&offset) - (1e12 + 0.25)).abs() < 1e-3);
    }

    #[test]
    fn an_anova_of_groups_holding_nan_is_not_reported_as_exact() {
        let groups = vec![vec![1.0, f64::NAN, 3.0], vec![2.0, 4.0, 6.0]];
        if let Ok(result) = anova(&groups) {
            assert!(
                !result.f_statistic.is_finite() || result.f_statistic.is_nan(),
                "{}",
                result.f_statistic
            );
        }
    }
}

#[cfg(test)]
mod studentized_range_tests {
    use super::*;

    fn close(found: f64, expected: f64, relative: f64) {
        assert!(
            ((found - expected) / expected).abs() < relative,
            "found {found:e}, expected {expected:e}"
        );
    }

    #[test]
    fn kronrod_rule_integrates_smooth_functions_exactly() {
        let (value, _) = kronrod_panel(&|x: f64| x.exp(), 0.0, 1.0);
        close(value, std::f64::consts::E - 1.0, 1e-14);
        let weights: f64 = KRONROD_WEIGHTS[7] + 2.0 * KRONROD_WEIGHTS[..7].iter().sum::<f64>();
        let gauss: f64 = GAUSS_WEIGHTS[3] + 2.0 * GAUSS_WEIGHTS[..3].iter().sum::<f64>();
        close(weights, 2.0, 1e-15);
        close(gauss, 2.0, 1e-15);
    }

    #[test]
    fn matches_r_ptukey_in_the_body() {
        // R 4.5.2: ptukey(q, k, df, lower.tail = FALSE), and lower.tail = TRUE
        // where that tail is the small one.
        let upper = [
            (3.5, 3, 10.0, 0.077103310838660399),
            (1.0, 3, 10.0, 0.76489081057879771),
            (5.0, 4, 12.0, 0.018599202244321322),
            (8.0, 3, 15.0, 0.00012738799593015049),
            (6.0, 10, 5.0, 0.089399804886099887),
            (3.0, 20, 40.0, 0.82703133696133202),
            (4.0, 2, 1000.0, 0.0047711858375605321),
            (3.3, 3, f64::INFINITY, 0.05131090641898628),
        ];
        for (q, k, df, p) in upper {
            close(studentized_range_sf(q, k, df), p, 1e-6);
            close(studentized_range_cdf(q, k, df), 1.0 - p, 1e-6);
        }
        // The second is R integrate() of the defining integral: R's ptukey
        // gives 1.8225317e-9, 2e-5 off.
        let lower = [
            (0.5, 5, 20.0, 0.0036329946062000321),
            (0.2, 10, 8.0, 1.8225695363100967e-09),
        ];
        for (q, k, df, p) in lower {
            close(studentized_range_cdf(q, k, df), p, 1e-6);
        }
    }

    #[test]
    fn two_groups_are_a_t_test_far_into_the_tail() {
        // With k = 2, Q = sqrt(2) |t|: R 2 * pt(q / sqrt(2), df, lower.tail = FALSE).
        // R's own ptukey gives 0.000765497 for the first, 5e-4 off: it
        // returns one minus its lower tail.
        let cases = [
            (20.0, 3.0, 0.00076588435834003797),
            (5.0, 10.0, 0.0053967818416573252),
            (12.0, 40.0, 1.7595568733145655e-10),
        ];
        for (q, df, p) in cases {
            close(studentized_range_sf(q, 2, df), p, 1e-8);
        }
    }

    #[test]
    fn deep_tail_matches_direct_integration() {
        // R 4.5.2 integrate() of dchisq(s, df) times the normal-range tail,
        // nested, at rel.tol 1e-12. R's ptukey gives 6.37e-11 and 1.21e-10
        // for the last two: below about 1e-9 it has no digits left.
        let cases = [
            (9.0, 4, 26.0, 5.5490754079874814e-06),
            (10.0, 3, 30.0, 2.163656442903509e-07),
            (12.0, 4, 60.0, 4.3789270568384327e-11),
            (15.0, 3, 100.0, 1.3944550767305942e-17),
        ];
        for (q, k, df, p) in cases {
            close(studentized_range_sf(q, k, df), p, 1e-6);
        }
    }

    #[test]
    fn quantile_matches_r_qtukey() {
        close(
            studentized_range_quantile(0.95, 3, 10.0),
            3.8767767491915595,
            1e-7,
        );
        close(
            studentized_range_quantile(0.99, 5, 20.0),
            5.2932525116882436,
            1e-7,
        );
    }
}
