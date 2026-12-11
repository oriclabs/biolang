//! The wire format: how a BioLang value crosses the C interface, as JSON.
//!
//! Plain JSON carries the plain values both ways:
//!
//! | BioLang | JSON |
//! |---|---|
//! | `nil` | `null` |
//! | `Bool` | `true` / `false` |
//! | `Int` | a number without a fraction or exponent: `3` |
//! | `Float` | a number with one: `3.0`, `1e-9` |
//! | `Str` | a string |
//! | `List` | an array |
//! | `Record` | an object, when none of its keys starts with `$` |
//!
//! Everything else is an object with one key, its tag:
//!
//! | Tag | Value |
//! |---|---|
//! | `{"$float": "NaN"}` | NaN, `"Infinity"` or `"-Infinity"` |
//! | `{"$dna": "ACGT"}`, `{"$rna": ...}`, `{"$protein": ...}` | a sequence |
//! | `{"$set": [...]}`, `{"$tuple": [...]}` | a Set or a Tuple |
//! | `{"$map": {...}}` | a Map |
//! | `{"$record": {...}}` | a Record with a key that starts with `$` |
//! | `{"$table": {"columns": [...], "rows": [[...], ...]}}` | a Table |
//! | `{"$matrix": {"nrow": n, "ncol": m, "data": [...], "row_names": [...]?, "col_names": [...]?}}` | a Matrix, row-major |
//! | `{"$opaque": {"type": "Stream", "text": "..."}}` | a value with no wire form (out only) |
//!
//! Decoding is strict: an object whose keys start with `$` must be exactly
//! one known tag, so a typing mistake is an error rather than a record.

use bl_core::matrix::Matrix;
use bl_core::value::{RecordMap, Table, Value};
use serde_json::{json, Map, Value as Json};

/// A value as JSON.
pub fn encode(value: &Value) -> Json {
    match value {
        Value::Nil => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(n) => json!(n),
        Value::Float(f) => encode_float(*f),
        Value::Str(s) => Json::String(s.clone()),
        Value::List(items) => Json::Array(items.iter().map(encode).collect()),
        Value::Record(fields) => {
            let object = encode_fields(fields);
            if fields.keys().any(|key| key.starts_with('$')) {
                tagged("$record", Json::Object(object))
            } else {
                Json::Object(object)
            }
        }
        Value::Map(fields) => tagged("$map", Json::Object(encode_fields(fields))),
        Value::DNA(seq) => tagged("$dna", Json::String(seq.data.clone())),
        Value::RNA(seq) => tagged("$rna", Json::String(seq.data.clone())),
        Value::Protein(seq) => tagged("$protein", Json::String(seq.data.clone())),
        Value::Set(items) => tagged("$set", Json::Array(items.iter().map(encode).collect())),
        Value::Tuple(items) => tagged("$tuple", Json::Array(items.iter().map(encode).collect())),
        Value::Table(table) => tagged(
            "$table",
            json!({
                "columns": table.columns,
                "rows": table.rows.iter()
                    .map(|row| Json::Array(row.iter().map(encode).collect()))
                    .collect::<Vec<_>>(),
            }),
        ),
        Value::Matrix(matrix) => {
            let mut object = Map::new();
            object.insert("nrow".into(), json!(matrix.nrow));
            object.insert("ncol".into(), json!(matrix.ncol));
            object.insert(
                "data".into(),
                Json::Array(matrix.data.iter().map(|x| encode_float(*x)).collect()),
            );
            if let Some(names) = &matrix.row_names {
                object.insert("row_names".into(), json!(names));
            }
            if let Some(names) = &matrix.col_names {
                object.insert("col_names".into(), json!(names));
            }
            tagged("$matrix", Json::Object(object))
        }
        other => tagged(
            "$opaque",
            json!({"type": other.type_of().to_string(), "text": format!("{other}")}),
        ),
    }
}

/// A value from JSON, or what is wrong with the JSON.
pub fn decode(json: &Json) -> Result<Value, String> {
    Ok(match json {
        Json::Null => Value::Nil,
        Json::Bool(b) => Value::Bool(*b),
        // serde_json keeps an integer above i64::MAX as a u64; it used to
        // become a Float without a word. An integer past u64 is a float to
        // serde_json already, which `check_integers` catches in the text.
        Json::Number(n) if n.is_u64() && n.as_i64().is_none() => {
            return Err(integer_out_of_range(&n.to_string()));
        }
        Json::Number(n) => match n.as_i64() {
            Some(i) if !n.is_f64() => Value::Int(i),
            _ => Value::Float(
                n.as_f64()
                    .ok_or_else(|| format!("the number {n} is out of range"))?,
            ),
        },
        Json::String(s) => Value::Str(s.clone()),
        Json::Array(items) => Value::List(decode_all(items)?.into()),
        Json::Object(object) => {
            if !object.keys().any(|key| key.starts_with('$')) {
                return Ok(Value::Record(decode_fields(object)?.into()));
            }
            let mut entries = object.iter();
            let (Some((tag, body)), None) = (entries.next(), entries.next()) else {
                return Err(format!(
                    "an object with a key that starts with '$' is a tag and has only that key; got {}",
                    keys(object)
                ));
            };
            decode_tagged(tag, body)?
        }
    })
}

fn integer_out_of_range(text: &str) -> String {
    format!(
        "the integer {text} is out of range for an Int (-2^63 to 2^63 - 1); send a float or a string"
    )
}

/// Refuses JSON text holding an integer literal outside i64. serde_json
/// reads one past u64 as a float, so only the text can tell `2e19` (a float)
/// from `20000000000000000000` (an integer that does not fit).
pub fn check_integers(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut start = None;
    for (index, &byte) in bytes.iter().chain(std::iter::once(&b' ')).enumerate() {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        let in_number =
            byte == b'-' || byte == b'+' || byte == b'.' || byte.is_ascii_alphanumeric();
        match (start, in_number) {
            (None, true) => start = Some(index),
            (Some(from), false) => {
                let token = &text[from..index];
                let integer = token.bytes().all(|b| b == b'-' || b.is_ascii_digit())
                    && token.bytes().any(|b| b.is_ascii_digit());
                if integer && token.parse::<i64>().is_err() {
                    return Err(integer_out_of_range(token));
                }
                start = None;
            }
            _ => {}
        }
        if byte == b'"' {
            in_string = true;
        }
    }
    Ok(())
}

fn decode_tagged(tag: &str, body: &Json) -> Result<Value, String> {
    let text = |what: &str| {
        body.as_str()
            .map(String::from)
            .ok_or_else(|| format!("{tag} holds {what} as a string"))
    };
    let array = || {
        body.as_array()
            .ok_or_else(|| format!("{tag} holds an array"))
    };
    let object = || {
        body.as_object()
            .ok_or_else(|| format!("{tag} holds an object"))
    };
    Ok(match tag {
        "$float" => match body.as_str() {
            Some("NaN") => Value::Float(f64::NAN),
            Some("Infinity") => Value::Float(f64::INFINITY),
            Some("-Infinity") => Value::Float(f64::NEG_INFINITY),
            _ => return Err("$float is \"NaN\", \"Infinity\" or \"-Infinity\"".into()),
        },
        "$dna" | "$rna" | "$protein" => {
            let letters = text(if tag == "$protein" {
                "the residues"
            } else {
                "the bases"
            })?;
            bl_embed::sequence(&tag[1..], &letters).map_err(|e| format!("{tag}: {}", e.message))?
        }
        "$set" => {
            let mut items: Vec<Value> = Vec::new();
            for item in decode_all(array()?)? {
                if !items.contains(&item) {
                    items.push(item);
                }
            }
            Value::Set(items)
        }
        "$tuple" => Value::Tuple(decode_all(array()?)?),
        "$map" => Value::Map(decode_fields(object()?)?.into()),
        "$record" => Value::Record(decode_fields(object()?)?.into()),
        "$table" => {
            let table = object()?;
            let columns: Vec<String> = table
                .get("columns")
                .and_then(Json::as_array)
                .ok_or("$table has a \"columns\" array")?
                .iter()
                .map(|c| {
                    c.as_str()
                        .map(String::from)
                        .ok_or("a column name is a string")
                })
                .collect::<Result<_, _>>()?;
            let mut rows = Vec::new();
            for (i, row) in table
                .get("rows")
                .and_then(Json::as_array)
                .ok_or("$table has a \"rows\" array")?
                .iter()
                .enumerate()
            {
                let row = decode_all(row.as_array().ok_or("each row is an array")?)?;
                if row.len() != columns.len() {
                    return Err(format!(
                        "$table row {i} has {} values for {} columns",
                        row.len(),
                        columns.len()
                    ));
                }
                rows.push(row);
            }
            Value::Table(Table::new(columns, rows))
        }
        "$matrix" => {
            let matrix = object()?;
            let size = |key: &str| {
                matrix
                    .get(key)
                    .and_then(Json::as_u64)
                    .map(|n| n as usize)
                    .ok_or(format!("$matrix has a whole number \"{key}\""))
            };
            let data: Vec<f64> = matrix
                .get("data")
                .and_then(Json::as_array)
                .ok_or("$matrix has a \"data\" array")?
                .iter()
                .map(|x| match decode(x)? {
                    Value::Int(n) => Ok(n as f64),
                    Value::Float(f) => Ok(f),
                    _ => Err("$matrix data are numbers".to_string()),
                })
                .collect::<Result<_, _>>()?;
            let mut built = Matrix::new(data, size("nrow")?, size("ncol")?)?;
            let names = |key: &str| -> Result<Option<Vec<String>>, String> {
                matrix
                    .get(key)
                    .map(|v| {
                        serde_json::from_value(v.clone())
                            .map_err(|_| format!("$matrix {key} is an array of strings"))
                    })
                    .transpose()
            };
            built.row_names = names("row_names")?;
            built.col_names = names("col_names")?;
            Value::Matrix(built.into())
        }
        "$opaque" => return Err("an $opaque value has no wire form and cannot be sent back".into()),
        other => return Err(format!("unknown tag '{other}'")),
    })
}

fn encode_float(f: f64) -> Json {
    if f.is_nan() {
        tagged("$float", json!("NaN"))
    } else if f.is_infinite() {
        tagged(
            "$float",
            json!(if f > 0.0 { "Infinity" } else { "-Infinity" }),
        )
    } else {
        // serde_json writes a whole f64 as 3.0, so it reads back as a Float.
        json!(f)
    }
}

fn encode_fields(fields: &RecordMap) -> Map<String, Json> {
    fields.iter().map(|(k, v)| (k.clone(), encode(v))).collect()
}

fn decode_fields(object: &Map<String, Json>) -> Result<RecordMap, String> {
    object
        .iter()
        .map(|(k, v)| Ok((k.clone(), decode(v)?)))
        .collect()
}

fn decode_all(items: &[Json]) -> Result<Vec<Value>, String> {
    items.iter().map(decode).collect()
}

fn tagged(tag: &str, body: Json) -> Json {
    let mut object = Map::new();
    object.insert(tag.into(), body);
    Json::Object(object)
}

fn keys(object: &Map<String, Json>) -> String {
    object.keys().cloned().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(text: &str) {
        let json: Json = serde_json::from_str(text).unwrap();
        let value = decode(&json).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(encode(&value), json, "{text}");
    }

    #[test]
    fn plain_values_are_plain_json() {
        for text in [
            "null",
            "true",
            "3",
            "-7",
            "3.0",
            "0.5",
            r#""TP53""#,
            "[1,2.5,\"x\",null]",
            r#"{"gene":"TP53","count":12,"nested":{"a":[1]}}"#,
        ] {
            round_trip(text);
        }
    }

    #[test]
    fn an_int_and_a_whole_float_stay_apart() {
        assert!(matches!(decode(&json!(3)).unwrap(), Value::Int(3)));
        let whole: Json = serde_json::from_str("3.0").unwrap();
        assert!(matches!(decode(&whole).unwrap(), Value::Float(f) if f == 3.0));
        assert_eq!(encode(&Value::Float(3.0)).to_string(), "3.0");
    }

    #[test]
    fn tagged_values_round_trip() {
        for text in [
            r#"{"$float":"NaN"}"#,
            r#"{"$float":"-Infinity"}"#,
            r#"{"$dna":"ACGT"}"#,
            r#"{"$rna":"ACGU"}"#,
            r#"{"$protein":"MEEP"}"#,
            r#"{"$set":[1,2,3]}"#,
            r#"{"$tuple":[1,"a"]}"#,
            r#"{"$map":{"a":1}}"#,
            r#"{"$record":{"$id":1,"name":"x"}}"#,
            r#"{"$table":{"columns":["gene","n"],"rows":[["TP53",1],["MYC",2]]}}"#,
            r#"{"$matrix":{"nrow":2,"ncol":2,"data":[1.0,2.0,3.0,{"$float":"NaN"}],"row_names":["a","b"]}}"#,
        ] {
            round_trip(text);
        }
    }

    #[test]
    fn sequences_are_made_as_the_engine_makes_them() {
        let made = decode(&json!({"$dna": "acgt"})).unwrap();
        assert_eq!(encode(&made), json!({"$dna": "ACGT"}));
    }

    #[test]
    fn malformed_tags_are_errors() {
        for (text, says) in [
            (r#"{"$dna":"ACGT","extra":1}"#, "only that key"),
            (r#"{"$dan":"ACGT"}"#, "unknown tag '$dan'"),
            (r#"{"$dna":5}"#, "as a string"),
            (r#"{"$dna":"ACGZ"}"#, "invalid DNA base 'Z'"),
            (r#"{"$rna":"ACGT"}"#, "invalid RNA base 'T'"),
            (r#"{"$float":"nan"}"#, "NaN"),
            (
                r#"{"$table":{"columns":["a"],"rows":[[1,2]]}}"#,
                "2 values for 1 columns",
            ),
            (r#"{"$matrix":{"nrow":2,"ncol":2,"data":[1.0]}}"#, ""),
            (
                r#"{"$opaque":{"type":"Stream","text":""}}"#,
                "cannot be sent back",
            ),
        ] {
            let error = decode(&serde_json::from_str(text).unwrap()).unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
    }

    #[test]
    fn values_without_a_wire_form_go_out_opaque() {
        let encoded = encode(&Value::Range {
            start: 1,
            end: 4,
            inclusive: false,
        });
        assert_eq!(encoded["$opaque"]["type"], "Range", "{encoded}");
    }

    #[test]
    fn integers_past_i64_are_errors_not_floats() {
        // 2^63 and u64::MAX: serde_json keeps them as u64.
        for text in ["9223372036854775808", "[1, 18446744073709551615]"] {
            let error = decode(&serde_json::from_str(text).unwrap()).unwrap_err();
            assert!(error.contains("out of range for an Int"), "{text}: {error}");
            assert!(check_integers(text).is_err(), "{text}");
        }
        // 2^64 and beyond are floats to serde_json; the text says otherwise.
        for text in [
            "18446744073709551616",
            "-9223372036854775809",
            r#"{"a": [100000000000000000000000]}"#,
        ] {
            let error = check_integers(text).unwrap_err();
            assert!(error.contains("out of range for an Int"), "{text}: {error}");
        }
        // The ends of the range, floats, and digits inside strings are fine.
        for text in [
            "9223372036854775807",
            "-9223372036854775808",
            "1.8446744073709552e19",
            "1e300",
            r#"["99999999999999999999999", "a\"9999999999999999999999"]"#,
            r#"{"$float":"NaN"}"#,
            "[true, null, -0, 0.5]",
        ] {
            assert!(check_integers(text).is_ok(), "{text}");
        }
        assert!(matches!(
            decode(&serde_json::from_str("-9223372036854775808").unwrap()).unwrap(),
            Value::Int(i64::MIN)
        ));
    }
}
