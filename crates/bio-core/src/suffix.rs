//! Suffix arrays and the LCP array beside them.
//!
//! These are the foundation the string problems stand on: repeats, longest
//! common substrings, the Burrows-Wheeler transform, and pattern matching that
//! does not rescan the text. Nothing in the tree could build any of them, which
//! is what an external problem set is good at showing — Rosalind's Textbook
//! Track named suffix structures as one of three gaps, and four of its
//! Stronghold problems wait on the same thing.
//!
//! Positions are 0-based, and no sentinel is added. Rosalind's formulations put
//! the `$` in the input themselves, so inventing one here would shift every
//! answer by one and silently disagree with the published output.

/// Sort the suffixes of `text`, returning their starting positions.
///
/// SA-IS (Nong, Zhang and Chan, 2009): linear time. The suffixes are typed S
/// or L by whether they sort below or above the next one; the leftmost S
/// suffixes of each run (LMS) are sorted first, by sorting their substrings
/// and, where two are equal, the shorter string their order defines, one
/// level down; every other suffix then takes its place in two scans that
/// induce L suffixes from the left and S suffixes from the right.
///
/// It replaced prefix doubling, O(n log² n), which took 29 ms for 200 kb. A
/// string has one suffix array, so the answer is the same; the tests check it
/// against the doubling version, kept there as the reference.
///
/// Positions count characters, so text beyond ASCII sorts by code point and
/// each position names a character, not a byte.
pub fn suffix_array(text: &str) -> Vec<usize> {
    // Positions and symbols are kept as u32: the work is reading and writing
    // these arrays at scattered places, so half the bytes is nearly half the
    // time. A text of four billion characters would not fit in memory as
    // these arrays anyway.
    let sorted = if text.is_ascii() {
        let symbols: Vec<u32> = text.bytes().map(u32::from).collect();
        sa_is(&symbols, 255)
    } else {
        // Code points renumbered in order, so the buckets are only as many
        // as the distinct characters.
        let chars: Vec<char> = text.chars().collect();
        let mut alphabet = chars.clone();
        alphabet.sort_unstable();
        alphabet.dedup();
        let symbols: Vec<u32> = chars
            .iter()
            .map(|c| alphabet.binary_search(c).expect("in the alphabet") as u32)
            .collect();
        sa_is(&symbols, alphabet.len() - 1)
    };
    sorted.into_iter().map(|i| i as usize).collect()
}

/// The suffix array of `s`, whose symbols are 0..=upper. The end of the
/// string sorts before every symbol, and no sentinel is added.
fn sa_is(s: &[u32], upper: usize) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let n = s.len();
    assert!(n < NONE as usize, "suffix_array: the text is too long");
    match n {
        0 => return Vec::new(),
        1 => return vec![0],
        2 => return if s[0] < s[1] { vec![0, 1] } else { vec![1, 0] },
        _ => {}
    }

    // S (true) sorts below the suffix after it, L (false) above; the last
    // suffix is L, since the end sorts first.
    let mut is_s = vec![false; n];
    for i in (0..n - 1).rev() {
        is_s[i] = if s[i] == s[i + 1] {
            is_s[i + 1]
        } else {
            s[i] < s[i + 1]
        };
    }

    // Each symbol's bucket holds its L suffixes, then its S suffixes.
    // start_l[c] is where c's L suffixes begin, start_s[c] its S suffixes.
    let mut start_l = vec![0u32; upper + 2];
    let mut start_s = vec![0u32; upper + 1];
    for i in 0..n {
        if is_s[i] {
            start_l[s[i] as usize + 1] += 1;
        } else {
            start_s[s[i] as usize] += 1;
        }
    }
    for c in 0..=upper {
        start_s[c] += start_l[c];
        start_l[c + 1] += start_s[c];
    }

    let mut sa = vec![NONE; n];
    let induce = |sa: &mut Vec<u32>, lms: &[u32]| {
        sa.fill(NONE);
        let mut next = start_s.clone();
        for &d in lms {
            let c = s[d as usize] as usize;
            sa[next[c] as usize] = d;
            next[c] += 1;
        }
        // L suffixes, left to right, each from the suffix after it.
        let mut next = start_l.clone();
        let c = s[n - 1] as usize;
        sa[next[c] as usize] = (n - 1) as u32;
        next[c] += 1;
        for i in 0..n {
            let v = sa[i];
            if v != NONE && v >= 1 && !is_s[v as usize - 1] {
                let c = s[v as usize - 1] as usize;
                sa[next[c] as usize] = v - 1;
                next[c] += 1;
            }
        }
        // S suffixes, right to left, filling each bucket from its end.
        let mut end = start_l.clone();
        for i in (0..n).rev() {
            let v = sa[i];
            if v != NONE && v >= 1 && is_s[v as usize - 1] {
                let c = s[v as usize - 1] as usize + 1;
                end[c] -= 1;
                sa[end[c] as usize] = v - 1;
            }
        }
    };

    let lms: Vec<u32> = (1..n)
        .filter(|&i| is_s[i] && !is_s[i - 1])
        .map(|i| i as u32)
        .collect();
    let m = lms.len();
    let mut lms_index = vec![NONE; n];
    for (k, &i) in lms.iter().enumerate() {
        lms_index[i as usize] = k as u32;
    }
    induce(&mut sa, &lms);

    if m > 0 {
        // The LMS suffixes now stand in the order of their LMS substrings.
        let sorted: Vec<u32> = sa
            .iter()
            .copied()
            .filter(|&v| lms_index[v as usize] != NONE)
            .collect();
        // Name each substring; equal substrings share a name.
        let mut names = vec![0u32; m];
        let mut name = 0u32;
        for k in 1..m {
            let (mut l, mut r) = (sorted[k - 1] as usize, sorted[k] as usize);
            let end_l = lms
                .get(lms_index[l] as usize + 1)
                .map_or(n, |&e| e as usize);
            let end_r = lms
                .get(lms_index[r] as usize + 1)
                .map_or(n, |&e| e as usize);
            let mut same = end_l - l == end_r - r;
            if same {
                while l < end_l && s[l] == s[r] {
                    l += 1;
                    r += 1;
                }
                if l == n || s[l] != s[r] {
                    same = false;
                }
            }
            if !same {
                name += 1;
            }
            names[lms_index[sorted[k] as usize] as usize] = name;
        }
        // Where names repeat, their order is the suffix array of the names.
        let order = sa_is(&names, name as usize);
        let sorted: Vec<u32> = order.iter().map(|&k| lms[k as usize]).collect();
        induce(&mut sa, &sorted);
    }
    sa
}

/// Longest common prefix between each suffix and the one before it in `sa`.
///
/// `lcp[i]` compares `sa[i]` with `sa[i - 1]`; `lcp[0]` is 0, having nothing
/// before it. Kasai's algorithm, which is linear because the match length can
/// only fall by one between consecutive text positions, so the total it walks
/// back is bounded by the total it walks forward.
///
/// Lengths count characters, as [`suffix_array`]'s positions do.
pub fn lcp_array(text: &str, sa: &[usize]) -> Vec<usize> {
    if text.is_ascii() {
        lcp_array_of(text.as_bytes(), sa)
    } else {
        let chars: Vec<char> = text.chars().collect();
        lcp_array_of(&chars, sa)
    }
}

fn lcp_array_of<T: PartialEq>(bytes: &[T], sa: &[usize]) -> Vec<usize> {
    let n = bytes.len();
    if n == 0 || sa.len() != n {
        return vec![0; sa.len()];
    }

    let mut rank = vec![0usize; n];
    for (position, &start) in sa.iter().enumerate() {
        rank[start] = position;
    }

    let mut lcp = vec![0usize; n];
    let mut matched = 0usize;
    for start in 0..n {
        if rank[start] == 0 {
            matched = 0;
            continue;
        }
        let previous = sa[rank[start] - 1];
        while start + matched < n
            && previous + matched < n
            && bytes[start + matched] == bytes[previous + matched]
        {
            matched += 1;
        }
        lcp[rank[start]] = matched;
        matched = matched.saturating_sub(1);
    }

    lcp
}

#[cfg(test)]
/// Prefix doubling, O(n log² n): the reference SA-IS is checked against.
fn suffix_array_doubling<T>(symbols: &[T], code: impl Fn(&T) -> i64) -> Vec<usize> {
    let n = symbols.len();
    if n == 0 {
        return Vec::new();
    }

    let mut sa: Vec<usize> = (0..n).collect();
    // Rank by first character to begin with. i64 so the "past the end" rank can
    // be -1 and sort before every real character.
    let mut rank: Vec<i64> = symbols.iter().map(code).collect();
    let mut next = vec![0i64; n];

    let mut span = 1usize;
    while span < n {
        // The key for a suffix is its own rank paired with the rank of the
        // suffix `span` further on — which is what makes each round double the
        // length being compared.
        let key = |rank: &[i64], i: usize| -> (i64, i64) {
            (rank[i], if i + span < n { rank[i + span] } else { -1 })
        };

        sa.sort_by(|&a, &b| key(&rank, a).cmp(&key(&rank, b)));

        next[sa[0]] = 0;
        for position in 1..n {
            let previous = key(&rank, sa[position - 1]);
            let current = key(&rank, sa[position]);
            next[sa[position]] = next[sa[position - 1]] + i64::from(previous != current);
        }
        rank.copy_from_slice(&next);

        // Every suffix has its own rank, so no further round can reorder them.
        if rank[sa[n - 1]] == (n - 1) as i64 {
            break;
        }
        span *= 2;
    }

    sa
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(text: &str) -> Vec<usize> {
        if text.is_ascii() {
            suffix_array_doubling(text.as_bytes(), |&b| i64::from(b))
        } else {
            let chars: Vec<char> = text.chars().collect();
            suffix_array_doubling(&chars, |&c| i64::from(u32::from(c)))
        }
    }

    /// SA-IS against prefix doubling on many strings: every length up to 60
    /// over alphabets of one to four letters, where repeats and the
    /// recursion are densest, then longer and mixed ones.
    #[test]
    fn sa_is_agrees_with_prefix_doubling() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |bound: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % bound
        };
        for alphabet in ["a", "ab", "abc", "ACGT"] {
            let letters: Vec<char> = alphabet.chars().collect();
            for length in 0..=60 {
                for _ in 0..20 {
                    let text: String = (0..length)
                        .map(|_| letters[next(letters.len() as u64) as usize])
                        .collect();
                    assert_eq!(suffix_array(&text), reference(&text), "{text:?}");
                }
            }
        }
        for length in [1000, 4096, 20_000] {
            let text: String = (0..length)
                .map(|_| ['A', 'C', 'G', 'T'][next(4) as usize])
                .collect();
            assert_eq!(suffix_array(&text), reference(&text));
        }
        for text in [
            "mississippi",
            "abracadabra$",
            &"ab".repeat(500),
            &"aab".repeat(333),
            &"z".repeat(1000),
            "naïve café éa",
            "ACGT~\u{7f}\u{0}",
            "ééééa",
        ] {
            assert_eq!(suffix_array(text), reference(text), "{text:?}");
        }
    }

    /// Positions and lengths count characters: "éa" has two suffixes, and
    /// "a" < "éa" by code point.
    #[test]
    fn text_beyond_ascii_counts_characters() {
        assert_eq!(suffix_array("éa"), vec![1, 0]);
        // "aéaé": suffixes a-é-a-é (0), é-a-é (1), a-é (2), é (3).
        let sa = suffix_array("aéaé");
        assert_eq!(sa, vec![2, 0, 3, 1]);
        assert_eq!(lcp_array("aéaé", &sa), vec![0, 2, 0, 1]);
    }

    /// The answer Rosalind publishes for BA9G's sample.
    #[test]
    fn ba9g_sample() {
        let sa = suffix_array("AACGATAGCGGTAGA$");
        assert_eq!(
            sa,
            vec![15, 14, 0, 1, 12, 6, 4, 2, 8, 13, 3, 7, 9, 10, 11, 5]
        );
    }

    #[test]
    fn banana() {
        // Suffixes of "banana$", sorted: $, a$, ana$, anana$, banana$, na$, nana$
        assert_eq!(suffix_array("banana$"), vec![6, 5, 3, 1, 0, 4, 2]);
    }

    #[test]
    fn empty_and_single() {
        assert_eq!(suffix_array(""), Vec::<usize>::new());
        assert_eq!(suffix_array("A"), vec![0]);
    }

    #[test]
    fn every_suffix_appears_once_and_in_order() {
        let text = "MISSISSIPPI$";
        let sa = suffix_array(text);
        let mut seen = sa.clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..text.len()).collect::<Vec<_>>());
        for pair in sa.windows(2) {
            assert!(
                text[pair[0]..] < text[pair[1]..],
                "suffixes out of order at {pair:?}"
            );
        }
    }

    #[test]
    fn lcp_matches_the_suffixes_it_describes() {
        let text = "banana$";
        let sa = suffix_array(text);
        let lcp = lcp_array(text, &sa);
        assert_eq!(lcp[0], 0, "nothing precedes the first suffix");
        for i in 1..sa.len() {
            let a = &text[sa[i - 1]..];
            let b = &text[sa[i]..];
            let shared = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
            assert_eq!(lcp[i], shared, "lcp[{i}] disagrees with the suffixes");
        }
    }

    #[test]
    fn a_run_of_one_character_is_handled() {
        // Worst case for prefix doubling: every suffix shares a prefix with the
        // next, so the ranks only separate on the last round.
        let sa = suffix_array("AAAAAAAA");
        assert_eq!(sa, vec![7, 6, 5, 4, 3, 2, 1, 0]);
        let lcp = lcp_array("AAAAAAAA", &sa);
        assert_eq!(lcp, vec![0, 1, 2, 3, 4, 5, 6, 7]);
    }
}
