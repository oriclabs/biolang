//! Region queries: read only the part of a BAM, VCF, BED, GFF or FASTA file
//! that overlaps `chr17:7661779-7687538`, using the index beside the file
//! (`.bai`/`.csi`, `.tbi`, `.fai`) instead of scanning from the first byte.
//!
//! A region is written the way samtools and tabix write it: 1-based, both ends
//! included, whatever the file's own convention. `chr1` alone means the whole
//! sequence.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::line_reader::LineReader;
use bl_core::new_file::NewFile;
use bl_core::value::{BioSequence, RecordMap, StreamValue, Table, Value};
use noodles_core::{Position, Region};
use noodles_csi::binning_index::index::reference_sequence::bin::Chunk;
use noodles_csi::BinningIndex;

use crate::bgzf_blocks::{block_file, BlockFile};
use crate::io::{check_format_mismatch, resolve_data_path};

fn io_error(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message, None)
}

/// The file to read, after the usual data-directory lookup.
pub(crate) fn existing(path: &str, func: &str) -> Result<String> {
    let path = resolve_data_path(path);
    if !Path::new(&path).exists() {
        return Err(io_error(format!("{func}(): file not found: {path}")));
    }
    Ok(path)
}

/// Parse `name`, `name:start` or `name:start-end`. Thousands separators in the
/// coordinates (`chr1:1,000-2,000`) are accepted, as samtools accepts them.
pub(crate) fn parse_region(func: &str, text: &str) -> Result<Region> {
    let text = text.trim();
    let cleaned = match text.rfind(':') {
        Some(colon) => format!("{}{}", &text[..=colon], text[colon + 1..].replace(',', "")),
        None => text.to_string(),
    };
    cleaned.parse::<Region>().map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "{func}(): '{text}' is not a region ({e}). Write it as chr17:7661779-7687538 \
                 (1-based, both ends included) or chr17 for a whole sequence"
            ),
            None,
        )
    })
}

/// A region as a sequence name and 1-based inclusive bounds, for the readers
/// that scan a file rather than query its index. An open end is `i64::MAX`.
pub(crate) struct Bounds {
    pub name: String,
    pub start: i64,
    pub end: i64,
}

impl Bounds {
    pub(crate) fn parse(func: &str, text: &str) -> Result<Bounds> {
        let region = parse_region(func, text)?;
        let interval = region.interval();
        Ok(Bounds {
            name: region_name(&region),
            start: interval.start().map_or(1, |p| usize::from(p) as i64),
            end: interval.end().map_or(i64::MAX, |p| usize::from(p) as i64),
        })
    }

    /// How many of the positions `start..=end` on `name` fall inside.
    pub(crate) fn overlap(&self, name: &str, start: i64, end: i64) -> i64 {
        if name != self.name {
            return 0;
        }
        (end.min(self.end) - start.max(self.start) + 1).max(0)
    }

    /// The region's length on a sequence `length` long.
    pub(crate) fn length_on(&self, length: i64) -> i64 {
        (self.end.min(length) - self.start + 1).max(0)
    }
}

/// The reference positions a SAM CIGAR string covers (M, D, N, = and X).
/// `*` (no CIGAR) covers none.
pub(crate) fn cigar_reference_length(cigar: &str) -> i64 {
    let mut total = 0i64;
    let mut number = 0i64;
    for c in cigar.chars() {
        if let Some(digit) = c.to_digit(10) {
            number = number * 10 + digit as i64;
        } else {
            if matches!(c, 'M' | 'D' | 'N' | '=' | 'X') {
                total += number;
            }
            number = 0;
        }
    }
    total
}

pub(crate) fn region_name(region: &Region) -> String {
    String::from_utf8_lossy(region.name()).into_owned()
}

/// Explain a sequence name the file does not have. The usual cause is the
/// same sequence under its other name: `chr1` for `1`, `chrM` for `MT`.
pub(crate) fn unknown_name(func: &str, name: &str, known: &[String]) -> BioLangError {
    let hint = match other_name(name, known) {
        Some(other) => format!(" This file calls it '{other}'."),
        None => {
            let shown: Vec<&str> = known.iter().take(6).map(|k| k.as_str()).collect();
            let more = if known.len() > shown.len() {
                ", ..."
            } else {
                ""
            };
            format!(" It has: {}{more}.", shown.join(", "))
        }
    };
    io_error(format!(
        "{func}(): no sequence named '{name}' in this file.{hint}"
    ))
}

/// The name in `known` that is `name` spelled the other way, if there is one.
fn other_name(name: &str, known: &[String]) -> Option<String> {
    bio_core::chrom_names::other_spellings(name)
        .into_iter()
        .find(|candidate| known.contains(candidate))
}

// ── BAM ─────────────────────────────────────────

/// Alignments overlapping `region`, as the table `read_bam` returns.
pub fn read_bam_region(path: &str, region: &str) -> Result<Value> {
    let func = "read_bam";
    let path = existing(path, func)?;
    check_format_mismatch(&path, "bam")?;
    let region = parse_region(func, region)?;

    let builder =
        noodles_bam::io::indexed_reader::Builder::default().set_index(bam_index(&path, func)?);
    let mut reader = File::open(&path)
        .and_then(|file| builder.build_from_reader(block_file(file)))
        .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let header = reader
        .read_header()
        .map_err(|e| io_error(format!("{func}(): cannot read header: {e}")))?;
    let ref_names: Vec<String> = header
        .reference_sequences()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    let name = region_name(&region);
    if !ref_names.contains(&name) {
        return Err(unknown_name(func, &name, &ref_names));
    }

    let mut rows = Vec::new();
    let query = reader
        .query(&header, &region)
        .map_err(|e| io_error(format!("{func}(): region query failed: {e}")))?;
    for result in query.records() {
        let record = result.map_err(|e| io_error(format!("{func}(): read error: {e}")))?;
        let record = noodles_sam::alignment::RecordBuf::try_from_alignment_record(&header, &record)
            .map_err(|e| io_error(format!("{func}(): read error: {e}")))?;
        rows.push(crate::io::bam_row(&record, &ref_names));
    }
    Ok(Value::Table(Table::new(crate::io::bam_columns(), rows)))
}

/// The index beside a BAM, whichever of the three names it goes by.
fn bam_index(path: &str, func: &str) -> Result<Box<dyn BinningIndex>> {
    let bai = format!("{path}.bai");
    let csi = format!("{path}.csi");
    // Picard writes sample.bai beside sample.bam.
    let picard = Path::new(path).with_extension("bai");
    let read_error = |which: &str, e: std::io::Error| {
        io_error(format!("{func}(): cannot read index {which}: {e}"))
    };
    if Path::new(&bai).exists() {
        Ok(Box::new(
            noodles_bam::bai::fs::read(&bai).map_err(|e| read_error(&bai, e))?,
        ))
    } else if Path::new(&csi).exists() {
        Ok(Box::new(
            noodles_csi::fs::read(&csi).map_err(|e| read_error(&csi, e))?,
        ))
    } else if picard.exists() {
        Ok(Box::new(
            noodles_bam::bai::fs::read(&picard)
                .map_err(|e| read_error(&picard.to_string_lossy(), e))?,
        ))
    } else {
        Err(io_error(format!(
            "{func}(): reading a region needs an index beside the file ({bai}). \
             Make one with index_file(\"{path}\") or `samtools index`"
        )))
    }
}

/// Alignments overlapping `region` as a stream: each read is decoded when it
/// is asked for, so a whole chromosome costs no more memory than one read.
/// The index, the header and the region are checked before the stream is
/// handed back, so a mistake is an error here and not an empty stream later.
pub fn bam_region_stream(path: &str, region: &str) -> Result<Value> {
    let func = "bam";
    let path = existing(path, func)?;
    check_format_mismatch(&path, "bam")?;
    let parsed = parse_region(func, region)?;
    let index = bam_index(&path, func)?;
    let file =
        File::open(&path).map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let mut reader = noodles_bam::io::Reader::new(block_file(file));
    let header = reader
        .read_header()
        .map_err(|e| io_error(format!("{func}(): cannot read header: {e}")))?;
    let ref_names: Vec<String> = header
        .reference_sequences()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    let name = region_name(&parsed);
    let Some(reference) = ref_names.iter().position(|n| *n == name) else {
        return Err(unknown_name(func, &name, &ref_names));
    };
    let interval = parsed.interval();
    let chunks = index
        .query(reference, interval)
        .map_err(|e| io_error(format!("{func}(): region query failed: {e}")))?;
    let window = crate::io::BamWindow {
        chunks: chunks.into_iter(),
        until: None,
        reference,
        first: interval.start().map(usize::from).unwrap_or(1),
        last: interval.end().map(usize::from).unwrap_or(usize::MAX),
    };
    Ok(crate::io::bam_window_stream(
        format!("bam:{path}:{region}"),
        reader,
        header,
        ref_names,
        window,
    ))
}

// ── VCF, BED, GFF (tabix) ───────────────────────

/// The header lines of an indexed file followed by the lines overlapping a
/// region, as something to read from: the ordinary parsers take it for a
/// file. Lines are found as they are read, so a parser that stops early
/// leaves the rest of the region on disk.
pub(crate) struct RegionLines {
    reader: noodles_bgzf::io::Reader<BlockFile>,
    chunks: std::vec::IntoIter<Chunk>,
    /// Where the chunk being read ends; `None` before the first and between two.
    until: Option<noodles_bgzf::VirtualPosition>,
    kind: Tabular,
    name: String,
    /// 1-based, both ends included.
    first: usize,
    last: usize,
    /// Bytes found and not yet handed over. Starts as the header.
    ready: Vec<u8>,
    at: usize,
    line: String,
}

impl RegionLines {
    /// Put the next overlapping line in `ready`. `false` when there is none.
    fn find_next(&mut self) -> std::io::Result<bool> {
        loop {
            let until = match self.until {
                Some(until) => until,
                None => {
                    let Some(chunk) = self.chunks.next() else {
                        return Ok(false);
                    };
                    self.reader.seek(chunk.start())?;
                    self.until = Some(chunk.end());
                    chunk.end()
                }
            };
            if self.reader.virtual_position() >= until {
                self.until = None;
                continue;
            }
            self.line.clear();
            if self.reader.read_line(&mut self.line)? == 0 {
                self.chunks = Vec::new().into_iter();
                return Ok(false);
            }
            let record = self.line.trim_end();
            if record.is_empty() || record.starts_with('#') {
                continue;
            }
            // The index narrows the read to the blocks that can hold the
            // region; the overlap itself is decided here. The library's own
            // filter looks only at the columns a tabix header names, so for
            // VCF it would miss a deletion or a structural variant that
            // starts before the region and runs into it.
            let Ok((chrom, start, end)) = span_of(self.kind, record, "", 0) else {
                continue;
            };
            if chrom != self.name {
                continue;
            }
            if start > self.last {
                // Sorted by start, or it could not have been indexed: every
                // later line on this sequence is past the region too.
                self.chunks = Vec::new().into_iter();
                self.until = None;
                return Ok(false);
            }
            if end >= self.first {
                self.ready.extend_from_slice(record.as_bytes());
                self.ready.push(b'\n');
                return Ok(true);
            }
        }
    }
}

impl Read for RegionLines {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.ready.len() {
            self.ready.clear();
            self.at = 0;
            if !self.find_next()? {
                return Ok(0);
            }
        }
        let n = buffer.len().min(self.ready.len() - self.at);
        buffer[..n].copy_from_slice(&self.ready[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Open an indexed VCF, BED or GFF on `region`. The file, its index and the
/// sequence name are checked here; the lines are read later, on demand.
fn tabix_lines(path: &str, region: &str, func: &str, format: &str) -> Result<RegionLines> {
    let path = existing(path, func)?;
    check_format_mismatch(&path, format)?;
    let region = parse_region(func, region)?;
    if !(path.ends_with(".gz") || path.ends_with(".bgz")) {
        return Err(io_error(format!(
            "{func}(): reading a region needs a bgzip-compressed, indexed file. \
             Compress with bgzip(\"{path}\", \"{path}.gz\"), then index_file(\"{path}.gz\")"
        )));
    }
    let tbi = format!("{path}.tbi");
    let csi = format!("{path}.csi");
    let read_error = |which: &str, e: std::io::Error| {
        io_error(format!("{func}(): cannot read index {which}: {e}"))
    };
    let index: Box<dyn BinningIndex> = if Path::new(&tbi).exists() {
        Box::new(noodles_tabix::fs::read(&tbi).map_err(|e| read_error(&tbi, e))?)
    } else if Path::new(&csi).exists() {
        Box::new(noodles_csi::fs::read(&csi).map_err(|e| read_error(&csi, e))?)
    } else {
        return Err(io_error(format!(
            "{func}(): reading a region needs an index beside the file ({tbi} or {csi}). \
             Make one with index_file(\"{path}\") or `tabix -p {format}`"
        )));
    };
    let mut reader = File::open(&path)
        .map(|file| noodles_bgzf::io::Reader::new(block_file(file)))
        .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;

    let mut ready = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| io_error(format!("{func}(): read error: {e}")))?;
        if read == 0 || !line.starts_with('#') {
            break;
        }
        ready.extend_from_slice(line.as_bytes());
    }

    let known: Vec<String> = index
        .header()
        .map(|h| {
            h.reference_sequence_names()
                .iter()
                .map(|n| n.to_string())
                .collect()
        })
        .unwrap_or_default();
    let name = region_name(&region);
    let interval = region.interval();
    let chunks = match known.iter().position(|k| *k == name) {
        Some(id) => index
            .query(id, interval)
            .map_err(|e| io_error(format!("{func}(): region query failed: {e}")))?,
        // A sequence with no records is simply absent from the index, so an
        // unknown name is an empty answer - unless the file has the same
        // sequence under its other name, which is a mistake worth stopping for.
        None if other_name(&name, &known).is_some() => {
            return Err(unknown_name(func, &name, &known))
        }
        None => Vec::new(),
    };
    Ok(RegionLines {
        reader,
        chunks: chunks.into_iter(),
        until: None,
        kind: match format {
            "vcf" => Tabular::Vcf,
            "bed" => Tabular::Bed,
            _ => Tabular::Gff,
        },
        name,
        first: interval.start().map(usize::from).unwrap_or(1),
        last: interval.end().map(usize::from).unwrap_or(usize::MAX),
        ready,
        at: 0,
        line,
    })
}

/// The lines an index query selected, for the readers of whole files. Errors
/// count the lines from the region's start.
fn region_lines(lines: RegionLines, func: &str, path: &str, region: &str) -> LineReader {
    LineReader::new(
        Box::new(BufReader::new(lines)),
        func,
        &format!("{path} {region}"),
    )
}

/// Variants overlapping `region` as a stream, read as they are asked for.
pub fn vcf_region_stream(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "vcf", "vcf")?;
    Ok(crate::io::vcf_stream_from(
        format!("vcf:{path}:{region}"),
        region_lines(lines, "vcf", path, region),
    ))
}

/// BED records overlapping `region` as a stream, read as they are asked for.
pub fn bed_region_stream(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "bed", "bed")?;
    Ok(crate::io::bed_stream_from(
        format!("bed:{path}:{region}"),
        region_lines(lines, "bed", path, region),
    ))
}

/// GFF features overlapping `region` as a stream, read as they are asked for.
pub fn gff_region_stream(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "gff", "gff")?;
    Ok(crate::io::gff_stream_from(
        format!("gff:{path}:{region}"),
        region_lines(lines, "gff", path, region),
    ))
}

/// Variants overlapping `region`, as `read_vcf` returns them.
pub fn read_vcf_region(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "read_vcf", "vcf")?;
    crate::io::vcf_list(region_lines(lines, "read_vcf", path, region))
}

/// BED records overlapping `region`, as `read_bed` returns them.
pub fn read_bed_region(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "read_bed", "bed")?;
    crate::io::bed_table(region_lines(lines, "read_bed", path, region))
}

/// GFF features overlapping `region`, as `read_gff` returns them.
pub fn read_gff_region(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "read_gff", "gff")?;
    crate::io::gff_table(region_lines(lines, "read_gff", path, region))
}

// ── FASTA ───────────────────────────────────────

/// The bases of `region` as a one-row table with the columns of `read_fasta`.
/// The row's id is the region as asked for.
pub fn read_fasta_region(path: &str, region: &str) -> Result<Value> {
    let func = "read_fasta";
    let path = existing(path, func)?;
    let region = parse_region(func, region)?;
    let fai = format!("{path}.fai");
    if !Path::new(&fai).exists() {
        return Err(io_error(format!(
            "{func}(): reading a region needs an index beside the file ({fai}). \
             Make one with index_file(\"{path}\") or `samtools faidx`"
        )));
    }
    let index = noodles_fasta::fai::fs::read(&fai)
        .map_err(|e| io_error(format!("{func}(): cannot read index {fai}: {e}")))?;
    let known: Vec<String> = index
        .as_ref()
        .iter()
        .map(|record| String::from_utf8_lossy(record.name().as_ref()).into_owned())
        .collect();
    let name = region_name(&region);
    if !known.contains(&name) {
        return Err(unknown_name(func, &name, &known));
    }
    let mut reader = noodles_fasta::io::indexed_reader::Builder::default()
        .set_index(index)
        .build_from_path(&path)
        .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let record = reader
        .query(&region)
        .map_err(|e| io_error(format!("{func}(): cannot read {region}: {e}")))?;
    let mut bases = record.sequence().as_ref().to_vec();
    bases.make_ascii_uppercase();
    let seq = String::from_utf8_lossy(&bases).into_owned();
    let length = seq.len() as i64;
    let columns = vec![
        "id".into(),
        "description".into(),
        "seq".into(),
        "length".into(),
    ];
    let row = vec![
        Value::Str(region.to_string()),
        Value::Str(String::new()),
        Value::DNA(BioSequence { data: seq }),
        Value::Int(length),
    ];
    Ok(Value::Table(Table::new(columns, vec![row])))
}

/// The bases of `region` as a stream of one record, shaped like the records
/// `fasta()` yields, so the same pipeline reads a region or a whole file.
pub fn fasta_region_stream(path: &str, region: &str) -> Result<Value> {
    let Value::Table(table) = read_fasta_region(path, region)? else {
        return Err(io_error("fasta(): region read returned no sequence".into()));
    };
    let mut record = RecordMap::new();
    for (column, value) in table
        .columns
        .iter()
        .zip(table.rows.first().into_iter().flatten())
    {
        record.insert(column.clone(), value.clone());
    }
    if let Some(Value::DNA(seq)) = record.get("seq") {
        let gc = bio_core::seq_ops::gc_content(&seq.data);
        record.insert("gc".to_string(), Value::Float(gc));
    }
    let item = Value::Record(record.into());
    Ok(Value::Stream(StreamValue::new(
        format!("fasta:{path}:{region}"),
        Box::new(std::iter::once(item)),
    )))
}

// ── Making indexes ──────────────────────────────

/// Write real BGZF, the blocked gzip that indexes point into. Plain gzip
/// cannot be indexed: there is nowhere inside it to seek to.
pub fn bgzip_file(input: &str, output: &str) -> Result<()> {
    let func = "bgzip";
    // Creating the output empties it. When it is the input under another
    // spelling, that erases the file before a byte of it has been read.
    if let (Ok(from), Ok(to)) = (std::fs::canonicalize(input), std::fs::canonicalize(output)) {
        if from == to {
            return Err(io_error(format!(
                "{func}(): the output is the input file ('{input}'). Writing it would erase what is being read: \
                 give the output another name"
            )));
        }
    }
    let mut source =
        File::open(input).map_err(|e| io_error(format!("{func}() read failed: {e}")))?;
    let file =
        NewFile::create(output).map_err(|e| io_error(format!("{func}() create failed: {e}")))?;
    let mut writer = noodles_bgzf::io::Writer::new(file);
    std::io::copy(&mut source, &mut writer)
        .map_err(|e| io_error(format!("{func}() compress failed: {e}")))?;
    writer
        .finish()
        .and_then(NewFile::finish)
        .map_err(|e| io_error(format!("{func}() finish failed: {e}")))?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Tabular {
    Vcf,
    Bed,
    Gff,
}

/// Which index a file takes, from its name.
fn tabular_kind(lower: &str) -> Option<Tabular> {
    let stem = lower
        .strip_suffix(".gz")
        .or_else(|| lower.strip_suffix(".bgz"))?;
    if stem.ends_with(".vcf") {
        Some(Tabular::Vcf)
    } else if stem.ends_with(".bed") {
        Some(Tabular::Bed)
    } else if stem.ends_with(".gff") || stem.ends_with(".gff3") || stem.ends_with(".gtf") {
        Some(Tabular::Gff)
    } else {
        None
    }
}

/// The sequence name and the 1-based closed span one line covers.
fn span_of(
    kind: Tabular,
    line: &str,
    func: &str,
    line_no: usize,
) -> Result<(String, usize, usize)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let bad = || {
        io_error(format!(
            "{func}(): line {line_no} is not a valid record: {}",
            line.chars().take(80).collect::<String>()
        ))
    };
    let number = |i: usize| -> Result<usize> {
        fields
            .get(i)
            .and_then(|f| f.trim().parse::<usize>().ok())
            .ok_or_else(bad)
    };
    let name = fields
        .first()
        .filter(|f| !f.is_empty())
        .ok_or_else(bad)?
        .to_string();
    let (start, end) = match kind {
        Tabular::Bed => (number(1)? + 1, number(2)?),
        Tabular::Gff => (number(3)?, number(4)?),
        Tabular::Vcf => {
            let pos = number(1)?;
            let reference = fields.get(3).map(|r| r.len()).unwrap_or(1).max(1);
            // A structural variant or a gVCF block says where it ends in INFO.
            let info_end = fields
                .get(7)
                .and_then(|info| info.split(';').find_map(|kv| kv.strip_prefix("END=")))
                .and_then(|v| v.parse::<usize>().ok());
            (pos, info_end.unwrap_or(pos + reference - 1))
        }
    };
    if start == 0 {
        return Err(bad());
    }
    Ok((name, start, end.max(start)))
}

/// The longest coordinate a `.tbi` or `.bai` can address: their bins stop at
/// 2^29, about 512 Mb. Wheat, barley and several amphibians have longer
/// chromosomes.
const BINNED_LIMIT: usize = 1 << 29;
const CSI_MIN_SHIFT: u8 = 14;
/// The depth tabix and BAI are fixed at.
const CSI_DEPTH: u8 = 5;
/// One level more reaches 2^32, past the 2^31 a BAM or VCF position can hold.
const CSI_DEPTH_LONG: u8 = 6;

/// Which index `index_file` writes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum IndexFormat {
    /// `.bai` or `.tbi`, unless a sequence is too long for one: then `.csi`.
    Auto,
    Csi,
}

#[derive(Clone, Copy)]
enum Plan {
    Tabix,
    Csi(u8),
}

impl Plan {
    /// The first coordinate the plan cannot address. 64 bits: at depth 6
    /// this is 2^32, which a 32-bit `usize` cannot shift to.
    fn limit(self) -> u64 {
        match self {
            Plan::Tabix => BINNED_LIMIT as u64,
            Plan::Csi(depth) => 1u64 << (CSI_MIN_SHIFT as u32 + 3 * depth as u32),
        }
    }
}

type CsiIndexer = noodles_csi::binning_index::Indexer<
    noodles_csi::binning_index::index::reference_sequence::index::BinnedIndex,
>;

fn index_tabular(path: &str, kind: Tabular, func: &str, format: IndexFormat) -> Result<String> {
    // The length of the longest sequence is not known until the file has been
    // read, so the usual index is tried first and the roomier one only if a
    // coordinate does not fit.
    let plans = match format {
        IndexFormat::Auto => [Plan::Tabix, Plan::Csi(CSI_DEPTH_LONG)],
        IndexFormat::Csi => [Plan::Csi(CSI_DEPTH), Plan::Csi(CSI_DEPTH_LONG)],
    };
    for plan in plans {
        if let Some(written) = index_tabular_as(path, kind, func, plan)? {
            return Ok(written);
        }
    }
    Err(io_error(format!(
        "{func}(): '{path}' has a coordinate past {}, which no index can address",
        plans[1].limit()
    )))
}

/// Index `path` to `plan`, or `None` if it has a coordinate the plan cannot
/// address.
fn index_tabular_as(path: &str, kind: Tabular, func: &str, plan: Plan) -> Result<Option<String>> {
    use noodles_csi::binning_index::index::header::Builder as HeaderBuilder;

    let not_bgzf = |e: std::io::Error| {
        io_error(format!(
            "{func}(): '{path}' could not be read as bgzip ({e}). An index needs bgzip, not plain gzip: \
             recompress the uncompressed file with bgzip(input, output)"
        ))
    };
    let mut reader = File::open(path)
        .map(|file| noodles_bgzf::io::Reader::new(block_file(file)))
        .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let header = || match kind {
        Tabular::Vcf => HeaderBuilder::vcf(),
        Tabular::Bed => HeaderBuilder::bed(),
        Tabular::Gff => HeaderBuilder::gff(),
    };
    let mut tabix = noodles_tabix::index::Indexer::default();
    tabix.set_header(header().build());
    let mut csi = match plan {
        Plan::Tabix => None,
        Plan::Csi(depth) => Some(CsiIndexer::new(CSI_MIN_SHIFT, depth)),
    };

    let mut seen: Vec<String> = Vec::new();
    let mut last_start = 0usize;
    let mut line = String::new();
    let mut line_no = 0usize;
    let mut from = reader.virtual_position();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).map_err(not_bgzf)?;
        if read == 0 {
            break;
        }
        line_no += 1;
        let to = reader.virtual_position();
        let text = line.trim_end();
        if kind == Tabular::Gff && text == "##FASTA" {
            break;
        }
        let skipped = text.is_empty()
            || text.starts_with('#')
            || (kind == Tabular::Bed && bio_core::bed_header::is_bed_header_line(text));
        if !skipped {
            let (name, start, end) = span_of(kind, text, func, line_no)?;
            if end as u64 > plan.limit() {
                return Ok(None);
            }
            let unsorted = match seen.last() {
                Some(current) if *current == name => start < last_start,
                _ => seen.contains(&name),
            };
            if unsorted {
                return Err(io_error(format!(
                    "{func}(): '{path}' is not sorted by sequence and position (line {line_no}). Sort it before indexing"
                )));
            }
            if seen.last() != Some(&name) {
                seen.push(name.clone());
            }
            last_start = start;
            let bad = |e: String| io_error(format!("{func}(): line {line_no}: {e}"));
            let start = Position::try_from(start).map_err(|e| bad(e.to_string()))?;
            let end = Position::try_from(end).map_err(|e| bad(e.to_string()))?;
            let chunk = Chunk::new(from, to);
            match csi.as_mut() {
                Some(csi) => csi
                    .add_record(Some((seen.len() - 1, start, end, true)), chunk)
                    .map_err(|e| bad(e.to_string()))?,
                None => tabix
                    .add_record(&name, start, end, chunk)
                    .map_err(|e| bad(e.to_string()))?,
            }
        }
        from = to;
    }
    let cannot_write =
        |dst: &str, e: std::io::Error| io_error(format!("{func}(): cannot write {dst}: {e}"));
    match csi {
        Some(csi) => {
            let names = seen.iter().map(|name| name.as_str().into()).collect();
            let index = csi
                .set_header(header().set_reference_sequence_names(names).build())
                .build(seen.len());
            let dst = format!("{path}.csi");
            noodles_csi::fs::write(&dst, &index).map_err(|e| cannot_write(&dst, e))?;
            Ok(Some(dst))
        }
        None => {
            let dst = format!("{path}.tbi");
            noodles_tabix::fs::write(&dst, &tabix.build()).map_err(|e| cannot_write(&dst, e))?;
            Ok(Some(dst))
        }
    }
}

/// Whether a BAM names a sequence too long for a `.bai`.
fn bam_has_long_sequence(path: &str, func: &str) -> Result<bool> {
    let mut reader = File::open(path)
        .map(|file| noodles_bam::io::Reader::new(block_file(file)))
        .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let header = reader
        .read_header()
        .map_err(|e| io_error(format!("{func}(): cannot read header of '{path}': {e}")))?;
    Ok(header
        .reference_sequences()
        .values()
        .any(|sequence| usize::from(sequence.length()) > BINNED_LIMIT))
}

/// Write `path.csi` for a coordinate-sorted BAM.
fn index_bam_csi(path: &str, func: &str, depth: u8) -> Result<String> {
    use noodles_sam::alignment::Record as _;

    let failed = |e: std::io::Error| io_error(format!("{func}(): cannot index '{path}': {e}"));
    let mut reader = File::open(path)
        .map(|file| noodles_bam::io::Reader::new(block_file(file)))
        .map_err(failed)?;
    let header = reader.read_header().map_err(failed)?;
    let mut indexer = CsiIndexer::new(CSI_MIN_SHIFT, depth);
    let mut record = noodles_bam::Record::default();
    let mut previous: Option<(usize, usize)> = None;
    let mut from = reader.get_ref().virtual_position();
    while reader.read_record(&mut record).map_err(failed)? != 0 {
        let to = reader.get_ref().virtual_position();
        let reference = record.reference_sequence_id().transpose().map_err(failed)?;
        let start = record.alignment_start().transpose().map_err(failed)?;
        let context = match (reference, start) {
            (Some(reference), Some(start)) => {
                let here = (reference, usize::from(start));
                if previous.is_some_and(|previous| here < previous) {
                    return Err(io_error(format!(
                        "{func}(): cannot index '{path}': it is not sorted by coordinate (sort it first)"
                    )));
                }
                previous = Some(here);
                let end = record
                    .alignment_end()
                    .transpose()
                    .map_err(failed)?
                    .unwrap_or(start);
                Some((reference, start, end, !record.flags().is_unmapped()))
            }
            _ => None,
        };
        indexer
            .add_record(context, Chunk::new(from, to))
            .map_err(failed)?;
        from = to;
    }
    let dst = format!("{path}.csi");
    noodles_csi::fs::write(&dst, &indexer.build(header.reference_sequences().len()))
        .map_err(|e| io_error(format!("{func}(): cannot write {dst}: {e}")))?;
    Ok(dst)
}

/// Build the index that region queries need and write it beside the file:
/// `.bai` for BAM, `.fai` for FASTA, `.tbi` for bgzip-compressed VCF, BED and
/// GFF. Returns the index path.
/// Where `index_file(path)` will write. The file is looked up the way the
/// readers look it up, which can land outside the folder the script named, so
/// a caller that confines writes has to check this, not `path`.
pub fn index_destinations(path: &str) -> Result<Vec<String>> {
    let path = existing(path, "index_file")?;
    let lower = path.to_ascii_lowercase();
    // Which of the two it will be depends on the file's contents and the
    // format asked for; both are beside the file.
    let extensions: &[&str] = if lower.ends_with(".bam") {
        &["bai", "csi"]
    } else if tabular_kind(&lower).is_some() {
        &["tbi", "csi"]
    } else {
        &["fai"]
    };
    Ok(extensions
        .iter()
        .map(|extension| format!("{path}.{extension}"))
        .collect())
}

pub fn index_file(path: &str) -> Result<Value> {
    index_file_as(path, IndexFormat::Auto)
}

/// `index_file(path, {format: "csi"})`.
pub fn index_file_as(path: &str, format: IndexFormat) -> Result<Value> {
    let func = "index_file";
    let path = existing(path, func)?;
    let lower = path.to_ascii_lowercase();
    let long_bam = lower.ends_with(".bam") && bam_has_long_sequence(&path, func)?;
    let written = if lower.ends_with(".bam") && (long_bam || format == IndexFormat::Csi) {
        index_bam_csi(
            &path,
            func,
            if long_bam { CSI_DEPTH_LONG } else { CSI_DEPTH },
        )?
    } else if lower.ends_with(".bam") {
        // The index is made by a function that opens the file itself.
        let sound =
            File::open(&path).and_then(|f| std::io::copy(&mut block_file(f), &mut std::io::sink()));
        let index = sound
            .and_then(|_| noodles_bam::fs::index(&path))
            .map_err(|e| {
                let why = if e.to_string().contains("sort order") {
                    "it is not sorted by coordinate (sort it first)".to_string()
                } else {
                    e.to_string()
                };
                io_error(format!("{func}(): cannot index '{path}': {why}"))
            })?;
        let dst = format!("{path}.bai");
        noodles_bam::bai::fs::write(&dst, &index)
            .map_err(|e| io_error(format!("{func}(): cannot write {dst}: {e}")))?;
        dst
    } else if [".fa", ".fasta", ".fna", ".ffn", ".faa"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        if format == IndexFormat::Csi {
            return Err(io_error(format!(
                "{func}(): a FASTA index is always a .fai; format \"csi\" is for BAM, VCF, BED and GFF"
            )));
        }
        let index = noodles_fasta::fs::index(&path)
            .map_err(|e| io_error(format!("{func}(): cannot index '{path}': {e}")))?;
        let dst = format!("{path}.fai");
        noodles_fasta::fai::fs::write(&dst, &index)
            .map_err(|e| io_error(format!("{func}(): cannot write {dst}: {e}")))?;
        dst
    } else if let Some(kind) = tabular_kind(&lower) {
        index_tabular(&path, kind, func, format)?
    } else if [".vcf", ".bed", ".gff", ".gff3", ".gtf"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        return Err(io_error(format!(
            "{func}(): '{path}' must be bgzip-compressed before it can be indexed: \
             bgzip(\"{path}\", \"{path}.gz\"), then index_file(\"{path}.gz\")"
        )));
    } else {
        return Err(io_error(format!(
            "{func}(): do not know how to index '{path}'. It indexes .bam, FASTA (.fa, .fasta, .fna) \
             and bgzip-compressed .vcf.gz, .bed.gz and .gff.gz"
        )));
    };
    Ok(Value::Str(written))
}
