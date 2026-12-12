//! Structures against Biopython 1.87; see fixtures/structure/make.py.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/structure");

fn run(source: &str) -> Result<Value, String> {
    let source = source.replace("FOLDER", &FOLDER.replace('\\', "/"));
    let tokens = Lexer::new(&source).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens)
        .parse()
        .map_err(|e| e.to_string())?
        .program;
    Interpreter::new().run(&program).map_err(|e| e.to_string())
}

fn table(source: &str) -> bl_core::value::Table {
    match run(source) {
        Ok(Value::Table(table)) => table,
        other => panic!("{source}: {other:?}"),
    }
}

fn truth(source: &str) {
    match run(source) {
        Ok(Value::Bool(true)) => {}
        other => panic!("{source}: {other:?}"),
    }
}

fn expected(name: &str) -> Vec<Vec<String>> {
    std::fs::read_to_string(format!("{FOLDER}/{name}"))
        .unwrap()
        .lines()
        .skip(1)
        .map(|line| line.split('\t').map(str::to_string).collect())
        .collect()
}

fn number(value: &Value) -> f64 {
    value.as_float().unwrap_or(f64::NAN)
}

#[test]
fn both_formats_give_the_same_table() {
    for name in ["1CRN", "3NIR_part", "1D3Z_part", "1IGT_part"] {
        for options in [
            "{}",
            "{details: true}",
            "{altloc: \"highest\", details: true}",
            "{model: \"all\", altloc: \"all\"}",
        ] {
            let read = |kind: &str| {
                table(&format!(
                    "read_structure(\"FOLDER/{name}.{kind}\", {options})"
                ))
            };
            let (pdb, cif) = (read("pdb"), read("cif"));
            assert_eq!(pdb.columns, cif.columns);
            assert!(!pdb.rows.is_empty());
            assert_eq!(pdb.rows.len(), cif.rows.len(), "{name} {options}");
            for (a, b) in pdb.rows.iter().zip(cif.rows.iter()) {
                for (i, column) in pdb.columns.iter().enumerate() {
                    // A PDB file also numbers the ends of chains.
                    if column != "serial" {
                        assert_eq!(a[i], b[i], "{name} {options} {column} {a:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_readers_of_text_agree_with_the_reader_of_files() {
    truth("pdb_parse(read_text(\"FOLDER/1CRN.pdb\")) == read_structure(\"FOLDER/1CRN.pdb\")");
    truth("mmcif_parse(read_text(\"FOLDER/1CRN.cif\")) == read_structure(\"FOLDER/1CRN.cif\")");
    truth("pdb_parse(read_text(\"FOLDER/1CRN.pdb\")) == pdb_parse(read_text(\"FOLDER/1CRN.pdb\"), {})");
    truth("(pdb_parse(read_text(\"FOLDER/1CRN.pdb\"))).columns == [\"record\", \"serial\", \"atom\", \"resname\", \"chain\", \"resseq\", \"x\", \"y\", \"z\", \"bfactor\", \"element\"]");
}

#[test]
fn models_are_chosen_by_number() {
    let count = |options: &str| {
        table(&format!(
            "read_structure(\"FOLDER/1D3Z_part.cif\", {options})"
        ))
        .rows
        .len()
    };
    let one = count("{}");
    assert_eq!(count("{model: 2}"), one);
    assert_eq!(count("{model: \"all\"}"), 3 * one);
    truth("let a = read_structure(\"FOLDER/1D3Z_part.pdb\")\nlet b = read_structure(\"FOLDER/1D3Z_part.pdb\", {model: 3})\na.x != b.x and a.atom == b.atom");
    let error = run("read_structure(\"FOLDER/1D3Z_part.cif\", {model: 4})").unwrap_err();
    assert!(
        error.contains("there is no model 4; the models are 1 to 3"),
        "{error}"
    );
}

#[test]
fn a_residue_keeps_to_one_alternate_location() {
    let letters = |options: &str| {
        let t = table(&format!(
            "read_structure(\"FOLDER/3NIR_part.cif\", {{details: true, {options}}})"
        ));
        let at = |name: &str| t.columns.iter().position(|c| c == name).unwrap();
        let (number, letter, atom) = (at("resseq"), at("altloc"), at("atom"));
        let mut seen: Vec<(i64, String)> = Vec::new();
        let mut atoms = Vec::new();
        for row in t.rows.iter() {
            let (Value::Int(n), Value::Str(l), Value::Str(a)) =
                (&row[number], &row[letter], &row[atom])
            else {
                panic!("{row:?}");
            };
            atoms.push((*n, a.clone()));
            if !l.is_empty() && !seen.contains(&(*n, l.clone())) {
                seen.push((*n, l.clone()));
            }
        }
        let count = atoms.len();
        atoms.sort();
        atoms.dedup();
        (seen, count, atoms.len())
    };
    let (all, rows, atoms) = letters("altloc: \"all\"");
    assert!(rows > atoms);
    assert!(all.iter().any(|(_, l)| l == "B"));
    for options in ["altloc: \"first\"", "altloc: \"highest\"", "altloc: \"B\""] {
        let (seen, rows, atoms) = letters(options);
        let mut residues: Vec<i64> = seen.iter().map(|(n, _)| *n).collect();
        residues.dedup();
        assert_eq!(residues.len(), seen.len(), "{options}: {seen:?}");
        assert_eq!(rows, atoms, "{options}");
    }
    assert!(letters("altloc: \"first\"").0.iter().all(|(_, l)| l == "A"));
    assert!(letters("altloc: \"B\"").0.iter().all(|(_, l)| l == "B"));
}

#[test]
fn an_atom_whose_places_have_no_letter_a_is_not_lost() {
    let atom = |letter: char, occupancy: &str, x: &str| {
        format!("ATOM      1  N  {letter}ALA A   1      {x}   0.000   0.000  {occupancy} 10.00           N")
    };
    let text = [atom('B', "0.40", " 1.000"), atom('C', "0.60", " 2.000")].join("\\n");
    truth(&format!("pdb_parse(\"{text}\").x == [1.0]"));
    truth(&format!(
        "pdb_parse(\"{text}\", {{altloc: \"highest\"}}).x == [2.0]"
    ));
}

#[test]
fn torsion_angles_agree_with_biopython() {
    let rows = expected("angles.tsv");
    let mut compared = 0;
    for name in ["1CRN", "1D3Z_part", "1IGT_part"] {
        for options in ["{}", "{details: true}"] {
            let t = table(&format!(
                "torsion_angles(read_structure(\"FOLDER/{name}.cif\", {options}))"
            ));
            let at = |name: &str| t.columns.iter().position(|c| c == name).unwrap();
            let expected: Vec<_> = rows.iter().filter(|r| r[0] == name).collect();
            assert_eq!(t.rows.len(), expected.len(), "{name} {options}");
            for (row, want) in t.rows.iter().zip(expected) {
                assert_eq!(row[at("chain")], Value::Str(want[1].clone()));
                if options != "{}" {
                    let number = format!("{}{}", row[at("resseq")], row[at("icode")]);
                    assert_eq!(number, want[2]);
                }
                assert_eq!(row[at("resname")], Value::Str(want[3].clone()));
                for (k, column) in [
                    "phi", "psi", "omega", "chi1", "chi2", "chi3", "chi4", "chi5",
                ]
                .iter()
                .enumerate()
                {
                    let got = number(&row[at(column)]);
                    if want[4 + k].is_empty() {
                        assert!(got.is_nan(), "{name} {want:?} {column} {got}");
                        continue;
                    }
                    let want: f64 = want[4 + k].parse().unwrap();
                    let apart = ((got - want + 180.0).rem_euclid(360.0) - 180.0).abs();
                    assert!(apart < 1e-3, "{name} {row:?} {column}: {got} {want}");
                    compared += 1;
                }
            }
        }
    }
    println!("{compared} angles");
    assert!(compared > 700);
}

#[test]
fn torsion_angles_give_what_backbone_angles_gives() {
    for atoms in [
        "read_structure(\"FOLDER/1CRN.cif\")",
        "read_structure(\"FOLDER/1CRN.cif\") |> filter(|r| r.resseq != 10)",
    ] {
        let (all, two) = (
            table(&format!("torsion_angles({atoms})")),
            table(&format!("backbone_angles({atoms})")),
        );
        assert_eq!(all.rows.len(), two.rows.len());
        for (a, b) in all.rows.iter().zip(two.rows.iter()) {
            for (a, b) in [(&a[3], &b[2]), (&a[4], &b[3])] {
                let (a, b) = (number(a), number(b));
                assert!(a.is_nan() && b.is_nan() || (a - b).abs() < 1e-9, "{a} {b}");
            }
        }
    }
}

#[test]
fn a_gap_in_the_chain_has_no_angle_over_it() {
    let t =
        table("torsion_angles(read_structure(\"FOLDER/1CRN.cif\") |> filter(|r| r.resseq != 10))");
    let at = |name: &str| t.columns.iter().position(|c| c == name).unwrap();
    let of = |n: i64, column: &str| {
        let row = t
            .rows
            .iter()
            .find(|r| r[at("resseq")] == Value::Int(n))
            .unwrap();
        number(&row[at(column)])
    };
    assert!(of(9, "psi").is_nan() && of(9, "omega").is_nan() && of(11, "phi").is_nan());
    assert!(of(9, "phi").is_finite() && of(11, "psi").is_finite());
}

#[test]
fn the_surface_agrees_with_biopython() {
    for (name, points) in [("1CRN", 960), ("1D3Z_part", 200)] {
        let rows: Vec<_> = expected("surface.tsv")
            .into_iter()
            .filter(|r| r[0] == name)
            .collect();
        let t = table(&format!(
            "solvent_accessibility(read_structure(\"FOLDER/{name}.cif\"), {{points: {points}}})"
        ));
        assert_eq!(
            t.columns,
            ["chain", "resseq", "resname", "sasa", "relative"]
        );
        assert_eq!(t.rows.len(), rows.len());
        let (mut ours, mut theirs) = (0.0, 0.0);
        for (row, want) in t.rows.iter().zip(&rows) {
            let (got, want): (f64, f64) = (number(&row[3]), want[4].parse().unwrap());
            // One test point of a carbon, which rounding may put either side.
            let point = 4.0 * std::f64::consts::PI * 3.1 * 3.1 / points as f64;
            assert!((got - want).abs() < 1.01 * point, "{row:?} {want}");
            ours += got;
            theirs += want;
        }
        assert!((ours / theirs - 1.0).abs() < 1e-3, "{ours} {theirs}");
    }
}

#[test]
fn the_surface_of_what_can_be_worked_out() {
    let close = |source: &str, want: f64, within: f64| {
        let got = match run(source) {
            Ok(value) => number(&value),
            Err(e) => panic!("{e}"),
        };
        assert!(
            (got - want).abs() <= within * want,
            "{source}: {got} {want}"
        );
    };
    let atom = |x: f64| {
        format!("{{atom: \"C\", resname: \"UNK\", chain: \"A\", resseq: 1, x: {x:.1}, y: 0.0, z: 0.0, element: \"C\"}}")
    };
    let sphere = 4.0 * std::f64::consts::PI * 3.1f64.powi(2);
    close(
        &format!("solvent_accessibility(to_table([{}]))[0].sasa", atom(0.0)),
        sphere,
        1e-12,
    );
    close(
        &format!(
            "solvent_accessibility(to_table([{}]), {{probe: 0.0}})[0].sasa",
            atom(0.0)
        ),
        4.0 * std::f64::consts::PI * 1.7f64.powi(2),
        1e-12,
    );
    // Two spheres of radius r a distance d apart each lose a cap, r - d / 2 high.
    let two = format!(
        "to_table([{}, {}])",
        atom(0.0),
        atom(2.0).replace("\"C\", resname", "\"D\", resname")
    );
    let cap = 2.0 * std::f64::consts::PI * 3.1 * (3.1 - 1.0);
    close(
        &format!("solvent_accessibility({two}, {{points: 20000}})[0].sasa"),
        2.0 * (sphere - cap),
        1e-3,
    );
    // The models of a file are each alone.
    let one = "solvent_accessibility(read_structure(\"FOLDER/1D3Z_part.cif\", {model: 2}))";
    let all = "solvent_accessibility(read_structure(\"FOLDER/1D3Z_part.cif\", {model: \"all\"}))";
    truth(&format!(
        "({all} |> filter(|r| r.model == 2)).sasa == {one}.sasa"
    ));
    // Atoms add up to residues.
    truth("let a = read_structure(\"FOLDER/1CRN.cif\")\nabs(sum(solvent_accessibility(a, {level: \"atom\"}).sasa) - sum(solvent_accessibility(a).sasa)) < 1e-6");
}

#[test]
fn the_surface_says_what_it_cannot_do() {
    let error =
        run("solvent_accessibility(read_structure(\"FOLDER/3NIR_part.cif\", {altloc: \"all\"}))")
            .unwrap_err();
    assert!(error.contains("choose one alternate location"), "{error}");
    let iron = "to_table([{atom: \"FE\", resname: \"HEM\", chain: \"A\", resseq: 1, x: 0.0, y: 0.0, z: 0.0, element: \"FE\"}])";
    let error = run(&format!("solvent_accessibility({iron})")).unwrap_err();
    assert!(error.contains("no radius for element \"FE\""), "{error}");
    run(&format!(
        "solvent_accessibility({iron}, {{radii: {{FE: 1.5}}}})"
    ))
    .unwrap();
}

#[test]
fn superpose_agrees_with_biopython() {
    let model = |k: &str| format!("read_structure(\"FOLDER/1D3Z_part.cif\", {{model: {k}}})");
    for row in expected("superposed.tsv") {
        for options in ["", ", {pair: \"residue\"}"] {
            let call = format!("superpose({}, {}{options})", model(&row[0]), model(&row[1]));
            let Ok(Value::Record(fit)) = run(&call) else {
                panic!("{call}");
            };
            let mut got = vec![number(&fit["rmsd"])];
            let Value::List(rows) = &fit["rotation"] else {
                panic!()
            };
            for r in rows.iter().chain([&fit["translation"]]) {
                let Value::List(r) = r else { panic!() };
                got.extend(r.iter().map(number));
            }
            assert_eq!(got.len(), 13);
            for (got, want) in got.iter().zip(&row[2..]) {
                let want: f64 = want.parse().unwrap();
                assert!((got - want).abs() < 2e-5, "{got} {want}");
            }
            // The same RMSD as the builtin for it, and as the moved atoms have.
            truth(&format!(
                "abs({call}.rmsd - rmsd({}, {})) < 1e-9",
                model(&row[0]),
                model(&row[1])
            ));
            truth(&format!(
                "let fit = {call}
let moved = transform_coords({}, fit) |> to_records
let there = {} |> to_records
let sq = range(0, len(moved)) |> map(|i| pow(moved[i].x - there[i].x, 2) + pow(moved[i].y - there[i].y, 2) + pow(moved[i].z - there[i].z, 2))
abs(sqrt(mean(sq)) - fit.rmsd) < 1e-9",
                model(&row[0]),
                model(&row[1])
            ));
        }
    }
}

#[test]
fn superpose_pairs_the_atoms_both_have() {
    truth(
        "let a = read_structure(\"FOLDER/1CRN.cif\")
let turn = {rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], translation: [5.0, -3.0, 1.0]}
let b = transform_coords(a, turn) |> filter(|r| r.resseq > 5)
let fit = superpose(a |> filter(|r| r.resseq < 40), b, {pair: \"residue\"})
fit.rmsd < 1e-9 and fit.left_out[0] > 0 and fit.left_out[1] > 0 and abs(fit.rotation[0][1] + 1.0) < 1e-9 and abs(fit.translation[1] + 3.0) < 1e-9",
    );
    // A mirror image is not turned into its original.
    truth("superpose([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]], [[0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]]).rmsd > 0.6");
    let error =
        run("superpose([[0.0, 0.0, 0.0]], [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]])").unwrap_err();
    assert!(error.contains("pair: \"residue\""), "{error}");
}

#[test]
fn four_points_have_a_dihedral() {
    truth("dihedral([1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0]) == 90.0 or dihedral([1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0]) == -90.0");
    truth("is_nan(dihedral([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 1.0, 0.0]))");
}

#[test]
fn plddt_is_read_per_residue_with_its_band() {
    let atom = |name: &str, n: i64, b: f64| {
        format!("{{atom: \"{name}\", resname: \"ALA\", chain: \"A\", resseq: {n}, x: 0.0, y: 0.0, z: 0.0, bfactor: {b:?}, element: \"C\"}}")
    };
    let made = |values: [f64; 4]| {
        let rows: Vec<String> = (1..)
            .zip(values)
            .flat_map(|(n, b)| [atom("CB", n, 1.0), atom("CA", n, b)])
            .collect();
        format!("plddt(to_table([{}]))", rows.join(", "))
    };
    truth(&format!(
        "let t = {}\nt.plddt == [97.5, 70.0, 69.9, 12.0] and t.band == [\"very high\", \"confident\", \"low\", \"very low\"]",
        made([97.5, 70.0, 69.9, 12.0])
    ));
    let error = run(&made([0.9, 0.5, 0.7, 0.8])).unwrap_err();
    assert!(error.contains("multiply it by 100"), "{error}");
    let error = run(&made([50.0, 130.0, 70.0, 80.0])).unwrap_err();
    assert!(error.contains("from 0 to 100"), "{error}");
}

#[test]
fn mmcif_text_in_its_other_forms_is_read() {
    let head = "data_x\\n_entry.id x\\n_struct.title\\n;A title with loop_ and\\n_atom_site.id in it\\n;\\n";
    let columns = "group_PDB id type_symbol label_atom_id label_alt_id label_comp_id label_asym_id label_seq_id Cartn_x Cartn_y Cartn_z B_iso_or_equiv auth_seq_id auth_asym_id"
        .split(' ')
        .map(|c| format!("_atom_site.{c}\\n"))
        .collect::<String>();
    // A quoted name with a prime in it, a row over two lines, nothing but ?.
    let rows = "HETATM 1 O 'O5'' . DA A 1 1.0 2.0\\n3.0 ? 7 H\\nATOM 2 C \\\"C1'\\\" ? DA A 1 1.5 2.5 3.5 20.0 7 H\\n";
    let text = format!("{head}loop_\\n{columns}{rows}#\\n");
    truth(&format!(
        "let t = mmcif_parse(\"{text}\")
t.atom == [\"O5'\", \"C1'\"] and t.chain == [\"H\", \"H\"] and t.resseq == [7, 7] and t.bfactor == [0.0, 20.0] and t.z == [3.0, 3.5]"
    ));
    truth(&format!(
        "mmcif_parse(\"{text}\", {{names: \"archive\"}}).chain == [\"A\", \"A\"]"
    ));
    for (text, says) in [
        ("data_x\\n_entry.id x\\n".to_string(), "no _atom_site table"),
        (
            format!("data_x\\nloop_\\n{columns}ATOM 1 O O . DA A 1 1.0 2.0\\n"),
            "cut short",
        ),
        (
            format!("data_x\\nloop_\\n{columns}ATOM 1 O O . DA A 1 ? 2.0 3.0 1.0 7 H\\n"),
            "no readable x coordinate",
        ),
    ] {
        let error = run(&format!("mmcif_parse(\"{text}\")")).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
}

#[test]
fn calcium_is_not_an_alpha_carbon() {
    let rows = "to_table([{record: \"ATOM\", atom: \"CA\", resname: \"ALA\", chain: \"A\", resseq: 1, x: 0.0, y: 0.0, z: 0.0, bfactor: 1.0, element: \"C\"}, {record: \"HETATM\", atom: \"CA\", resname: \"CA\", chain: \"A\", resseq: 90, x: 9.0, y: 0.0, z: 0.0, bfactor: 1.0, element: \"CA\"}])";
    truth(&format!("nrow(secondary_structure({rows})) == 1"));
}
