//! Rows of the bio formats, built the same way by the native readers, the
//! browser readers and anything that turns a value back into a record.

use crate::error::BioLangError;
use crate::line_reader::{columns, whole, Line, Parsed};
use crate::value::{RecordMap, Value};

/// A count or a position: a whole number that is not negative. A Float without
/// a fraction counts as whole, since R and JSON both write 4 as 4.0.
pub fn whole_number(value: &Value, func: &str) -> Result<usize, BioLangError> {
    let n = match value {
        Value::Int(n) => *n,
        Value::Float(f) if f.fract() == 0.0 && f.abs() < 9e15 => *f as i64,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() requires Int, got {}{}",
                    other.type_of(),
                    other.int_hint()
                ),
                None,
            ))
        }
    };
    usize::try_from(n).map_err(|_| {
        let reason = if n < 0 {
            "must not be negative"
        } else {
            "is too large"
        };
        BioLangError::type_error(format!("{func}(): the number {reason}, got {n}"), None)
    })
}

/// The number in a value, for a method that needs every one. A missing value
/// is refused: taken for 0, it shifts every result worked out from it.
pub fn known_number(value: &Value, func: &str) -> Result<f64, BioLangError> {
    match value {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) if !f.is_nan() => Ok(*f),
        Value::Float(_) | Value::Nil => Err(BioLangError::type_error(
            format!("{func}(): the data has a missing value; remove those entries or fill them in first (drop_null, fill_null)"),
            None,
        )),
        other => Err(BioLangError::type_error(
            format!("{func}() needs a number, got {}", other.type_of()),
            None,
        )),
    }
}

/// [`known_number`] for a table that may have columns of names among its
/// numbers: these count as 0.
pub fn known_cell(value: &Value, func: &str) -> Result<f64, BioLangError> {
    match value {
        Value::Int(_) | Value::Float(_) | Value::Nil => known_number(value, func),
        _ => Ok(0.0),
    }
}

/// The fields of a SAM/BAM record as the readers give them: the eleven SAM
/// columns, then what the flag and CIGAR say. `aligned_read()` values answer
/// to the same names, so code reading `r.is_mapped` or `r.end_pos` works on
/// a row of `read_bam`, a record streamed by `bam()` and an AlignedRead.
pub const ALIGNED_READ_FIELDS: [&str; 29] = [
    "qname",
    "flag",
    "rname",
    "pos",
    "mapq",
    "cigar",
    "rnext",
    "pnext",
    "tlen",
    "seq",
    "qual",
    "is_paired",
    "is_proper_pair",
    "is_mapped",
    "is_unmapped",
    "is_reverse",
    "is_mate_unmapped",
    "is_mate_reverse",
    "is_read1",
    "is_read2",
    "is_secondary",
    "is_qc_fail",
    "is_duplicate",
    "is_supplementary",
    "is_primary",
    "aligned_length",
    "query_length",
    "end_pos",
    "interval",
];

/// One read's values in [`ALIGNED_READ_FIELDS`] order. `seq` and `qual` are
/// the text as the file has it, `*` when absent.
pub fn aligned_read_row(read: &bio_core::AlignedRead) -> Vec<Value> {
    let star = |s: &str| {
        if s.is_empty() {
            "*".to_string()
        } else {
            s.to_string()
        }
    };
    vec![
        Value::Str(read.qname.clone()),
        Value::Int(i64::from(read.flag)),
        Value::Str(read.rname.clone()),
        Value::Int(read.pos),
        Value::Int(i64::from(read.mapq)),
        Value::Str(read.cigar.clone()),
        Value::Str(read.rnext.clone()),
        Value::Int(read.pnext),
        Value::Int(read.tlen),
        Value::Str(star(&read.seq)),
        Value::Str(star(&read.qual)),
        Value::Bool(read.is_paired()),
        Value::Bool(read.is_proper_pair()),
        Value::Bool(read.is_mapped()),
        Value::Bool(read.is_unmapped()),
        Value::Bool(read.is_reverse()),
        Value::Bool(read.is_mate_unmapped()),
        Value::Bool(read.is_mate_reverse()),
        Value::Bool(read.is_read1()),
        Value::Bool(read.is_read2()),
        Value::Bool(read.is_secondary()),
        Value::Bool(read.is_qc_fail()),
        Value::Bool(read.is_duplicate()),
        Value::Bool(read.is_supplementary()),
        Value::Bool(read.is_primary()),
        Value::Int(read.aligned_length()),
        Value::Int(read.query_length()),
        Value::Int(read.end_pos()),
        Value::Interval(read.to_interval()),
    ]
}

/// One read as a record with [`ALIGNED_READ_FIELDS`].
pub fn aligned_read_record(read: &bio_core::AlignedRead) -> RecordMap {
    ALIGNED_READ_FIELDS
        .iter()
        .map(|name| name.to_string())
        .zip(aligned_read_row(read))
        .collect()
}

/// The twelve BED columns, under the names the readers give them and
/// `write_bed` reads back.
pub const BED_COLUMNS: [&str; 12] = [
    "chrom",
    "start",
    "end",
    "name",
    "score",
    "strand",
    "thick_start",
    "thick_end",
    "item_rgb",
    "block_count",
    "block_sizes",
    "block_starts",
];

/// The name of BED column `i` (0-based): one of [`BED_COLUMNS`], or `col13`,
/// `col14`, ... for the extra columns of a BED12+N file.
pub fn bed_column_name(i: usize) -> String {
    match BED_COLUMNS.get(i) {
        Some(name) => name.to_string(),
        None => format!("col{}", i + 1),
    }
}

fn int_or_text(text: &str) -> Value {
    text.parse::<i64>()
        .map(Value::Int)
        .unwrap_or_else(|_| Value::Str(text.to_string()))
}

/// A number, or nil for `.`, or the text if it is neither.
fn number_or_text(text: &str) -> Value {
    if text == "." {
        Value::Nil
    } else if let Ok(n) = text.parse::<i64>() {
        Value::Int(n)
    } else if let Ok(f) = text.parse::<f64>() {
        Value::Float(f)
    } else {
        Value::Str(text.to_string())
    }
}

fn is_bed_comment(line: &str) -> bool {
    line.trim().is_empty()
        || line.starts_with('#')
        || bio_core::bed_header::is_bed_header_line(line)
}

/// One BED line as values: chrom, start and end, then as many of the other
/// columns as the line has. The positions and the block count are Int, the
/// score a number (`.` is nil); `item_rgb`, `block_sizes` and `block_starts`
/// stay text as the file has them (`255,0,0`, `10,20,`). A line without tabs
/// is split at its spaces, as the format allows.
pub fn bed_values(line: &str) -> Parsed<Vec<Value>> {
    if is_bed_comment(line) {
        return Ok(Line::Skip);
    }
    let line = line.trim_end();
    let mut row = Vec::with_capacity(12);
    let mut add = |(i, field): (usize, &str)| -> Result<(), String> {
        row.push(match i {
            1 => Value::Int(whole(field, "start")?),
            2 => Value::Int(whole(field, "end")?),
            6 | 7 | 9 => int_or_text(field),
            4 => number_or_text(field),
            _ => Value::Str(field.to_string()),
        });
        Ok(())
    };
    if line.contains('\t') {
        line.split('\t').enumerate().try_for_each(&mut add)?;
    } else {
        line.split_whitespace().enumerate().try_for_each(&mut add)?;
    }
    if row.len() < 3 {
        return Err(format!(
            "it has {} column{}, and BED has at least 3. The file may be cut short",
            row.len(),
            if row.len() == 1 { "" } else { "s" }
        ));
    }
    Ok(Line::Record(row))
}

/// One bedGraph line: chrom, start, end and value.
pub fn bedgraph_values(line: &str) -> Parsed<Vec<Value>> {
    if is_bed_comment(line) {
        return Ok(Line::Skip);
    }
    let mut fields: Vec<&str> = line.split('\t').collect();
    // Some tools write spaces.
    if fields.len() < 4 {
        fields = line.split_whitespace().collect();
    }
    if fields.len() < 4 {
        return Err(format!(
            "it has {} column{}, and bedGraph has 4. The file may be cut short",
            fields.len(),
            if fields.len() == 1 { "" } else { "s" }
        ));
    }
    let value = match number_or_text(fields[3].trim()) {
        Value::Str(text) => return Err(format!("the value is '{text}', not a number")),
        value => value,
    };
    Ok(Line::Record(vec![
        Value::Str(fields[0].to_string()),
        Value::Int(whole(fields[1], "start")?),
        Value::Int(whole(fields[2], "end")?),
        value,
    ]))
}

/// The nine GFF3 and GTF columns, under the names the readers give them.
pub const GFF_COLUMNS: [&str; 9] = [
    "seqid",
    "source",
    "type",
    "start",
    "end",
    "score",
    "strand",
    "phase",
    "attributes",
];

/// A GTF line's attributes: `gene_id "BRCA1"; tag "basic"; tag "MANE";`. A
/// name given twice, as `tag` often is, has the list of its values.
pub fn gtf_attributes(text: &str) -> RecordMap {
    let mut attributes = RecordMap::new();
    let mut quoted = false;
    // A semicolon between quotes is part of the value.
    let items = text.split(|c| {
        quoted ^= c == '"';
        c == ';' && !quoted
    });
    for item in items.map(str::trim).filter(|item| !item.is_empty()) {
        let (name, value) = match item.split_once(char::is_whitespace) {
            Some((name, value)) => (name, Value::Str(value.trim().trim_matches('"').to_string())),
            None => (item, Value::Bool(true)),
        };
        match attributes.get_mut(name) {
            None => {
                attributes.insert(name.to_string(), value);
            }
            Some(Value::List(values)) => std::sync::Arc::make_mut(values).push(value),
            Some(first) => *first = Value::List(vec![first.clone(), value].into()),
        }
    }
    attributes
}

/// The record of one GTF line, its attributes a record too.
pub fn gtf_record(line: &str) -> Parsed<Value> {
    Ok(gff_values(line)?.map(|mut row| {
        if let Some(Value::Str(text)) = row.pop() {
            row.push(Value::Record(gtf_attributes(&text).into()));
        }
        named(GFF_COLUMNS.iter().map(|c| c.to_string()), row)
    }))
}

/// One GFF line's nine values; `attributes` is the text as the file has it,
/// and empty when the line leaves it out. The sequences that may follow the
/// features (`##FASTA`) end them.
pub fn gff_values(line: &str) -> Parsed<Vec<Value>> {
    let line = line.trim_end();
    if line == "##FASTA" || line.starts_with('>') {
        return Ok(Line::End);
    }
    if line.is_empty() || line.starts_with('#') {
        return Ok(Line::Skip);
    }
    let [seqid, source, kind, start, end, score, strand, phase, attributes] =
        columns::<9>(line, 8, "GFF")?;
    let text = |s: &str| Value::Str(s.to_string());
    Ok(Line::Record(vec![
        text(seqid),
        text(source),
        text(kind),
        Value::Int(whole(start, "start")?),
        Value::Int(whole(end, "end")?),
        number_or_text(score),
        text(strand),
        text(phase),
        text(attributes),
    ]))
}

/// One VCF line as a variant. INFO is kept as text, and parsed when asked for.
pub fn vcf_variant(line: &str) -> Parsed<Value> {
    let line = line.trim_end();
    if line.is_empty() || line.starts_with('#') {
        return Ok(Line::Skip);
    }
    let [chrom, pos, id, ref_allele, alt_allele, qual, filter, info, format, sample] =
        columns::<10>(line, 8, "VCF")?;
    let quality = match qual.trim() {
        "." | "" => None,
        text => Some(whole::<f64>(text, "QUAL")?),
    };
    let info = if info == "." {
        RecordMap::new()
    } else {
        RecordMap::from([("_raw".to_string(), Value::Str(info.to_string()))])
    };
    let genotype = if sample.is_empty() {
        String::new()
    } else {
        crate::value::sample_genotype(format, sample)
    };
    Ok(Line::Record(Value::Variant(std::sync::Arc::new(
        crate::value::VariantValue {
            chrom: chrom.to_string(),
            pos: whole(pos, "POS")?,
            id: id.to_string(),
            ref_allele: ref_allele.to_string(),
            alt_allele: alt_allele.to_string(),
            quality,
            filter: filter.to_string(),
            info,
            genotype,
        },
    ))))
}

/// One SAM line as a read.
pub fn sam_read(line: &str) -> Parsed<bio_core::AlignedRead> {
    if line.trim().is_empty() || line.starts_with('@') {
        return Ok(Line::Skip);
    }
    let [qname, flag, rname, pos, mapq, cigar, rnext, pnext, tlen, seq, qual] =
        columns::<11>(line, 11, "SAM")?;
    if seq != "*" && qual != "*" && seq.len() != qual.len() {
        return Err(format!(
            "the read '{qname}' has {} bases but {} quality scores",
            seq.len(),
            qual.len()
        ));
    }
    Ok(Line::Record(bio_core::AlignedRead {
        qname: qname.to_string(),
        flag: whole(flag, "FLAG")?,
        rname: rname.to_string(),
        pos: whole(pos, "POS")?,
        mapq: whole(mapq, "MAPQ")?,
        cigar: cigar.to_string(),
        rnext: rnext.to_string(),
        pnext: whole(pnext, "PNEXT")?,
        tlen: whole(tlen, "TLEN")?,
        seq: seq.to_string(),
        qual: qual.to_string(),
    }))
}

/// A row's values under their columns' names.
pub fn named(names: impl IntoIterator<Item = String>, row: Vec<Value>) -> Value {
    Value::Record(names.into_iter().zip(row).collect::<RecordMap>().into())
}

/// [`named`] for a whole line: what a stream gives for each record.
pub fn as_record(parsed: Parsed<Vec<Value>>, name: impl Fn(usize) -> String) -> Parsed<Value> {
    Ok(parsed?.map(|row| named((0..row.len()).map(name), row)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn why<T: std::fmt::Debug>(parsed: Parsed<T>) -> String {
        parsed.unwrap_err()
    }

    #[test]
    fn a_line_cut_short_is_an_error_in_every_format() {
        for why in [
            why(sam_read("r1\t0\tchr1\t5\t60\t4M\t*\t0\t0\tACGT")),
            why(vcf_variant("chr1\t5\t.\tA")),
            why(bed_values("chr1\t5")),
            why(bedgraph_values("chr1\t5\t9")),
            why(gff_values("chr1\t.\tgene\t1")),
        ] {
            assert!(why.contains("may be cut short"), "{why}");
        }
    }

    #[test]
    fn text_in_the_place_of_a_number_is_an_error() {
        assert!(why(sam_read("r\tx\tchr1\t5\t60\t*\t*\t0\t0\t*\t*")).contains("FLAG is 'x'"));
        assert!(why(vcf_variant("1\tx\t.\tA\tG\t.\t.\t.")).contains("POS is 'x'"));
        assert!(why(vcf_variant("1\t5\t.\tA\tG\thigh\t.\t.")).contains("QUAL is 'high'"));
        assert!(why(bed_values("chr1\ta\t9")).contains("start is 'a'"));
        assert!(why(bedgraph_values("chr1\t1\t9\tx")).contains("value is 'x'"));
        assert!(why(gff_values("1\t.\tgene\t1\tx\t.\t+\t.\tID=a")).contains("end is 'x'"));
    }

    #[test]
    fn a_read_and_its_qualities_have_one_length() {
        let why = why(sam_read("r1\t0\tc\t5\t60\t4M\t*\t0\t0\tACGT\tII"));
        assert!(why.contains("4 bases but 2 quality scores"), "{why}");
    }

    #[test]
    fn headers_comments_and_blank_lines_are_skipped() {
        assert_eq!(sam_read("@HD\tVN:1.6"), Ok(Line::Skip));
        assert_eq!(vcf_variant("#CHROM\tPOS"), Ok(Line::Skip));
        for line in ["", "  ", "#x", "track name=x", "browser position chr1"] {
            assert_eq!(bed_values(line), Ok(Line::Skip), "{line}");
            assert_eq!(bedgraph_values(line), Ok(Line::Skip), "{line}");
        }
        assert_eq!(gff_values("###"), Ok(Line::Skip));
        assert_eq!(gff_values("##FASTA"), Ok(Line::End));
        assert_eq!(gff_values(">chr1"), Ok(Line::End));
    }

    #[test]
    fn a_bed_line_may_have_spaces_for_tabs() {
        let Ok(Line::Record(row)) = bed_values("chr1 5  9 a") else {
            panic!("a record");
        };
        assert_eq!(row[1..3], [Value::Int(5), Value::Int(9)]);
        // With tabs, a name keeps its spaces.
        let Ok(Line::Record(row)) = bed_values("chr1\t5\t9\ta b") else {
            panic!("a record");
        };
        assert_eq!(row[3], Value::Str("a b".into()));
    }
}

/// Whether a column of whole numbers is named as one of identifiers, such as
/// entrez, gene_id or GeneID.
pub fn names_identifiers(column: &str) -> bool {
    let lower = column.to_lowercase();
    let short: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
    ["_id", ".id", "-id", " id"]
        .iter()
        .any(|end| lower.ends_with(end))
        || short.contains("entrez")
        || ["Id", "ID"].iter().any(|end| {
            column
                .strip_suffix(end)
                .is_some_and(|rest| rest.ends_with(|c: char| c.is_lowercase()))
        })
        || matches!(
            short.as_str(),
            "id" | "gene" | "genes" | "geneid" | "probe" | "probeid" | "hgnc" | "ncbi"
        )
}

/// Fails unless every row of a matrix is as long as the first.
pub fn same_width<T>(rows: &[Vec<T>], func: &str) -> crate::error::Result<()> {
    let width = rows.first().map_or(0, Vec::len);
    match rows.iter().position(|row| row.len() != width) {
        None => Ok(()),
        Some(i) => Err(BioLangError::type_error(
            format!(
                "{func}(): row {} has {} values and row 1 has {width}; every row of a matrix needs the same number",
                i + 1,
                rows[i].len()
            ),
            None,
        )),
    }
}
