//! BCF, the binary form of VCF (versions 2.1 and 2.2): each record written
//! out as the VCF line it stands for, as `bcftools view` prints it, so that
//! `read_bcf` gives what `read_vcf` gives for the same variants and a
//! program that shows VCF can show a BCF file the same way.
//!
//! The layout follows the VCF specification's section 6 (BCF): a BGZF
//! stream holding `BCF\2\1` or `BCF\2\2`, the header text, then records of a
//! shared part (site) and an individual part (samples), every value typed by
//! a descriptor byte. Strings in FILTER, INFO and FORMAT are numbers into a
//! dictionary of the header's IDs; CHROM is a number into its contigs.

use std::collections::HashMap;
use std::io::Read;

use bl_core::error::{BioLangError, ErrorKind, Result};

fn bad(message: impl Into<String>) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message.into(), None)
}

/// The header's dictionaries: strings (FILTER, INFO and FORMAT IDs, with
/// PASS first) and contigs, each by number; and what each INFO key holds.
struct Dictionaries {
    strings: Vec<String>,
    contigs: Vec<String>,
    info_types: HashMap<String, String>,
}

/// `key=value` pairs of a header line's `<...>`, quotes kept out.
fn fields(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let (mut key, mut value, mut in_value, mut quoted) =
        (String::new(), String::new(), false, false);
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '\\' {
                if let Some(n) = chars.next() {
                    value.push(n);
                }
            } else if c == '"' {
                quoted = false;
            } else {
                value.push(c);
            }
            continue;
        }
        match c {
            '=' if !in_value => in_value = true,
            '"' if in_value && value.is_empty() => quoted = true,
            ',' => {
                out.push((std::mem::take(&mut key), std::mem::take(&mut value)));
                in_value = false;
            }
            _ if in_value => value.push(c),
            _ => key.push(c),
        }
    }
    if !key.is_empty() {
        out.push((key, value));
    }
    out
}

fn dictionaries(header: &str) -> Dictionaries {
    // Entries that give IDX are placed there; the others follow in order.
    let mut strings: Vec<Option<String>> = vec![Some("PASS".to_string())];
    let mut contigs: Vec<Option<String>> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::from([("PASS".to_string(), 0)]);
    let mut info_types = HashMap::new();
    let place = |list: &mut Vec<Option<String>>, idx: Option<usize>, id: String| {
        let at = idx.unwrap_or(list.len());
        if list.len() <= at {
            list.resize(at + 1, None);
        }
        list[at] = Some(id);
        at
    };
    for line in header.lines() {
        let Some(rest) = line.strip_prefix("##") else {
            continue;
        };
        let Some((kind, body)) = rest.split_once("=<") else {
            continue;
        };
        let body = body.trim_end().trim_end_matches('>');
        let f = fields(body);
        let get = |k: &str| f.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        let Some(id) = get("ID") else { continue };
        let idx = get("IDX").and_then(|v| v.parse::<usize>().ok());
        match kind {
            "contig" => {
                place(&mut contigs, idx, id);
            }
            "FILTER" | "INFO" | "FORMAT" => {
                if kind == "INFO" {
                    info_types.insert(id.clone(), get("Type").unwrap_or_default());
                }
                if !seen.contains_key(&id) {
                    let at = place(&mut strings, idx, id.clone());
                    seen.insert(id, at);
                }
            }
            _ => {}
        }
    }
    let fill =
        |list: Vec<Option<String>>| list.into_iter().map(Option::unwrap_or_default).collect();
    Dictionaries {
        strings: fill(strings),
        contigs: fill(contigs),
        info_types,
    }
}

/// A typed value of a record, as BCF stores it.
#[derive(Debug, Clone)]
enum Typed {
    Missing,
    Ints(Vec<Option<i64>>),
    Floats(Vec<Option<f32>>),
    Text(String),
}

const INT8_MISSING: i64 = i8::MIN as i64;
const INT8_END: i64 = i8::MIN as i64 + 1;
const INT16_MISSING: i64 = i16::MIN as i64;
const INT16_END: i64 = i16::MIN as i64 + 1;
const INT32_MISSING: i64 = i32::MIN as i64;
const INT32_END: i64 = i32::MIN as i64 + 1;
const FLOAT_MISSING: u32 = 0x7F80_0001;
const FLOAT_END: u32 = 0x7F80_0002;

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| bad("read_bcf: a record ends early"))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    /// One value of the given type: `None` for missing, `Err(())`-like end
    /// of vector as `Some(None)` from the callers' point of view.
    fn int(&mut self, kind: u8) -> Result<(i64, bool, bool)> {
        // (value, missing, end of vector)
        Ok(match kind {
            1 => {
                let v = self.u8()? as i8 as i64;
                (v, v == INT8_MISSING, v == INT8_END)
            }
            2 => {
                let v = self.u16()? as i16 as i64;
                (v, v == INT16_MISSING, v == INT16_END)
            }
            3 => {
                let v = self.i32()? as i64;
                (v, v == INT32_MISSING, v == INT32_END)
            }
            _ => return Err(bad(format!("read_bcf: {kind} is not an integer type"))),
        })
    }

    /// A descriptor byte: the type, and how many values follow.
    fn descriptor(&mut self) -> Result<(u8, usize)> {
        let d = self.u8()?;
        let (kind, mut count) = (d & 0x0F, (d >> 4) as usize);
        if count == 15 {
            let n = self.typed()?;
            count = match n {
                Typed::Ints(v) if v.len() == 1 => v[0].unwrap_or(0).max(0) as usize,
                _ => return Err(bad("read_bcf: a length that is not one integer")),
            };
        }
        Ok((kind, count))
    }

    fn values(&mut self, kind: u8, count: usize) -> Result<Typed> {
        Ok(match kind {
            0 => Typed::Missing,
            1..=3 => {
                let mut out = Vec::with_capacity(count);
                let mut ended = false;
                for _ in 0..count {
                    let (v, missing, end) = self.int(kind)?;
                    if end {
                        ended = true;
                    }
                    if !ended {
                        out.push(if missing { None } else { Some(v) });
                    }
                }
                Typed::Ints(out)
            }
            5 => {
                let mut out = Vec::with_capacity(count);
                let mut ended = false;
                for _ in 0..count {
                    let bits = self.u32()?;
                    if bits == FLOAT_END {
                        ended = true;
                    }
                    if !ended {
                        out.push(if bits == FLOAT_MISSING {
                            None
                        } else {
                            Some(f32::from_bits(bits))
                        });
                    }
                }
                Typed::Floats(out)
            }
            7 => {
                let raw = self.take(count)?;
                let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                Typed::Text(String::from_utf8_lossy(&raw[..end]).into_owned())
            }
            other => return Err(bad(format!("read_bcf: unknown value type {other}"))),
        })
    }

    fn typed(&mut self) -> Result<Typed> {
        let (kind, count) = self.descriptor()?;
        self.values(kind, count)
    }
}

/// A float as htslib writes it: `%g`, six significant digits.
fn float_text(v: f32) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let v = v as f64;
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    // C's %g: the exponent of the value rounded to six significant digits
    // chooses between e-notation (below -4, or 6 and up) and fixed
    let sci = format!("{:.5e}", v);
    let (mant, e) = sci.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    if !(-4..6).contains(&e) {
        format!(
            "{}e{}{:02}",
            trim_zeros(mant),
            if e < 0 { '-' } else { '+' },
            e.abs()
        )
    } else {
        trim_zeros(&format!("{:.*}", (5 - e) as usize, v))
    }
}

fn trim_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

fn typed_text(v: &Typed) -> String {
    match v {
        Typed::Missing => ".".into(),
        Typed::Text(t) => {
            if t.is_empty() {
                ".".into()
            } else {
                t.clone()
            }
        }
        Typed::Ints(v) => {
            if v.is_empty() || v.iter().all(Option::is_none) && v.len() == 1 {
                ".".into()
            } else {
                v.iter()
                    .map(|x| x.map_or(".".to_string(), |n| n.to_string()))
                    .collect::<Vec<_>>()
                    .join(",")
            }
        }
        Typed::Floats(v) => {
            if v.is_empty() || v.iter().all(Option::is_none) && v.len() == 1 {
                ".".into()
            } else {
                v.iter()
                    .map(|x| x.map_or(".".to_string(), float_text))
                    .collect::<Vec<_>>()
                    .join(",")
            }
        }
    }
}

/// A genotype: each allele is (index + 1) << 1, with 1 added when it is
/// phased to the one before; 0 is a missing allele.
fn genotype_text(v: &[Option<i64>]) -> String {
    if v.is_empty() {
        return ".".into();
    }
    let mut out = String::new();
    for (i, a) in v.iter().enumerate() {
        let a = a.unwrap_or(0);
        if i > 0 {
            out.push(if a & 1 == 1 { '|' } else { '/' });
        }
        let allele = (a >> 1) - 1;
        if allele < 0 {
            out.push('.');
        } else {
            out.push_str(&allele.to_string());
        }
    }
    out
}

/// A BCF file read one record at a time: its header, then each record as
/// the VCF line it stands for. Memory holds one record, so a file of any
/// size can be gone through.
pub struct BcfReader<R: Read> {
    reader: R,
    header: String,
    dict: Dictionaries,
    samples: usize,
    record: Vec<u8>,
    /// Lines end after INFO (no FORMAT or samples), as `bcftools view -G`
    /// writes them.
    sites_only: bool,
}

fn read_fully<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match reader.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

fn io_bad(e: std::io::Error) -> BioLangError {
    bad(format!("read_bcf: the file does not decompress: {e}"))
}

/// The bytes of a BCF file, gzip (BGZF) or plain, whichever it is.
pub fn decoder<'a, R: std::io::BufRead + 'a>(mut reader: R) -> Result<Box<dyn Read + 'a>> {
    let gz = reader
        .fill_buf()
        .map_err(io_bad)?
        .starts_with(&[0x1f, 0x8b]);
    Ok(if gz {
        Box::new(flate2::bufread::MultiGzDecoder::new(reader))
    } else {
        Box::new(reader)
    })
}

impl<'a> BcfReader<Box<dyn Read + 'a>> {
    /// Reads BGZF-compressed (or, as some tools allow, plain) BCF bytes.
    pub fn from_bytes(raw: &'a [u8]) -> Result<Self> {
        BcfReader::new(decoder(raw)?)
    }
}

impl<R: Read> BcfReader<R> {
    /// The header of decompressed BCF bytes; the records follow.
    pub fn new(mut reader: R) -> Result<Self> {
        let mut magic = [0u8; 9];
        if read_fully(&mut reader, &mut magic).map_err(io_bad)? < 9
            || &magic[..3] != b"BCF"
            || magic[3] != 2
        {
            return Err(bad(
                "read_bcf: not a BCF file (it does not start with BCF and version 2)",
            ));
        }
        let l_text = u32::from_le_bytes(magic[5..9].try_into().unwrap()) as usize;
        let mut text = vec![0u8; l_text];
        if read_fully(&mut reader, &mut text).map_err(io_bad)? < l_text {
            return Err(bad("read_bcf: the header ends early"));
        }
        let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
        let header = String::from_utf8_lossy(text).into_owned();
        let dict = dictionaries(&header);
        let samples = header
            .lines()
            .find(|l| l.starts_with("#CHROM"))
            .map(|l| l.split('\t').count().saturating_sub(9))
            .unwrap_or(0);
        Ok(BcfReader {
            reader,
            header,
            dict,
            samples,
            record: Vec::new(),
            sites_only: false,
        })
    }

    /// From now on, lines without FORMAT and the samples (`bcftools view -G`),
    /// or with them again: a program that only counts records, or looks at
    /// the first eight columns, is spared writing every genotype.
    pub fn set_sites_only(&mut self, on: bool) {
        self.sites_only = on;
    }

    /// The header, as VCF writes it (the ## lines and the #CHROM line).
    pub fn header(&self) -> &str {
        self.header.trim_end_matches('\n')
    }

    /// The next record as its VCF line in `out`; false at the end.
    pub fn next_line(&mut self, out: &mut String) -> Result<bool> {
        let mut lengths = [0u8; 8];
        match read_fully(&mut self.reader, &mut lengths).map_err(io_bad)? {
            0 => return Ok(false),
            8 => {}
            _ => {
                return Err(bad(
                    "read_bcf: the last record ends early (the file may be cut short)",
                ))
            }
        }
        let l_shared = u32::from_le_bytes(lengths[..4].try_into().unwrap()) as usize;
        let l_indiv = u32::from_le_bytes(lengths[4..].try_into().unwrap()) as usize;
        self.record.resize(l_shared + l_indiv, 0);
        if read_fully(&mut self.reader, &mut self.record).map_err(io_bad)? < l_shared + l_indiv {
            return Err(bad(
                "read_bcf: the last record ends early (the file may be cut short)",
            ));
        }
        out.clear();
        let record = std::mem::take(&mut self.record);
        let result = self.record_line(&record[..l_shared], &record[l_shared..], out);
        self.record = record;
        result.map(|()| true)
    }

    /// Every record, each as its VCF line, to `each`.
    pub fn for_each_line(&mut self, mut each: impl FnMut(&str) -> Result<()>) -> Result<()> {
        let mut line = String::new();
        while self.next_line(&mut line)? {
            each(&line)?;
        }
        Ok(())
    }

    fn string(&self, n: Option<i64>) -> Result<&str> {
        let n = n.ok_or_else(|| bad("read_bcf: a missing dictionary number"))?;
        self.dict
            .strings
            .get(n as usize)
            .map(String::as_str)
            .ok_or_else(|| bad(format!("read_bcf: {n} is not in the header's dictionary")))
    }

    fn record_line(&self, shared: &[u8], indiv: &[u8], out: &mut String) -> Result<()> {
        use std::fmt::Write;
        let mut c = Cursor {
            bytes: shared,
            at: 0,
        };
        let chrom = c.i32()?;
        let pos = c.i32()?;
        let _rlen = c.i32()?;
        let qual = c.u32()?;
        let n_allele_info = c.u32()?;
        let n_fmt_sample = c.u32()?;
        let (n_info, n_allele) = (
            (n_allele_info & 0xFFFF) as usize,
            (n_allele_info >> 16) as usize,
        );
        let (n_sample, n_fmt) = (
            (n_fmt_sample & 0x00FF_FFFF) as usize,
            (n_fmt_sample >> 24) as usize,
        );
        let contig = self
            .dict
            .contigs
            .get(chrom as usize)
            .ok_or_else(|| bad(format!("read_bcf: contig {chrom} is not in the header")))?;
        let id = typed_text(&c.typed()?);
        let mut alleles = Vec::with_capacity(n_allele);
        for _ in 0..n_allele {
            alleles.push(typed_text(&c.typed()?));
        }
        let filters = match c.typed()? {
            Typed::Ints(v) => v
                .iter()
                .map(|n| self.string(*n).map(str::to_string))
                .collect::<Result<Vec<_>>>()?,
            _ => Vec::new(),
        };
        let _ = write!(
            out,
            "{contig}\t{}\t{id}\t{}\t{}\t",
            pos as i64 + 1,
            alleles.first().map_or(".", |s| s.as_str()),
            if alleles.len() > 1 {
                alleles[1..].join(",")
            } else {
                ".".into()
            }
        );
        out.push_str(&if qual == FLOAT_MISSING {
            ".".into()
        } else {
            float_text(f32::from_bits(qual))
        });
        out.push('\t');
        out.push_str(&if filters.is_empty() {
            ".".into()
        } else {
            filters.join(";")
        });
        out.push('\t');
        let mut info = Vec::with_capacity(n_info);
        for _ in 0..n_info {
            let key = match c.typed()? {
                Typed::Ints(v) if v.len() == 1 => self.string(v[0])?.to_string(),
                _ => return Err(bad("read_bcf: an INFO key that is not one number")),
            };
            let value = c.typed()?;
            let flag = self.dict.info_types.get(&key).is_some_and(|t| t == "Flag");
            if flag || matches!(value, Typed::Missing) {
                info.push(key);
            } else {
                info.push(format!("{key}={}", typed_text(&value)));
            }
        }
        out.push_str(&if info.is_empty() {
            ".".into()
        } else {
            info.join(";")
        });
        if self.sites_only || (self.samples == 0 && n_fmt == 0) {
            return Ok(());
        }
        // FORMAT: each key, then its values for every sample in turn
        let mut c = Cursor {
            bytes: indiv,
            at: 0,
        };
        let mut keys = Vec::with_capacity(n_fmt);
        let mut columns: Vec<Vec<String>> = Vec::with_capacity(n_fmt);
        for _ in 0..n_fmt {
            let key = match c.typed()? {
                Typed::Ints(v) if v.len() == 1 => self.string(v[0])?.to_string(),
                _ => return Err(bad("read_bcf: a FORMAT key that is not one number")),
            };
            let (kind, count) = c.descriptor()?;
            let mut per_sample = Vec::with_capacity(n_sample);
            for _ in 0..n_sample {
                let v = c.values(kind, count)?;
                per_sample.push(if key == "GT" {
                    match &v {
                        Typed::Ints(a) => genotype_text(a),
                        _ => ".".into(),
                    }
                } else {
                    typed_text(&v)
                });
            }
            keys.push(key);
            columns.push(per_sample);
        }
        out.push('\t');
        out.push_str(&if keys.is_empty() {
            ".".into()
        } else {
            keys.join(":")
        });
        for s in 0..n_sample {
            out.push('\t');
            // Every field, missing ones as ".", as htslib writes them
            let values: Vec<&str> = columns.iter().map(|col| col[s].as_str()).collect();
            out.push_str(&values.join(":"));
        }
        Ok(())
    }

    /// The header and up to `most` records (all when `most` is 0) as VCF
    /// text, how many records it holds, and whether that is all of them.
    /// A file cut short gives the records before the cut, and the reason.
    pub fn to_vcf(&mut self, most: usize) -> (String, usize, bool, Option<String>) {
        let mut out = String::new();
        out.push_str(self.header());
        out.push('\n');
        let (mut n, mut line) = (0usize, String::new());
        loop {
            if most > 0 && n == most {
                return match self.next_line(&mut line) {
                    Ok(false) => (out, n, true, None),
                    Ok(true) => (out, n, false, None),
                    Err(e) => (out, n, false, Some(e.message)),
                };
            }
            match self.next_line(&mut line) {
                Ok(true) => {
                    out.push_str(&line);
                    out.push('\n');
                    n += 1;
                }
                Ok(false) => return (out, n, true, None),
                Err(e) => return (out, n, false, Some(e.message)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_as_htslib_writes_them() {
        for (v, want) in [
            (29.4f32, "29.4"),
            (0.5, "0.5"),
            (1e-6, "1e-06"),
            (7e-5, "7e-05"),
            (123456.0, "123456"),
            (1234567.0, "1.23457e+06"),
            (999999.6, "1e+06"),
            (0.0001, "0.0001"),
            (2.0, "2"),
            (-0.25, "-0.25"),
        ] {
            assert_eq!(float_text(v), want, "{v}");
        }
    }

    #[test]
    fn genotypes() {
        assert_eq!(genotype_text(&[Some(2), Some(4)]), "0/1");
        assert_eq!(genotype_text(&[Some(2), Some(5)]), "0|1");
        assert_eq!(genotype_text(&[Some(0), Some(0)]), "./.");
        assert_eq!(genotype_text(&[Some(4)]), "1");
    }

    #[test]
    fn header_fields_with_quotes() {
        let f = fields(r#"ID=DP,Number=1,Type=Integer,Description="Depth, total \"raw\"""#);
        assert_eq!(f[3], ("Description".into(), "Depth, total \"raw\"".into()));
    }
}
