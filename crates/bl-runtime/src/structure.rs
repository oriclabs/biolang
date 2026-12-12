//! Protein structure analysis builtins.
//!
//! Functions: rmsd, contact_map, secondary_structure, backbone_angles.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

// ── Registry ─────────────────────────────────────────────────────────

pub fn structure_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("rmsd", Arity::Exact(2)),
        ("contact_map", Arity::Range(1, 2)),
        ("secondary_structure", Arity::Exact(1)),
        ("backbone_angles", Arity::Exact(1)),
    ]
}

pub fn is_structure_builtin(name: &str) -> bool {
    matches!(
        name,
        "rmsd" | "contact_map" | "secondary_structure" | "backbone_angles"
    )
}

pub fn call_structure_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "rmsd" => builtin_rmsd(args),
        "contact_map" => builtin_contact_map(args),
        "secondary_structure" => builtin_secondary_structure(args),
        "backbone_angles" => builtin_backbone_angles(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown structure builtin: {name}"),
            None,
        )),
    }
}

// ── Helpers ───────────────────────────────────────────────────────────

fn val_to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(n) => Some(*n as f64),
        _ => None,
    }
}

pub(crate) fn require_coord_list(val: &Value, func: &str) -> Result<Vec<[f64; 3]>> {
    match val {
        // A structure table (from pdb_parse) carries x, y and z by name
        // among other columns; a bare coordinate table has them first.
        Value::Table(t)
            if ["x", "y", "z"]
                .iter()
                .all(|axis| t.columns.iter().any(|c| c == axis)) =>
        {
            let index = |axis: &str| t.columns.iter().position(|c| c == axis).unwrap();
            let (xi, yi, zi) = (index("x"), index("y"), index("z"));
            t.rows
                .iter()
                .map(|row| {
                    Ok([
                        row_f64(row, xi, func)?,
                        row_f64(row, yi, func)?,
                        row_f64(row, zi, func)?,
                    ])
                })
                .collect()
        }
        Value::Table(t) => t
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                if row.len() < 3 {
                    return Err(BioLangError::type_error(
                        format!("{func}() row {i} has fewer than 3 columns"),
                        None,
                    ));
                }
                let x = val_to_f64(&row[0]).ok_or_else(|| {
                    BioLangError::type_error(format!("{func}() non-numeric x at row {i}"), None)
                })?;
                let y = val_to_f64(&row[1]).ok_or_else(|| {
                    BioLangError::type_error(format!("{func}() non-numeric y at row {i}"), None)
                })?;
                let z = val_to_f64(&row[2]).ok_or_else(|| {
                    BioLangError::type_error(format!("{func}() non-numeric z at row {i}"), None)
                })?;
                Ok([x, y, z])
            })
            .collect(),
        Value::List(rows) => rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let coords = match row {
                    Value::List(c) => c,
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() row {i} must be a list"),
                            None,
                        ))
                    }
                };
                if coords.len() < 3 {
                    return Err(BioLangError::type_error(
                        format!("{func}() row {i} needs at least 3 elements"),
                        None,
                    ));
                }
                let x = val_to_f64(&coords[0]).ok_or_else(|| {
                    BioLangError::type_error(format!("{func}() non-numeric x at row {i}"), None)
                })?;
                let y = val_to_f64(&coords[1]).ok_or_else(|| {
                    BioLangError::type_error(format!("{func}() non-numeric y at row {i}"), None)
                })?;
                let z = val_to_f64(&coords[2]).ok_or_else(|| {
                    BioLangError::type_error(format!("{func}() non-numeric z at row {i}"), None)
                })?;
                Ok([x, y, z])
            })
            .collect(),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires List<[x,y,z]> or Table"),
            None,
        )),
    }
}

/// A coordinate from a structure table. A missing one is an error; read as
/// 0.0 it would put the atom at the origin and change every distance.
fn row_f64(row: &[Value], col: usize, func: &str) -> Result<f64> {
    match row.get(col).and_then(val_to_f64) {
        Some(number) if !number.is_nan() => Ok(number),
        _ => Err(BioLangError::type_error(
            format!("{func}(): an atom has a missing coordinate; remove those rows first"),
            None,
        )),
    }
}

// ── rmsd(coords_a, coords_b) → Float ─────────────────────────────────
// Kabsch algorithm with 3×3 SVD via one-sided Jacobi iteration.

fn builtin_rmsd(args: Vec<Value>) -> Result<Value> {
    let a = require_coord_list(&args[0], "rmsd")?;
    let b = require_coord_list(&args[1], "rmsd")?;
    if a.len() != b.len() || a.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "rmsd() coordinate sets must be non-empty and equal length".to_string(),
            None,
        ));
    }
    let n = a.len() as f64;
    let ca = centroid(&a);
    let cb = centroid(&b);
    let ac: Vec<[f64; 3]> = a.iter().map(|p| sub3(*p, ca)).collect();
    let bc: Vec<[f64; 3]> = b.iter().map(|p| sub3(*p, cb)).collect();
    let h = cov3(&ac, &bc);
    let (u, _s, vt) = svd3(h);
    let d = det3(mat3_mul(transpose3(vt), transpose3(u)));
    let sign = if d < 0.0 { -1.0_f64 } else { 1.0_f64 };
    let mut vt2 = vt;
    for k in 0..3 {
        vt2[2][k] *= sign;
    }
    let r = mat3_mul(transpose3(vt2), transpose3(u));
    let rmsd_sq = ac
        .iter()
        .zip(bc.iter())
        .map(|(pa, pb)| {
            let rot = apply_rot(&r, *pa);
            let d0 = rot[0] - pb[0];
            let d1 = rot[1] - pb[1];
            let d2 = rot[2] - pb[2];
            d0 * d0 + d1 * d1 + d2 * d2
        })
        .sum::<f64>()
        / n;
    Ok(Value::Float(rmsd_sq.sqrt()))
}

fn centroid(pts: &[[f64; 3]]) -> [f64; 3] {
    let n = pts.len() as f64;
    let mut s = [0.0f64; 3];
    for p in pts {
        s[0] += p[0];
        s[1] += p[1];
        s[2] += p[2];
    }
    [s[0] / n, s[1] / n, s[2] / n]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cov3(a: &[[f64; 3]], b: &[[f64; 3]]) -> [[f64; 3]; 3] {
    let mut h = [[0.0f64; 3]; 3];
    for (pa, pb) in a.iter().zip(b.iter()) {
        for i in 0..3 {
            for j in 0..3 {
                h[i][j] += pa[i] * pb[j];
            }
        }
    }
    h
}

fn transpose3(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut t = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            t[i][j] = m[j][i];
        }
    }
    t
}

fn mat3_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut c = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            for k in 0..3 {
                c[i][j] += a[i][k] * b[k][j];
            }
        }
    }
    c
}

fn det3(m: [[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn apply_rot(r: &[[f64; 3]; 3], p: [f64; 3]) -> [f64; 3] {
    [
        r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2],
        r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2],
        r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2],
    ]
}

/// Two-sided Jacobi SVD for a 3×3 matrix. Returns (U, S, V^T).
/// When a singular value is zero the corresponding U column is set to
/// the cross product of the other two so that U remains orthogonal.
fn svd3(a: [[f64; 3]; 3]) -> ([[f64; 3]; 3], [f64; 3], [[f64; 3]; 3]) {
    let ata = mat3_mul(transpose3(a), a);
    let (v, s_sq) = jacobi_eigen3(ata);
    // Sort descending by singular value for stability
    let mut order = [0usize, 1, 2];
    order.sort_by(|&i, &j| {
        s_sq[j]
            .partial_cmp(&s_sq[i])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let s_sq_sorted = [s_sq[order[0]], s_sq[order[1]], s_sq[order[2]]];
    let v_sorted = [
        [v[0][order[0]], v[0][order[1]], v[0][order[2]]],
        [v[1][order[0]], v[1][order[1]], v[1][order[2]]],
        [v[2][order[0]], v[2][order[1]], v[2][order[2]]],
    ];
    let s = [
        s_sq_sorted[0].max(0.0).sqrt(),
        s_sq_sorted[1].max(0.0).sqrt(),
        s_sq_sorted[2].max(0.0).sqrt(),
    ];
    let av = mat3_mul(a, v_sorted);
    let mut u = [[0.0f64; 3]; 3];
    let mut nonzero = [false; 3];
    for j in 0..3 {
        if s[j] > 1e-12 {
            for i in 0..3 {
                u[i][j] = av[i][j] / s[j];
            }
            nonzero[j] = true;
        }
    }
    // Fill any zero-singular-value columns to keep U orthogonal
    for j in 0..3 {
        if !nonzero[j] {
            let j1 = (j + 1) % 3;
            let j2 = (j + 2) % 3;
            let col1 = [u[0][j1], u[1][j1], u[2][j1]];
            let col2 = [u[0][j2], u[1][j2], u[2][j2]];
            let cross = cross3(col1, col2);
            let len = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
            if len > 1e-12 {
                u[0][j] = cross[0] / len;
                u[1][j] = cross[1] / len;
                u[2][j] = cross[2] / len;
            }
        }
    }
    let vt = transpose3(v_sorted);
    (u, s, vt)
}

/// Jacobi eigendecomposition of a symmetric 3×3 matrix.
/// Returns (V, eigenvalues) where A = V * diag(eigenvalues) * V^T.
fn jacobi_eigen3(mut a: [[f64; 3]; 3]) -> ([[f64; 3]; 3], [f64; 3]) {
    let mut v = [[0.0f64; 3]; 3];
    v[0][0] = 1.0;
    v[1][1] = 1.0;
    v[2][2] = 1.0;
    for _ in 0..50 {
        let mut max_val = 0.0f64;
        let mut p = 0usize;
        let mut q = 1usize;
        for i in 0..3 {
            for j in (i + 1)..3 {
                if a[i][j].abs() > max_val {
                    max_val = a[i][j].abs();
                    p = i;
                    q = j;
                }
            }
        }
        if max_val < 1e-12 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = if theta.abs() < 1e12 {
            theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt())
        } else {
            0.5 / theta
        };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;
        let app = a[p][p];
        let aqq = a[q][q];
        let apq = a[p][q];
        a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
        a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;
        for r in 0..3 {
            if r != p && r != q {
                let arp = a[r][p];
                let arq = a[r][q];
                a[r][p] = c * arp - s * arq;
                a[p][r] = a[r][p];
                a[r][q] = s * arp + c * arq;
                a[q][r] = a[r][q];
            }
        }
        for r in 0..3 {
            let vrp = v[r][p];
            let vrq = v[r][q];
            v[r][p] = c * vrp - s * vrq;
            v[r][q] = s * vrp + c * vrq;
        }
    }
    let eigenvalues = [a[0][0], a[1][1], a[2][2]];
    (v, eigenvalues)
}

// ── contact_map(coords, cutoff=8.0) → Table ───────────────────────────

fn builtin_contact_map(args: Vec<Value>) -> Result<Value> {
    let coords = require_coord_list(&args[0], "contact_map")?;
    let cutoff = if args.len() > 1 {
        val_to_f64(&args[1]).unwrap_or(8.0)
    } else {
        8.0
    };
    let cutoff_sq = cutoff * cutoff;
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for i in 0..coords.len() {
        for j in (i + 1)..coords.len() {
            let dx = coords[i][0] - coords[j][0];
            let dy = coords[i][1] - coords[j][1];
            let dz = coords[i][2] - coords[j][2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if dist_sq <= cutoff_sq {
                rows.push(vec![
                    Value::Int(i as i64),
                    Value::Int(j as i64),
                    Value::Float(dist_sq.sqrt()),
                ]);
            }
        }
    }
    Ok(Value::Table(Table::new(
        vec!["i".to_string(), "j".to_string(), "distance".to_string()],
        rows,
    )))
}

// ── secondary_structure(coords_or_pdb_table) → Table ─────────────────
// DSSP-lite: assigns H/E/C per residue using Cα distance heuristics.

fn builtin_secondary_structure(args: Vec<Value>) -> Result<Value> {
    let ca_coords = extract_ca_coords(&args[0], "secondary_structure")?;
    let n = ca_coords.len();
    let mut assignments: Vec<&str> = vec!["C"; n];
    // An approximation from alpha-carbon positions alone (not DSSP, which
    // needs the full backbone). A stretch of five residues is helix or
    // strand when its i to i+2, i+3 and i+4 distances all fit that shape:
    // an ideal helix has 5.4, 5.0 and 6.2 A, an ideal strand 6.6, 10.0 and
    // 13.2 A. Everything else is coil.
    let fits = |i: usize, ranges: [(f64, f64); 3]| {
        (2..=4).all(|step| {
            let d = dist3(ca_coords[i], ca_coords[i + step]);
            let (low, high) = ranges[step - 2];
            d >= low && d <= high
        })
    };
    for i in 0..n.saturating_sub(4) {
        let shape = if fits(i, [(4.9, 5.9), (4.4, 5.8), (5.4, 7.0)]) {
            "H"
        } else if fits(i, [(6.0, 7.3), (8.8, 10.9), (11.3, 13.7)]) {
            "E"
        } else {
            continue;
        };
        for slot in assignments.iter_mut().skip(i).take(5) {
            if *slot == "C" {
                *slot = shape;
            }
        }
    }
    let rows: Vec<Vec<Value>> = (0..n)
        .map(|i| vec![Value::Int(i as i64), Value::Str(assignments[i].to_string())])
        .collect();
    Ok(Value::Table(Table::new(
        vec!["residue".to_string(), "ss".to_string()],
        rows,
    )))
}

fn extract_ca_coords(val: &Value, func: &str) -> Result<Vec<[f64; 3]>> {
    if let Value::Table(t) = val {
        let x_col = t.columns.iter().position(|c| c == "x");
        let y_col = t.columns.iter().position(|c| c == "y");
        let z_col = t.columns.iter().position(|c| c == "z");
        let atom_col = t.columns.iter().position(|c| c == "atom");
        let element_col = t.columns.iter().position(|c| c == "element");
        // Calcium is also called CA.
        let is_ion = |row: &[Value]| matches!(element_col.and_then(|e| row.get(e)), Some(Value::Str(s)) if s.eq_ignore_ascii_case("CA"));
        if let (Some(xi), Some(yi), Some(zi)) = (x_col, y_col, z_col) {
            return t
                .rows
                .iter()
                .filter(|row| {
                    if let Some(ai) = atom_col {
                        matches!(row.get(ai), Some(Value::Str(s)) if s == "CA") && !is_ion(row)
                    } else {
                        true
                    }
                })
                .map(|row| {
                    Ok([
                        row_f64(row, xi, func)?,
                        row_f64(row, yi, func)?,
                        row_f64(row, zi, func)?,
                    ])
                })
                .collect();
        }
    }
    require_coord_list(val, func)
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

// ── backbone_angles(pdb_table) → Table ───────────────────────────────
// Phi/psi dihedral angles per residue from N, CA, C backbone atoms.

/// The most that C and N of neighbouring residues are apart when they are
/// joined, in Angstrom. The bond is 1.33 long.
pub(crate) const PEPTIDE_BOND: f64 = 1.8;

fn builtin_backbone_angles(args: Vec<Value>) -> Result<Value> {
    let t = match &args[0] {
        Value::Table(t) => t.clone(),
        _ => {
            return Err(BioLangError::type_error(
                "backbone_angles() requires a Table from pdb_parse()",
                None,
            ))
        }
    };
    let atom_col = t.columns.iter().position(|c| c == "atom").unwrap_or(2);
    let resseq_col = t.columns.iter().position(|c| c == "resseq").unwrap_or(5);
    let xi = t.columns.iter().position(|c| c == "x").unwrap_or(6);
    let yi = t.columns.iter().position(|c| c == "y").unwrap_or(7);
    let zi = t.columns.iter().position(|c| c == "z").unwrap_or(8);
    let chain_col = t.columns.iter().position(|c| c == "chain");
    // Residues in the order the file gives them, kept apart by chain. (Sorted
    // as text, residue 10 came before residue 9, and two chains that both
    // have a residue 1 were merged.)
    let mut res_list: Vec<((String, Value), HashMap<String, [f64; 3]>)> = Vec::new();
    for row in t.rows.iter() {
        let atom = match row.get(atom_col) {
            Some(Value::Str(s)) => s.clone(),
            _ => continue,
        };
        if !matches!(atom.as_str(), "N" | "CA" | "C") {
            continue;
        }
        let res = match row.get(resseq_col) {
            Some(value @ (Value::Str(_) | Value::Int(_))) => value.clone(),
            _ => continue,
        };
        let chain = match chain_col.and_then(|c| row.get(c)) {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let xyz = [
            row_f64(row, xi, "backbone_angles")?,
            row_f64(row, yi, "backbone_angles")?,
            row_f64(row, zi, "backbone_angles")?,
        ];
        let key = (chain, res);
        match res_list.iter_mut().find(|(k, _)| *k == key) {
            Some((_, atoms)) => {
                atoms.insert(atom, xyz);
            }
            None => res_list.push((key, HashMap::from([(atom, xyz)]))),
        }
    }
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for i in 0..res_list.len() {
        let ((ref chain, ref res_id), ref atoms) = res_list[i];
        let (Some(&n_atom), Some(&ca), Some(&c_atom)) =
            (atoms.get("N"), atoms.get("CA"), atoms.get("C"))
        else {
            continue;
        };
        // An angle needs the neighbouring residue of the same chain, joined
        // to this one: over a gap in the model it would mean nothing.
        let neighbour = |j: Option<usize>, name: &str, own: [f64; 3]| {
            j.and_then(|j| res_list.get(j))
                .filter(|((other_chain, _), _)| other_chain == chain)
                .and_then(|(_, atoms)| atoms.get(name).copied())
                .filter(|&other| dist3(other, own) <= PEPTIDE_BOND)
        };
        let angle = |p| bl_core::bio_core::structure::torsion(p).unwrap_or(f64::NAN);
        let phi = neighbour(i.checked_sub(1), "C", n_atom)
            .map(|c_prev| angle([c_prev, n_atom, ca, c_atom]))
            .unwrap_or(f64::NAN);
        let psi = neighbour(Some(i + 1), "N", c_atom)
            .map(|n_next| angle([n_atom, ca, c_atom, n_next]))
            .unwrap_or(f64::NAN);
        rows.push(vec![
            Value::Str(chain.clone()),
            res_id.clone(),
            Value::Float(phi),
            Value::Float(psi),
        ]);
    }
    Ok(Value::Table(Table::new(
        vec![
            "chain".to_string(),
            "resseq".to_string(),
            "phi".to_string(),
            "psi".to_string(),
        ],
        rows,
    )))
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
