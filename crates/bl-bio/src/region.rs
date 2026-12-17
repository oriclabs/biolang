//! Region queries: read only the part of a BAM, VCF, BED, GFF or FASTA file
//! that overlaps `chr17:7661779-7687538`, using the index beside the file
//! (`.bai`/`.csi`, `.tbi`, `.fai`) instead of scanning from the first byte.
//!
//! A region is written the way samtools and tabix write it: 1-based, both ends
//! included, whatever the file's own convention. `chr1` alone means the whole
//! sequence.

use bl_core::disk::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read};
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
    if !disk::exists(&path) {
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
    let region = cleaned.parse::<Region>().map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "{func}(): '{text}' is not a region ({e}). Write it as chr17:7661779-7687538 \
                 (1-based, both ends included) or chr17 for a whole sequence"
            ),
            None,
        )
    })?;
    // Nothing lies in such a region, but a read over both ends was found in it.
    let interval = region.interval();
    if let (Some(start), Some(end)) = (interval.start(), interval.end()) {
        if start > end {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{func}(): the region '{text}' starts after its end"),
                None,
            ));
        }
    }
    Ok(region)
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
    let Some(index) = find_bam_index(&path, func)? else {
        return read_bam_region_whole(&path, &region, func);
    };

    let builder = noodles_bam::io::indexed_reader::Builder::default().set_index(index);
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

/// A region of a BAM with no index: every read is looked at, so it costs as
/// much as reading the whole file, and the answer is the one an index gives.
fn read_bam_region_whole(path: &str, region: &Region, func: &str) -> Result<Value> {
    no_index_hint(func, path, "samtools index");
    let file =
        File::open(path).map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let mut reader = noodles_bam::io::Reader::new(block_file(file));
    let header = reader
        .read_header()
        .map_err(|e| io_error(format!("{func}(): cannot read header: {e}")))?;
    let ref_names: Vec<String> = header
        .reference_sequences()
        .iter()
        .map(|(name, _)| name.to_string())
        .collect();
    let name = region_name(region);
    let Some(wanted) = ref_names.iter().position(|n| *n == name) else {
        return Err(unknown_name(func, &name, &ref_names));
    };
    let interval = region.interval();
    let first = interval.start().map(usize::from).unwrap_or(1);
    let last = interval.end().map(usize::from).unwrap_or(usize::MAX);
    let mut rows = Vec::new();
    let mut record = noodles_sam::alignment::RecordBuf::default();
    loop {
        let read = reader
            .read_record_buf(&header, &mut record)
            .map_err(|e| io_error(format!("{func}(): read error: {e}")))?;
        if read == 0 {
            break;
        }
        let (Some(reference), Some(start)) = (
            record.reference_sequence_id(),
            record.alignment_start().map(usize::from),
        ) else {
            continue;
        };
        let end = record.alignment_end().map(usize::from).unwrap_or(start);
        if reference == wanted && start <= last && end >= first {
            rows.push(crate::io::bam_row(&record, &ref_names));
        }
    }
    Ok(Value::Table(Table::new(crate::io::bam_columns(), rows)))
}

/// Said once a run for each file read whole for want of an index.
fn no_index_hint(func: &str, path: &str, tool: &str) {
    bl_core::warnings::warn_once_keyed(
        &format!("no-index:{path}"),
        &format!(
            "{func}(): {path} has no index, so the whole file is read to find the region. \
             index_file(\"{path}\") (or `{tool}`) makes one, and later reads take only the region"
        ),
    );
}

/// The number of sequences a BAM's header names, to check an index against.
fn bam_reference_count(path: &str) -> Option<usize> {
    let file = File::open(path).ok()?;
    let mut reader = noodles_bam::io::Reader::new(block_file(file));
    reader
        .read_header()
        .ok()
        .map(|header| header.reference_sequences().len())
}

fn read_bai(path: impl AsRef<Path>) -> std::io::Result<noodles_bam::bai::Index> {
    noodles_bam::bai::io::Reader::new(BufReader::new(File::open(path)?)).read_index()
}

fn read_csi(path: &str) -> std::io::Result<noodles_csi::Index> {
    noodles_csi::io::Reader::new(File::open(path)?).read_index()
}

/// The index beside a BAM, whichever of the three names it goes by; `None`
/// when there is none. An index made for another file is refused: a BAM's
/// index has one entry for each sequence its header names.
fn find_bam_index(path: &str, func: &str) -> Result<Option<Box<dyn BinningIndex>>> {
    let bai = format!("{path}.bai");
    let csi = format!("{path}.csi");
    // Picard writes sample.bai beside sample.bam.
    let picard = Path::new(path).with_extension("bai");
    let read_error = |which: &str, e: std::io::Error| {
        io_error(format!("{func}(): cannot read index {which}: {e}"))
    };
    let (which, index, count): (String, Box<dyn BinningIndex>, usize) = if disk::exists(&bai) {
        let index = read_bai(&bai).map_err(|e| read_error(&bai, e))?;
        let count = index.reference_sequences().len();
        (bai, Box::new(index), count)
    } else if disk::exists(&csi) {
        let index = read_csi(&csi).map_err(|e| read_error(&csi, e))?;
        let count = index.reference_sequences().len();
        (csi, Box::new(index), count)
    } else if disk::exists(&picard) {
        let which = picard.to_string_lossy().to_string();
        let index = read_bai(&picard).map_err(|e| read_error(&which, e))?;
        let count = index.reference_sequences().len();
        (which, Box::new(index), count)
    } else {
        return Ok(None);
    };
    if let Some(names) = bam_reference_count(path) {
        if names != count {
            return Err(io_error(format!(
                "{func}(): {which} is not the index of {path}: it has {count} sequences and the \
                 file names {names}. Make a new one with index_file(\"{path}\")"
            )));
        }
    }
    Ok(Some(index))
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
    let index = find_bam_index(&path, func)?;
    if index.is_none() {
        no_index_hint(func, &path, "samtools index");
    }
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
    let chunks = match &index {
        Some(index) => index
            .query(reference, interval)
            .map_err(|e| io_error(format!("{func}(): region query failed: {e}")))?,
        // No index: one chunk from the first read to the end of the file.
        None => vec![Chunk::new(
            reader.get_ref().virtual_position(),
            noodles_bgzf::VirtualPosition::MAX,
        )],
    };
    let window = crate::io::BamWindow {
        chunks: chunks.into_iter(),
        until: None,
        reference,
        first: interval.start().map(usize::from).unwrap_or(1),
        last: interval.end().map(usize::from).unwrap_or(usize::MAX),
        sorted: index.is_some(),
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
fn tabix_lines(path: &str, region: &str, func: &str, format: &str) -> Result<Box<dyn Read + Send>> {
    let path = existing(path, func)?;
    check_format_mismatch(&path, format)?;
    let region = parse_region(func, region)?;
    let tbi = format!("{path}.tbi");
    let csi = format!("{path}.csi");
    let compressed = path.ends_with(".gz") || path.ends_with(".bgz");
    if !compressed || !(disk::exists(&tbi) || disk::exists(&csi)) {
        // No index: every line is looked at, and the answer is the one an
        // index gives.
        no_index_hint(func, &path, &format!("tabix -p {format}"));
        let interval = region.interval();
        return Ok(Box::new(WholeLines {
            inner: crate::io::open_text(&path, func)?,
            kind: tabular(format),
            name: region_name(&region),
            first: interval.start().map(usize::from).unwrap_or(1),
            last: interval.end().map(usize::from).unwrap_or(usize::MAX),
            ready: Vec::new(),
            at: 0,
            line: String::new(),
        }));
    }
    let read_error = |which: &str, e: std::io::Error| {
        io_error(format!("{func}(): cannot read index {which}: {e}"))
    };
    let index: Box<dyn BinningIndex> = if disk::exists(&tbi) {
        Box::new(
            File::open(&tbi)
                .and_then(|file| noodles_tabix::io::Reader::new(file).read_index())
                .map_err(|e| read_error(&tbi, e))?,
        )
    } else if disk::exists(&csi) {
        Box::new(read_csi(&csi).map_err(|e| read_error(&csi, e))?)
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
    // An index made for another file: a VCF that lists its sequences
    // (##contig) lists every one the index has.
    if format == "vcf" {
        let header = String::from_utf8_lossy(&ready);
        let contigs: Vec<&str> = header
            .lines()
            .filter_map(|l| l.strip_prefix("##contig=<ID="))
            .map(|rest| rest.split([',', '>']).next().unwrap_or(""))
            .collect();
        if let Some(stray) = (!contigs.is_empty())
            .then(|| known.iter().find(|k| !contigs.contains(&k.as_str())))
            .flatten()
        {
            let which = if disk::exists(&tbi) { &tbi } else { &csi };
            return Err(io_error(format!(
                "{func}(): {which} is not the index of {path}: it has the sequence {stray}, \
                 which the file does not. Make a new one with index_file(\"{path}\")"
            )));
        }
    }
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
    Ok(Box::new(RegionLines {
        reader,
        chunks: chunks.into_iter(),
        until: None,
        kind: tabular(format),
        name,
        first: interval.start().map(usize::from).unwrap_or(1),
        last: interval.end().map(usize::from).unwrap_or(usize::MAX),
        ready,
        at: 0,
        line,
    }))
}

/// The lines an index query selected, for the readers of whole files. Errors
/// count the lines from the region's start.
fn tabular(format: &str) -> Tabular {
    match format {
        "vcf" => Tabular::Vcf,
        "bed" => Tabular::Bed,
        _ => Tabular::Gff,
    }
}

/// The header lines of a file with no index and the lines overlapping a
/// region, found by reading every line. Nothing is assumed about the order.
struct WholeLines {
    inner: Box<dyn BufRead + Send>,
    kind: Tabular,
    name: String,
    first: usize,
    last: usize,
    ready: Vec<u8>,
    at: usize,
    line: String,
}

impl WholeLines {
    fn find_next(&mut self) -> std::io::Result<bool> {
        loop {
            self.line.clear();
            if self.inner.read_line(&mut self.line)? == 0 {
                return Ok(false);
            }
            let record = self.line.trim_end();
            if record.is_empty() {
                continue;
            }
            if record.starts_with('#') {
                self.ready.extend_from_slice(record.as_bytes());
                self.ready.push(b'\n');
                return Ok(true);
            }
            let Ok((chrom, start, end)) = span_of(self.kind, record, "", 0) else {
                continue;
            };
            if chrom == self.name && start <= self.last && end >= self.first {
                self.ready.extend_from_slice(record.as_bytes());
                self.ready.push(b'\n');
                return Ok(true);
            }
        }
    }
}

impl Read for WholeLines {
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

fn region_lines(lines: Box<dyn Read + Send>, func: &str, path: &str, region: &str) -> LineReader {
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

/// A FASTA whose sequences can be asked for one at a time. A compressed one
/// (`.gz`, `.bgz`) also has the `.gzi` that `samtools faidx` writes.
type IndexedFasta = noodles_fasta::io::IndexedReader<noodles_fasta::io::BufReader<File>>;

fn fasta_with_index(path: &str, index: noodles_fasta::fai::Index) -> std::io::Result<IndexedFasta> {
    let file = File::open(path)?;
    let reader = if path.ends_with(".gz") || path.ends_with(".bgz") {
        let gzi = File::open(format!("{path}.gzi"))?;
        let blocks = noodles_bgzf::gzi::io::Reader::new(BufReader::new(gzi)).read_index()?;
        noodles_fasta::io::BufReader::Bgzf(noodles_bgzf::io::IndexedReader::new(file, blocks))
    } else {
        noodles_fasta::io::BufReader::Uncompressed(BufReader::new(file))
    };
    Ok(noodles_fasta::io::IndexedReader::new(reader, index))
}

pub(crate) fn indexed_fasta(path: &str) -> std::io::Result<IndexedFasta> {
    fasta_with_index(path, read_fai(&format!("{path}.fai"))?)
}

fn read_fai(path: &str) -> std::io::Result<noodles_fasta::fai::Index> {
    noodles_fasta::fai::io::Reader::new(BufReader::new(File::open(path)?)).read_index()
}

/// The bases of `region` as a one-row table with the columns of `read_fasta`.
/// The row's id is the region as asked for.
pub fn read_fasta_region(path: &str, region: &str) -> Result<Value> {
    let func = "read_fasta";
    let path = existing(path, func)?;
    let region = parse_region(func, region)?;
    let fai = format!("{path}.fai");
    if !disk::exists(&fai) {
        return Err(io_error(format!(
            "{func}(): reading a region needs an index beside the file ({fai}). \
             Make one with index_file(\"{path}\") or `samtools faidx`"
        )));
    }
    let index =
        read_fai(&fai).map_err(|e| io_error(format!("{func}(): cannot read index {fai}: {e}")))?;
    let known: Vec<String> = index
        .as_ref()
        .iter()
        .map(|record| String::from_utf8_lossy(record.name().as_ref()).into_owned())
        .collect();
    let name = region_name(&region);
    if !known.contains(&name) {
        return Err(unknown_name(func, &name, &known));
    }
    let mut reader = fasta_with_index(&path, index)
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
    let same = match (std::fs::canonicalize(input), std::fs::canonicalize(output)) {
        (Ok(from), Ok(to)) => from == to,
        _ => input == output,
    };
    if same {
        return Err(io_error(format!(
            "{func}(): the output is the input file ('{input}'). Writing it would erase what is being read: \
             give the output another name"
        )));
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
    match csi {
        Some(csi) => {
            let names = seen.iter().map(|name| name.as_str().into()).collect();
            let index = csi
                .set_header(header().set_reference_sequence_names(names).build())
                .build(seen.len());
            write_index(format!("{path}.csi"), func, |file| {
                let mut writer = noodles_csi::io::Writer::new(file);
                writer.write_index(&index)?;
                writer.get_mut().try_finish()
            })
            .map(Some)
        }
        None => {
            let index = tabix.build();
            write_index(format!("{path}.tbi"), func, |file| {
                let mut writer = noodles_tabix::io::Writer::new(file);
                writer.write_index(&index)?;
                writer.try_finish()
            })
            .map(Some)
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

/// Write an index beside the file it is of. `put` writes it in its format.
fn write_index(
    dst: String,
    func: &str,
    put: impl FnOnce(&mut BufWriter<NewFile>) -> std::io::Result<()>,
) -> Result<String> {
    NewFile::create(&dst)
        .and_then(|file| {
            let mut file = BufWriter::new(file);
            put(&mut file)?;
            file.into_inner().map_err(|e| e.into_error())?.finish()
        })
        .map_err(|e| io_error(format!("{func}(): cannot write {dst}: {e}")))?;
    Ok(dst)
}

/// The index of a BAM. Whether the reads are in order is seen from the reads:
/// what the header says about it can be wrong.
fn index_bam<I>(
    path: &str,
    func: &str,
    mut indexer: noodles_csi::binning_index::Indexer<I>,
) -> Result<noodles_csi::binning_index::Index<I>>
where
    I: noodles_csi::binning_index::index::reference_sequence::Index + Default,
{
    use noodles_sam::alignment::Record as _;

    let failed = |e: std::io::Error| io_error(format!("{func}(): cannot index '{path}': {e}"));
    let mut reader = File::open(path)
        .map(|file| noodles_bam::io::Reader::new(block_file(file)))
        .map_err(failed)?;
    let header = reader.read_header().map_err(failed)?;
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
                    // Sorting would not help a file that is also damaged.
                    std::io::copy(reader.get_mut(), &mut std::io::sink()).map_err(failed)?;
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
    Ok(indexer.build(header.reference_sequences().len()))
}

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

/// Build the index that region queries need and write it beside the file:
/// `.bai` for BAM, `.fai` for FASTA, `.tbi` for bgzip-compressed VCF, BED and
/// GFF. Returns the index path.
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
        let depth = if long_bam { CSI_DEPTH_LONG } else { CSI_DEPTH };
        let index = index_bam(&path, func, CsiIndexer::new(CSI_MIN_SHIFT, depth))?;
        write_index(format!("{path}.csi"), func, |file| {
            let mut writer = noodles_csi::io::Writer::new(file);
            writer.write_index(&index)?;
            writer.get_mut().try_finish()
        })?
    } else if lower.ends_with(".bam") {
        let index = index_bam(&path, func, noodles_csi::binning_index::Indexer::default())?;
        write_index(format!("{path}.bai"), func, |file| {
            noodles_bam::bai::io::Writer::new(file).write_index(&index)
        })?
    } else if [".fa", ".fasta", ".fna", ".ffn", ".faa"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        if format == IndexFormat::Csi {
            return Err(io_error(format!(
                "{func}(): a FASTA index is always a .fai; format \"csi\" is for BAM, VCF, BED and GFF"
            )));
        }
        let index = File::open(&path)
            .and_then(|file| {
                let mut indexer = noodles_fasta::io::Indexer::new(BufReader::new(file));
                let mut records = Vec::new();
                while let Some(record) = indexer.index_record()? {
                    records.push(record);
                }
                Ok(noodles_fasta::fai::Index::from(records))
            })
            .map_err(|e| io_error(format!("{func}(): cannot index '{path}': {e}")))?;
        write_index(format!("{path}.fai"), func, |file| {
            noodles_fasta::fai::io::Writer::new(file).write_index(&index)
        })?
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
