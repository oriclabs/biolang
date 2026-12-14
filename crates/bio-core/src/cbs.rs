//! Circular binary segmentation: where the mean of a noisy profile changes.
//!
//! The profile is thought of as a circle. The stretch whose mean differs most
//! from the rest is found, and it is cut out if shuffled profiles seldom have
//! one that differs as much; each part is then looked at by itself (Olshen,
//! Venkatraman, Lucito & Wigler 2004, Biostatistics 5:557). In a long profile
//! only short stretches are compared with shuffled ones, and the chance of a
//! long one comes from a formula (Venkatraman & Olshen 2007, Bioinformatics
//! 23:657).

use crate::parallel::{Run, STOPPED};
use crate::stats_ops::{normal_cdf, normal_sf};

#[derive(Debug, Clone, Copy)]
pub struct CbsOptions {
    /// A cut is made when its p-value is at most this.
    pub alpha: f64,
    /// The fewest bins in a segment.
    pub min_width: usize,
    pub seed: u64,
}

impl Default for CbsOptions {
    fn default() -> Self {
        Self {
            alpha: 0.01,
            min_width: 2,
            seed: 1,
        }
    }
}

/// The most shuffles for one decision.
const SHUFFLES: usize = 10_000;
/// The fewest before a cut is made.
const FIRST: usize = 1_000;
/// Profiles longer than this are tested with the formula for long stretches,
const EXACT: usize = 200;
/// and stretches up to this long with shuffles.
const SHORT: usize = 25;

/// Cuts `values` into segments of one mean: the start of each and its end, the
/// first bin after it. All values must be finite.
pub fn segment(
    values: &[f64],
    options: &CbsOptions,
    run: &Run,
) -> Result<Vec<(usize, usize)>, String> {
    let width = options.min_width.max(1);
    let mut done = Vec::new();
    let mut left = vec![(0, values.len())];
    while let Some((from, to)) = left.pop() {
        let cuts = cuts(&values[from..to], from, width, options, run)?;
        if cuts.is_empty() {
            done.push((from, to));
            continue;
        }
        // The last part is put down first, so that they are done in order.
        let mut end = to;
        for cut in cuts.into_iter().rev() {
            left.push((from + cut, end));
            end = from + cut;
        }
        left.push((from, end));
    }
    Ok(done)
}

/// Where a part of the profile is to be cut: nowhere, or at one or two places.
fn cuts(
    values: &[f64],
    from: usize,
    width: usize,
    options: &CbsOptions,
    run: &Run,
) -> Result<Vec<usize>, String> {
    let n = values.len();
    if n < 2 * width || n < 4 {
        return Ok(Vec::new());
    }
    let mean = values.iter().sum::<f64>() / n as f64;
    let centred: Vec<f64> = values.iter().map(|value| value - mean).collect();
    let total: f64 = centred.iter().map(|value| value * value).sum();
    let largest = values
        .iter()
        .fold(0.0f64, |most, value| most.max(value.abs()));
    if total <= n as f64 * (largest * 1e-12).powi(2) {
        return Ok(Vec::new()); // all the same
    }
    let Some((between, start, end)) = widest(&centred, width) else {
        return Ok(Vec::new());
    };
    let seed = mix(options.seed ^ mix(from as u64) ^ mix(n as u64).rotate_left(17));
    let of_long = if n > EXACT {
        // The stretch against the rest as a t statistic, near normal in a
        // profile this long.
        let within = ((total - between).max(0.0) / (n - 2) as f64).sqrt();
        chance_of_a_long_stretch(between.sqrt() / within, n)
    } else {
        0.0
    };
    let limit = between * (1.0 - 1e-10);
    let seldom = if n > EXACT && width > SHORT {
        // No stretch is short, so there is nothing to shuffle for.
        of_long <= options.alpha
    } else {
        seldom(options.alpha - of_long, seed, run, |rng| {
            let mut shuffled = centred.clone();
            rng.shuffle(&mut shuffled);
            if n > EXACT {
                short_reaches(&shuffled, width, limit)
            } else {
                any_reaches(&shuffled, width, limit)
            }
        })?
    };
    if !seldom {
        return Ok(Vec::new());
    }
    if start == 0 || end == n {
        return Ok(vec![if start == 0 { end } else { start }]);
    }
    // Each end has to be a change by itself: noise beside a true one makes a
    // stretch of two ends out of a step.
    let first = differ(
        &centred[..start],
        &centred[start..end],
        options.alpha,
        seed ^ 1,
        run,
    )?;
    let second = differ(
        &centred[start..end],
        &centred[end..],
        options.alpha,
        seed ^ 2,
        run,
    )?;
    Ok(match (first, second) {
        (true, true) => vec![start, end],
        (true, false) => vec![start],
        (false, true) => vec![end],
        (false, false) => {
            // The stretch is real, so the clearer end is one.
            let step = |cut: usize, a: &[f64], b: &[f64]| (apart(a, b), cut);
            let a = step(start, &centred[..start], &centred[start..end]);
            let b = step(end, &centred[start..end], &centred[end..]);
            vec![if a.0 >= b.0 { a.1 } else { b.1 }]
        }
    })
}

/// The stretch `start..end` whose mean differs most from the others': the sum
/// of squares between the two, start and end. `values` have the mean 0.
fn widest(values: &[f64], width: usize) -> Option<(f64, usize, usize)> {
    let n = values.len();
    let sums = running_sums(values);
    // The sums in blocks, with the largest and the smallest of each. What two
    // blocks can give at most says which pairs need not be looked at.
    let size = ((n + 1) as f64).sqrt().ceil() as usize;
    let blocks: Vec<(usize, usize, f64, f64)> = (0..=n)
        .step_by(size)
        .map(|from| {
            let to = (from + size).min(n + 1);
            let (low, high) = sums[from..to]
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), &sum| {
                    (low.min(sum), high.max(sum))
                });
            (from, to, low, high)
        })
        .collect();
    let mut pairs = Vec::new();
    for (a, one) in blocks.iter().enumerate() {
        for (b, two) in blocks.iter().enumerate().skip(a) {
            let least = two.0.saturating_sub(one.1 - 1).max(width);
            let most = (two.1 - 1 - one.0).min(n - width);
            if least > most {
                continue;
            }
            let apart = (two.3 - one.2).max(one.3 - two.2);
            let scale = weight(least, n).max(weight(most, n));
            pairs.push((apart * apart * scale, a, b));
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut best: Option<(f64, usize, usize)> = None;
    for (bound, a, b) in pairs {
        if best.is_some_and(|best| bound <= best.0) {
            break;
        }
        for i in blocks[a].0..blocks[a].1 {
            if i != 0 && i < width {
                continue;
            }
            for j in blocks[b].0.max(i + width)..blocks[b].1 {
                if n - (j - i) < width || (j != n && n - j < width) {
                    continue;
                }
                let value = (sums[j] - sums[i]).powi(2) * weight(j - i, n);
                if best.is_none_or(|best| value > best.0) {
                    best = Some((value, i, j));
                }
            }
        }
    }
    best
}

fn running_sums(values: &[f64]) -> Vec<f64> {
    let mut sums = Vec::with_capacity(values.len() + 1);
    let mut sum = 0.0;
    sums.push(sum);
    for value in values {
        sum += value;
        sums.push(sum);
    }
    sums
}

/// What a squared sum over `k` of `n` values is multiplied with.
fn weight(k: usize, n: usize) -> f64 {
    n as f64 / (k as f64 * (n - k) as f64)
}

/// Whether any stretch reaches `limit`.
fn any_reaches(values: &[f64], width: usize, limit: f64) -> bool {
    let n = values.len();
    let sums = running_sums(values);
    (width..=n - width).any(|k| {
        let least = limit / weight(k, n);
        sums[k..]
            .iter()
            .zip(&sums)
            .any(|(end, start)| (end - start).powi(2) >= least)
    })
}

/// Whether a stretch of up to [`SHORT`] values, round the end of the profile
/// as well, reaches `limit`. One round the end stands for a long one: the sum
/// of the others is the same but for its sign.
fn short_reaches(values: &[f64], width: usize, limit: f64) -> bool {
    let n = values.len();
    let mut sums = running_sums(values);
    for value in &values[..SHORT] {
        sums.push(sums[sums.len() - 1] + value);
    }
    (width..=SHORT).any(|k| {
        let least = limit / weight(k, n);
        sums[k..n + k]
            .iter()
            .zip(&sums)
            .any(|(end, start)| (end - start).powi(2) >= least)
    })
}

/// The chance that noise alone has a stretch of more than [`SHORT`] values,
/// and as many outside it, that differs by `b` standard errors.
fn chance_of_a_long_stretch(b: f64, n: usize) -> f64 {
    if !b.is_finite() {
        return 0.0;
    }
    if b < 2.0 {
        return 1.0;
    }
    let m = n as f64;
    let first = (SHORT + 1) as f64 / m;
    // How much a sum overshoots a limit, as a factor (Siegmund).
    let overshoot = |x: f64| {
        let half = x / 2.0;
        let density = (-half * half / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
        (normal_cdf(half) - 0.5) / half / (half * normal_cdf(half) + density)
    };
    let steps = 2_000;
    let step = (1.0 - 2.0 * first) / steps as f64;
    let area: f64 = (0..steps)
        .map(|i| {
            let t = first + (i as f64 + 0.5) * step;
            overshoot(b / (m * t * (1.0 - t)).sqrt()).powi(2) / (t * t * (1.0 - t))
        })
        .sum::<f64>()
        * step;
    let density = (-b * b / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
    (0.5 * b.powi(3) * density * area).min(1.0)
}

/// The size of the step between two neighbours, squared, in standard errors
/// but for a common factor.
fn apart(a: &[f64], b: &[f64]) -> f64 {
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let (m, n) = (a.len() as f64, b.len() as f64);
    (mean(a) - mean(b)).powi(2) * m * n / (m + n)
}

/// Whether two neighbours have different means, by shuffling their values.
fn differ(a: &[f64], b: &[f64], alpha: f64, seed: u64, run: &Run) -> Result<bool, String> {
    let mut both = a.to_vec();
    both.extend_from_slice(b);
    let mean = both.iter().sum::<f64>() / both.len() as f64;
    both.iter_mut().for_each(|value| *value -= mean);
    // The sum over the smaller one says it all.
    let few = a.len().min(b.len());
    let found: f64 = both[..a.len()].iter().sum::<f64>().abs() * (1.0 - 1e-10);
    // Far beyond doubt: no need for shuffles.
    let spread = both.iter().map(|value| value * value).sum::<f64>();
    let between = apart(a, b);
    let within = ((spread - between).max(0.0) / both.len() as f64).sqrt();
    if few >= 30 && normal_sf(between.sqrt() / within) < 1e-12 {
        return Ok(true);
    }
    seldom(alpha, seed, run, |rng| {
        let mut values = both.clone();
        rng.draw(&mut values, few);
        values[..few].iter().sum::<f64>().abs() >= found
    })
}

/// Whether `happens` is true in at most `limit` of the shuffles. As few are
/// made as the answer needs, so the p-value itself is not known.
fn seldom(
    limit: f64,
    seed: u64,
    run: &Run,
    happens: impl Fn(&mut Random) -> bool + Sync,
) -> Result<bool, String> {
    if limit <= 0.0 {
        return Ok(false);
    }
    let (mut made, mut count) = (0, 0);
    while made < SHUFFLES {
        let more = if made < FIRST { 100 } else { 1_000 };
        count += run
            .each(more, |i| {
                happens(&mut Random(mix(seed ^ mix((made + i) as u64))))
            })?
            .into_iter()
            .filter(|&happened| happened)
            .count();
        made += more;
        let (seen, rate) = (count as f64, made as f64);
        // 3.5 standard errors on either side; none at all is taken for 4.
        if (seen - 3.5 * seen.sqrt()) / rate > limit {
            return Ok(false);
        }
        if made >= FIRST && (seen + 3.5 * seen.sqrt()).max(4.0) / rate <= limit {
            return Ok(true);
        }
        if (run.stop)() {
            return Err(STOPPED.to_string());
        }
    }
    Ok(count as f64 / made as f64 <= limit)
}

/// SplitMix64, seeded for each shuffle, so that the answer does not depend on
/// the number of threads.
struct Random(u64);

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        ((u128::from(mix(self.0)) * n as u128) >> 64) as usize
    }

    /// Puts `count` values drawn from all of them first.
    fn draw(&mut self, values: &mut [f64], count: usize) {
        for i in 0..count {
            let j = i + self.below(values.len() - i);
            values.swap(i, j);
        }
    }

    fn shuffle(&mut self, values: &mut [f64]) {
        self.draw(values, values.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps with noise that is near normal: the sum of 12 even numbers.
    fn profile(parts: &[(usize, f64)], noise: f64, seed: u64) -> Vec<f64> {
        let mut rng = Random(mix(seed));
        let mut values = Vec::new();
        for &(n, mean) in parts {
            for _ in 0..n {
                let even: f64 = (0..12).map(|_| rng.below(1 << 30) as f64).sum();
                values.push(mean + noise * (even / (1u64 << 30) as f64 - 6.0));
            }
        }
        values
    }

    fn found(values: &[f64]) -> Vec<(usize, usize)> {
        segment(values, &CbsOptions::default(), &Run::new(&|| false)).unwrap()
    }

    #[test]
    fn the_widest_stretch_is_the_one_a_plain_search_finds() {
        for seed in 0..20 {
            let mut values = profile(&[(60, 0.0), (17, 0.5), (90, 0.0)], 1.0, seed);
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            values.iter_mut().for_each(|value| *value -= mean);
            let n = values.len();
            for width in [1, 2, 5] {
                let mut best = 0.0f64;
                for i in (0..n).filter(|&i| i == 0 || i >= width) {
                    for j in i + width..=n {
                        if n - (j - i) >= width && (j == n || n - j >= width) {
                            let sum: f64 = values[i..j].iter().sum();
                            best = best.max(sum * sum * weight(j - i, n));
                        }
                    }
                }
                let (value, i, j) = widest(&values, width).unwrap();
                assert!((value - best).abs() < 1e-9 * best, "{seed} {width} {i} {j}");
            }
        }
    }

    #[test]
    fn noise_alone_is_seldom_cut() {
        for n in [12, 100, 400] {
            let cut = (0..300)
                .filter(|&seed| found(&profile(&[(n, 0.3)], 0.2, seed)).len() > 1)
                .count();
            // 1 in 100 is the aim; 9 of 300 would be 3.5 standard errors off.
            assert!(cut < 10, "{cut} of 300 profiles of {n} bins were cut");
        }
    }

    #[test]
    fn steps_are_found_where_they_are() {
        let parts = [(400, 0.0), (60, 0.58), (300, 0.0), (10, -1.0), (700, 0.0)];
        let mut more = 0;
        for seed in 0..12 {
            let segments = found(&profile(&parts, 0.15, seed));
            for start in [400usize, 460, 760, 770] {
                assert!(
                    segments.iter().any(|s| s.0.abs_diff(start) <= 2),
                    "{seed}: no cut at {start} in {segments:?}"
                );
            }
            more += segments.len() - 5;
        }
        // Each profile has about 10 decisions, 1 in 100 of them wrong.
        assert!(more <= 6, "{more} cuts too many in 12 profiles");
    }

    #[test]
    fn plain_profiles_have_plain_answers() {
        assert_eq!(found(&[]), [(0, 0)]);
        assert_eq!(found(&[1.0; 50]), [(0, 50)]);
        let mut step = vec![0.0; 10];
        step.extend([2.0; 10]);
        assert_eq!(found(&step), [(0, 10), (10, 20)]);
        let alone = Run {
            threads: 1,
            stop: &|| false,
        };
        let values = profile(&[(300, 0.0), (40, 0.4), (200, 0.0)], 0.2, 3);
        let options = CbsOptions::default();
        assert_eq!(segment(&values, &options, &alone).unwrap(), found(&values));
    }
}
