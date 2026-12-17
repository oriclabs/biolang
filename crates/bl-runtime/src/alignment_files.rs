//! Clustal, Stockholm, PHYLIP and aligned FASTA files: `alignments`, `read_alignment`,
//! `parse_alignment`, `parse_alignments`, `alignment_text` and
//! `write_alignment`.
//!
//! The formats are in `bio_core::alignment_files`. An alignment here is the
//! record `msa()` gives, with what else the file says beside it.

use std::collections::VecDeque;

use bl_core::bio_core::alignment_files::{
    read_aligned_fasta, read_clustal, read_phylip, write_aligned_fasta, write_clustal,
    write_phylip, write_stockholm, Alignment, Format, Layout, Names, StockholmReader,
};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, StreamFailure, StreamValue, Table, Value};

use crate::text_files::{
    bad_file, list, options_arg, record, str_arg, str_option, type_error, TextLines,
};

pub fn alignment_files_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("alignments", Arity::Range(1, 2)),
        ("read_alignment", Arity::Range(1, 2)),
        ("parse_alignment", Arity::Range(1, 2)),
        ("parse_alignments", Arity::Range(1, 2)),
        ("alignment_text", Arity::Range(1, 2)),
        // Like the other writers, only where there is a file system.
        #[cfg(feature = "files")]
        ("write_alignment", Arity::Range(2, 3)),
    ]
}

pub fn is_alignment_files_builtin(name: &str) -> bool {
    matches!(
        name,
        "alignments" | "read_alignment" | "parse_alignment" | "parse_alignments" | "alignment_text"
    ) || (cfg!(feature = "files") && name == "write_alignment")
}

pub fn call_alignment_files_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "alignments" => builtin_alignments(args),
        "read_alignment" => {
            let path = str_arg(&args, 0, "read_alignment", "path")?;
            let lines = TextLines::open(path, "read_alignment")?;
            let choice = Choice::of(&args, 1, "read_alignment")?;
            only_one(Alignments::new(lines, choice, format!("{path}, "))?)
        }
        "parse_alignment" => only_one(of_text(&args, "parse_alignment")?),
        "parse_alignments" => {
            let mut alignments = of_text(&args, "parse_alignments")?;
            let mut out = Vec::new();
            while let Some(alignment) = alignments.take()? {
                out.push(alignment_value(alignment, alignments.format));
            }
            Ok(list(out))
        }
        "alignment_text" => {
            let pieces = texts(&args[0], &args, 1, "", "alignment_text")?;
            Ok(Value::Str(pieces.concat()))
        }
        #[cfg(feature = "files")]
        "write_alignment" => {
            let path = str_arg(&args, 1, "write_alignment", "path")?;
            let mut pieces = texts(&args[0], &args, 2, path, "write_alignment")?.into_iter();
            let count = pieces.len();
            bl_bio::io::write_text_pieces(path, || Ok(pieces.next()))?;
            Ok(Value::Int(count as i64))
        }
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown alignment file builtin '{name}'"),
            None,
        )),
    }
}

// ── Options ──────────────────────────────────────────────────────────

/// What the options say, and who asks.
struct Choice {
    func: &'static str,
    format: Option<Format>,
    names: Option<Names>,
    layout: Option<Layout>,
}

impl Choice {
    fn of(args: &[Value], i: usize, func: &'static str) -> Result<Self> {
        let opts = options_arg(args, i, func, &["format", "names", "layout"])?;
        let one_of = |key: &str, accepted: &[&str]| -> Result<Option<usize>> {
            let Some(given) = str_option(&opts, key, func)? else {
                return Ok(None);
            };
            crate::options::one_of(func, key, given, accepted)?;
            Ok(accepted.iter().position(|a| *a == given))
        };
        let formats = [
            Format::Clustal,
            Format::Stockholm,
            Format::Phylip,
            Format::Fasta,
        ];
        let format = one_of("format", &formats.map(Format::name))?.map(|i| formats[i]);
        let names = one_of("names", &["strict", "relaxed"])?;
        let layout = one_of("layout", &["interleaved", "sequential"])?;
        let choice = Choice {
            func,
            format,
            names: names.map(|i| [Names::Strict, Names::Relaxed][i]),
            layout: layout.map(|i| [Layout::Interleaved, Layout::Sequential][i]),
        };
        if let Some(format) = format {
            choice.check(format)?;
        }
        Ok(choice)
    }

    /// `names` and `layout` are only for PHYLIP.
    fn check(&self, format: Format) -> Result<()> {
        if format != Format::Phylip && (self.names.is_some() || self.layout.is_some()) {
            return Err(type_error(
                self.func,
                format!(
                    "names and layout are for the format \"phylip\", and this is \"{}\"",
                    format.name()
                ),
            ));
        }
        Ok(())
    }
}

// ── Reading ──────────────────────────────────────────────────────────

/// The alignments of a file. Stockholm files can be as large as all of Pfam
/// and are read one alignment at a time; the others are read whole.
struct Alignments {
    format: Format,
    func: &'static str,
    /// What errors call the file; empty for text.
    source: String,
    /// Lines of a Stockholm file still to be read.
    lines: Option<(TextLines, StockholmReader)>,
    /// The first lines of the file, read to see what it is.
    start: VecDeque<String>,
    ready: VecDeque<Alignment>,
}

impl Alignments {
    fn new(mut lines: TextLines, choice: Choice, source: String) -> Result<Self> {
        let func = choice.func;
        let mut out = Alignments {
            format: choice.format.unwrap_or(Format::Clustal),
            func,
            source,
            lines: None,
            start: VecDeque::new(),
            ready: VecDeque::new(),
        };
        let mut first = None;
        for line in lines.by_ref() {
            let mut line = line.map_err(|e| out.bad(e))?;
            if out.start.is_empty() {
                // A byte order mark.
                line = line.trim_start_matches('\u{feff}').to_string();
            }
            out.start.push_back(line);
            let line = &out.start[out.start.len() - 1];
            if !line.trim().is_empty() {
                first = Some((out.start.len(), line.clone()));
                break;
            }
        }
        // Nothing in the file: no alignments.
        let Some((number, first)) = first else {
            out.start.clear();
            return Ok(out);
        };
        out.format = match choice.format.or_else(|| Format::of_first_line(&first)) {
            Some(format) => format,
            None => {
                return Err(out.bad(format!(
                    "line {number}: this starts neither a Clustal, a Stockholm, a PHYLIP nor a \
                     FASTA file"
                )));
            }
        };
        choice.check(out.format)?;
        if out.format == Format::Stockholm {
            out.lines = Some((lines, StockholmReader::default()));
            return Ok(out);
        }
        let mut all: Vec<String> = out.start.drain(..).collect();
        for line in lines {
            all.push(line.map_err(|e| out.bad(e))?);
        }
        let read = match out.format {
            Format::Phylip => read_phylip(&all, choice.names, choice.layout),
            Format::Fasta => read_aligned_fasta(&all),
            _ => read_clustal(&all),
        };
        out.ready = read.map_err(|e| out.bad(e))?.into();
        Ok(out)
    }

    fn bad(&self, message: impl std::fmt::Display) -> BioLangError {
        bad_file(self.func, format!("{}{message}", self.source))
    }

    fn take(&mut self) -> Result<Option<Alignment>> {
        if let Some(alignment) = self.ready.pop_front() {
            return Ok(Some(alignment));
        }
        let Some((mut lines, mut reader)) = self.lines.take() else {
            return Ok(None);
        };
        loop {
            let line = match self.start.pop_front() {
                Some(line) => line,
                None => match lines.next() {
                    Some(line) => line.map_err(|e| self.bad(e))?,
                    None => break,
                },
            };
            if let Some(alignment) = reader.line(&line).map_err(|e| self.bad(e))? {
                self.lines = Some((lines, reader));
                return Ok(Some(alignment));
            }
        }
        reader.finish().map_err(|e| self.bad(e))?;
        Ok(None)
    }
}

fn of_text(args: &[Value], func: &'static str) -> Result<Alignments> {
    let text = str_arg(args, 0, func, "text")?;
    let choice = Choice::of(args, 1, func)?;
    Alignments::new(TextLines::of(text.to_string()), choice, String::new())
}

/// alignments(path, {format, names, layout}) — every alignment of a file.
fn builtin_alignments(args: Vec<Value>) -> Result<Value> {
    let func = "alignments";
    let path = str_arg(&args, 0, func, "path")?;
    let lines = TextLines::open(path, func)?;
    let choice = Choice::of(&args, 1, func)?;
    let mut alignments = Alignments::new(lines, choice, format!("{path}, "))?;
    let failure = StreamFailure::new();
    let report = failure.clone();
    let values = std::iter::from_fn(move || match alignments.take() {
        Ok(alignment) => alignment.map(|a| alignment_value(a, alignments.format)),
        Err(error) => {
            report.report(error.into_info().message);
            None
        }
    });
    Ok(Value::Stream(StreamValue::with_failure(
        format!("alignments:{path}"),
        Box::new(values),
        failure,
    )))
}

/// The alignment of a file that has one.
fn only_one(mut alignments: Alignments) -> Result<Value> {
    let Some(alignment) = alignments.take()? else {
        return Err(alignments.bad("there is no alignment here"));
    };
    if alignments.take()?.is_some() {
        let all = match alignments.func {
            "read_alignment" => "alignments(path)",
            _ => "parse_alignments(text)",
        };
        return Err(alignments.bad(format!(
            "there is more than one alignment here; {all} gives them all"
        )));
    }
    Ok(alignment_value(alignment, alignments.format))
}

fn texts_list(values: Vec<String>) -> Value {
    list(values.into_iter().map(Value::Str))
}

fn table(columns: &[&str], rows: Vec<Vec<String>>) -> Value {
    let columns = columns.iter().map(|c| c.to_string()).collect();
    let rows = rows
        .into_iter()
        .map(|row| row.into_iter().map(Value::Str).collect())
        .collect();
    Value::Table(Table::new(columns, rows).into())
}

fn alignment_value(a: Alignment, format: Format) -> Value {
    let mut fields = vec![
        ("n_seqs", Value::Int(a.names.len() as i64)),
        ("length", Value::Int(a.length() as i64)),
        ("names", texts_list(a.names)),
        ("sequences", texts_list(a.sequences)),
        ("format", Value::Str(format.name().to_string())),
    ];
    if format == Format::Clustal {
        let marks = a.conservation.map_or(Value::Nil, Value::Str);
        fields.push(("conservation", marks));
    }
    if format == Format::Stockholm {
        let about = a.about.into_iter().map(|(tag, text)| vec![tag, text]);
        fields.push(("annotations", table(&["tag", "text"], about.collect())));
        let three = |rows: Vec<(String, String, String)>| {
            let rows = rows
                .into_iter()
                .map(|(name, tag, text)| vec![name, tag, text]);
            table(&["name", "tag", "text"], rows.collect())
        };
        fields.push(("sequence_annotations", three(a.about_sequences)));
        fields.push(("residue_annotations", three(a.residues)));
        let columns = a.columns.into_iter();
        let columns: RecordMap = columns.map(|(tag, text)| (tag, Value::Str(text))).collect();
        fields.push(("column_annotations", Value::Record(columns.into())));
    }
    record(fields)
}

// ── Writing ──────────────────────────────────────────────────────────

/// The text of each alignment in `value`: one record, or a list of them.
fn texts(
    value: &Value,
    args: &[Value],
    i: usize,
    path: &str,
    func: &'static str,
) -> Result<Vec<String>> {
    let choice = Choice::of(args, i, func)?;
    let wrong = |other: &Value| {
        let message = format!(
            "needs an alignment, a Record with names and sequences, or a List of them; got {}",
            other.type_of()
        );
        type_error(func, message)
    };
    let records: Vec<&RecordMap> = match value {
        Value::Record(map) | Value::Map(map) => vec![map],
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::Record(map) | Value::Map(map) => Ok(&**map),
                other => Err(wrong(other)),
            })
            .collect::<Result<_>>()?,
        other => return Err(wrong(other)),
    };
    let several = records.len() > 1;
    let mut out = Vec::with_capacity(records.len());
    for (n, map) in records.into_iter().enumerate() {
        let format = match choice.format {
            Some(format) => format,
            None if !path.is_empty() => format_of_path(path).ok_or_else(|| {
                let message = format!(
                    "cannot tell the format from the name {path:?}; say which with \
                     {{format: \"clustal\"}}, \"stockholm\", \"phylip\" or \"fasta\""
                );
                type_error(func, message)
            })?,
            None => match map.get("format") {
                Some(Value::Str(s)) if s == "stockholm" => Format::Stockholm,
                Some(Value::Str(s)) if s == "phylip" => Format::Phylip,
                Some(Value::Str(s)) if s == "fasta" => Format::Fasta,
                _ => Format::Clustal,
            },
        };
        choice.check(format)?;
        let written = alignment_of(map).and_then(|a| match format {
            Format::Clustal => write_clustal(&a),
            Format::Stockholm => write_stockholm(&a),
            Format::Fasta => write_aligned_fasta(&a),
            Format::Phylip => write_phylip(
                &a,
                choice.names.unwrap_or(Names::Relaxed),
                choice.layout.unwrap_or(Layout::Interleaved),
            ),
        });
        let mut text = written.map_err(|reason| match several {
            true => type_error(func, format!("alignment {}: {reason}", n + 1)),
            false => type_error(func, reason),
        })?;
        if format == Format::Clustal && n > 0 {
            text.insert_str(0, "\n\n");
        }
        out.push(text);
    }
    Ok(out)
}

fn format_of_path(path: &str) -> Option<Format> {
    let path = path.to_ascii_lowercase();
    let path = path
        .strip_suffix(".gz")
        .or(path.strip_suffix(".bgz"))
        .unwrap_or(&path);
    match path.rsplit_once('.')?.1 {
        "aln" | "clustal" | "clustalw" | "clw" => Some(Format::Clustal),
        "sto" | "stk" | "sth" | "stockholm" => Some(Format::Stockholm),
        "phy" | "phylip" | "ph" => Some(Format::Phylip),
        "fa" | "fasta" | "afa" | "fas" | "mfa" => Some(Format::Fasta),
        _ => None,
    }
}

type Built<T> = std::result::Result<T, String>;

/// The letters of a sequence or the text of an annotation.
fn text(value: &Value, what: &str) -> Built<String> {
    match value {
        Value::Str(s) => Ok(s.clone()),
        Value::DNA(s) | Value::RNA(s) | Value::Protein(s) => Ok(s.data.clone()),
        other => Err(format!("{what} must be Str, got {}", other.type_of())),
    }
}

fn strings(map: &RecordMap, key: &str) -> Built<Vec<String>> {
    match map.get(key) {
        Some(Value::List(items)) => items
            .iter()
            .map(|item| text(item, &format!("each of {key}")))
            .collect(),
        Some(other) => Err(format!("{key} must be a List, got {}", other.type_of())),
        None => Err(format!("the alignment has no {key}")),
    }
}

/// The columns `columns` of the Table `key`; nothing when it is absent.
fn rows<const N: usize>(map: &RecordMap, key: &str, columns: [&str; N]) -> Built<Vec<[String; N]>> {
    let table = match map.get(key) {
        None | Some(Value::Nil) => return Ok(Vec::new()),
        Some(Value::Table(table)) => table,
        Some(other) => return Err(format!("{key} must be a Table, got {}", other.type_of())),
    };
    let mut at = [0; N];
    for (at, column) in at.iter_mut().zip(columns) {
        let index = table.col_index(column);
        *at = index.ok_or_else(|| format!("{key} has no column {column}"))?;
    }
    let mut out = Vec::with_capacity(table.num_rows());
    for row in table.rows.iter() {
        let mut texts = [const { String::new() }; N];
        for ((into, at), column) in texts.iter_mut().zip(at).zip(columns) {
            *into = text(&row[at], &format!("{column} in {key}"))?;
        }
        out.push(texts);
    }
    Ok(out)
}

fn alignment_of(map: &RecordMap) -> Built<Alignment> {
    let sequences = strings(map, "sequences")?;
    let names = strings(map, "names")?;
    if names.len() != sequences.len() {
        return Err(format!(
            "there are {} names and {} sequences",
            names.len(),
            sequences.len()
        ));
    }
    let three = |key: &str| -> Built<Vec<(String, String, String)>> {
        let rows = rows(map, key, ["name", "tag", "text"])?;
        Ok(rows.into_iter().map(|[a, b, c]| (a, b, c)).collect())
    };
    let mut columns = Vec::new();
    match map.get("column_annotations") {
        None | Some(Value::Nil) => {}
        Some(Value::Record(fields)) | Some(Value::Map(fields)) => {
            for (tag, value) in fields.iter() {
                columns.push((tag.clone(), text(value, tag)?));
            }
        }
        Some(other) => {
            return Err(format!(
                "column_annotations must be a Record, got {}",
                other.type_of()
            ))
        }
    }
    let about = rows(map, "annotations", ["tag", "text"])?;
    Ok(Alignment {
        names,
        sequences,
        conservation: match map.get("conservation") {
            None | Some(Value::Nil) => None,
            Some(value) => Some(text(value, "conservation")?),
        },
        about: about.into_iter().map(|[a, b]| (a, b)).collect(),
        about_sequences: three("sequence_annotations")?,
        residues: three("residue_annotations")?,
        columns,
    })
}
