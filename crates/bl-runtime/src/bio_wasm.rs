//! WASM-safe bio file readers for builds with no filesystem: the browser.
//!
//! `read_text`, `read_fasta`, `read_fastq`, `read_vcf`, `read_bed`,
//! `read_gff` and `read_gtf` return a whole file as a table or list.
//! `read_bam` and `read_sam` (in `bam_wasm`) do the same for reads.
//! `fasta`, `fastq`, `vcf`, `bed`, `gff`, `bam` and `sam` return a stream that reads one
//! record at a time, with the same fields as the native streams, so a file
//! larger than memory can be filtered, counted or summarised.
//!
//! Both read through `browser_files::ChunkReader` when the host holds the
//! file in pieces (registered bytes, or the page's chunk hook), decompressing
//! `.gz` files on the way; otherwise they fetch the file's text through
//! `__blFetch.sync`.

use std::io::{BufRead, BufReader, Cursor};
use std::sync::Arc;

use bl_core::bio_rows::{
    as_record, bed_column_name, bed_values, gff_values, named, vcf_variant, GFF_COLUMNS,
};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::line_reader::LineReader;
use bl_core::value::RecordMap;
use bl_core::value::{Arity, BioSequence, StreamFailure, StreamValue, Table, Value};

use crate::browser_files::ChunkReader;

/// Bytes asked of the host at a time: few enough calls into the page, and
/// little enough memory, for a file of any size.
const PIECE: usize = 1 << 20;

// ── Registration ────────────────────────────────────────────────

/// A path, and where the readers of `bl-bio` are there too, options.
#[cfg(feature = "files")]
const WITH_OPTIONS: Arity = Arity::Range(1, 2);
#[cfg(not(feature = "files"))]
const WITH_OPTIONS: Arity = Arity::Exact(1);

pub fn bio_wasm_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_text", Arity::Exact(1)),
        ("read_fasta", WITH_OPTIONS),
        ("read_fastq", Arity::Exact(1)),
        ("read_vcf", WITH_OPTIONS),
        ("read_bed", WITH_OPTIONS),
        ("read_gff", WITH_OPTIONS),
        ("read_gtf", Arity::Exact(1)),
        ("read_bam", WITH_OPTIONS),
        ("read_sam", WITH_OPTIONS),
        ("fasta", Arity::Range(1, 2)),
        ("fastq", Arity::Range(1, 2)),
        ("vcf", Arity::Range(1, 2)),
        ("bed", Arity::Range(1, 2)),
        ("gff", Arity::Range(1, 2)),
        ("bam", Arity::Range(1, 2)),
        ("sam", Arity::Range(1, 2)),
    ]
}

pub fn is_bio_wasm_builtin(name: &str) -> bool {
    matches!(
        name,
        "read_text"
            | "read_fasta"
            | "read_fastq"
            | "read_vcf"
            | "read_bed"
            | "read_gff"
            | "read_gtf"
            | "read_bam"
            | "read_sam"
            | "fasta"
            | "fastq"
            | "vcf"
            | "bed"
            | "gff"
            | "bam"
            | "sam"
    )
}

pub fn call_bio_wasm_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    // A region, and whatever else the options say, is for the full readers.
    // They open files themselves, and no addresses.
    #[cfg(feature = "files")]
    if matches!(
        args.get(1),
        Some(Value::Record(_) | Value::Map(_) | Value::Str(_))
    ) {
        return bl_bio::call_bio_builtin(name, args);
    }
    match name {
        "read_text" => read_text(args),
        "read_fasta" => parse_fasta(args),
        "read_fastq" => parse_fastq(args),
        "read_vcf" => parse_vcf(args),
        "read_bed" => parse_bed(args),
        "read_gff" => parse_gff(args),
        "read_gtf" => parse_gtf(args),
        "read_bam" => crate::bam_wasm::bam_table(&require_str(&args, name)?),
        "read_sam" => {
            let path = require_str(&args, name)?;
            let lines = open_lines(&path, "read_sam")?;
            crate::bam_wasm::sam(&path, lines, false)
        }
        "fasta" | "fastq" | "vcf" | "bed" | "gff" | "bam" | "sam" => stream_reader(name, args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown bio_wasm builtin: {name}"),
            None,
        )),
    }
}

fn read_text(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_text")?;
    Ok(Value::Str(fetch_file_text(&path, "read_text")?))
}

// ── Helpers ─────────────────────────────────────────────────────

fn fetch_file_text(path: &str, fn_name: &str) -> std::result::Result<String, BioLangError> {
    if let Some(result) = crate::csv::try_fetch_url(path) {
        match result {
            Ok(text) if !text.starts_with("ERROR:") => Ok(text),
            Ok(err) => Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("{fn_name}: {err}"),
                None,
            )),
            Err(e) => Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("{fn_name}: {e}"),
                None,
            )),
        }
    } else {
        Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("{fn_name}: no fetch hook available for '{path}'"),
            None,
        ))
    }
}

fn require_str(args: &[Value], fn_name: &str) -> std::result::Result<String, BioLangError> {
    match args.first() {
        Some(Value::Str(s)) => Ok(s.to_string()),
        _ => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{fn_name} expects a string path argument"),
            None,
        )),
    }
}

fn io_error(fn_name: &str, message: impl std::fmt::Display) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, format!("{fn_name}: {message}"), None)
}

fn is_gzip(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".gz") || lower.ends_with(".bgz")
}

/// The file's bytes as a buffered reader: in pieces when the host holds the
/// file that way, else its fetched text. `.gz` files are decompressed.
pub(crate) fn open_source(path: &str, fn_name: &str) -> Result<Box<dyn BufRead + Send>> {
    if let Some(reader) = ChunkReader::open(path) {
        if is_gzip(path) {
            return gunzip(path, fn_name, BufReader::with_capacity(PIECE, reader));
        }
        return Ok(Box::new(BufReader::with_capacity(PIECE, reader)));
    }
    if is_gzip(path) {
        return Err(io_error(
            fn_name,
            format!("'{path}' is compressed; add it as a file so it can be read as bytes"),
        ));
    }
    let text = fetch_file_text(path, fn_name)?;
    Ok(Box::new(Cursor::new(text.into_bytes())))
}

#[cfg(feature = "zlib")]
fn gunzip(
    _path: &str,
    _fn_name: &str,
    reader: BufReader<ChunkReader>,
) -> Result<Box<dyn BufRead + Send>> {
    let decoder = flate2::read::MultiGzDecoder::new(reader);
    Ok(Box::new(BufReader::with_capacity(PIECE, decoder)))
}

#[cfg(not(feature = "zlib"))]
fn gunzip(
    path: &str,
    fn_name: &str,
    _reader: BufReader<ChunkReader>,
) -> Result<Box<dyn BufRead + Send>> {
    Err(io_error(
        fn_name,
        format!("'{path}' is compressed, and this build cannot decompress gzip"),
    ))
}

/// A file's lines, without their line endings. A read error ends the lines
/// and is kept in `failure`, so a stream can report it and a table reader
/// can return it.
pub struct Lines {
    reader: Box<dyn BufRead + Send>,
    buf: String,
    failure: StreamFailure,
    fn_name: &'static str,
}

impl Lines {
    fn open(path: &str, fn_name: &'static str, failure: StreamFailure) -> Result<Lines> {
        let text = path.trim_start();
        let is_fasta_text =
            fn_name.ends_with("fasta") && text.starts_with('>') && text.contains('\n');
        Ok(Lines {
            reader: if is_fasta_text {
                Box::new(Cursor::new(text.as_bytes().to_vec()))
            } else {
                open_source(path, fn_name)?
            },
            buf: String::new(),
            failure,
            fn_name,
        })
    }

    /// Where a read error that ended the lines is kept.
    pub fn failure(&self) -> StreamFailure {
        self.failure.clone()
    }

    fn next_line(&mut self) -> Option<String> {
        self.buf.clear();
        match self.reader.read_line(&mut self.buf) {
            Ok(0) => None,
            Ok(_) => {
                let line = self.buf.trim_end_matches(['\n', '\r']);
                Some(line.to_string())
            }
            Err(error) => {
                self.failure.report(format!("{}: {error}", self.fn_name));
                None
            }
        }
    }
}

impl Iterator for Lines {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        self.next_line()
    }
}

/// The lines of a format with one record on each.
fn open_lines(path: &str, fn_name: &str) -> Result<LineReader> {
    Ok(LineReader::new(open_source(path, fn_name)?, fn_name, path))
}

/// A table of every record a reader yields, or the error that stopped it.
/// Each record becomes its row at once, so that none is held twice.
pub(crate) fn table_of(
    records: impl Iterator<Item = Value>,
    failure: &StreamFailure,
    columns: &[&str],
) -> Result<Value> {
    let mut rows = Vec::new();
    for record in records {
        let Value::Record(fields) = record else {
            continue;
        };
        let row = match Arc::try_unwrap(fields) {
            Ok(fields) => fields.into_values().collect(),
            Err(shared) => shared.values().cloned().collect(),
        };
        bl_core::memory::push(&mut rows, row, "the table")?;
    }
    match failure.error() {
        Some(error) => Err(error),
        None => Ok(Value::Table(Table::new(
            columns.iter().map(|c| c.to_string()).collect(),
            rows,
        ))),
    }
}

fn record(fields: Vec<(&str, Value)>) -> Value {
    let mut map = RecordMap::with_capacity(fields.len());
    for (key, value) in fields {
        map.insert(key.to_string(), value);
    }
    Value::Record(map.into())
}

// ── Streams ─────────────────────────────────────────────────────

/// `fasta(path)`, `fastq(path)`, `vcf(path)`, `bed(path)`, `gff(path)`.
fn stream_reader(name: &str, args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, name)?;
    if let Some(Value::Record(options)) = args.get(1) {
        if options.contains_key("region") {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!(
                    "{name}(): reading a region needs the file's index, which the browser \
                     version cannot use yet. Read the whole file and filter it, or use the \
                     desktop app."
                ),
                None,
            ));
        }
        if matches!(options.get("stream"), Some(Value::Bool(false))) {
            let table_reader = format!("read_{name}");
            return call_bio_wasm_builtin(&table_reader, vec![Value::Str(path.into())]);
        }
    }
    if name == "bam" {
        return crate::bam_wasm::bam_stream(&path);
    }
    if name == "sam" {
        let lines = open_lines(&path, "sam")?;
        return crate::bam_wasm::sam(&path, lines, true);
    }
    let label = format!("{name}:{path}");
    let failure = StreamFailure::new();
    let records: Box<dyn Iterator<Item = Value> + Send> = match name {
        "fasta" => Box::new(FastaRecords::new(
            Lines::open(&path, "fasta", failure.clone())?,
            true,
        )),
        "fastq" => Box::new(FastqRecords::new(Lines::open(
            &path,
            "fastq",
            failure.clone(),
        )?)),
        "vcf" => return Ok(open_lines(&path, name)?.stream(label, vcf_variant)),
        "bed" => {
            return Ok(open_lines(&path, name)?
                .stream(label, |line| as_record(bed_values(line), bed_column_name)))
        }
        _ => {
            return Ok(open_lines(&path, name)?.stream(label, |line| {
                as_record(gff_values(line), |i| GFF_COLUMNS[i].to_string())
            }))
        }
    };
    Ok(Value::Stream(StreamValue::with_failure(
        label, records, failure,
    )))
}

// ── FASTA ───────────────────────────────────────────────────────

/// FASTA records: `id`, `description`, `seq`, `length`, and `gc` when
/// `with_gc` (the stream's fields; the table has no `gc` column).
struct FastaRecords {
    lines: Lines,
    header: Option<String>,
    with_gc: bool,
}

impl FastaRecords {
    fn new(lines: Lines, with_gc: bool) -> Self {
        Self {
            lines,
            header: None,
            with_gc,
        }
    }
}

impl Iterator for FastaRecords {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        let header = match self.header.take() {
            Some(header) => header,
            None => loop {
                let line = self.lines.next_line()?;
                if let Some(header) = line.strip_prefix('>') {
                    break header.to_string();
                }
                if !line.trim().is_empty() {
                    self.lines.failure.report(format!(
                        "{}: a record starts with a line that begins with '>', and the file \
                         does not",
                        self.lines.fn_name
                    ));
                    return None;
                }
            },
        };
        let mut sequence = String::new();
        while let Some(line) = self.lines.next_line() {
            if let Some(next) = line.strip_prefix('>') {
                self.header = Some(next.to_string());
                break;
            }
            // Spaces are not part of a sequence.
            sequence.extend(line.split_whitespace());
        }
        sequence.make_ascii_uppercase();

        let header = header.trim();
        let (id, description) = match header.split_once(char::is_whitespace) {
            Some((id, desc)) => (id, desc.trim()),
            None => (header, ""),
        };
        let length = sequence.len() as i64;
        let seq = bl_core::value::sequence_value(sequence);
        let mut fields = vec![
            ("id", Value::Str(id.to_string())),
            ("description", Value::Str(description.to_string())),
        ];
        if self.with_gc {
            let gc = match &seq {
                Value::DNA(s) | Value::RNA(s) => {
                    Value::Float(bl_core::bio_core::seq_ops::gc_content(&s.data))
                }
                _ => Value::Nil,
            };
            fields.extend([("seq", seq), ("length", Value::Int(length)), ("gc", gc)]);
        } else {
            fields.extend([("seq", seq), ("length", Value::Int(length))]);
        }
        Some(record(fields))
    }
}

fn parse_fasta(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_fasta")?;
    let failure = StreamFailure::new();
    let lines = Lines::open(&path, "read_fasta", failure.clone())?;
    table_of(
        FastaRecords::new(lines, false),
        &failure,
        &["id", "description", "seq", "length"],
    )
}

// ── FASTQ ───────────────────────────────────────────────────────

/// FASTQ records: `id`, `description`, `seq`, `length`, `quality`. A record
/// cut short, or a header without '@', ends the reads with an error.
struct FastqRecords {
    lines: Lines,
    line_no: u64,
}

impl FastqRecords {
    fn new(lines: Lines) -> Self {
        Self { lines, line_no: 0 }
    }

    fn line(&mut self) -> Option<String> {
        let line = self.lines.next_line();
        if line.is_some() {
            self.line_no += 1;
        }
        line
    }

    fn fail(&self, message: String) -> Option<Value> {
        self.lines
            .failure
            .report(format!("{}: {message}", self.lines.fn_name));
        None
    }
}

impl Iterator for FastqRecords {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        let header = loop {
            let line = self.line()?;
            if !line.trim().is_empty() {
                break line;
            }
        };
        let Some(definition) = header.strip_prefix('@') else {
            return self.fail(format!("line {} should start with '@'", self.line_no));
        };
        let (Some(sequence), Some(separator), Some(quality)) =
            (self.line(), self.line(), self.line())
        else {
            return self.fail("the file ends in the middle of a record".to_string());
        };
        if !separator.starts_with('+') {
            return self.fail(format!("line {} should start with '+'", self.line_no - 1));
        }
        let (id, description) = match definition.split_once(char::is_whitespace) {
            Some((id, desc)) => (id, desc.trim()),
            None => (definition, ""),
        };
        let mut sequence = sequence.trim().to_string();
        sequence.make_ascii_uppercase();
        let quality = quality.trim();
        if quality.len() != sequence.len() {
            return self.fail(format!(
                "record '{id}' has {} bases but {} quality scores",
                sequence.len(),
                quality.len()
            ));
        }
        let length = sequence.len() as i64;
        Some(record(vec![
            ("id", Value::Str(id.to_string())),
            ("description", Value::Str(description.to_string())),
            ("seq", Value::DNA(BioSequence { data: sequence })),
            ("length", Value::Int(length)),
            ("quality", Value::Str(quality.to_string())),
        ]))
    }
}

fn parse_fastq(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_fastq")?;
    let failure = StreamFailure::new();
    let lines = Lines::open(&path, "read_fastq", failure.clone())?;
    table_of(
        FastqRecords::new(lines),
        &failure,
        &["id", "description", "seq", "length", "quality"],
    )
}

// ── VCF, BED, GFF ───────────────────────────────────────────────

fn parse_vcf(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_vcf")?;
    let variants = open_lines(&path, "read_vcf")?.all(vcf_variant)?;
    Ok(Value::List(variants.into()))
}

fn parse_bed(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_bed")?;
    let mut rows = open_lines(&path, "read_bed")?.all(bed_values)?;
    let num_fields = rows.iter().map(Vec::len).max().unwrap_or(0);
    for row in &mut rows {
        row.resize(num_fields, Value::Nil);
    }
    let columns = (0..num_fields.max(3)).map(bed_column_name).collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

fn parse_gff(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_gff")?;
    let rows = open_lines(&path, "read_gff")?.all(gff_values)?;
    let columns = GFF_COLUMNS.iter().map(|c| c.to_string()).collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

// ── GTF ─────────────────────────────────────────────────────────

/// A GTF line's attributes: `gene_id "BRCA1"; transcript_id "NM_007294";`.
fn gtf_attributes(text: &str) -> RecordMap {
    // Parse GTF attributes (col 8): key "value"; pairs
    // Format: gene_id "BRCA1"; transcript_id "NM_007294";
    let mut attrs: RecordMap = RecordMap::new();
    for item in text.split(';') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        // Split on first whitespace: key "value"
        if let Some((key, value)) = item.split_once(char::is_whitespace) {
            let key = key.trim();
            let value = value.trim().trim_matches('"');
            attrs.insert(key.to_string(), Value::Str(value.to_string()));
        } else {
            attrs.insert(item.to_string(), Value::Bool(true));
        }
    }
    attrs
}

fn parse_gtf(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args, "read_gtf")?;
    let records = open_lines(&path, "read_gtf")?.all(|line| {
        Ok(gff_values(line)?.map(|mut row| {
            if let Some(Value::Str(text)) = row.pop() {
                row.push(Value::Record(gtf_attributes(&text).into()));
            }
            named(GFF_COLUMNS.iter().map(|c| c.to_string()), row)
        }))
    })?;
    Ok(Value::List(records.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_text_reader_is_registered() {
        assert!(is_bio_wasm_builtin("read_text"));
        assert_eq!(
            bio_wasm_builtin_list()
                .into_iter()
                .find(|(name, _)| *name == "read_text")
                .map(|(_, arity)| arity),
            Some(Arity::Exact(1))
        );
    }

    #[test]
    fn browser_text_reader_validates_the_path_type() {
        let error = call_bio_wasm_builtin("read_text", vec![Value::Int(1)]).unwrap_err();
        assert_eq!(error.kind, ErrorKind::TypeError);
        assert!(error.message.contains("read_text expects a string path"));
    }
}

#[cfg(test)]
mod streaming_tests {
    use super::*;
    use crate::browser_files;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn drain(value: Value) -> Result<Vec<Value>> {
        match value {
            Value::Stream(stream) => {
                let mut out = Vec::new();
                while let Some(item) = stream.next_checked()? {
                    out.push(item);
                }
                Ok(out)
            }
            other => panic!("expected a stream, got {other:?}"),
        }
    }

    fn field(value: &Value, key: &str) -> Value {
        match value {
            Value::Record(map) => map.get(key).cloned().unwrap_or(Value::Nil),
            other => panic!("expected a record, got {other:?}"),
        }
    }

    fn call(name: &str, path: &str) -> Result<Value> {
        call_bio_wasm_builtin(name, vec![Value::Str(path.into())])
    }

    fn dna(text: &str) -> Value {
        Value::DNA(BioSequence { data: text.into() })
    }

    const FASTQ: &str = "@r1 first read\nACGT\n+\nIIII\n@r2\nggcc\n+\nJJJJ\n";

    #[test]
    fn fastq_streams_records_with_the_native_fields() {
        browser_files::register_file("stream1.fastq", FASTQ.as_bytes().to_vec());
        let reads = drain(call("fastq", "stream1.fastq").unwrap()).unwrap();
        assert_eq!(reads.len(), 2);
        assert_eq!(field(&reads[0], "id"), Value::Str("r1".into()));
        assert_eq!(
            field(&reads[0], "description"),
            Value::Str("first read".into())
        );
        assert_eq!(field(&reads[0], "seq"), dna("ACGT"));
        assert_eq!(field(&reads[0], "length"), Value::Int(4));
        assert_eq!(field(&reads[0], "quality"), Value::Str("IIII".into()));
        assert_eq!(field(&reads[1], "seq"), dna("GGCC"));
    }

    #[test]
    fn fastq_reads_gzip_files() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(FASTQ.as_bytes()).unwrap();
        browser_files::register_file("stream2.fastq.gz", gz.finish().unwrap());
        let reads = drain(call("fastq", "stream2.fastq.gz").unwrap()).unwrap();
        assert_eq!(reads.len(), 2);
        assert_eq!(field(&reads[1], "id"), Value::Str("r2".into()));
        let table = call("read_fastq", "stream2.fastq.gz").unwrap();
        assert!(matches!(table, Value::Table(t) if t.num_rows() == 2));
    }

    #[test]
    fn fastq_that_stops_mid_record_is_an_error() {
        browser_files::register_file("stream3.fastq", b"@r1\nACGT\n+\nIIII\n@r2\nAC\n".to_vec());
        let error = drain(call("fastq", "stream3.fastq").unwrap()).unwrap_err();
        assert!(
            error.message.contains("ends in the middle of a record"),
            "{}",
            error.message
        );
        let error = call("read_fastq", "stream3.fastq").unwrap_err();
        assert!(
            error.message.contains("ends in the middle of a record"),
            "{}",
            error.message
        );
    }

    #[test]
    fn fastq_with_a_bad_header_is_an_error() {
        browser_files::register_file("stream4.fastq", b"r1\nACGT\n+\nIIII\n".to_vec());
        let error = drain(call("fastq", "stream4.fastq").unwrap()).unwrap_err();
        assert!(
            error.message.contains("should start with '@'"),
            "{}",
            error.message
        );
    }

    /// A file far larger than memory: reads must come in pieces, on demand.
    #[test]
    fn streams_read_only_what_is_taken() {
        static FURTHEST: AtomicU64 = AtomicU64::new(0);
        let record = |i: u64| format!("@r{i:08}\nACGTACGT\n+\nIIIIIIII\n");
        let width = record(0).len() as u64;
        let size: u64 = 1 << 40; // a terabyte
        browser_files::set_chunk_hook(Some(Arc::new(
            move |path: &str, offset: u64, len: usize| {
                if path != "huge.fastq" {
                    return Ok(None);
                }
                let end = (offset + len as u64).min(size);
                FURTHEST.fetch_max(end, Ordering::SeqCst);
                let mut bytes = Vec::with_capacity((end - offset) as usize);
                let mut pos = offset;
                while pos < end {
                    let text = record(pos / width);
                    let from = (pos % width) as usize;
                    let take = (text.len() - from).min((end - pos) as usize);
                    bytes.extend_from_slice(&text.as_bytes()[from..from + take]);
                    pos += take as u64;
                }
                Ok(Some(bytes))
            },
        )));
        let stream = match call("fastq", "huge.fastq").unwrap() {
            Value::Stream(stream) => stream,
            other => panic!("expected a stream, got {other:?}"),
        };
        for i in 0..3 {
            let read = stream.next_checked().unwrap().unwrap();
            assert_eq!(field(&read, "id"), Value::Str(format!("r{i:08}")));
        }
        browser_files::set_chunk_hook(None);
        assert!(
            FURTHEST.load(Ordering::SeqCst) <= 4 << 20,
            "read {} bytes",
            FURTHEST.load(Ordering::SeqCst)
        );
    }

    /// Pieces smaller than a line must not change what is read.
    #[test]
    fn table_readers_join_small_pieces() {
        browser_files::set_chunk_hook(Some(Arc::new(|path: &str, offset: u64, len: usize| {
            if path != "pieces.fastq" {
                return Ok(None);
            }
            let bytes = FASTQ.as_bytes();
            let start = (offset as usize).min(bytes.len());
            let end = (start + len.min(5)).min(bytes.len());
            Ok(Some(bytes[start..end].to_vec()))
        })));
        let table = call("read_fastq", "pieces.fastq").unwrap();
        browser_files::set_chunk_hook(None);
        match table {
            Value::Table(t) => {
                assert_eq!(t.num_rows(), 2);
                assert_eq!(t.rows[1][0], Value::Str("r2".into()));
            }
            other => panic!("expected a table, got {other:?}"),
        }
    }

    #[test]
    fn fasta_vcf_bed_and_gff_stream_like_the_native_readers() {
        browser_files::register_file("s.fasta", b">a first\nACGT\nAC\n>b\nMEEPQSDPSV\n".to_vec());
        let seqs = drain(call("fasta", "s.fasta").unwrap()).unwrap();
        assert_eq!(seqs.len(), 2);
        assert_eq!(field(&seqs[0], "seq"), dna("ACGTAC"));
        assert_eq!(field(&seqs[0], "length"), Value::Int(6));
        assert_eq!(field(&seqs[0], "gc"), Value::Float(0.5));
        assert_eq!(field(&seqs[0], "description"), Value::Str("first".into()));
        assert_eq!(field(&seqs[1], "gc"), Value::Nil);

        browser_files::register_file(
            "s.vcf",
            b"##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t10\t.\tA\tG\t50\tPASS\tDP=3\n".to_vec(),
        );
        let variants = drain(call("vcf", "s.vcf").unwrap()).unwrap();
        assert!(matches!(&variants[..], [Value::Variant(v)] if v.pos == 10 && v.alt_allele == "G"));

        browser_files::register_file("s.bed", b"chr1\t5\t9\tpeak\t7\t+\n".to_vec());
        let regions = drain(call("bed", "s.bed").unwrap()).unwrap();
        assert_eq!(field(&regions[0], "start"), Value::Int(5));
        assert_eq!(field(&regions[0], "score"), Value::Int(7));
        assert_eq!(field(&regions[0], "strand"), Value::Str("+".into()));

        browser_files::register_file(
            "s.gff",
            b"chr1\tsrc\tgene\t1\t90\t.\t+\t.\tID=g1\n".to_vec(),
        );
        let features = drain(call("gff", "s.gff").unwrap()).unwrap();
        assert_eq!(field(&features[0], "type"), Value::Str("gene".into()));
        assert_eq!(field(&features[0], "score"), Value::Nil);
        assert_eq!(
            field(&features[0], "attributes"),
            Value::Str("ID=g1".into())
        );
    }

    /// What a build without the full readers (`files`) says.
    #[test]
    fn streams_say_regions_need_the_desktop_app() {
        browser_files::register_file("r.vcf", b"chr1\t10\t.\tA\tG\t50\tPASS\t.\n".to_vec());
        let options = Value::Record(
            RecordMap::from([("region".to_string(), Value::Str("chr1:1-20".into()))]).into(),
        );
        let error = stream_reader("vcf", vec![Value::Str("r.vcf".into()), options]).unwrap_err();
        assert!(error.message.contains("index"), "{}", error.message);
    }

    // ── BAM and SAM ─────────────────────────────────────────────

    const BAM: &[u8] = include_bytes!("../tests/fixtures/browser_reads.bam");
    /// What the native reader (noodles) gives for every read of `BAM`, with
    /// fields over 40 characters as their length and FNV-1a hash.
    const BAM_EXPECTED: &str = include_str!("../tests/fixtures/browser_reads.expected.tsv");

    fn cell(value: &Value) -> String {
        let text = match value {
            Value::Str(s) => s.to_string(),
            Value::Int(n) => n.to_string(),
            other => format!("{other:?}"),
        };
        if text.len() <= 40 {
            return text;
        }
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in text.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("len={};fnv={hash:016x}", text.len())
    }

    fn expected_rows() -> (Vec<String>, Vec<String>) {
        let mut lines = BAM_EXPECTED.lines().map(str::to_string);
        let header = lines
            .next()
            .unwrap()
            .split('\t')
            .map(str::to_string)
            .collect();
        (header, lines.collect())
    }

    fn record_line(value: &Value, columns: &[String]) -> String {
        columns
            .iter()
            .map(|c| cell(&field(value, c)))
            .collect::<Vec<_>>()
            .join("\t")
    }

    #[test]
    fn bam_streams_every_read_as_the_native_reader_does() {
        browser_files::register_file("fixture1.bam", BAM.to_vec());
        let (columns, expected) = expected_rows();
        let reads = drain(call("bam", "fixture1.bam").unwrap()).unwrap();
        assert_eq!(reads.len(), expected.len());
        for (read, want) in reads.iter().zip(&expected) {
            assert_eq!(&record_line(read, &columns), want);
        }
    }

    #[test]
    fn read_bam_gives_the_native_table() {
        browser_files::register_file("fixture2.bam", BAM.to_vec());
        let (columns, expected) = expected_rows();
        let Value::Table(table) = call("read_bam", "fixture2.bam").unwrap() else {
            panic!("expected a table");
        };
        // The SAM columns, then what the flag and CIGAR say.
        assert_eq!(table.columns[..columns.len()], columns[..]);
        assert_eq!(
            table.columns.len(),
            bl_core::value::ALIGNED_READ_FIELDS.len()
        );
        let got: Vec<String> = table
            .rows
            .iter()
            .map(|row| {
                row[..columns.len()]
                    .iter()
                    .map(cell)
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect();
        assert_eq!(got, expected);
        let mapped = table.col_index("is_mapped").unwrap();
        let unmapped_row = table
            .rows
            .iter()
            .find(|row| row[0] == Value::Str("unmapped1".into()))
            .unwrap();
        assert_eq!(unmapped_row[mapped], Value::Bool(false));
    }

    #[test]
    fn bam_read_in_small_pieces_is_the_same() {
        browser_files::set_chunk_hook(Some(Arc::new(|path: &str, offset: u64, len: usize| {
            if path != "pieces.bam" {
                return Ok(None);
            }
            let start = (offset as usize).min(BAM.len());
            let end = (start + len.min(7)).min(BAM.len());
            Ok(Some(BAM[start..end].to_vec()))
        })));
        let reads = drain(call("bam", "pieces.bam").unwrap());
        browser_files::set_chunk_hook(None);
        assert_eq!(reads.unwrap().len(), expected_rows().1.len());
    }

    #[test]
    fn a_bam_cut_short_is_an_error() {
        browser_files::register_file("cut.bam", BAM[..BAM.len() / 2].to_vec());
        let error = drain(call("bam", "cut.bam").unwrap()).unwrap_err();
        assert!(error.message.starts_with("bam:"), "{}", error.message);
        assert!(call("read_bam", "cut.bam").is_err());
    }

    #[test]
    fn a_file_that_is_not_bam_says_so() {
        browser_files::register_file("text.bam", b"@HD\tVN:1.6\n".to_vec());
        let error = call("bam", "text.bam").unwrap_err();
        assert!(
            error.message.contains("not a BAM file"),
            "{}",
            error.message
        );
    }

    const SAM: &str = "@HD\tVN:1.6\n@SQ\tSN:chr1\tLN:1000\nr1\t99\tchr1\t100\t60\t4M\t=\t200\t104\tACGT\tIIII\tNM:i:0\nr2\t4\t*\t0\t0\t*\t*\t0\t0\tGG\t*\n";

    #[test]
    fn sam_streams_and_reads_as_a_table() {
        browser_files::register_file("s.sam", SAM.as_bytes().to_vec());
        let reads = drain(call("sam", "s.sam").unwrap()).unwrap();
        assert_eq!(reads.len(), 2);
        assert_eq!(field(&reads[0], "qname"), Value::Str("r1".into()));
        assert_eq!(field(&reads[0], "flag"), Value::Int(99));
        assert_eq!(field(&reads[0], "pos"), Value::Int(100));
        assert_eq!(field(&reads[0], "rnext"), Value::Str("=".into()));
        assert_eq!(field(&reads[0], "tlen"), Value::Int(104));
        assert_eq!(field(&reads[1], "qual"), Value::Str("*".into()));
        let Value::Table(table) = call("read_sam", "s.sam").unwrap() else {
            panic!("expected a table");
        };
        assert_eq!(table.num_rows(), 2);
        assert_eq!(table.columns[0], "qname");
    }
}
