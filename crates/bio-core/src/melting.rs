//! Melting temperatures of nucleic acid duplexes: the nearest-neighbour
//! model, with mismatches and dangling ends, the formulas from GC content,
//! and the corrections for salt.

use crate::melting_tables as tables;
use crate::melting_tables::Stack;

/// Ions and nucleotides in the solution, in mM.
#[derive(Debug, Clone, Copy)]
pub struct Salt {
    pub na: f64,
    pub k: f64,
    pub tris: f64,
    pub mg: f64,
    pub dntps: f64,
}

impl Salt {
    /// Monovalent ions in M, Tris counting half as it is half ionised.
    fn monovalent(&self) -> f64 {
        (self.na + self.k + self.tris / 2.0) / 1000.0
    }

    /// The sodium that would do the same, in M, with the magnesium that
    /// nucleotides do not bind taken in: von Ahsen, Wittwer & Schütz (2001)
    /// Clin Chem 47:1956-1961.
    fn sodium_equivalent(&self) -> f64 {
        let free = (self.mg - self.dntps).max(0.0);
        self.monovalent() + 120.0 * free.sqrt() / 1000.0
    }
}

/// How salt other than the 1 M Na+ of the tables changes the result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SaltCorrection {
    None,
    /// Schildkraut & Lifson (1965) Biopolymers 3:195-208
    Schildkraut1965,
    /// Wetmur (1991) Crit Rev Biochem Mol Biol 26:227-259
    Wetmur1991,
    /// SantaLucia, Allawi & Seneviratne (1996) Biochemistry 35:3555-3562
    SantaLucia1996,
    /// SantaLucia (1998) PNAS 95:1460-1465, on the temperature
    SantaLucia1998Tm,
    /// SantaLucia (1998), on the entropy
    SantaLucia1998,
    /// Owczarzy et al. (2004) Biochemistry 43:3537-3554
    Owczarzy2004,
    /// Owczarzy et al. (2008) Biochemistry 47:5336-5353, for magnesium
    Owczarzy2008,
}

pub const SALT_CORRECTIONS: [(&str, SaltCorrection); 8] = [
    ("none", SaltCorrection::None),
    ("schildkraut_1965", SaltCorrection::Schildkraut1965),
    ("wetmur_1991", SaltCorrection::Wetmur1991),
    ("santalucia_1996", SaltCorrection::SantaLucia1996),
    ("santalucia_1998_tm", SaltCorrection::SantaLucia1998Tm),
    ("santalucia_1998", SaltCorrection::SantaLucia1998),
    ("owczarzy_2004", SaltCorrection::Owczarzy2004),
    ("owczarzy_2008", SaltCorrection::Owczarzy2008),
];

/// What a salt correction adds, and to what.
enum Change {
    Temperature(f64),
    Entropy(f64),
    /// To 1/Tm, in kelvin.
    Inverse(f64),
}

impl SaltCorrection {
    fn change(self, salt: &Salt, length: usize, gc: f64) -> Result<Change, String> {
        let sodium = salt.sodium_equivalent();
        if self != SaltCorrection::None && sodium <= 0.0 {
            return Err("the salt correction needs some na, k, tris or mg".into());
        }
        Ok(match self {
            SaltCorrection::None => Change::Temperature(0.0),
            SaltCorrection::Schildkraut1965 => Change::Temperature(16.6 * sodium.log10()),
            SaltCorrection::Wetmur1991 => {
                Change::Temperature(16.6 * (sodium / (1.0 + 0.7 * sodium)).log10())
            }
            SaltCorrection::SantaLucia1996 => Change::Temperature(12.5 * sodium.log10()),
            SaltCorrection::SantaLucia1998Tm => Change::Temperature(11.7 * sodium.log10()),
            SaltCorrection::SantaLucia1998 => {
                Change::Entropy(0.368 * (length as f64 - 1.0) * sodium.ln())
            }
            SaltCorrection::Owczarzy2004 => Change::Inverse(owczarzy_2004(sodium, gc)),
            SaltCorrection::Owczarzy2008 => Change::Inverse(owczarzy_2008(salt, length, gc)),
        })
    }
}

/// Equation 22 of the paper.
fn owczarzy_2004(sodium: f64, gc: f64) -> f64 {
    (4.29 * gc - 3.95) * 1e-5 * sodium.ln() + 9.40e-6 * sodium.ln().powi(2)
}

/// Equations 16 and 18 to 20 of the paper, chosen between by the ratio of
/// magnesium to monovalent ions (its figure 9).
fn owczarzy_2008(salt: &Salt, length: usize, gc: f64) -> f64 {
    let monovalent = salt.monovalent();
    let (mut mg, dntps) = (salt.mg / 1000.0, salt.dntps / 1000.0);
    if dntps > 0.0 {
        // What is left free, as each nucleotide can bind one.
        let ka = 3e4;
        let b = ka * dntps - ka * mg + 1.0;
        mg = (-b + (b * b + 4.0 * ka * mg).sqrt()) / (2.0 * ka);
    }
    let (mut a, mut d, mut g) = (3.92, 1.42, 8.31);
    if monovalent > 0.0 {
        let ratio = mg.sqrt() / monovalent;
        let ln = monovalent.ln();
        if ratio < 0.22 {
            return owczarzy_2004(monovalent, gc);
        }
        if ratio < 6.0 {
            a = 3.92 * (0.843 - 0.352 * monovalent.sqrt() * ln);
            d = 1.42 * (1.279 - 4.03e-3 * ln - 8.03e-3 * ln.powi(2));
            g = 8.31 * (0.486 - 0.258 * ln + 5.25e-3 * ln.powi(3));
        }
    }
    let ln = mg.ln();
    let bases = 2.0 * (length as f64 - 1.0);
    (a - 0.911 * ln + gc * (6.26 + d * ln) + (-48.2 + 52.5 * ln + g * ln.powi(2)) / bases) * 1e-5
}

// ── Nearest neighbours ───────────────────────────────────────────────

/// What the two strands are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Duplex {
    Dna,
    Rna,
    /// The first strand RNA, the other DNA.
    Hybrid,
}

/// A published set of nearest-neighbour values in 1 M Na+: enthalpies in
/// kcal/mol and entropies in cal/(mol K).
pub struct NearestNeighbours {
    pub name: &'static str,
    pub duplex: Duplex,
    /// Starting a duplex, then for each end that is A·T and each that is G·C.
    init: (f64, f64),
    init_at: (f64, f64),
    init_gc: (f64, f64),
    /// Starting entropy with a G·C pair anywhere, and with none (Breslauer).
    init_any_gc: f64,
    init_no_gc: f64,
    symmetry: f64,
    stacks: &'static [Stack],
}

const PLAIN: NearestNeighbours = NearestNeighbours {
    name: "",
    duplex: Duplex::Dna,
    init: (0.0, 0.0),
    init_at: (0.0, 0.0),
    init_gc: (0.0, 0.0),
    init_any_gc: 0.0,
    init_no_gc: 0.0,
    symmetry: -1.4,
    stacks: &[],
};

pub const NEAREST_NEIGHBOURS: [NearestNeighbours; 8] = [
    NearestNeighbours {
        name: "breslauer_1986",
        init_any_gc: -16.8,
        init_no_gc: -20.1,
        symmetry: -1.3,
        stacks: tables::BRESLAUER_1986,
        ..PLAIN
    },
    NearestNeighbours {
        name: "sugimoto_1996",
        init: (0.6, -9.0),
        stacks: tables::SUGIMOTO_1996,
        ..PLAIN
    },
    NearestNeighbours {
        name: "allawi_1997",
        init_at: (2.3, 4.1),
        init_gc: (0.1, -2.8),
        stacks: tables::ALLAWI_1997,
        ..PLAIN
    },
    NearestNeighbours {
        name: "santalucia_2004",
        init: (0.2, -5.7),
        init_at: (2.2, 6.9),
        stacks: tables::SANTALUCIA_2004,
        ..PLAIN
    },
    NearestNeighbours {
        name: "freier_1986",
        duplex: Duplex::Rna,
        init: (0.0, -10.8),
        stacks: tables::FREIER_1986,
        ..PLAIN
    },
    NearestNeighbours {
        name: "xia_1998",
        duplex: Duplex::Rna,
        init: (3.61, -1.5),
        init_at: (3.72, 10.5),
        stacks: tables::XIA_1998,
        ..PLAIN
    },
    NearestNeighbours {
        name: "chen_2012",
        duplex: Duplex::Rna,
        init: (6.40, 6.99),
        init_at: (3.85, 11.04),
        stacks: tables::CHEN_2012,
        ..PLAIN
    },
    NearestNeighbours {
        name: "sugimoto_1995",
        duplex: Duplex::Hybrid,
        init: (1.9, -3.9),
        symmetry: 0.0,
        stacks: tables::SUGIMOTO_1995,
        ..PLAIN
    },
];

/// Two strands and how much of each there is.
pub struct Strands<'a> {
    /// Read 5' to 3'.
    pub sequence: &'a str,
    /// The other strand, read 3' to 5' so that it lies base under base; the
    /// exact complement when not given.
    pub complement: Option<&'a str>,
    /// How many bases the first strand starts after the other.
    pub shift: i64,
    /// The strand there is more of and the other one, in nM.
    pub concentrations: (f64, f64),
    /// The strand pairs with another of itself.
    pub self_complementary: bool,
}

/// The gas constant in cal/(mol K).
const GAS: f64 = 1.987;

/// Melting temperature in °C from the nearest-neighbour model.
pub fn nearest_neighbour(
    strands: &Strands,
    table: &NearestNeighbours,
    salt: &Salt,
    correction: SaltCorrection,
) -> Result<f64, String> {
    let sequence = bases(strands.sequence, "the sequence")?;
    if sequence.len() < 2 {
        return Err("the nearest-neighbour model needs at least two bases".into());
    }
    let other = match strands.complement {
        Some(other) => bases(other, "the complement")?,
        None if sequence.contains(&b'I') => {
            return Err("a sequence with I (inosine) needs its complement".into())
        }
        None => sequence.iter().map(|b| partner(*b)).collect(),
    };
    let (top, bottom) = lay_out(&sequence, &other, strands.shift)?;
    let (enthalpy, mut entropy) = duplex_energy(&top, &bottom, table)?;

    let (more, fewer) = strands.concentrations;
    let mut concentration = (more - fewer / 2.0) * 1e-9;
    if strands.self_complementary {
        concentration = more * 1e-9;
        entropy += table.symmetry;
    }
    if concentration <= 0.0 {
        return Err("the strand concentration must be above half that of the other strand".into());
    }
    let change = correction.change(salt, sequence.len(), gc_fraction(&sequence))?;
    if let Change::Entropy(change) = change {
        entropy += change;
    }
    let kelvin = 1000.0 * enthalpy / (entropy + GAS * concentration.ln());
    let kelvin = match change {
        Change::Entropy(_) => kelvin,
        Change::Temperature(change) => kelvin + change,
        Change::Inverse(change) => 1.0 / (1.0 / kelvin + change),
    };
    Ok(kelvin - 273.15)
}

/// The bases in capitals, with T for U. I is inosine.
fn bases(sequence: &str, what: &str) -> Result<Vec<u8>, String> {
    sequence
        .chars()
        .enumerate()
        .map(|(i, letter)| match letter.to_ascii_uppercase() {
            'U' => Ok(b'T'),
            base @ ('A' | 'C' | 'G' | 'T' | 'I') => Ok(base as u8),
            _ => Err(format!(
                "{what} has '{letter}' at position {}; a melting temperature needs known bases",
                i + 1
            )),
        })
        .collect()
}

/// The base that pairs with one.
fn partner(base: u8) -> u8 {
    match base {
        b'A' => b'T',
        b'C' => b'G',
        b'G' => b'C',
        b'T' => b'A',
        other => other,
    }
}

fn gc_count(sequence: &[u8]) -> usize {
    sequence.iter().filter(|b| matches!(b, b'G' | b'C')).count()
}

fn gc_fraction(sequence: &[u8]) -> f64 {
    gc_count(sequence) as f64 / sequence.len() as f64
}

/// The strands one above the other, a `.` where only one of them is. Of
/// several unpaired bases at an end only the nearest counts.
fn lay_out(sequence: &[u8], other: &[u8], shift: i64) -> Result<(Vec<u8>, Vec<u8>), String> {
    let gap = usize::try_from(shift.unsigned_abs()).unwrap_or(usize::MAX / 4);
    let (above, below) = if shift > 0 { (gap, 0) } else { (0, gap) };
    let (end_above, end_below) = (above + sequence.len(), below + other.len());
    let (start, end) = (above.max(below), end_above.min(end_below));
    if end < start + 2 {
        return Err("the strands overlap by fewer than two bases".into());
    }
    let columns = start.saturating_sub(1)..(end + 1).min(end_above.max(end_below));
    let lay = |strand: &[u8], before: usize| -> Vec<u8> {
        columns
            .clone()
            .map(|i| {
                let base = i.checked_sub(before).and_then(|i| strand.get(i));
                base.copied().unwrap_or(b'.')
            })
            .collect()
    };
    Ok((lay(sequence, above), lay(other, below)))
}

/// Two bases of each strand, the second under the first.
#[derive(Clone, Copy, PartialEq)]
struct Step([u8; 2], [u8; 2]);

impl Step {
    /// The same step read from the other strand.
    fn turned(self) -> Step {
        let Step([a, b], [c, d]) = self;
        Step([d, c], [b, a])
    }

    fn value(self, table: &[Stack]) -> Option<(f64, f64)> {
        table
            .iter()
            .find(|(top, bottom, _, _)| Step(**top, **bottom) == self)
            .map(|(_, _, enthalpy, entropy)| (*enthalpy, *entropy))
    }

    fn value_either_way(self, table: &[Stack]) -> Option<(f64, f64)> {
        self.value(table).or_else(|| self.turned().value(table))
    }
}

impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c, d] = [self.0[0], self.0[1], self.1[0], self.1[1]].map(char::from);
        write!(f, "5'-{a}{b}-3' over 3'-{c}{d}-5'")
    }
}

/// Enthalpy and entropy of the duplex in 1 M Na+.
fn duplex_energy(
    top: &[u8],
    bottom: &[u8],
    table: &NearestNeighbours,
) -> Result<(f64, f64), String> {
    let (mut enthalpy, mut entropy) = (0.0, 0.0);
    let mut add = |(h, s): (f64, f64)| {
        enthalpy += h;
        entropy += s;
    };
    let step = |i: usize| Step([top[i], top[i + 1]], [bottom[i], bottom[i + 1]]);
    let missing = |what: &str, step: Step| {
        format!(
            "the table {} has no value for {what} {step}; T stands for U too",
            table.name
        )
    };
    let dangling: &[Stack] = match table.duplex {
        Duplex::Dna => tables::DNA_DANGLING,
        Duplex::Rna => tables::RNA_DANGLING,
        Duplex::Hybrid => &[],
    };
    let (mut first, mut last) = (0, top.len() - 1);

    // An unpaired base at either end.
    if top[first] == b'.' || bottom[first] == b'.' {
        let end = step(first);
        add(end
            .value_either_way(dangling)
            .ok_or_else(|| missing("the dangling end", end))?);
        first += 1;
    }
    if top[last] == b'.' || bottom[last] == b'.' {
        let end = step(last - 1);
        add(end
            .value_either_way(dangling)
            .ok_or_else(|| missing("the dangling end", end))?);
        last -= 1;
    }
    // Then a mismatch at either end. These read towards the mismatch; what
    // is not in the table, such as a G·T with none beside it, is left to the
    // tables of stacked pairs.
    if table.duplex == Duplex::Dna {
        let mismatches = tables::DNA_TERMINAL_MISMATCH;
        if last > first {
            if let Some(value) = step(first).turned().value(mismatches) {
                add(value);
                first += 1;
            }
        }
        if last > first {
            if let Some(value) = step(last - 1).value(mismatches) {
                add(value);
                last -= 1;
            }
        }
    }

    let stacked = &top[first..=last];
    add(table.init);
    let start = match gc_count(stacked) {
        0 => table.init_no_gc,
        _ => table.init_any_gc,
    };
    add((0.0, start));
    for end in [top[first], top[last]] {
        match end {
            b'A' | b'T' => add(table.init_at),
            b'G' | b'C' => add(table.init_gc),
            _ => {}
        }
    }
    for i in first..last {
        let step = step(i);
        let value = match table.duplex {
            // The strands of a hybrid differ, so a step reads one way only.
            Duplex::Hybrid => step.value(table.stacks),
            Duplex::Rna => step.value_either_way(table.stacks),
            Duplex::Dna => step
                .value_either_way(table.stacks)
                .or_else(|| step.value_either_way(tables::DNA_MISMATCH)),
        };
        add(value.ok_or_else(|| missing("the step", step))?);
    }
    Ok((enthalpy, entropy))
}

// ── Formulas from GC content ─────────────────────────────────────────

/// `a + b·%GC - c/N`, and the salt term that goes with it.
pub struct GcFormula {
    a: f64,
    b: f64,
    c: f64,
    correction: SaltCorrection,
}

const fn formula(a: f64, b: f64, c: f64, correction: SaltCorrection) -> GcFormula {
    GcFormula {
        a,
        b,
        c,
        correction,
    }
}

/// The formulas in common use, numbered as in Biopython: 1 and 3 from Marmur
/// & Doty (1962) J Mol Biol 5:109-118, with later length and salt terms
/// (Chester & Marshak 1993, Schildkraut & Lifson 1965); 2 for QuikChange
/// mutagenesis; 4 for DNA, 5 for RNA and 6 for hybrids, Wetmur (1991); 7 for
/// long products, as Primer3 uses; 8 from von Ahsen et al. (2001).
pub const GC_FORMULAS: [GcFormula; 8] = [
    formula(69.3, 0.41, 650.0, SaltCorrection::None),
    formula(81.5, 0.41, 675.0, SaltCorrection::None),
    formula(81.5, 0.41, 675.0, SaltCorrection::Schildkraut1965),
    formula(81.5, 0.41, 500.0, SaltCorrection::Wetmur1991),
    formula(78.0, 0.7, 500.0, SaltCorrection::Wetmur1991),
    formula(67.0, 0.8, 500.0, SaltCorrection::Wetmur1991),
    formula(81.5, 0.41, 600.0, SaltCorrection::Schildkraut1965),
    formula(77.1, 0.41, 528.0, SaltCorrection::SantaLucia1998Tm),
];

/// Melting temperature in °C from length and GC content, a degree lower for
/// each percent of the bases that do not pair with `complement`.
pub fn gc_formula(
    sequence: &str,
    complement: Option<&str>,
    formula: &GcFormula,
    salt: &Salt,
) -> Result<f64, String> {
    let sequence = bases(sequence, "the sequence")?;
    if sequence.is_empty() {
        return Err("the sequence is empty".into());
    }
    let length = sequence.len() as f64;
    let mut mismatched = 0;
    if let Some(other) = complement {
        let other = bases(other, "the complement")?;
        if other.len() != sequence.len() {
            return Err(format!(
                "the complement has {} bases and the sequence {}; only the method \"nn\" takes \
                 dangling ends",
                other.len(),
                sequence.len()
            ));
        }
        let pairs = sequence.iter().zip(&other);
        mismatched = pairs.filter(|(a, b)| **a != partner(**b)).count();
    }
    let correction = match formula.correction.change(salt, sequence.len(), 0.0)? {
        Change::Temperature(change) => change,
        Change::Entropy(_) | Change::Inverse(_) => 0.0,
    };
    Ok(
        formula.a + formula.b * 100.0 * gc_fraction(&sequence) - formula.c / length + correction
            - 100.0 * mismatched as f64 / length,
    )
}

/// Two degrees for each A·T pair and four for each G·C, for a probe of 14 to
/// 20 bases: Thein & Wallace (1986), in Human Genetic Diseases, 33-50.
pub fn wallace(sequence: &str) -> Result<f64, String> {
    let sequence = bases(sequence, "the sequence")?;
    if sequence.contains(&b'I') {
        return Err("the Wallace rule has no value for I (inosine)".into());
    }
    Ok((2 * sequence.len() + 2 * gc_count(&sequence)) as f64)
}
