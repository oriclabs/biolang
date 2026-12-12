//! Macromolecular structures from PDB and mmCIF files: their atoms, torsion
//! angles, solvent-accessible surface, AlphaFold's confidence and
//! superposition. The work is in `bio_core::structure`.

use crate::text_files::{bool_option, list, options_arg, record, str_arg, str_option, type_error};
use bl_core::bio_core::structure::{
    accessible_surface, distance, most_surface, parse_mmcif, parse_pdb, radius, select, side_chain,
    superpose, torsion, Alternates, Atom, Names, Transform,
};
use bl_core::error::Result;
use bl_core::value::{Arity, RecordMap, Table, Value};
use std::collections::HashMap;

pub fn structure_ops_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_structure", Arity::Range(1, 2)),
        ("pdb_parse", Arity::Range(1, 2)),
        ("mmcif_parse", Arity::Range(1, 2)),
        ("dihedral", Arity::Exact(4)),
        ("torsion_angles", Arity::Exact(1)),
        ("solvent_accessibility", Arity::Range(1, 2)),
        ("plddt", Arity::Exact(1)),
        ("superpose", Arity::Range(2, 3)),
        ("transform_coords", Arity::Exact(2)),
    ]
}

pub fn is_structure_ops_builtin(name: &str) -> bool {
    structure_ops_builtin_list().iter().any(|(n, _)| *n == name)
}

pub fn call_structure_ops_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "read_structure" => read_structure(&args),
        "pdb_parse" => {
            let func = "pdb_parse";
            let text = str_arg(&args, 0, func, "the text of a PDB file")?;
            let choice = Choice::of(&args, func, &["model", "altloc", "details"])?;
            atom_table(
                parse_pdb(text).map_err(|e| type_error(func, e))?,
                &choice,
                func,
            )
        }
        "mmcif_parse" => {
            let func = "mmcif_parse";
            let text = str_arg(&args, 0, func, "the text of an mmCIF file")?;
            let choice = Choice::of(&args, func, &CHOICES)?;
            let atoms = parse_mmcif(text, choice.names).map_err(|e| type_error(func, e))?;
            atom_table(atoms, &choice, func)
        }
        "dihedral" => {
            let mut points = [[0.0; 3]; 4];
            for (point, arg) in points.iter_mut().zip(&args) {
                *point = coordinates(&Value::List(vec![arg.clone()].into()), "dihedral")?[0];
            }
            Ok(Value::Float(torsion(points).unwrap_or(f64::NAN)))
        }
        "torsion_angles" => torsion_angles(&args[0]),
        "solvent_accessibility" => solvent_accessibility(&args),
        "plddt" => plddt(&args[0]),
        "superpose" => superpose_value(&args),
        "transform_coords" => transform_coords(&args),
        _ => unreachable!("claimed by is_structure_ops_builtin"),
    }
}

// ── Reading ──────────────────────────────────────────────────────────

const CHOICES: [&str; 4] = ["model", "altloc", "details", "names"];

/// The options of the readers.
struct Choice {
    model: Option<i64>,
    all_models: bool,
    alternates: Alternates,
    details: bool,
    names: Names,
}

impl Choice {
    fn of(args: &[Value], func: &str, keys: &[&str]) -> Result<Self> {
        let opts = options_arg(args, 1, func, keys)?;
        let (model, all_models) = match opts.get("model") {
            None | Some(Value::Nil) => (None, false),
            Some(Value::Int(n)) => (Some(*n), false),
            Some(Value::Str(s)) if s == "all" => (None, true),
            Some(_) => {
                return Err(type_error(func, "model is a model's number or \"all\""));
            }
        };
        let alternates = match str_option(&opts, "altloc", func)? {
            None | Some("first") => Alternates::First,
            Some("highest") => Alternates::Highest,
            Some("all") => Alternates::All,
            Some(letter) if letter.chars().count() == 1 => Alternates::Letter(letter.into()),
            Some(other) => {
                return Err(type_error(
                    func,
                    format!(
                        "altloc is \"first\", \"highest\", \"all\" or one letter, not \"{other}\""
                    ),
                ));
            }
        };
        let names = match str_option(&opts, "names", func)? {
            None => Names::Author,
            Some(given) => {
                crate::options::one_of(func, "names", given, &["author", "archive"])?;
                if given == "author" {
                    Names::Author
                } else {
                    Names::Archive
                }
            }
        };
        Ok(Self {
            details: bool_option(&opts, "details", func)?
                .unwrap_or(all_models || alternates == Alternates::All),
            model,
            all_models,
            alternates,
            names,
        })
    }
}

fn read_structure(args: &[Value]) -> Result<Value> {
    let func = "read_structure";
    let path = str_arg(args, 0, func, "path")?;
    let choice = Choice::of(args, func, &CHOICES)?;
    let mut text = String::new();
    for line in crate::text_files::TextLines::open(path, func)? {
        let line = line.map_err(|e| type_error(func, format!("{path}: {e}")))?;
        text.push_str(&line);
        text.push('\n');
    }
    // An mmCIF file opens with the name of its data block.
    let mmcif = text
        .lines()
        .map(str::trim_start)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .is_some_and(|line| {
            line.get(..5)
                .is_some_and(|start| start.eq_ignore_ascii_case("data_"))
        });
    let atoms = if mmcif {
        parse_mmcif(&text, choice.names)
    } else {
        parse_pdb(&text)
    }
    .map_err(|e| type_error(func, format!("{path}: {e}")))?;
    if atoms.is_empty() {
        return Err(type_error(
            func,
            format!("{path} has no atoms; it reads PDB and mmCIF files"),
        ));
    }
    atom_table(atoms, &choice, func)
}

const COLUMNS: [&str; 11] = [
    "record", "serial", "atom", "resname", "chain", "resseq", "x", "y", "z", "bfactor", "element",
];

fn atom_table(atoms: Vec<Atom>, choice: &Choice, func: &str) -> Result<Value> {
    if let Some(model) = choice.model {
        if !atoms.iter().any(|a| a.model == model) {
            let mut models: Vec<i64> = atoms.iter().map(|a| a.model).collect();
            models.dedup();
            return Err(type_error(
                func,
                match (models.first(), models.last()) {
                    (Some(a), Some(b)) if a != b => {
                        format!("there is no model {model}; the models are {a} to {b}")
                    }
                    (Some(a), _) => format!("there is no model {model}; the only one is {a}"),
                    _ => format!("there is no model {model}, as there are no atoms"),
                },
            ));
        }
    }
    let atoms = select(atoms, choice.model, choice.all_models, &choice.alternates);
    let mut columns: Vec<String> = COLUMNS.iter().map(|c| c.to_string()).collect();
    if choice.details {
        columns.extend(["icode", "altloc", "occupancy", "model"].map(String::from));
    }
    let whole = |n: Option<i64>| n.map_or(Value::Nil, Value::Int);
    let rows = atoms
        .into_iter()
        .map(|a| {
            let [x, y, z] = a.position.map(Value::Float);
            let mut row = vec![
                Value::Str(a.record),
                whole(a.serial),
                Value::Str(a.name),
                Value::Str(a.residue),
                Value::Str(a.chain),
                whole(a.number),
                x,
                y,
                z,
                Value::Float(a.b_factor),
                Value::Str(a.element),
            ];
            if choice.details {
                row.extend([
                    Value::Str(a.insertion),
                    Value::Str(a.alternate),
                    Value::Float(a.occupancy),
                    Value::Int(a.model),
                ]);
            }
            row
        })
        .collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

// ── Structure tables ─────────────────────────────────────────────────

/// What the analyses take of a row of a structure table.
struct Place {
    name: String,
    residue: String,
    element: String,
    hetero: bool,
    position: [f64; 3],
    b_factor: f64,
    row: usize,
}

/// A run of rows of one residue, with the values of its naming columns.
struct Residue {
    key: Vec<Value>,
    name: String,
    atoms: Vec<Place>,
}

impl Residue {
    fn at(&self, name: &str) -> Option<[f64; 3]> {
        self.atoms
            .iter()
            .find(|a| a.name == name && !is_ion(a))
            .map(|a| a.position)
    }
}

/// Calcium is also called CA.
fn is_ion(atom: &Place) -> bool {
    atom.name == "CA" && atom.element.eq_ignore_ascii_case("CA")
}

/// The columns that tell residues apart, of those a table has.
const KEYS: [&str; 4] = ["model", "chain", "resseq", "icode"];

/// The residues of a structure table, and the names of their key columns.
fn residues(value: &Value, func: &str) -> Result<(Vec<String>, Vec<Residue>)> {
    let Value::Table(table) = value else {
        return Err(type_error(
            func,
            "expected a structure table, as read_structure and pdb_parse give",
        ));
    };
    let at = |name: &str| table.columns.iter().position(|c| c == name);
    let need = |name: &str| {
        at(name).ok_or_else(|| {
            type_error(
                func,
                format!("the table has no column {name}; read_structure and pdb_parse give it"),
            )
        })
    };
    let (atom, resseq) = (need("atom")?, need("resseq")?);
    let axes = [need("x")?, need("y")?, need("z")?];
    let (resname, element, hetero, b_factor) =
        (at("resname"), at("element"), at("record"), at("bfactor"));
    let keys: Vec<(String, usize)> = KEYS
        .iter()
        .filter_map(|k| Some((k.to_string(), at(k)?)))
        .collect();
    debug_assert!(keys.iter().any(|(_, i)| *i == resseq));
    // Without insertion codes, residues 100A and 100B look like one: a second
    // atom of the same name starts the next, unless it may be an alternate.
    let repeats = at("altloc").is_none() && at("icode").is_none();
    let text = |row: &[Value], at: Option<usize>| match at.and_then(|i| row.get(i)) {
        Some(Value::Str(s)) => s.trim().to_string(),
        _ => String::new(),
    };
    let mut out: Vec<Residue> = Vec::new();
    for (i, row) in table.rows.iter().enumerate() {
        let mut position = [0.0; 3];
        for (p, &axis) in position.iter_mut().zip(&axes) {
            *p = row
                .get(axis)
                .and_then(Value::as_float)
                .filter(|x| x.is_finite())
                .ok_or_else(|| {
                    type_error(
                        func,
                        "an atom has a missing coordinate; remove those rows first",
                    )
                })?;
        }
        let place = Place {
            name: text(row, Some(atom)),
            residue: text(row, resname),
            element: text(row, element),
            hetero: text(row, hetero) == "HETATM",
            position,
            b_factor: b_factor
                .and_then(|b| row.get(b))
                .and_then(Value::as_float)
                .unwrap_or(f64::NAN),
            row: i,
        };
        let key: Vec<Value> = keys
            .iter()
            .map(|&(_, k)| row.get(k).cloned().unwrap_or(Value::Nil))
            .collect();
        match out.last_mut() {
            Some(last)
                if last.key == key
                    && last.name == place.residue
                    && !(repeats && last.atoms.iter().any(|a| a.name == place.name)) =>
            {
                last.atoms.push(place)
            }
            _ => out.push(Residue {
                key,
                name: place.residue.clone(),
                atoms: vec![place],
            }),
        }
    }
    Ok((keys.into_iter().map(|(name, _)| name).collect(), out))
}

/// A table with one row per residue: its key columns, `resname` and `more`.
fn residue_table(keys: Vec<String>, more: &[&str], rows: Vec<Vec<Value>>) -> Value {
    let mut columns = keys;
    columns.push("resname".into());
    columns.extend(more.iter().map(|c| c.to_string()));
    Value::Table(Table::new(columns, rows))
}

fn residue_row(residue: &Residue, more: impl IntoIterator<Item = Value>) -> Vec<Value> {
    let mut row = residue.key.clone();
    row.push(Value::Str(residue.name.clone()));
    row.extend(more);
    row
}

// ── Torsion angles ───────────────────────────────────────────────────

fn torsion_angles(value: &Value) -> Result<Value> {
    let (keys, all) = residues(value, "torsion_angles")?;
    // What has no backbone, such as water, has no angles.
    let chain: Vec<&Residue> = all
        .iter()
        .filter(|r| ["N", "CA", "C"].iter().all(|name| r.at(name).is_some()))
        .collect();
    let angle = |points: [Option<[f64; 3]>; 4]| {
        let [Some(a), Some(b), Some(c), Some(d)] = points else {
            return Value::Float(f64::NAN);
        };
        Value::Float(torsion([a, b, c, d]).unwrap_or(f64::NAN))
    };
    // There is no angle over a gap in the model.
    let joined = |a: &Residue, b: &Residue| match (a.at("C"), b.at("N")) {
        (Some(c), Some(n)) => distance(c, n) <= crate::structure::PEPTIDE_BOND,
        _ => false,
    };
    let rows = chain
        .iter()
        .enumerate()
        .map(|(i, residue)| {
            let at = |name: &str| residue.at(name);
            let before = i
                .checked_sub(1)
                .map(|j| chain[j])
                .filter(|b| joined(b, residue));
            let after = chain.get(i + 1).filter(|a| joined(residue, a));
            let mut angles = vec![
                angle([before.and_then(|b| b.at("C")), at("N"), at("CA"), at("C")]),
                angle([at("N"), at("CA"), at("C"), after.and_then(|a| a.at("N"))]),
                angle([
                    at("CA"),
                    at("C"),
                    after.and_then(|a| a.at("N")),
                    after.and_then(|a| a.at("CA")),
                ]),
            ];
            let side = side_chain(&residue.name);
            angles.extend((0..5).map(|k| match side.get(k) {
                Some(names) => angle(names.map(|name| at(name))),
                None => Value::Float(f64::NAN),
            }));
            residue_row(residue, angles)
        })
        .collect();
    Ok(residue_table(
        keys,
        &[
            "phi", "psi", "omega", "chi1", "chi2", "chi3", "chi4", "chi5",
        ],
        rows,
    ))
}

// ── Surface ──────────────────────────────────────────────────────────

const WATERS: [&str; 5] = ["HOH", "WAT", "DOD", "H2O", "TIP"];

/// The element of an atom whose table has none: its name without digits,
/// where a hydrogen's may start with one.
fn element_of(atom: &Place) -> String {
    if !atom.element.is_empty() {
        return atom.element.to_ascii_uppercase();
    }
    atom.name
        .chars()
        .find(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_default()
}

fn solvent_accessibility(args: &[Value]) -> Result<Value> {
    let func = "solvent_accessibility";
    let opts = options_arg(
        args,
        1,
        func,
        &["level", "probe", "points", "hetero", "hydrogens", "radii"],
    )?;
    let level = str_option(&opts, "level", func)?.unwrap_or("residue");
    crate::options::one_of(func, "level", level, &["residue", "atom"])?;
    let number = |key: &str, usual: f64| match opts.get(key) {
        None | Some(Value::Nil) => Ok(usual),
        Some(v) => v
            .as_float()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .ok_or_else(|| type_error(func, format!("{key} is a number from 0"))),
    };
    let probe = number("probe", 1.4)?;
    let points = number("points", 960.0)?;
    if !(1.0..=100_000.0).contains(&points) || points.fract() != 0.0 {
        return Err(type_error(
            func,
            "points is a whole number from 1 to 100000",
        ));
    }
    let hetero = bool_option(&opts, "hetero", func)?.unwrap_or(false);
    let hydrogens = bool_option(&opts, "hydrogens", func)?.unwrap_or(false);
    let mut own: HashMap<String, f64> = HashMap::new();
    match opts.get("radii") {
        None | Some(Value::Nil) => {}
        Some(Value::Record(map)) => {
            for (element, r) in map.iter() {
                let r = r
                    .as_float()
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .ok_or_else(|| {
                        type_error(
                            func,
                            format!("the radius of {element} is not a number above 0"),
                        )
                    })?;
                own.insert(element.to_ascii_uppercase(), r);
            }
        }
        Some(_) => {
            return Err(type_error(
                func,
                "radii is a Record such as {C: 1.7, ZN: 1.4}",
            ))
        }
    }
    let (keys, all) = residues(&args[0], func)?;
    // Selenomethionine is part of the chain although its record is HETATM.
    let kept = |r: &Residue, a: &Place| {
        let element = element_of(a);
        !WATERS.contains(&r.name.as_str())
            && (hydrogens || !matches!(element.as_str(), "H" | "D"))
            && (hetero || !a.hetero || r.name == "MSE")
    };
    let mut positions = Vec::new();
    let mut radii = Vec::new();
    let mut owner = Vec::new();
    // The models of one molecule do not shield each other.
    let model = keys.iter().position(|k| k == "model");
    let mut starts = Vec::new();
    let mut last = None;
    for (i, residue) in all.iter().enumerate() {
        for (j, atom) in residue.atoms.iter().enumerate() {
            if !kept(residue, atom) {
                continue;
            }
            if residue.atoms[..j].iter().any(|a| a.name == atom.name) {
                return Err(type_error(
                    func,
                    format!(
                        "atom {} of {} is there twice; choose one alternate location, such as altloc \"highest\", when reading",
                        atom.name, residue.name
                    ),
                ));
            }
            let here = model.map(|m| residue.key[m].clone());
            if last.as_ref() != Some(&here) {
                starts.push(positions.len());
                last = Some(here);
            }
            let element = element_of(atom);
            let r = own.get(&element).copied().or_else(|| radius(&element));
            radii.push(r.ok_or_else(|| {
                type_error(
                    func,
                    format!(
                        "there is no radius for element \"{element}\" (atom {} of {}); give it as {{radii: {{{element}: ...}}}}",
                        atom.name, residue.name
                    ),
                )
            })?);
            positions.push(atom.position);
            owner.push((i, j));
        }
    }
    if positions.is_empty() {
        return Err(type_error(
            func,
            "there are no atoms left; waters, hydrogens and other HETATM records are left out (see hetero and hydrogens)",
        ));
    }
    starts.push(positions.len());
    let mut areas = Vec::with_capacity(positions.len());
    for span in starts.windows(2) {
        let span = span[0]..span[1];
        areas.extend(accessible_surface(
            &positions[span.clone()],
            &radii[span],
            probe,
            points as usize,
        ));
    }
    if level == "atom" {
        let Value::Table(table) = &args[0] else {
            unreachable!("checked by residues")
        };
        let mut columns = table.columns.clone();
        columns.retain(|c| c != "sasa");
        let old = table.columns.iter().position(|c| c == "sasa");
        columns.push("sasa".into());
        let rows = owner
            .iter()
            .zip(&areas)
            .map(|(&(i, j), &area)| {
                let mut row = table.rows[all[i].atoms[j].row].clone();
                if let Some(old) = old {
                    row.remove(old);
                }
                row.push(Value::Float(area));
                row
            })
            .collect();
        return Ok(Value::Table(Table::new(columns, rows)));
    }
    let mut sums: Vec<Option<f64>> = vec![None; all.len()];
    for (&(i, _), area) in owner.iter().zip(&areas) {
        *sums[i].get_or_insert(0.0) += area;
    }
    let rows = all
        .iter()
        .zip(sums)
        .filter_map(|(residue, sum)| {
            let sum = sum?;
            let share = most_surface(&residue.name).map_or(Value::Nil, |m| Value::Float(sum / m));
            Some(residue_row(residue, [Value::Float(sum), share]))
        })
        .collect();
    Ok(residue_table(keys, &["sasa", "relative"], rows))
}

// ── Confidence ───────────────────────────────────────────────────────

fn plddt(value: &Value) -> Result<Value> {
    let func = "plddt";
    let (keys, all) = residues(value, func)?;
    let mut rows = Vec::new();
    let mut highest = f64::NEG_INFINITY;
    for residue in &all {
        // AlphaFold 2 gives every atom its residue's value; AlphaFold 3 one
        // each, of which the alpha carbon's stands for the residue.
        let Some(atom) = residue
            .atoms
            .iter()
            .find(|a| matches!(a.name.as_str(), "CA" | "C1'") && !is_ion(a))
        else {
            continue;
        };
        let score = atom.b_factor;
        if !(0.0..=100.0).contains(&score) {
            return Err(type_error(
                func,
                format!(
                    "the bfactor column has {score}, and a pLDDT is from 0 to 100; is this a predicted structure?"
                ),
            ));
        }
        highest = highest.max(score);
        let band = match score {
            s if s >= 90.0 => "very high",
            s if s >= 70.0 => "confident",
            s if s >= 50.0 => "low",
            _ => "very low",
        };
        rows.push(residue_row(
            residue,
            [Value::Float(score), Value::Str(band.into())],
        ));
    }
    if !rows.is_empty() && highest <= 1.0 {
        return Err(type_error(
            func,
            "the bfactor column goes from 0 to 1; a pLDDT is from 0 to 100, so multiply it by 100 first",
        ));
    }
    Ok(residue_table(keys, &["plddt", "band"], rows))
}

// ── Superposition ────────────────────────────────────────────────────

/// Points as a list of [x, y, z], or a table with x, y and z columns or with
/// them in its first three columns.
fn coordinates(value: &Value, func: &str) -> Result<Vec<[f64; 3]>> {
    crate::structure::require_coord_list(value, func)
}

fn superpose_value(args: &[Value]) -> Result<Value> {
    let func = "superpose";
    let opts = options_arg(args, 2, func, &["pair"])?;
    let pair = str_option(&opts, "pair", func)?.unwrap_or("order");
    crate::options::one_of(func, "pair", pair, &["order", "residue"])?;
    let (mobile, target, left_out) = if pair == "residue" {
        paired(&args[0], &args[1], func)?
    } else {
        let (a, b) = (coordinates(&args[0], func)?, coordinates(&args[1], func)?);
        if a.len() != b.len() {
            return Err(type_error(
                func,
                format!(
                    "{} points and {} do not pair up in order; for two structure tables, {{pair: \"residue\"}} pairs the atoms both have",
                    a.len(),
                    b.len()
                ),
            ));
        }
        (a, b, [0, 0])
    };
    if mobile.len() < 3 {
        return Err(type_error(
            func,
            format!(
                "a superposition needs at least 3 pairs of points, and there are {}",
                mobile.len()
            ),
        ));
    }
    for (points, which) in [(&mobile, "first"), (&target, "second")] {
        if let Some(i) = points.iter().position(|p| p.iter().any(|v| !v.is_finite())) {
            return Err(type_error(
                func,
                format!(
                    "point {} of the {which} set is {:?}; coordinates must be finite numbers",
                    i + 1,
                    points[i]
                ),
            ));
        }
    }
    let (moved, rmsd) = superpose(&mobile, &target);
    let numbers = |row: &[f64; 3]| list(row.iter().map(|&x| Value::Float(x)));
    Ok(record(vec![
        ("rmsd", Value::Float(rmsd)),
        ("pairs", Value::Int(mobile.len() as i64)),
        (
            "left_out",
            list(left_out.map(|n: usize| Value::Int(n as i64))),
        ),
        ("rotation", list(moved.rotation.iter().map(numbers))),
        ("translation", numbers(&moved.translation)),
    ]))
}

type Pairs = (Vec<[f64; 3]>, Vec<[f64; 3]>, [usize; 2]);

/// The atoms two structure tables have in common, by chain, residue number,
/// insertion code and atom name, and how many each has that the other lacks.
fn paired(a: &Value, b: &Value, func: &str) -> Result<Pairs> {
    let atoms = |value: &Value| -> Result<Vec<(Vec<String>, String, [f64; 3])>> {
        let (keys, all) = residues(value, func)?;
        Ok(all
            .iter()
            .flat_map(|r| {
                let place: Vec<String> = ["chain", "resseq", "icode"]
                    .iter()
                    .map(|k| {
                        keys.iter()
                            .position(|key| key == k)
                            .map_or(String::new(), |i| r.key[i].to_string())
                    })
                    .collect();
                r.atoms
                    .iter()
                    .map(move |atom| {
                        let mut key = place.clone();
                        key.push(atom.name.clone());
                        key.push(is_ion(atom).to_string());
                        (key, atom.residue.clone(), atom.position)
                    })
                    .collect::<Vec<_>>()
            })
            .collect())
    };
    let (a, b) = (atoms(a)?, atoms(b)?);
    let mut there: HashMap<&[String], (&str, [f64; 3])> = HashMap::new();
    for (key, residue, position) in &b {
        if there.insert(key, (residue, *position)).is_some() {
            return Err(twice(func, "second", key));
        }
    }
    let mut seen: std::collections::HashSet<&[String]> = std::collections::HashSet::new();
    let (mut mobile, mut target) = (Vec::new(), Vec::new());
    for (key, _, position) in &a {
        if !seen.insert(key) {
            return Err(twice(func, "first", key));
        }
        if let Some((_, other)) = there.get(key.as_slice()) {
            mobile.push(*position);
            target.push(*other);
        }
    }
    let left_out = [a.len() - mobile.len(), b.len() - mobile.len()];
    Ok((mobile, target, left_out))
}

fn twice(func: &str, which: &str, key: &[String]) -> bl_core::error::BioLangError {
    type_error(
        func,
        format!(
            "the {which} table has atom {} of residue {}{} in chain {} twice; choose one model and one alternate location",
            key[3], key[1], key[2], key[0]
        ),
    )
}

/// The rotation and translation of a Record from superpose.
fn transform_of(value: &Value, func: &str) -> Result<Transform> {
    let wrong = || {
        type_error(
            func,
            "the transform is a Record with a rotation (three lists of three numbers) and a translation (three numbers), as superpose gives",
        )
    };
    let Value::Record(map) = value else {
        return Err(wrong());
    };
    let map: &RecordMap = map;
    let row = |value: &Value| -> Option<[f64; 3]> {
        let Value::List(items) = value else {
            return None;
        };
        let numbers: Vec<f64> = items.iter().filter_map(Value::as_float).collect();
        numbers.try_into().ok()
    };
    let rotation: Option<Vec<[f64; 3]>> = match map.get("rotation") {
        Some(Value::List(rows)) => rows.iter().map(row).collect(),
        _ => None,
    };
    let rotation: Option<[[f64; 3]; 3]> = rotation.and_then(|rows| rows.try_into().ok());
    Ok(Transform {
        rotation: rotation.ok_or_else(wrong)?,
        translation: map.get("translation").and_then(row).ok_or_else(wrong)?,
    })
}

fn transform_coords(args: &[Value]) -> Result<Value> {
    let func = "transform_coords";
    let by = transform_of(&args[1], func)?;
    let moved = coordinates(&args[0], func)?
        .into_iter()
        .map(|p| by.apply(p).map(Value::Float));
    Ok(match &args[0] {
        Value::Table(table) => {
            let named = ["x", "y", "z"].map(|axis| table.columns.iter().position(|c| c == axis));
            let axes = match named {
                [Some(x), Some(y), Some(z)] => [x, y, z],
                _ => [0, 1, 2],
            };
            let mut out = table.clone();
            for (row, point) in out.rows_mut().iter_mut().zip(moved) {
                for (axis, value) in axes.into_iter().zip(point) {
                    row[axis] = value;
                }
            }
            Value::Table(out)
        }
        _ => list(moved.map(|point| list(point))),
    })
}
