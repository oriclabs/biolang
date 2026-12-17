//! The shared cases every BioLang SDK runs (sdk/conformance/cases.json),
//! through Rust values: each step through `eval`, `call`, `set` or `get`,
//! and each call step again through its generated method
//! (methods_gen.rs).
//!
//! The values here never cross as JSON, so, as in Python and R, the steps
//! that test the wire format itself (`wire_only`) and handles (`handles`,
//! `release`) are skipped: an opaque value carries the engine's value.

#[rustfmt::skip]
mod methods_gen;

use std::sync::{Arc, Mutex};

use biolang::{Dna, Matrix, Protein, Record, Rna, Session, Table, Value};
use serde_json::{json, Map, Number, Value as Json};

/// A wire value (crates/bl-ffi/src/wire.rs) as a Rust value.
fn from_wire(json: &Json) -> Value {
    match json {
        Json::Null => Value::Nil,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => match n.as_i64() {
            Some(i) if !n.is_f64() => Value::Int(i),
            _ => Value::Float(n.as_f64().unwrap()),
        },
        Json::String(s) => Value::Str(s.clone()),
        Json::Array(items) => Value::List(items.iter().map(from_wire).collect()),
        Json::Object(map) => {
            let tagged = map.keys().any(|k| k.starts_with('$'));
            if !tagged {
                return Value::Record(fields(map));
            }
            assert_eq!(map.len(), 1, "a tagged value has one key: {json}");
            let (tag, body) = map.iter().next().unwrap();
            let text = || body.as_str().unwrap().to_string();
            let items = || body.as_array().unwrap().iter().map(from_wire).collect();
            match tag.as_str() {
                "$float" => Value::Float(match body.as_str().unwrap() {
                    "NaN" => f64::NAN,
                    "Infinity" => f64::INFINITY,
                    _ => f64::NEG_INFINITY,
                }),
                "$dna" => Value::Dna(Dna::new(text())),
                "$rna" => Value::Rna(Rna::new(text())),
                "$protein" => Value::Protein(Protein::new(text())),
                "$set" => Value::Set(items()),
                "$tuple" => Value::Tuple(items()),
                "$map" => Value::Map(fields(body.as_object().unwrap())),
                "$record" => Value::Record(fields(body.as_object().unwrap())),
                "$table" => Value::Table(Table {
                    columns: strings(&body["columns"]).unwrap(),
                    rows: body["rows"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|row| row.as_array().unwrap().iter().map(from_wire).collect())
                        .collect(),
                    meta: None,
                }),
                "$matrix" => Value::Matrix(Matrix {
                    nrow: body["nrow"].as_u64().unwrap() as usize,
                    ncol: body["ncol"].as_u64().unwrap() as usize,
                    data: body["data"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap())
                        .collect(),
                    row_names: strings(&body["row_names"]),
                    col_names: strings(&body["col_names"]),
                    levels: body["levels"].as_object().map(|levels| {
                        levels
                            .iter()
                            .map(|(k, v)| (k.clone(), strings(v).unwrap()))
                            .collect()
                    }),
                }),
                other => panic!("no Rust value for the tag {other}"),
            }
        }
    }
}

fn fields(map: &Map<String, Json>) -> Record {
    map.iter().map(|(k, v)| (k.clone(), from_wire(v))).collect()
}

fn strings(json: &Json) -> Option<Vec<String>> {
    Some(
        json.as_array()?
            .iter()
            .map(|s| s.as_str().unwrap().to_string())
            .collect(),
    )
}

/// A Rust value as a wire value, to compare with a case's.
fn to_wire(value: &Value) -> Json {
    let float = |x: f64| match Number::from_f64(x) {
        Some(n) => Json::Number(n),
        None if x.is_nan() => json!({"$float": "NaN"}),
        None if x > 0.0 => json!({"$float": "Infinity"}),
        None => json!({"$float": "-Infinity"}),
    };
    let items = |items: &[Value]| Json::Array(items.iter().map(to_wire).collect());
    let object = |fields: &Record| {
        Json::Object(
            fields
                .iter()
                .map(|(k, v)| (k.clone(), to_wire(v)))
                .collect(),
        )
    };
    match value {
        Value::Nil => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(n) => json!(n),
        Value::Float(x) => float(*x),
        Value::Str(s) => json!(s),
        Value::Dna(s) => json!({"$dna": s.as_str()}),
        Value::Rna(s) => json!({"$rna": s.as_str()}),
        Value::Protein(s) => json!({"$protein": s.as_str()}),
        Value::List(list) => items(list),
        Value::Set(set) => json!({"$set": items(set)}),
        Value::Tuple(tuple) => json!({"$tuple": items(tuple)}),
        Value::Record(r) if r.keys().any(|k| k.starts_with('$')) => json!({"$record": object(r)}),
        Value::Record(r) => object(r),
        Value::Map(m) => json!({"$map": object(m)}),
        Value::Table(t) => json!({"$table": {
            "columns": t.columns,
            "rows": t.rows.iter().map(|row| items(row)).collect::<Vec<_>>(),
        }}),
        Value::Matrix(m) => {
            let mut body = Map::new();
            body.insert("nrow".into(), json!(m.nrow));
            body.insert("ncol".into(), json!(m.ncol));
            body.insert(
                "data".into(),
                Json::Array(m.data.iter().map(|x| float(*x)).collect()),
            );
            if let Some(names) = &m.row_names {
                body.insert("row_names".into(), json!(names));
            }
            if let Some(names) = &m.col_names {
                body.insert("col_names".into(), json!(names));
            }
            if let Some(levels) = &m.levels {
                let levels: Map<String, Json> =
                    levels.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
                body.insert("levels".into(), Json::Object(levels));
            }
            json!({"$matrix": body})
        }
        Value::Opaque(o) => json!({"$opaque": o.type_name(), "text": o.text()}),
    }
}

/// The comparison every SDK makes: an Int and a Float are different, sets
/// are compared without regard to order, everything else exactly.
fn same(got: &Json, expected: &Json) -> bool {
    match (got, expected) {
        (Json::Number(g), Json::Number(e)) => g.is_f64() == e.is_f64() && g.as_f64() == e.as_f64(),
        (Json::Array(g), Json::Array(e)) => {
            g.len() == e.len() && g.iter().zip(e).all(|(g, e)| same(g, e))
        }
        (Json::Object(g), Json::Object(e)) => {
            if let (Some(Json::Array(g)), Some(Json::Array(e)), 1) =
                (g.get("$set"), e.get("$set"), e.len())
            {
                let sorted = |items: &[Json]| {
                    let mut items: Vec<String> = items.iter().map(Json::to_string).collect();
                    items.sort();
                    items
                };
                return g.len() == e.len() && sorted(g) == sorted(e);
            }
            g.len() == e.len() && e.iter().all(|(k, v)| g.get(k).is_some_and(|g| same(g, v)))
        }
        _ => got == expected,
    }
}

/// What is wrong with a step's result, as the names of the expectations it
/// failed.
fn check(
    result: &biolang::Result<Value>,
    printed: Option<&str>,
    expect: &Json,
) -> Vec<&'static str> {
    let mut wrong = Vec::new();
    if result.is_ok() != expect["ok"].as_bool().unwrap() {
        wrong.push("ok");
    }
    if let Some(want) = expect.get("value") {
        if !result
            .as_ref()
            .is_ok_and(|value| same(&to_wire(value), want))
        {
            wrong.push("value");
        }
    }
    if let (Some(want), Some(printed)) = (expect.get("output"), printed) {
        if printed != want.as_str().unwrap() {
            wrong.push("output");
        }
    }
    let error = result.as_ref().err();
    if let Some(want) = expect.get("error_kind") {
        if error.is_none_or(|e| e.kind != want.as_str().unwrap()) {
            wrong.push("error_kind");
        }
    }
    if let Some(want) = expect.get("error_contains") {
        if error.is_none_or(|e| !e.message.contains(want.as_str().unwrap())) {
            wrong.push("error_contains");
        }
    }
    wrong
}

#[test]
fn conformance() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../conformance/cases.json");
    let document: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut steps = 0;
    let mut failures = Vec::new();
    for case in document["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bl = Session::new().unwrap();
        let printed = Arc::new(Mutex::new(String::new()));
        let sink = printed.clone();
        bl.set_output(Some(move |text: &str| sink.lock().unwrap().push_str(text)));
        for (index, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let flag = |key: &str| step.get(key).and_then(Json::as_bool) == Some(true);
            if flag("wire_only") || flag("handles") || step.get("release").is_some() {
                continue;
            }
            steps += 1;
            printed.lock().unwrap().clear();
            let args = || match step.get("args").map(from_wire) {
                Some(Value::List(items)) => items,
                _ => Vec::new(),
            };
            let result = if let Some(source) = step.get("eval") {
                bl.eval(source.as_str().unwrap())
            } else if let Some(function) = step.get("call") {
                bl.call(function.as_str().unwrap(), args())
            } else if let Some(variable) = step.get("set") {
                bl.set(variable.as_str().unwrap(), from_wire(&step["value"]))
                    .map(|()| Value::Nil)
            } else {
                bl.get(step["get"].as_str().unwrap())
            };
            let expect = &step["expect"];
            let output = printed.lock().unwrap().clone();
            let wrong = check(&result, Some(&output), expect);
            if !wrong.is_empty() {
                failures.push(format!(
                    "{name}, step {index}: {wrong:?} wrong ({result:?}, output {output:?})"
                ));
            }
            // A builtin's call step again, through its generated method.
            if let Some(function) = step.get("call").and_then(Json::as_str) {
                let args = args();
                if let Some((minimum, maximum, method)) = methods_gen::method_case(function) {
                    if args.len() >= minimum && (maximum < 0 || args.len() as isize <= maximum) {
                        steps += 1;
                        let result = method(&bl, args);
                        let wrong = check(&result, None, expect);
                        if !wrong.is_empty() {
                            failures.push(format!(
                                "{name}, step {index}, through the method: {wrong:?} wrong ({result:?})"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(steps >= 20, "only {steps} steps ran");
    println!("{steps} steps");
}
