//! Macromolecular structures: reading PDB and mmCIF coordinates, torsion
//! angles, solvent-accessible surface and superposition.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Atom {
    /// `ATOM` or `HETATM`.
    pub record: String,
    pub serial: Option<i64>,
    pub name: String,
    pub residue: String,
    pub chain: String,
    pub number: Option<i64>,
    pub insertion: String,
    /// The letter of an alternate location, or nothing.
    pub alternate: String,
    pub occupancy: f64,
    pub position: [f64; 3],
    pub b_factor: f64,
    pub element: String,
    pub model: i64,
}

/// The atoms of PDB text, every model and alternate location.
pub fn parse_pdb(text: &str) -> Result<Vec<Atom>, String> {
    let mut out = Vec::new();
    let mut model = 1;
    // The highest number a model has had, and whether the last one ended.
    let mut highest = 0;
    let mut ended = false;
    for (i, line) in text.lines().enumerate() {
        let cell = |range: std::ops::Range<usize>| line.get(range).map(str::trim).unwrap_or("");
        match cell(0..6.min(line.len())) {
            "MODEL" => {
                model = line
                    .get(6..)
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(highest + 1);
                highest = highest.max(model);
                ended = false;
            }
            "ENDMDL" => ended = true,
            record @ ("ATOM" | "HETATM") => {
                // Atoms after the end of a model are of another one, also
                // when no MODEL record says so.
                if ended {
                    model = highest + 1;
                    ended = false;
                }
                highest = highest.max(model);
                // Placing a damaged atom at 0, 0, 0 would quietly change
                // every distance.
                let coordinate = |range, axis| {
                    let value = cell(range).parse::<f64>().ok();
                    value
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| format!("line {} has no readable {axis} coordinate", i + 1))
                };
                out.push(Atom {
                    record: record.to_string(),
                    serial: cell(6..11).parse().ok(),
                    name: cell(12..16).to_string(),
                    alternate: cell(16..17).to_string(),
                    residue: cell(17..20).to_string(),
                    chain: cell(21..22).to_string(),
                    number: cell(22..26).parse().ok(),
                    insertion: cell(26..27).to_string(),
                    position: [
                        coordinate(30..38, "x")?,
                        coordinate(38..46, "y")?,
                        coordinate(46..54, "z")?,
                    ],
                    occupancy: cell(54..60).parse().unwrap_or(1.0),
                    b_factor: cell(60..66).parse().unwrap_or(0.0),
                    element: cell(76..line.len().clamp(76, 78)).to_string(),
                    model,
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A value of a CIF file. `.` and `?` stand for nothing, unless in quotes.
#[derive(Debug, Clone, PartialEq)]
enum Token<'a> {
    Value(&'a str, bool),
    /// A text field between lines that start with a semicolon.
    Text,
}

impl Token<'_> {
    fn text(&self) -> &str {
        match self {
            Token::Value(text, quoted) if *quoted || !matches!(*text, "." | "?") => text,
            _ => "",
        }
    }
}

/// The words of CIF text with the line each is on.
struct Words<'a> {
    lines: std::iter::Enumerate<std::str::Lines<'a>>,
    rest: &'a str,
    line: usize,
}

impl<'a> Words<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            lines: text.lines().enumerate(),
            rest: "",
            line: 0,
        }
    }
}

impl<'a> Iterator for Words<'a> {
    type Item = Result<Token<'a>, String>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.is_empty() || self.rest.starts_with('#') {
                let (i, line) = self.lines.next()?;
                self.line = i + 1;
                self.rest = line;
                if line.starts_with(';') {
                    let start = self.line;
                    for (i, line) in self.lines.by_ref() {
                        self.line = i + 1;
                        if let Some(after) = line.strip_prefix(';') {
                            self.rest = after;
                            return Some(Ok(Token::Text));
                        }
                    }
                    self.rest = "";
                    return Some(Err(format!(
                        "the text that starts on line {start} does not end"
                    )));
                }
                continue;
            }
            let first = self.rest.as_bytes()[0];
            if first == b'\'' || first == b'"' {
                // The quote ends at the same mark followed by a space.
                let bytes = self.rest.as_bytes();
                let end = (1..bytes.len()).find(|&i| {
                    bytes[i] == first && bytes.get(i + 1).is_none_or(|b| b.is_ascii_whitespace())
                });
                let Some(end) = end else {
                    return Some(Err(format!(
                        "line {} has a quote that does not end",
                        self.line
                    )));
                };
                let word = &self.rest[1..end];
                self.rest = &self.rest[end + 1..];
                return Some(Ok(Token::Value(word, true)));
            }
            let end = self
                .rest
                .find(|c: char| c.is_whitespace())
                .unwrap_or(self.rest.len());
            let word = &self.rest[..end];
            self.rest = &self.rest[end..];
            return Some(Ok(Token::Value(word, false)));
        }
    }
}

/// Whose names and numbers of chains, residues and atoms to use: the authors'
/// as in a PDB file, or those of the mmCIF archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    Author,
    Archive,
}

/// The atoms of mmCIF text, every model and alternate location.
pub fn parse_mmcif(text: &str, names: Names) -> Result<Vec<Atom>, String> {
    let mut words = Words::new(text);
    let mut atoms = Vec::new();
    let mut found = false;
    // Outside a loop, `_atom_site.x value` gives a single atom.
    let mut single: Vec<(String, String)> = Vec::new();
    let mut word = words.next().transpose()?;
    while let Some(token) = word.take() {
        let Token::Value(name, false) = token else {
            word = words.next().transpose()?;
            continue;
        };
        if name.eq_ignore_ascii_case("loop_") {
            let mut columns: Vec<String> = Vec::new();
            word = words.next().transpose()?;
            while let Some(Token::Value(name, false)) = &word {
                if !name.starts_with('_') {
                    break;
                }
                columns.push(name.to_ascii_lowercase());
                word = words.next().transpose()?;
            }
            let ours = columns.iter().any(|c| c.starts_with("_atom_site."));
            let layout = if ours {
                found = true;
                Some(Layout::new(&columns, names)?)
            } else {
                None
            };
            let mut row: Vec<String> = Vec::with_capacity(columns.len());
            while let Some(token) = &word {
                if let Token::Value(name, false) = token {
                    let low = name.get(..5).map(str::to_ascii_lowercase);
                    if name.starts_with('_')
                        || low.as_deref() == Some("loop_")
                        || low.as_deref() == Some("data_")
                        || low.as_deref() == Some("save_")
                    {
                        break;
                    }
                }
                if let Some(layout) = &layout {
                    row.push(token.text().to_string());
                    if row.len() == columns.len() {
                        atoms.push(layout.atom(&row, words.line)?);
                        row.clear();
                    }
                }
                word = words.next().transpose()?;
            }
            if !row.is_empty() {
                return Err(format!(
                    "the last atom before line {} has {} values for {} columns; the file may be cut short",
                    words.line,
                    row.len(),
                    columns.len()
                ));
            }
        } else if name.to_ascii_lowercase().starts_with("_atom_site.") {
            let value = words.next().transpose()?;
            single.push((
                name.to_ascii_lowercase(),
                value.as_ref().map_or("", |v| v.text()).to_string(),
            ));
            word = words.next().transpose()?;
        } else if name.starts_with('_') {
            // A name and its value, which might itself look like a name.
            words.next().transpose()?;
            word = words.next().transpose()?;
        } else {
            word = words.next().transpose()?;
        }
    }
    if !single.is_empty() {
        let (columns, row): (Vec<String>, Vec<String>) = single.into_iter().unzip();
        atoms.push(Layout::new(&columns, names)?.atom(&row, words.line)?);
    } else if !found {
        return Err("there is no _atom_site table, so this has no mmCIF coordinates".into());
    }
    Ok(atoms)
}

/// Where each thing is in a row of _atom_site.
struct Layout {
    record: Option<usize>,
    serial: Option<usize>,
    name: usize,
    alternate: Option<usize>,
    residue: usize,
    chain: usize,
    number: Option<usize>,
    insertion: Option<usize>,
    position: [usize; 3],
    occupancy: Option<usize>,
    b_factor: Option<usize>,
    element: Option<usize>,
    model: Option<usize>,
}

impl Layout {
    fn new(columns: &[String], names: Names) -> Result<Self, String> {
        let at = |name: &str| {
            columns
                .iter()
                .position(|c| c.strip_prefix("_atom_site.") == Some(name))
        };
        // Either kind of name is better than none.
        let either = |name: &str| {
            let (a, b) = (format!("auth_{name}"), format!("label_{name}"));
            match names {
                Names::Author => at(&a).or_else(|| at(&b)),
                Names::Archive => at(&b).or_else(|| at(&a)),
            }
        };
        let need = |found: Option<usize>, what: &str| {
            found.ok_or_else(|| format!("_atom_site has no {what}"))
        };
        Ok(Self {
            record: at("group_pdb"),
            serial: at("id"),
            name: need(either("atom_id"), "atom names (label_atom_id)")?,
            alternate: at("label_alt_id"),
            residue: need(either("comp_id"), "residue names (label_comp_id)")?,
            chain: need(either("asym_id"), "chains (label_asym_id)")?,
            number: either("seq_id"),
            insertion: at("pdbx_pdb_ins_code"),
            position: [
                need(at("cartn_x"), "Cartn_x")?,
                need(at("cartn_y"), "Cartn_y")?,
                need(at("cartn_z"), "Cartn_z")?,
            ],
            occupancy: at("occupancy"),
            b_factor: at("b_iso_or_equiv"),
            element: at("type_symbol"),
            model: at("pdbx_pdb_model_num"),
        })
    }

    fn atom(&self, row: &[String], line: usize) -> Result<Atom, String> {
        let cell = |at: Option<usize>| at.map_or("", |i| row[i].as_str());
        let coordinate = |axis: usize| {
            let value = row[self.position[axis]].parse::<f64>().ok();
            value.filter(|v| v.is_finite()).ok_or_else(|| {
                format!(
                    "the atom that ends on line {line} has no readable {} coordinate",
                    ["x", "y", "z"][axis]
                )
            })
        };
        Ok(Atom {
            record: match cell(self.record) {
                "" => "ATOM".to_string(),
                record => record.to_string(),
            },
            serial: cell(self.serial).parse().ok(),
            name: row[self.name].clone(),
            residue: row[self.residue].clone(),
            chain: row[self.chain].clone(),
            number: cell(self.number).parse().ok(),
            insertion: cell(self.insertion).to_string(),
            alternate: cell(self.alternate).to_string(),
            occupancy: cell(self.occupancy).parse().unwrap_or(1.0),
            position: [coordinate(0)?, coordinate(1)?, coordinate(2)?],
            b_factor: cell(self.b_factor).parse().unwrap_or(0.0),
            element: cell(self.element).to_string(),
            model: cell(self.model).parse().unwrap_or(1),
        })
    }
}

/// Which of the places an atom was seen in to keep.
#[derive(Debug, Clone, PartialEq)]
pub enum Alternates {
    /// In each residue, the letter A, or the one that comes first without an A.
    First,
    /// In each residue, the letter with the most occupancy.
    Highest,
    /// This letter, and atoms with one place only.
    Letter(String),
    All,
}

/// The atoms of one model (the first when `model` is nothing), or of all, and
/// the alternate locations asked for.
pub fn select(
    atoms: Vec<Atom>,
    model: Option<i64>,
    all_models: bool,
    alternates: &Alternates,
) -> Vec<Atom> {
    let first = atoms.first().map(|a| a.model);
    let wanted = model.or(first);
    let atoms: Vec<Atom> = atoms
        .into_iter()
        .filter(|a| all_models || Some(a.model) == wanted)
        .collect();
    if *alternates == Alternates::All {
        return atoms;
    }
    if let Alternates::Letter(letter) = alternates {
        return atoms
            .into_iter()
            .filter(|a| a.alternate.is_empty() || a.alternate == *letter)
            .collect();
    }
    // A whole residue keeps to one letter: two letters can be two kinds of
    // residue, whose atoms do not belong together.
    let key = |a: &Atom| (a.model, a.chain.clone(), a.number, a.insertion.clone());
    let mut letters: HashMap<_, Vec<(String, f64, usize)>> = HashMap::new();
    for a in atoms.iter().filter(|a| !a.alternate.is_empty()) {
        let seen = letters.entry(key(a)).or_default();
        match seen
            .iter_mut()
            .find(|(letter, _, _)| *letter == a.alternate)
        {
            Some((_, sum, count)) => {
                *sum += a.occupancy;
                *count += 1;
            }
            None => seen.push((a.alternate.clone(), a.occupancy, 1)),
        }
    }
    let chosen: HashMap<_, String> = letters
        .into_iter()
        .map(|(residue, seen)| {
            let mut best = seen.iter().position(|s| s.0 == "A").unwrap_or(0);
            if *alternates == Alternates::Highest {
                for i in 0..seen.len() {
                    let mean = |i: usize| seen[i].1 / seen[i].2 as f64;
                    if mean(i) > mean(best) + 1e-9 {
                        best = i;
                    }
                }
            }
            (residue, seen[best].0.clone())
        })
        .collect();
    atoms
        .into_iter()
        .filter(|a| a.alternate.is_empty() || chosen.get(&key(a)) == Some(&a.alternate))
        .collect()
}

// ---------------------------------------------------------------------------
// Angles
// ---------------------------------------------------------------------------

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(minus(a, b), minus(a, b)).sqrt()
}

/// The torsion angle of four points in degrees, from -180 to 180: seen along
/// the middle pair, how far the last turns clockwise from the first. `None`
/// when three of them are on a line.
pub fn torsion(p: [[f64; 3]; 4]) -> Option<f64> {
    let (a, b, c) = (minus(p[1], p[0]), minus(p[2], p[1]), minus(p[3], p[2]));
    let (n, m) = (cross(a, b), cross(b, c));
    let length = dot(b, b).sqrt();
    if length < 1e-9 || dot(n, n).sqrt() < 1e-9 || dot(m, m).sqrt() < 1e-9 {
        return None;
    }
    let degrees = (dot(cross(n, m), b) / length).atan2(dot(n, m)).to_degrees();
    Some(if degrees == -180.0 { 180.0 } else { degrees })
}

/// The atoms of each side-chain angle chi1, chi2 and so on (IUPAC-IUB 1970).
pub fn side_chain(residue: &str) -> &'static [[&'static str; 4]] {
    const CG: [&str; 4] = ["N", "CA", "CB", "CG"];
    match residue {
        "ARG" => &[
            CG,
            ["CA", "CB", "CG", "CD"],
            ["CB", "CG", "CD", "NE"],
            ["CG", "CD", "NE", "CZ"],
            ["CD", "NE", "CZ", "NH1"],
        ],
        "ASN" | "ASP" => &[CG, ["CA", "CB", "CG", "OD1"]],
        "CYS" => &[["N", "CA", "CB", "SG"]],
        "GLN" | "GLU" => &[CG, ["CA", "CB", "CG", "CD"], ["CB", "CG", "CD", "OE1"]],
        "HIS" => &[CG, ["CA", "CB", "CG", "ND1"]],
        "ILE" => &[["N", "CA", "CB", "CG1"], ["CA", "CB", "CG1", "CD1"]],
        "LEU" | "PHE" | "TYR" | "TRP" => &[CG, ["CA", "CB", "CG", "CD1"]],
        "LYS" => &[
            CG,
            ["CA", "CB", "CG", "CD"],
            ["CB", "CG", "CD", "CE"],
            ["CG", "CD", "CE", "NZ"],
        ],
        "MET" => &[CG, ["CA", "CB", "CG", "SD"], ["CB", "CG", "SD", "CE"]],
        // Selenomethionine, which takes the place of methionine in crystals.
        "MSE" => &[CG, ["CA", "CB", "CG", "SE"], ["CB", "CG", "SE", "CE"]],
        "PRO" => &[CG, ["CA", "CB", "CG", "CD"]],
        "SER" => &[["N", "CA", "CB", "OG"]],
        "THR" => &[["N", "CA", "CB", "OG1"]],
        "VAL" => &[["N", "CA", "CB", "CG1"]],
        _ => &[],
    }
}

// ---------------------------------------------------------------------------
// Surface
// ---------------------------------------------------------------------------

/// Van der Waals radius in Angstrom (Bondi 1964). `None` for an element without one here.
pub fn radius(element: &str) -> Option<f64> {
    Some(match element.to_ascii_uppercase().as_str() {
        "H" | "D" => 1.20,
        "C" => 1.70,
        "N" => 1.55,
        "O" => 1.52,
        "F" => 1.47,
        "P" => 1.80,
        "S" => 1.80,
        "CL" => 1.75,
        "BR" => 1.85,
        "I" => 1.98,
        "SE" => 1.90,
        "SI" => 2.10,
        "NA" => 2.27,
        "K" => 2.75,
        "MG" => 1.73,
        "ZN" => 1.39,
        "CU" => 1.40,
        "NI" => 1.63,
        _ => return None,
    })
}

/// The most surface a residue X can show in a Gly-X-Gly tripeptide, in square
/// Angstrom (Tien et al. 2013, theoretical values).
pub fn most_surface(residue: &str) -> Option<f64> {
    Some(match residue {
        "ALA" => 129.0,
        "ARG" => 274.0,
        "ASN" => 195.0,
        "ASP" => 193.0,
        "CYS" => 167.0,
        "GLN" => 225.0,
        "GLU" => 223.0,
        "GLY" => 104.0,
        "HIS" => 224.0,
        "ILE" => 197.0,
        "LEU" => 201.0,
        "LYS" => 236.0,
        "MET" => 224.0,
        "PHE" => 240.0,
        "PRO" => 159.0,
        "SER" => 155.0,
        "THR" => 172.0,
        "TRP" => 285.0,
        "TYR" => 263.0,
        "VAL" => 174.0,
        _ => return None,
    })
}

/// Points spread evenly over a sphere of radius one, along a spiral that
/// turns by the golden angle.
fn sphere(points: usize) -> Vec<[f64; 3]> {
    let turn = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    (0..points)
        .map(|i| {
            let z = 1.0 - (2 * i + 1) as f64 / points as f64;
            let r = (1.0 - z * z).sqrt();
            let (sin, cos) = (turn * i as f64).sin_cos();
            [r * cos, r * sin, z]
        })
        .collect()
}

/// The solvent-accessible surface of each atom (Shrake & Rupley 1973): the
/// share of test points around it, at its radius and a probe's, that no other
/// atom's sphere has in it.
pub fn accessible_surface(
    positions: &[[f64; 3]],
    radii: &[f64],
    probe: f64,
    points: usize,
) -> Vec<f64> {
    let reach: Vec<f64> = radii.iter().map(|r| r + probe).collect();
    let widest = reach.iter().copied().fold(0.0, f64::max);
    let cell = (2.0 * widest).max(1e-6);
    let place = |p: [f64; 3]| p.map(|x| (x / cell).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        grid.entry(place(*p)).or_default().push(i);
    }
    let unit = sphere(points);
    let mut near: Vec<(usize, f64)> = Vec::new();
    (0..positions.len())
        .map(|i| {
            near.clear();
            let home = place(positions[i]);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let here = [home[0] + dx, home[1] + dy, home[2] + dz];
                        for &j in grid.get(&here).into_iter().flatten() {
                            let d = distance(positions[i], positions[j]);
                            if j != i && d < reach[i] + reach[j] {
                                near.push((j, d));
                            }
                        }
                    }
                }
            }
            // The nearest hide the most points.
            near.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut last = 0;
            let free = unit
                .iter()
                .filter(|u| {
                    let p = [
                        positions[i][0] + reach[i] * u[0],
                        positions[i][1] + reach[i] * u[1],
                        positions[i][2] + reach[i] * u[2],
                    ];
                    let inside = |&(j, _): &(usize, f64)| {
                        let d = minus(p, positions[j]);
                        dot(d, d) < reach[j] * reach[j]
                    };
                    // The atom that hid the last point often hides this one.
                    if near.get(last).is_some_and(inside) {
                        return false;
                    }
                    match near.iter().position(inside) {
                        Some(at) => {
                            last = at;
                            false
                        }
                        None => true,
                    }
                })
                .count();
            4.0 * std::f64::consts::PI * reach[i] * reach[i] * free as f64 / points as f64
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Superposition
// ---------------------------------------------------------------------------

/// A rotation, then a shift.
#[derive(Debug, Clone, PartialEq)]
pub struct Transform {
    /// Rows of the matrix that a column vector is multiplied by.
    pub rotation: [[f64; 3]; 3],
    pub translation: [f64; 3],
}

impl Transform {
    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let mut out = self.translation;
        for (o, row) in out.iter_mut().zip(&self.rotation) {
            *o += dot(*row, p);
        }
        out
    }
}

fn middle(points: &[[f64; 3]]) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for p in points {
        for k in 0..3 {
            sum[k] += p[k];
        }
    }
    sum.map(|x| x / points.len() as f64)
}

/// The rigid movement that brings `mobile` nearest to `target`, pair by pair,
/// and the root mean square distance left. The rotation is the quaternion
/// that is the eigenvector of the largest eigenvalue of a symmetric 4 x 4
/// matrix (Horn 1987), so it is never a reflection.
pub fn superpose(mobile: &[[f64; 3]], target: &[[f64; 3]]) -> (Transform, f64) {
    let (from, to) = (middle(mobile), middle(target));
    let mut s = [[0.0; 3]; 3];
    for (a, b) in mobile.iter().zip(target) {
        let (a, b) = (minus(*a, from), minus(*b, to));
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += a[i] * b[j];
            }
        }
    }
    let n = [
        [
            s[0][0] + s[1][1] + s[2][2],
            s[1][2] - s[2][1],
            s[2][0] - s[0][2],
            s[0][1] - s[1][0],
        ],
        [
            s[1][2] - s[2][1],
            s[0][0] - s[1][1] - s[2][2],
            s[0][1] + s[1][0],
            s[2][0] + s[0][2],
        ],
        [
            s[2][0] - s[0][2],
            s[0][1] + s[1][0],
            s[1][1] - s[0][0] - s[2][2],
            s[1][2] + s[2][1],
        ],
        [
            s[0][1] - s[1][0],
            s[2][0] + s[0][2],
            s[1][2] + s[2][1],
            s[2][2] - s[0][0] - s[1][1],
        ],
    ];
    let [w, x, y, z] = top_eigenvector(n);
    let rotation = [
        [
            w * w + x * x - y * y - z * z,
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            w * w - x * x + y * y - z * z,
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            w * w - x * x - y * y + z * z,
        ],
    ];
    let turned = Transform {
        rotation,
        translation: [0.0; 3],
    }
    .apply(from);
    let moved = Transform {
        rotation,
        translation: minus(to, turned),
    };
    let sum: f64 = mobile
        .iter()
        .zip(target)
        .map(|(a, b)| {
            let d = minus(moved.apply(*a), *b);
            dot(d, d)
        })
        .sum();
    let rmsd = (sum / mobile.len() as f64).sqrt();
    (moved, rmsd)
}

/// By Jacobi rotations, until nothing is left off the diagonal.
fn top_eigenvector(mut a: [[f64; 4]; 4]) -> [f64; 4] {
    let mut v = [[0.0; 4]; 4];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..64 {
        let off: f64 = (0..4)
            .flat_map(|i| (0..i).map(move |j| (i, j)))
            .map(|(i, j)| a[i][j] * a[i][j])
            .sum();
        let size: f64 = a.iter().flatten().map(|x| x * x).sum();
        if off <= 1e-30 * size {
            break;
        }
        for p in 0..3 {
            for q in p + 1..4 {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..4 {
                    let (x, y) = (a[k][p], a[k][q]);
                    a[k][p] = c * x - s * y;
                    a[k][q] = s * x + c * y;
                }
                for k in 0..4 {
                    let (x, y) = (a[p][k], a[q][k]);
                    a[p][k] = c * x - s * y;
                    a[q][k] = s * x + c * y;
                }
                for row in &mut v {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c * x - s * y;
                    row[q] = s * x + c * y;
                }
            }
        }
    }
    let top = (1..4).fold(0, |best, i| if a[i][i] > a[best][best] { i } else { best });
    let mut out = [v[0][top], v[1][top], v[2][top], v[3][top]];
    let length = out.iter().map(|x| x * x).sum::<f64>().sqrt();
    out = out.map(|x| x / length);
    out
}

#[cfg(test)]
mod model_tests {
    use super::*;

    fn atom(x: &str) -> String {
        format!(
            "ATOM      1  CA  ALA A   1    {x:>8}{:>8}{:>8}\n",
            "1.000", "2.000"
        )
    }

    #[test]
    fn the_end_of_a_model_starts_another() {
        let models = |text: String| -> Vec<_> {
            parse_pdb(&text).unwrap().iter().map(|a| a.model).collect()
        };
        let a = atom("0.500");
        assert_eq!(models(format!("{a}ENDMDL\n{a}{a}ENDMDL\nEND\n")), [1, 2, 2]);
        assert_eq!(models(format!("{a}{a}")), [1, 1]);
        assert_eq!(
            models(format!("MODEL        3\n{a}ENDMDL\n{a}MODEL\n{a}ENDMDL\n")),
            [3, 4, 5]
        );
    }

    #[test]
    fn coordinates_are_finite() {
        for bad in ["nan", "inf", "-inf", "1e999"] {
            let error = parse_pdb(&format!("{}{}", atom("1.000"), atom(bad))).unwrap_err();
            assert!(error.contains("line 2"), "{error}");
        }
    }
}
