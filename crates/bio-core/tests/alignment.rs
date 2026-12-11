use bio_core::alignment::*;

#[test]
fn test_identical_sequences() {
    let params = AlignParams::default();
    let result = align("ACGT", "ACGT", &params);
    assert_eq!(result.identity, 1.0);
    assert_eq!(result.gaps, 0);
    assert_eq!(result.score, 8); // 4 * match_score(2)
}

#[test]
fn test_global_with_gap() {
    let params = AlignParams {
        match_score: 2,
        mismatch_score: -1,
        gap_open: -5,
        gap_extend: -1,
        mode: AlignMode::Global,
        matrix: None,
    };
    let result = align("ACGT", "AGT", &params);
    assert!(result.aligned1.contains('-') || result.aligned2.contains('-'));
}

#[test]
fn test_local_alignment() {
    let params = AlignParams {
        match_score: 2,
        mismatch_score: -1,
        gap_open: -5,
        gap_extend: -1,
        mode: AlignMode::Local,
        matrix: None,
    };
    let result = align("XXXACGTXXX", "ACGT", &params);
    assert!(result.score > 0);
    // Local alignment should find the matching region
    assert!(result.identity > 0.5);
}

#[test]
fn test_edit_distance_known() {
    assert_eq!(edit_distance("kitten", "sitting"), 3);
    assert_eq!(edit_distance("", "abc"), 3);
    assert_eq!(edit_distance("abc", "abc"), 0);
}

#[test]
fn test_hamming_equal_length() {
    assert_eq!(hamming_distance("ACGT", "ACGT").unwrap(), 0);
    assert_eq!(hamming_distance("ACGT", "TGCA").unwrap(), 4);
    assert_eq!(hamming_distance("ACGT", "ACGA").unwrap(), 1);
}

#[test]
fn test_hamming_unequal_length() {
    assert!(hamming_distance("ACGT", "ACG").is_err());
}

#[test]
fn test_blosum62_known_pair() {
    // A-A should be 4 in BLOSUM62
    let a_idx = aa_index('A').unwrap();
    assert_eq!(BLOSUM62[a_idx][a_idx], 4);
    // W-W should be 11
    let w_idx = aa_index('W').unwrap();
    assert_eq!(BLOSUM62[w_idx][w_idx], 11);
}

#[test]
fn test_scoring_matrix_lookup() {
    assert!(scoring_matrix("blosum62").is_some());
    assert!(scoring_matrix("pam250").is_some());
    assert!(scoring_matrix("blosum45").is_some());
    assert!(scoring_matrix("unknown").is_none());
}

/// The score of two aligned strings under affine gaps: each run of '-' in one
/// row costs `gap_open + gap_extend * length`.
fn rescore(a: &str, b: &str, p: &AlignParams) -> i32 {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    assert_eq!(a.len(), b.len());
    let mut score = 0;
    let mut gap_in: Option<u8> = None;
    for k in 0..a.len() {
        let gap = if a[k] == b'-' {
            Some(1)
        } else if b[k] == b'-' {
            Some(2)
        } else {
            None
        };
        match gap {
            Some(row) => {
                if gap_in != Some(row) {
                    score += p.gap_open;
                }
                score += p.gap_extend;
            }
            None if a[k].eq_ignore_ascii_case(&b[k]) => score += p.match_score,
            None => score += p.mismatch_score,
        }
        gap_in = gap;
    }
    score
}

#[test]
fn affine_gap_strings_score_what_the_score_says() {
    // align("GGT", "G", "global", 1, -1, -1, -4) said -5 with the strings
    // GGT / -G-, which score -9: one gap of two is -6, two gaps of one -10.
    let params = AlignParams {
        match_score: 1,
        mismatch_score: -1,
        gap_open: -4,
        gap_extend: -1,
        mode: AlignMode::Global,
        matrix: None,
    };
    let r = align("GGT", "G", &params);
    assert_eq!(r.score, -5);
    assert_eq!(rescore(&r.aligned1, &r.aligned2, &params), -5, "{r:?}");

    // Random pairs in every mode: the strings must score the reported score.
    let mut state: u64 = 0x5EED_0000_A1F1_0001;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for mode in [
        AlignMode::Global,
        AlignMode::Local,
        AlignMode::Semiglobal,
        AlignMode::Overlap,
        AlignMode::Fitting,
    ] {
        for _ in 0..300 {
            let la = (next() % 12) as usize;
            let lb = (next() % 12) as usize;
            let a: String = (0..la)
                .map(|_| b"ACGT"[(next() % 4) as usize] as char)
                .collect();
            let b: String = (0..lb)
                .map(|_| b"ACGT"[(next() % 4) as usize] as char)
                .collect();
            let params = AlignParams {
                match_score: 1 + (next() % 3) as i32,
                mismatch_score: -((next() % 3) as i32) - 1,
                gap_open: -((next() % 6) as i32),
                gap_extend: -((next() % 3) as i32) - 1,
                mode,
                matrix: None,
            };
            let r = align(&a, &b, &params);
            assert_eq!(
                rescore(&r.aligned1, &r.aligned2, &params),
                r.score,
                "{mode:?} {a:?} {b:?} {params:?} -> {r:?}"
            );
        }
    }
}
