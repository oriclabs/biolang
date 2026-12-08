//! BAM and SAM readers for builds with no filesystem: the browser.
//!
//! `bam(path)` and `sam(path)` stream one read at a time; `read_bam(path)`
//! and `read_sam(path)` return a table. Both give the native readers'
//! fields: qname, flag, rname, pos, mapq, cigar, rnext, pnext, tlen, seq and
//! qual. A BAM file is a series of gzip members (BGZF), so it is read through
//! the same decompressor as a `.gz` file, piece by piece when the host holds
//! it that way; the records are then decoded as the SAM/BAM specification
//! lays them out. Reading a region needs the index, which this does not use.

use std::io::{BufRead, BufReader, Cursor, Read};

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{RecordMap, StreamFailure, StreamValue, Table, Value};

use crate::browser_files::ChunkReader;

pub const READ_COLUMNS: [&str; 11] = [
    "qname", "flag", "rname", "pos", "mapq", "cigar", "rnext", "pnext", "tlen", "seq", "qual",
];

/// Decompressed bytes held while reading: one BGZF block is at most 64 KiB.
const BUFFER: usize = 1 << 17;

fn io_error(fn_name: &str, message: impl std::fmt::Display) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, format!("{fn_name}: {message}"), None)
}

/// The file's bytes: in pieces when the host holds the file that way, else
/// whole from the registered files or the host's bytes hook.
fn open_bytes(path: &str, fn_name: &str) -> Result<Box<dyn Read + Send>> {
    if let Some(reader) = ChunkReader::open(path) {
        return Ok(Box::new(reader));
    }
    let bytes = crate::browser_files::read_registered(path, fn_name)?;
    Ok(Box::new(Cursor::new(bytes)))
}

#[cfg(feature = "zlib")]
fn bgzf(
    inner: Box<dyn Read + Send>,
    _path: &str,
    _fn_name: &str,
) -> Result<Box<dyn BufRead + Send>> {
    let decoder = flate2::read::MultiGzDecoder::new(BufReader::with_capacity(BUFFER, inner));
    Ok(Box::new(BufReader::with_capacity(BUFFER, decoder)))
}

#[cfg(not(feature = "zlib"))]
fn bgzf(
    _inner: Box<dyn Read + Send>,
    path: &str,
    fn_name: &str,
) -> Result<Box<dyn BufRead + Send>> {
    Err(io_error(
        fn_name,
        format!("'{path}' is compressed, and this build cannot decompress gzip"),
    ))
}

// ── Little-endian fields ────────────────────────────────────────

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn read_i32(reader: &mut dyn Read) -> std::io::Result<i32> {
    let mut word = [0u8; 4];
    reader.read_exact(&mut word)?;
    Ok(i32::from_le_bytes(word))
}

/// A length from the file, refused when negative or absurd.
fn length(value: i32, what: &str) -> std::result::Result<usize, String> {
    usize::try_from(value)
        .ok()
        .filter(|n| *n < (1 << 30))
        .ok_or_else(|| format!("the {what} length {value} is not valid"))
}

// ── BAM ─────────────────────────────────────────────────────────

/// The reads of a BAM file, decoded one at a time.
struct BamReads {
    reader: Box<dyn BufRead + Send>,
    references: Vec<String>,
    record: Vec<u8>,
    failure: StreamFailure,
    fn_name: &'static str,
}

impl BamReads {
    /// Read the header: the magic, the SAM header text, and the reference
    /// names reads point to by number.
    fn open(path: &str, fn_name: &'static str, failure: StreamFailure) -> Result<BamReads> {
        let mut reader = bgzf(open_bytes(path, fn_name)?, path, fn_name)?;
        let not_bam = |reason: String| {
            io_error(
                fn_name,
                format!("'{path}' is not a BAM file ({reason}). Read a SAM file with sam() or read_sam()."),
            )
        };
        let mut magic = [0u8; 4];
        reader
            .read_exact(&mut magic)
            .map_err(|error| not_bam(error.to_string()))?;
        if &magic != b"BAM\x01" {
            return Err(not_bam(
                "it does not start with the BAM signature".to_string(),
            ));
        }
        let header = (|| -> std::result::Result<Vec<String>, String> {
            let text_len = length(read_i32(&mut reader).map_err(|e| e.to_string())?, "header")?;
            std::io::copy(
                &mut (&mut reader).take(text_len as u64),
                &mut std::io::sink(),
            )
            .map_err(|e| e.to_string())?;
            let count = length(
                read_i32(&mut reader).map_err(|e| e.to_string())?,
                "reference count",
            )?;
            let mut references = Vec::with_capacity(count.min(1 << 16));
            for _ in 0..count {
                let name_len = length(
                    read_i32(&mut reader).map_err(|e| e.to_string())?,
                    "reference name",
                )?;
                let mut name = vec![0u8; name_len];
                reader.read_exact(&mut name).map_err(|e| e.to_string())?;
                while name.last() == Some(&0) {
                    name.pop();
                }
                references.push(String::from_utf8_lossy(&name).into_owned());
                read_i32(&mut reader).map_err(|e| e.to_string())?;
            }
            Ok(references)
        })();
        let references = header.map_err(|reason| {
            io_error(
                fn_name,
                format!("cannot read the header of '{path}': {reason}"),
            )
        })?;
        Ok(BamReads {
            reader,
            references,
            record: Vec::new(),
            failure,
            fn_name,
        })
    }

    fn fail(&self, message: impl std::fmt::Display) -> Option<Value> {
        self.failure.report(format!("{}: {message}", self.fn_name));
        None
    }

    /// Read the next record's bytes into `self.record`. `Ok(false)` at the
    /// end of the file, which may only fall between two records.
    fn next_record(&mut self) -> std::result::Result<bool, String> {
        let mut word = [0u8; 4];
        let mut got = 0;
        while got < 4 {
            match self.reader.read(&mut word[got..]) {
                Ok(0) if got == 0 => return Ok(false),
                Ok(0) => return Err("the file ends in the middle of a read".to_string()),
                Ok(n) => got += n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        let size = length(i32::from_le_bytes(word), "read")?;
        if size < 32 {
            return Err(format!("a read of {size} bytes is too short to be valid"));
        }
        self.record.resize(size, 0);
        self.reader.read_exact(&mut self.record).map_err(|error| {
            if error.kind() == std::io::ErrorKind::UnexpectedEof {
                "the file ends in the middle of a read".to_string()
            } else {
                error.to_string()
            }
        })?;
        Ok(true)
    }
}

impl Iterator for BamReads {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        match self.next_record() {
            Ok(false) => None,
            Ok(true) => match decode_read(&self.record, &self.references) {
                Ok(read) => Some(read),
                Err(reason) => self.fail(reason),
            },
            Err(reason) => self.fail(reason),
        }
    }
}

const CIGAR_OPS: &[u8; 9] = b"MIDNSHP=X";
const BASES: &[u8; 16] = b"=ACMGRSVTWYHKDBN";

fn reference_name(references: &[String], id: i32) -> String {
    usize::try_from(id)
        .ok()
        .and_then(|id| references.get(id))
        .cloned()
        .unwrap_or_else(|| "*".to_string())
}

fn cigar_text(ops: impl Iterator<Item = u32>) -> std::result::Result<String, String> {
    let mut text = String::new();
    for op in ops {
        let kind = CIGAR_OPS
            .get((op & 0xf) as usize)
            .ok_or_else(|| format!("CIGAR operation {} is not valid", op & 0xf))?;
        text.push_str(&(op >> 4).to_string());
        text.push(*kind as char);
    }
    Ok(if text.is_empty() {
        "*".to_string()
    } else {
        text
    })
}

/// The values of a `CG:B:I` tag, where a read with more than 65,535 CIGAR
/// operations keeps them.
fn long_cigar(aux: &[u8]) -> Option<Vec<u32>> {
    let mut at = 0;
    while at + 3 <= aux.len() {
        let tag = &aux[at..at + 2];
        let kind = aux[at + 2];
        at += 3;
        let size = match kind {
            b'A' | b'c' | b'C' => 1,
            b's' | b'S' => 2,
            b'i' | b'I' | b'f' => 4,
            b'Z' | b'H' => {
                let end = aux[at..].iter().position(|&b| b == 0)?;
                at += end + 1;
                continue;
            }
            b'B' => {
                let sub = *aux.get(at)?;
                let count = u32_at(aux.get(at..at + 5)?, 1) as usize;
                let width = match sub {
                    b'c' | b'C' => 1,
                    b's' | b'S' => 2,
                    b'i' | b'I' | b'f' => 4,
                    _ => return None,
                };
                let values = aux.get(at + 5..at + 5 + count.checked_mul(width)?)?;
                if tag == b"CG" && sub == b'I' {
                    return Some(values.chunks_exact(4).map(|w| u32_at(w, 0)).collect());
                }
                at += 5 + count * width;
                continue;
            }
            _ => return None,
        };
        at += size;
    }
    None
}

/// One BAM record as the native reader gives it.
fn decode_read(bytes: &[u8], references: &[String]) -> std::result::Result<Value, String> {
    let damaged = || "a read is damaged: its fields run past its end".to_string();
    let ref_id = i32_at(bytes, 0);
    let pos = i32_at(bytes, 4);
    let name_len = bytes[8] as usize;
    let mapq = bytes[9];
    let cigar_count = u16_at(bytes, 12) as usize;
    let flag = u16_at(bytes, 14);
    let seq_len = length(i32_at(bytes, 16), "sequence")?;
    let mate_ref_id = i32_at(bytes, 20);
    let mate_pos = i32_at(bytes, 24);
    let tlen = i32_at(bytes, 28);

    let mut at = 32;
    let name = bytes.get(at..at + name_len).ok_or_else(damaged)?;
    at += name_len;
    let name = name.strip_suffix(&[0]).unwrap_or(name);
    let qname = if name.is_empty() {
        "*".to_string()
    } else {
        String::from_utf8_lossy(name).into_owned()
    };

    let cigar_bytes = bytes.get(at..at + cigar_count * 4).ok_or_else(damaged)?;
    at += cigar_count * 4;
    let ops: Vec<u32> = cigar_bytes.chunks_exact(4).map(|w| u32_at(w, 0)).collect();

    let packed = bytes
        .get(at..at + seq_len.div_ceil(2))
        .ok_or_else(damaged)?;
    at += seq_len.div_ceil(2);
    let seq: String = if seq_len == 0 {
        "*".to_string()
    } else {
        (0..seq_len)
            .map(|i| {
                let byte = packed[i / 2];
                let code = if i % 2 == 0 { byte >> 4 } else { byte & 0xf };
                BASES[code as usize] as char
            })
            .collect()
    };

    let quality = bytes.get(at..at + seq_len).ok_or_else(damaged)?;
    at += seq_len;
    let qual: String = if seq_len == 0 || quality[0] == 0xff {
        "*".to_string()
    } else {
        quality.iter().map(|q| (q + 33) as char).collect()
    };

    // A read with too many operations for the field holds `<len>S<ref>N`
    // there and the real ones in its CG tag.
    let placeholder = ops.len() == 2
        && ops[0] & 0xf == 4
        && (ops[0] >> 4) as usize == seq_len
        && ops[1] & 0xf == 3;
    let cigar = match placeholder.then(|| long_cigar(&bytes[at..])).flatten() {
        Some(real) => cigar_text(real.into_iter())?,
        None => cigar_text(ops.into_iter())?,
    };

    let one_based = |p: i32| if p >= 0 { p as i64 + 1 } else { 0 };
    let mut map = RecordMap::with_capacity(READ_COLUMNS.len());
    for (key, value) in READ_COLUMNS.iter().zip([
        Value::Str(qname),
        Value::Int(flag as i64),
        Value::Str(reference_name(references, ref_id)),
        Value::Int(one_based(pos)),
        Value::Int(mapq as i64),
        Value::Str(cigar),
        Value::Str(reference_name(references, mate_ref_id)),
        Value::Int(one_based(mate_pos)),
        Value::Int(tlen as i64),
        Value::Str(seq),
        Value::Str(qual),
    ]) {
        map.insert(key.to_string(), value);
    }
    Ok(Value::Record(map.into()))
}

// ── SAM ─────────────────────────────────────────────────────────

fn int_or_text(text: &str) -> Value {
    text.parse::<i64>()
        .map(Value::Int)
        .unwrap_or_else(|_| Value::Str(text.to_string()))
}

/// A SAM alignment line as the native reader gives it; headers and short
/// lines give `None`.
fn sam_line(line: &str) -> Option<Value> {
    if line.is_empty() || line.starts_with('@') {
        return None;
    }
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() < 11 {
        return None;
    }
    let mut map = RecordMap::with_capacity(READ_COLUMNS.len());
    for (i, key) in READ_COLUMNS.iter().enumerate() {
        let value = match i {
            1 | 3 | 4 | 7 | 8 => int_or_text(fields[i]),
            _ => Value::Str(fields[i].to_string()),
        };
        map.insert(key.to_string(), value);
    }
    Some(Value::Record(map.into()))
}

// ── Entry points ────────────────────────────────────────────────

fn read_row(value: &Value) -> Vec<Value> {
    match value {
        Value::Record(map) => map.values().cloned().collect(),
        _ => Vec::new(),
    }
}

fn table_of(reads: Vec<Value>) -> Value {
    Value::Table(Table::new(
        READ_COLUMNS.iter().map(|c| c.to_string()).collect(),
        reads.iter().map(read_row).collect(),
    ))
}

/// `bam(path)`: a stream of reads.
pub fn bam_stream(path: &str) -> Result<Value> {
    let failure = StreamFailure::new();
    let reads = BamReads::open(path, "bam", failure.clone())?;
    Ok(Value::Stream(StreamValue::with_failure(
        format!("bam:{path}"),
        Box::new(reads),
        failure,
    )))
}

/// `read_bam(path)`: every read, as a table.
pub fn bam_table(path: &str) -> Result<Value> {
    let failure = StreamFailure::new();
    let reads: Vec<Value> = BamReads::open(path, "read_bam", failure.clone())?.collect();
    match failure.error() {
        Some(error) => Err(error),
        None => Ok(table_of(reads)),
    }
}

/// `sam(path)` (`stream`) or `read_sam(path)`, from the file's lines.
pub fn sam(path: &str, lines: crate::bio_wasm::Lines, stream: bool) -> Result<Value> {
    let failure = lines.failure();
    let reads = lines.filter_map(|line| sam_line(&line));
    if stream {
        return Ok(Value::Stream(StreamValue::with_failure(
            format!("sam:{path}"),
            Box::new(reads),
            failure,
        )));
    }
    let reads: Vec<Value> = reads.collect();
    match failure.error() {
        Some(error) => Err(error),
        None => Ok(table_of(reads)),
    }
}
