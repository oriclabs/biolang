//! GenBank and EMBL flat files: `genbank`, `read_genbank`, `parse_genbank`,
//! `write_genbank`, `genbank_text`, `feature_seq` and `feature_translate`.
//!
//! The formats themselves are in `bio_core::insdc`; this turns its records
//! into BioLang records and back. A record read here can be changed and
//! written again: what it says that has no field of its own is kept in
//! `other`.

use bl_core::bio_core::genetic_code::{genetic_code, TABLES};
use bl_core::bio_core::insdc::{
    extract, feature_positions, parse_location, parse_transl_except, write_record, Feature, Flavor,
    Location, Part, QualifierValues, Reader, Record, Reference,
};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, BioSequence, RecordMap, StreamFailure, StreamValue, Value};

use crate::text_files::{
    bool_option, list, options_arg, record, str_arg, str_option, type_error, TextLines,
};

pub fn genbank_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("genbank", Arity::Exact(1)),
        ("read_genbank", Arity::Exact(1)),
        ("parse_genbank", Arity::Exact(1)),
        ("genbank_text", Arity::Range(1, 2)),
        ("feature_seq", Arity::Range(2, 3)),
        ("feature_translate", Arity::Range(2, 3)),
        // Like the other writers, only where there is a file system.
        #[cfg(feature = "files")]
        ("write_genbank", Arity::Range(2, 3)),
    ]
}

pub fn is_genbank_builtin(name: &str) -> bool {
    matches!(
        name,
        "genbank"
            | "read_genbank"
            | "parse_genbank"
            | "genbank_text"
            | "feature_seq"
            | "feature_translate"
    ) || (cfg!(feature = "files") && name == "write_genbank")
}

pub fn call_genbank_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "genbank" => builtin_genbank(args),
        "read_genbank" => builtin_read_genbank(args),
        "parse_genbank" => builtin_parse_genbank(args),
        "genbank_text" => builtin_genbank_text(args),
        "feature_seq" => builtin_feature_seq(args),
        "feature_translate" => builtin_feature_translate(args),
        #[cfg(feature = "files")]
        "write_genbank" => builtin_write_genbank(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown genbank builtin '{name}'"),
            None,
        )),
    }
}

// ── Reading ──────────────────────────────────────────────────────────

/// The records of a file, as values.
struct Records {
    reader: Reader<TextLines>,
    func: &'static str,
    /// What errors and warnings call the file; empty for text.
    source: String,
    failure: StreamFailure,
}

impl Records {
    fn new(lines: TextLines, func: &'static str, source: String) -> Self {
        Records {
            reader: Reader::new(lines),
            func,
            source,
            failure: StreamFailure::new(),
        }
    }

    fn open(path: &str, func: &'static str) -> Result<Self> {
        let lines = TextLines::open(path, func)?;
        Ok(Self::new(lines, func, format!("{path}, ")))
    }

    fn collect_list(self) -> Result<Value> {
        let failure = self.failure.clone();
        let records: Vec<Value> = self.collect();
        match failure.error() {
            Some(error) => Err(error),
            None => Ok(Value::List(records.into())),
        }
    }
}

impl Iterator for Records {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        let result = self.reader.next()?;
        for warning in self.reader.warnings.drain(..) {
            bl_core::warnings::warn_once(&format!("{}(): {}{warning}", self.func, self.source));
        }
        match result {
            Ok(record) => Some(record_value(record)),
            Err(error) => {
                self.failure
                    .report(format!("{}(): {}{error}", self.func, self.source));
                None
            }
        }
    }
}

/// genbank(path) — the records of a GenBank or EMBL file, one at a time.
fn builtin_genbank(args: Vec<Value>) -> Result<Value> {
    let path = str_arg(&args, 0, "genbank", "path")?;
    let records = Records::open(path, "genbank")?;
    let failure = records.failure.clone();
    Ok(Value::Stream(StreamValue::with_failure(
        format!("genbank:{path}"),
        Box::new(records),
        failure,
    )))
}

/// read_genbank(path) — all the records of a file.
fn builtin_read_genbank(args: Vec<Value>) -> Result<Value> {
    let path = str_arg(&args, 0, "read_genbank", "path")?;
    Records::open(path, "read_genbank")?.collect_list()
}

/// parse_genbank(text) — the records in a string.
fn builtin_parse_genbank(args: Vec<Value>) -> Result<Value> {
    let text = str_arg(&args, 0, "parse_genbank", "text")?;
    let lines = TextLines::of(text.to_string());
    Records::new(lines, "parse_genbank", String::new()).collect_list()
}

/// Text, or nil where the file has none.
fn text(value: String) -> Value {
    if value.is_empty() {
        Value::Nil
    } else {
        Value::Str(value)
    }
}

fn strings(values: Vec<String>) -> Value {
    list(values.into_iter().map(Value::Str))
}

/// A record of text values. A repeated key keeps every value, a line each.
fn text_record(entries: Vec<(String, String)>) -> Value {
    let mut map: RecordMap = RecordMap::new();
    for (key, value) in entries {
        match map.get_mut(&key) {
            Some(Value::Str(known)) => {
                known.push('\n');
                known.push_str(&value);
            }
            _ => {
                map.insert(key, Value::Str(value));
            }
        }
    }
    Value::Record(map.into())
}

fn record_value(source: Record) -> Value {
    let id = source.id();
    let protein = source.protein;
    let seq = match source.sequence {
        None => Value::Nil,
        Some(data) if protein => Value::Protein(BioSequence { data }),
        Some(data) if data.contains('U') && !data.contains('T') => Value::RNA(BioSequence { data }),
        Some(data) => Value::DNA(BioSequence { data }),
    };
    let blocks: RecordMap = source
        .structured_comment
        .into_iter()
        .map(|(name, entries)| (name, text_record(entries)))
        .collect();
    let references = source.references.into_iter().map(reference_value);
    let features = source
        .features
        .into_iter()
        .map(|f| feature_value(f, protein));
    record(vec![
        ("id", Value::Str(id)),
        ("name", Value::Str(source.name)),
        ("description", Value::Str(source.description)),
        ("seq", seq),
        ("length", source.length.map_or(Value::Nil, Value::Int)),
        ("molecule_type", text(source.molecule_type)),
        ("topology", text(source.topology)),
        ("division", text(source.division)),
        ("date", text(source.date)),
        ("accessions", strings(source.accessions)),
        ("version", source.version.map_or(Value::Nil, Value::Int)),
        ("keywords", strings(source.keywords)),
        ("source", text(source.source)),
        ("organism", text(source.organism)),
        ("taxonomy", strings(source.taxonomy)),
        ("dbxrefs", strings(source.dbxrefs)),
        ("references", list(references)),
        ("comment", text(source.comment)),
        ("structured_comment", Value::Record(blocks.into())),
        ("contig", text(source.contig)),
        ("other", text_record(source.other)),
        ("features", list(features)),
    ])
}

fn reference_value(source: Reference) -> Value {
    let span = |(a, b)| record(vec![("start", Value::Int(a)), ("end", Value::Int(b))]);
    record(vec![
        ("number", source.number.map_or(Value::Nil, Value::Int)),
        ("ranges", list(source.ranges.into_iter().map(span))),
        ("authors", text(source.authors)),
        ("consortium", text(source.consortium)),
        ("title", text(source.title)),
        ("journal", text(source.journal)),
        ("medline", text(source.medline)),
        ("pubmed", text(source.pubmed)),
        ("remark", text(source.remark)),
    ])
}

fn feature_value(source: Feature, protein: bool) -> Value {
    let (start, end) = source.location.span();
    let strand = |name: &str| Value::Str(if protein { "." } else { name }.to_string());
    let part = |p: &Part| {
        record(vec![
            ("start", Value::Int(p.first())),
            ("end", Value::Int(p.last())),
            ("strand", strand(if p.minus { "-" } else { "+" })),
            ("start_type", Value::Str(p.start.kind().into())),
            ("end_type", Value::Str(p.end.kind().into())),
            ("ref", p.reference.clone().map_or(Value::Nil, Value::Str)),
        ])
    };
    let qualifiers: RecordMap = source
        .qualifiers
        .into_iter()
        .map(|(name, values)| {
            // A qualifier without a value is true, as in GTF attributes.
            let values = values
                .into_iter()
                .map(|v| v.map_or(Value::Bool(true), Value::Str));
            (name, list(values))
        })
        .collect();
    let operator = source.location.operator.map(|o| o.name().to_string());
    record(vec![
        ("type", Value::Str(source.kind)),
        ("location", Value::Str(source.location_text)),
        ("start", Value::Int(start)),
        ("end", Value::Int(end)),
        ("strand", strand(source.location.strand())),
        ("operator", operator.map_or(Value::Nil, Value::Str)),
        ("partial", Value::Bool(source.location.is_partial())),
        ("parts", list(source.location.parts.iter().map(part))),
        ("qualifiers", Value::Record(qualifiers.into())),
    ])
}

// ── Writing ──────────────────────────────────────────────────────────

/// Gives the records a writer was handed, one at a time.
type NextRecord = Box<dyn FnMut() -> Result<Option<Value>>>;

/// The records a writer is given: a List or Stream of them, or just one.
fn each_record(records: &Value, func: &str) -> Result<NextRecord> {
    Ok(match records {
        Value::Record(_) => {
            let mut one = Some(records.clone());
            Box::new(move || Ok(one.take()))
        }
        Value::List(items) => {
            let mut items = (**items).clone().into_iter();
            Box::new(move || Ok(items.next()))
        }
        Value::Table(table) => {
            let table = table.clone();
            let mut rows = 0..table.num_rows();
            Box::new(move || {
                Ok(rows
                    .next()
                    .map(|i| Value::Record(table.row_to_record(i).into())))
            })
        }
        Value::Stream(stream) => {
            let stream = stream.clone();
            Box::new(move || stream.next_checked())
        }
        other => {
            return Err(type_error(
                func,
                format!(
                    "needs a record, or a List or Stream of them, got {}",
                    other.type_of()
                ),
            ))
        }
    })
}

/// The `format` option, or what the name of the file says.
fn flavor_option(opts: &RecordMap, path: &str, func: &str) -> Result<Flavor> {
    let embl = match str_option(opts, "format", func)? {
        Some(format) => {
            crate::options::one_of(func, "format", format, &["genbank", "embl"])?;
            format == "embl"
        }
        None => {
            let name = path.to_ascii_lowercase();
            let name = name.trim_end_matches(".bgz").trim_end_matches(".gz");
            name.ends_with(".embl")
        }
    };
    Ok(if embl { Flavor::Embl } else { Flavor::GenBank })
}

/// The `n`th record (from 1) as flat-file text.
fn one_record_text(value: &Value, n: usize, flavor: Flavor, func: &str) -> Result<String> {
    record_from_value(value)
        .and_then(|r| write_record(&r, flavor))
        .map_err(|reason| type_error(func, format!("record {n}: {reason}")))
}

/// write_genbank(records, path, {format}) — returns how many were written.
#[cfg(feature = "files")]
fn builtin_write_genbank(args: Vec<Value>) -> Result<Value> {
    let func = "write_genbank";
    let path = str_arg(&args, 1, func, "path")?;
    let opts = options_arg(&args, 2, func, &["format"])?;
    let flavor = flavor_option(&opts, path, func)?;
    let mut next = each_record(&args[0], func)?;
    let mut count = 0usize;
    bl_bio::io::write_text_pieces(path, || {
        let Some(value) = next()? else {
            return Ok(None);
        };
        count += 1;
        one_record_text(&value, count, flavor, func).map(Some)
    })?;
    Ok(Value::Int(count as i64))
}

/// genbank_text(records, {format}) — what write_genbank writes, as a string.
fn builtin_genbank_text(args: Vec<Value>) -> Result<Value> {
    let func = "genbank_text";
    let opts = options_arg(&args, 1, func, &["format"])?;
    let flavor = flavor_option(&opts, "", func)?;
    let mut next = each_record(&args[0], func)?;
    let mut out = String::new();
    let mut count = 0usize;
    while let Some(value) = next()? {
        count += 1;
        out.push_str(&one_record_text(&value, count, flavor, func)?);
    }
    Ok(Value::Str(out))
}

type Built<T> = std::result::Result<T, String>;

/// A text field; empty when it is absent or nil.
fn text_field(map: &RecordMap, key: &str) -> Built<String> {
    match map.get(key) {
        None | Some(Value::Nil) => Ok(String::new()),
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(Value::Int(n)) => Ok(n.to_string()),
        Some(other) => Err(format!("{key} must be Str, got {}", other.type_of())),
    }
}

/// A list of strings; one string stands for a list of one.
fn strings_field(map: &RecordMap, key: &str) -> Built<Vec<String>> {
    match map.get(key) {
        None | Some(Value::Nil) => Ok(Vec::new()),
        Some(Value::Str(s)) => Ok(vec![s.clone()]),
        Some(Value::List(items)) => items
            .iter()
            .map(|item| match item {
                Value::Str(s) => Ok(s.clone()),
                other => Err(format!(
                    "{key} must be a List of Str, but holds {}",
                    other.type_of()
                )),
            })
            .collect(),
        Some(other) => Err(format!(
            "{key} must be a List of Str, got {}",
            other.type_of()
        )),
    }
}

fn int_field(map: &RecordMap, key: &str) -> Built<Option<i64>> {
    match map.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Int(n)) => Ok(Some(*n)),
        Some(other) => Err(format!("{key} must be Int, got {}", other.type_of())),
    }
}

fn list_field<'a>(map: &'a RecordMap, key: &str) -> Built<&'a [Value]> {
    match map.get(key) {
        None | Some(Value::Nil) => Ok(&[]),
        Some(Value::List(items)) => Ok(items),
        Some(other) => Err(format!("{key} must be a List, got {}", other.type_of())),
    }
}

/// A Record or Map field; `None` when it is absent or nil.
fn map_field<'a>(map: &'a RecordMap, key: &str) -> Built<Option<&'a RecordMap>> {
    match map.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Record(inner)) | Some(Value::Map(inner)) => Ok(Some(inner)),
        Some(other) => Err(format!("{key} must be a Record, got {}", other.type_of())),
    }
}

/// The entries of a Record of text.
fn text_entries(map: Option<&RecordMap>) -> Built<Vec<(String, String)>> {
    map.into_iter()
        .flat_map(|inner| inner.keys().map(|k| Ok((k.clone(), text_field(inner, k)?))))
        .collect()
}

/// The record a writer is given, which may be one read from a file or one
/// made by hand with as little as an `id` and a `seq`.
fn record_from_value(value: &Value) -> Built<Record> {
    let Value::Record(map) = value else {
        return Err(format!("it must be a Record, got {}", value.type_of()));
    };
    let mut out = Record::new(Flavor::GenBank);
    let (sequence, default_type) = match map.get("seq") {
        None | Some(Value::Nil) => (None, ""),
        Some(Value::DNA(s)) => (Some(s.data.clone()), "DNA"),
        Some(Value::RNA(s)) => (Some(s.data.clone()), "RNA"),
        Some(Value::Protein(s)) => (Some(s.data.clone()), "protein"),
        Some(other) => {
            return Err(format!(
                "seq must be DNA, RNA or Protein, got {}",
                other.type_of()
            ))
        }
    };
    out.molecule_type = text_field(map, "molecule_type")?;
    out.length = match &sequence {
        Some(s) => Some(s.len() as i64),
        None => int_field(map, "length")?,
    };
    out.protein = match &sequence {
        Some(_) => default_type == "protein",
        None => out.molecule_type == "protein",
    };
    if out.molecule_type.is_empty() {
        out.molecule_type = default_type.to_string();
    }
    out.sequence = sequence;
    out.accessions = strings_field(map, "accessions")?;
    out.version = int_field(map, "version")?;
    // The id is what everyone reads and changes, so it wins.
    let id = text_field(map, "id")?;
    if !id.is_empty() && id != out.id() {
        let (accession, version) = match id.rsplit_once('.') {
            Some((a, v)) if v.parse::<i64>().is_ok() => (a.to_string(), v.parse().ok()),
            _ => (id.clone(), None),
        };
        match out.accessions.first_mut() {
            Some(first) => *first = accession,
            None => out.accessions.push(accession),
        }
        out.version = version;
    }
    out.name = text_field(map, "name")?;
    if out.name.is_empty() {
        out.name = out.accessions.first().cloned().unwrap_or_default();
    }
    if out.name.is_empty() {
        return Err("it needs an id".into());
    }
    out.description = text_field(map, "description")?;
    out.topology = text_field(map, "topology")?;
    out.division = text_field(map, "division")?;
    out.date = text_field(map, "date")?;
    out.keywords = strings_field(map, "keywords")?;
    out.source = text_field(map, "source")?;
    out.organism = text_field(map, "organism")?;
    out.taxonomy = strings_field(map, "taxonomy")?;
    out.dbxrefs = strings_field(map, "dbxrefs")?;
    out.comment = text_field(map, "comment")?;
    out.contig = text_field(map, "contig")?;
    out.other = text_entries(map_field(map, "other")?)?;
    if let Some(blocks) = map_field(map, "structured_comment")? {
        for name in blocks.keys() {
            let entries = text_entries(map_field(blocks, name)?)?;
            out.structured_comment.push((name.clone(), entries));
        }
    }
    for (i, reference) in list_field(map, "references")?.iter().enumerate() {
        let reference = reference_from_value(reference)
            .map_err(|reason| format!("reference {}: {reason}", i + 1))?;
        out.references.push(reference);
    }
    for (i, feature) in list_field(map, "features")?.iter().enumerate() {
        let feature = feature_from_value(feature, out.length, out.circular())
            .map_err(|reason| format!("feature {}: {reason}", i + 1))?;
        let length = out.length.unwrap_or(i64::MAX);
        let mut parts = feature.location.parts.iter();
        if parts.any(|p| p.reference.is_none() && p.last() > length) {
            return Err(format!(
                "feature {}: {} {} lies outside the sequence, which has {length} letters",
                i + 1,
                feature.kind,
                feature.location_text
            ));
        }
        out.features.push(feature);
    }
    Ok(out)
}

fn reference_from_value(value: &Value) -> Built<Reference> {
    let Value::Record(map) = value else {
        return Err(format!("it must be a Record, got {}", value.type_of()));
    };
    let mut ranges = Vec::new();
    for range in list_field(map, "ranges")? {
        let span = match range {
            Value::Record(r) => (int_field(r, "start")?, int_field(r, "end")?),
            _ => (None, None),
        };
        match span {
            (Some(a), Some(b)) => ranges.push((a, b)),
            _ => return Err("ranges must be Records with a start and an end".into()),
        }
    }
    Ok(Reference {
        number: int_field(map, "number")?,
        ranges,
        authors: text_field(map, "authors")?,
        consortium: text_field(map, "consortium")?,
        title: text_field(map, "title")?,
        journal: text_field(map, "journal")?,
        medline: text_field(map, "medline")?,
        pubmed: text_field(map, "pubmed")?,
        remark: text_field(map, "remark")?,
    })
}

/// A feature: its `location` as the file writes it, or `start`, `end` and
/// `strand` when it has none.
fn feature_from_value(value: &Value, length: Option<i64>, circular: bool) -> Built<Feature> {
    let Value::Record(map) = value else {
        return Err(format!("it must be a Record, got {}", value.type_of()));
    };
    let kind = text_field(map, "type")?;
    let (start, end) = (int_field(map, "start")?, int_field(map, "end")?);
    let given = text_field(map, "location")?;
    let location_text: String = match (given.as_str(), start, end) {
        ("", Some(start), Some(end)) => match text_field(map, "strand")?.as_str() {
            "-" => format!("complement({start}..{end})"),
            "" | "+" | "." => format!("{start}..{end}"),
            other => return Err(format!("strand must be \"+\" or \"-\", got \"{other}\"")),
        },
        ("", _, _) => return Err(format!("{kind} needs a location, or a start and an end")),
        _ => given.chars().filter(|c| !c.is_whitespace()).collect(),
    };
    let location = parse_location(&location_text, length, circular)?;
    // Someone who moves start or end expects the file to move with it.
    let span = location.span();
    if !given.is_empty() && (start.is_some_and(|s| s != span.0) || end.is_some_and(|e| e != span.1))
    {
        return Err(format!(
            "{kind} has the location {location_text}, but a start and end that differ from it; \
             change the location too, or leave it out"
        ));
    }
    let mut qualifiers: Vec<(String, QualifierValues)> = Vec::new();
    for (name, value) in map_field(map, "qualifiers")?.into_iter().flatten() {
        let values: &[Value] = match value {
            Value::List(items) => items,
            one => std::slice::from_ref(one),
        };
        let mut texts = QualifierValues::new();
        for value in values {
            texts.push(match value {
                Value::Nil | Value::Bool(false) => continue,
                Value::Bool(true) => None,
                Value::Str(s) => Some(s.clone()),
                Value::Int(n) => Some(n.to_string()),
                Value::DNA(s) | Value::RNA(s) | Value::Protein(s) => Some(s.data.clone()),
                other => {
                    return Err(format!(
                        "/{name} must be Str, or true for one without a value, got {}",
                        other.type_of()
                    ))
                }
            });
        }
        qualifiers.push((name.clone(), texts));
    }
    Ok(Feature {
        kind,
        location_text,
        location,
        qualifiers,
    })
}

// ── Sequences of features ────────────────────────────────────────────

/// A record's sequence and the feature asked for, which may be given as a
/// location alone.
struct Wanted<'a> {
    /// Borrowed: a genome is not copied for each of its genes.
    sequence: &'a str,
    rna: bool,
    protein: bool,
    feature: Feature,
}

/// The letters of a sequence value, or of a record that has one.
fn sequence_letters(value: &Value) -> Option<String> {
    match value {
        Value::DNA(s) | Value::RNA(s) | Value::Protein(s) => Some(s.data.clone()),
        Value::Str(s) => Some(s.to_ascii_uppercase()),
        Value::Record(map) => match map.get("seq")? {
            Value::DNA(s) | Value::RNA(s) | Value::Protein(s) => Some(s.data.clone()),
            _ => None,
        },
        _ => None,
    }
}

impl<'a> Wanted<'a> {
    fn from_args(args: &'a [Value], func: &str) -> Result<Self> {
        let Value::Record(source) = &args[0] else {
            return Err(type_error(
                func,
                format!(
                    "the first argument must be a record from read_genbank(), got {}",
                    args[0].type_of()
                ),
            ));
        };
        let seq = source.get("seq").unwrap_or(&Value::Nil);
        let (Value::DNA(sequence) | Value::RNA(sequence) | Value::Protein(sequence)) = seq else {
            let id = source.get("id").map(Value::to_string).unwrap_or_default();
            return Err(type_error(
                func,
                format!(
                    "the record {id} has no sequence. A GenBank record with a CONTIG line holds \
                     none; download it with its sequence (NCBI's gbwithparts format)"
                ),
            ));
        };
        let sequence = sequence.data.as_str();
        let circular = matches!(source.get("topology"), Some(Value::Str(t)) if t == "circular");
        let length = Some(sequence.len() as i64);
        let feature = match &args[1] {
            Value::Str(location) => {
                let one = [("location".to_string(), Value::Str(location.clone()))];
                let map: RecordMap = one.into_iter().collect();
                feature_from_value(&Value::Record(map.into()), length, circular)
            }
            feature => feature_from_value(feature, length, circular),
        };
        Ok(Wanted {
            rna: matches!(seq, Value::RNA(_)),
            protein: matches!(seq, Value::Protein(_)),
            sequence,
            feature: feature.map_err(|reason| type_error(func, reason))?,
        })
    }

    /// What messages call the feature.
    fn name(&self) -> String {
        let name = format!("{} {}", self.feature.kind, self.feature.location_text);
        name.trim_start().to_string()
    }

    fn location(&self) -> &Location {
        &self.feature.location
    }

    fn extract(&self, opts: &RecordMap, func: &str) -> Result<String> {
        let references =
            map_field(opts, "references").map_err(|reason| type_error(func, reason))?;
        let find = |name: &str| sequence_letters(references?.get(name)?);
        extract(self.sequence, self.location(), self.rna, &find)
            .map_err(|reason| type_error(func, format!("{}: {reason}", self.name())))
    }

    /// Every value of a qualifier.
    fn qualifier<'q>(&'q self, name: &'q str) -> impl Iterator<Item = &'q str> + 'q {
        self.feature
            .qualifiers
            .iter()
            .filter(move |(key, _)| key == name)
            .flat_map(|(_, values)| values.iter().filter_map(|v| v.as_deref()))
    }

    /// A whole number from the options, else from a qualifier of the
    /// feature, else 1.
    fn number(&self, given: Option<&Value>, qualifier: &str, func: &str) -> Result<i64> {
        match given {
            Some(Value::Int(n)) => return Ok(*n),
            None | Some(Value::Nil) => {}
            Some(other) => {
                return Err(type_error(
                    func,
                    format!("{qualifier} must be Int, got {}", other.type_of()),
                ))
            }
        }
        match self.qualifier(qualifier).next() {
            None => Ok(1),
            Some(text) => text.trim().parse().map_err(|_| {
                type_error(
                    func,
                    format!("{}: /{qualifier}={text} is not a number", self.name()),
                )
            }),
        }
    }
}

/// feature_seq(record, feature, {references}) — the feature's sequence, read
/// along its own strand.
fn builtin_feature_seq(args: Vec<Value>) -> Result<Value> {
    let func = "feature_seq";
    let wanted = Wanted::from_args(&args, func)?;
    let opts = options_arg(&args, 2, func, &["references"])?;
    let data = wanted.extract(&opts, func)?;
    let sequence = BioSequence { data };
    Ok(match (wanted.protein, wanted.rna) {
        (true, _) => Value::Protein(sequence),
        (_, true) => Value::RNA(sequence),
        _ => Value::DNA(sequence),
    })
}

/// feature_translate(record, feature, {table, codon_start, to_stop, cds,
/// references}) — the protein a feature codes for.
///
/// A CDS is translated as its /translation is: from /codon_start, in
/// /transl_table, with a start codon at a complete beginning read as M, the
/// residues of /transl_except put in, and the closing stop left out.
fn builtin_feature_translate(args: Vec<Value>) -> Result<Value> {
    let func = "feature_translate";
    let wanted = Wanted::from_args(&args, func)?;
    // Not called `opts`: build.rs would then take a feature given last for
    // options, and warn of its own fields.
    let given = options_arg(
        &args,
        2,
        func,
        &["table", "codon_start", "to_stop", "cds", "references"],
    )?;
    if wanted.protein {
        return Err(type_error(func, "the record is already a protein"));
    }
    let failed = |message: String| type_error(func, format!("{}: {message}", wanted.name()));
    let table = wanted.number(given.get("table"), "transl_table", func)?;
    let Some(code) = genetic_code(table) else {
        let known: Vec<String> = TABLES.iter().map(|t| t.id.to_string()).collect();
        return Err(failed(format!(
            "there is no genetic code table {table}; NCBI's tables are {}",
            known.join(", ")
        )));
    };
    let codon_start = wanted.number(given.get("codon_start"), "codon_start", func)?;
    if !(1..=3).contains(&codon_start) {
        return Err(failed(format!(
            "codon_start must be 1, 2 or 3, got {codon_start}"
        )));
    }
    let to_stop = bool_option(&given, "to_stop", func)?.unwrap_or(false);
    let cds = bool_option(&given, "cds", func)?;
    let strict = cds == Some(true);
    let as_cds = cds.unwrap_or(wanted.feature.kind == "CDS");
    let mut exceptions = Vec::new();
    for text in wanted.qualifier("transl_except") {
        exceptions.push(parse_transl_except(text).map_err(failed)?);
    }

    let bases = wanted.extract(&given, func)?;
    let skip = (codon_start as usize - 1).min(bases.len());
    let coding = &bases.as_bytes()[skip..];
    let places = feature_positions(wanted.location());
    if strict && coding.len() % 3 != 0 {
        return Err(failed(format!(
            "a coding sequence must be a whole number of codons; this one has {} bases",
            coding.len()
        )));
    }
    let whole_start = codon_start == 1 && wanted.location().starts_exactly();
    let count = coding.len() / 3;
    let mut protein = String::with_capacity(count);
    for (i, codon) in coding.chunks_exact(3).enumerate() {
        let here = &places[skip + i * 3..skip + i * 3 + 3];
        let except = exceptions
            .iter()
            .find(|(at, _)| here.contains(&Some(*at)))
            .map(|(_, residue)| *residue);
        let mut residue = except.unwrap_or_else(|| code.amino_acid_iupac(codon));
        let shown = String::from_utf8_lossy(codon);
        if i == 0 && except.is_none() && as_cds && (whole_start || strict) {
            if code.is_start(codon) {
                residue = 'M';
            } else if strict {
                return Err(failed(format!(
                    "the first codon, {shown}, is not a start codon in table {table} ({})",
                    code.name
                )));
            }
        }
        let last = i + 1 == count;
        match residue {
            '*' if to_stop || (last && as_cds) => break,
            '*' if strict => {
                return Err(failed(format!(
                    "codon {}, {shown}, is a stop codon within the coding sequence",
                    i + 1
                )))
            }
            '*' => {}
            _ if last && strict => {
                return Err(failed(format!(
                    "the last codon, {shown}, is not a stop codon in table {table} ({})",
                    code.name
                )))
            }
            _ => {}
        }
        protein.push(residue);
    }
    Ok(Value::Protein(BioSequence { data: protein }))
}
