//! `tm` with options and `protein_properties` against Biopython 1.87
//! (fixtures/properties/expected.json, from make_expected.py).

use bl_core::value::{BioSequence, RecordMap, Value};
use bl_runtime::seq::call_seq_builtin;
use bl_runtime::seq_properties::call_seq_properties_builtin;
use serde_json::{json, Value as Json};

fn expected() -> Json {
    let path = format!(
        "{}/tests/fixtures/properties/expected.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn value(json: &Json) -> Value {
    match json {
        Json::Bool(b) => Value::Bool(*b),
        Json::String(s) => Value::Str(s.clone()),
        Json::Number(n) => match n.as_i64() {
            Some(n) => Value::Int(n),
            None => Value::Float(n.as_f64().unwrap()),
        },
        Json::Object(map) => {
            let map: RecordMap = map.iter().map(|(k, v)| (k.clone(), value(v))).collect();
            Value::Record(map.into())
        }
        other => panic!("unexpected {other}"),
    }
}

fn sequence(letters: &str, rna: bool) -> Value {
    // Inosine is in no alphabet, so such a sequence is given as text.
    if letters.contains('I') {
        return Value::Str(letters.into());
    }
    let data = letters.to_string();
    if rna {
        let data = data.replace('T', "U");
        return Value::RNA(BioSequence { data });
    }
    Value::DNA(BioSequence { data })
}

fn tm(sequence: Value, options: Json) -> Result<f64, String> {
    let args = vec![sequence, value(&options)];
    match call_seq_builtin("tm", args).map_err(|e| e.into_info().message)? {
        Value::Float(x) => Ok(x),
        other => panic!("expected a Float, got {}", other.type_of()),
    }
}

fn dna(letters: &str) -> Value {
    sequence(letters, false)
}

#[test]
fn melting_temperatures_match_biopython() {
    let expected = expected();
    let cases = expected["melting"].as_array().unwrap();
    for case in cases {
        let letters = case["seq"].as_str().unwrap();
        let input = sequence(letters, case["rna"] == json!(true));
        let mut options = case["options"].clone();
        if options.as_object().unwrap().is_empty() {
            options = json!({"method": "nn"});
        }
        let got = tm(input, options).unwrap_or_else(|e| panic!("{case}: {e}"));
        let want = case["tm"].as_f64().unwrap();
        assert!((got - want).abs() < 1e-9, "{case}: {got}");
    }
    assert!(cases.len() > 750);
    println!("{} melting temperatures compared", cases.len());
}

#[test]
fn without_options_tm_is_what_it_always_was() {
    let plain = |s: &str| match call_seq_builtin("tm", vec![dna(s)]).unwrap() {
        Value::Float(x) => x,
        _ => panic!(),
    };
    assert_eq!(plain("GATTACA"), 18.0);
    assert!((plain("GATTACAGATTACAGATTACA") - 43.045759214835044).abs() < 1e-12);
    let empty = call_seq_builtin("tm", vec![dna("GATTACA"), value(&json!({}))]);
    assert!(matches!(empty.unwrap(), Value::Float(x) if x == 18.0));
}

#[test]
fn rna_has_its_own_default_and_a_table_for_the_other_kind_is_refused() {
    let rna = sequence("GCAUCGGAUC", true);
    let usual = tm(rna.clone(), json!({"method": "nn"})).unwrap();
    assert_eq!(
        usual,
        tm(rna.clone(), json!({"table": "xia_1998"})).unwrap()
    );
    let text = Value::Str("gcaucggauc".into());
    assert_eq!(usual, tm(text, json!({"method": "nn"})).unwrap());
    for (input, table) in [
        (rna, "allawi_1997"),
        (dna("GCATCGGATC"), "xia_1998"),
        (dna("GCATCGGATC"), "sugimoto_1995"),
    ] {
        let error = tm(input, json!({"table": table})).unwrap_err();
        assert!(error.contains(table), "{error}");
    }
}

#[test]
fn what_cannot_be_worked_out_is_an_error() {
    let ten = || dna("GCATCGGATC");
    let cases = [
        (dna("GCANCGG"), json!({"method": "nn"}), "'N' at position 4"),
        (dna("G"), json!({"method": "nn"}), "at least two bases"),
        (dna(""), json!({"method": "gc"}), "empty"),
        (ten(), json!({"method": "best"}), "method"),
        (ten(), json!({"table": "santalucia"}), "table"),
        (
            ten(),
            json!({"salt_correction": 5}),
            "salt_correction must be Str",
        ),
        (ten(), json!({"method": "gc", "formula": 9}), "from 1 to 8"),
        (
            ten(),
            json!({"method": "gc", "mgg": 1, "conc": 5}),
            "conc is not one of the method \"gc\"",
        ),
        (ten(), json!({"na": -1}), "na cannot be below 0"),
        (ten(), json!({"na": 0}), "needs some na"),
        (
            ten(),
            json!({"conc": 10, "template_conc": 25}),
            "concentration",
        ),
        // Given read 5' to 3', as it should not be.
        (
            ten(),
            json!({"complement": "GATCCGATGC"}),
            "has no value for",
        ),
        // Two mismatches side by side.
        (
            ten(),
            json!({"complement": "CGTCCCCTAG"}),
            "5'-TC-3' over 3'-CC-5'",
        ),
        (
            ten(),
            json!({"complement": "CGTAG", "shift": 9}),
            "fewer than two bases",
        ),
        (
            ten(),
            json!({"complement": "CGTAG", "method": "gc"}),
            "has 5 bases and the sequence 10",
        ),
        (
            dna("GCATIG"),
            json!({"method": "nn"}),
            "needs its complement",
        ),
    ];
    for (input, options, message) in cases {
        let error = tm(input, options.clone()).unwrap_err();
        assert!(error.contains(message), "{options}: {error}");
    }
    let rna = sequence("GCAUCG", true);
    let error = tm(rna, json!({"complement": "CGTGGC"})).unwrap_err();
    assert!(error.contains("xia_1998 has no value"), "{error}");
}

fn properties(sequence: &str, options: Json) -> Result<RecordMap, String> {
    let args = vec![Value::Str(sequence.into()), value(&options)];
    match call_seq_properties_builtin("protein_properties", args)
        .map_err(|e| e.into_info().message)?
    {
        Value::Record(map) => Ok((*map).clone()),
        _ => panic!(),
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Int(n) => *n as f64,
        Value::Float(x) => *x,
        other => panic!("expected a number, got {other}"),
    }
}

#[test]
fn protein_properties_match_biopython() {
    let expected = expected();
    let mut count = 0;
    for want in expected["proteins"].as_array().unwrap() {
        let sequence = want["seq"].as_str().unwrap();
        let got = properties(sequence, json!({"flexibility": true})).unwrap();
        for (key, value) in want.as_object().unwrap() {
            let near = |got: f64, tolerance: f64| {
                let want = value.as_f64().unwrap();
                assert!(
                    (got - want).abs() <= tolerance,
                    "{sequence} {key}: {got}, not {want}"
                );
            };
            match key.as_str() {
                "seq" => continue,
                "charge_at_4.5" => {
                    let got = properties(sequence, json!({"ph": 4.5})).unwrap();
                    near(number(&got["charge"]), 1e-9);
                }
                // Biopython stops within 0.0001, and looks no lower than 4.05
                // and no higher than 12.
                "isoelectric_point" => {
                    let exact = number(&got[key]);
                    near(exact.clamp(4.05, 12.0), 1e-4);
                    let charge = properties(sequence, json!({"ph": exact})).unwrap();
                    assert!(number(&charge["charge"]).abs() < 1e-9);
                }
                "flexibility" => {
                    let Value::List(got) = &got[key] else {
                        panic!()
                    };
                    let want = value.as_array().unwrap();
                    assert_eq!(got.len(), want.len());
                    for (got, want) in got.iter().zip(want) {
                        assert!((number(got) - want.as_f64().unwrap()).abs() < 1e-9);
                        count += 1;
                    }
                    continue;
                }
                _ => near(
                    number(&got[key]),
                    1e-9 * value.as_f64().unwrap().abs().max(1.0),
                ),
            }
            count += 1;
        }
    }
    println!("{count} protein values compared");
}

#[test]
fn proteins_of_other_letters_are_refused() {
    for (sequence, message) in [
        ("", "empty"),
        ("*", "empty"),
        ("MKXL", "'X' at position 3"),
        ("MUK", "'U' at position 2"),
        ("MK*L", "'*' at position 3"),
    ] {
        let error = properties(sequence, json!({})).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    let closed = properties("mkl*", json!({})).unwrap();
    assert!(matches!(closed["length"], Value::Int(3)));
    assert!(!closed.contains_key("flexibility"));
}
