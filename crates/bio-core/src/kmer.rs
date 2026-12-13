use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::hash::BuildHasher;

/// A k-mer stored as 2-bit encoded u64.
///
/// Encoding: A=00, C=01, G=10, T=11
/// Supports k up to 32 (64 bits / 2 bits per base).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Kmer {
    pub encoded: u64,
    pub k: u8,
}

impl Kmer {
    /// Encode a single base to 2 bits.
    fn encode_base(b: u8) -> Option<u64> {
        match b {
            b'A' | b'a' => Some(0b00),
            b'C' | b'c' => Some(0b01),
            b'G' | b'g' => Some(0b10),
            // U is RNA's T. It broke every window it was in, so an RNA lost
            // each k-mer that held a U.
            b'T' | b't' | b'U' | b'u' => Some(0b11),
            _ => None,
        }
    }

    /// Decode 2 bits to a base character.
    fn decode_base(bits: u64) -> char {
        match bits & 0b11 {
            0b00 => 'A',
            0b01 => 'C',
            0b10 => 'G',
            0b11 => 'T',
            _ => unreachable!(),
        }
    }

    /// The bits that `k` bases take. For 32 bases that is all of them, and a
    /// shift by 64 is none.
    fn mask(k: u8) -> u64 {
        match k {
            32 => u64::MAX,
            k => (1u64 << (2 * k)) - 1,
        }
    }

    /// Create a new Kmer from a DNA sequence string.
    /// Returns None if sequence contains non-ACGT characters or k > 32.
    pub fn from_str(seq: &str, k: u8) -> Option<Self> {
        if k == 0 || k > 32 || seq.len() != k as usize {
            return None;
        }
        let mut encoded = 0u64;
        for (i, b) in seq.bytes().enumerate() {
            let bits = Self::encode_base(b)?;
            encoded |= bits << (2 * (k as usize - 1 - i));
        }
        Some(Kmer { encoded, k })
    }

    /// Decode this k-mer back to a DNA string.
    pub fn decode(&self) -> String {
        let mut result = String::with_capacity(self.k as usize);
        for i in 0..self.k as usize {
            let bits = (self.encoded >> (2 * (self.k as usize - 1 - i))) & 0b11;
            result.push(Self::decode_base(bits));
        }
        result
    }

    /// Compute the reverse complement.
    /// Complement: A↔T (00↔11), C↔G (01↔10) — just XOR with 0b11
    /// Then reverse the 2-bit pairs.
    pub fn reverse_complement(&self) -> Kmer {
        let k = self.k as usize;
        // Complement all bits
        let complemented = self.encoded ^ Self::mask(self.k);
        // Reverse 2-bit pairs
        let mut rc = 0u64;
        for i in 0..k {
            let bits = (complemented >> (2 * i)) & 0b11;
            rc |= bits << (2 * (k - 1 - i));
        }
        Kmer {
            encoded: rc,
            k: self.k,
        }
    }

    /// Canonical form: min(self, reverse_complement).
    /// Strand-agnostic representation.
    pub fn canonical(&self) -> Kmer {
        let rc = self.reverse_complement();
        if self.encoded <= rc.encoded {
            *self
        } else {
            rc
        }
    }

    /// Extract all k-mers from a sequence using a sliding window.
    pub fn extract_all(seq: &str, k: u8) -> Vec<Kmer> {
        Self::extract_with_positions(seq, k)
            .into_iter()
            .map(|(kmer, _)| kmer)
            .collect()
    }

    /// The k-mers of a sequence and where each starts. A base that is not
    /// known, such as N, is in none of them.
    fn extract_with_positions(seq: &str, k: u8) -> Vec<(Kmer, usize)> {
        if k == 0 || k > 32 || seq.len() < k as usize {
            return Vec::new();
        }
        let k_usize = k as usize;
        let mask = Self::mask(k);
        let bytes = seq.as_bytes();

        let mut kmers = Vec::with_capacity(seq.len() - k_usize + 1);
        let mut encoded = 0u64;
        let mut valid_run = 0usize;

        for (i, &b) in bytes.iter().enumerate() {
            if let Some(bits) = Self::encode_base(b) {
                encoded = ((encoded << 2) | bits) & mask;
                valid_run += 1;
                if valid_run >= k_usize {
                    kmers.push((Kmer { encoded, k }, i + 1 - k_usize));
                }
            } else {
                // Non-ACGT base: reset window
                valid_run = 0;
                encoded = 0;
            }
        }
        kmers
    }

    /// Count k-mers in a sequence. Returns HashMap of canonical kmer → count.
    pub fn count(seq: &str, k: u8) -> HashMap<Kmer, u64> {
        let mut counts = HashMap::new();
        for kmer in Self::extract_all(seq, k) {
            *counts.entry(kmer.canonical()).or_insert(0) += 1;
        }
        counts
    }

    /// Count canonical k-mers directly into a pre-existing u64→i64 counter.
    /// Avoids per-sequence HashMap allocation and String decoding.
    /// Generic over hasher so callers can use FxHashMap for speed.
    pub fn count_into<S: BuildHasher>(seq: &str, k: u8, counter: &mut HashMap<u64, i64, S>) {
        if k == 0 || k > 32 || (seq.len()) < k as usize {
            return;
        }
        let k_usize = k as usize;
        let mask = Self::mask(k);
        let bytes = seq.as_bytes();
        let mut encoded = 0u64;
        let mut valid_run = 0usize;

        for &b in bytes {
            if let Some(bits) = Self::encode_base(b) {
                encoded = ((encoded << 2) | bits) & mask;
                valid_run += 1;
                if valid_run >= k_usize {
                    let kmer = Kmer { encoded, k };
                    let canonical = kmer.canonical().encoded;
                    *counter.entry(canonical).or_insert(0) += 1;
                }
            } else {
                valid_run = 0;
                encoded = 0;
            }
        }
    }

    /// Compute k-mer spectrum: frequency → how many k-mers have that frequency.
    pub fn spectrum(counts: &HashMap<Kmer, u64>) -> HashMap<u64, u64> {
        let mut spectrum = HashMap::new();
        for &count in counts.values() {
            *spectrum.entry(count).or_insert(0) += 1;
        }
        spectrum
    }

    /// Compute minimizers: the smallest k-mer in each window of w consecutive k-mers.
    pub fn minimizers(seq: &str, k: u8, w: usize) -> Vec<(Kmer, usize)> {
        let kmers = Self::extract_with_positions(seq, k);
        if kmers.is_empty() || w == 0 || w > kmers.len() {
            return Vec::new();
        }

        let mut result = Vec::new();
        let mut last_pos = usize::MAX;

        for i in 0..=(kmers.len() - w) {
            let window = &kmers[i..i + w];
            let Some(&(min_kmer, abs_pos)) = window
                .iter()
                .min_by_key(|(kmer, _)| kmer.canonical().encoded)
            else {
                continue;
            };
            if abs_pos != last_pos {
                result.push((min_kmer.canonical(), abs_pos));
                last_pos = abs_pos;
            }
        }
        result
    }
}

impl fmt::Display for Kmer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Kmer({})", self.decode())
    }
}

#[cfg(test)]
mod tests {
    use super::Kmer;

    #[test]
    fn a_sequence_of_256_bases_or_more_still_has_kmers() {
        // The length was once cut to a byte, so 256 bases looked shorter than k.
        let seq = "ACGT".repeat(64);
        assert_eq!(Kmer::extract_all(&seq, 3).len(), 254);
        let seq = "ACGT".repeat(65);
        assert_eq!(Kmer::extract_all(&seq, 5).len(), 256);
        assert!(Kmer::extract_all("AC", 3).is_empty());
    }

    #[test]
    fn k_mers_of_32_bases_have_a_reverse_complement() {
        // A shift by 64 bits is a shift by none: the bases were turned round
        // and not complemented.
        let seq = "ACGTTGCAACGGATCCATTAGCAGTTTACGCC";
        let kmer = Kmer::from_str(seq, 32).unwrap();
        let reverse = kmer.reverse_complement();
        assert_eq!(reverse.decode(), "GGCGTAAACTGCTAATGGATCCGTTGCAACGT");
        assert_eq!(reverse.reverse_complement().decode(), seq);
        assert_eq!(reverse.canonical(), kmer.canonical());
    }

    #[test]
    fn a_minimizer_is_where_it_says_after_an_unknown_base() {
        let seq = "ACGTTGCAACGNNNNGATCCATTAGCAGTTTACGCC";
        for (kmer, at) in Kmer::minimizers(seq, 5, 3) {
            let there = Kmer::from_str(&seq[at..at + 5], 5).unwrap();
            assert_eq!(there.canonical(), kmer, "at {at}");
        }
    }
}
