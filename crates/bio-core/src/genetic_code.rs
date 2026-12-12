//! The NCBI genetic codes, for `translate(seq, {table: n})`.
//!
//! Each table is laid out as NCBI publishes it: 64 codons in TCAG order
//! (TTT, TTC, TTA, TTG, TCT, ...), one amino acid per codon (`*` for a stop)
//! and a start flag (`M`) per codon. The values were taken from Biopython's
//! `Bio.Data.CodonTable`, which transcribes the NCBI definitions
//! (https://www.ncbi.nlm.nih.gov/Taxonomy/Utils/wprintgc.cgi).

/// One NCBI genetic code.
#[derive(Debug, Clone, Copy)]
pub struct GeneticCode {
    pub id: u8,
    pub name: &'static str,
    pub amino_acids: &'static str,
    pub starts: &'static str,
}

/// How a translation treats stop codons and the first codon.
#[derive(Debug, Clone, Copy, Default)]
pub struct TranslateOptions {
    /// Stop at the first stop codon and leave it out.
    pub to_stop: bool,
    /// Check the sequence is a complete coding sequence, as Biopython's
    /// `cds=True` does: a whole number of codons, a start codon first
    /// (translated as M whatever it codes for elsewhere), a stop codon last
    /// (left out) and no stop codon between.
    pub cds: bool,
}

/// The code with NCBI number `id`.
pub fn genetic_code(id: i64) -> Option<&'static GeneticCode> {
    TABLES.iter().find(|t| i64::from(t.id) == id)
}

fn base_index(b: u8) -> Option<usize> {
    match b.to_ascii_uppercase() {
        b'T' | b'U' => Some(0),
        b'C' => Some(1),
        b'A' => Some(2),
        b'G' => Some(3),
        _ => None,
    }
}

/// The bases an IUPAC code stands for; none for a letter that is not one.
fn iupac_bases(code: u8) -> &'static [u8] {
    match code.to_ascii_uppercase() {
        b'A' => b"A",
        b'C' => b"C",
        b'G' => b"G",
        b'T' | b'U' => b"T",
        b'R' => b"AG",
        b'Y' => b"CT",
        b'S' => b"CG",
        b'W' => b"AT",
        b'K' => b"GT",
        b'M' => b"AC",
        b'B' => b"CGT",
        b'D' => b"AGT",
        b'H' => b"ACT",
        b'V' => b"ACG",
        b'N' | b'X' => b"ACGT",
        _ => b"",
    }
}

fn codon_index(codon: &[u8]) -> Option<usize> {
    Some(base_index(codon[0])? * 16 + base_index(codon[1])? * 4 + base_index(codon[2])?)
}

impl GeneticCode {
    /// The amino acid of one codon; `X` for a codon with a base that is not
    /// A, C, G, T or U.
    pub fn amino_acid(&self, codon: &[u8]) -> char {
        codon_index(codon).map_or('X', |i| self.amino_acids.as_bytes()[i] as char)
    }

    /// The amino acid of one codon, looking through the IUPAC ambiguity codes:
    /// `GGN` is glycine whatever the last base. A codon that could be one of
    /// two residues with a letter of their own gives it (`B`, `Z`, `J`), and
    /// any other doubt is `X`.
    pub fn amino_acid_iupac(&self, codon: &[u8]) -> char {
        let mut found: Vec<char> = Vec::new();
        for &a in iupac_bases(codon[0]) {
            for &b in iupac_bases(codon[1]) {
                for &c in iupac_bases(codon[2]) {
                    let aa = self.amino_acid(&[a, b, c]);
                    if !found.contains(&aa) {
                        found.push(aa);
                    }
                }
            }
        }
        found.sort_unstable();
        match found.as_slice() {
            [one] => *one,
            ['D', 'N'] => 'B',
            ['E', 'Q'] => 'Z',
            ['I', 'L'] => 'J',
            _ => 'X',
        }
    }

    /// Whether this code can start translation at `codon`.
    pub fn is_start(&self, codon: &[u8]) -> bool {
        codon_index(codon).is_some_and(|i| self.starts.as_bytes()[i] == b'M')
    }

    /// Translate DNA or RNA. A trailing partial codon is left out.
    pub fn translate(&self, seq: &str, options: TranslateOptions) -> Result<String, String> {
        let bytes = seq.as_bytes();
        let codons: Vec<&[u8]> = bytes.chunks_exact(3).collect();
        if options.cds {
            if bytes.len() % 3 != 0 {
                return Err(format!(
                    "a coding sequence must be a whole number of codons; this one has {} bases",
                    bytes.len()
                ));
            }
            let Some((first, _)) = codons.split_first() else {
                return Err("a coding sequence needs a start codon".into());
            };
            if !self.is_start(first) {
                return Err(format!(
                    "first codon '{}' is not a start codon in table {} ({})",
                    String::from_utf8_lossy(first),
                    self.id,
                    self.name
                ));
            }
            let last = codons[codons.len() - 1];
            if codons.len() < 2 || self.amino_acid(last) != '*' {
                return Err(format!(
                    "final codon '{}' is not a stop codon in table {} ({})",
                    String::from_utf8_lossy(last),
                    self.id,
                    self.name
                ));
            }
            let mut protein = String::with_capacity(codons.len());
            protein.push('M');
            for (i, codon) in codons[1..codons.len() - 1].iter().enumerate() {
                let aa = self.amino_acid(codon);
                if aa == '*' {
                    return Err(format!(
                        "in-frame stop codon '{}' at codon {} of a coding sequence",
                        String::from_utf8_lossy(codon),
                        i + 2
                    ));
                }
                protein.push(aa);
            }
            return Ok(protein);
        }
        let mut protein = String::with_capacity(codons.len());
        for codon in codons {
            let aa = self.amino_acid(codon);
            if aa == '*' && options.to_stop {
                break;
            }
            protein.push(aa);
        }
        Ok(protein)
    }
}

pub const TABLES: &[GeneticCode] = &[
    GeneticCode {
        id: 1,
        name: "Standard",
        amino_acids: "FFLLSSSSYY**CC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "---M---------------M---------------M----------------------------",
    },
    GeneticCode {
        id: 2,
        name: "Vertebrate Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIMMTTTTNNKKSS**VVVVAAAADDEEGGGG",
        starts: "--------------------------------MMMM---------------M------------",
    },
    GeneticCode {
        id: 3,
        name: "Yeast Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWTTTTPPPPHHQQRRRRIIMMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "----------------------------------MM---------------M------------",
    },
    GeneticCode {
        id: 4,
        name: "Mold Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "--MM---------------M------------MMMM---------------M------------",
    },
    GeneticCode {
        id: 5,
        name: "Invertebrate Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIMMTTTTNNKKSSSSVVVVAAAADDEEGGGG",
        starts: "---M----------------------------MMMM---------------M------------",
    },
    GeneticCode {
        id: 6,
        name: "Ciliate Nuclear",
        amino_acids: "FFLLSSSSYYQQCC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 9,
        name: "Echinoderm Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIIMTTTTNNNKSSSSVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M---------------M------------",
    },
    GeneticCode {
        id: 10,
        name: "Euplotid Nuclear",
        amino_acids: "FFLLSSSSYY**CCCWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 11,
        name: "Bacterial",
        amino_acids: "FFLLSSSSYY**CC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "---M---------------M------------MMMM---------------M------------",
    },
    GeneticCode {
        id: 12,
        name: "Alternative Yeast Nuclear",
        amino_acids: "FFLLSSSSYY**CC*WLLLSPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-------------------M---------------M----------------------------",
    },
    GeneticCode {
        id: 13,
        name: "Ascidian Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIMMTTTTNNKKSSGGVVVVAAAADDEEGGGG",
        starts: "---M------------------------------MM---------------M------------",
    },
    GeneticCode {
        id: 14,
        name: "Alternative Flatworm Mitochondrial",
        amino_acids: "FFLLSSSSYYY*CCWWLLLLPPPPHHQQRRRRIIIMTTTTNNNKSSSSVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 15,
        name: "Blepharisma Macronuclear",
        amino_acids: "FFLLSSSSYY*QCC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 16,
        name: "Chlorophycean Mitochondrial",
        amino_acids: "FFLLSSSSYY*LCC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 21,
        name: "Trematode Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIMMTTTTNNNKSSSSVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M---------------M------------",
    },
    GeneticCode {
        id: 22,
        name: "Scenedesmus obliquus Mitochondrial",
        amino_acids: "FFLLSS*SYY*LCC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 23,
        name: "Thraustochytrium Mitochondrial",
        amino_acids: "FF*LSSSSYY**CC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "--------------------------------M--M---------------M------------",
    },
    GeneticCode {
        id: 24,
        name: "Pterobranchia Mitochondrial",
        amino_acids: "FFLLSSSSYY**CCWWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSSKVVVVAAAADDEEGGGG",
        starts: "---M---------------M---------------M---------------M------------",
    },
    GeneticCode {
        id: 25,
        name: "Candidate Division SR1",
        amino_acids: "FFLLSSSSYY**CCGWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "---M-------------------------------M---------------M------------",
    },
    GeneticCode {
        id: 26,
        name: "Pachysolen tannophilus Nuclear",
        amino_acids: "FFLLSSSSYY**CC*WLLLAPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-------------------M---------------M----------------------------",
    },
    GeneticCode {
        id: 27,
        name: "Karyorelict Nuclear",
        amino_acids: "FFLLSSSSYYQQCCWWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 28,
        name: "Condylostoma Nuclear",
        amino_acids: "FFLLSSSSYYQQCCWWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 29,
        name: "Mesodinium Nuclear",
        amino_acids: "FFLLSSSSYYYYCC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 30,
        name: "Peritrich Nuclear",
        amino_acids: "FFLLSSSSYYEECC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 31,
        name: "Blastocrithidia Nuclear",
        amino_acids: "FFLLSSSSYYEECCWWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "-----------------------------------M----------------------------",
    },
    GeneticCode {
        id: 32,
        name: "Balanophoraceae Plastid",
        amino_acids: "FFLLSSSSYY*WCC*WLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSRRVVVVAAAADDEEGGGG",
        starts: "---M---------------M------------MMMM---------------M------------",
    },
    GeneticCode {
        id: 33,
        name: "Cephalodiscidae Mitochondrial",
        amino_acids: "FFLLSSSSYYY*CCWWLLLLPPPPHHQQRRRRIIIMTTTTNNKKSSSKVVVVAAAADDEEGGGG",
        starts: "---M---------------M---------------M---------------M------------",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_has_64_codons() {
        for t in TABLES {
            assert_eq!(t.amino_acids.len(), 64, "{}", t.id);
            assert_eq!(t.starts.len(), 64, "{}", t.id);
        }
    }

    #[test]
    fn the_standard_table_matches_the_old_translation() {
        let standard = genetic_code(1).unwrap();
        for a in "TCAG".bytes() {
            for b in "TCAG".bytes() {
                for c in "TCAG".bytes() {
                    let codon = [a, b, c];
                    let text = std::str::from_utf8(&codon).unwrap();
                    assert_eq!(
                        standard.amino_acid(&codon),
                        crate::seq_ops::codon_to_amino_acid(text),
                        "{text}"
                    );
                }
            }
        }
    }

    #[test]
    fn vertebrate_mitochondria_read_tga_as_tryptophan() {
        let mito = genetic_code(2).unwrap();
        let options = TranslateOptions::default();
        assert_eq!(mito.translate("ATGTGAAGA", options).unwrap(), "MW*");
        assert_eq!(
            genetic_code(1)
                .unwrap()
                .translate("ATGTGAAGA", options)
                .unwrap(),
            "M*R"
        );
    }

    #[test]
    fn a_cds_starts_with_m_whatever_its_first_codon_codes() {
        // TTG is a start in the bacterial table and leucine elsewhere.
        let bacterial = genetic_code(11).unwrap();
        let cds = TranslateOptions {
            cds: true,
            ..Default::default()
        };
        assert_eq!(bacterial.translate("TTGAAATAA", cds).unwrap(), "MK");
        assert!(bacterial
            .translate("TTGTAAAAATAA", cds)
            .unwrap_err()
            .contains("in-frame stop"));
        assert!(bacterial
            .translate("AAAAAATAA", cds)
            .unwrap_err()
            .contains("not a start"));
        assert!(bacterial
            .translate("ATGAAAAAA", cds)
            .unwrap_err()
            .contains("not a stop"));
        assert!(bacterial
            .translate("ATGAAATA", cds)
            .unwrap_err()
            .contains("whole number"));
    }
}
