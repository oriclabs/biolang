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
//! | `{"$table": {"columns": [...], "rows": [[...], ...], "meta": {...}?}}` | a Table; `meta` is its variable dictionary, there when it has one (see `TableMeta::to_value`) |
//! | `{"$matrix": {"nrow": n, "ncol": m, "data": [...], "row_names": [...]?, "col_names": [...]?, "levels": {"factor": ["reference", ...]}?}}` | a Matrix, row-major; a design keeps the categories of its factors in `levels` |
//!
//! A value with none of these forms (a Variant, an Interval, a Stream, a
//! function...) goes out as a handle: the session keeps the value, and the
//! JSON names it, with what it is for showing:
//!
//! ```json
//! {"$handle": 1, "type": "Variant", "text": "chr1:100 A>G", "fields": {"chrom": "chr1", ...}}
//! ```
//!
//! `fields` is there when the value has fields (as `to_record` gives them);
//! inside it, a value with no wire form is shown by its own fields, or as
//! text. Sending `{"$handle": 1}` back (the other keys may come along, and
//! are ignored) gives the session's value itself. Handles are numbered from
//! 1 in each session, and last until `bl_handle_release` or the session
//! closes.
//!
//! Decoding is strict: an object whose keys start with `$` must be exactly
//! one known tag, so a typing mistake is an error rather than a record.
//!
//! Both directions stream: decoding reads the JSON text straight into
//! BioLang values, and encoding writes the text straight from them, so a
//! large value is never held twice over as a JSON tree.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::io::Write;

use bl_core::matrix::Matrix;
use bl_core::memory;
use bl_core::value::{RecordMap, Table, Value};
use serde::de::{
    self, DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor,
};
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde::Serialize;
use serde_json::Value as Json;

use bl_embed::Failure;

/// The values a session has sent out by handle.
#[derive(Default)]
pub struct Handles {
    last: u64,
    values: HashMap<u64, Value>,
}

impl Handles {
    /// Keeps a value and returns its handle.
    pub fn keep(&mut self, value: Value) -> u64 {
        self.last += 1;
        self.values.insert(self.last, value);
        self.last
    }

    pub fn get(&self, handle: u64) -> Option<&Value> {
        self.values.get(&handle)
    }

    /// Forgets a handle; false when there was none.
    pub fn release(&mut self, handle: u64) -> bool {
        self.values.remove(&handle).is_some()
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

// ── Encoding ───────────────────────────────────────────────────────────

/// A value as JSON text. Values without a wire form are kept in `handles`.
/// The error is a `MemoryError`: there is no room for the text.
pub fn to_text(value: &Value, handles: &mut Handles) -> Result<String, Failure> {
    let cell = RefCell::new(handles);
    let mut out = JsonText::default();
    write_value(&mut out, value, &cell)?;
    Ok(out.into_string())
}

/// A successful result, `{"ok": true, "value": ..., "output": ...}`, as text.
pub fn reply(value: &Value, output: &str, handles: &mut Handles) -> Result<String, Failure> {
    let cell = RefCell::new(handles);
    let mut out = JsonText::default();
    out.0.extend_from_slice(b"{\"ok\":true,\"value\":");
    write_value(&mut out, value, &cell)?;
    out.write_all(b",\"output\":").map_err(no_room)?;
    serde_json::to_writer(&mut out, output).map_err(no_room)?;
    // The second byte is for the NUL a C string ends with.
    out.write_all(b"} ").map_err(no_room)?;
    out.0.pop();
    Ok(out.into_string())
}

/// JSON text being written, which is an error when memory runs short.
#[derive(Default)]
struct JsonText(Vec<u8>);

impl Write for JsonText {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        memory::room_for(&mut self.0, bytes.len(), "the result as JSON")
            .map_err(|e| std::io::Error::other(e.message))?;
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl JsonText {
    fn into_string(self) -> String {
        String::from_utf8(self.0).expect("serde_json writes UTF-8")
    }
}

/// Writing into memory fails only for want of it, and for a map key that is
/// not a string, which a BioLang value never has.
fn no_room(error: impl std::fmt::Display) -> Failure {
    Failure::new("MemoryError", error.to_string())
}

fn write_value(
    out: &mut JsonText,
    value: &Value,
    handles: &RefCell<&mut Handles>,
) -> Result<(), Failure> {
    let wire = Wire {
        value,
        handles,
        display: false,
    };
    serde_json::to_writer(out, &wire).map_err(no_room)
}

/// A value as a JSON tree, keeping no handles: for tests and small values.
pub fn encode(value: &Value) -> Json {
    let text = to_text(value, &mut Handles::default()).expect("there is memory for a small value");
    serde_json::from_str(&text).expect("the wire text is JSON")
}

struct Wire<'a, 'h> {
    value: &'a Value,
    handles: &'a RefCell<&'h mut Handles>,
    /// Inside a handle's `fields`: values without a wire form are shown,
    /// not kept.
    display: bool,
}

impl<'a, 'h> Wire<'a, 'h> {
    fn child<'b>(&'b self, value: &'b Value) -> Wire<'b, 'h>
    where
        'a: 'b,
    {
        Wire {
            value,
            handles: self.handles,
            display: self.display,
        }
    }
}

struct Tagged<T>(&'static str, T);

impl<T: Serialize> Serialize for Tagged<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(1))?;
        map.serialize_entry(self.0, &self.1)?;
        map.end()
    }
}

struct Items<'a, 'h> {
    items: &'a [Value],
    parent: &'a Wire<'a, 'h>,
}

impl Serialize for Items<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.items.len()))?;
        for item in self.items {
            seq.serialize_element(&self.parent.child(item))?;
        }
        seq.end()
    }
}

struct Fields<'a, 'h> {
    fields: &'a RecordMap,
    parent: &'a Wire<'a, 'h>,
}

impl Serialize for Fields<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.fields.len()))?;
        for (key, value) in self.fields {
            map.serialize_entry(key, &self.parent.child(value))?;
        }
        map.end()
    }
}

struct Rows<'a, 'h> {
    rows: &'a [Vec<Value>],
    parent: &'a Wire<'a, 'h>,
}

impl Serialize for Rows<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.rows.len()))?;
        for row in self.rows {
            seq.serialize_element(&Items {
                items: row,
                parent: self.parent,
            })?;
        }
        seq.end()
    }
}

struct TableBody<'a, 'h> {
    table: &'a Table,
    parent: &'a Wire<'a, 'h>,
}

impl Serialize for TableBody<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // The variable dictionary (labels, missing codes, measures) rides
        // along, so a host that hands the table back keeps it.
        let meta = self
            .table
            .meta
            .as_ref()
            .filter(|meta| !meta.is_empty())
            .map(|meta| meta.to_value());
        let mut map = s.serialize_map(Some(if meta.is_some() { 3 } else { 2 }))?;
        map.serialize_entry("columns", &self.table.columns)?;
        map.serialize_entry(
            "rows",
            &Rows {
                rows: &self.table.rows,
                parent: self.parent,
            },
        )?;
        if let Some(meta) = &meta {
            map.serialize_entry("meta", &self.parent.child(meta))?;
        }
        map.end()
    }
}

struct Float(f64);

impl Serialize for Float {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let f = self.0;
        if f.is_nan() {
            Tagged("$float", "NaN").serialize(s)
        } else if f.is_infinite() {
            Tagged("$float", if f > 0.0 { "Infinity" } else { "-Infinity" }).serialize(s)
        } else {
            // serde_json writes a whole f64 as 3.0, so it reads back as a Float.
            s.serialize_f64(f)
        }
    }
}

struct Floats<'a>(&'a [f64]);

impl Serialize for Floats<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.0.len()))?;
        for &x in self.0 {
            seq.serialize_element(&Float(x))?;
        }
        seq.end()
    }
}

/// The categories of each factor of a design, in the design's order.
struct Levels<'a>(&'a [(String, Vec<String>)]);

impl Serialize for Levels<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(
            self.0
                .iter()
                .map(|(factor, categories)| (factor, categories)),
        )
    }
}

struct LevelsSeed;

impl<'de> DeserializeSeed<'de> for LevelsSeed {
    type Value = Vec<(String, Vec<String>)>;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Self::Value, D::Error> {
        reader.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for LevelsSeed {
    type Value = Vec<(String, Vec<String>)>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("$matrix levels to hold an array of strings for each factor")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut levels = Vec::new();
        while let Some(factor) = map.next_entry::<String, Vec<String>>()? {
            levels.push(factor);
        }
        Ok(levels)
    }
}

struct MatrixBody<'a>(&'a Matrix);

impl Serialize for MatrixBody<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let m = self.0;
        let mut map = s.serialize_map(None)?;
        map.serialize_entry("nrow", &m.nrow)?;
        map.serialize_entry("ncol", &m.ncol)?;
        map.serialize_entry("data", &Floats(&m.data))?;
        if let Some(names) = &m.row_names {
            map.serialize_entry("row_names", names)?;
        }
        if let Some(names) = &m.col_names {
            map.serialize_entry("col_names", names)?;
        }
        if let Some(levels) = m.levels.as_ref().filter(|levels| !levels.is_empty()) {
            map.serialize_entry("levels", &Levels(levels))?;
        }
        map.end()
    }
}

impl Serialize for Wire<'_, '_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.value {
            Value::Nil => s.serialize_unit(),
            Value::Bool(b) => s.serialize_bool(*b),
            Value::Int(n) => s.serialize_i64(*n),
            Value::Float(f) => Float(*f).serialize(s),
            Value::Str(text) => s.serialize_str(text),
            Value::List(items) => Items {
                items,
                parent: self,
            }
            .serialize(s),
            Value::Record(fields) => {
                let body = Fields {
                    fields,
                    parent: self,
                };
                if fields.keys().any(|key| key.starts_with('$')) {
                    Tagged("$record", body).serialize(s)
                } else {
                    body.serialize(s)
                }
            }
            Value::Map(fields) => Tagged(
                "$map",
                Fields {
                    fields,
                    parent: self,
                },
            )
            .serialize(s),
            Value::DNA(seq) => Tagged("$dna", &seq.data).serialize(s),
            Value::RNA(seq) => Tagged("$rna", &seq.data).serialize(s),
            Value::Protein(seq) => Tagged("$protein", &seq.data).serialize(s),
            Value::Set(items) => Tagged(
                "$set",
                Items {
                    items,
                    parent: self,
                },
            )
            .serialize(s),
            Value::Tuple(items) => Tagged(
                "$tuple",
                Items {
                    items,
                    parent: self,
                },
            )
            .serialize(s),
            Value::Table(table) => Tagged(
                "$table",
                TableBody {
                    table,
                    parent: self,
                },
            )
            .serialize(s),
            Value::Matrix(matrix) => Tagged("$matrix", MatrixBody(matrix)).serialize(s),
            other => {
                // A sparse matrix's fields are all of its data: too much to
                // send along for showing.
                let fields = match other {
                    Value::SparseMatrix(_) => None,
                    other => bl_runtime::value_fields::to_record(other),
                };
                if self.display {
                    return match &fields {
                        Some(fields) => Fields {
                            fields,
                            parent: self,
                        }
                        .serialize(s),
                        None => s.serialize_str(&other.to_string()),
                    };
                }
                let handle = self.handles.borrow_mut().keep(other.clone());
                let shown = Wire {
                    value: &Value::Nil,
                    handles: self.handles,
                    display: true,
                };
                let mut map = s.serialize_map(None)?;
                map.serialize_entry("$handle", &handle)?;
                map.serialize_entry("type", &other.type_of().to_string())?;
                map.serialize_entry("text", &other.to_string())?;
                if let Some(fields) = &fields {
                    map.serialize_entry(
                        "fields",
                        &Fields {
                            fields,
                            parent: &shown,
                        },
                    )?;
                }
                map.end()
            }
        }
    }
}

// ── Decoding ───────────────────────────────────────────────────────────

/// A value from JSON text, resolving handles from `handles`, or what is
/// wrong with the text.
pub fn decode_text(text: &str, handles: &Handles) -> Result<Value, String> {
    let value = decode_str(text, handles)?;
    check_integers(text)?;
    Ok(value)
}

/// A value from a JSON tree, with no handles: for tests and small values.
pub fn decode(json: &Json) -> Result<Value, String> {
    decode_str(&json.to_string(), &Handles::default())
}

fn decode_str(text: &str, handles: &Handles) -> Result<Value, String> {
    let mut reader = serde_json::Deserializer::from_str(text);
    let value = Seed { handles }
        .deserialize(&mut reader)
        .and_then(|value| reader.end().map(|()| value));
    value.map_err(|error| match error.classify() {
        // A wire error, said without serde_json's position.
        serde_json::error::Category::Data => {
            let text = error.to_string();
            match text.rsplit_once(" at line ") {
                Some((message, _)) => message.to_string(),
                None => text,
            }
        }
        _ => format!("not JSON: {error}"),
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
                let digits = token.strip_prefix('-').unwrap_or(token);
                let integer = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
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

/// Reads one wire value.
#[derive(Clone, Copy)]
struct Seed<'h> {
    handles: &'h Handles,
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Value, D::Error> {
        reader.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a wire value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Nil)
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Nil)
    }

    fn visit_bool<E: de::Error>(self, b: bool) -> Result<Value, E> {
        Ok(Value::Bool(b))
    }

    fn visit_i64<E: de::Error>(self, n: i64) -> Result<Value, E> {
        Ok(Value::Int(n))
    }

    // serde_json gives an integer above i64::MAX as a u64; it used to become
    // a Float without a word. An integer past u64 is a float to serde_json
    // already, which `check_integers` catches in the text.
    fn visit_u64<E: de::Error>(self, n: u64) -> Result<Value, E> {
        i64::try_from(n)
            .map(Value::Int)
            .map_err(|_| E::custom(integer_out_of_range(&n.to_string())))
    }

    fn visit_f64<E: de::Error>(self, f: f64) -> Result<Value, E> {
        Ok(Value::Float(f))
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Value, E> {
        Ok(Value::Str(text.to_owned()))
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Value, E> {
        Ok(Value::Str(text))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Value, A::Error> {
        Ok(Value::List(ItemsSeed(self).visit_seq(seq)?.into()))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut fields = RecordMap::new();
        let mut handle = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == "$handle" {
                handle = Some(map.next_value::<u64>()?);
            } else if key.starts_with('$') {
                if handle.is_some() || !fields.is_empty() {
                    let mut keys: Vec<&str> = fields.keys().map(String::as_str).collect();
                    if handle.is_some() {
                        keys.push("$handle");
                    }
                    keys.push(&key);
                    return Err(only_key(&keys.join(", ")));
                }
                let value = self.tagged(&key, &mut map)?;
                if let Some(extra) = map.next_key::<String>()? {
                    return Err(only_key(&format!("{key}, {extra}")));
                }
                return Ok(value);
            } else if handle.is_some() {
                // What came out with the handle, for showing: not needed.
                map.next_value::<IgnoredAny>()?;
            } else {
                let value = map.next_value_seed(self)?;
                fields.insert(key, value);
            }
        }
        match handle {
            Some(id) => self.handles.get(id).cloned().ok_or_else(|| {
                A::Error::custom(format!(
                    "there is no value with handle {id} in this session; \
                     it was released, or came from another session"
                ))
            }),
            None => Ok(Value::Record(fields.into())),
        }
    }
}

fn only_key<E: de::Error>(keys: &str) -> E {
    E::custom(format!(
        "an object with a key that starts with '$' is a tag and has only that key; got {keys}"
    ))
}

impl Seed<'_> {
    fn tagged<'de, A: MapAccess<'de>>(self, tag: &str, map: &mut A) -> Result<Value, A::Error> {
        Ok(match tag {
            "$float" => match map
                .next_value_seed(Text("$float to hold its value"))?
                .as_str()
            {
                "NaN" => Value::Float(f64::NAN),
                "Infinity" => Value::Float(f64::INFINITY),
                "-Infinity" => Value::Float(f64::NEG_INFINITY),
                _ => {
                    return Err(A::Error::custom(
                        "$float is \"NaN\", \"Infinity\" or \"-Infinity\"",
                    ))
                }
            },
            "$dna" | "$rna" | "$protein" => {
                let letters = map.next_value_seed(Text(if tag == "$protein" {
                    "$protein to hold the residues"
                } else {
                    "a sequence tag to hold the bases"
                }))?;
                bl_embed::sequence(&tag[1..], &letters)
                    .map_err(|e| A::Error::custom(format!("{tag}: {}", e.message)))?
            }
            "$set" => {
                let mut items: Vec<Value> = Vec::new();
                for item in map.next_value_seed(ItemsSeed(self))? {
                    if !items.contains(&item) {
                        items.push(item);
                    }
                }
                Value::Set(items)
            }
            "$tuple" => Value::Tuple(map.next_value_seed(ItemsSeed(self))?),
            "$map" => Value::Map(map.next_value_seed(FieldsSeed(self))?.into()),
            "$record" => Value::Record(map.next_value_seed(FieldsSeed(self))?.into()),
            "$table" => map.next_value_seed(TableSeed(self))?,
            "$matrix" => map.next_value_seed(MatrixSeed(self))?,
            "$opaque" => {
                return Err(A::Error::custom(
                    "an $opaque value has no wire form and cannot be sent back",
                ))
            }
            other => return Err(A::Error::custom(format!("unknown tag '{other}'"))),
        })
    }
}

/// A string, with what it is for in the error when it is not one.
struct Text(&'static str);

impl<'de> DeserializeSeed<'de> for Text {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<String, D::Error> {
        reader.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for Text {
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} as a string", self.0)
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<String, E> {
        Ok(text.to_owned())
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<String, E> {
        Ok(text)
    }
}

/// An array of wire values.
struct ItemsSeed<'h>(Seed<'h>);

impl<'de> DeserializeSeed<'de> for ItemsSeed<'_> {
    type Value = Vec<Value>;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Vec<Value>, D::Error> {
        reader.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for ItemsSeed<'_> {
    type Value = Vec<Value>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<Value>, A::Error> {
        // JSON does not say how long an array is, so a Vec<Value> grown item
        // by item ends up to twice the size it needs, at up to 56 bytes an item.
        // While the items are all Ints or all Floats they are gathered at 8
        // bytes each instead, and become Values once, at their final length.
        enum Gathered {
            Ints(Vec<i64>),
            Floats(Vec<f64>),
            Values(Vec<Value>),
        }
        let mut gathered = Gathered::Ints(Vec::new());
        while let Some(item) = seq.next_element_seed(self.0)? {
            match &mut gathered {
                Gathered::Ints(ints) => memory::room(ints, "a list"),
                Gathered::Floats(floats) => memory::room(floats, "a list"),
                Gathered::Values(values) => memory::room(values, "a list"),
            }
            .map_err(A::Error::custom)?;
            gathered = match (gathered, item) {
                (Gathered::Ints(mut ints), Value::Int(int)) => {
                    ints.push(int);
                    Gathered::Ints(ints)
                }
                (Gathered::Ints(ints), Value::Float(float)) if ints.is_empty() => {
                    Gathered::Floats(vec![float])
                }
                (Gathered::Floats(mut floats), Value::Float(float)) => {
                    floats.push(float);
                    Gathered::Floats(floats)
                }
                (Gathered::Values(mut values), item) => {
                    values.push(item);
                    Gathered::Values(values)
                }
                (Gathered::Ints(ints), item) => {
                    let mut values: Vec<Value> = ints.into_iter().map(Value::Int).collect();
                    values.push(item);
                    Gathered::Values(values)
                }
                (Gathered::Floats(floats), item) => {
                    let mut values: Vec<Value> = floats.into_iter().map(Value::Float).collect();
                    values.push(item);
                    Gathered::Values(values)
                }
            };
        }
        let count = match &gathered {
            Gathered::Ints(ints) => ints.len(),
            Gathered::Floats(floats) => floats.len(),
            Gathered::Values(_) => 0,
        };
        memory::ensure(
            count.saturating_mul(std::mem::size_of::<Value>()),
            &format!("a list of {count} numbers"),
        )
        .map_err(A::Error::custom)?;
        Ok(match gathered {
            Gathered::Ints(ints) => ints.into_iter().map(Value::Int).collect(),
            Gathered::Floats(floats) => floats.into_iter().map(Value::Float).collect(),
            Gathered::Values(mut values) => {
                values.shrink_to_fit();
                values
            }
        })
    }
}

/// An object of wire values, any keys allowed.
struct FieldsSeed<'h>(Seed<'h>);

impl<'de> DeserializeSeed<'de> for FieldsSeed<'_> {
    type Value = RecordMap;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<RecordMap, D::Error> {
        reader.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for FieldsSeed<'_> {
    type Value = RecordMap;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<RecordMap, A::Error> {
        let mut fields = RecordMap::new();
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value_seed(self.0)?;
            fields.insert(key, value);
        }
        Ok(fields)
    }
}

/// The rows of a `$table`.
struct RowsSeed<'h>(Seed<'h>);

impl<'de> DeserializeSeed<'de> for RowsSeed<'_> {
    type Value = Vec<Vec<Value>>;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Self::Value, D::Error> {
        reader.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for RowsSeed<'_> {
    type Value = Vec<Vec<Value>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("$table rows as an array of arrays")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut rows = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(row) = seq.next_element_seed(ItemsSeed(self.0))? {
            memory::push(&mut rows, row, "a table").map_err(A::Error::custom)?;
        }
        Ok(rows)
    }
}

struct TableSeed<'h>(Seed<'h>);

impl<'de> DeserializeSeed<'de> for TableSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Value, D::Error> {
        reader.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for TableSeed<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("$table to hold an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut columns: Option<Vec<String>> = None;
        let mut rows = None;
        let mut meta = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "columns" => columns = Some(map.next_value()?),
                "rows" => rows = Some(map.next_value_seed(RowsSeed(self.0))?),
                "meta" => meta = Some(map.next_value_seed(self.0)?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        let columns = columns.ok_or_else(|| A::Error::custom("$table has a \"columns\" array"))?;
        let rows: Vec<Vec<Value>> =
            rows.ok_or_else(|| A::Error::custom("$table has a \"rows\" array"))?;
        if let Some((i, row)) = rows
            .iter()
            .enumerate()
            .find(|(_, row)| row.len() != columns.len())
        {
            return Err(A::Error::custom(format!(
                "$table row {i} has {} values for {} columns",
                row.len(),
                columns.len()
            )));
        }
        // The dictionary keeps only the columns the table still has, as
        // `select` would leave it.
        let meta = match meta {
            None | Some(Value::Nil) => None,
            Some(value) => bl_core::value::TableMeta::from_value(&value)
                .map_err(|e| A::Error::custom(format!("$table meta: {e}")))?
                .subset(&columns),
        };
        let mut table = Table::new(columns, rows);
        table.meta = meta;
        Ok(Value::Table(table))
    }
}

/// The numbers of a `$matrix`.
struct NumbersSeed<'h>(Seed<'h>);

impl<'de> DeserializeSeed<'de> for NumbersSeed<'_> {
    type Value = Vec<f64>;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Vec<f64>, D::Error> {
        reader.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for NumbersSeed<'_> {
    type Value = Vec<f64>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("$matrix data as an array of numbers")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<f64>, A::Error> {
        let mut data = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(item) = seq.next_element_seed(self.0)? {
            data.push(match item {
                Value::Int(n) => n as f64,
                Value::Float(f) => f,
                _ => return Err(A::Error::custom("$matrix data are numbers")),
            });
        }
        Ok(data)
    }
}

struct MatrixSeed<'h>(Seed<'h>);

impl<'de> DeserializeSeed<'de> for MatrixSeed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, reader: D) -> Result<Value, D::Error> {
        reader.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for MatrixSeed<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("$matrix to hold an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let (mut nrow, mut ncol, mut data) = (None, None, None);
        let (mut row_names, mut col_names, mut levels) = (None, None, None);
        let names = |key: &str| format!("$matrix {key} is an array of strings");
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "nrow" => nrow = Some(map.next_value::<u64>()? as usize),
                "ncol" => ncol = Some(map.next_value::<u64>()? as usize),
                "data" => data = Some(map.next_value_seed(NumbersSeed(self.0))?),
                "row_names" => {
                    row_names = Some(
                        map.next_value::<Vec<String>>()
                            .map_err(|_| A::Error::custom(names("row_names")))?,
                    )
                }
                "col_names" => {
                    col_names = Some(
                        map.next_value::<Vec<String>>()
                            .map_err(|_| A::Error::custom(names("col_names")))?,
                    )
                }
                "levels" => levels = Some(map.next_value_seed(LevelsSeed)?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        let size = |n: Option<usize>, key: &str| {
            n.ok_or_else(|| A::Error::custom(format!("$matrix has a whole number \"{key}\"")))
        };
        let data = data.ok_or_else(|| A::Error::custom("$matrix has a \"data\" array"))?;
        let mut built = Matrix::new(data, size(nrow, "nrow")?, size(ncol, "ncol")?)
            .map_err(A::Error::custom)?;
        built.row_names = row_names;
        built.col_names = col_names;
        built.levels = levels;
        Ok(Value::Matrix(built.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round_trip(text: &str) {
        let json: Json = serde_json::from_str(text).unwrap();
        let value = decode(&json).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(encode(&value), json, "{text}");
    }

    /// A table's variable dictionary goes out beside its rows and comes back
    /// whole, so a host that hands the table back keeps its missing codes,
    /// labels and measures. Columns the table no longer has are dropped.
    #[test]
    fn a_table_keeps_its_dictionary_on_the_wire() {
        round_trip(
            r#"{"$table":{"columns":["code","x"],"rows":[[1,2.0],[99,3.0]],"meta":{"dataset_label":"Survey","columns":{"code":{"label":"Code","value_labels":{"1":"yes"},"missing":[99,{"low":900.0,"high":999.0}],"measure":"nominal"}}}}}"#,
        );
        // No dictionary: no meta key, as before.
        round_trip(r#"{"$table":{"columns":["a"],"rows":[[1]]}}"#);
        let json: Json = serde_json::from_str(
            r#"{"$table":{"columns":["x"],"rows":[[1]],"meta":{"columns":{"gone":{"label":"Gone"},"x":{"missing":[1]}}}}}"#,
        )
        .unwrap();
        let Value::Table(table) = decode(&json).unwrap() else {
            panic!("a table")
        };
        let meta = table.meta.expect("the dictionary");
        assert_eq!(meta.columns.keys().collect::<Vec<_>>(), ["x"]);
        let json: Json = serde_json::from_str(
            r#"{"$table":{"columns":["x"],"rows":[[1]],"meta":{"columns":{"x":{"measure":"loud"}}}}}"#,
        )
        .unwrap();
        let error = decode(&json).unwrap_err();
        assert!(
            error.contains("$table meta") && error.contains("nominal, ordinal or scale"),
            "{error}"
        );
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
            "[1,2,3]",
            "[0.5,1.5]",
            "[1,2,2.5,3]",
            "[0.5,1,2.5]",
            "[[1,2],[0.5],[]]",
            r#"[0.5,{"$float":"NaN"},2.0]"#,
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
            r#"{"$matrix":{"nrow":1,"ncol":1,"data":[1.0],"levels":{"group":["b","a"],"batch":["x"]}}}"#,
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
    fn values_without_a_wire_form_go_out_by_handle_and_come_back() {
        let range = Value::Range {
            start: 1,
            end: 4,
            inclusive: false,
        };
        let mut handles = Handles::default();
        let text = to_text(
            &Value::List(vec![range.clone(), Value::Int(2)].into()),
            &mut handles,
        )
        .unwrap();
        let json: Json = serde_json::from_str(&text).unwrap();
        assert_eq!(json[0]["$handle"], 1, "{json}");
        assert_eq!(json[0]["type"], "Range", "{json}");
        assert_eq!(json[1], 2, "{json}");
        assert_eq!(handles.len(), 1);
        // The handle alone, or with what came out alongside it.
        for back in [r#"{"$handle": 1}"#, text.as_str()] {
            let value = decode_text(back, &handles).unwrap();
            let value = match value {
                Value::List(items) => items[0].clone(),
                other => other,
            };
            assert_eq!(value, range, "{back}");
        }
        assert!(handles.release(1));
        assert!(!handles.release(1));
        let error = decode_text(r#"{"$handle": 1}"#, &handles).unwrap_err();
        assert!(error.contains("no value with handle 1"), "{error}");
    }

    #[test]
    fn a_handle_shows_the_values_fields() {
        let interval = bl_embed::eval_source(
            &mut bl_runtime::Interpreter::new(),
            r#"interval("chr1", 5, 10, "+")"#,
        )
        .unwrap_or_else(|e| panic!("{}", e.message));
        let mut handles = Handles::default();
        let json: Json = serde_json::from_str(&to_text(&interval, &mut handles).unwrap()).unwrap();
        assert_eq!(json["type"], "Interval", "{json}");
        assert_eq!(json["fields"]["chrom"], "chr1", "{json}");
        assert_eq!(json["fields"]["end"], 10, "{json}");
        assert!(json["text"].as_str().unwrap().contains("chr1"), "{json}");
    }

    #[test]
    fn a_tag_after_plain_keys_is_an_error() {
        let error =
            decode(&serde_json::from_str(r#"{"a": 1, "$dna": "ACGT"}"#).unwrap()).unwrap_err();
        assert!(error.contains("only that key"), "{error}");
        let error = decode_text(r#"{"$dna": "ACGT", "a": 1}"#, &Handles::default()).unwrap_err();
        assert!(error.contains("only that key"), "{error}");
    }

    #[test]
    fn not_json_is_said_so_and_a_wire_error_has_no_position() {
        let error = decode_text("[1, 2", &Handles::default()).unwrap_err();
        assert!(error.starts_with("not JSON:"), "{error}");
        let error = decode_text(r#"{"$dan": 1}"#, &Handles::default()).unwrap_err();
        assert_eq!(error, "unknown tag '$dan'");
    }

    #[test]
    fn a_reply_is_written_as_one_object() {
        let mut handles = Handles::default();
        let text = reply(&Value::Float(2.0), "hi\n", &mut handles).unwrap();
        assert_eq!(text, r#"{"ok":true,"value":2.0,"output":"hi\n"}"#);
    }

    #[test]
    fn a_table_with_rows_before_columns_reads() {
        let value = decode_text(
            r#"{"$table":{"rows":[[1,"a"]],"columns":["n","s"]}}"#,
            &Handles::default(),
        )
        .unwrap();
        assert_eq!(
            encode(&value),
            json!({"$table": {"columns": ["n", "s"], "rows": [[1, "a"]]}})
        );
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
            // Not numbers at all: the JSON reader says so.
            "--1",
            "1-2",
        ] {
            assert!(check_integers(text).is_ok(), "{text}");
        }
        assert!(matches!(
            decode(&serde_json::from_str("-9223372036854775808").unwrap()).unwrap(),
            Value::Int(i64::MIN)
        ));
    }
}
