//! Physical and chemical properties of a protein worked out from its
//! sequence, as ExPASy's ProtParam gives them.

const LETTERS: &[u8; 20] = b"ACDEFGHIKLMNPQRSTVWY";

/// Average masses of the free amino acids in daltons, in the order of
/// `LETTERS`, from the IUPAC standard atomic weights.
const MASS: [f64; 20] = [
    89.0932, 121.1582, 133.1027, 147.1293, 165.1891, 75.0666, 155.1546, 131.1729, 146.1876,
    131.1729, 149.2113, 132.1179, 115.1305, 146.1445, 174.201, 105.0926, 119.1192, 117.1463,
    204.2252, 181.1885,
];

const WATER: f64 = 18.0153;

/// Hydropathy: Kyte & Doolittle (1982) J Mol Biol 157:105-132.
const HYDROPATHY: [f64; 20] = [
    1.8, 2.5, -3.5, -3.5, 2.8, -0.4, -3.2, 4.5, -3.9, 3.8, 1.9, -3.5, -1.6, -3.5, -4.5, -0.8, -0.7,
    4.2, -0.9, -1.3,
];

/// Normalised flexibility: Vihinen, Torkkila & Riikonen (1994) Proteins
/// 19:141-149.
const FLEXIBILITY: [f64; 20] = [
    0.984, 0.906, 1.068, 1.094, 0.915, 1.031, 0.950, 0.927, 1.102, 0.935, 0.952, 1.048, 1.049,
    1.037, 1.008, 1.046, 0.997, 0.931, 0.904, 0.929,
];

/// Weights of the dipeptides, first residue by row: Guruprasad, Reddy &
/// Pandit (1990) Protein Eng 4:155-161, with ProtParam's values.
#[rustfmt::skip]
const INSTABILITY: [[f64; 20]; 20] = [
    [1.0, 44.94, -7.49, 1.0, 1.0, 1.0, -7.49, 1.0, 1.0, 1.0, 1.0, 1.0, 20.26, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
    [1.0, 1.0, 20.26, 1.0, 1.0, 1.0, 33.6, 1.0, 1.0, 20.26, 33.6, 1.0, 20.26, -6.54, 1.0, 1.0, 33.6, -6.54, 24.68, 1.0],
    [1.0, 1.0, 1.0, 1.0, -6.54, 1.0, 1.0, 1.0, -7.49, 1.0, 1.0, 1.0, 1.0, 1.0, -6.54, 20.26, -14.03, 1.0, 1.0, 1.0],
    [1.0, 44.94, 20.26, 33.6, 1.0, 1.0, -6.54, 20.26, 1.0, 1.0, 1.0, 1.0, 20.26, 20.26, 1.0, 20.26, 1.0, 1.0, -14.03, 1.0],
    [1.0, 1.0, 13.34, 1.0, 1.0, 1.0, 1.0, 1.0, -14.03, 1.0, 1.0, 1.0, 20.26, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 33.601],
    [-7.49, 1.0, 1.0, -6.54, 1.0, 13.34, 1.0, -7.49, -7.49, 1.0, 1.0, -7.49, 1.0, 1.0, 1.0, 1.0, -7.49, 1.0, 13.34, -7.49],
    [1.0, 1.0, 1.0, 1.0, -9.37, -9.37, 1.0, 44.94, 24.68, 1.0, 1.0, 24.68, -1.88, 1.0, 1.0, 1.0, -6.54, 1.0, -1.88, 44.94],
    [1.0, 1.0, 1.0, 44.94, 1.0, 1.0, 13.34, 1.0, -7.49, 20.26, 1.0, 1.0, -1.88, 1.0, 1.0, 1.0, 1.0, -7.49, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0, 1.0, -7.49, 1.0, -7.49, 1.0, -7.49, 33.6, 1.0, -6.54, 24.64, 33.6, 1.0, 1.0, -7.49, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, -7.49, 1.0, 1.0, 1.0, 20.26, 33.6, 20.26, 1.0, 1.0, 1.0, 24.68, 1.0],
    [13.34, 1.0, 1.0, 1.0, 1.0, 1.0, 58.28, 1.0, 1.0, 1.0, -1.88, 1.0, 44.94, -6.54, -6.54, 44.94, -1.88, 1.0, 1.0, 24.68],
    [1.0, -1.88, 1.0, 1.0, -14.03, -14.03, 1.0, 44.94, 24.68, 1.0, 1.0, 1.0, -1.88, -6.54, 1.0, 1.0, -7.49, 1.0, -9.37, 1.0],
    [20.26, -6.54, -6.54, 18.38, 20.26, 1.0, 1.0, 1.0, 1.0, 1.0, -6.54, 1.0, 20.26, 20.26, -6.54, 20.26, 1.0, 20.26, -1.88, 1.0],
    [1.0, -6.54, 20.26, 20.26, -6.54, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 20.26, 20.26, 1.0, 44.94, 1.0, -6.54, 1.0, -6.54],
    [1.0, 1.0, 1.0, 1.0, 1.0, -7.49, 20.26, 1.0, 1.0, 1.0, 1.0, 13.34, 20.26, 20.26, 58.28, 44.94, 1.0, 1.0, 58.28, -6.54],
    [1.0, 33.6, 1.0, 20.26, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 44.94, 20.26, 20.26, 20.26, 1.0, 1.0, 1.0, 1.0],
    [1.0, 1.0, 1.0, 20.26, 13.34, -7.49, 1.0, 1.0, 1.0, 1.0, 1.0, -14.03, 1.0, -6.54, 1.0, 1.0, 1.0, 1.0, -14.03, 1.0],
    [1.0, 1.0, -14.03, 1.0, 1.0, -7.49, 1.0, 1.0, -1.88, 1.0, 1.0, 1.0, 20.26, 1.0, 1.0, 1.0, -7.49, 1.0, 1.0, -6.54],
    [-14.03, 1.0, 1.0, 1.0, 1.0, -9.37, 24.68, 1.0, 1.0, 13.34, 24.68, 13.34, 1.0, 1.0, 1.0, 1.0, -14.03, -7.49, 1.0, 1.0],
    [24.68, 1.0, 24.68, -6.54, 1.0, -7.49, 13.34, 1.0, 1.0, 1.0, 44.94, 1.0, 13.34, 1.0, -15.91, 1.0, -7.49, 1.0, -9.37, 13.34],
];

/// pK values: Bjellqvist et al. (1993) Electrophoresis 14:1023-1031 and
/// (1994) 15:529-539, whose terminal groups depend on the residue there.
const PK_POSITIVE: [(u8, f64); 3] = [(b'K', 10.0), (b'R', 12.0), (b'H', 5.98)];
const PK_NEGATIVE: [(u8, f64); 4] = [(b'D', 4.05), (b'E', 4.45), (b'C', 9.0), (b'Y', 10.0)];

fn pk_n_terminus(residue: u8) -> f64 {
    match residue {
        b'A' => 7.59,
        b'M' => 7.0,
        b'S' => 6.93,
        b'P' => 8.36,
        b'T' => 6.82,
        b'V' => 7.44,
        b'E' => 7.7,
        _ => 7.5,
    }
}

fn pk_c_terminus(residue: u8) -> f64 {
    match residue {
        b'D' => 4.55,
        b'E' => 4.75,
        _ => 3.55,
    }
}

fn index_of(residue: u8) -> Option<usize> {
    LETTERS.iter().position(|letter| *letter == residue)
}

/// A protein of the twenty standard amino acids.
pub struct Protein {
    /// Where each residue stands in `LETTERS`.
    residues: Vec<usize>,
    counts: [usize; 20],
}

impl Protein {
    /// Refuses letters that stand for no one amino acid, as nothing here has
    /// a value for them. A stop at the very end is left out.
    pub fn new(sequence: &str) -> Result<Self, String> {
        let sequence = sequence.strip_suffix('*').unwrap_or(sequence);
        if sequence.is_empty() {
            return Err("the sequence is empty".into());
        }
        let mut counts = [0; 20];
        let mut residues = Vec::with_capacity(sequence.len());
        for (i, letter) in sequence.chars().enumerate() {
            let known = u8::try_from(letter.to_ascii_uppercase())
                .ok()
                .and_then(index_of)
                .ok_or_else(|| {
                    format!(
                        "'{letter}' at position {} is not one of the twenty amino acids",
                        i + 1
                    )
                })?;
            counts[known] += 1;
            residues.push(known);
        }
        Ok(Protein { residues, counts })
    }

    pub fn len(&self) -> usize {
        self.residues.len()
    }

    pub fn is_empty(&self) -> bool {
        self.residues.is_empty()
    }

    fn count(&self, letters: &[u8]) -> usize {
        letters
            .iter()
            .filter_map(|letter| index_of(*letter))
            .map(|index| self.counts[index])
            .sum()
    }

    /// The part of the residues that are one of `letters`.
    fn fraction(&self, letters: &[u8]) -> f64 {
        self.count(letters) as f64 / self.len() as f64
    }

    fn total(&self, scale: &[f64; 20]) -> f64 {
        self.counts
            .iter()
            .zip(scale)
            .map(|(n, value)| *n as f64 * value)
            .sum()
    }

    /// Average mass in daltons.
    pub fn molecular_weight(&self) -> f64 {
        self.total(&MASS) - (self.len() - 1) as f64 * WATER
    }

    /// Grand average of hydropathy.
    pub fn gravy(&self) -> f64 {
        self.total(&HYDROPATHY) / self.len() as f64
    }

    /// The fraction of F, W and Y: Lobry & Gautier (1994) Nucleic Acids Res
    /// 22:3174-3180.
    pub fn aromaticity(&self) -> f64 {
        self.fraction(b"FWY")
    }

    /// Above 40 is taken to mean unstable in a test tube.
    pub fn instability_index(&self) -> f64 {
        let pairs = self.residues.windows(2);
        let total: f64 = pairs.map(|pair| INSTABILITY[pair[0]][pair[1]]).sum();
        10.0 / self.len() as f64 * total
    }

    /// Molar extinction coefficient at 280 nm per M per cm, with every
    /// cysteine reduced, and with as many as can be in pairs: Pace et al.
    /// (1995) Protein Sci 4:2411-2423.
    pub fn extinction(&self) -> (i64, i64) {
        let reduced = 5500 * self.count(b"W") + 1490 * self.count(b"Y");
        let paired = reduced + 125 * (self.count(b"C") / 2);
        (reduced as i64, paired as i64)
    }

    /// The fractions of residues that favour a helix, a turn and a sheet.
    /// Leucine favours both helix and sheet.
    pub fn structure_fractions(&self) -> (f64, f64, f64) {
        (
            self.fraction(b"AEKLM"),
            self.fraction(b"DGNPS"),
            self.fraction(b"FILTVWY"),
        )
    }

    /// Net charge at a pH, by the Henderson-Hasselbalch equation.
    pub fn charge_at(&self, ph: f64) -> f64 {
        let positive = |pk: f64| 1.0 / (1.0 + 10f64.powf(ph - pk));
        let negative = |pk: f64| 1.0 / (1.0 + 10f64.powf(pk - ph));
        let first = LETTERS[self.residues[0]];
        let last = LETTERS[self.residues[self.len() - 1]];
        let mut charge = positive(pk_n_terminus(first)) - negative(pk_c_terminus(last));
        for (residue, pk) in PK_POSITIVE {
            charge += self.count(&[residue]) as f64 * positive(pk);
        }
        for (residue, pk) in PK_NEGATIVE {
            charge -= self.count(&[residue]) as f64 * negative(pk);
        }
        charge
    }

    /// The pH at which the net charge is none.
    pub fn isoelectric_point(&self) -> f64 {
        // The charge only falls as the pH rises.
        let (mut low, mut high) = (0.0, 14.0);
        for _ in 0..50 {
            let middle = (low + high) / 2.0;
            if self.charge_at(middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        (low + high) / 2.0
    }

    /// Flexibility averaged over nine residues, weighted from 0.25 at the
    /// ends to 1 in the middle: a value for each residue from the fifth to
    /// the fifth from last (Vihinen et al. 1994).
    pub fn flexibility(&self) -> Vec<f64> {
        const WEIGHTS: [f64; 9] = [
            0.25, 0.4375, 0.625, 0.8125, 1.0, 0.8125, 0.625, 0.4375, 0.25,
        ];
        self.residues
            .windows(WEIGHTS.len())
            .map(|window| {
                let weighted = window.iter().zip(WEIGHTS).map(|(r, w)| FLEXIBILITY[*r] * w);
                weighted.sum::<f64>() / WEIGHTS.iter().sum::<f64>()
            })
            .collect()
    }
}
