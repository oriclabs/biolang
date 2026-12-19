use crate::bgzf_blocks::{block_file, BlockFile};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{BioSequence, StreamFailure, StreamValue, Table, Value};

use bl_core::disk::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Hook for fetching file content (used by WASM to load local files from in-memory registry).
/// Set via `set_bio_fetch_hook()` from the WASM bridge.
thread_local! {
    static BIO_FETCH_HOOK: std::cell::RefCell<Option<Arc<dyn Fn(&str) -> std::result::Result<String, String>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Set the bio fetch hook (called from br-wasm to enable local file access).
pub fn set_bio_fetch_hook(hook: Option<Arc<dyn Fn(&str) -> std::result::Result<String, String>>>) {
    BIO_FETCH_HOOK.with(|h| *h.borrow_mut() = hook);
}

fn try_bio_fetch(path: &str) -> Option<std::result::Result<String, String>> {
    BIO_FETCH_HOOK.with(|h| {
        let hook = h.borrow();
        hook.as_ref().map(|f| f(path))
    })
}

// noodles traits for BAM record field iteration
use noodles_sam::alignment::record::Cigar as CigarTrait;
use noodles_sam::alignment::record::Sequence as SequenceTrait;

/// Resolve a file path against `BIOLANG_DATA_DIR` if configured.
/// - Absolute paths are returned as-is.
/// - Relative paths that exist in CWD are returned as-is (CWD takes priority).
/// - Otherwise, if `BIOLANG_DATA_DIR` is set, the path is resolved relative to it.
/// - If nothing matches, the original path is returned (for error messages).
pub(crate) fn resolve_data_path(path: &str) -> String {
    let p = Path::new(path);
    // Absolute paths — use directly
    if p.is_absolute() {
        return path.to_string();
    }
    // If file exists in CWD, use it (backwards compatible default)
    if disk::exists(p) {
        return path.to_string();
    }
    // Check BIOLANG_DATA_DIR
    if let Ok(data_dir) = std::env::var("BIOLANG_DATA_DIR") {
        if !data_dir.is_empty() {
            let resolved = PathBuf::from(&data_dir).join(path);
            if disk::exists(&resolved) {
                return resolved.to_string_lossy().to_string();
            }
        }
    }
    // Fallback: return original (will produce "file not found" at the call site)
    path.to_string()
}

/// Resolve a write path against `BIOLANG_DATA_DIR` if configured.
/// - Absolute paths are returned as-is.
/// - If `BIOLANG_DATA_DIR` is set and the path is relative, writes into data dir.
/// - Otherwise, writes to CWD (default behavior).
fn resolve_write_path(path: &str) -> String {
    let p = Path::new(path);
    if p.is_absolute() {
        return path.to_string();
    }
    if let Ok(data_dir) = std::env::var("BIOLANG_DATA_DIR") {
        if !data_dir.is_empty() {
            let resolved = PathBuf::from(&data_dir).join(path);
            // Ensure parent directory exists
            if let Some(parent) = resolved.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            return resolved.to_string_lossy().to_string();
        }
    }
    path.to_string()
}

/// Read a FASTA file, returning a Stream of records.
/// Each record is a Record { id: Str, description: Str, seq: DNA(...), length: Int }.
/// Supports .gz compressed files. FASTA text, such as `ncbi_sequence()` gives,
/// is read itself.
pub fn read_fasta(path: &str) -> Result<Value> {
    if is_fasta_text(path) {
        return read_fasta_from_text(path.trim_start(), "text");
    }
    let path = resolve_data_path(path);
    let path_obj = Path::new(&path);
    if !disk::exists(path_obj) {
        // Try fetch hook (WASM local file registry)
        if let Some(Ok(text)) = try_bio_fetch(&path) {
            if !text.starts_with("ERROR:") {
                return read_fasta_from_text(&text, &path);
            }
        }
        return Err(BioLangError::runtime(
            bl_core::error::ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }

    check_format_mismatch(&path, "fasta")?;

    let label = format!("fasta:{path}");
    let file = open_file(&path)?;

    if path.ends_with(".gz") {
        let decoder = flate2::read::MultiGzDecoder::new(file);
        let buf = BufReader::new(decoder);
        let reader = noodles_fasta::io::Reader::new(buf);
        Ok(fasta_stream(label, reader))
    } else {
        // A default BufReader holds 8 KiB, so a chromosome is fetched in a
        // hundred-odd round trips. Sequence files are large by nature; a bigger
        // window costs a quarter megabyte and saves most of those.
        let buf = BufReader::with_capacity(256 * 1024, file);
        let reader = noodles_fasta::io::Reader::new(buf);
        Ok(fasta_stream(label, reader))
    }
}

/// Whether a string is FASTA text rather than a path: a header and a line after it.
pub fn is_fasta_text(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('>') && text.contains('\n')
}

/// Parse FASTA from an in-memory string.
fn read_fasta_from_text(text: &str, path: &str) -> Result<Value> {
    let cursor = std::io::Cursor::new(text.as_bytes().to_vec());
    let reader = noodles_fasta::io::Reader::new(BufReader::new(cursor));
    let label = format!("fasta:{path}");
    Ok(fasta_stream(label, reader))
}

/// Compute aggregate FASTA statistics in a single native pass.
/// Returns a Record with: count, total_bp, mean_length, median_length, min_length, max_length,
/// n50, mean_gc, lengths (List[Int]), gc_values (List[Float]).
pub fn fasta_stats(path: &str) -> Result<Value> {
    let stream = read_fasta(path)?;
    let s = match stream {
        Value::Stream(s) => s,
        _ => unreachable!(),
    };

    // Stream without materializing full records — collect only lengths and gc values
    let mut lengths: Vec<i64> = Vec::new();
    let mut gc_values: Vec<f64> = Vec::new();
    let mut total_bp: i64 = 0;
    let mut gc_sum: f64 = 0.0;

    while let Some(item) = s.next_checked()? {
        if let Value::Record(rec) = item {
            let len = match rec.get("length") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            };
            let gc = match rec.get("gc") {
                Some(Value::Float(f)) => *f,
                _ => 0.0,
            };
            bl_core::memory::room(&mut lengths, "the result")?;
            lengths.push(len);
            gc_values.push(gc);
            total_bp += len;
            gc_sum += gc;
        }
    }

    let count = lengths.len();

    if count == 0 {
        let mut map = RecordMap::new();
        map.insert("count".to_string(), Value::Int(0));
        map.insert("total_bp".to_string(), Value::Int(0));
        map.insert("mean_length".to_string(), Value::Float(0.0));
        map.insert("median_length".to_string(), Value::Float(0.0));
        map.insert("min_length".to_string(), Value::Int(0));
        map.insert("max_length".to_string(), Value::Int(0));
        map.insert("n50".to_string(), Value::Int(0));
        map.insert("mean_gc".to_string(), Value::Float(0.0));
        map.insert("lengths".to_string(), Value::List((vec![]).into()));
        map.insert("gc_values".to_string(), Value::List((vec![]).into()));
        return Ok(Value::Record((map).into()));
    }

    let mean_length = total_bp as f64 / count as f64;
    let mean_gc = gc_sum / count as f64;

    // Sort for median and N50
    let mut sorted = lengths.clone();
    sorted.sort_unstable();

    let median_length = if count.is_multiple_of(2) {
        (sorted[count / 2 - 1] + sorted[count / 2]) as f64 / 2.0
    } else {
        sorted[count / 2] as f64
    };

    let min_length = sorted[0];
    let max_length = sorted[count - 1];

    let n50 = bio_core::seq_ops::n50(&sorted);

    let mut map = RecordMap::new();
    map.insert("count".to_string(), Value::Int(count as i64));
    map.insert("total_bp".to_string(), Value::Int(total_bp));
    map.insert("mean_length".to_string(), Value::Float(mean_length));
    map.insert("median_length".to_string(), Value::Float(median_length));
    map.insert("min_length".to_string(), Value::Int(min_length));
    map.insert("max_length".to_string(), Value::Int(max_length));
    map.insert("n50".to_string(), Value::Int(n50));
    map.insert("mean_gc".to_string(), Value::Float(mean_gc));
    map.insert(
        "lengths".to_string(),
        Value::List(
            lengths
                .into_iter()
                .map(Value::Int)
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert(
        "gc_values".to_string(),
        Value::List(
            gc_values
                .into_iter()
                .map(Value::Float)
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    Ok(Value::Record((map).into()))
}

/// Read a FASTA file eagerly, returning a Table.
/// Columns: id, description, seq, length.
/// For large files, prefer the streaming `read_fasta()` instead.
pub fn read_fasta_table(path: &str) -> Result<Value> {
    let stream = read_fasta(path)?;
    let items = match stream {
        Value::Stream(s) => s.try_collect_all()?,
        _ => unreachable!(),
    };
    let columns = vec![
        "id".into(),
        "description".into(),
        "seq".into(),
        "length".into(),
    ];
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        if let Value::Record(map) = item {
            bl_core::memory::room(&mut rows, "the result")?;
            rows.push(vec![
                map.get("id").cloned().unwrap_or(Value::Nil),
                map.get("description").cloned().unwrap_or(Value::Nil),
                map.get("seq").cloned().unwrap_or(Value::Nil),
                map.get("length").cloned().unwrap_or(Value::Nil),
            ]);
        }
    }
    Ok(Value::Table(Table::new(columns, rows)))
}

/// Read a FASTQ file, returning a Stream of records.
/// Each record is a Record { id: Str, description: Str, seq: DNA(...), length: Int, quality: Str }.
/// Supports .gz compressed files.
pub fn read_fastq(path: &str) -> Result<Value> {
    let path = resolve_data_path(path);
    let path_obj = Path::new(&path);
    if !disk::exists(path_obj) {
        // Try fetch hook (WASM local file registry)
        if let Some(Ok(text)) = try_bio_fetch(&path) {
            if !text.starts_with("ERROR:") {
                let cursor = std::io::Cursor::new(text.as_bytes().to_vec());
                let reader = noodles_fastq::io::Reader::new(BufReader::new(cursor));
                let label = format!("fastq:{path}");
                return Ok(fastq_stream(label, reader));
            }
        }
        return Err(BioLangError::runtime(
            bl_core::error::ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }

    check_format_mismatch(&path, "fastq")?;

    let label = format!("fastq:{path}");
    let file = open_file(&path)?;

    if path.ends_with(".gz") {
        let decoder = flate2::read::MultiGzDecoder::new(file);
        let buf = BufReader::new(decoder);
        let reader = noodles_fastq::io::Reader::new(buf);
        Ok(fastq_stream(label, reader))
    } else {
        let buf = BufReader::new(file);
        let reader = noodles_fastq::io::Reader::new(buf);
        Ok(fastq_stream(label, reader))
    }
}

/// Peek at the first non-empty byte of a file to detect format mismatches.
/// Returns the first non-whitespace byte, or None if the file is empty.
fn peek_first_byte(path: &str) -> Option<u8> {
    use std::io::Read;
    let mut file = File::open(path).ok()?;
    // For .gz files, decompress first
    if path.ends_with(".gz") {
        let mut decoder = flate2::read::MultiGzDecoder::new(file);
        let mut buf = [0u8; 1];
        loop {
            match decoder.read(&mut buf) {
                Ok(0) => return None,
                Ok(_) => {
                    if !buf[0].is_ascii_whitespace() {
                        return Some(buf[0]);
                    }
                }
                Err(_) => return None,
            }
        }
    } else {
        let mut buf = [0u8; 1];
        loop {
            match file.read(&mut buf) {
                Ok(0) => return None,
                Ok(_) => {
                    if !buf[0].is_ascii_whitespace() {
                        return Some(buf[0]);
                    }
                }
                Err(_) => return None,
            }
        }
    }
}

/// Refuse a BAM file handed to a SAM reader. BAM is BGZF: gzip (1f 8b) with
/// the `BC` extra field, which a SAM reader would otherwise decompress, or
/// read as text, and find no alignment lines in.
pub(crate) fn check_not_bam(path: &str, func: &str) -> Result<()> {
    use std::io::Read;
    let Ok(mut file) = File::open(path) else {
        return Ok(());
    };
    let mut head = [0u8; 18];
    let mut got = 0;
    while got < head.len() {
        match file.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    let is_bgzf = got >= 16
        && head[0] == 0x1f
        && head[1] == 0x8b
        && head[3] & 0x04 != 0
        && head[12] == b'B'
        && head[13] == b'C';
    if is_bgzf {
        let mut text = String::new();
        let _ = flate2::read::MultiGzDecoder::new(
            File::open(path)
                .map_err(|e| BioLangError::runtime(ErrorKind::IOError, e.to_string(), None))?,
        )
        .take(4)
        .read_to_string(&mut text);
        if text.starts_with("BAM") {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{func}(): this is a BAM file; use bam() or read_bam()"),
                None,
            ));
        }
    }
    Ok(())
}

/// Check format magic byte and return an error if it looks like the wrong format.
pub(crate) fn check_format_mismatch(path: &str, expected: &str) -> Result<()> {
    let byte = match peek_first_byte(path) {
        Some(b) => b,
        None => return Ok(()), // empty file — let the reader handle it
    };
    if matches!(expected, "bam" | "sam") && byte == b'C' {
        let mut magic = [0u8; 4];
        let is_cram = File::open(path)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
            .is_ok()
            && &magic == b"CRAM";
        if is_cram {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!(
                    "{expected}(): file is CRAM, not {}. Use read_cram() or cram(), with \
                     {{reference: \"genome.fa\"}} for the genome it was compressed against",
                    expected.to_uppercase()
                ),
                None,
            ));
        }
    }

    let hint = match (expected, byte) {
        // FASTA expects '>', got '@' (FASTQ)
        ("fasta", b'@') => {
            Some("file appears to be FASTQ format (starts with @), not FASTA. Use fastq() instead")
        }
        // FASTQ expects '@', got '>' (FASTA)
        ("fastq", b'>') => {
            Some("file appears to be FASTA format (starts with >), not FASTQ. Use fasta() instead")
        }
        // FASTA/FASTQ got tab-separated data (BED/VCF/GFF/SAM/TSV)
        ("fasta", b) if b != b'>' && b != b';' => {
            // Check if it looks like a tabular format
            if b == b'#' || b.is_ascii_alphanumeric() {
                // Could be many things — only warn for clearly wrong formats
                None
            } else {
                None
            }
        }
        ("fastq", b) if b != b'@' && b != b'#' => {
            if b == b'>' {
                Some("file appears to be FASTA format (starts with >), not FASTQ. Use fasta() instead")
            } else {
                None
            }
        }
        // BED/GFF/VCF/SAM: got '>' (FASTA) or '@' without tab (FASTQ)
        ("bed", b'>') => Some("file appears to be FASTA format, not BED. Use fasta() instead"),
        ("bed", b'@') => {
            Some("file appears to be FASTQ or SAM format, not BED. Use fastq() or sam() instead")
        }
        ("gff", b'>') => Some("file appears to be FASTA format, not GFF. Use fasta() instead"),
        ("gff", b'@') => {
            Some("file appears to be FASTQ or SAM format, not GFF. Use fastq() or sam() instead")
        }
        ("vcf", b'>') => Some("file appears to be FASTA format, not VCF. Use fasta() instead"),
        ("vcf", b'@') => {
            Some("file appears to be FASTQ or SAM format, not VCF. Use fastq() or sam() instead")
        }
        ("sam", b'>') => Some("file appears to be FASTA format, not SAM. Use fasta() instead"),
        // BAM expects BAM magic (0x42='B')
        ("bam", b'>') => Some("file appears to be FASTA format, not BAM. Use fasta() instead"),
        ("bam", b'@') => {
            Some("file appears to be SAM (text) format, not BAM (binary). Use sam() instead")
        }
        // SAM expects '@' header or tab-separated alignment
        ("sam", b'B') => {
            Some("file appears to be BAM (binary) format, not SAM (text). Use bam() instead")
        }
        _ => None,
    };

    if let Some(msg) = hint {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{expected}(): {msg}"),
            None,
        ));
    }
    Ok(())
}

/// Read a FASTQ file eagerly, returning a Table.
/// Columns: id, description, seq, length, quality.
/// For large files, prefer the streaming `read_fastq()` instead.
pub fn read_fastq_table(path: &str) -> Result<Value> {
    let stream = read_fastq(path)?;
    let items = match stream {
        Value::Stream(s) => s.try_collect_all()?,
        _ => unreachable!(),
    };
    let total = items.len();
    let show_progress = total >= 10000 && bl_core::term::live_progress();
    if total >= 50000 {
        eprintln!(
            "{} read_fastq() is loading {} reads into memory. \
            For large files, use fastq() for streaming: \
            fastq(\"file.fq.gz\") |> filter(...) |> kmer_count(k)",
            bl_core::term::warning_label(),
            total
        );
    }
    let columns = vec![
        "id".into(),
        "description".into(),
        "seq".into(),
        "length".into(),
        "quality".into(),
    ];
    let mut rows = Vec::with_capacity(total);
    for (i, item) in items.into_iter().enumerate() {
        if show_progress && (i % 20000 == 0) {
            eprint!("\r\x1b[2Kread_fastq: loading {}/{} reads...", i, total);
        }
        if let Value::Record(map) = item {
            bl_core::memory::room(&mut rows, "the result")?;
            rows.push(vec![
                map.get("id").cloned().unwrap_or(Value::Nil),
                map.get("description").cloned().unwrap_or(Value::Nil),
                map.get("seq").cloned().unwrap_or(Value::Nil),
                map.get("length").cloned().unwrap_or(Value::Nil),
                map.get("quality").cloned().unwrap_or(Value::Nil),
            ]);
        }
    }
    if show_progress {
        eprint!("\r\x1b[2K"); // clear progress line
    }
    Ok(Value::Table(Table::new(columns, rows)))
}

fn open_file(path: &str) -> Result<File> {
    let path = resolve_data_path(path);
    File::open(&path).map_err(|e| {
        BioLangError::runtime(
            bl_core::error::ErrorKind::IOError,
            format!("cannot open file '{path}': {e}"),
            None,
        )
    })
}

/// Owns the FASTA reader and yields Value records one at a time.
/// Replicates the logic from noodles Records iterator but with ownership.
struct FastaIter<R: std::io::BufRead> {
    reader: noodles_fasta::io::Reader<R>,
    line_buf: String,
    label: String,
    records: usize,
    failure: StreamFailure,
}

impl<R: std::io::BufRead> FastaIter<R> {
    fn new(reader: noodles_fasta::io::Reader<R>, label: String, failure: StreamFailure) -> Self {
        Self {
            reader,
            line_buf: String::new(),
            label,
            records: 0,
            failure,
        }
    }

    /// End the stream, saying which record could not be read and why.
    fn fail(&self, error: impl std::fmt::Display) -> Option<Value> {
        self.failure.report(format!(
            "{}: record {} is not valid FASTA: {error}",
            self.label,
            self.records + 1
        ));
        None
    }
}

/// A stream of FASTA records that ends with an error, not quietly, at a record
/// it cannot read.
fn fasta_stream<R: std::io::BufRead + Send + 'static>(
    label: String,
    reader: noodles_fasta::io::Reader<R>,
) -> Value {
    let failure = StreamFailure::new();
    let records = FastaIter::new(reader, label.clone(), failure.clone());
    Value::Stream(StreamValue::with_failure(label, Box::new(records), failure))
}

impl<R: std::io::BufRead + Send> Iterator for FastaIter<R> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        // Read definition line (>name description), after blank lines
        loop {
            self.line_buf.clear();
            match self.reader.read_definition(&mut self.line_buf) {
                Ok(0) => return None, // EOF
                Ok(_) if self.line_buf.trim().is_empty() => {}
                Ok(_) => break,
                Err(error) => return self.fail(bl_core::line_reader::unreadable(&error)),
            }
        }
        // Only the file's first line can be something else: the sequence
        // before any other '>' takes the lines up to it.
        if !self.line_buf.starts_with('>') {
            return self.fail("a record starts with a line that begins with '>'");
        }

        // Parse definition to extract name and description
        // The definition line starts with '>', which we strip
        let def_line = self.line_buf.trim().trim_start_matches('>');
        let (name, description) = if let Some(idx) = def_line.find(|c: char| c.is_whitespace()) {
            (
                def_line[..idx].to_string(),
                def_line[idx..].trim().to_string(),
            )
        } else {
            (def_line.to_string(), String::new())
        };

        // Read sequence
        let mut seq_buf = Vec::new();
        match self.reader.read_sequence(&mut seq_buf) {
            Ok(_) => {
                // Uppercased in place, over bytes. `to_uppercase` applies the
                // full Unicode case rules and allocates a second string to do
                // it; sequence data is ASCII, where the rule is one bit. On a
                // megabase record that difference is most of the parse.
                let mut seq_buf = seq_buf;
                seq_buf.make_ascii_uppercase();
                // Spaces and tabs are not part of a sequence.
                if seq_buf.iter().any(u8::is_ascii_whitespace) {
                    seq_buf.retain(|b| !b.is_ascii_whitespace());
                }
                let seq_str = match String::from_utf8(seq_buf) {
                    Ok(text) => text,
                    // Not UTF-8, so fall back to the lossy path. Non-ASCII
                    // bytes are left as they are rather than case-folded.
                    Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
                };
                let seq_len = seq_str.len() as i64;
                let seq = bl_core::value::sequence_value(seq_str);
                // A protein has no GC content.
                let gc = match &seq {
                    Value::Protein(_) => Value::Nil,
                    Value::DNA(s) | Value::RNA(s) => {
                        Value::Float(bio_core::seq_ops::gc_content(&s.data))
                    }
                    _ => Value::Nil,
                };

                let mut map = RecordMap::with_capacity(5);
                map.insert("id".to_string(), Value::Str(name));
                map.insert("description".to_string(), Value::Str(description));
                map.insert("seq".to_string(), seq);
                map.insert("length".to_string(), Value::Int(seq_len));
                map.insert("gc".to_string(), gc);
                self.records += 1;
                Some(Value::Record((map).into()))
            }
            Err(error) => self.fail(error),
        }
    }
}

/// Owns the FASTQ reader and yields Value records one at a time.
struct FastqIter<R: std::io::BufRead> {
    reader: noodles_fastq::io::Reader<R>,
    record_buf: noodles_fastq::Record,
    label: String,
    records: usize,
    failure: StreamFailure,
}

impl<R: std::io::BufRead> FastqIter<R> {
    fn new(reader: noodles_fastq::io::Reader<R>, label: String, failure: StreamFailure) -> Self {
        Self {
            reader,
            record_buf: noodles_fastq::Record::default(),
            label,
            records: 0,
            failure,
        }
    }
}

/// A stream of FASTQ records that ends with an error, not quietly, at a record
/// it cannot read: a damaged or truncated file must not read as a shorter one.
fn fastq_stream<R: std::io::BufRead + Send + 'static>(
    label: String,
    reader: noodles_fastq::io::Reader<R>,
) -> Value {
    let failure = StreamFailure::new();
    let records = FastqIter::new(reader, label.clone(), failure.clone());
    Value::Stream(StreamValue::with_failure(label, Box::new(records), failure))
}

/// Passes the blank lines some programs leave between records or at the end.
pub(crate) fn skip_blank_lines(reader: &mut impl std::io::BufRead) -> std::io::Result<()> {
    loop {
        let ready = reader.fill_buf()?;
        let blank = ready
            .iter()
            .take_while(|b| matches!(b, b'\n' | b'\r'))
            .count();
        let more = blank > 0 && blank == ready.len();
        reader.consume(blank);
        if !more {
            return Ok(());
        }
    }
}

impl<R: std::io::BufRead + Send> Iterator for FastqIter<R> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        if let Err(error) = skip_blank_lines(self.reader.get_mut()) {
            self.failure.report(format!(
                "{}: record {}: {}",
                self.label,
                self.records + 1,
                bl_core::line_reader::unreadable(&error)
            ));
            return None;
        }
        match self.reader.read_record(&mut self.record_buf) {
            Ok(0) => None, // EOF
            Ok(_) => {
                let name = self.record_buf.name().to_string();
                let (bases, scores) = (
                    self.record_buf.sequence().len(),
                    self.record_buf.quality_scores().len(),
                );
                if bases != scores {
                    self.failure.report(format!(
                        "{}: record {} ('{name}') has {bases} bases but {scores} quality scores",
                        self.label,
                        self.records + 1
                    ));
                    return None;
                }
                let description = self.record_buf.description().to_string();
                let seq_str = String::from_utf8_lossy(self.record_buf.sequence()).to_uppercase();
                let quality = String::from_utf8_lossy(self.record_buf.quality_scores()).to_string();
                let seq_len = seq_str.len() as i64;

                let mut map = RecordMap::new();
                map.insert("id".to_string(), Value::Str(name));
                map.insert("description".to_string(), Value::Str(description));
                map.insert("seq".to_string(), Value::DNA(BioSequence { data: seq_str }));
                map.insert("length".to_string(), Value::Int(seq_len));
                map.insert("quality".to_string(), Value::Str(quality));
                self.records += 1;
                Some(Value::Record((map).into()))
            }
            Err(error) => {
                self.failure.report(format!(
                    "{}: record {} is not valid FASTQ: {error}",
                    self.label,
                    self.records + 1
                ));
                None
            }
        }
    }
}

/// A text file for a reader that works line by line: found through
/// `BIOLANG_DATA_DIR` as every reader's is, and decompressed when its name
/// ends in `.gz` or `.bgz`.
pub fn open_text(path: &str, func: &str) -> Result<Box<dyn std::io::BufRead + Send>> {
    let path = resolve_data_path(path);
    let file = File::open(&path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}(): cannot open '{path}': {e}"),
            None,
        )
    })?;
    if path.ends_with(".gz") || path.ends_with(".bgz") {
        Ok(Box::new(BufReader::new(flate2::read::MultiGzDecoder::new(
            file,
        ))))
    } else {
        Ok(Box::new(BufReader::with_capacity(256 * 1024, file)))
    }
}

/// Write a text file piece by piece, compressed when its name ends in `.gz`
/// or `.bgz`, as the format writers do. `next` gives the
/// pieces until it returns `None`.
pub fn write_text_pieces(
    path: &str,
    mut next: impl FnMut() -> Result<Option<String>>,
) -> Result<()> {
    use std::io::Write;
    // The first piece comes before the file is made, so that a wrong
    // argument leaves no empty file behind.
    let mut piece = next()?;
    let mut file = OutputFile::create(&resolve_write_path(path))?;
    while let Some(text) = piece {
        file.write_all(text.as_bytes()).map_err(io_error)?;
        piece = next()?;
    }
    file.finish()
}

use bl_core::bio_rows::GFF_COLUMNS;
use bl_core::bio_rows::{as_record, bedgraph_values, gff_values, named, sam_read, vcf_variant};
pub(crate) use bl_core::bio_rows::{bed_column_name, bed_values, BED_COLUMNS};
use bl_core::line_reader::{Line, LineReader, Parsed};
use bl_core::new_file::NewFile;

/// Read a BED file (BED3/BED6/BED12), returning a Table.
/// Supports `.gz` / `.bgz` compressed files.
pub fn read_bed(path: &str) -> Result<Value> {
    bed_table(open_lines(path, "read_bed", "bed")?)
}

/// The rows of BED lines. The region readers hand this the lines an index
/// query selected, so both paths build rows the same way.
pub(crate) fn bed_table(lines: LineReader) -> Result<Value> {
    let mut rows = lines.all(bed_values)?;
    let num_fields = rows.iter().map(Vec::len).max().unwrap_or(0);
    // Lines may carry different numbers of the optional columns; a short one
    // leaves the columns it lacks empty.
    for row in &mut rows {
        row.resize(num_fields, Value::Nil);
    }
    let columns: Vec<String> = (0..num_fields.max(3)).map(bed_column_name).collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

/// Read a GFF3 file, returning a Table.
/// Supports `.gz` / `.bgz` compressed files and stops at the `##FASTA` pragma.
pub fn read_gff(path: &str) -> Result<Value> {
    gff_table(open_lines(path, "read_gff", "gff")?)
}

/// Read a GTF file as records whose attributes are records too.
pub fn read_gtf(path: &str) -> Result<Value> {
    let records = open_lines(path, "read_gtf", "gff")?.all(bl_core::bio_rows::gtf_record)?;
    Ok(Value::List(records.into()))
}

/// The rows of GFF lines, as [`bed_table`] for BED.
pub(crate) fn gff_table(lines: LineReader) -> Result<Value> {
    let columns = GFF_COLUMNS.iter().map(|c| c.to_string()).collect();
    Ok(Value::Table(Table::new(columns, lines.all(gff_values)?)))
}

/// Read a VCF file, returning a List of Variant values.
/// Supports `.gz` / `.bgz` compressed files.
pub fn read_vcf(path: &str) -> Result<Value> {
    vcf_list(open_lines(path, "read_vcf", "vcf")?)
}

/// The variants of a BCF file: the same list `read_vcf` gives for the VCF
/// it stands for.
pub fn read_bcf(path: &str) -> Result<Value> {
    let file = open_file(path)?;
    let mut bcf = crate::bcf::BcfReader::new(crate::bcf::decoder(BufReader::with_capacity(
        1 << 16,
        file,
    ))?)?;
    let mut variants = Vec::new();
    bcf.for_each_line(|line| {
        if let Line::Record(v) = vcf_variant(line).map_err(|e| {
            BioLangError::runtime(ErrorKind::IOError, format!("read_bcf(): {e}"), None)
        })? {
            variants.push(v);
        }
        Ok(())
    })?;
    Ok(Value::List(variants.into()))
}

/// A BCF file as VCF text: the header and up to `most` records (all when 0),
/// how many, whether that is all, and why it stopped early if it did.
pub fn bcf_vcf_text(path: &str, most: usize) -> Result<(String, usize, bool, Option<String>)> {
    let file = open_file(path)?;
    let mut bcf = crate::bcf::BcfReader::new(crate::bcf::decoder(BufReader::with_capacity(
        1 << 16,
        file,
    ))?)?;
    Ok(bcf.to_vcf(most))
}

/// A BCF as VCF text a piece at a time, for a program that shows VCF and
/// reads a large file in parts: the header first, then whole records, about
/// `chars` characters each time, until the file ends.
pub struct VcfPieces {
    bcf: crate::bcf::BcfReader<Box<dyn std::io::Read>>,
    read: std::rc::Rc<std::cell::Cell<u64>>,
    header: bool,
    line: String,
    /// The records given so far.
    pub records: usize,
    /// Whether the last record has been given.
    pub done: bool,
}

/// A reader that counts the bytes it reads.
struct Counted<R> {
    inner: R,
    read: std::rc::Rc<std::cell::Cell<u64>>,
}

impl<R: std::io::Read> std::io::Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read.set(self.read.get() + n as u64);
        Ok(n)
    }
}

impl VcfPieces {
    pub fn open(path: &str) -> Result<Self> {
        let read = std::rc::Rc::new(std::cell::Cell::new(0));
        let file = Counted {
            inner: open_file(path)?,
            read: read.clone(),
        };
        let bcf = crate::bcf::BcfReader::new(crate::bcf::decoder(BufReader::with_capacity(
            1 << 16,
            file,
        ))?)?;
        Ok(Self {
            bcf,
            read,
            header: false,
            line: String::new(),
            records: 0,
            done: false,
        })
    }

    /// The next piece: the header, then records whose text comes to about
    /// `chars` characters (at least one record). Empty once done. A record
    /// that cannot be read is an error, after the records before it.
    pub fn next(&mut self, chars: usize) -> Result<String> {
        let mut out = String::new();
        if !self.header {
            self.header = true;
            out.push_str(self.bcf.header());
            out.push('\n');
        }
        while !self.done && (out.len() < chars || self.records == 0) {
            if self.bcf.next_line(&mut self.line)? {
                out.push_str(&self.line);
                out.push('\n');
                self.records += 1;
            } else {
                self.done = true;
            }
        }
        Ok(out)
    }

    /// The bytes of the file read so far.
    pub fn bytes_read(&self) -> u64 {
        self.read.get()
    }

    /// Records from now on end after INFO, or have FORMAT and the samples
    /// again ([`crate::bcf::BcfReader::set_sites_only`]).
    pub fn set_sites_only(&mut self, on: bool) {
        self.bcf.set_sites_only(on);
    }
}

/// The variants of VCF lines, as [`bed_table`] for BED.
pub(crate) fn vcf_list(lines: LineReader) -> Result<Value> {
    Ok(Value::List(lines.all(vcf_variant)?.into()))
}

/// A file's lines for the formats with a record on each, decompressed if its
/// name ends in `.gz` or `.bgz`.
pub(crate) fn open_lines(path: &str, func: &str, format: &str) -> Result<LineReader> {
    let path = resolve_data_path(path);
    // A file the host holds in memory.
    if let Some(Ok(text)) = try_bio_fetch(&path) {
        if !text.starts_with("ERROR:") {
            let text = std::io::Cursor::new(text.into_bytes());
            return Ok(LineReader::new(Box::new(text), func, &path));
        }
    }
    check_format_mismatch(&path, format)?;
    Ok(LineReader::new(open_text(&path, func)?, func, &path))
}

fn read_file_content(path: &str, func: &str) -> Result<String> {
    let path = resolve_data_path(path);
    let path_obj = Path::new(&path);
    if !disk::exists(path_obj) {
        // Try fetch hook (WASM local file registry)
        if let Some(Ok(text)) = try_bio_fetch(&path) {
            if !text.starts_with("ERROR:") {
                return Ok(text);
            }
        }
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }
    bl_core::memory::ensure_file(&path, &format!("{func}()"))?;
    check_format_mismatch(&path, func)?;
    bl_core::disk::read_to_string(&path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}(): cannot read file '{path}': {e}"),
            None,
        )
    })
}

fn parse_int_field(s: &str) -> Value {
    s.parse::<i64>()
        .map(Value::Int)
        .unwrap_or_else(|_| Value::Str(s.to_string()))
}

// ── validate() ──────────────────────────────────────────────────

/// Auto-detect format from extension and validate a bio file.
/// Returns Record { valid, format, errors, lines_checked }.
pub fn validate_file(path: &str) -> Result<Value> {
    let path_obj = Path::new(path);
    if !disk::exists(path_obj) {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }

    let name = path.to_lowercase();
    let format = if name.ends_with(".fasta")
        || name.ends_with(".fa")
        || name.ends_with(".fna")
        || name.ends_with(".fasta.gz")
        || name.ends_with(".fa.gz")
    {
        "fasta"
    } else if name.ends_with(".fastq")
        || name.ends_with(".fq")
        || name.ends_with(".fastq.gz")
        || name.ends_with(".fq.gz")
    {
        "fastq"
    } else if name.ends_with(".vcf") || name.ends_with(".vcf.gz") {
        "vcf"
    } else if name.ends_with(".bed") {
        "bed"
    } else if name.ends_with(".gff") || name.ends_with(".gff3") || name.ends_with(".gtf") {
        "gff"
    } else if name.ends_with(".bam") {
        "bam"
    } else if name.ends_with(".sam") {
        "sam"
    } else if name.ends_with(".maf") || name.ends_with(".maf.gz") {
        "maf"
    } else if name.ends_with(".bedgraph") || name.ends_with(".bdg") {
        "bedgraph"
    } else {
        "unknown"
    };

    let mut errors: Vec<Value> = Vec::new();
    let mut lines_checked: i64 = 0;

    match format {
        "fasta" => {
            let content = read_file_content(path, "validate")?;
            let mut in_seq = false;
            for (i, line) in content.lines().enumerate() {
                lines_checked = (i + 1) as i64;
                if line.is_empty() {
                    continue;
                }
                if line.starts_with('>') {
                    if line.len() < 2 {
                        errors.push(Value::Str(format!("line {}: empty header", i + 1)));
                    }
                    in_seq = true;
                } else if in_seq {
                    if !line
                        .chars()
                        .all(|c| "ACGTNacgtnRYSWKMBDHVryswkmbdhv.-".contains(c))
                    {
                        errors.push(Value::Str(format!(
                            "line {}: invalid character in sequence",
                            i + 1
                        )));
                    }
                } else {
                    errors.push(Value::Str(format!(
                        "line {}: sequence data before first header",
                        i + 1
                    )));
                }
                if errors.len() >= 20 {
                    break;
                }
            }
            if lines_checked == 0 {
                errors.push(Value::Str("empty file".into()));
            }
        }
        "fastq" => {
            let content = read_file_content(path, "validate")?;
            let lines: Vec<&str> = content.lines().collect();
            lines_checked = lines.len() as i64;
            if !lines.len().is_multiple_of(4) && !lines.is_empty() {
                errors.push(Value::Str(format!(
                    "line count {} not divisible by 4",
                    lines.len()
                )));
            }
            for (i, chunk) in lines.chunks(4).enumerate() {
                if chunk.len() < 4 {
                    break;
                }
                let line_num = i * 4 + 1;
                if !chunk[0].starts_with('@') {
                    errors.push(Value::Str(format!(
                        "line {line_num}: header should start with @"
                    )));
                }
                if !chunk[2].starts_with('+') {
                    errors.push(Value::Str(format!(
                        "line {}: separator should start with +",
                        line_num + 2
                    )));
                }
                if chunk[1].len() != chunk[3].len() {
                    errors.push(Value::Str(format!(
                        "line {}: sequence/quality length mismatch ({} vs {})",
                        line_num,
                        chunk[1].len(),
                        chunk[3].len()
                    )));
                }
                if errors.len() >= 20 {
                    break;
                }
            }
        }
        "vcf" => {
            let content = read_file_content(path, "validate")?;
            let mut found_header = false;
            for (i, line) in content.lines().enumerate() {
                lines_checked = (i + 1) as i64;
                if line.starts_with("##") {
                    continue;
                }
                if line.starts_with("#CHROM") {
                    found_header = true;
                    let cols: Vec<&str> = line.split('\t').collect();
                    if cols.len() < 8 {
                        errors.push(Value::Str(format!(
                            "line {}: #CHROM header has {} columns, expected ≥ 8",
                            i + 1,
                            cols.len()
                        )));
                    }
                    continue;
                }
                if !found_header && !line.starts_with('#') {
                    errors.push(Value::Str("missing #CHROM header line".into()));
                    found_header = true; // don't repeat
                }
                if !line.starts_with('#') {
                    let fields: Vec<&str> = line.split('\t').collect();
                    if fields.len() < 8 {
                        errors.push(Value::Str(format!(
                            "line {}: only {} fields, expected ≥ 8",
                            i + 1,
                            fields.len()
                        )));
                    }
                    if fields.len() >= 2 && fields[1].parse::<i64>().is_err() {
                        errors.push(Value::Str(format!(
                            "line {}: POS '{}' is not an integer",
                            i + 1,
                            fields[1]
                        )));
                    }
                }
                if errors.len() >= 20 {
                    break;
                }
            }
        }
        "bed" => {
            let content = read_file_content(path, "validate")?;
            for (i, line) in content.lines().enumerate() {
                lines_checked = (i + 1) as i64;
                if line.is_empty()
                    || line.starts_with('#')
                    || bio_core::bed_header::is_bed_header_line(line)
                {
                    continue;
                }
                let fields: Vec<&str> = line.split('\t').collect();
                if fields.len() < 3 {
                    errors.push(Value::Str(format!(
                        "line {}: only {} fields, expected ≥ 3",
                        i + 1,
                        fields.len()
                    )));
                    continue;
                }
                if fields[1].parse::<i64>().is_err() {
                    errors.push(Value::Str(format!(
                        "line {}: start '{}' is not an integer",
                        i + 1,
                        fields[1]
                    )));
                }
                if fields[2].parse::<i64>().is_err() {
                    errors.push(Value::Str(format!(
                        "line {}: end '{}' is not an integer",
                        i + 1,
                        fields[2]
                    )));
                }
                if errors.len() >= 20 {
                    break;
                }
            }
        }
        "bam" => {
            // Real BAM files are BGZF-compressed (gzip magic 0x1f 0x8b) and
            // start with `BAM\x01` inside the decompressed stream. Accept
            // uncompressed `BAM\x01` as well.
            let file = open_file(path)?;
            let mut reader = BufReader::new(file);
            let mut head = [0u8; 4];
            use std::io::Read;
            if reader.read_exact(&mut head).is_err() {
                errors.push(Value::Str("file too small for BAM".into()));
            } else if &head == b"BAM\x01" {
                // Uncompressed BAM magic
            } else if head[0] == 0x1f && head[1] == 0x8b {
                let file2 = open_file(path)?;
                let mut gz = flate2::read::MultiGzDecoder::new(file2);
                let mut inner = [0u8; 4];
                if gz.read_exact(&mut inner).is_err() {
                    errors.push(Value::Str("corrupt BGZF stream in BAM".into()));
                } else if &inner != b"BAM\x01" {
                    errors.push(Value::Str(format!(
                        "invalid BAM magic inside BGZF: expected BAM\\1, got {:?}",
                        &inner
                    )));
                }
            } else {
                errors.push(Value::Str(format!(
                    "invalid BAM magic: expected BGZF or BAM\\1, got {:?}",
                    &head
                )));
            }
            lines_checked = 1;
        }
        "sam" | "gff" => {
            let content = read_file_content(path, "validate")?;
            let mut records = LineReader::of_text(&content, "validate");
            let mut check = |line: &str| match format {
                "sam" => Ok(sam_read(line)?.map(|_| ())),
                _ => Ok(gff_values(line)?.map(|_| ())),
            };
            while errors.len() < 20 {
                match records.next_record(&mut check) {
                    Ok(None) => break,
                    Ok(Some(())) => {}
                    Err(error) => {
                        let message = error.message;
                        let at = message.find("line ").unwrap_or(0);
                        errors.push(Value::Str(message[at..].to_string()));
                    }
                }
            }
            lines_checked = content.lines().count() as i64;
            if lines_checked == 0 {
                errors.push(Value::Str("empty file".into()));
            }
        }
        _ => {
            errors.push(Value::Str(format!("unknown format for '{path}'")));
        }
    }

    let mut rec = RecordMap::new();
    rec.insert("valid".to_string(), Value::Bool(errors.is_empty()));
    rec.insert("format".to_string(), Value::Str(format.to_string()));
    rec.insert("errors".to_string(), Value::List((errors).into()));
    rec.insert("lines_checked".to_string(), Value::Int(lines_checked));
    Ok(Value::Record((rec).into()))
}

// ── vcf_filter() ────────────────────────────────────────────────

/// Filter VCF records by a simple expression.
/// Supports: QUAL > N, QUAL < N, QUAL >= N, QUAL <= N, FILTER == PASS, DP > N (from INFO).
/// Returns a Table of matching records.
pub fn vcf_filter(path: &str, expr: &str) -> Result<Value> {
    let filters = parse_vcf_filters(expr)?;
    let variants = open_lines(path, "vcf_filter", "vcf")?.all(|line| {
        Ok(match vcf_variant(line)? {
            Line::Record(variant) => {
                let fields: Vec<&str> = line.split('\t').collect();
                match filters.iter().all(|f| eval_vcf_condition(f, &fields)) {
                    true => Line::Record(variant),
                    false => Line::Skip,
                }
            }
            other => other,
        })
    })?;
    Ok(Value::List(variants.into()))
}

enum VcfCondition {
    QualCmp(CmpOp, f64),
    FilterEq(String),
    InfoCmp(String, CmpOp, f64),
    InfoFlag(String),
}

#[derive(Clone, Copy)]
enum CmpOp {
    Gt,
    Lt,
    Gte,
    Lte,
    Eq,
    Neq,
}

fn parse_vcf_filters(expr: &str) -> Result<Vec<VcfCondition>> {
    let mut conditions = Vec::new();
    // Split on && or &
    let parts: Vec<&str> = expr.split("&&").flat_map(|s| s.split('&')).collect();

    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }

        // Parse: FIELD OP VALUE
        let (field, op, value) = parse_condition_parts(part)?;

        match field.to_uppercase().as_str() {
            "QUAL" => {
                let num = value.parse::<f64>().map_err(|_| {
                    BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!("vcf_filter: invalid number '{value}' in QUAL condition"),
                        None,
                    )
                })?;
                conditions.push(VcfCondition::QualCmp(op, num));
            }
            "FILTER" => {
                conditions.push(VcfCondition::FilterEq(value.to_string()));
            }
            _ => {
                // Treat as INFO field
                if value.is_empty() {
                    conditions.push(VcfCondition::InfoFlag(field.to_string()));
                } else if let Ok(num) = value.parse::<f64>() {
                    conditions.push(VcfCondition::InfoCmp(field.to_string(), op, num));
                } else {
                    conditions.push(VcfCondition::InfoFlag(field.to_string()));
                }
            }
        }
    }
    Ok(conditions)
}

fn parse_condition_parts(s: &str) -> Result<(&str, CmpOp, &str)> {
    for (tok, op) in &[
        (">=", CmpOp::Gte),
        ("<=", CmpOp::Lte),
        ("!=", CmpOp::Neq),
        ("==", CmpOp::Eq),
        (">", CmpOp::Gt),
        ("<", CmpOp::Lt),
        ("=", CmpOp::Eq),
    ] {
        if let Some(pos) = s.find(tok) {
            let field = s[..pos].trim();
            let value = s[pos + tok.len()..].trim();
            return Ok((field, *op, value));
        }
    }
    // No operator — treat as a flag check
    Ok((s.trim(), CmpOp::Eq, ""))
}

fn eval_vcf_condition(cond: &VcfCondition, fields: &[&str]) -> bool {
    match cond {
        VcfCondition::QualCmp(op, threshold) => {
            if let Ok(qual) = fields[5].parse::<f64>() {
                cmp_f64(qual, *op, *threshold)
            } else {
                false // QUAL is "." or non-numeric → fails
            }
        }
        VcfCondition::FilterEq(val) => fields[6] == val.as_str(),
        VcfCondition::InfoCmp(key, op, threshold) => extract_info_number(fields[7], key)
            .map(|n| cmp_f64(n, *op, *threshold))
            .unwrap_or(false),
        VcfCondition::InfoFlag(key) => fields[7]
            .split(';')
            .any(|part| part == key.as_str() || part.starts_with(&format!("{key}="))),
    }
}

fn cmp_f64(a: f64, op: CmpOp, b: f64) -> bool {
    match op {
        CmpOp::Gt => a > b,
        CmpOp::Lt => a < b,
        CmpOp::Gte => a >= b,
        CmpOp::Lte => a <= b,
        CmpOp::Eq => (a - b).abs() < f64::EPSILON,
        CmpOp::Neq => (a - b).abs() >= f64::EPSILON,
    }
}

fn extract_info_number(info: &str, key: &str) -> Option<f64> {
    let prefix = format!("{key}=");
    for part in info.split(';') {
        if let Some(val) = part.strip_prefix(&prefix) {
            return val.parse().ok();
        }
    }
    None
}

// ── SAM reader ──────────────────────────────────────────────────

/// Read a SAM file, returning a Table.
/// Columns: qname, flag, rname, pos, mapq, cigar, rnext, pnext, tlen, seq, qual
/// Header lines (@) are skipped.
pub fn read_sam(path: &str) -> Result<Value> {
    check_not_bam(&resolve_data_path(path), "read_sam")?;
    let rows = open_lines(path, "read_sam", "sam")?
        .all(|line| Ok(sam_read(line)?.map(|read| bl_core::value::aligned_read_row(&read))))?;
    Ok(Value::Table(Table::new(bam_columns(), rows)))
}

/// The alignments in a SAM file that overlap `region` (1-based, both ends
/// included). SAM text has no index, so this reads the file through.
pub fn read_sam_region(path: &str, region: &str) -> Result<Value> {
    check_not_bam(&resolve_data_path(path), "read_sam")?;
    let bounds = crate::region::Bounds::parse("read_sam", region)?;
    let mut known: Vec<String> = Vec::new();
    let rows = open_lines(path, "read_sam", "sam")?.all(|line| {
        if line.starts_with("@SQ") {
            let name = line.split('\t').find_map(|f| f.strip_prefix("SN:"));
            known.extend(name.map(str::to_string));
        }
        Ok(match sam_read(line)? {
            Line::Record(read) if read.pos > 0 => {
                let span = crate::region::cigar_reference_length(&read.cigar).max(1);
                if bounds.overlap(&read.rname, read.pos, read.pos + span - 1) > 0 {
                    Line::Record(bl_core::value::aligned_read_row(&read))
                } else {
                    Line::Skip
                }
            }
            Line::End => Line::End,
            _ => Line::Skip,
        })
    })?;
    if !known.is_empty() && !known.contains(&bounds.name) {
        return Err(crate::region::unknown_name(
            "read_sam",
            &bounds.name,
            &known,
        ));
    }
    Ok(Value::Table(Table::new(bam_columns(), rows)))
}

/// Read SAM header lines, returning a List of Records.
/// Each record: {tag: "HD"|"SQ"|"RG"|"PG"|..., fields: Record of key-value pairs}
pub fn read_sam_header(path: &str) -> Result<Value> {
    let content = read_file_content(path, "sam_header")?;
    let mut headers: Vec<Value> = Vec::new();

    for line in content.lines() {
        if !line.starts_with('@') {
            break; // headers are at the top
        }
        let parts: Vec<&str> = line.split('\t').collect();
        let tag = parts[0].trim_start_matches('@').to_string();
        let mut fields = RecordMap::new();
        for part in &parts[1..] {
            if let Some((k, v)) = part.split_once(':') {
                fields.insert(k.to_string(), Value::Str(v.to_string()));
            }
        }
        let mut rec = RecordMap::new();
        rec.insert("tag".to_string(), Value::Str(tag));
        rec.insert("fields".to_string(), Value::Record((fields).into()));
        headers.push(Value::Record((rec).into()));
    }

    Ok(Value::List((headers).into()))
}

// ── BAM reader ──────────────────────────────────────────────────

/// One alignment as a row of the table `read_bam` returns.
/// One BAM or CRAM record as an AlignedRead.
pub(crate) fn bam_read(
    record: &noodles_sam::alignment::RecordBuf,
    ref_names: &[String],
) -> bio_core::AlignedRead {
    let qname = record
        .name()
        .map(|n| n.to_string())
        .unwrap_or_else(|| "*".to_string());
    let flags = record.flags().bits();
    let rname = record
        .reference_sequence_id()
        .and_then(|id| ref_names.get(id))
        .cloned()
        .unwrap_or_else(|| "*".to_string());
    let pos = record
        .alignment_start()
        .map(|p| usize::from(p) as i64)
        .unwrap_or(0);
    let mapq = record
        .mapping_quality()
        .map(|q| u8::from(q) as i64)
        .unwrap_or(255);
    let cigar = {
        let ops = record.cigar();
        if ops.is_empty() {
            "*".to_string()
        } else {
            use noodles_sam::alignment::record::cigar::op::Kind;
            use noodles_sam::alignment::record::cigar::Op;
            ops.iter()
                .filter_map(|r| r.ok())
                .map(|op: Op| {
                    let ch = match op.kind() {
                        Kind::Match => 'M',
                        Kind::Insertion => 'I',
                        Kind::Deletion => 'D',
                        Kind::Skip => 'N',
                        Kind::SoftClip => 'S',
                        Kind::HardClip => 'H',
                        Kind::Pad => 'P',
                        Kind::SequenceMatch => '=',
                        Kind::SequenceMismatch => 'X',
                    };
                    format!("{}{ch}", op.len())
                })
                .collect::<String>()
        }
    };
    let rnext = record
        .mate_reference_sequence_id()
        .and_then(|id| ref_names.get(id))
        .cloned()
        .unwrap_or_else(|| "*".to_string());
    let pnext = record
        .mate_alignment_start()
        .map(|p| usize::from(p) as i64)
        .unwrap_or(0);
    let tlen = record.template_length();
    let seq = {
        let seq_buf = record.sequence();
        if seq_buf.is_empty() {
            "*".to_string()
        } else {
            seq_buf.iter().map(char::from).collect::<String>()
        }
    };
    let qual = {
        let q = record.quality_scores();
        if q.is_empty() {
            "*".to_string()
        } else {
            q.iter().map(|s| (s + 33) as char).collect()
        }
    };

    bio_core::AlignedRead {
        qname,
        flag: flags,
        rname,
        pos,
        mapq: mapq.clamp(0, 255) as u8,
        cigar,
        rnext,
        pnext,
        tlen: tlen as i64,
        seq,
        qual,
    }
}

/// One BAM or CRAM record as a table row, in [`bam_columns`] order.
pub(crate) fn bam_row(
    record: &noodles_sam::alignment::RecordBuf,
    ref_names: &[String],
) -> Vec<Value> {
    bl_core::value::aligned_read_row(&bam_read(record, ref_names))
}

/// The columns of the table `read_bam` returns.
pub(crate) fn bam_columns() -> Vec<String> {
    bl_core::value::ALIGNED_READ_FIELDS
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Says so when a BAM lacks the empty block every complete one ends with, as
/// samtools does: the copy may have been cut short between two blocks, which
/// nothing else shows.
fn warn_without_end_marker(path: &str) {
    use std::io::{Read, Seek, SeekFrom};
    const END: [u8; 28] = [
        0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 0xff, 6, 0, 0x42, 0x43, 2, 0, 0x1b, 0, 3, 0, 0, 0, 0, 0,
        0, 0, 0, 0,
    ];
    let last = || -> std::io::Result<[u8; 28]> {
        let mut file = File::open(path)?;
        let mut last = [0; 28];
        file.seek(SeekFrom::End(-28))?;
        file.read_exact(&mut last)?;
        Ok(last)
    };
    // A file too short for the marker, or not a file, has errors of its own.
    if last().is_ok_and(|last| last != END) {
        bl_core::warnings::warn_once(&format!(
            "'{path}' has no end marker, so the BAM may be cut short and reads may be missing"
        ));
    }
}

/// Read a BAM file, returning a Table.
/// Same columns as SAM: qname, flag, rname, pos, mapq, cigar, rnext, pnext, tlen, seq, qual
pub fn read_bam(path: &str) -> Result<Value> {
    let path = resolve_data_path(path);
    let path_obj = Path::new(&path);
    if !disk::exists(path_obj) {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }
    check_format_mismatch(&path, "bam")?;
    warn_without_end_marker(&path);

    let columns = bam_columns();

    let file = open_file(&path)?;
    let mut reader = noodles_bam::io::Reader::new(block_file(file));

    // Read header
    let header = reader.read_header().map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("bam(): cannot read header: {e}"),
            None,
        )
    })?;

    // Build reference name lookup from header
    let ref_names: Vec<String> = header
        .reference_sequences()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();

    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut record = noodles_sam::alignment::RecordBuf::default();
    loop {
        match reader.read_record_buf(&header, &mut record) {
            Ok(0) => break, // EOF
            Ok(_) => {
                bl_core::memory::room(&mut rows, "the result")?;
                rows.push(bam_row(&record, &ref_names));
            }
            Err(e) => {
                return Err(bam_error("read_bam", &e));
            }
        }
    }

    Ok(Value::Table(Table::new(columns, rows)))
}

/// What a pass over the reads of a BAM needs of one, without its letters.
pub struct PlacedRead<'a> {
    pub name: &'a [u8],
    pub flags: u16,
    /// 255 where the aligner gave none.
    pub mapq: u8,
    pub chrom: &'a str,
    /// Counted from 0.
    pub start: usize,
    pub cigar: &'a [(char, usize)],
}

/// Hands every mapped read of a BAM to `each`, one at a time, so a file of any
/// size takes the memory of one read. Returns the names of its references.
pub fn each_placed_read(
    path: &str,
    func: &str,
    mut each: impl FnMut(&PlacedRead<'_>),
) -> Result<Vec<String>> {
    use noodles_sam::alignment::record::cigar::op::Kind;

    let path = resolve_data_path(path);
    if !disk::exists(Path::new(&path)) {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }
    check_format_mismatch(&path, "bam")?;
    warn_without_end_marker(&path);
    let failed = |e: std::io::Error| bam_error(func, &e);
    let mut reader = noodles_bam::io::Reader::new(block_file(open_file(&path)?));
    let header = reader.read_header().map_err(failed)?;
    let chroms: Vec<String> = header
        .reference_sequences()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    let mut record = noodles_bam::Record::default();
    let mut cigar = Vec::new();
    while reader.read_record(&mut record).map_err(failed)? != 0 {
        let reference = record.reference_sequence_id().transpose().map_err(failed)?;
        let start = record.alignment_start().transpose().map_err(failed)?;
        let (Some(reference), Some(start)) = (reference, start) else {
            continue;
        };
        let Some(chrom) = chroms.get(reference) else {
            continue;
        };
        cigar.clear();
        for op in record.cigar().iter() {
            let op = op.map_err(failed)?;
            let kind = match op.kind() {
                Kind::Match => 'M',
                Kind::Insertion => 'I',
                Kind::Deletion => 'D',
                Kind::Skip => 'N',
                Kind::SoftClip => 'S',
                Kind::HardClip => 'H',
                Kind::Pad => 'P',
                Kind::SequenceMatch => '=',
                Kind::SequenceMismatch => 'X',
            };
            cigar.push((kind, op.len()));
        }
        each(&PlacedRead {
            name: record.name().map_or(&b""[..], |name| name.as_ref()),
            flags: record.flags().bits(),
            mapq: record
                .mapping_quality()
                .map_or(255, |quality| quality.get()),
            chrom,
            start: usize::from(start) - 1,
            cigar: &cigar,
        });
    }
    Ok(chroms)
}

// ── MAF reader ──────────────────────────────────────────────────

/// Read a MAF (Mutation Annotation Format) file, returning a Table.
/// Auto-detects columns from header line (Hugo_Symbol line).
/// Standard columns: Hugo_Symbol, Entrez_Gene_Id, Center, NCBI_Build, Chromosome,
///   Start_Position, End_Position, Strand, Variant_Classification, Variant_Type,
///   Reference_Allele, Tumor_Seq_Allele1, Tumor_Seq_Allele2, ...
pub fn read_maf(path: &str) -> Result<Value> {
    let mut maf = Maf::default();
    let rows = open_lines(path, "read_maf", "maf")?.all(|line| maf.row(line))?;
    if maf.columns.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            "maf(): no header line found".to_string(),
            None,
        ));
    }
    Ok(Value::Table(Table::new(maf.columns, rows)))
}

/// A MAF file's rows under its own header, the first line that is not a
/// comment.
#[derive(Default)]
struct Maf {
    columns: Vec<String>,
}

impl Maf {
    fn row(&mut self, line: &str) -> Parsed<Vec<Value>> {
        if line.is_empty() || line.starts_with('#') {
            return Ok(Line::Skip);
        }
        let mut fields = line.split('\t');
        if self.columns.is_empty() {
            self.columns = fields.map(str::to_string).collect();
            return Ok(Line::Skip);
        }
        let mut row: Vec<Value> = self
            .columns
            .iter()
            .zip(&mut fields)
            .map(|(column, text)| match column.as_str() {
                "Start_Position" | "End_Position" | "Entrez_Gene_Id" | "t_depth"
                | "t_ref_count" | "t_alt_count" | "n_depth" | "n_ref_count" | "n_alt_count" => {
                    parse_int_field(text)
                }
                _ => Value::Str(text.to_string()),
            })
            .collect();
        if fields.any(|text| !text.is_empty()) {
            return Err(format!(
                "it has more values than the header's {} names",
                self.columns.len()
            ));
        }
        row.resize(self.columns.len(), Value::Nil);
        Ok(Line::Record(row))
    }
}

// ── bedGraph reader ─────────────────────────────────────────────

/// Read a bedGraph file, returning a Table.
/// Columns: chrom, start, end, value
/// Supports track/browser header lines.
pub fn read_bedgraph(path: &str) -> Result<Value> {
    let rows = open_lines(path, "read_bedgraph", "bedgraph")?.all(bedgraph_values)?;
    let columns = BEDGRAPH_COLUMNS.iter().map(|c| c.to_string()).collect();
    Ok(Value::Table(Table::new(columns, rows)))
}

const BEDGRAPH_COLUMNS: [&str; 4] = ["chrom", "start", "end", "value"];

// ── Streaming iterators ─────────────────────────────────────────
//
// Each yields Value::Record with the same field names as the
// corresponding Table reader, so `collect() |> table()` round-trips.

/// The lines of a file a stream reads.
fn stream_lines(path: &str, func: &str) -> Result<(LineReader, String)> {
    let path = check_file_exists(path)?;
    if func == "sam" {
        check_not_bam(&path, func)?;
    }
    check_format_mismatch(&path, func)?;
    let lines = LineReader::new(open_text(&path, func)?, func, &path);
    Ok((lines, format!("{func}:{path}")))
}

pub fn read_bed_stream(path: &str) -> Result<Value> {
    let (lines, label) = stream_lines(path, "bed")?;
    Ok(bed_stream_from(label, lines))
}

pub fn read_gff_stream(path: &str) -> Result<Value> {
    let (lines, label) = stream_lines(path, "gff")?;
    Ok(gff_stream_from(label, lines))
}

pub fn read_vcf_stream(path: &str) -> Result<Value> {
    let (lines, label) = stream_lines(path, "vcf")?;
    Ok(vcf_stream_from(label, lines))
}

pub fn read_sam_stream(path: &str) -> Result<Value> {
    let (lines, label) = stream_lines(path, "sam")?;
    Ok(lines.stream(label, |line| {
        Ok(sam_read(line)?
            .map(|read| Value::Record(bl_core::value::aligned_read_record(&read).into())))
    }))
}

// ── BAM streaming ───────────────────────────────────────────────

pub(crate) type BamFileReader =
    noodles_bam::io::Reader<noodles_bgzf::io::reader::Reader<BlockFile>>;

/// The part of a BAM a region query reads: the index's chunks, and the
/// region itself to decide each read by.
pub(crate) struct BamWindow {
    pub chunks:
        std::vec::IntoIter<noodles_csi::binning_index::index::reference_sequence::bin::Chunk>,
    /// Where the chunk being read ends; `None` before the first and between two.
    pub until: Option<noodles_bgzf::VirtualPosition>,
    pub reference: usize,
    /// 1-based, both ends included.
    pub first: usize,
    pub last: usize,
}

struct BamIter {
    reader: BamFileReader,
    header: noodles_sam::Header,
    ref_names: Vec<String>,
    record_buf: noodles_sam::alignment::RecordBuf,
    /// Set for a region read; `None` reads the file from where it stands.
    window: Option<BamWindow>,
}

impl BamIter {
    /// Put the next read to yield in `record_buf`. `false` at the end.
    fn read_next(&mut self) -> std::io::Result<bool> {
        let Self {
            reader,
            header,
            record_buf,
            window,
            ..
        } = self;
        let Some(window) = window.as_mut() else {
            return Ok(reader.read_record_buf(header, record_buf)? > 0);
        };
        loop {
            let until = match window.until {
                Some(until) => until,
                None => {
                    let Some(chunk) = window.chunks.next() else {
                        return Ok(false);
                    };
                    reader.get_mut().seek(chunk.start())?;
                    window.until = Some(chunk.end());
                    chunk.end()
                }
            };
            if reader.get_ref().virtual_position() >= until {
                window.until = None;
                continue;
            }
            if reader.read_record_buf(header, record_buf)? == 0 {
                return Ok(false);
            }
            let (Some(reference), Some(start)) = (
                record_buf.reference_sequence_id(),
                record_buf.alignment_start().map(usize::from),
            ) else {
                continue;
            };
            // The file is sorted, or it could not have been indexed: a read
            // past the region means every later one is past it too.
            if reference > window.reference
                || (reference == window.reference && start > window.last)
            {
                window.chunks = Vec::new().into_iter();
                // And leave the chunk being read, or the next call would
                // carry on reading reads from it.
                window.until = None;
                return Ok(false);
            }
            let end = record_buf.alignment_end().map(usize::from).unwrap_or(start);
            if reference == window.reference && end >= window.first {
                return Ok(true);
            }
        }
    }
}

/// What a damaged BAM, or one cut short, is reported as.
fn bam_error(func: &str, error: &std::io::Error) -> BioLangError {
    let why = bl_core::line_reader::unreadable(error);
    BioLangError::runtime(ErrorKind::IOError, format!("{func}(): {why}"), None)
}

/// The reads of `window` as a stream, read as they are asked for.
pub(crate) fn bam_window_stream(
    label: String,
    reader: BamFileReader,
    header: noodles_sam::Header,
    ref_names: Vec<String>,
    window: BamWindow,
) -> Value {
    Value::Stream(StreamValue::from_results(
        label,
        BamIter {
            reader,
            header,
            ref_names,
            record_buf: noodles_sam::alignment::RecordBuf::default(),
            window: Some(window),
        },
    ))
}

/// Records parsed from `reader` as the whole-file streams parse them, for a
/// reader that hands over only part of a file.
pub(crate) fn vcf_stream_from(label: String, lines: LineReader) -> Value {
    lines.stream(label, vcf_variant)
}

pub(crate) fn bed_stream_from(label: String, lines: LineReader) -> Value {
    lines.stream(label, |line| as_record(bed_values(line), bed_column_name))
}

pub(crate) fn gff_stream_from(label: String, lines: LineReader) -> Value {
    lines.stream(label, |line| {
        as_record(gff_values(line), |i| GFF_COLUMNS[i].to_string())
    })
}

impl Iterator for BamIter {
    type Item = Result<Value>;
    fn next(&mut self) -> Option<Self::Item> {
        match self.read_next() {
            Ok(false) => None,
            Ok(true) => {
                let read = bam_read(&self.record_buf, &self.ref_names);
                Some(Ok(Value::Record(
                    bl_core::value::aligned_read_record(&read).into(),
                )))
            }
            Err(error) => Some(Err(bam_error("bam", &error))),
        }
    }
}

// SAFETY: BamIter owns its reader/header exclusively and is only accessed
// through the Arc<Mutex<>> inside StreamValue.
unsafe impl Send for BamIter {}

pub fn read_bam_stream(path: &str) -> Result<Value> {
    let path_obj = Path::new(path);
    if !disk::exists(path_obj) {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }
    check_format_mismatch(path, "bam")?;
    warn_without_end_marker(path);

    let file = open_file(path)?;
    let mut reader = noodles_bam::io::Reader::new(block_file(file));
    let header = reader.read_header().map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("bam(): cannot read header: {e}"),
            None,
        )
    })?;
    let ref_names: Vec<String> = header
        .reference_sequences()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    let label = format!("bam:{path}");
    Ok(Value::Stream(StreamValue::from_results(
        label,
        BamIter {
            reader,
            header,
            ref_names,
            record_buf: noodles_sam::alignment::RecordBuf::default(),
            window: None,
        },
    )))
}

// ── MAF streaming ───────────────────────────────────────────────

pub fn read_maf_stream(path: &str) -> Result<Value> {
    let (lines, label) = stream_lines(path, "maf")?;
    let mut maf = Maf::default();
    Ok(lines.stream(label, move |line| {
        Ok(maf.row(line)?.map(|row| named(maf.columns.clone(), row)))
    }))
}

// ── BedGraph streaming ──────────────────────────────────────────

pub fn read_bedgraph_stream(path: &str) -> Result<Value> {
    let (lines, label) = stream_lines(path, "bedgraph")?;
    Ok(lines.stream(label, |line| {
        as_record(bedgraph_values(line), |i| BEDGRAPH_COLUMNS[i].to_string())
    }))
}

fn check_file_exists(path: &str) -> Result<String> {
    let path = resolve_data_path(path);
    if !disk::exists(&path) {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("file not found: {path}"),
            None,
        ));
    }
    Ok(path)
}

// ── Bio Format Writers ─────────────────────────────────────────

/// A file a format writer writes to. A name ending in `.gz` or `.bgz` is
/// written BGZF-compressed: valid gzip that every reader here (and gzip,
/// samtools and tabix) reads, and that tabix can index. Any other name is
/// written as plain text. Call `finish` once everything is written; without
/// it, what was under the name stays.
pub enum OutputFile {
    Plain(std::io::BufWriter<NewFile>),
    Bgzf(noodles_bgzf::io::Writer<NewFile>),
}

impl OutputFile {
    pub fn create(path: &str) -> Result<Self> {
        let file = NewFile::create(path).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("cannot create '{path}': {e}"),
                None,
            )
        })?;
        let lower = path.to_ascii_lowercase();
        Ok(if lower.ends_with(".gz") || lower.ends_with(".bgz") {
            OutputFile::Bgzf(noodles_bgzf::io::Writer::new(file))
        } else {
            OutputFile::Plain(std::io::BufWriter::with_capacity(256 * 1024, file))
        })
    }

    pub fn finish(self) -> Result<()> {
        let done = match self {
            OutputFile::Plain(writer) => writer.into_inner().map_err(|e| e.into_error()),
            OutputFile::Bgzf(writer) => writer.finish(),
        };
        done.and_then(NewFile::finish)
            .map_err(|e| BioLangError::runtime(ErrorKind::IOError, e.to_string(), None))
    }
}

impl std::io::Write for OutputFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            OutputFile::Plain(writer) => writer.write(buf),
            OutputFile::Bgzf(writer) => writer.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            OutputFile::Plain(writer) => writer.flush(),
            OutputFile::Bgzf(writer) => writer.flush(),
        }
    }
}

/// The error for a record a writer cannot write: one without a field in
/// `needs`, where `seqid|chrom` is either, or an item that is no record. These
/// were once written as an empty sequence, as position 0 or not at all.
fn check_record(func: &str, needs: &[&str], number: i64, item: &Value) -> Result<()> {
    let wrong = |what: String| Err(BioLangError::type_error(format!("{func}(): {what}"), None));
    match item {
        Value::Record(fields) => {
            let given = |key: &str| fields.get(key).is_some_and(|v| !matches!(v, Value::Nil));
            match needs.iter().find(|need| !need.split('|').any(given)) {
                Some(need) => {
                    let names: Vec<&str> = fields.keys().map(String::as_str).collect();
                    wrong(format!(
                        "record {number} has no {}; its fields are {}",
                        need.replace('|', " or "),
                        names.join(", ")
                    ))
                }
                None => Ok(()),
            }
        }
        Value::Variant(_) if func == "write_vcf" => Ok(()),
        Value::Interval(_) if func == "write_bed" => Ok(()),
        other => wrong(format!(
            "item {number} is {}, not a record",
            other.type_of()
        )),
    }
}

/// Hand each record of a List, Table or Stream to `write`, one at a time, so
/// that writing needs memory for one record rather than for all of them. The
/// first error, or the first error of the stream itself, ends it.
fn for_each_item(
    records: &Value,
    func: &str,
    needs: &[&str],
    mut write: impl FnMut(&Value) -> Result<()>,
) -> Result<()> {
    let mut number = 0;
    let mut write = |item: &Value| {
        number += 1;
        check_record(func, needs, number, item)?;
        write(item)
    };
    match records {
        Value::List(items) => items.iter().try_for_each(write),
        Value::Table(t) => {
            (0..t.num_rows()).try_for_each(|i| write(&Value::Record(t.row_to_record(i).into())))
        }
        Value::Stream(stream) => {
            while let Some(item) = stream.next_checked()? {
                write(&item)?;
            }
            Ok(())
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires a List, Table or Stream of records, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// A field as text, when the record has it and it is not missing.
fn field_text(map: &bl_core::value::RecordMap, key: &str) -> Option<String> {
    map.get(key)
        .filter(|value| !matches!(value, Value::Nil))
        .map(|value| value.to_string())
}

/// Refuse anything a writer cannot take before its output file is created,
/// so a wrong argument does not leave an empty file behind.
fn check_writable(records: &Value, func: &str) -> Result<()> {
    match records {
        Value::List(_) | Value::Table(_) | Value::Stream(_) => Ok(()),
        other => for_each_item(other, func, &[], |_| Ok(())),
    }
}

fn io_error(e: std::io::Error) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, e.to_string(), None)
}

pub fn write_fasta(records: &Value, path: &str) -> Result<Value> {
    use std::io::Write;
    let path = resolve_write_path(path);
    check_writable(records, "write_fasta")?;
    let mut writer = OutputFile::create(&path)?;
    let mut count = 0i64;
    for_each_item(records, "write_fasta", &["id", "seq"], |item| {
        let Value::Record(map) = item else {
            return Ok(());
        };
        let id = field_text(map, "id").unwrap_or_default();
        let desc = field_text(map, "description").unwrap_or_default();
        let seq_bytes: &[u8] = match map.get("seq") {
            Some(Value::DNA(s)) | Some(Value::RNA(s)) | Some(Value::Protein(s)) => {
                s.data.as_bytes()
            }
            Some(Value::Str(s)) => s.as_bytes(),
            _ => b"",
        };
        if desc.is_empty() {
            writeln!(writer, ">{id}").map_err(io_error)?;
        } else {
            writeln!(writer, ">{id} {desc}").map_err(io_error)?;
        }
        // Write sequence in 80-char lines
        for chunk in seq_bytes.chunks(80) {
            writer.write_all(chunk).map_err(io_error)?;
            writer.write_all(b"\n").map_err(io_error)?;
        }
        count += 1;
        Ok(())
    })?;
    writer.finish()?;
    Ok(Value::Int(count))
}

/// Write records to a FASTQ file.
/// Takes a List of Records with `id`, `seq`, `quality` fields, and a path.
/// A record with no `quality` is written with `I` (Phred 40) for every base,
/// which a warning points out once: the file then claims a confidence no
/// instrument measured.
pub fn write_fastq(records: &Value, path: &str) -> Result<Value> {
    use std::io::Write;
    let path = resolve_write_path(path);
    check_writable(records, "write_fastq")?;
    let mut writer = OutputFile::create(&path)?;
    let mut count = 0i64;
    for_each_item(records, "write_fastq", &["id", "seq"], |item| {
        let Value::Record(map) = item else {
            return Ok(());
        };
        let id = field_text(map, "id").unwrap_or_default();
        let seq = match map.get("seq") {
            Some(Value::DNA(s)) | Some(Value::RNA(s)) | Some(Value::Protein(s)) => &s.data,
            Some(Value::Str(s)) => s,
            _ => "",
        };
        let quality = match map.get("quality") {
            Some(Value::Quality(scores)) => scores.iter().map(|&b| (b + 33) as char).collect(),
            Some(Value::Str(text)) => text.clone(),
            Some(Value::Nil) | None => {
                bl_core::warnings::warn_once(
                    "write_fastq(): records without a `quality` field are written with \
                     quality 'I' (Phred 40) for every base",
                );
                "I".repeat(seq.len())
            }
            Some(other) => format!("{other}"),
        };
        if quality.chars().count() != seq.len() {
            return Err(BioLangError::type_error(
                format!(
                    "write_fastq(): record {} has {} bases and {} qualities",
                    count + 1,
                    seq.len(),
                    quality.chars().count()
                ),
                None,
            ));
        }
        writeln!(writer, "@{id}\n{seq}\n+\n{quality}").map_err(io_error)?;
        count += 1;
        Ok(())
    })?;
    writer.finish()?;
    Ok(Value::Int(count))
}

/// Write records to a BED file.
/// Takes records with `chrom`, `start`, `end` and any of the other BED
/// columns (`name`, `score`, `strand`, `thick_start` ... `block_starts`, as
/// `read_bed` names them), or Interval values. Each line has the columns up
/// to the last one the record gives; one it skips on the way is written as
/// BED's placeholder (`.` for name and strand, 0 for score, the start and
/// end for the thick region, `0` for the colour).
pub fn write_bed(records: &Value, path: &str) -> Result<Value> {
    use std::io::Write;
    let path = resolve_write_path(path);
    check_writable(records, "write_bed")?;
    let mut file = OutputFile::create(&path)?;
    let mut count = 0i64;
    for_each_item(records, "write_bed", &["chrom", "start", "end"], |item| {
        let fields: Vec<String> = match item {
            Value::Record(map) => {
                let text = |key: &str| map.get(key).filter(|v| !matches!(v, Value::Nil));
                let last = (3..BED_COLUMNS.len())
                    .rev()
                    .find(|&i| text(BED_COLUMNS[i]).is_some())
                    .map_or(3, |i| i + 1);
                (0..last)
                    .map(|i| match text(BED_COLUMNS[i]) {
                        Some(v) => format!("{v}"),
                        None => match BED_COLUMNS[i] {
                            "start" | "end" | "score" | "item_rgb" | "block_count" => "0".into(),
                            "thick_start" => {
                                text("start").map(|v| format!("{v}")).unwrap_or("0".into())
                            }
                            "thick_end" => {
                                text("end").map(|v| format!("{v}")).unwrap_or("0".into())
                            }
                            _ => ".".into(),
                        },
                    })
                    .collect()
            }
            Value::Interval(iv) => {
                let mut fields = vec![iv.chrom.clone(), iv.start.to_string(), iv.end.to_string()];
                if iv.strand != bl_core::value::Strand::Unknown {
                    fields.extend([".".into(), "0".into(), iv.strand.to_string()]);
                }
                fields
            }
            _ => return Ok(()),
        };
        writeln!(file, "{}", fields.join("\t")).map_err(io_error)?;
        count += 1;
        Ok(())
    })?;
    file.finish()?;
    Ok(Value::Int(count))
}

/// Write a BedGraph file (chrom, start, end, value) from a List, Table or
/// Stream of records. The columns of a Table that has none of these names are
/// taken in that order.
pub fn write_bedgraph(records: &Value, path: &str) -> Result<Value> {
    use std::io::Write;
    const CHROM: &str = "chrom|chr";
    const VALUE: &str = "value|score|signal";
    let func = "write_bedgraph";
    let path = resolve_write_path(path);
    check_writable(records, func)?;
    let by_place = match records {
        Value::Table(t) if t.num_cols() >= 4 => ![CHROM, "start", "end", VALUE]
            .iter()
            .flat_map(|names| names.split('|'))
            .any(|name| t.col_index(name).is_some()),
        _ => false,
    };
    let mut writer = OutputFile::create(&path)?;
    let mut count = 0i64;
    let needs: &[&str] = if by_place {
        &[]
    } else {
        &[CHROM, "start", "end", VALUE]
    };
    for_each_item(records, func, needs, |row| {
        let Value::Record(map) = row else {
            return Ok(());
        };
        let field = |place: usize, names: &str| {
            let value = if by_place {
                map.values().nth(place)
            } else {
                names.split('|').find_map(|name| map.get(name))
            };
            value.unwrap_or(&Value::Nil)
        };
        let number = |place: usize, names: &str| match field(place, names) {
            Value::Int(n) => Ok(*n as f64),
            Value::Float(f) => Ok(*f),
            other => Err(BioLangError::type_error(
                format!(
                    "{func}(): {} of record {} must be a number, got {}",
                    names.replace('|', " or "),
                    count + 1,
                    other.type_of()
                ),
                None,
            )),
        };
        let (chrom, value) = (field(0, CHROM), number(3, VALUE)?);
        let (start, end) = (number(1, "start")? as i64, number(2, "end")? as i64);
        writeln!(writer, "{chrom}\t{start}\t{end}\t{value}").map_err(io_error)?;
        count += 1;
        Ok(())
    })?;
    writer.finish()?;
    Ok(Value::Int(count))
}

/// Write records to a VCF file.
/// Takes a List of Records with standard VCF fields and a path.
pub fn write_vcf(records: &Value, path: &str) -> Result<Value> {
    use std::io::Write;
    let path = resolve_write_path(path);
    check_writable(records, "write_vcf")?;
    let mut file = OutputFile::create(&path)?;
    // The first sample's GT, which is all a Variant keeps of the sample
    // columns. A file is written with a sample column only if some record
    // has one.
    let genotype_of = |item: &Value| -> String {
        match item {
            Value::Variant(variant) => variant.genotype.clone(),
            Value::Record(map) => map
                .get("genotype")
                .or_else(|| map.get("gt"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        }
    };
    // A stream is not read twice: its first item decides.
    let mut first = None;
    let with_samples = match records {
        Value::List(items) => items.iter().any(|item| !genotype_of(item).is_empty()),
        Value::Table(t) => ["genotype", "gt"].iter().any(|column| {
            t.col_index(column).is_some_and(|ci| {
                t.rows
                    .iter()
                    .any(|row| row[ci].as_str().is_some_and(|gt| !gt.is_empty()))
            })
        }),
        Value::Stream(stream) => {
            first = stream.next_checked()?;
            first
                .as_ref()
                .is_some_and(|item| !genotype_of(item).is_empty())
        }
        _ => false,
    };
    // Write minimal VCF header
    writeln!(file, "##fileformat=VCFv4.2")
        .map_err(|e| BioLangError::runtime(ErrorKind::IOError, e.to_string(), None))?;
    if with_samples {
        writeln!(
            file,
            "##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">"
        )
        .map_err(|e| BioLangError::runtime(ErrorKind::IOError, e.to_string(), None))?;
    }
    let sample_header = if with_samples { "\tFORMAT\tSAMPLE" } else { "" };
    writeln!(
        file,
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO{sample_header}"
    )
    .map_err(|e| BioLangError::runtime(ErrorKind::IOError, e.to_string(), None))?;
    let mut count = 0i64;
    let mut write_one = |item: &Value| -> Result<()> {
        check_record("write_vcf", &["chrom", "pos", "ref"], count + 1, item)?;
        let (chrom, pos, id, ref_a, alt, qual, filt, info_str) = match item {
            Value::Variant(variant_) => {
                let bl_core::value::VariantValue {
                    chrom,
                    pos,
                    id,
                    ref_allele,
                    alt_allele,
                    quality,
                    filter,
                    ..
                } = &**variant_;
                let info_s = variant_.info_text();
                (
                    chrom.clone(),
                    format!("{pos}"),
                    id.clone(),
                    ref_allele.clone(),
                    alt_allele.clone(),
                    match quality {
                        Some(q) => format!("{q}"),
                        None => ".".to_string(),
                    },
                    filter.clone(),
                    info_s,
                )
            }
            Value::Record(map) => {
                let text = |key: &str| field_text(map, key).unwrap_or(".".into());
                (
                    text("chrom"),
                    text("pos"),
                    text("id"),
                    text("ref"),
                    text("alt"),
                    field_text(map, "qual").unwrap_or_else(|| text("quality")),
                    text("filter"),
                    text("info"),
                )
            }
            _ => return Ok(()),
        };
        let sample = if with_samples {
            match genotype_of(item) {
                gt if gt.is_empty() => "\tGT\t.".to_string(),
                gt => format!("\tGT\t{gt}"),
            }
        } else {
            String::new()
        };
        writeln!(
            file,
            "{chrom}\t{pos}\t{id}\t{ref_a}\t{alt}\t{qual}\t{filt}\t{info_str}{sample}"
        )
        .map_err(io_error)?;
        count += 1;
        Ok(())
    };
    if let Some(item) = &first {
        write_one(item)?;
    }
    for_each_item(records, "write_vcf", &[], write_one)?;
    file.finish()?;
    Ok(Value::Int(count))
}

/// Write records to a GFF file.
/// Takes a List of Records and a path.
pub fn write_gff(records: &Value, path: &str) -> Result<Value> {
    use std::io::Write;
    let path = resolve_write_path(path);
    check_writable(records, "write_gff")?;
    let mut file = OutputFile::create(&path)?;
    writeln!(file, "##gff-version 3")
        .map_err(|e| BioLangError::runtime(ErrorKind::IOError, e.to_string(), None))?;
    let mut count = 0i64;
    for_each_item(
        records,
        "write_gff",
        &["seqid|chrom", "start", "end"],
        |item| {
            if let Value::Record(map) = item {
                // A missing value is "." in GFF; nil used to be written as "nil".
                let column = |keys: &[&str], absent: &str| -> String {
                    match keys.iter().find_map(|key| map.get(*key)) {
                        None | Some(Value::Nil) => absent.to_string(),
                        Some(Value::Record(attrs)) | Some(Value::Map(attrs)) => {
                            if attrs.is_empty() {
                                ".".to_string()
                            } else {
                                attrs
                                    .iter()
                                    .map(|(k, v)| format!("{k}={v}"))
                                    .collect::<Vec<_>>()
                                    .join(";")
                            }
                        }
                        Some(v) => format!("{v}"),
                    }
                };
                let seqid = column(&["seqid", "chrom"], ".");
                let source = column(&["source"], ".");
                let feature = column(&["type", "feature"], ".");
                let start = column(&["start"], "0");
                let end = column(&["end"], "0");
                let score = column(&["score"], ".");
                let strand = column(&["strand"], ".");
                let phase = column(&["phase", "frame"], ".");
                let attrs = column(&["attributes"], ".");
                writeln!(
                file,
                "{seqid}\t{source}\t{feature}\t{start}\t{end}\t{score}\t{strand}\t{phase}\t{attrs}"
            )
                .map_err(io_error)?;
                count += 1;
            }
            Ok(())
        },
    )?;
    file.finish()?;
    Ok(Value::Int(count))
}
