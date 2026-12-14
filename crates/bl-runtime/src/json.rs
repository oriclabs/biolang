use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};
#[cfg(feature = "files")]
use std::io::{Read, Write};

/// Convert a serde_json::Value to a BioLang Value.
pub fn json_to_value(j: serde_json::Value) -> Value {
    match j {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else if let Some(f) = n.as_f64() {
                Value::Float(f)
            } else {
                Value::Nil
            }
        }
        serde_json::Value::String(s) => Value::Str(s),
        serde_json::Value::Array(arr) => Value::List(
            arr.into_iter()
                .map(json_to_value)
                .collect::<Vec<_>>()
                .into(),
        ),
        serde_json::Value::Object(map) => {
            let record: RecordMap = map
                .into_iter()
                .map(|(k, v)| (k, json_to_value(v)))
                .collect();
            Value::Record((record).into())
        }
    }
}

/// Convert a BioLang Value to a serde_json::Value.
pub fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Nil => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Int(n) => serde_json::json!(*n),
        Value::Float(f) => serde_json::json!(*f),
        Value::Str(s) => serde_json::Value::String(s.clone()),
        Value::List(items) => serde_json::Value::Array(items.iter().map(value_to_json).collect()),
        Value::Map(map) | Value::Record(map) => {
            let obj: serde_json::Map<String, serde_json::Value> = map
                .iter()
                .map(|(k, v)| (k.clone(), value_to_json(v)))
                .collect();
            serde_json::Value::Object(obj)
        }
        Value::DNA(seq) => serde_json::Value::String(seq.data.clone()),
        Value::RNA(seq) => serde_json::Value::String(seq.data.clone()),
        Value::Protein(seq) => serde_json::Value::String(seq.data.clone()),
        Value::Table(t) => {
            let rows: Vec<serde_json::Value> = t
                .rows
                .iter()
                .map(|row| {
                    let obj: serde_json::Map<String, serde_json::Value> = t
                        .columns
                        .iter()
                        .zip(row.iter())
                        .map(|(col, val)| (col.clone(), value_to_json(val)))
                        .collect();
                    serde_json::Value::Object(obj)
                })
                .collect();
            serde_json::Value::Array(rows)
        }
        Value::Matrix(_) | Value::SparseMatrix(_) | Value::Set(_) | Value::Quality(_) => {
            numbers_to_json(v)
        }
        _ => serde_json::Value::String(format!("{v}")),
    }
}

/// A matrix, set or quality string as JSON, as `write_json` writes it. Their
/// display text rounds a matrix to four digits and is only for reading.
pub fn numbers_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Matrix(m) => (0..m.nrow)
            .map(|row| serde_json::json!(m.row(row)))
            .collect(),
        Value::SparseMatrix(m) => serde_json::json!({
            "format": "csr",
            "rows": m.nrow,
            "columns": m.ncol,
            "indptr": m.indptr,
            "indices": m.indices,
            "data": m.data,
        }),
        Value::Set(items) => items.iter().map(value_to_json).collect(),
        Value::Quality(scores) => serde_json::json!(scores),
        other => value_to_json(other),
    }
}

/// Returns the list of (name, arity) for all JSON builtins.
pub fn json_builtin_list() -> Vec<(&'static str, Arity)> {
    let mut builtins = vec![
        ("json_parse", Arity::Exact(1)),
        ("json_stringify", Arity::Exact(1)),
        ("json_pretty", Arity::Exact(1)),
        ("json_keys", Arity::Exact(1)),
    ];
    #[cfg(feature = "files")]
    {
        builtins.push(("read_json", Arity::Exact(1)));
        builtins.push(("write_json", Arity::Exact(2)));
    }
    builtins
}

/// Check if a name is a known JSON builtin.
pub fn is_json_builtin(name: &str) -> bool {
    match name {
        "json_parse" | "json_stringify" | "json_pretty" | "json_keys" => true,
        #[cfg(feature = "files")]
        "read_json" | "write_json" => true,
        _ => false,
    }
}

/// Execute a JSON builtin by name.
pub fn call_json_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "json_parse" => builtin_json_parse(args),
        "json_stringify" => builtin_json_stringify(args),
        "json_pretty" => builtin_json_pretty(args),
        "json_keys" => builtin_json_keys(args),
        #[cfg(feature = "files")]
        "read_json" => builtin_read_json(args),
        #[cfg(feature = "files")]
        "write_json" => builtin_write_json(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown json builtin '{name}'"),
            None,
        )),
    }
}

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_json_parse(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "json_parse")?;
    let json: serde_json::Value = serde_json::from_str(s).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("json_parse() invalid JSON: {e}"),
            None,
        )
    })?;
    Ok(json_to_value(json))
}

fn builtin_json_stringify(args: Vec<Value>) -> Result<Value> {
    let json = value_to_json(&args[0]);
    let s = serde_json::to_string_pretty(&json).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("json_stringify() serialization error: {e}"),
            None,
        )
    })?;
    Ok(Value::Str(s))
}

/// Whether a file is compressed, by its name.
#[cfg(feature = "files")]
fn compressed(path: &str) -> bool {
    path.ends_with(".gz") || path.ends_with(".bgz")
}

/// Everything a decompressor gives. The size of the compressed file says little
/// about it, so there must be memory for each piece.
#[cfg(feature = "files")]
fn read_all(
    mut reader: impl Read,
    failed: impl Fn(std::io::Error) -> BioLangError,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut piece = vec![0; 256 * 1024];
    loop {
        let count = reader.read(&mut piece).map_err(&failed)?;
        if count == 0 {
            return Ok(bytes);
        }
        bl_core::memory::room_for(&mut bytes, count, "what read_json() decompressed")?;
        bytes.extend_from_slice(&piece[..count]);
    }
}

#[cfg(feature = "files")]
fn builtin_read_json(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "read_json")?;
    bl_core::memory::ensure_file(path, "read_json()")?;
    let failed = |e: std::io::Error| {
        BioLangError::runtime(ErrorKind::IOError, format!("read_json() failed: {e}"), None)
    };
    let content = if compressed(path) {
        let file = bl_core::disk::File::open(path).map_err(failed)?;
        let reader = flate2::read::MultiGzDecoder::new(std::io::BufReader::new(file));
        let bytes = read_all(reader, failed)?;
        String::from_utf8(bytes)
            .map_err(|e| failed(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?
    } else {
        bl_core::disk::read_to_string(path).map_err(failed)?
    };
    let json: serde_json::Value = serde_json::from_str(&content).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("read_json() invalid JSON: {e}"),
            None,
        )
    })?;
    Ok(json_to_value(json))
}

#[cfg(feature = "files")]
fn builtin_write_json(args: Vec<Value>) -> Result<Value> {
    let json = value_to_json(&args[0]);
    let path = require_str(&args[1], "write_json")?;
    let content = serde_json::to_string_pretty(&json).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("write_json() serialization error: {e}"),
            None,
        )
    })?;
    let write = || -> std::io::Result<()> {
        if !compressed(path) {
            return bl_core::disk::write(path, &content);
        }
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(content.as_bytes())?;
        bl_core::disk::write(path, encoder.finish()?)
    };
    write().map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("write_json() failed: {e}"),
            None,
        )
    })?;
    Ok(Value::Nil)
}

fn builtin_json_pretty(args: Vec<Value>) -> Result<Value> {
    let json = match &args[0] {
        Value::Str(s) => serde_json::from_str(s).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                format!("json_pretty() invalid JSON: {e}"),
                None,
            )
        })?,
        value => value_to_json(value),
    };
    let pretty = serde_json::to_string_pretty(&json).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("json_pretty() error: {e}"),
            None,
        )
    })?;
    Ok(Value::Str(pretty))
}

fn builtin_json_keys(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Record(map) | Value::Map(map) => {
            let keys: Vec<Value> = map.keys().map(|k| Value::Str(k.clone())).collect();
            Ok(Value::List((keys).into()))
        }
        Value::Str(s) => {
            let json: serde_json::Value = serde_json::from_str(s).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("json_keys() invalid JSON: {e}"),
                    None,
                )
            })?;
            match json {
                serde_json::Value::Object(map) => {
                    let keys: Vec<Value> = map.keys().map(|k| Value::Str(k.clone())).collect();
                    Ok(Value::List((keys).into()))
                }
                _ => Err(BioLangError::type_error(
                    "json_keys() requires a JSON object string",
                    None,
                )),
            }
        }
        other => Err(BioLangError::type_error(
            format!(
                "json_keys() requires Record/Map/Str, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}
