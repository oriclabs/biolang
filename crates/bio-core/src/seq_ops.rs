//! Pure sequence algorithms operating on `&str`. No framework dependencies.

/// Detected molecule type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoleculeType {
    Dna,
    Rna,
    Ambiguous,
}

/// An open reading frame found in a nucleotide sequence.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Orf {
    pub start: usize,
    pub end: usize,
    pub frame: usize,
    pub protein: String,
}

// ── Validation ───────────────────────────────────────────────────────

/// Returns `true` if every character is a valid DNA base (A, T, G, C, N), case-insensitive.
pub fn is_valid_dna(seq: &str) -> bool {
    seq.bytes()
        .all(|b| matches!(b.to_ascii_uppercase(), b'A' | b'T' | b'G' | b'C' | b'N'))
}

/// Returns `true` if every character is an IUPAC DNA code (A, C, G, T and the
/// ambiguity codes R, Y, S, W, K, M, B, D, H, V, N), case-insensitive. The
/// alphabet `dna()` accepts.
pub fn is_iupac_dna(seq: &str) -> bool {
    seq.bytes().all(|b| {
        matches!(
            b.to_ascii_uppercase(),
            b'A' | b'C'
                | b'G'
                | b'T'
                | b'R'
                | b'Y'
                | b'S'
                | b'W'
                | b'K'
                | b'M'
                | b'B'
                | b'D'
                | b'H'
                | b'V'
                | b'N'
        )
    })
}

/// Returns `true` if every character is an IUPAC RNA code (A, C, G, U and the
/// ambiguity codes), case-insensitive. The alphabet `rna()` accepts.
pub fn is_iupac_rna(seq: &str) -> bool {
    seq.bytes().all(|b| {
        matches!(
            b.to_ascii_uppercase(),
            b'A' | b'C'
                | b'G'
                | b'U'
                | b'R'
                | b'Y'
                | b'S'
                | b'W'
                | b'K'
                | b'M'
                | b'B'
                | b'D'
                | b'H'
                | b'V'
                | b'N'
        )
    })
}

/// Returns `true` if every character is an IUPAC amino-acid code (the 20
/// standard residues with B, Z, J, X, U and O: every letter) or a `*` stop,
/// case-insensitive.
pub fn is_iupac_protein(seq: &str) -> bool {
    seq.bytes().all(|b| b == b'*' || b.is_ascii_alphabetic())
}

/// Returns `true` if every character is a valid RNA base (A, U, G, C, N), case-insensitive.
pub fn is_valid_rna(seq: &str) -> bool {
    seq.bytes()
        .all(|b| matches!(b.to_ascii_uppercase(), b'A' | b'U' | b'G' | b'C' | b'N'))
}

/// Returns `true` if every character is a valid nucleotide (A, C, G, T, U, N, -), case-insensitive.
pub fn is_valid_nucleotide(seq: &str) -> bool {
    seq.bytes().all(|b| {
        matches!(
            b.to_ascii_uppercase(),
            b'A' | b'C' | b'G' | b'T' | b'U' | b'N' | b'-'
        )
    })
}

/// Detect whether a sequence is DNA, RNA, or ambiguous.
pub fn detect_molecule(seq: &str) -> MoleculeType {
    let has_t = seq.bytes().any(|b| b == b'T' || b == b't');
    let has_u = seq.bytes().any(|b| b == b'U' || b == b'u');
    match (has_t, has_u) {
        (true, false) => MoleculeType::Dna,
        (false, true) => MoleculeType::Rna,
        _ => MoleculeType::Ambiguous,
    }
}

// ── Transcription ────────────────────────────────────────────────────

/// Transcribe DNA to RNA (T → U), preserving case.
pub fn transcribe(dna: &str) -> String {
    dna.bytes()
        .map(|b| match b {
            b'T' => b'U',
            b't' => b'u',
            _ => b,
        })
        .map(|b| b as char)
        .collect()
}

/// Back-transcribe RNA to DNA (U → T), preserving case.
pub fn back_transcribe(rna: &str) -> String {
    rna.bytes()
        .map(|b| match b {
            b'U' => b'T',
            b'u' => b't',
            _ => b,
        })
        .map(|b| b as char)
        .collect()
}

// ── Complement ───────────────────────────────────────────────────────

/// Complement an IUPAC ambiguity code. A code stands for a set of bases, and
/// its complement is the code for their complements: D (A, G or T) pairs with
/// H (T, C or A). These used to pass through unchanged, so a sequence holding
/// them came back from a reverse complement with the wrong letters. S, W and N
/// are their own complements.
#[inline]
const fn complement_ambiguity(b: u8) -> u8 {
    match b {
        b'R' => b'Y',
        b'Y' => b'R',
        b'K' => b'M',
        b'M' => b'K',
        b'B' => b'V',
        b'V' => b'B',
        b'D' => b'H',
        b'H' => b'D',
        b'r' => b'y',
        b'y' => b'r',
        b'k' => b'm',
        b'm' => b'k',
        b'b' => b'v',
        b'v' => b'b',
        b'd' => b'h',
        b'h' => b'd',
        _ => b,
    }
}

/// DNA complement: A↔T, G↔C, and the ambiguity codes to their partners.
/// Anything else (gaps, N, S, W) passes through unchanged.
#[inline]
const fn complement_base_dna(b: u8) -> u8 {
    match b {
        b'A' => b'T',
        b'T' => b'A',
        b'G' => b'C',
        b'C' => b'G',
        b'a' => b't',
        b't' => b'a',
        b'g' => b'c',
        b'c' => b'g',
        _ => complement_ambiguity(b),
    }
}

/// RNA complement of one byte: A↔U, G↔C, ambiguity codes to their partners.
const fn complement_base_rna(b: u8) -> u8 {
    match b {
        b'A' => b'U',
        b'U' => b'A',
        b'G' => b'C',
        b'C' => b'G',
        b'a' => b'u',
        b'u' => b'a',
        b'g' => b'c',
        b'c' => b'g',
        _ => complement_ambiguity(b),
    }
}

/// Every byte's complement, worked out once from the rules above. Indexing
/// a table has no branch per base, where the `match` mispredicts on most
/// bases of a random sequence.
macro_rules! complement_table {
    ($rule:ident) => {{
        let mut table = [0u8; 256];
        let mut i = 0;
        while i < 256 {
            table[i] = $rule(i as u8);
            i += 1;
        }
        table
    }};
}

const DNA_COMPLEMENT: [u8; 256] = complement_table!(complement_base_dna);
const RNA_COMPLEMENT: [u8; 256] = complement_table!(complement_base_rna);

pub fn complement_dna(dna: &str) -> String {
    let mut out = Vec::with_capacity(dna.len());
    out.extend(dna.bytes().map(|b| DNA_COMPLEMENT[b as usize]));
    // Complementing never changes how many bytes a character occupies and never
    // touches a byte outside the ASCII range, so this cannot fail.
    String::from_utf8(out).expect("complementing preserves UTF-8")
}

/// RNA complement: A↔U, G↔C, and the ambiguity codes to their partners.
pub fn complement_rna(rna: &str) -> String {
    let mut out = Vec::with_capacity(rna.len());
    out.extend(rna.bytes().map(|b| RNA_COMPLEMENT[b as usize]));
    // Bytes outside ASCII map to themselves, so a multi-byte character comes
    // through whole. Going byte by byte to `char` split it into Latin-1
    // characters instead.
    String::from_utf8(out).expect("complementing preserves UTF-8")
}

/// Complement that auto-detects DNA vs RNA. Falls back to DNA rules for ambiguous input.
pub fn complement(seq: &str) -> String {
    match detect_molecule(seq) {
        MoleculeType::Rna => complement_rna(seq),
        _ => complement_dna(seq),
    }
}

/// DNA reverse complement.
pub fn reverse_complement_dna(dna: &str) -> String {
    // Sequence data is ASCII, so walk the bytes backwards and complement as we
    // go: one pass, one allocation. Going through `complement_dna(..).chars()
    // .rev().collect()` built the string twice and decoded UTF-8 in both
    // directions to do it.
    if dna.is_ascii() {
        let bytes = dna.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        out.extend(bytes.iter().rev().map(|&b| DNA_COMPLEMENT[b as usize]));
        return String::from_utf8(out).expect("ASCII in, ASCII out");
    }
    // Anything else is reversed by character, since reversing the bytes of a
    // multi-byte character would corrupt it.
    complement_dna(dna).chars().rev().collect()
}

/// RNA reverse complement.
pub fn reverse_complement_rna(rna: &str) -> String {
    if rna.is_ascii() {
        let bytes = rna.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        out.extend(bytes.iter().rev().map(|&b| RNA_COMPLEMENT[b as usize]));
        return String::from_utf8(out).expect("ASCII in, ASCII out");
    }
    complement_rna(rna).chars().rev().collect()
}

/// Reverse complement that auto-detects DNA vs RNA. Falls back to DNA rules for ambiguous input.
pub fn reverse_complement(seq: &str) -> String {
    match detect_molecule(seq) {
        MoleculeType::Rna => reverse_complement_rna(seq),
        _ => reverse_complement_dna(seq),
    }
}

// ── Metrics ──────────────────────────────────────────────────────────

/// GC content as a fraction in [0.0, 1.0] over bases whose GC state is known:
/// N50 of a set of sequence lengths: the smallest length L such that the
/// sequences of length L or more cover at least half of the total. `[3, 2, 2]`
/// has total 7; 3 alone covers 3 (under half), 3 + 2 covers 5, so N50 is 2.
/// Zero for no lengths.
pub fn n50(lengths: &[i64]) -> i64 {
    let mut sorted = lengths.to_vec();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let total: i128 = sorted.iter().map(|&l| l as i128).sum();
    let mut covered: i128 = 0;
    for &l in &sorted {
        covered += l as i128;
        // covered >= total / 2, without rounding total / 2 down.
        if covered * 2 >= total {
            return l;
        }
    }
    0
}

/// `(G + C + S) / (A + T + U + G + C + S + W)`, case-insensitive.
///
/// Ambiguity codes with unknown GC state (`N`, `R`, `Y`, `K`, `M`, `B`, `D`,
/// `H`, `V`) and gaps (`-`) are excluded from the denominator so assembly gaps
/// do not deflate GC content. Returns `0.0` when no such bases are present.
pub fn gc_content(seq: &str) -> f64 {
    gc_fraction(gc_counts(seq.as_bytes()))
}

/// G and C over the full length: every other letter, N and S included, counts
/// as a base that is not GC. This is what a count of letters gives, and what
/// Bioconductor's `letterFrequency(x, "GC", as.prob = TRUE)` returns, so it is
/// the number to compare against an R pipeline. `gc_content()` is the better
/// estimate of a sequence's composition.
pub fn gc_content_of_length(seq: &str) -> f64 {
    if seq.is_empty() {
        return 0.0;
    }
    let gc = seq
        .bytes()
        .filter(|b| matches!(b.to_ascii_uppercase(), b'G' | b'C'))
        .count();
    gc as f64 / seq.len() as f64
}

/// How many bases are G or C, and how many have a GC state that is known at
/// all: `(gc, known)`. Everything that reports a GC fraction counts with
/// this, so a read, a window, a file and `gc_content()` cannot disagree
/// about the same bases. Sum the pairs to pool reads or windows.
pub fn gc_counts(bases: &[u8]) -> (usize, usize) {
    // A table lookup per byte, summed: no branch per base. On random
    // sequence a `match` mispredicts on most bases and runs at about a
    // quarter of this speed; the sums also vectorise.
    const GC: [u8; 256] = base_table(b"GCSgcs");
    const KNOWN: [u8; 256] = base_table(b"GCSATUWgcsatuw");
    let mut gc = 0usize;
    let mut known = 0usize;
    // Chunks small enough that a u32 per lane cannot overflow.
    for chunk in bases.chunks(1 << 20) {
        let mut g = 0u32;
        let mut k = 0u32;
        for &b in chunk {
            g += GC[b as usize] as u32;
            k += KNOWN[b as usize] as u32;
        }
        gc += g as usize;
        known += k as usize;
    }
    (gc, known)
}

/// A table with 1 at each listed byte and 0 elsewhere.
const fn base_table(bytes: &[u8]) -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < bytes.len() {
        table[bytes[i] as usize] = 1;
        i += 1;
    }
    table
}

/// The fraction for a `(gc, known)` pair: 0.0 when no base is known.
pub fn gc_fraction((gc, known): (usize, usize)) -> f64 {
    if known == 0 {
        0.0
    } else {
        gc as f64 / known as f64
    }
}

/// N content as a fraction in [0.0, 1.0].
pub fn n_content(seq: &str) -> f64 {
    if seq.is_empty() {
        return 0.0;
    }
    let n = seq
        .bytes()
        .filter(|b| b.eq_ignore_ascii_case(&b'N'))
        .count();
    n as f64 / seq.len() as f64
}

/// Effective length: count of characters excluding whitespace and gap characters ('-').
pub fn effective_length(seq: &str) -> usize {
    seq.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .count()
}

// ── Translation ──────────────────────────────────────────────────────

/// Translate a single codon to its amino acid. Accepts both DNA (ATG) and RNA (AUG) codons.
/// Returns 'X' for unknown/incomplete codons, '*' for stop codons.
pub fn codon_to_amino_acid(codon: &str) -> char {
    // Normalize to uppercase RNA for lookup
    let upper: String = codon
        .bytes()
        .map(|b| match b.to_ascii_uppercase() {
            b'T' => b'U',
            other => other,
        })
        .map(|b| b as char)
        .collect();

    match upper.as_str() {
        "UUU" | "UUC" => 'F',
        "UUA" | "UUG" | "CUU" | "CUC" | "CUA" | "CUG" => 'L',
        "AUU" | "AUC" | "AUA" => 'I',
        "AUG" => 'M',
        "GUU" | "GUC" | "GUA" | "GUG" => 'V',
        "UCU" | "UCC" | "UCA" | "UCG" | "AGU" | "AGC" => 'S',
        "CCU" | "CCC" | "CCA" | "CCG" => 'P',
        "ACU" | "ACC" | "ACA" | "ACG" => 'T',
        "GCU" | "GCC" | "GCA" | "GCG" => 'A',
        "UAU" | "UAC" => 'Y',
        "UAA" | "UAG" | "UGA" => '*',
        "CAU" | "CAC" => 'H',
        "CAA" | "CAG" => 'Q',
        "AAU" | "AAC" => 'N',
        "AAA" | "AAG" => 'K',
        "GAU" | "GAC" => 'D',
        "GAA" | "GAG" => 'E',
        "UGU" | "UGC" => 'C',
        "UGG" => 'W',
        "CGU" | "CGC" | "CGA" | "CGG" | "AGA" | "AGG" => 'R',
        "GGU" | "GGC" | "GGA" | "GGG" => 'G',
        _ => 'X',
    }
}

/// Full translation: translates the entire sequence, including '*' for stop codons.
/// Accepts both DNA and RNA input.
pub fn translate(seq: &str) -> String {
    let upper = seq.to_uppercase();
    (0..upper.len() / 3)
        .map(|i| &upper[i * 3..i * 3 + 3])
        .map(codon_to_amino_acid)
        .collect()
}

/// Translate until the first stop codon. Returns protein without the '*'.
/// Accepts both DNA and RNA input.
pub fn translate_to_stop(seq: &str) -> String {
    let upper = seq.to_uppercase();
    (0..upper.len() / 3)
        .map(|i| &upper[i * 3..i * 3 + 3])
        .map(codon_to_amino_acid)
        .take_while(|&aa| aa != '*')
        .collect()
}

// ── Search ───────────────────────────────────────────────────────────

/// Find all positions where `motif` occurs in `seq` (case-insensitive).
pub fn find_motif(seq: &str, motif: &str) -> Vec<usize> {
    // Sequence data is ASCII, and comparing case-insensitively in place avoids
    // uppercasing a copy of the whole sequence first — which for a chromosome
    // meant allocating it again and running Unicode case rules over every base
    // before the search had started.
    if seq.is_ascii() && motif.is_ascii() {
        let haystack = seq.as_bytes();
        let needle = motif.as_bytes();
        if needle.is_empty() || needle.len() > haystack.len() {
            return Vec::new();
        }
        // Test the first base before anything else. Three quarters of positions
        // in DNA fail on it, and rejecting those with one byte comparison is
        // much cheaper than forming a subslice and calling into a case-folding
        // comparison for every one of them.
        let first_upper = needle[0].to_ascii_uppercase();
        let first_lower = needle[0].to_ascii_lowercase();
        let rest = &needle[1..];
        let span = needle.len();
        return (0..=haystack.len() - span)
            .filter(|&i| {
                let b = haystack[i];
                (b == first_upper || b == first_lower)
                    && haystack[i + 1..i + span].eq_ignore_ascii_case(rest)
            })
            .collect();
    }

    let seq_upper = seq.to_uppercase();
    let motif_upper = motif.to_uppercase();
    let motif_len = motif_upper.len();
    if motif_len == 0 || motif_len > seq_upper.len() {
        return Vec::new();
    }
    (0..=seq_upper.len() - motif_len)
        .filter(|&i| seq_upper[i..i + motif_len] == motif_upper)
        .collect()
}

/// Extract all k-mers from the sequence. Returns slices of the original string.
pub fn kmers(seq: &str, k: usize) -> Vec<&str> {
    if k == 0 || k > seq.len() {
        return Vec::new();
    }
    (0..=seq.len() - k).map(|i| &seq[i..i + k]).collect()
}

// ── ORF finding ──────────────────────────────────────────────────────

/// Find ORFs in all 3 forward reading frames. `min_length` is in nucleotides.
/// Handles both DNA and RNA start/stop codons.
pub fn find_orfs(seq: &str, min_length: usize) -> Vec<Orf> {
    let mut orfs = Vec::new();
    for frame in 0..3 {
        orfs.extend(find_orfs_in_frame(seq, frame, min_length));
    }
    orfs
}

/// Find ORFs in a specific reading frame (0, 1, or 2). `min_length` is in nucleotides.
pub fn find_orfs_in_frame(seq: &str, frame: usize, min_length: usize) -> Vec<Orf> {
    let upper = seq.to_uppercase();
    let mut orfs = Vec::new();
    let mut i = frame;

    while i + 3 <= upper.len() {
        let codon = &upper[i..i + 3];
        // Start codons: ATG (DNA) or AUG (RNA)
        if codon == "ATG" || codon == "AUG" {
            let start = i;
            let mut j = i + 3;
            while j + 3 <= upper.len() {
                let c = &upper[j..j + 3];
                let is_stop = matches!(c, "TAA" | "TAG" | "TGA" | "UAA" | "UAG" | "UGA");
                if is_stop {
                    let orf_len = j + 3 - start;
                    if orf_len >= min_length {
                        let protein = translate_to_stop(&upper[start..j]);
                        orfs.push(Orf {
                            start,
                            end: j + 3,
                            frame,
                            protein,
                        });
                    }
                    i = j + 3;
                    break;
                }
                j += 3;
            }
            if j + 3 > upper.len() {
                break;
            }
        } else {
            i += 3;
        }
    }

    orfs
}

#[cfg(test)]
mod gc_table_tests {
    use super::gc_counts;

    /// The table gives every byte what the rule gives it: G, C and S count as
    /// GC and as known; A, T, U and W as known; either case; nothing else.
    #[test]
    fn every_byte_counts_as_the_rule_says() {
        for b in 0u8..=255 {
            let (gc, known) = match b.to_ascii_uppercase() {
                b'G' | b'C' | b'S' => (1, 1),
                b'A' | b'T' | b'U' | b'W' => (0, 1),
                _ => (0, 0),
            };
            assert_eq!(gc_counts(&[b]), (gc, known), "byte {b}");
        }
        let long = b"ACGTSWUNacgtswun-".repeat(100_000);
        assert_eq!(super::complement_rna("AUGC-é"), "UACG-é");
        assert_eq!(super::reverse_complement_rna("AUGé"), "éCAU");
        assert_eq!(gc_counts(&long), (600_000, 1_400_000));
    }
}
