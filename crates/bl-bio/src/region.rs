//! Region queries: read only the part of a BAM, VCF, BED, GFF or FASTA file
//! that overlaps `chr17:7661779-7687538`, using the index beside the file
//! (`.bai`/`.csi`, `.tbi`, `.fai`) instead of scanning from the first byte.
//!
//! A region is written the way samtools and tabix write it: 1-based, both ends
//! included, whatever the file's own convention. `chr1` alone means the whole
//! sequence.

use std::fs::File;
use std::io::{BufRead, Cursor, Write};
use std::path::Path;

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{BioSequence, Table, Value};
use noodles_core::{Position, Region};
use noodles_csi::binning_index::index::reference_sequence::bin::Chunk;
use noodles_csi::BinningIndex;

use crate::io::{check_format_mismatch, resolve_data_path};

fn io_error(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message, None)
}

/// The file to read, after the usual data-directory lookup.
fn existing(path: &str, func: &str) -> Result<String> {
    let path = resolve_data_path(path);
    if !Path::new(&path).exists() {
        return Err(io_error(format!("{func}(): file not found: {path}")));
    }
    Ok(path)
}

/// Parse `name`, `name:start` or `name:start-end`. Thousands separators in the
/// coordinates (`chr1:1,000-2,000`) are accepted, as samtools accepts them.
fn parse_region(func: &str, text: &str) -> Result<Region> {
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

fn region_name(region: &Region) -> String {
    String::from_utf8_lossy(region.name()).into_owned()
}

/// Explain a sequence name the file does not have. The usual cause is the
/// same sequence under its other name: `chr1` for `1`, `chrM` for `MT`.
fn unknown_name(func: &str, name: &str, known: &[String]) -> BioLangError {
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

    let builder = noodles_bam::io::indexed_reader::Builder::default();
    let bai = format!("{path}.bai");
    let csi = format!("{path}.csi");
    // Picard writes sample.bai beside sample.bam.
    let picard = Path::new(&path).with_extension("bai");
    let read_error = |which: &str, e: std::io::Error| {
        io_error(format!("{func}(): cannot read index {which}: {e}"))
    };
    let builder = if Path::new(&bai).exists() {
        builder.set_index(noodles_bam::bai::fs::read(&bai).map_err(|e| read_error(&bai, e))?)
    } else if Path::new(&csi).exists() {
        builder.set_index(noodles_csi::fs::read(&csi).map_err(|e| read_error(&csi, e))?)
    } else if picard.exists() {
        builder.set_index(
            noodles_bam::bai::fs::read(&picard)
                .map_err(|e| read_error(&picard.to_string_lossy(), e))?,
        )
    } else {
        return Err(io_error(format!(
            "{func}(): reading a region needs an index beside the file ({bai}). \
             Make one with index_file(\"{path}\") or `samtools index`"
        )));
    };
    let mut reader = builder
        .build_from_path(&path)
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

// ── VCF, BED, GFF (tabix) ───────────────────────

/// The header lines of a tabix-indexed file followed by the lines overlapping
/// `region`, ready for the ordinary parser.
fn tabix_lines(path: &str, region: &str, func: &str, format: &str) -> Result<Vec<u8>> {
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
    let file =
        File::open(&path).map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let mut reader = noodles_csi::io::IndexedReader::new(file, index);

    let mut out = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .get_mut()
            .read_line(&mut line)
            .map_err(|e| io_error(format!("{func}(): read error: {e}")))?;
        if read == 0 || !line.starts_with('#') {
            break;
        }
        out.extend_from_slice(line.as_bytes());
    }

    let known: Vec<String> = reader
        .index()
        .header()
        .map(|h| {
            h.reference_sequence_names()
                .iter()
                .map(|n| n.to_string())
                .collect()
        })
        .unwrap_or_default();
    let name = region_name(&region);
    if !known.contains(&name) {
        // A sequence with no records is simply absent from a tabix index, so
        // an unknown name is an empty answer - unless the file has the same
        // sequence under its other name, which is a mistake worth stopping for.
        if other_name(&name, &known).is_some() {
            return Err(unknown_name(func, &name, &known));
        }
        return Ok(out);
    }
    // The index narrows the read to the blocks that can hold the region; the
    // overlap itself is decided here. The library's own filter looks only at
    // the columns a tabix header names, so for VCF it would miss a deletion or
    // a structural variant that starts before the region and runs into it.
    let kind = match format {
        "vcf" => Tabular::Vcf,
        "bed" => Tabular::Bed,
        _ => Tabular::Gff,
    };
    let id = known.iter().position(|k| *k == name).unwrap_or(0);
    let interval = region.interval();
    let first = interval.start().map(usize::from).unwrap_or(1);
    let last = interval.end().map(usize::from).unwrap_or(usize::MAX);
    let chunks = reader
        .index()
        .query(id, interval)
        .map_err(|e| io_error(format!("{func}(): region query failed: {e}")))?;
    let mut lines = noodles_csi::io::Query::new(reader.get_mut(), chunks);
    loop {
        line.clear();
        let read = lines
            .read_line(&mut line)
            .map_err(|e| io_error(format!("{func}(): read error: {e}")))?;
        if read == 0 {
            break;
        }
        let record = line.trim_end();
        if record.is_empty() || record.starts_with('#') {
            continue;
        }
        let Ok((chrom, start, end)) = span_of(kind, record, func, 0) else {
            continue;
        };
        if chrom == name && start <= last && end >= first {
            out.extend_from_slice(record.as_bytes());
            out.push(b'\n');
        }
    }
    Ok(out)
}

/// Variants overlapping `region`, as `read_vcf` returns them.
pub fn read_vcf_region(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "read_vcf", "vcf")?;
    crate::io::vcf_from_reader(Box::new(Cursor::new(lines)))
}

/// BED records overlapping `region`, as `read_bed` returns them.
pub fn read_bed_region(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "read_bed", "bed")?;
    crate::io::bed_from_reader(Box::new(Cursor::new(lines)))
}

/// GFF features overlapping `region`, as `read_gff` returns them.
pub fn read_gff_region(path: &str, region: &str) -> Result<Value> {
    let lines = tabix_lines(path, region, "read_gff", "gff")?;
    crate::io::gff_from_reader(Box::new(Cursor::new(lines)))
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
        File::create(output).map_err(|e| io_error(format!("{func}() create failed: {e}")))?;
    let mut writer = noodles_bgzf::io::Writer::new(file);
    std::io::copy(&mut source, &mut writer)
        .map_err(|e| io_error(format!("{func}() compress failed: {e}")))?;
    writer
        .flush()
        .map_err(|e| io_error(format!("{func}() compress failed: {e}")))?;
    writer
        .finish()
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

fn index_tabular(path: &str, kind: Tabular, func: &str) -> Result<String> {
    use noodles_csi::binning_index::index::header::Builder as HeaderBuilder;

    let not_bgzf = |e: std::io::Error| {
        io_error(format!(
            "{func}(): '{path}' could not be read as bgzip ({e}). An index needs bgzip, not plain gzip: \
             recompress the uncompressed file with bgzip(input, output)"
        ))
    };
    let mut reader = File::open(path)
        .map(noodles_bgzf::io::Reader::new)
        .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?;
    let mut indexer = noodles_tabix::index::Indexer::default();
    indexer.set_header(
        match kind {
            Tabular::Vcf => HeaderBuilder::vcf(),
            Tabular::Bed => HeaderBuilder::bed(),
            Tabular::Gff => HeaderBuilder::gff(),
        }
        .build(),
    );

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
            indexer
                .add_record(&name, start, end, Chunk::new(from, to))
                .map_err(|e| bad(e.to_string()))?;
        }
        from = to;
    }
    let dst = format!("{path}.tbi");
    noodles_tabix::fs::write(&dst, &indexer.build())
        .map_err(|e| io_error(format!("{func}(): cannot write {dst}: {e}")))?;
    Ok(dst)
}

/// Build the index that region queries need and write it beside the file:
/// `.bai` for BAM, `.fai` for FASTA, `.tbi` for bgzip-compressed VCF, BED and
/// GFF. Returns the index path.
/// Where `index_file(path)` will write. The file is looked up the way the
/// readers look it up, which can land outside the folder the script named, so
/// a caller that confines writes has to check this, not `path`.
pub fn index_destination(path: &str) -> Result<String> {
    let path = existing(path, "index_file")?;
    let lower = path.to_ascii_lowercase();
    let extension = if lower.ends_with(".bam") {
        "bai"
    } else if tabular_kind(&lower).is_some() {
        "tbi"
    } else {
        "fai"
    };
    Ok(format!("{path}.{extension}"))
}

pub fn index_file(path: &str) -> Result<Value> {
    let func = "index_file";
    let path = existing(path, func)?;
    let lower = path.to_ascii_lowercase();
    let written = if lower.ends_with(".bam") {
        let index = noodles_bam::fs::index(&path).map_err(|e| {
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
        let index = noodles_fasta::fs::index(&path)
            .map_err(|e| io_error(format!("{func}(): cannot index '{path}': {e}")))?;
        let dst = format!("{path}.fai");
        noodles_fasta::fai::fs::write(&dst, &index)
            .map_err(|e| io_error(format!("{func}(): cannot write {dst}: {e}")))?;
        dst
    } else if let Some(kind) = tabular_kind(&lower) {
        index_tabular(&path, kind, func)?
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
