//! Gamma functions to full precision, and small dense linear algebra.
//!
//! The dispersion of a gene is found from differences of log-gammas at
//! arguments near 1 / dispersion, which can be 1e8, so the usual six-digit
//! approximations are not enough here.

use crate::stats_ops::{ln_gamma, stirling_tail};

/// ln Γ(y + r) - ln Γ(r) - y ln r, without the cancellation that the three
/// terms suffer when r is large.
pub fn ln_rising_over_power(y: f64, r: f64) -> f64 {
    if y == 0.0 {
        return 0.0;
    }
    if r >= 10.0 {
        (y + r - 0.5) * (y / r).ln_1p() - y + stirling_tail(r + y) - stirling_tail(r)
    } else {
        ln_gamma(y + r) - ln_gamma(r) - y * r.ln()
    }
}

/// The derivative of ln Γ.
pub fn digamma(x: f64) -> f64 {
    let mut y = x;
    let mut shift = 0.0;
    while y < 10.0 {
        shift -= 1.0 / y;
        y += 1.0;
    }
    let r = 1.0 / (y * y);
    shift + y.ln()
        - 0.5 / y
        - r * (1.0 / 12.0
            - r * (1.0 / 120.0
                - r * (1.0 / 252.0 - r * (1.0 / 240.0 - r * (1.0 / 132.0 - r * 691.0 / 32760.0)))))
}

/// The derivative by log(1/r) of `ln_rising_over_power(k, r)`, which is
/// k - r (ψ(k + r) - ψ(r)), without the loss of digits for a large r.
pub fn rising_over_power_slope(k: f64, r: f64) -> f64 {
    if k <= 40.0 && k.fract() == 0.0 {
        return (1..k as u32)
            .map(|i| f64::from(i) / (r + f64::from(i)))
            .sum();
    }
    if r < 20.0 {
        return k - r * (digamma(k + r) - digamma(r));
    }
    let (u, v) = (1.0 / (k + r), 1.0 / r);
    let part = |power: i32| u.powi(power) - v.powi(power);
    k - r
        * ((k / r).ln_1p() - part(1) / 2.0 - part(2) / 12.0 + part(4) / 120.0 - part(6) / 252.0
            + part(8) / 240.0)
}

/// The second derivative of ln Γ.
pub fn trigamma(x: f64) -> f64 {
    let mut y = x;
    let mut shift = 0.0;
    while y < 10.0 {
        shift += 1.0 / (y * y);
        y += 1.0;
    }
    let r = 1.0 / (y * y);
    shift
        + 1.0 / y
        + r / 2.0
        + r / y
            * (1.0 / 6.0
                - r * (1.0 / 30.0
                    - r * (1.0 / 42.0 - r * (1.0 / 30.0 - r * (5.0 / 66.0 - r * 691.0 / 2730.0)))))
}

/// The x at which the trigamma function is `value`.
pub fn trigamma_inverse(value: f64) -> f64 {
    if value.is_nan() || value <= 0.0 {
        return f64::NAN;
    }
    // Trigamma falls steadily from infinity to nought, and lies between
    // 1/x and 1/x + 1/x^2, which brackets the root.
    let mut low = 1.0 / value;
    let mut high = 1.0 / value + 1.0;
    while trigamma(low) < value {
        low *= 0.5;
    }
    for _ in 0..200 {
        let middle = 0.5 * (low + high);
        if middle <= low || middle >= high {
            break;
        }
        if trigamma(middle) > value {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

/// The lower Cholesky factor of the n x n matrix `a`, row by row, or None
/// when it is not positive definite.
pub fn cholesky(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a[i * n + j];
            for k in 0..j {
                sum -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                // Relative to the diagonal, so that the units of a column do
                // not decide whether the matrix counts as singular.
                if !(sum > 1e-13 * a[i * n + i].abs()) {
                    return None;
                }
                l[i * n + i] = sum.sqrt();
            } else {
                l[i * n + j] = sum / l[j * n + j];
            }
        }
    }
    Some(l)
}

/// Solve L Lᵗ x = b in place.
pub fn cholesky_solve(l: &[f64], n: usize, b: &mut [f64]) {
    for i in 0..n {
        for k in 0..i {
            b[i] -= l[i * n + k] * b[k];
        }
        b[i] /= l[i * n + i];
    }
    for i in (0..n).rev() {
        for k in i + 1..n {
            b[i] -= l[k * n + i] * b[k];
        }
        b[i] /= l[i * n + i];
    }
}

/// The inverse of L Lᵗ.
pub fn cholesky_inverse(l: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n * n];
    let mut column = vec![0.0; n];
    for j in 0..n {
        column.fill(0.0);
        column[j] = 1.0;
        cholesky_solve(l, n, &mut column);
        for i in 0..n {
            out[i * n + j] = column[i];
        }
    }
    out
}

/// Xᵗ W X for the m x p matrix `x` and weights `w`.
pub fn cross_product(x: &[f64], w: &[f64], p: usize) -> Vec<f64> {
    let mut out = vec![0.0; p * p];
    for (row, w) in x.chunks_exact(p).zip(w) {
        for i in 0..p {
            let scaled = row[i] * w;
            for j in 0..=i {
                out[i * p + j] += scaled * row[j];
            }
        }
    }
    for i in 0..p {
        for j in i + 1..p {
            out[i * p + j] = out[j * p + i];
        }
    }
    out
}

/// The median of the values that are not NaN, or NaN when there are none.
pub fn median(values: &[f64]) -> f64 {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| !v.is_nan()).collect();
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        0.5 * (sorted[middle - 1] + sorted[middle])
    }
}

/// The quantile at `p` of sorted values, interpolated as R's type 7 does.
pub fn quantile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let at = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let low = at.floor() as usize;
    let high = (low + 1).min(sorted.len() - 1);
    sorted[low] + (at - low as f64) * (sorted[high] - sorted[low])
}

/// The variable value in [low, high] where `f` is greatest, by Brent's
/// method, given that f has one peak there.
pub fn maximise(f: &dyn Fn(f64) -> f64, mut low: f64, mut high: f64, tolerance: f64) -> f64 {
    const GOLDEN: f64 = 0.381_966_011_250_105_1;
    let mut x = low + GOLDEN * (high - low);
    let (mut w, mut v) = (x, x);
    let mut fx = -f(x);
    let (mut fw, mut fv) = (fx, fx);
    let (mut step, mut previous) = (0.0_f64, 0.0_f64);
    for _ in 0..200 {
        let middle = 0.5 * (low + high);
        let tol = tolerance * (1.0 + x.abs());
        if (x - middle).abs() <= 2.0 * tol - 0.5 * (high - low) {
            break;
        }
        let mut golden = true;
        if previous.abs() > tol {
            let r = (x - w) * (fx - fv);
            let mut q = (x - v) * (fx - fw);
            let mut p = (x - v) * q - (x - w) * r;
            q = 2.0 * (q - r);
            if q > 0.0 {
                p = -p;
            }
            q = q.abs();
            let last = previous;
            previous = step;
            if p.abs() < (0.5 * q * last).abs() && p > q * (low - x) && p < q * (high - x) {
                step = p / q;
                golden = false;
                if (x + step - low) < 2.0 * tol || (high - x - step) < 2.0 * tol {
                    step = if x < middle { tol } else { -tol };
                }
            }
        }
        if golden {
            previous = if x < middle { high - x } else { low - x };
            step = GOLDEN * previous;
        }
        let u = x + if step.abs() >= tol {
            step
        } else if step > 0.0 {
            tol
        } else {
            -tol
        };
        let fu = -f(u);
        if fu <= fx {
            if u < x {
                high = x;
            } else {
                low = x;
            }
            (v, fv, w, fw, x, fx) = (w, fw, x, fx, u, fu);
        } else {
            if u < x {
                low = u;
            } else {
                high = u;
            }
            if fu <= fw || w == x {
                (v, fv, w, fw) = (w, fw, u, fu);
            } else if fu <= fv || v == x || v == w {
                (v, fv) = (u, fu);
            }
        }
    }
    x
}
