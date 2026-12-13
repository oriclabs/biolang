//! SAS transport files (`.xpt`), versions 5 and 8.
//!
//! Version 5 is the format the FDA asks for in submissions (SDTM and ADaM
//! datasets); version 8 lifts its limits of 8-character names, 40-character
//! labels and 200-character strings. A file is a library of one or more
//! datasets ("members"), laid out in 80-byte records:
//!
//! ```text
//! LIBRARY / LIBV8 header, then two records naming the library
//! per member:
//!   MEMBER / MEMBV8 header (gives the size of a variable descriptor)
//!   DSCRPTR / DSCPTV8 header, then two records: name, label, type
//!   NAMESTR / NAMSTV8 header (gives the variable count), the descriptors
//!   LABELV8 / LABELV9 header and long labels (version 8, optional)
//!   OBS / OBSV8 header, then the rows, padded to 80 bytes with blanks
//! ```
//!
//! Numbers are IBM System/360 floating point; a missing number is `.`, `._`
//! or `.A`-`.Z` followed by zero bytes. Dates count days from 1960-01-01 and
//! datetimes seconds, marked only by their display format, so a column with
//! a date format becomes ISO 8601 text, as `read_sav` and `read_dta` do.
//!
//! The parser works on bytes and is WASM-safe.

use crate::stat_formats::{apply_temporal, number_to_value, Temporal};
use bl_core::error::{BioLangError, Result};
use bl_core::value::{ColumnMeta, Table, TableMeta, Value};
use std::sync::Arc;

const RECORD: usize = 80;

/// Which dataset of a transport file to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Member {
    /// From 1.
    Index(usize),
    /// Matched without regard to case, as SAS names are.
    Name(String),
}

/// The names of the datasets in a transport file, in order.
pub fn xpt_member_names(bytes: &[u8]) -> Result<Vec<String>> {
    Ok(members(bytes)?.into_iter().map(|m| m.name).collect())
}

/// One dataset of a transport file as a table, with its variable labels and
/// dataset label.
pub fn parse_xpt_bytes(bytes: &[u8], which: &Member) -> Result<Table> {
    let all = members(bytes)?;
    let names = || {
        all.iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let member = match which {
        Member::Index(i) => all.get(i.wrapping_sub(1)).ok_or_else(|| {
            bad(format!(
                "there is no dataset {i}; the file has {} dataset{} ({})",
                all.len(),
                if all.len() == 1 { "" } else { "s" },
                names()
            ))
        })?,
        Member::Name(name) => all
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| {
                bad(format!(
                    "there is no dataset '{name}'; the file has {}",
                    names()
                ))
            })?,
    };
    Ok(member.to_table(bytes))
}

fn bad(message: String) -> BioLangError {
    BioLangError::type_error(format!("read_xpt(): {message}"), None)
}

fn truncated(what: &str) -> BioLangError {
    bad(format!(
        "the file ends inside {what}; it is cut short or damaged"
    ))
}

/// The kind named by a header record ("MEMBER", "OBSV8", ...), if `record`
/// is one.
fn header_kind(record: &[u8]) -> Option<&str> {
    if record.len() < 48
        || &record[..20] != b"HEADER RECORD*******"
        || &record[28..48] != b"HEADER RECORD!!!!!!!"
    {
        return None;
    }
    std::str::from_utf8(&record[20..28]).ok().map(str::trim_end)
}

/// The number written in a header record's digits, from `start` to `end`.
fn header_number(record: &[u8], start: usize, end: usize) -> Option<usize> {
    let text = std::str::from_utf8(record.get(start..end)?).ok()?.trim();
    if text.is_empty() {
        None
    } else {
        text.parse().ok()
    }
}

fn record<'a>(bytes: &'a [u8], at: usize, what: &str) -> Result<&'a [u8]> {
    bytes.get(at..at + RECORD).ok_or_else(|| truncated(what))
}

fn u16_at(b: &[u8], at: usize) -> usize {
    u16::from_be_bytes([b[at], b[at + 1]]) as usize
}

/// Text as stored: haven and recent SAS write UTF-8, older files Latin-1.
/// Trailing blanks are padding.
pub(crate) fn text(b: &[u8]) -> String {
    let end = b
        .iter()
        .rposition(|&c| c != b' ' && c != 0)
        .map_or(0, |i| i + 1);
    let b = &b[..end];
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// An IBM System/360 double (big-endian, base-16 exponent), or `None` for one
/// of SAS's missing values. Short numbers (3 to 7 bytes) drop low bytes.
pub(crate) fn ibm_to_f64(b: &[u8]) -> Option<f64> {
    let mut x = [0u8; 8];
    let n = b.len().min(8);
    x[..n].copy_from_slice(&b[..n]);
    if x[1..].iter().all(|&c| c == 0) && (x[0] == b'.' || x[0] == b'_' || x[0].is_ascii_uppercase())
    {
        return None;
    }
    let mantissa = x[1..].iter().fold(0u64, |m, &c| (m << 8) | u64::from(c));
    if mantissa == 0 {
        return Some(0.0);
    }
    let exponent = i32::from(x[0] & 0x7f) - 64;
    // 0.m in base 16: the 56-bit fraction times 16^exponent.
    let value = mantissa as f64 * 2f64.powi(4 * exponent - 56);
    Some(if x[0] & 0x80 != 0 { -value } else { value })
}

/// The kind of time a SAS display format shows, by its name without width
/// (`DATE9.` is `DATE`). Times of day (TIME, HHMM, TOD) are durations and
/// stay numbers, as SPSS's do.
pub(crate) fn temporal(format: &str) -> Option<Temporal> {
    let name = format
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
    const DATE_PREFIXES: &[&str] = &[
        "DDMMYY", "MMDDYY", "YYMMDD", "MMYY", "YYMM", "YYQ", "MONYY", "YYMON", "WEEKDAT",
        "WORDDAT", "JUL", "DOWNAME", "MONNAME", "NENGO", "MINGUO", "EURDF",
    ];
    const DATES: &[&str] = &[
        "DATE", "DAY", "MONTH", "QTR", "QTRR", "WEEKDAY", "WEEKU", "WEEKV", "WEEKW", "YEAR",
        "E8601DA", "B8601DA", "IS8601DA",
    ];
    const DATETIMES: &[&str] = &[
        "DATETIME", "DATEAMPM", "MDYAMPM", "E8601DT", "B8601DT", "IS8601DT", "E8601DX", "B8601DX",
        "E8601DZ", "B8601DZ", "E8601LX", "B8601LX", "E8601DN", "B8601DN",
    ];
    if DATETIMES.contains(&name) || (name.starts_with("DT") && name.len() > 2) {
        Some(Temporal::SasDateTime)
    } else if DATES.contains(&name) || DATE_PREFIXES.iter().any(|p| name.starts_with(p)) {
        Some(Temporal::SasDate)
    } else {
        None
    }
}

struct Variable {
    name: String,
    label: String,
    format: String,
    numeric: bool,
    length: usize,
    position: usize,
}

struct MemberLayout {
    name: String,
    label: String,
    variables: Vec<Variable>,
    /// The rows, from the first to the end of the padding.
    data: std::ops::Range<usize>,
    /// Version 8 writes the row count; version 5 leaves it to be inferred.
    rows: Option<usize>,
}

fn members(bytes: &[u8]) -> Result<Vec<MemberLayout>> {
    let first = bytes
        .get(..RECORD)
        .ok_or_else(|| bad("the file is too short to be a SAS transport file".into()))?;
    let v8 =
        match header_kind(first) {
            Some("LIBRARY") => false,
            Some("LIBV8") => true,
            _ if bytes.starts_with(b"**COMPRESSED**") => {
                return Err(bad(
                    "this is a SAS CPORT file, which only SAS's PROC CIMPORT reads; \
                 export the data with the XPORT engine or %loc2xpt instead"
                        .into(),
                ))
            }
            _ if crate::sas7bdat::is_sas7bdat(bytes) => return Err(bad(
                "this is a SAS dataset (.sas7bdat), not a transport file; read it with read_sas"
                    .into(),
            )),
            _ => return Err(bad("not a SAS transport file (no library header)".into())),
        };
    let mut out = Vec::new();
    let mut at = 3 * RECORD;
    while at < bytes.len() {
        let (member, next) = member_at(bytes, at, v8)?;
        out.push(member);
        at = next;
    }
    if out.is_empty() {
        return Err(bad("the file holds no datasets".into()));
    }
    Ok(out)
}

/// The member whose header is at `at`, and where the next one starts.
fn member_at(bytes: &[u8], mut at: usize, v8: bool) -> Result<(MemberLayout, usize)> {
    let header = record(bytes, at, "a dataset header")?;
    match header_kind(header) {
        Some("MEMBER") | Some("MEMBV8") => {}
        _ => {
            // Blank padding after the last member is allowed.
            if bytes[at..].iter().all(|&c| c == b' ' || c == 0) {
                return Err(bad("the file holds no datasets".into()));
            }
            return Err(bad(format!("expected a dataset header at byte {at}")));
        }
    }
    // VAX/VMS wrote 136-byte descriptors; everything else 140.
    let descriptor = header_number(header, 74, 78).unwrap_or(140);
    if !(136..=140).contains(&descriptor) {
        return Err(bad(format!(
            "unexpected variable descriptor size {descriptor}"
        )));
    }
    at += RECORD;
    if !matches!(
        header_kind(record(bytes, at, "a dataset header")?),
        Some("DSCRPTR") | Some("DSCPTV8")
    ) {
        return Err(bad(format!("expected a dataset descriptor at byte {at}")));
    }
    at += RECORD;
    let first = record(bytes, at, "a dataset descriptor")?;
    let name = text(if v8 { &first[8..40] } else { &first[8..16] });
    at += RECORD;
    let second = record(bytes, at, "a dataset descriptor")?;
    let label = text(&second[32..72]);
    at += RECORD;

    let names_header = record(bytes, at, "the variable list")?;
    if !matches!(header_kind(names_header), Some("NAMESTR") | Some("NAMSTV8")) {
        return Err(bad(format!("expected the variable list at byte {at}")));
    }
    let count = header_number(names_header, 48, 58).unwrap_or(0);
    at += RECORD;
    let mut variables = Vec::with_capacity(count.min(10_000));
    let mut numbers = Vec::with_capacity(count.min(10_000));
    for i in 0..count {
        let d = bytes
            .get(at + i * descriptor..at + (i + 1) * descriptor)
            .ok_or_else(|| truncated("the variable list"))?;
        let numeric = u16_at(d, 0) == 1;
        let length = u16_at(d, 4);
        let short_name = text(&d[8..16]);
        let long_name = if v8 && descriptor >= 120 {
            text(&d[88..120])
        } else {
            String::new()
        };
        let position = u32::from_be_bytes([d[84], d[85], d[86], d[87]]) as usize;
        numbers.push(u16_at(d, 6));
        variables.push(Variable {
            name: if long_name.is_empty() {
                short_name
            } else {
                long_name
            },
            label: text(&d[16..56]),
            format: text(&d[56..64]),
            numeric,
            length,
            position,
        });
    }
    at += (count * descriptor).div_ceil(RECORD) * RECORD;

    // Version 8: labels longer than 40 characters, and (LABELV9) formats
    // longer than 8.
    let mut next = record(bytes, at, "the data header")?;
    if let Some(kind @ ("LABELV8" | "LABELV9")) = header_kind(next) {
        let with_formats = kind == "LABELV9";
        let labels = header_number(next, 48, 80).unwrap_or(0);
        let mut p = at + RECORD;
        let field = |p: usize, n: usize| bytes.get(p..p + n).ok_or_else(|| truncated("the labels"));
        for _ in 0..labels {
            let head = field(p, if with_formats { 10 } else { 6 })?;
            let number = u16_at(head, 0);
            let lengths: Vec<usize> = (1..head.len() / 2).map(|k| u16_at(head, 2 * k)).collect();
            p += head.len();
            let name_len = lengths[0];
            let label = text(field(p + name_len, lengths[1])?);
            let format = if with_formats {
                text(field(p + name_len + lengths[1], lengths[2])?)
            } else {
                String::new()
            };
            p += lengths.iter().sum::<usize>();
            let index = numbers
                .iter()
                .position(|&n| n == number)
                .or_else(|| number.checked_sub(1).filter(|&i| i < variables.len()));
            if let Some(v) = index.map(|i| &mut variables[i]) {
                v.label = label;
                if !format.is_empty() {
                    v.format = format;
                }
            }
        }
        at += (p - at).div_ceil(RECORD) * RECORD;
        next = record(bytes, at, "the data header")?;
    }
    if !matches!(header_kind(next), Some("OBS") | Some("OBSV8")) {
        return Err(bad(format!("expected the data header at byte {at}")));
    }
    let rows = if v8 {
        header_number(next, 48, 80)
    } else {
        None
    };
    at += RECORD;

    // The rows run to the next member's header, which starts on a record
    // boundary, or to the end of the file.
    let mut end = at;
    while end < bytes.len() {
        if bytes.len() - end >= 48
            && matches!(header_kind(&bytes[end..]), Some("MEMBER") | Some("MEMBV8"))
        {
            break;
        }
        end = (end + RECORD).min(bytes.len());
    }
    let width: usize = variables.iter().map(|v| v.length).sum();
    for v in &variables {
        if v.position + v.length > width || (v.numeric && !(1..=8).contains(&v.length)) {
            return Err(bad(format!("variable {} has an impossible layout", v.name)));
        }
    }
    // Records are padded with blanks, so the space after the last row is
    // shorter than a record. A file that stops inside a record and inside a
    // row was cut there.
    let room = end - at;
    let cut_in_row = !bytes.len().is_multiple_of(RECORD) && width > 0 && room % width != 0;
    if cut_in_row || rows.is_some_and(|n| n.saturating_mul(width) > room) {
        return Err(truncated("the rows"));
    }
    Ok((
        MemberLayout {
            name,
            label,
            variables,
            data: at..end,
            rows,
        },
        end,
    ))
}

impl MemberLayout {
    fn row_count(&self, bytes: &[u8]) -> usize {
        let width: usize = self.variables.iter().map(|v| v.length).sum();
        let room = self.data.len();
        if width == 0 {
            return 0;
        }
        // Some writers leave the count at zero.
        if let Some(n) = self
            .rows
            .filter(|&n| n > 0 && n.saturating_mul(width) <= room)
        {
            return n;
        }
        // Version 5 does not record the count. The last record is padded
        // with blanks, so trailing all-blank rows that fit in that padding
        // are padding (as in ReadStat; a real all-blank last row is lost).
        let mut n = room / width;
        while n > 0 {
            let start = self.data.start + (n - 1) * width;
            let in_padding = (n - 1) * width + RECORD > room;
            if in_padding && bytes[start..start + width].iter().all(|&c| c == b' ') {
                n -= 1;
            } else {
                break;
            }
        }
        n
    }

    fn to_table(&self, bytes: &[u8]) -> Table {
        let width: usize = self.variables.iter().map(|v| v.length).sum();
        let n = self.row_count(bytes);
        let mut rows = Vec::with_capacity(n);
        for r in 0..n {
            let row = &bytes[self.data.start + r * width..self.data.start + (r + 1) * width];
            rows.push(
                self.variables
                    .iter()
                    .map(|v| {
                        let cell = &row[v.position..v.position + v.length];
                        if v.numeric {
                            ibm_to_f64(cell).map_or(Value::Nil, number_to_value)
                        } else {
                            Value::Str(text(cell))
                        }
                    })
                    .collect(),
            );
        }
        let kinds: Vec<Option<Temporal>> = self
            .variables
            .iter()
            .map(|v| if v.numeric { temporal(&v.format) } else { None })
            .collect();
        apply_temporal(&mut rows, &kinds);

        let mut meta = TableMeta {
            dataset_label: Some(self.label.clone()).filter(|l| !l.is_empty()),
            columns: Default::default(),
        };
        for v in &self.variables {
            if !v.label.is_empty() {
                meta.columns.insert(
                    v.name.clone(),
                    ColumnMeta {
                        label: Some(v.label.clone()),
                        ..ColumnMeta::default()
                    },
                );
            }
        }
        let meta = (!meta.is_empty()).then(|| Arc::new(meta));
        let columns = self.variables.iter().map(|v| v.name.clone()).collect();
        Table::new(columns, rows).with_meta(meta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ibm_doubles() {
        // The worked example in IBM's documentation: -118.625.
        assert_eq!(
            ibm_to_f64(&[0xC2, 0x76, 0xA0, 0, 0, 0, 0, 0]),
            Some(-118.625)
        );
        assert_eq!(ibm_to_f64(&[0x41, 0x10, 0, 0, 0, 0, 0, 0]), Some(1.0));
        assert_eq!(ibm_to_f64(&[0; 8]), Some(0.0));
        // A 3-byte number keeps its high bytes.
        assert_eq!(ibm_to_f64(&[0x41, 0x10, 0]), Some(1.0));
        for missing in [b'.', b'_', b'A', b'Z'] {
            assert_eq!(ibm_to_f64(&[missing, 0, 0, 0, 0, 0, 0, 0]), None);
        }
    }

    #[test]
    fn date_formats_by_name() {
        assert_eq!(temporal("DATE"), Some(Temporal::SasDate));
        assert_eq!(temporal("date9."), Some(Temporal::SasDate));
        assert_eq!(temporal("E8601DA10."), Some(Temporal::SasDate));
        assert_eq!(temporal("YYMMDD10."), Some(Temporal::SasDate));
        assert_eq!(temporal("DATETIME20."), Some(Temporal::SasDateTime));
        assert_eq!(temporal("E8601DT"), Some(Temporal::SasDateTime));
        assert_eq!(temporal("DTDATE"), Some(Temporal::SasDateTime));
        assert_eq!(temporal("TIME"), None);
        assert_eq!(temporal("BEST12."), None);
        assert_eq!(temporal(""), None);
    }
}
