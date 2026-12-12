//! Preranked gene-set enrichment with accurate small p-values.
//!
//! The score is that of Subramanian et al. (2005): walking down the ranking,
//! the running sum rises at a gene of the set by its share of the set's
//! weight and falls at any other by an equal step, and the score is where it
//! is furthest from zero. The p-value is the share of random sets of the same
//! size, among those with a score of the same sign, that score at least as
//! much.
//!
//! Random sets alone cannot reach a small p-value. Korotkevich, Sukhov and
//! Sergushichev describe an adaptive multilevel split for it: take the median
//! of a sample of scores as a level, replace the sets below it by copies of
//! those above, move each about among the sets above the level by exchanging
//! genes, and repeat. Every level is about a factor of a half.
//! (<https://doi.org/10.1101/060012>)

use crate::rnaseq::special::{digamma, trigamma};

/// Genes in order of their score, highest first.
pub struct Ranking {
    /// |score| to the chosen power.
    weight: Vec<f64>,
    /// The run of equal scores each gene is in: its first position and the
    /// one after its last.
    start: Vec<usize>,
    end: Vec<usize>,
}

/// Where the running sum of a set is furthest from zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub score: f64,
    /// Number of genes of the ranking up to that point.
    pub at: usize,
}

impl Ranking {
    /// `scores` are sorted from high to low. With `together`, genes of equal
    /// score count as one step of the walk, so that their order among
    /// themselves does not matter.
    pub fn new(scores: &[f64], weight: f64, together: bool) -> Self {
        let n = scores.len();
        let mut start: Vec<usize> = (0..n).collect();
        let mut end: Vec<usize> = (1..=n).collect();
        if together {
            let mut i = 0;
            while i < n {
                let mut j = i + 1;
                while j < n && scores[j] == scores[i] {
                    j += 1;
                }
                start[i..j].fill(i);
                end[i..j].fill(j);
                i = j;
            }
        }
        Self {
            weight: scores
                .iter()
                .map(|s| {
                    if weight == 0.0 {
                        1.0
                    } else {
                        s.abs().powf(weight)
                    }
                })
                .collect(),
            start,
            end,
        }
    }

    pub fn genes(&self) -> usize {
        self.weight.len()
    }

    /// Genes that share their score with another.
    pub fn tied(&self) -> usize {
        (0..self.genes())
            .filter(|&i| self.end[i] - self.start[i] > 1)
            .count()
    }

    /// The highest and the lowest point of the running sum of the set at
    /// `hits` (sorted positions), and where they are.
    fn walk(&self, hits: &[u32]) -> ((f64, usize), (f64, usize)) {
        let total: f64 = hits.iter().map(|&h| self.weight[h as usize]).sum();
        let misses = (self.genes() - hits.len()) as f64;
        let (mut high, mut low) = ((0.0, 0), (0.0, 0));
        if total <= 0.0 || misses <= 0.0 {
            return (high, low);
        }
        let mut sum = 0.0;
        for (i, &h) in hits.iter().enumerate() {
            let h = h as usize;
            let before = sum / total - (self.start[h] - i.min(self.start[h])) as f64 / misses;
            if before < low.0 && (i == 0 || self.start[hits[i - 1] as usize] != self.start[h]) {
                low = (before, self.start[h]);
            }
            sum += self.weight[h];
            let last = hits
                .get(i + 1)
                .is_none_or(|&next| self.start[next as usize] != self.start[h]);
            let after = sum / total - (self.end[h] - (i + 1)) as f64 / misses;
            if last && after > high.0 {
                high = (after, self.end[h]);
            }
        }
        (high, low)
    }

    /// The enrichment score of the set at `hits`.
    pub fn score(&self, hits: &[u32]) -> Extent {
        let (high, low) = self.walk(hits);
        // Of two points equally far from zero, the one above it.
        let (score, at) = if high.0 >= -low.0 { high } else { low };
        Extent { score, at }
    }

    /// The score alone, with fewer branches: this is the inner loop of the
    /// multilevel split.
    fn quick(&self, hits: &[u32]) -> f64 {
        let total: f64 = hits.iter().map(|&h| self.weight[h as usize]).sum();
        if total <= 0.0 {
            return 0.0;
        }
        let up = 1.0 / total;
        let down = 1.0 / (self.genes() - hits.len()) as f64;
        let (mut sum, mut high, mut low) = (0.0f64, 0.0f64, 0.0f64);
        for (i, &h) in hits.iter().enumerate() {
            let h = h as usize;
            // Within a run of equal scores the first of these is the lowest
            // and the last the highest, so the others change nothing.
            let before = sum * up - (self.start[h] as f64 - i as f64) * down;
            sum += self.weight[h];
            let after = sum * up - (self.end[h] as f64 - (i + 1) as f64) * down;
            low = low.min(before);
            high = high.max(after);
        }
        if high >= -low {
            high
        } else {
            low
        }
    }

    /// The running sum at each place where it turns, as (genes passed, sum).
    pub fn running_sum(&self, hits: &[u32]) -> Vec<(usize, f64)> {
        let total: f64 = hits.iter().map(|&h| self.weight[h as usize]).sum();
        let misses = (self.genes() - hits.len()) as f64;
        let mut out = vec![(0, 0.0)];
        let mut sum = 0.0;
        let mut i = 0;
        while i < hits.len() {
            let run = self.start[hits[i] as usize];
            let end = self.end[hits[i] as usize];
            let share = |sum: f64| if total > 0.0 { sum / total } else { 0.0 };
            let fall = |passed: usize, hits: usize| {
                if misses > 0.0 {
                    (passed - hits) as f64 / misses
                } else {
                    0.0
                }
            };
            if run > out[out.len() - 1].0 {
                out.push((run, share(sum) - fall(run, i)));
            }
            while i < hits.len() && self.start[hits[i] as usize] == run {
                sum += self.weight[hits[i] as usize];
                i += 1;
            }
            out.push((end, share(sum) - fall(end, i)));
        }
        if out[out.len() - 1].0 < self.genes() {
            out.push((self.genes(), 0.0));
        }
        out
    }
}

/// xoshiro256++ (Blackman & Vigna), started by SplitMix64.
struct Random([u64; 4]);

impl Random {
    fn new(parts: &[u64]) -> Self {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let mut state = [next(), next(), next(), next()];
        for (i, part) in parts.iter().enumerate() {
            state[i % 4] ^= part.wrapping_mul(0xD6E8_FEB8_6659_FD93).rotate_left(17);
        }
        let mut random = Self(state);
        for _ in 0..16 {
            random.next();
        }
        random
    }

    fn next(&mut self) -> u64 {
        let s = &mut self.0;
        let out = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }

    /// A whole number below `n`.
    fn below(&mut self, n: usize) -> usize {
        ((self.next() as u128 * n as u128) >> 64) as usize
    }
}

/// Draws sorted sets of `size` positions out of `n`.
struct Sets {
    order: Vec<u32>,
    size: usize,
}

impl Sets {
    fn new(n: usize, size: usize) -> Self {
        Self {
            order: (0..n as u32).collect(),
            size,
        }
    }

    fn draw(&mut self, random: &mut Random, into: &mut Vec<u32>) {
        let n = self.order.len();
        for i in 0..self.size {
            let j = i + random.below(n - i);
            self.order.swap(i, j);
        }
        into.clear();
        into.extend_from_slice(&self.order[..self.size]);
        into.sort_unstable();
    }
}

pub struct Options {
    pub seed: u64,
    /// Random sets for the first estimate and for the mean score that
    /// normalises.
    pub permutations: usize,
    /// Sets in the sample that is split at each level; an odd number.
    pub sample_size: usize,
    /// Stop below this p-value.
    pub smallest: f64,
}

/// What became of one score.
#[derive(Clone, Copy, Debug)]
pub struct Significance {
    /// The score over the mean of the random scores of its sign.
    pub normalized: f64,
    pub p_value: f64,
    /// Standard error of log2 of the p-value; NaN when it is only a bound.
    pub log2_error: f64,
    /// The p-value is below `p_value`, not equal to it.
    pub bound: bool,
}

/// The significance of several scores of sets that all have `size` genes.
/// `stop` is asked now and then whether to give up.
pub fn significance(
    ranking: &Ranking,
    size: usize,
    scores: &[f64],
    options: &Options,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Significance>> {
    let n = ranking.genes();
    let unknown = Significance {
        normalized: f64::NAN,
        p_value: f64::NAN,
        log2_error: f64::NAN,
        bound: false,
    };
    if size == 0 || size >= n {
        return Some(vec![unknown; scores.len()]);
    }
    let mut random = Random::new(&[options.seed, size as u64]);
    let mut sets = Sets::new(n, size);
    let mut set = Vec::with_capacity(size);
    let mut null = Vec::with_capacity(options.permutations);
    for _ in 0..options.permutations {
        sets.draw(&mut random, &mut set);
        null.push(ranking.quick(&set));
    }
    if stop() {
        return None;
    }
    let mut out = vec![unknown; scores.len()];
    for sign in [1.0, -1.0] {
        let same: Vec<f64> = null.iter().map(|s| s * sign).filter(|s| *s > 0.0).collect();
        if same.is_empty() {
            continue;
        }
        let mean = same.iter().sum::<f64>() / same.len() as f64;
        let levels_error = |p: f64| {
            let m = (options.sample_size / 2) as f64;
            let each = trigamma(m + 1.0) - trigamma(options.sample_size as f64 + 1.0);
            (-p.log2() * each).sqrt() / std::f64::consts::LN_2
        };
        let mut left = Vec::new();
        for (i, score) in scores.iter().enumerate() {
            let score = score * sign;
            if score.is_nan() || score <= 0.0 {
                continue;
            }
            let beyond = same.iter().filter(|s| **s >= score).count() as f64;
            let all = same.len() as f64;
            // The observed set is one of the possible ones, so the p-value
            // is never zero (Phipson & Smyth 2010).
            let p = (beyond + 1.0) / (all + 1.0);
            let error =
                (trigamma(beyond + 1.0) - trigamma(all + 1.0)).sqrt() / std::f64::consts::LN_2;
            out[i] = Significance {
                normalized: sign * score / mean,
                p_value: p,
                log2_error: error,
                bound: false,
            };
            if error > levels_error(p) {
                left.push((i, score));
            }
        }
        if left.is_empty() {
            continue;
        }
        left.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut random = Random::new(&[options.seed, size as u64, (sign < 0.0) as u64 + 1]);
        for (i, p, variance, bound) in
            split(ranking, &mut sets, &left, sign, options, &mut random, stop)?
        {
            out[i].p_value = p;
            out[i].log2_error = variance.sqrt() / std::f64::consts::LN_2;
            out[i].bound = bound;
        }
    }
    Some(out)
}

/// A set of the sample, laid out so that the score after an exchange of one
/// gene takes a few passes over plain numbers.
#[derive(Clone)]
struct Member {
    hits: Vec<u32>,
    /// Weight of the hits before each, and of all at the end.
    weight: Vec<f64>,
    /// Misses before the step of each hit, and after it.
    before: Vec<f64>,
    after: Vec<f64>,
    score: f64,
}

/// The highest `after` and lowest `before` of some hits, each `weight` moved
/// by `a` and each number of hits by `shift`.
#[inline]
fn reach(
    weight: &[f64],
    before: &[f64],
    after: &[f64],
    (a, shift): (f64, f64),
    (up, down): (f64, f64),
) -> (f64, f64) {
    // Four at a time, which the compiler turns into vector instructions.
    const N: usize = 4;
    let k = before.len();
    let (mut high, mut low) = ([0.0f64; N], [0.0f64; N]);
    let whole = k - k % N;
    let (first, next) = (&weight[..k], &weight[1..=k]);
    for (((w, v), b), e) in first[..whole]
        .chunks_exact(N)
        .zip(next[..whole].chunks_exact(N))
        .zip(before[..whole].chunks_exact(N))
        .zip(after[..whole].chunks_exact(N))
    {
        for i in 0..N {
            let x = (w[i] + a) * up - (b[i] - shift) * down;
            let y = (v[i] + a) * up - (e[i] - shift) * down;
            low[i] = if x < low[i] { x } else { low[i] };
            high[i] = if y > high[i] { y } else { high[i] };
        }
    }
    let (mut top, mut bottom) = (0.0f64, 0.0f64);
    for i in 0..N {
        top = top.max(high[i]);
        bottom = bottom.min(low[i]);
    }
    for j in whole..k {
        bottom = bottom.min((first[j] + a) * up - (before[j] - shift) * down);
        top = top.max((next[j] + a) * up - (after[j] - shift) * down);
    }
    (top, bottom)
}

impl Member {
    fn new(hits: Vec<u32>) -> Self {
        Self {
            hits,
            weight: Vec::new(),
            before: Vec::new(),
            after: Vec::new(),
            score: 0.0,
        }
    }

    fn lay_out(&mut self, ranking: &Ranking) {
        self.weight.clear();
        self.before.clear();
        self.after.clear();
        let mut sum = 0.0;
        self.weight.push(0.0);
        for (i, &h) in self.hits.iter().enumerate() {
            let h = h as usize;
            sum += ranking.weight[h];
            self.weight.push(sum);
            self.before.push(ranking.start[h] as f64 - i as f64);
            self.after.push(ranking.end[h] as f64 - (i + 1) as f64);
        }
    }

    /// The score with the hit at `out` exchanged for `gene`, whose place among
    /// the hits is `place`.
    fn exchanged(&self, ranking: &Ranking, out: usize, gene: usize, place: usize) -> f64 {
        let k = self.hits.len();
        let (gone, new) = (
            ranking.weight[self.hits[out] as usize],
            ranking.weight[gene],
        );
        let total = self.weight[k] - gone + new;
        if total <= 0.0 {
            return 0.0;
        }
        let scale = (1.0 / total, 1.0 / (ranking.genes() - k) as f64);
        let part = |from: usize, to: usize, moved: (f64, f64)| {
            reach(
                &self.weight[from..=to],
                &self.before[from..to],
                &self.after[from..to],
                moved,
                scale,
            )
        };
        let (head, middle, at, sum) = if place <= out {
            (
                place,
                part(place, out, (new, 1.0)),
                place,
                self.weight[place],
            )
        } else {
            (
                out,
                part(out + 1, place, (-gone, -1.0)),
                place - 1,
                self.weight[place] - gone,
            )
        };
        let tail = if place <= out { out + 1 } else { place };
        let first = part(0, head, (0.0, 0.0));
        let last = part(tail, k, (new - gone, 0.0));
        let own_low = sum * scale.0 - (ranking.start[gene] as f64 - at as f64) * scale.1;
        let own_high =
            (sum + new) * scale.0 - (ranking.end[gene] as f64 - (at + 1) as f64) * scale.1;
        let high = first.0.max(middle.0).max(last.0).max(own_high);
        let low = first.1.min(middle.1).min(last.1).min(own_low);
        if high >= -low {
            high
        } else {
            low
        }
    }

    fn exchange(&mut self, ranking: &Ranking, out: usize, gene: usize, place: usize) {
        let gone = ranking.weight[self.hits[out] as usize];
        let new = ranking.weight[gene];
        let at = if place <= out {
            self.hits.copy_within(place..out, place + 1);
            self.weight.copy_within(place..out, place + 1);
            self.before.copy_within(place..out, place + 1);
            self.after.copy_within(place..out, place + 1);
            for j in place + 1..=out {
                self.weight[j] += new;
                self.before[j] -= 1.0;
                self.after[j] -= 1.0;
            }
            place
        } else {
            self.hits.copy_within(out + 1..place, out);
            self.weight.copy_within(out + 1..place, out);
            self.before.copy_within(out + 1..place, out);
            self.after.copy_within(out + 1..place, out);
            for j in out..place - 1 {
                self.weight[j] -= gone;
                self.before[j] += 1.0;
                self.after[j] += 1.0;
            }
            self.weight[place - 1] = self.weight[place] - gone;
            place - 1
        };
        let tail = if place <= out { out + 1 } else { place };
        for w in &mut self.weight[tail..] {
            *w += new - gone;
        }
        self.hits[at] = gene as u32;
        self.before[at] = ranking.start[gene] as f64 - at as f64;
        self.after[at] = ranking.end[gene] as f64 - (at + 1) as f64;
    }
}

/// The multilevel split for the scores `wanted`, sorted from low to high:
/// for each its index, p-value, variance of the log of it, and whether it is
/// only a bound.
fn split(
    ranking: &Ranking,
    sets: &mut Sets,
    wanted: &[(usize, f64)],
    sign: f64,
    options: &Options,
    random: &mut Random,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<(usize, f64, f64, bool)>> {
    let (n, size, z) = (ranking.genes(), sets.size, options.sample_size);
    // The sample starts as random sets whose score has the sign.
    let mut sample: Vec<Member> = Vec::with_capacity(z);
    let mut tries = 0usize;
    while sample.len() < z {
        let mut set = Vec::with_capacity(size);
        sets.draw(random, &mut set);
        let score = sign * ranking.quick(&set);
        if score > 0.0 {
            let mut member = Member::new(set);
            member.score = score;
            sample.push(member);
        }
        tries += 1;
        if tries > 2000 * z || (tries % 1000 == 0 && stop()) {
            // So few random sets have this sign that there is nothing to
            // compare with; the first estimate stands.
            return if stop() { None } else { Some(Vec::new()) };
        }
    }
    let mut out = Vec::with_capacity(wanted.len());
    let mut wanted = wanted.iter().copied().peekable();
    let (mut log_p, mut variance) = (0.0f64, 0.0f64);
    while wanted.peek().is_some() {
        if stop() {
            return None;
        }
        let mut scores: Vec<f64> = sample.iter().map(|s| s.score).collect();
        scores.sort_by(f64::total_cmp);
        let level = scores[z / 2];
        let above = scores.iter().filter(|s| **s > level).count();
        while let Some(&(i, score)) = wanted.peek() {
            if score > level && above > 0 {
                break;
            }
            let share = scores.iter().filter(|s| **s >= score).count() as f64 / z as f64;
            if share > 0.0 {
                let here = (1.0 - share) / (share * z as f64);
                out.push((i, log_p.exp() * share, variance + here, false));
            } else {
                // No set of the sample can be moved any higher.
                out.push((i, log_p.exp() / z as f64, f64::NAN, true));
            }
            wanted.next();
        }
        if wanted.peek().is_none() {
            break;
        }
        // The share above the m-th of z values is a Beta variable, whose log
        // has this mean and variance.
        log_p += digamma(above as f64 + 1.0) - digamma(z as f64 + 1.0);
        variance += trigamma(above as f64 + 1.0) - trigamma(z as f64 + 1.0);
        if log_p < options.smallest.ln() {
            out.extend(wanted.map(|(i, _)| (i, options.smallest, f64::NAN, true)));
            break;
        }
        let survivors: Vec<usize> = (0..z).filter(|&i| sample[i].score > level).collect();
        for i in 0..z {
            if sample[i].score <= level {
                let from = survivors[random.below(survivors.len())];
                sample[i] = sample[from].clone();
            }
        }
        // Exchange one gene at a time until, over the sample, each set has
        // had as many exchanges as it has genes, and forty at least: with
        // fewer, the copies stay too much alike near the highest scores and
        // the p-value comes out too small.
        let enough = z * size.max(40);
        let round = size.div_ceil(4);
        let (mut accepted, mut proposed) = (0usize, 0usize);
        for member in &mut sample {
            member.lay_out(ranking);
        }
        while accepted < enough && proposed < 60 * enough {
            for member in &mut sample {
                for _ in 0..round {
                    let leaves = random.below(size);
                    let gene = random.below(n);
                    let Err(place) = member.hits.binary_search(&(gene as u32)) else {
                        continue;
                    };
                    if sign * member.exchanged(ranking, leaves, gene, place) > level {
                        member.exchange(ranking, leaves, gene, place);
                        accepted += 1;
                    }
                }
                proposed += round;
            }
            if stop() {
                return None;
            }
        }
        for member in &mut sample {
            member.score = sign * ranking.quick(&member.hits);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(sample_size: usize) -> Options {
        Options {
            seed: 1,
            permutations: 1000,
            sample_size,
            smallest: 1e-50,
        }
    }

    #[test]
    fn the_score_is_the_furthest_point_of_the_running_sum() {
        let scores = [5.0, 4.0, 3.0, 1.0, -2.0, -3.0];
        let r = Ranking::new(&scores, 1.0, false);
        // Up 5/8 at the first gene, down 1/4 at the second, up 3/8.
        let e = r.score(&[0, 2]);
        assert!((e.score - 0.75).abs() < 1e-12 && e.at == 3, "{e:?}");
        let e = r.score(&[3, 5]);
        assert!((e.score + 0.75).abs() < 1e-12 && e.at == 3, "{e:?}");
        assert_eq!(r.quick(&[0, 2]), r.score(&[0, 2]).score);
        let walk = r.running_sum(&[0, 2]);
        assert_eq!(walk.first(), Some(&(0, 0.0)));
        assert_eq!(walk.last().unwrap().0, 6);
    }

    #[test]
    fn equal_scores_count_as_one_step() {
        let scores = [3.0, 2.0, 2.0, 2.0, 1.0, -1.0];
        let r = Ranking::new(&scores, 1.0, true);
        assert_eq!(r.tied(), 3);
        let all: Vec<f64> = (1..4).map(|h| r.score(&[0, h]).score).collect();
        assert!(all.iter().all(|s| (s - all[0]).abs() < 1e-12), "{all:?}");
        for set in [[0u32, 1], [1, 4], [2, 5], [4, 5]] {
            assert!((r.quick(&set) - r.score(&set).score).abs() < 1e-12);
        }
    }

    #[test]
    fn an_exchange_gives_the_score_of_the_new_set() {
        let scores: Vec<f64> = (0..90)
            .map(|i| (4.0 - 0.1 * i as f64 / 2.0).round())
            .collect();
        for (weight, together) in [(1.0, true), (0.0, true), (1.3, false)] {
            let r = Ranking::new(&scores, weight, together);
            let mut random = Random::new(&[3]);
            let mut hits = Vec::new();
            Sets::new(90, 17).draw(&mut random, &mut hits);
            let mut member = Member::new(hits);
            member.lay_out(&r);
            for _ in 0..500 {
                let (out, gene) = (random.below(17), random.below(90));
                let Err(place) = member.hits.binary_search(&(gene as u32)) else {
                    continue;
                };
                let score = member.exchanged(&r, out, gene, place);
                member.exchange(&r, out, gene, place);
                assert!((score - r.quick(&member.hits)).abs() < 1e-12);
                let mut fresh = Member::new(member.hits.clone());
                fresh.lay_out(&r);
                assert_eq!(
                    (&fresh.before, &fresh.after),
                    (&member.before, &member.after)
                );
                for (a, b) in fresh.weight.iter().zip(&member.weight) {
                    assert!((a - b).abs() < 1e-9);
                }
            }
        }
    }

    /// Every set of three genes out of forty, against the split.
    #[test]
    fn p_values_match_a_full_count() {
        let scores: Vec<f64> = (0..40).map(|i| 4.0 - 0.19 * i as f64).collect();
        let r = Ranking::new(&scores, 1.0, false);
        let mut all = Vec::new();
        for a in 0..40u32 {
            for b in a + 1..40 {
                for c in b + 1..40 {
                    all.push(r.quick(&[a, b, c]));
                }
            }
        }
        let exact = |s: f64| {
            let same = all.iter().filter(|x| **x * s > 0.0).count() as f64;
            all.iter()
                .filter(|x| **x * s > 0.0 && x.abs() >= s.abs())
                .count() as f64
                / same
        };
        let wanted: Vec<f64> = [[0, 1, 2], [0, 1, 5], [1, 4, 6], [37, 38, 39], [30, 36, 39]]
            .iter()
            .map(|s| r.quick(s))
            .collect();
        let mut mean = vec![0.0; wanted.len()];
        for seed in 0..20 {
            let options = Options {
                seed,
                ..options(101)
            };
            let got = significance(&r, 3, &wanted, &options, &|| false).unwrap();
            for (mean, got) in mean.iter_mut().zip(got) {
                *mean += got.p_value.log2() / 20.0;
            }
        }
        for (score, mean) in wanted.iter().zip(mean) {
            let off = mean - exact(*score).log2();
            println!(
                "{score:.3}: exact {:.3e}, log2 apart {off:.3}",
                exact(*score)
            );
            assert!(off.abs() < 0.35);
        }
    }
}
