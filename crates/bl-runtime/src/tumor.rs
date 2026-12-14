//! Scores of a tumour as a whole: how many mutations it carries for its size
//! (`mutation_burden`), and how many of its short repeats changed length
//! (`msi_score`, over the repeats `microsatellites` finds).

use crate::arguments::{number_or, whole_or};
use bl_core::bio_core::rnaseq::nb::benjamini_hochberg;
use bl_core::bio_core::stats_ops::chi_square_sf;
use bl_core::error::{BioLangError, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

pub fn tumor_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("microsatellites", Arity::Range(1, 2)),
        ("msi_score", Arity::Range(3, 4)),
        ("mutation_burden", Arity::Range(2, 3)),
    ]
}

pub fn is_tumor_builtin(name: &str) -> bool {
    matches!(name, "microsatellites" | "msi_score" | "mutation_burden")
}

pub fn call_tumor_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "microsatellites" => microsatellites(&args),
        "msi_score" => msi_score(&args),
        "mutation_burden" => mutation_burden(&args),
        _ => Err(wrong(format!("unknown tumour builtin '{name}'"))),
    }
}

fn wrong(message: String) -> BioLangError {
    BioLangError::type_error(message, None)
}

/// The options record, which may hold only the names a function has.
fn options<'a>(
    value: Option<&'a Value>,
    func: &str,
    known: &[&str],
) -> Result<Option<&'a RecordMap>> {
    let map = match value {
        None | Some(Value::Nil) => return Ok(None),
        Some(Value::Record(map) | Value::Map(map)) => map,
        Some(other) => {
            return Err(wrong(format!(
                "{func}(): options must be a Record, got {}",
                other.type_of()
            )))
        }
    };
    match map.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => Err(wrong(format!(
            "{func}(): unknown option '{key}'; the options are {}",
            known.join(", ")
        ))),
        None => Ok(Some(map)),
    }
}

fn table(columns: &[&str], rows: Vec<Vec<Value>>) -> Value {
    Value::Table(Table::new(
        columns.iter().map(|name| name.to_string()).collect(),
        rows,
    ))
}

// ── Intervals ───────────────────────────────────────────────────────

/// A row's chrom, start counted from 0, and end. GFF rows, whose first column
/// is `seqid`, count the start from 1.
struct Regions<'a> {
    table: &'a Table,
    chrom: usize,
    start: usize,
    end: usize,
    first: i64,
}

impl<'a> Regions<'a> {
    fn of(value: &'a Value, func: &str, what: &str) -> Result<Self> {
        let Value::Table(table) = value else {
            return Err(wrong(format!(
                "{func}(): {what} must be a Table with chrom, start and end, got {}",
                value.type_of()
            )));
        };
        let found = || {
            let (chrom, first) = match table.col_index("chrom") {
                Some(column) => (column, 0),
                None => (table.col_index("seqid")?, 1),
            };
            let start = table.col_index("start")?;
            let end = table.col_index("end")?;
            Some((chrom, first, start, end))
        };
        let (chrom, first, start, end) = found().ok_or_else(|| {
            wrong(format!(
                "{func}(): {what} need the columns chrom, start and end"
            ))
        })?;
        Ok(Regions {
            table,
            chrom,
            start,
            end,
            first,
        })
    }

    fn row(&self, i: usize, func: &str) -> Result<(String, i64, i64)> {
        let row = &self.table.rows[i];
        let start = row[self.start].as_whole().map(|start| start - self.first);
        match (row[self.chrom].as_name(), start, row[self.end].as_whole()) {
            (Some(chrom), Some(start), Some(end)) if 0 <= start && start < end => {
                Ok((chrom.into_owned(), start, end))
            }
            _ => Err(wrong(format!(
                "{func}(): row {} is not a region: {}, start {}, end {}",
                i + 1,
                row[self.chrom],
                row[self.start],
                row[self.end]
            ))),
        }
    }
}

fn warn_of_names(func: &str, ours: &BTreeSet<&str>, theirs: &BTreeSet<&str>) {
    bl_bio::intervals::warn_once(
        bl_bio::intervals::name_mismatch(func, ours, theirs)
            .into_iter()
            .collect(),
    );
}

// ── microsatellites(reference, {min_homopolymer, min_repeats, max_unit}) ──

struct Repeats {
    homopolymer: usize,
    other: usize,
    max_unit: usize,
}

impl Repeats {
    /// Hands over the start, the end and the unit's length of every repeat,
    /// from left to right. They do not overlap.
    fn find(&self, sequence: &[u8], mut found: impl FnMut(usize, usize, usize)) {
        let known = |base: u8| matches!(base, b'A' | b'C' | b'G' | b'T');
        let mut from = 0;
        'position: while from < sequence.len() {
            if !known(sequence[from]) {
                from += 1;
                continue;
            }
            for unit in 1..=self.max_unit {
                let mut to = from + unit;
                if to > sequence.len() || !known(sequence[to - 1]) {
                    break;
                }
                while to < sequence.len() && sequence[to] == sequence[to - unit] {
                    to += 1;
                }
                let copies = (to - from) / unit;
                let least = if unit == 1 {
                    self.homopolymer
                } else {
                    self.other
                };
                // ATAT is AT twice, whatever the longer unit's count.
                let letters = &sequence[from..from + unit];
                let shorter = (1..unit)
                    .any(|part| unit % part == 0 && letters[part..] == letters[..unit - part]);
                if copies >= least && !shorter {
                    let end = from + copies * unit;
                    found(from, end, unit);
                    from = end;
                    continue 'position;
                }
            }
            from += 1;
        }
    }
}

fn microsatellites(args: &[Value]) -> Result<Value> {
    let func = "microsatellites";
    let given = options(
        args.get(1),
        func,
        &["min_homopolymer", "min_repeats", "max_unit"],
    )?;
    let whole = |name: &str, default, least, most| -> Result<usize> {
        let n = whole_or(given.and_then(|map| map.get(name)), default, func, name)?;
        if (least..=most).contains(&n) {
            return Ok(n);
        }
        Err(wrong(format!(
            "{func}(): {name} must be from {least} to {most}, got {n}"
        )))
    };
    let repeats = Repeats {
        homopolymer: whole("min_homopolymer", 10, 2, 1000)?,
        other: whole("min_repeats", 5, 2, 1000)?,
        max_unit: whole("max_unit", 5, 1, 50)?,
    };

    let mut rows = Vec::new();
    let mut record = |value: &Value| -> Result<()> {
        let (id, sequence) = match value {
            Value::Record(map) | Value::Map(map) => (map.get("id"), map.get("seq")),
            _ => (None, None),
        };
        let sequence = match sequence {
            Some(Value::DNA(sequence)) => Some(&sequence.data),
            Some(Value::Str(text)) => Some(text),
            _ => None,
        };
        let (Some(id), Some(sequence)) = (id.and_then(Value::as_name), sequence) else {
            return Err(wrong(format!(
                "{func}(): a record needs an id and a DNA sequence in seq"
            )));
        };
        let sequence = sequence.to_ascii_uppercase().into_bytes();
        let mut room = Ok(());
        repeats.find(&sequence, |start, end, unit| {
            if room.is_ok() {
                room = bl_core::memory::room(&mut rows, "the result");
            }
            if room.is_ok() {
                let letters = String::from_utf8_lossy(&sequence[start..start + unit]);
                rows.push(vec![
                    Value::Str(id.to_string()),
                    Value::Int(start as i64),
                    Value::Int(end as i64),
                    Value::Str(letters.into_owned()),
                    Value::Int(((end - start) / unit) as i64),
                ]);
            }
        });
        Ok(room?)
    };

    let opened;
    let source = match &args[0] {
        // One sequence at a time: a genome need not fit in memory.
        Value::Str(_) => {
            opened = crate::builtins::call_builtin("fasta", vec![args[0].clone()])?;
            &opened
        }
        other => other,
    };
    match source {
        Value::Table(table) => {
            for i in 0..table.num_rows() {
                record(&Value::Record(table.row_to_record(i).into()))?;
            }
        }
        Value::List(items) => items.iter().try_for_each(&mut record)?,
        Value::Stream(stream) => {
            while let Some(value) = stream.next_checked()? {
                record(&value)?;
            }
        }
        other => {
            return Err(wrong(format!(
                "{func}() needs the path of a FASTA file or its records, got {}",
                other.type_of()
            )))
        }
    }
    Ok(table(&["chrom", "start", "end", "unit", "copies"], rows))
}

// ── msi_score(tumor, normal, sites, {min_reads, min_mapq, flank, fdr}) ──

struct Site {
    start: usize,
    end: usize,
    row: usize,
}

/// How long one sample's reads say a repeat is.
#[derive(Default, Clone)]
struct Lengths {
    /// Length in bases, and the number of fragments that show it.
    counts: BTreeMap<i64, u64>,
    /// The fragments seen, so that two mates over one repeat count once.
    seen: HashSet<u64>,
}

struct Spanning<'a> {
    sites: &'a HashMap<String, Vec<Site>>,
    min_mapq: usize,
    flank: usize,
    lengths: Vec<Lengths>,
}

impl Spanning<'_> {
    fn read(&mut self, read: &bl_bio::io::PlacedRead<'_>) {
        // Unmapped, secondary, failed, duplicate, supplementary.
        const NOT_COUNTED: u16 = 0x4 | 0x100 | 0x200 | 0x400 | 0x800;
        let unsure = read.mapq != 255 && usize::from(read.mapq) < self.min_mapq;
        if read.flags & NOT_COUNTED != 0 || unsure {
            return;
        }
        let Some(sites) = self.sites.get(read.chrom) else {
            return;
        };
        let covered: usize = read
            .cigar
            .iter()
            .filter(|(kind, _)| matches!(kind, 'M' | 'D' | 'N' | '=' | 'X'))
            .map(|(_, n)| n)
            .sum();
        let (from, to) = (read.start + self.flank, read.start + covered);
        let first = sites.partition_point(|site| site.start < from);
        for site in &sites[first..] {
            if site.start + self.flank > to {
                break;
            }
            if site.end + self.flank > to {
                continue;
            }
            let Some(length) = length_of(read, site) else {
                continue;
            };
            let mut name = DefaultHasher::new();
            read.name.hash(&mut name);
            let lengths = &mut self.lengths[site.row];
            if read.name.is_empty() || lengths.seen.insert(name.finish()) {
                *lengths.counts.entry(length).or_default() += 1;
            }
        }
    }
}

/// The repeat's length in this read: that of the reference, with what the
/// alignment inserts in it or at its ends, without what it deletes. None when
/// the read is spliced over it.
fn length_of(read: &bl_bio::io::PlacedRead<'_>, site: &Site) -> Option<i64> {
    let mut length = (site.end - site.start) as i64;
    let mut at = read.start;
    for &(kind, n) in read.cigar {
        match kind {
            'I' if (site.start..=site.end).contains(&at) => length += n as i64,
            'D' | 'N' => {
                let inside = (at + n).min(site.end).saturating_sub(at.max(site.start));
                if inside > 0 && kind == 'N' {
                    return None;
                }
                length -= inside as i64;
                at += n;
            }
            'M' | '=' | 'X' => at += n,
            _ => {}
        }
    }
    Some(length)
}

/// The chi-square test that two samples' lengths come from one distribution.
fn differ(tumor: &BTreeMap<i64, u64>, normal: &BTreeMap<i64, u64>) -> f64 {
    let total = |sample: &BTreeMap<i64, u64>| sample.values().sum::<u64>() as f64;
    let (a, b) = (total(tumor), total(normal));
    let lengths: BTreeSet<&i64> = tumor.keys().chain(normal.keys()).collect();
    let count = |sample: &BTreeMap<i64, u64>, length| sample.get(length).map_or(0.0, |&n| n as f64);
    let chi2: f64 = lengths
        .iter()
        .map(|length| {
            let (x, y) = (count(tumor, length), count(normal, length));
            let share = (x + y) / (a + b);
            (x - a * share).powi(2) / (a * share) + (y - b * share).powi(2) / (b * share)
        })
        .sum();
    match lengths.len() {
        0 | 1 => 1.0,
        n => chi_square_sf(chi2, n - 1),
    }
}

fn mean(counts: &BTreeMap<i64, u64>) -> f64 {
    let n: u64 = counts.values().sum();
    let sum: f64 = counts
        .iter()
        .map(|(&length, &n)| length as f64 * n as f64)
        .sum();
    sum / n as f64
}

fn msi_score(args: &[Value]) -> Result<Value> {
    let func = "msi_score";
    let given = options(
        args.get(3),
        func,
        &["min_reads", "min_mapq", "flank", "fdr"],
    )?;
    let option = |name: &str| given.and_then(|map| map.get(name));
    let min_reads = whole_or(option("min_reads"), 20, func, "min_reads")?.max(1);
    let min_mapq = whole_or(option("min_mapq"), 20, func, "min_mapq")?;
    let flank = whole_or(option("flank"), 5, func, "flank")?;
    let fdr = number_or(option("fdr"), 0.05, func, "fdr")?;
    if !(fdr > 0.0 && fdr < 1.0) {
        return Err(wrong(format!(
            "{func}(): fdr must be between 0 and 1, got {fdr}"
        )));
    }

    let regions = Regions::of(&args[2], func, "sites")?;
    let n = regions.table.num_rows();
    let mut sites: HashMap<String, Vec<Site>> = HashMap::new();
    for row in 0..n {
        let (chrom, start, end) = regions.row(row, func)?;
        sites.entry(chrom).or_default().push(Site {
            start: start as usize,
            end: end as usize,
            row,
        });
    }
    for sites in sites.values_mut() {
        sites.sort_by_key(|site| site.start);
    }

    let lengths = |value: &Value, which: &str| -> Result<Vec<Lengths>> {
        let Value::Str(path) = value else {
            return Err(wrong(format!(
                "{func}(): {which} must be the path of a BAM file, got {}",
                value.type_of()
            )));
        };
        let mut spanning = Spanning {
            sites: &sites,
            min_mapq,
            flank,
            lengths: vec![Lengths::default(); n],
        };
        let chroms = bl_bio::io::each_placed_read(path, func, |read| spanning.read(read))?;
        warn_of_names(
            func,
            &sites.keys().map(String::as_str).collect(),
            &chroms.iter().map(String::as_str).collect(),
        );
        Ok(spanning.lengths)
    };
    let tumor = lengths(&args[0], "tumor")?;
    let normal = lengths(&args[1], "normal")?;

    let reads = |sample: &Lengths| sample.counts.values().sum::<u64>();
    let enough = |sample: &Lengths| reads(sample) >= min_reads as u64;
    let tested: Vec<usize> = (0..n)
        .filter(|&i| enough(&tumor[i]) && enough(&normal[i]))
        .collect();
    let p: Vec<f64> = tested
        .iter()
        .map(|&i| differ(&tumor[i].counts, &normal[i].counts))
        .collect();
    let adjusted = benjamini_hochberg(&p);
    let unstable = adjusted.iter().filter(|&&q| q < fdr).count();

    let unit = regions.table.col_index("unit");
    let mut rows = Vec::with_capacity(tested.len());
    for (k, &i) in tested.iter().enumerate() {
        let (chrom, start, end) = regions.row(i, func)?;
        rows.push(vec![
            Value::Str(chrom),
            Value::Int(start),
            Value::Int(end),
            unit.map_or(Value::Nil, |unit| regions.table.rows[i][unit].clone()),
            Value::Int(reads(&tumor[i]) as i64),
            Value::Int(reads(&normal[i]) as i64),
            Value::Float(mean(&tumor[i].counts)),
            Value::Float(mean(&normal[i].counts)),
            Value::Float(p[k]),
            Value::Float(adjusted[k]),
            Value::Bool(adjusted[k] < fdr),
        ]);
    }
    if tested.is_empty() {
        bl_core::warnings::warn_once(&format!(
            "{func}(): none of the {n} sites has {min_reads} reads over it in both samples, so there is no score"
        ));
    }
    let score = match tested.len() {
        0 => Value::Nil,
        n => Value::Float(100.0 * unstable as f64 / n as f64),
    };
    let columns = [
        "chrom",
        "start",
        "end",
        "unit",
        "tumor_reads",
        "normal_reads",
        "tumor_length",
        "normal_length",
        "p_value",
        "padj",
        "unstable",
    ];
    let mut result = RecordMap::new();
    result.insert("score".to_string(), score);
    result.insert("unstable".to_string(), Value::Int(unstable as i64));
    result.insert("tested".to_string(), Value::Int(tested.len() as i64));
    result.insert(
        "too_few_reads".to_string(),
        Value::Int((n - tested.len()) as i64),
    );
    result.insert("sites".to_string(), table(&columns, rows));
    Ok(Value::Record(result.into()))
}

// ── mutation_burden(variants, target, {count, min_vaf, min_depth, min_alt}) ──

/// The size of the sequenced target, and where it is when that is known.
struct Target {
    megabases: f64,
    regions: Option<BTreeMap<String, Vec<(i64, i64)>>>,
}

impl Target {
    fn of(value: &Value, func: &str) -> Result<Self> {
        if let Some(megabases) = value.as_float() {
            // More than any genome: the size was given in bases.
            if !(megabases > 0.0 && megabases <= 200_000.0) {
                return Err(wrong(format!(
                    "{func}(): the target's size is in megabases, such as 32.1 for an exome, got {megabases}"
                )));
            }
            return Ok(Target {
                megabases,
                regions: None,
            });
        }
        let rows = Regions::of(value, func, "target regions")?;
        let mut regions: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
        for row in 0..rows.table.num_rows() {
            let (chrom, start, end) = rows.row(row, func)?;
            regions.entry(chrom).or_default().push((start, end));
        }
        let mut bases = 0;
        for regions in regions.values_mut() {
            regions.sort_unstable();
            let mut merged: Vec<(i64, i64)> = Vec::new();
            for &(start, end) in regions.iter() {
                match merged.last_mut() {
                    Some(last) if start <= last.1 => last.1 = last.1.max(end),
                    _ => merged.push((start, end)),
                }
            }
            bases += merged.iter().map(|(start, end)| end - start).sum::<i64>();
            *regions = merged;
        }
        if bases == 0 {
            return Err(wrong(format!("{func}(): the target has no regions")));
        }
        Ok(Target {
            megabases: bases as f64 / 1e6,
            regions: Some(regions),
        })
    }

    /// Whether a position, counted from 1, is in the target.
    fn has(&self, chrom: &str, position: i64) -> bool {
        let Some(regions) = &self.regions else {
            return true;
        };
        let Some(regions) = regions.get(chrom) else {
            return false;
        };
        let after = regions.partition_point(|&(start, _)| start < position);
        after > 0 && position <= regions[after - 1].1
    }
}

/// What a mutation does to the protein.
#[derive(PartialEq, Clone, Copy)]
enum Effect {
    Changes,
    Silent,
    NotCoding,
}

/// The effect from the words an annotator gives: those of a MAF file, and the
/// Sequence Ontology terms of VEP, SnpEff and bcftools csq. The strongest of
/// several counts.
fn effect(words: &str) -> Option<Effect> {
    const CHANGES: &[&str] = &[
        "missense_mutation",
        "nonsense_mutation",
        "nonstop_mutation",
        "splice_site",
        "translation_start_site",
        "frame_shift_del",
        "frame_shift_ins",
        "in_frame_del",
        "in_frame_ins",
        "missense_variant",
        "missense",
        "stop_gained",
        "stop_lost",
        "start_lost",
        "initiator_codon_variant",
        "frameshift_variant",
        "frameshift",
        "inframe_insertion",
        "inframe_deletion",
        "conservative_inframe_insertion",
        "conservative_inframe_deletion",
        "disruptive_inframe_insertion",
        "disruptive_inframe_deletion",
        "protein_altering_variant",
        "splice_acceptor_variant",
        "splice_donor_variant",
        "splice_acceptor",
        "splice_donor",
    ];
    const SILENT: &[&str] = &[
        "silent",
        "synonymous_variant",
        "synonymous",
        "stop_retained_variant",
        "stop_retained",
        "start_retained_variant",
        "start_retained",
    ];
    let one = |word: &str| match word.trim().to_ascii_lowercase().as_str() {
        "" | "." => None,
        word if CHANGES.contains(&word) => Some(Effect::Changes),
        word if SILENT.contains(&word) => Some(Effect::Silent),
        _ => Some(Effect::NotCoding),
    };
    let effects: Vec<Effect> = words.split(['&', ',', ';']).filter_map(one).collect();
    [Effect::Changes, Effect::Silent, Effect::NotCoding]
        .into_iter()
        .find(|kind| effects.contains(kind))
}

/// Where the variants of a sample went: `variants` is the sum of the others.
#[derive(Default)]
struct Counted {
    variants: i64,
    mutations: i64,
    outside_target: i64,
    below_limits: i64,
    other_effect: i64,
    effect_unknown: i64,
    repeated: i64,
}

fn mutation_burden(args: &[Value]) -> Result<Value> {
    let func = "mutation_burden";
    let given = options(
        args.get(2),
        func,
        &["count", "min_vaf", "min_depth", "min_alt"],
    )?;
    let option = |name: &str| {
        let value = given.and_then(|map| map.get(name));
        value.filter(|value| !matches!(value, Value::Nil))
    };
    let count = match option("count") {
        None => "nonsynonymous",
        Some(Value::Str(word)) if ["nonsynonymous", "coding", "all"].contains(&word.as_str()) => {
            word
        }
        Some(other) => {
            return Err(wrong(format!(
                "{func}(): count must be \"nonsynonymous\", \"coding\" or \"all\", got {other}"
            )))
        }
    };
    let target = Target::of(&args[1], func)?;

    let built;
    let variants = match &args[0] {
        Value::Table(table) => table,
        Value::List(items) => {
            built = Table::from_variants(items).ok_or_else(|| {
                wrong(format!(
                    "{func}(): the list holds values that are not Variants"
                ))
            })?;
            &built
        }
        other => {
            return Err(wrong(format!(
                "{func}() needs the table of read_maf() or read_vcf(), got {}",
                other.type_of()
            )))
        }
    };
    let column = |names: &[&str]| names.iter().find_map(|name| variants.col_index(name));
    let needed = |names: &[&str]| {
        column(names).ok_or_else(|| {
            wrong(format!(
                "{func}(): the variants have none of the columns {}",
                names.join(", ")
            ))
        })
    };
    let chrom = needed(&["chrom", "CHROM", "Chromosome"])?;
    let position = needed(&["pos", "POS", "Start_Position"])?;
    let reference = needed(&["ref", "REF", "Reference_Allele"])?;
    let alternative = needed(&["alt", "ALT", "Tumor_Seq_Allele2"])?;
    let sample = column(&["Tumor_Sample_Barcode", "sample"]);
    let effects = column(&[
        "Variant_Classification",
        "consequence",
        "Consequence",
        "effect",
    ]);
    if effects.is_none() && count != "all" {
        return Err(wrong(format!(
            "{func}(): the variants do not say what they do to the protein (column \
             Variant_Classification or consequence), so the {count} ones cannot be told apart. \
             Annotate them first, or count every one with {{count: \"all\"}}"
        )));
    }

    // Lower limits, each with the column it is for.
    const ALT: &[&str] = &["t_alt_count", "alt_count"];
    const DEPTH: &[&str] = &["t_depth", "depth"];
    let mut limits = Vec::new();
    for (name, columns) in [("min_depth", DEPTH), ("min_alt", ALT)] {
        if let Some(value) = option(name) {
            let least = number_or(Some(value), 0.0, func, name)?;
            limits.push((needed(columns)?, None, least));
        }
    }
    let mut share = None;
    if let Some(value) = option("min_vaf") {
        let least = number_or(Some(value), 0.0, func, "min_vaf")?;
        if !(0.0..=1.0).contains(&least) {
            return Err(wrong(format!(
                "{func}(): min_vaf is a share between 0 and 1, such as 0.05 for 5%, got {least}"
            )));
        }
        share = column(&["vaf", "VAF", "t_vaf"]);
        limits.push(match share {
            Some(vaf) => (vaf, None, least),
            None => (needed(ALT)?, Some(needed(DEPTH)?), least),
        });
    }

    let mut burdens: BTreeMap<Option<String>, Counted> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut unexplained = 0;
    let mut chroms: BTreeSet<String> = BTreeSet::new();
    'variant: for (i, row) in variants.rows.iter().enumerate() {
        let name = sample.and_then(|column| row[column].as_name());
        // A sample whose mutations are all left out has a burden of 0.
        let total = burdens
            .entry(name.as_ref().map(|name| name.to_string()))
            .or_default();
        total.variants += 1;
        let (Some(chrom), Some(position)) = (row[chrom].as_name(), row[position].as_whole()) else {
            return Err(wrong(format!(
                "{func}(): row {} has no position: {} {}",
                i + 1,
                row[chrom],
                row[position]
            )));
        };
        if target.regions.is_some() && !chroms.contains(&*chrom) {
            chroms.insert(chrom.to_string());
        }
        if !target.has(&chrom, position) {
            total.outside_target += 1;
            continue;
        }
        let number = |column: usize| {
            row[column].as_float().ok_or_else(|| {
                wrong(format!(
                    "{func}(): row {} has no number in {}: {}",
                    i + 1,
                    variants.columns[column],
                    row[column]
                ))
            })
        };
        for &(column, divisor, least) in &limits {
            let mut value = number(column)?;
            if let Some(divisor) = divisor {
                let depth = number(divisor)?;
                if value < 0.0 || depth < 0.0 || (value > depth && depth > 0.0) {
                    return Err(wrong(format!(
                        "{func}(): row {} has {value} reads with the mutation ({}) of {depth} in all ({})",
                        i + 1,
                        variants.columns[column],
                        variants.columns[divisor],
                    )));
                }
                value /= depth;
            } else if Some(column) == share && !(value.is_nan() || (0.0..=1.0).contains(&value)) {
                return Err(wrong(format!(
                    "{func}(): row {} has {value} in {}, which is not a share between 0 and 1; divide percentages by 100 first",
                    i + 1,
                    variants.columns[column],
                )));
            }
            // Without reads there is no share, whatever the line says of them.
            if !value.is_finite() || value < least {
                total.below_limits += 1;
                continue 'variant;
            }
        }
        if count != "all" {
            match effects.and_then(|column| effect(&row[column].as_name()?)) {
                Some(Effect::Changes) => {}
                Some(Effect::Silent) if count == "coding" => {}
                Some(_) => {
                    total.other_effect += 1;
                    continue;
                }
                None => {
                    total.effect_unknown += 1;
                    unexplained += 1;
                    continue;
                }
            }
        }
        // The same mutation listed twice, for two transcripts or by two
        // callers, is one mutation.
        let alleles = (row[reference].to_string(), row[alternative].to_string());
        if seen.insert((name, chrom, position, alleles)) {
            total.mutations += 1;
        } else {
            total.repeated += 1;
        }
    }
    if unexplained > 0 {
        bl_core::warnings::warn_once(&format!(
            "{func}(): {unexplained} variants do not say what they do to the protein and are not counted"
        ));
    }
    if let Some(regions) = &target.regions {
        warn_of_names(
            func,
            &chroms.iter().map(String::as_str).collect(),
            &regions.keys().map(String::as_str).collect(),
        );
    }
    // One sample without any variants has a burden of 0 too.
    if burdens.is_empty() && sample.is_none() {
        burdens.insert(None, Counted::default());
    }
    let rows = burdens
        .into_iter()
        .map(|(sample, counted)| {
            vec![
                sample.map_or(Value::Nil, Value::Str),
                Value::Int(counted.mutations),
                Value::Float(target.megabases),
                Value::Float(counted.mutations as f64 / target.megabases),
                Value::Int(counted.variants),
                Value::Int(counted.outside_target),
                Value::Int(counted.below_limits),
                Value::Int(counted.other_effect),
                Value::Int(counted.effect_unknown),
                Value::Int(counted.repeated),
            ]
        })
        .collect();
    let columns = [
        "sample",
        "mutations",
        "megabases",
        "burden",
        "variants",
        "outside_target",
        "below_limits",
        "other_effect",
        "effect_unknown",
        "repeated",
    ];
    Ok(table(&columns, rows))
}
