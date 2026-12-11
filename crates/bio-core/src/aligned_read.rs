use serde::{Deserialize, Serialize};

use crate::interval::{GenomicInterval, Strand};

/// A single aligned sequencing read (SAM/BAM record).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignedRead {
    pub qname: String,
    pub flag: u16,
    pub rname: String,
    pub pos: i64,
    pub mapq: u8,
    pub cigar: String,
    pub rnext: String,
    pub pnext: i64,
    pub tlen: i64,
    pub seq: String,
    pub qual: String,
}

// SAM flag bit constants
const FLAG_PAIRED: u16 = 0x1;
const FLAG_PROPER_PAIR: u16 = 0x2;
const FLAG_UNMAPPED: u16 = 0x4;
const FLAG_MATE_UNMAPPED: u16 = 0x8;
const FLAG_REVERSE: u16 = 0x10;
const FLAG_MATE_REVERSE: u16 = 0x20;
const FLAG_QC_FAIL: u16 = 0x200;
const FLAG_READ1: u16 = 0x40;
const FLAG_READ2: u16 = 0x80;
const FLAG_SECONDARY: u16 = 0x100;
const FLAG_DUPLICATE: u16 = 0x400;
const FLAG_SUPPLEMENTARY: u16 = 0x800;

impl AlignedRead {
    // ── Flag queries ──

    pub fn is_paired(&self) -> bool {
        self.flag & FLAG_PAIRED != 0
    }

    pub fn is_proper_pair(&self) -> bool {
        self.flag & FLAG_PROPER_PAIR != 0
    }

    pub fn is_unmapped(&self) -> bool {
        self.flag & FLAG_UNMAPPED != 0
    }

    pub fn is_mapped(&self) -> bool {
        !self.is_unmapped()
    }

    pub fn is_reverse(&self) -> bool {
        self.flag & FLAG_REVERSE != 0
    }

    pub fn is_read1(&self) -> bool {
        self.flag & FLAG_READ1 != 0
    }

    pub fn is_read2(&self) -> bool {
        self.flag & FLAG_READ2 != 0
    }

    pub fn is_duplicate(&self) -> bool {
        self.flag & FLAG_DUPLICATE != 0
    }

    pub fn is_secondary(&self) -> bool {
        self.flag & FLAG_SECONDARY != 0
    }

    pub fn is_supplementary(&self) -> bool {
        self.flag & FLAG_SUPPLEMENTARY != 0
    }

    pub fn is_primary(&self) -> bool {
        !self.is_secondary() && !self.is_supplementary()
    }

    /// The mate is unmapped (flag 0x8).
    pub fn is_mate_unmapped(&self) -> bool {
        self.flag & FLAG_MATE_UNMAPPED != 0
    }

    /// The mate aligns to the reverse strand (flag 0x20).
    pub fn is_mate_reverse(&self) -> bool {
        self.flag & FLAG_MATE_REVERSE != 0
    }

    /// The read failed platform or vendor quality checks (flag 0x200).
    pub fn is_qc_fail(&self) -> bool {
        self.flag & FLAG_QC_FAIL != 0
    }

    // ── CIGAR operations ──

    /// The CIGAR as (operation, length) pairs, `[('M', 50), ('S', 5)]`;
    /// empty for `*`.
    pub fn cigar_ops(&self) -> Vec<(char, i64)> {
        let mut ops = Vec::new();
        let mut num = 0i64;
        for c in self.cigar.chars() {
            if let Some(d) = c.to_digit(10) {
                num = num * 10 + i64::from(d);
            } else if c != '*' {
                ops.push((c, num));
                num = 0;
            }
        }
        ops
    }

    /// Aligned length on the reference (sum of M/D/N/=/X ops).
    pub fn aligned_length(&self) -> i64 {
        parse_cigar_ref_len(&self.cigar)
    }

    /// Query (read) consumed length (sum of M/I/S/=/X ops).
    pub fn query_length(&self) -> i64 {
        parse_cigar_query_len(&self.cigar)
    }

    /// The last reference base the alignment covers, 1-based like `pos`
    /// (`pos + aligned_length - 1`). It is also the end of the 0-based
    /// half-open interval, as pysam's `reference_end` and samtools give it.
    pub fn end_pos(&self) -> i64 {
        self.pos + self.aligned_length() - 1
    }

    /// The aligned region as a 0-based half-open interval, as BED and every
    /// other BioLang interval: `[pos - 1, pos - 1 + aligned_length)`. SAM's
    /// POS is 1-based, so POS 10 with CIGAR 5M is `9..14`.
    pub fn to_interval(&self) -> GenomicInterval {
        let strand = if self.is_reverse() {
            Strand::Minus
        } else {
            Strand::Plus
        };
        GenomicInterval {
            chrom: self.rname.clone(),
            start: (self.pos - 1).max(0),
            end: (self.pos - 1).max(0) + self.aligned_length(),
            strand,
        }
    }
}

/// Parse CIGAR string and return reference-consuming length (M/D/N/=/X).
pub fn parse_cigar_ref_len(cigar: &str) -> i64 {
    let mut len: i64 = 0;
    let mut num = 0i64;
    for c in cigar.chars() {
        if c.is_ascii_digit() {
            num = num * 10 + (c as i64 - '0' as i64);
        } else {
            match c {
                'M' | 'D' | 'N' | '=' | 'X' => len += num,
                _ => {}
            }
            num = 0;
        }
    }
    len
}

/// Parse CIGAR string and return query-consuming length (M/I/S/=/X).
pub fn parse_cigar_query_len(cigar: &str) -> i64 {
    let mut len: i64 = 0;
    let mut num = 0i64;
    for c in cigar.chars() {
        if c.is_ascii_digit() {
            num = num * 10 + (c as i64 - '0' as i64);
        } else {
            match c {
                'M' | 'I' | 'S' | '=' | 'X' => len += num,
                _ => {}
            }
            num = 0;
        }
    }
    len
}
