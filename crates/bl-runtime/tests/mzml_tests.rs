//! mzML read against files BioLang did not write, with the values pyteomics
//! reads from them (fixtures/mzml/reference.json; see make_fixtures.py):
//! ProteoWizard's example file, a psims-written file with every MS-Numpress
//! codec, and a file with numpress followed by zlib, integer and
//! non-standard arrays, times in minutes and shared parameter groups.

use bl_core::value::{Table, Value};
use bl_runtime::mzml::{parse_mzml_chromatograms, parse_mzml_spectra, SpectrumOptions};
use bl_runtime::stat_formats::call_stat_formats_builtin;
use serde_json::Value as Json;

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/mzml/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap()
}

fn all() -> SpectrumOptions {
    SpectrumOptions {
        ms_levels: Vec::new(),
        peaks: true,
    }
}

fn spectra(name: &str) -> Table {
    parse_mzml_spectra(&bytes(name), all()).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn reference() -> Json {
    serde_json::from_slice(&bytes("reference.json")).unwrap()
}

fn cell<'a>(t: &'a Table, row: usize, column: &str) -> &'a Value {
    let i = t
        .columns
        .iter()
        .position(|c| c == column)
        .unwrap_or_else(|| panic!("no column {column} in {:?}", t.columns));
    &t.rows[row][i]
}

fn floats(v: &Value) -> Vec<f64> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|x| match x {
                Value::Float(f) => *f,
                other => panic!("{other:?}"),
            })
            .collect(),
        other => panic!("not a list: {other:?}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
}

fn same_values(what: &str, got: &[f64], want: &Json) {
    let want: Vec<f64> = want
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert_eq!(got.len(), want.len(), "{what}");
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert!(close(*g, *w), "{what}[{i}]: {g} vs {w}");
    }
}

fn opt_f(v: &Value) -> Option<f64> {
    match v {
        Value::Nil => None,
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f64),
        other => panic!("{other:?}"),
    }
}

#[test]
fn spectra_match_pyteomics() {
    let reference = reference();
    for name in ["psims.mzML", "combos.mzML", "tiny.pwiz.1.1.mzML"] {
        let t = spectra(name);
        let want = reference[name]["spectra"].as_array().unwrap();
        assert_eq!(t.rows.len(), want.len(), "{name}");
        for (row, w) in want.iter().enumerate() {
            let at = format!("{name} #{row}");
            assert_eq!(
                cell(&t, row, "index"),
                &Value::Int(w["index"].as_i64().unwrap()),
                "{at}"
            );
            assert_eq!(
                cell(&t, row, "id"),
                &Value::Str(w["id"].as_str().unwrap().into()),
                "{at}"
            );
            assert_eq!(
                cell(&t, row, "ms_level"),
                &w["ms_level"].as_i64().map_or(Value::Nil, Value::Int),
                "{at}"
            );
            match (opt_f(cell(&t, row, "rt")), w["rt"].as_f64()) {
                (Some(a), Some(b)) => assert!(close(a, b), "{at} rt {a} vs {b}"),
                (a, b) => assert_eq!(a, b, "{at} rt"),
            }
            assert_eq!(
                opt_f(cell(&t, row, "precursor_mz")),
                w["precursor_mz"].as_f64(),
                "{at}"
            );
            assert_eq!(
                cell(&t, row, "precursor_charge"),
                &w["precursor_charge"]
                    .as_i64()
                    .map_or(Value::Nil, Value::Int),
                "{at}"
            );
            for (array, values) in w["arrays"].as_object().unwrap() {
                let column = match array.as_str() {
                    "m/z array" => "mz",
                    "intensity array" => "intensity",
                    "charge array" => "charge",
                    other => panic!("{other}"),
                };
                same_values(
                    &format!("{at} {column}"),
                    &floats(cell(&t, row, column)),
                    values,
                );
            }
        }
    }
}

#[test]
fn spectrum_headers() {
    let t = spectra("psims.mzML");
    // MS1, zlib: 64-bit m/z, 32-bit intensities.
    assert_eq!(cell(&t, 0, "scan"), &Value::Int(1));
    assert_eq!(cell(&t, 0, "polarity"), &Value::Str("+".into()));
    assert_eq!(cell(&t, 0, "centroided"), &Value::Bool(false));
    assert_eq!(cell(&t, 0, "n_peaks"), &Value::Int(40));
    assert_eq!(
        cell(&t, 0, "filter"),
        &Value::Str("FTMS + p ESI Full ms [300.0000-1500.0000]".into())
    );
    let mz = floats(cell(&t, 0, "mz"));
    let intensity = floats(cell(&t, 0, "intensity"));
    let top = (0..mz.len())
        .max_by(|&a, &b| intensity[a].total_cmp(&intensity[b]))
        .unwrap();
    assert_eq!(opt_f(cell(&t, 0, "base_peak_mz")), Some(mz[top]));
    // MS2 with a full precursor.
    assert_eq!(cell(&t, 1, "precursor_scan"), &Value::Int(1));
    assert_eq!(cell(&t, 1, "precursor_intensity"), &Value::Float(120345.5));
    assert_eq!(cell(&t, 1, "isolation_mz"), &Value::Float(445.3466));
    assert!(close(
        opt_f(cell(&t, 1, "isolation_low")).unwrap(),
        444.3466
    ));
    assert!(close(
        opt_f(cell(&t, 1, "isolation_high")).unwrap(),
        446.8466
    ));
    assert_eq!(cell(&t, 1, "activation"), &Value::Str("HCD".into()));
    assert_eq!(cell(&t, 1, "collision_energy"), &Value::Float(30.0));
    assert_eq!(cell(&t, 1, "centroided"), &Value::Bool(true));
    // Negative mode, CID, no charge.
    assert_eq!(cell(&t, 2, "polarity"), &Value::Str("-".into()));
    assert_eq!(cell(&t, 2, "activation"), &Value::Str("CID".into()));
    assert_eq!(cell(&t, 2, "precursor_charge"), &Value::Nil);

    let c = spectra("combos.mzML");
    // From the shared parameter group.
    assert_eq!(cell(&c, 0, "ms_level"), &Value::Int(1));
    assert_eq!(cell(&c, 0, "polarity"), &Value::Str("+".into()));
    assert_eq!(cell(&c, 0, "centroided"), &Value::Bool(false));
    assert_eq!(cell(&c, 0, "injection_time"), &Value::Float(12.5));
    // Two activations; the isolation target when it is all there is.
    assert_eq!(cell(&c, 1, "activation"), &Value::Str("ETD+HCD".into()));
    assert_eq!(cell(&c, 1, "precursor_scan"), &Value::Int(101));
    assert_eq!(cell(&c, 1, "isolation_mz"), &Value::Float(600.5));
    // A non-standard array, named by its value; absent elsewhere.
    let mobility = floats(cell(&c, 1, "ion_mobility"));
    assert_eq!(mobility.len(), 12);
    for (i, m) in mobility.iter().enumerate() {
        assert!(close(*m, 0.75 + i as f64 * (0.6 / 11.0)), "{i}: {m}");
    }
    assert_eq!(cell(&c, 0, "ion_mobility"), &Value::Nil);

    // ProteoWizard: scan numbers from native IDs, and none from another
    // vendor's.
    let tiny = spectra("tiny.pwiz.1.1.mzML");
    assert_eq!(cell(&tiny, 0, "scan"), &Value::Int(19));
    assert_eq!(cell(&tiny, 3, "scan"), &Value::Nil);
    assert_eq!(cell(&tiny, 2, "mz"), &Value::List(Vec::new().into()));
}

#[test]
fn options_choose_levels_and_skip_peaks() {
    let ms2 = parse_mzml_spectra(
        &bytes("psims.mzML"),
        SpectrumOptions {
            ms_levels: vec![2],
            peaks: false,
        },
    )
    .unwrap();
    assert_eq!(ms2.rows.len(), 2);
    assert!(!ms2.columns.iter().any(|c| c == "mz"));

    let path = Value::Str(fixture("psims.mzML"));
    let mut options = bl_core::value::RecordMap::new();
    options.insert("ms_level".into(), Value::Int(1));
    let ms1 = call_stat_formats_builtin(
        "read_mzml",
        vec![path.clone(), Value::Record(options.into())],
    )
    .unwrap();
    let Value::Table(ms1) = ms1 else { panic!() };
    assert_eq!(ms1.rows.len(), 2);
    assert!(ms1.columns.iter().any(|c| c == "mz"));

    let mut wrong = bl_core::value::RecordMap::new();
    wrong.insert("level".into(), Value::Int(1));
    let error = call_stat_formats_builtin("read_mzml", vec![path, Value::Record(wrong.into())])
        .unwrap_err()
        .into_info()
        .message;
    assert!(error.contains("unknown option 'level'"), "{error}");
}

#[test]
fn a_gzipped_file_reads_the_same() {
    let plain = spectra("combos.mzML");
    let zipped = spectra("combos.mzML.gz");
    assert_eq!(plain.columns, zipped.columns);
    assert_eq!(*plain.rows, *zipped.rows);
}

#[test]
fn chromatograms_match_pyteomics() {
    let reference = reference();
    for name in ["psims.mzML", "tiny.pwiz.1.1.mzML"] {
        let t = parse_mzml_chromatograms(&bytes(name)).unwrap();
        let want = reference[name]["chromatograms"].as_array().unwrap();
        assert_eq!(t.rows.len(), want.len(), "{name}");
        for (row, w) in want.iter().enumerate() {
            let at = format!("{name} chromatogram {row}");
            assert_eq!(
                cell(&t, row, "id"),
                &Value::Str(w["id"].as_str().unwrap().into())
            );
            // Times in seconds whatever the file used.
            same_values(
                &format!("{at} time"),
                &floats(cell(&t, row, "time")),
                &w["time"],
            );
            same_values(
                &format!("{at} intensity"),
                &floats(cell(&t, row, "intensity")),
                &w["intensity"],
            );
        }
    }
    let psims = parse_mzml_chromatograms(&bytes("psims.mzML")).unwrap();
    assert_eq!(
        cell(&psims, 0, "kind"),
        &Value::Str("total ion current chromatogram".into())
    );
    assert_eq!(
        cell(&psims, 1, "kind"),
        &Value::Str("selected reaction monitoring chromatogram".into())
    );
}

#[test]
fn other_files_and_damage_are_errors() {
    let not = parse_mzml_spectra(b"a,b\n1,2\n", all())
        .unwrap_err()
        .into_info()
        .message;
    assert!(not.contains("not an mzML file"), "{not}");
    let mzxml = parse_mzml_spectra(b"<?xml version=\"1.0\"?><mzXML><msRun/></mzXML>", all())
        .unwrap_err()
        .into_info()
        .message;
    assert!(mzxml.contains("mzXML"), "{mzxml}");

    // A compression this reader does not know is named, not misread.
    let text = String::from_utf8(bytes("psims.mzML")).unwrap().replacen(
        "accession=\"MS:1000574\" name=\"zlib compression\"",
        "accession=\"MS:1003090\" name=\"truncation, linear prediction and zlib compression\"",
        1,
    );
    let unknown = parse_mzml_spectra(text.as_bytes(), all())
        .unwrap_err()
        .into_info()
        .message;
    assert!(
        unknown.contains("truncation, linear prediction and zlib compression"),
        "{unknown}"
    );

    // Cut short or overwritten anywhere: an error or a table, never a panic.
    for name in ["psims.mzML", "combos.mzML", "combos.mzML.gz"] {
        let whole = bytes(name);
        for end in (0..whole.len()).step_by(211) {
            let _ = parse_mzml_spectra(&whole[..end], all());
            let _ = parse_mzml_chromatograms(&whole[..end]);
        }
        for at in (0..whole.len()).step_by(97) {
            let mut damaged = whole.clone();
            for b in damaged.iter_mut().skip(at).take(4) {
                *b = b.wrapping_add(7);
            }
            let _ = parse_mzml_spectra(&damaged, all());
        }
    }
}
