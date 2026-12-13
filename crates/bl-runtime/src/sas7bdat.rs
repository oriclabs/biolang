//! SAS datasets (`.sas7bdat`), as SAS writes them on any platform: 32- and
//! 64-bit layouts, either byte order, and both of SAS's compressions (RLE,
//! `COMPRESS=CHAR`, and RDC, `COMPRESS=BINARY`).
//!
//! SAS has never published the format. This follows the description by Matt
//! Shotwell (the R sas7bdat package) as implemented in ReadStat (haven) and
//! pandas, and is tested against files SAS wrote (pandas' test data) and
//! files haven wrote.
//!
//! A file is a header and a run of equal-sized pages. Metadata lives in
//! "subheaders" on meta and mix pages; rows fill data pages, follow the
//! subheaders on mix pages, or (in compressed files) are subheaders
//! themselves. Numbers are IEEE doubles, possibly cut to 3 to 7 bytes; any
//! NaN is one of SAS's missing values (`.`, `.A`-`.Z`, `._`). Dates and
//! datetimes, known by their display format, become ISO 8601 text, as in
//! `read_xpt`, `read_sav` and `read_dta`.
//!
//! The parser works on bytes and is WASM-safe.

use crate::stat_formats::{apply_temporal, number_to_value, Temporal};
use crate::xport::{temporal, text};
use bl_core::error::{BioLangError, Result};
use bl_core::value::{ColumnMeta, Table, TableMeta, Value};
use std::sync::Arc;

const MAGIC: [u8; 32] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xc2, 0xea, 0x81, 0x60, 0xb3, 0x14, 0x11, 0xcf, 0xbd, 0x92,
    0x08, 0x00, 0x09, 0xc7, 0x31, 0x8c, 0x18, 0x1f, 0x10, 0x11,
];

fn bad(message: String) -> BioLangError {
    BioLangError::type_error(format!("read_sas(): {message}"), None)
}

fn damaged(what: &str) -> BioLangError {
    bad(format!(
        "{what} lies outside the file; it is cut short or damaged"
    ))
}

/// True when `bytes` start like a SAS dataset.
pub fn is_sas7bdat(bytes: &[u8]) -> bool {
    bytes.len() >= 32 && bytes[..32] == MAGIC
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compression {
    None,
    Rle,
    Rdc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signature {
    RowSize,
    ColumnSize,
    Counts,
    ColumnText,
    ColumnName,
    ColumnAttributes,
    FormatAndLabel,
    ColumnList,
}

/// Subheader signatures: 4 bytes in 32-bit files, 8 in 64-bit ones, with
/// either byte order (pandas' table).
fn signature(sig: &[u8]) -> Option<Signature> {
    use Signature::*;
    let known: &[(&[u8], Signature)] = &[
        (b"\xF7\xF7\xF7\xF7", RowSize),
        (b"\x00\x00\x00\x00\xF7\xF7\xF7\xF7", RowSize),
        (b"\xF7\xF7\xF7\xF7\x00\x00\x00\x00", RowSize),
        (b"\xF7\xF7\xF7\xF7\xFF\xFF\xFB\xFE", RowSize),
        (b"\xF6\xF6\xF6\xF6", ColumnSize),
        (b"\x00\x00\x00\x00\xF6\xF6\xF6\xF6", ColumnSize),
        (b"\xF6\xF6\xF6\xF6\x00\x00\x00\x00", ColumnSize),
        (b"\xF6\xF6\xF6\xF6\xFF\xFF\xFB\xFE", ColumnSize),
        (b"\x00\xFC\xFF\xFF", Counts),
        (b"\xFF\xFF\xFC\x00", Counts),
        (b"\x00\xFC\xFF\xFF\xFF\xFF\xFF\xFF", Counts),
        (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFC\x00", Counts),
        (b"\xFD\xFF\xFF\xFF", ColumnText),
        (b"\xFF\xFF\xFF\xFD", ColumnText),
        (b"\xFD\xFF\xFF\xFF\xFF\xFF\xFF\xFF", ColumnText),
        (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFD", ColumnText),
        (b"\xFF\xFF\xFF\xFF", ColumnName),
        (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF", ColumnName),
        (b"\xFC\xFF\xFF\xFF", ColumnAttributes),
        (b"\xFF\xFF\xFF\xFC", ColumnAttributes),
        (b"\xFC\xFF\xFF\xFF\xFF\xFF\xFF\xFF", ColumnAttributes),
        (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFC", ColumnAttributes),
        (b"\xFE\xFB\xFF\xFF", FormatAndLabel),
        (b"\xFF\xFF\xFB\xFE", FormatAndLabel),
        (b"\xFE\xFB\xFF\xFF\xFF\xFF\xFF\xFF", FormatAndLabel),
        (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFB\xFE", FormatAndLabel),
        (b"\xFE\xFF\xFF\xFF", ColumnList),
        (b"\xFF\xFF\xFF\xFE", ColumnList),
        (b"\xFE\xFF\xFF\xFF\xFF\xFF\xFF\xFF", ColumnList),
        (b"\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFE", ColumnList),
    ];
    known.iter().find(|(k, _)| *k == sig).map(|(_, s)| *s)
}

struct Column {
    name: String,
    label: String,
    format: String,
    numeric: bool,
    offset: usize,
    length: usize,
}

/// A row: where its bytes are, and whether they are compressed.
struct RowAt {
    start: usize,
    len: usize,
}

struct Reader<'a> {
    b: &'a [u8],
    u64: bool,
    le: bool,
}

impl Reader<'_> {
    fn int_len(&self) -> usize {
        if self.u64 {
            8
        } else {
            4
        }
    }

    fn slice(&self, at: usize, len: usize, what: &str) -> Result<&[u8]> {
        at.checked_add(len)
            .and_then(|end| self.b.get(at..end))
            .ok_or_else(|| damaged(what))
    }

    fn uint(&self, at: usize, width: usize, what: &str) -> Result<usize> {
        let s = self.slice(at, width, what)?;
        let mut v: u64 = 0;
        if self.le {
            for &c in s.iter().rev() {
                v = (v << 8) | u64::from(c);
            }
        } else {
            for &c in s {
                v = (v << 8) | u64::from(c);
            }
        }
        usize::try_from(v).map_err(|_| damaged(what))
    }

    fn word(&self, at: usize, what: &str) -> Result<usize> {
        self.uint(at, self.int_len(), what)
    }
}

/// Everything learnt from the metadata subheaders.
#[derive(Default)]
struct Meta {
    row_length: usize,
    row_count: usize,
    mix_page_rows: usize,
    column_count: Option<usize>,
    text_blocks: Vec<std::ops::Range<usize>>,
    names: Vec<String>,
    attributes: Vec<(usize, usize, bool)>,
    formats: Vec<(String, String)>,
    compression: Option<Compression>,
}

pub fn parse_sas7bdat_bytes(bytes: &[u8]) -> Result<Table> {
    if !is_sas7bdat(bytes) {
        if bytes.starts_with(b"HEADER RECORD*******LIB") {
            return Err(bad(
                "this is a SAS transport file; read it with read_xpt".into()
            ));
        }
        return Err(bad("not a SAS dataset (.sas7bdat)".into()));
    }
    let header = bytes.get(..288).ok_or_else(|| damaged("the header"))?;
    // Byte 32 marks a 64-bit layout, byte 35 four bytes of padding before
    // the header's sizes (ReadStat's a2 and a1).
    let align = if header[35] == b'3' { 4 } else { 0 };
    let r = Reader {
        b: bytes,
        u64: header[32] == b'3',
        le: header[37] == 1,
    };
    let header_length = r.uint(196 + align, 4, "the header")?;
    let page_size = r.uint(200 + align, 4, "the header")?;
    if page_size == 0 || header_length < 288 {
        return Err(bad("the header gives impossible sizes".into()));
    }
    let page_count = bytes.len().saturating_sub(header_length) / page_size;
    let stated = r.word(204 + align, "the header")?;
    if page_count < stated {
        return Err(bad(format!(
            "the file holds {page_count} of its {stated} pages; it is cut short or damaged"
        )));
    }
    let bit_offset = if r.u64 { 32 } else { 16 };
    let pointer_len = if r.u64 { 24 } else { 12 };

    let mut meta = Meta::default();
    let mut rows: Vec<RowAt> = Vec::new();
    for p in 0..page_count {
        let page = header_length + p * page_size;
        let kind = r.uint(page + bit_offset, 2, "a page header")? & 0xFF00;
        let blocks = r.uint(page + bit_offset + 2, 2, "a page header")?;
        let subheaders = r.uint(page + bit_offset + 4, 2, "a page header")?;
        let (is_meta, is_mix, is_data) = match kind {
            0x0000 | 0x4000 | 0x0400 => (true, false, false),
            0x0200 => (true, true, false),
            0x0100 => (false, false, true),
            // Compressed-page markers and anything newer: no rows we know of.
            _ => continue,
        };
        if is_meta {
            for i in 0..subheaders {
                let at = page + bit_offset + 8 + i * pointer_len;
                let offset = r.word(at, "a subheader pointer")?;
                let length = r.word(at + r.int_len(), "a subheader pointer")?;
                let compressed = r.uint(at + 2 * r.int_len(), 1, "a subheader pointer")?;
                let kind = r.uint(at + 2 * r.int_len() + 1, 1, "a subheader pointer")?;
                // Empty or truncated (1) subheaders carry nothing.
                if length == 0 || compressed == 1 {
                    continue;
                }
                let start = page + offset;
                r.slice(start, length, "a subheader")?;
                let sig = r.slice(start, r.int_len(), "a subheader")?;
                match signature(sig) {
                    Some(s) => read_subheader(&r, &mut meta, s, start, length)?,
                    // In a compressed file, rows are subheaders of type 1.
                    None if meta.compression.is_some_and(|c| c != Compression::None)
                        && (compressed == 4 || compressed == 0)
                        && kind == 1 =>
                    {
                        rows.push(RowAt { start, len: length });
                    }
                    None => {}
                }
            }
        }
        let width = meta.row_length;
        if width == 0 {
            continue;
        }
        if is_mix {
            let mut first = bit_offset + 8 + subheaders * pointer_len;
            first += first % 8;
            let room = page_size.saturating_sub(first) / width;
            let n = meta.mix_page_rows.min(room);
            for k in 0..n {
                rows.push(RowAt {
                    start: page + first + k * width,
                    len: width,
                });
            }
        } else if is_data {
            let first = bit_offset + 8;
            let n = blocks.min(page_size.saturating_sub(first) / width);
            for k in 0..n {
                rows.push(RowAt {
                    start: page + first + k * width,
                    len: width,
                });
            }
        }
    }
    build_table(&r, meta, rows)
}

fn read_subheader(
    r: &Reader,
    meta: &mut Meta,
    sig: Signature,
    start: usize,
    length: usize,
) -> Result<()> {
    let w = r.int_len();
    match sig {
        Signature::RowSize => {
            meta.row_length = r.word(start + 5 * w, "the row size")?;
            meta.row_count = r.word(start + 6 * w, "the row size")?;
            meta.mix_page_rows = r.word(start + 15 * w, "the row size")?;
        }
        Signature::ColumnSize => {
            meta.column_count = Some(r.word(start + w, "the column count")?);
        }
        Signature::ColumnText => {
            let size = r.uint(start + w, 2, "column text")?;
            r.slice(start + w, size, "column text")?;
            meta.text_blocks.push(start + w..start + w + size);
            if meta.text_blocks.len() == 1 {
                let block = &r.b[start + w..start + w + size];
                let has = |needle: &[u8]| block.windows(needle.len()).any(|x| x == needle);
                meta.compression = Some(if has(b"SASYZCRL") {
                    Compression::Rle
                } else if has(b"SASYZCR2") {
                    Compression::Rdc
                } else {
                    Compression::None
                });
            }
        }
        Signature::ColumnName => {
            let count = length.saturating_sub(2 * w + 12) / 8;
            for i in 0..count {
                let at = start + w + 8 * (i + 1);
                let name = text_ref(r, meta, at, "a column name")?;
                meta.names.push(name);
            }
        }
        Signature::ColumnAttributes => {
            let count = length.saturating_sub(2 * w + 12) / (w + 8);
            for i in 0..count {
                let step = i * (w + 8);
                let offset = r.word(start + w + 8 + step, "column attributes")?;
                let len = r.uint(start + 2 * w + 8 + step, 4, "column attributes")?;
                let kind = r.uint(start + 2 * w + 14 + step, 1, "column attributes")?;
                meta.attributes.push((offset, len, kind == 1));
            }
        }
        Signature::FormatAndLabel => {
            let base = start + 3 * w;
            let format = text_ref(r, meta, base + 22, "a column format")?;
            let label = text_ref(r, meta, base + 28, "a column label")?;
            meta.formats.push((format, label));
        }
        Signature::Counts | Signature::ColumnList => {}
    }
    Ok(())
}

/// Text named by (block, offset, length), three 16-bit numbers at `at`.
fn text_ref(r: &Reader, meta: &Meta, at: usize, what: &str) -> Result<String> {
    let block = r.uint(at, 2, what)?;
    let offset = r.uint(at + 2, 2, what)?;
    let len = r.uint(at + 4, 2, what)?;
    if len == 0 {
        return Ok(String::new());
    }
    // pandas and ReadStat clamp a block number past the last to the last.
    let Some(range) = meta.text_blocks.get(block).or(meta.text_blocks.last()) else {
        return Ok(String::new());
    };
    let start = range.start + offset;
    if start + len > range.end {
        return Err(damaged(what));
    }
    Ok(text(&r.b[start..start + len]))
}

fn build_table(r: &Reader, meta: Meta, rows: Vec<RowAt>) -> Result<Table> {
    let count = meta.column_count.unwrap_or(meta.attributes.len());
    if meta.names.len() < count || meta.attributes.len() < count {
        return Err(bad(format!(
            "the file describes {count} columns but names {} and lays out {}",
            meta.names.len(),
            meta.attributes.len()
        )));
    }
    let mut columns = Vec::with_capacity(count);
    for i in 0..count {
        let (offset, length, numeric) = meta.attributes[i];
        if offset + length > meta.row_length || (numeric && !(1..=8).contains(&length)) {
            return Err(bad(format!(
                "column {} has an impossible layout",
                meta.names[i]
            )));
        }
        let (format, label) = meta.formats.get(i).cloned().unwrap_or_default();
        columns.push(Column {
            name: meta.names[i].clone(),
            label,
            format,
            numeric,
            offset,
            length,
        });
    }

    let compression = meta.compression.unwrap_or(Compression::None);
    let width = meta.row_length;
    // SAS caps a row at 32767 variables of up to 32767 bytes; a damaged
    // header must not make this allocate gigabytes per row.
    if width > 1 << 30 {
        return Err(bad(format!("the row length {width} is impossible")));
    }
    // A dataset without variables still counts its rows.
    if width > 0 && rows.len() < meta.row_count {
        return Err(bad(format!(
            "the file says it has {} rows and holds {}; it is cut short or damaged",
            meta.row_count,
            rows.len()
        )));
    }
    let mut out = Vec::with_capacity(meta.row_count.min(rows.len()));
    let mut buffer = Vec::new();
    for at in rows.iter().take(meta.row_count) {
        let raw = &r.b[at.start..at.start + at.len];
        let row: &[u8] = if at.len < width {
            buffer.clear();
            match compression {
                Compression::Rle => rle(raw, &mut buffer, width)?,
                Compression::Rdc => rdc(raw, &mut buffer, width)?,
                Compression::None => {
                    return Err(bad("a row is shorter than the row length".into()))
                }
            }
            buffer.resize(width, 0);
            &buffer
        } else {
            &raw[..width]
        };
        out.push(
            columns
                .iter()
                .map(|c| {
                    let cell = &row[c.offset..c.offset + c.length];
                    if c.numeric {
                        number(cell, r.le)
                    } else {
                        Value::Str(text(cell))
                    }
                })
                .collect::<Vec<_>>(),
        );
    }
    let kinds: Vec<Option<Temporal>> = columns
        .iter()
        .map(|c| if c.numeric { temporal(&c.format) } else { None })
        .collect();
    apply_temporal(&mut out, &kinds);

    let mut table_meta = TableMeta::default();
    for c in &columns {
        if !c.label.is_empty() {
            table_meta.columns.insert(
                c.name.clone(),
                ColumnMeta {
                    label: Some(c.label.clone()),
                    ..ColumnMeta::default()
                },
            );
        }
    }
    let table_meta = (!table_meta.is_empty()).then(|| Arc::new(table_meta));
    Ok(Table::new(columns.into_iter().map(|c| c.name).collect(), out).with_meta(table_meta))
}

/// A double cut to its first `cell.len()` significant bytes.
fn number(cell: &[u8], le: bool) -> Value {
    let mut x = [0u8; 8];
    let n = cell.len();
    let value = if le {
        x[8 - n..].copy_from_slice(cell);
        f64::from_le_bytes(x)
    } else {
        x[..n].copy_from_slice(cell);
        f64::from_be_bytes(x)
    };
    if value.is_nan() {
        Value::Nil
    } else {
        number_to_value(value)
    }
}

fn overrun() -> BioLangError {
    bad("a compressed row does not decompress cleanly; the file is damaged".into())
}

/// SAS's run-length compression (COMPRESS=CHAR), as ReadStat decodes it.
fn rle(input: &[u8], out: &mut Vec<u8>, limit: usize) -> Result<()> {
    let mut i = 0;
    let byte = |i: usize| input.get(i).copied().ok_or_else(overrun);
    while i < input.len() {
        let command = input[i] >> 4;
        let low = usize::from(input[i] & 0x0F);
        i += 1;
        let (copy, insert): (usize, Option<(usize, u8)>) = match command {
            0x0 => {
                let n = usize::from(byte(i)?) + 64 + low * 256;
                i += 1;
                (n, None)
            }
            0x1 => {
                let n = usize::from(byte(i)?) + 64 + low * 256 + 4096;
                i += 1;
                (n, None)
            }
            0x2 => (low + 96, None),
            0x4 => {
                let n = usize::from(byte(i)?) + 18 + low * 256;
                let b = byte(i + 1)?;
                i += 2;
                (0, Some((n, b)))
            }
            0x5 | 0x6 | 0x7 => {
                let n = usize::from(byte(i)?) + 17 + low * 256;
                i += 1;
                let b = [b'@', b' ', 0][usize::from(command - 5)];
                (0, Some((n, b)))
            }
            0x8 => (low + 1, None),
            0x9 => (low + 17, None),
            0xA => (low + 33, None),
            0xB => (low + 49, None),
            0xC => {
                let b = byte(i)?;
                i += 1;
                (0, Some((low + 3, b)))
            }
            0xD => (0, Some((low + 2, b'@'))),
            0xE => (0, Some((low + 2, b' '))),
            0xF => (0, Some((low + 2, 0))),
            _ => return Err(overrun()),
        };
        if copy > 0 {
            let src = input.get(i..i + copy).ok_or_else(overrun)?;
            out.extend_from_slice(src);
            i += copy;
        }
        if let Some((n, b)) = insert {
            out.resize(out.len() + n, b);
        }
        if out.len() > limit {
            return Err(overrun());
        }
    }
    Ok(())
}

/// Ross Data Compression (COMPRESS=BINARY), as ReadStat and pandas decode it.
fn rdc(input: &[u8], out: &mut Vec<u8>, limit: usize) -> Result<()> {
    let byte = |i: usize| input.get(i).copied().ok_or_else(overrun);
    let mut i = 0;
    let mut control: u16 = 0;
    let mut mask: u16 = 0;
    while i < input.len() {
        mask >>= 1;
        if mask == 0 {
            control = u16::from_be_bytes([byte(i)?, byte(i + 1)?]);
            i += 2;
            mask = 0x8000;
            if i >= input.len() {
                break;
            }
        }
        if control & mask == 0 {
            out.push(byte(i)?);
            i += 1;
        } else {
            let command = byte(i)? >> 4;
            let count = usize::from(byte(i)? & 0x0F);
            i += 1;
            match command {
                0 => {
                    let b = byte(i)?;
                    i += 1;
                    out.resize(out.len() + count + 3, b);
                }
                1 => {
                    let n = count + (usize::from(byte(i)?) << 4) + 19;
                    let b = byte(i + 1)?;
                    i += 2;
                    out.resize(out.len() + n, b);
                }
                _ => {
                    let back = count + 3 + (usize::from(byte(i)?) << 4);
                    i += 1;
                    let n = if command == 2 {
                        let n = usize::from(byte(i)?) + 16;
                        i += 1;
                        n
                    } else {
                        usize::from(command)
                    };
                    let from = out.len().checked_sub(back).ok_or_else(overrun)?;
                    for k in 0..n {
                        let b = out[from + k];
                        out.push(b);
                    }
                }
            }
        }
        if out.len() > limit {
            return Err(overrun());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_commands() {
        let mut out = Vec::new();
        // Copy 2 literal bytes (0x81), 4 blanks (0xE2), 5 x 'z' (0xC2 'z').
        rle(&[0x81, b'a', b'b', 0xE2, 0xC2, b'z'], &mut out, 100).unwrap();
        assert_eq!(out, b"ab    zzzzz");
        let mut long = Vec::new();
        // 0x60: 17 + 3 blanks; 0x70: 17 zero bytes.
        rle(&[0x60, 3, 0x70, 0], &mut long, 100).unwrap();
        assert_eq!(long, [&[b' '; 20][..], &[0u8; 17][..]].concat());
        assert!(rle(&[0x85, b'a'], &mut Vec::new(), 100).is_err());
    }

    #[test]
    fn rdc_commands() {
        let mut out = Vec::new();
        // Control word: literal, literal, short run, short pattern.
        // 0x3000 = bits 3 and 4 from the top set.
        rdc(
            &[0x30, 0x00, b'a', b'b', 0x01, b'x', 0x32, 0x00],
            &mut out,
            100,
        )
        .unwrap();
        // "ab", then 4 x 'x', then 3 bytes copied from 5 back: "bxx".
        assert_eq!(out, b"abxxxxbxx");
        assert!(rdc(&[0x80, 0x00, 0x30, 0x09], &mut Vec::new(), 100).is_err());
    }
}
