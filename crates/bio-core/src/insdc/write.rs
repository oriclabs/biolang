//! Writing GenBank and EMBL records.

use super::{Flavor, Record};

/// Qualifiers whose value the Feature Table Definition (section 7.3) writes
/// without quotes.
const UNQUOTED: &[&str] = &[
    "anticodon",
    "citation",
    "codon_start",
    "compare",
    "direction",
    "estimated_length",
    "mod_base",
    "number",
    "rpt_type",
    "rpt_unit_range",
    "tag_peptide",
    "transl_except",
    "transl_table",
];

/// The record as text in `flavor`, ending with its `//` line.
pub fn write_record(record: &Record, flavor: Flavor) -> Result<String, String> {
    if record.name.is_empty() || record.name.contains(char::is_whitespace) {
        return Err(format!(
            "the name '{}' must be one word to stand on the {} line",
            record.name,
            match flavor {
                Flavor::GenBank => "LOCUS",
                Flavor::Embl => "ID",
            }
        ));
    }
    let mut out = String::new();
    match flavor {
        Flavor::GenBank => genbank(record, &mut out)?,
        Flavor::Embl => embl(record, &mut out)?,
    }
    out.push_str("//\n");
    Ok(out)
}

// ── Breaking text into lines ─────────────────────────────────────────

/// Break `text` into lines of at most `width` characters, at spaces only: a
/// reader puts one space back at each break, so a word cut in two would not
/// come back as it was. A word longer than `width` keeps its own long line.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let mut lines = Vec::new();
    let mut from = 0;
    while chars.len() - from > width {
        // Not at a run of spaces, which would come back shorter, nor after a
        // quote, which a reader could take for the closing one.
        let usable = |i: &usize| {
            let i = *i;
            chars[i] == ' '
                && !matches!(chars[i - 1], ' ' | '"')
                && chars.get(i + 1).is_some_and(|c| *c != ' ')
        };
        let Some(at) = (from + 1..=from + width)
            .rev()
            .find(usable)
            .or_else(|| (from + width + 1..chars.len()).find(usable))
        else {
            break;
        };
        lines.push(chars[from..at].iter().collect());
        from = at + 1;
    }
    lines.push(chars[from..].iter().collect());
    lines
}

/// Break `text` after commas, adding nothing: for locations, where a line
/// break does not count.
fn wrap_commas(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for piece in text.split_inclusive(',') {
        let full = lines
            .last()
            .is_some_and(|l| !l.is_empty() && l.len() + piece.len() > width);
        if full {
            lines.push(String::new());
        }
        if let Some(last) = lines.last_mut() {
            last.push_str(piece);
        }
    }
    lines
}

fn chunks(text: &str, size: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    chars.chunks(size).map(|c| c.iter().collect()).collect()
}

fn text_lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

fn or_dot(text: &str) -> &str {
    if text.is_empty() {
        "."
    } else {
        text
    }
}

fn with_stop(text: &str) -> String {
    if text.ends_with('.') {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

fn push_line(out: &mut String, line: &str) {
    out.push_str(line.trim_end());
    out.push('\n');
}

// ── Shared pieces ────────────────────────────────────────────────────

/// Division codes the two databases spell differently (EMBL user manual 3.1,
/// GenBank release notes 3.3).
fn division(flavor: Flavor, division: &str) -> &str {
    match (flavor, division) {
        (Flavor::Embl, "BCT") => "PRO",
        (Flavor::Embl, "PRI") => "HUM",
        (Flavor::Embl, "UNA" | "UNK" | "") => "UNC",
        (Flavor::GenBank, "PRO") => "BCT",
        (Flavor::GenBank, "HUM") => "PRI",
        (Flavor::GenBank, "FUN") => "PLN",
        (Flavor::GenBank, "MUS") => "ROD",
        (Flavor::GenBank, "TGN") => "SYN",
        (Flavor::GenBank, "UNC" | "") => "UNA",
        (_, other) => other,
    }
}

/// The comment, then its structured blocks in their `##Name-START##` form.
fn comment_lines(record: &Record) -> Vec<String> {
    let mut lines = Vec::new();
    if !record.comment.is_empty() {
        lines.extend(text_lines(&record.comment));
    }
    for (name, entries) in &record.structured_comment {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        let width = entries.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
        lines.push(format!("##{name}-START##"));
        for (key, value) in entries {
            lines.push(format!("{key:<width$} :: {value}"));
        }
        lines.push(format!("##{name}-END##"));
    }
    lines
}

/// The feature table, whose lines start with `margin` (five characters).
fn features(record: &Record, margin: &str, out: &mut String) -> Result<(), String> {
    const WIDTH: usize = 58;
    let blank = format!("{:<21}", margin.trim_end());
    for feature in &record.features {
        if feature.kind.is_empty() || feature.kind.contains(char::is_whitespace) {
            return Err(format!(
                "the feature type '{}' must be one word",
                feature.kind
            ));
        }
        for (i, line) in wrap_commas(&feature.location_text, WIDTH)
            .iter()
            .enumerate()
        {
            if i == 0 {
                push_line(out, &format!("{margin}{:<15} {line}", feature.kind));
            } else {
                push_line(out, &format!("{blank}{line}"));
            }
        }
        for (name, values) in &feature.qualifiers {
            if name.is_empty() || name.contains(|c: char| c.is_whitespace() || "=\"".contains(c)) {
                return Err(format!("'{name}' cannot be the name of a qualifier"));
            }
            for value in values {
                let lines = match value {
                    None => vec![format!("/{name}")],
                    Some(value) if UNQUOTED.contains(&name.as_str()) => {
                        vec![format!("/{name}={value}")]
                    }
                    Some(value) => {
                        let text = format!("/{name}=\"{}\"", value.replace('"', "\"\""));
                        if name == "translation" {
                            chunks(&text, WIDTH)
                        } else {
                            wrap(&text, WIDTH)
                        }
                    }
                };
                for line in &lines {
                    push_line(out, &format!("{blank}{line}"));
                }
            }
        }
    }
    Ok(())
}

/// Lower-case sequence in blocks of ten, sixty to a line.
fn sequence_rows(sequence: &str) -> impl Iterator<Item = (usize, usize, String)> + '_ {
    sequence.as_bytes().chunks(60).enumerate().map(|(i, line)| {
        let mut text = String::with_capacity(66);
        for block in line.chunks(10) {
            text.push(' ');
            text.push_str(&String::from_utf8_lossy(block).to_ascii_lowercase());
        }
        (i * 60 + 1, i * 60 + line.len(), text)
    })
}

// ── GenBank ──────────────────────────────────────────────────────────

fn field(out: &mut String, key: &str, lines: &[String]) {
    for (i, line) in lines.iter().enumerate() {
        let key = if i == 0 { key } else { "" };
        push_line(out, &format!("{key:<12}{line}"));
    }
}

fn genbank(record: &Record, out: &mut String) -> Result<(), String> {
    const WIDTH: usize = 67;
    let length = record.length.unwrap_or(0).to_string();
    // Name and length share columns 13 to 40; a long name takes what it
    // needs, as it does in NCBI's own files.
    let gap = 28usize
        .saturating_sub(record.name.len() + length.len())
        .max(1);
    let name_length = format!("{}{}{length}", record.name, " ".repeat(gap));
    // Columns 45-47 hold the strandedness (ss-, ds-, ms-), 48-53 the type.
    let molecule = match record.molecule_type.as_str() {
        _ if record.protein => " ".repeat(9),
        m if m.get(..3).is_some_and(|s| s.ends_with('-')) => format!("{m:<9}"),
        // EMBL's "genomic DNA" does not fit; the type is its last word.
        m => format!("   {:<6}", m.rsplit(' ').next().unwrap_or(m)),
    };
    // The line keeps its full width when there is no date to fill it: readers
    // go by the column.
    out.push_str(&format!(
        "LOCUS       {name_length} {} {molecule}  {:<8} {} {:<11}\n",
        if record.protein { "aa" } else { "bp" },
        record.topology,
        division(Flavor::GenBank, &record.division),
        record.date,
    ));
    let other = |out: &mut String, keys: &[&str]| {
        for (key, value) in &record.other {
            if keys.contains(&key.as_str()) {
                field(out, &key.to_ascii_uppercase(), &text_lines(value));
            }
        }
    };
    let description = with_stop(&record.description);
    field(out, "DEFINITION", &wrap(&description, WIDTH));
    field(out, "ACCESSION", &wrap(&record.accessions.join(" "), WIDTH));
    if let (Some(_), Some(_)) = (record.accessions.first(), record.version) {
        field(out, "VERSION", &[record.id()]);
    }
    let links: Vec<String> = record
        .dbxrefs
        .iter()
        .map(|x| x.replacen(':', ": ", 1))
        .collect();
    field(out, "DBLINK", &links);
    other(out, &["dbsource"]);
    let keywords = with_stop(&record.keywords.join("; "));
    field(out, "KEYWORDS", &wrap(&keywords, WIDTH));
    other(out, &["segment"]);
    let source = if record.source.is_empty() {
        &record.organism
    } else {
        &record.source
    };
    field(out, "SOURCE", &wrap(or_dot(source), WIDTH));
    field(out, "  ORGANISM", &wrap(or_dot(&record.organism), WIDTH));
    let taxonomy = with_stop(&record.taxonomy.join("; "));
    field(out, "", &wrap(&taxonomy, WIDTH));
    for (i, reference) in record.references.iter().enumerate() {
        let number = reference.number.unwrap_or(i as i64 + 1);
        let unit = if record.protein { "residues" } else { "bases" };
        let ranges: Vec<String> = reference
            .ranges
            .iter()
            .map(|(a, b)| format!("{a} to {b}"))
            .collect();
        let place = if ranges.is_empty() {
            "(sites)".to_string()
        } else {
            format!("({unit} {})", ranges.join("; "))
        };
        field(out, "REFERENCE", &[format!("{number:<3}{place}")]);
        for (key, value) in [
            ("  AUTHORS", &reference.authors),
            ("  CONSRTM", &reference.consortium),
            ("  TITLE", &reference.title),
            ("  JOURNAL", &reference.journal),
            ("  MEDLINE", &reference.medline),
            ("   PUBMED", &reference.pubmed),
            ("  REMARK", &reference.remark),
        ] {
            if !value.is_empty() {
                field(out, key, &wrap(value, WIDTH));
            }
        }
    }
    field(out, "COMMENT", &comment_lines(record));
    other(out, &["primary", "wgs", "wgs_scafld", "tsa", "tls"]);
    out.push_str("FEATURES             Location/Qualifiers\n");
    features(record, "     ", out)?;
    if !record.contig.is_empty() {
        field(out, "CONTIG", &wrap_commas(&record.contig, WIDTH));
    }
    if let Some(sequence) = &record.sequence {
        out.push_str("ORIGIN\n");
        for (first, _, text) in sequence_rows(sequence) {
            out.push_str(&format!("{first:>9}{text}\n"));
        }
    }
    Ok(())
}

// ── EMBL ─────────────────────────────────────────────────────────────

fn coded(out: &mut String, code: &str, lines: &[String]) {
    for line in lines {
        push_line(out, &format!("{code}   {line}"));
    }
}

/// Lines of one code after a separator line, or nothing.
fn section(out: &mut String, code: &str, lines: &[String]) {
    if !lines.is_empty() {
        out.push_str("XX\n");
        coded(out, code, lines);
    }
}

fn embl(record: &Record, out: &mut String) -> Result<(), String> {
    const WIDTH: usize = 75;
    let other = |key: &str| {
        record
            .other
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
    };
    let unit = if record.protein { "AA" } else { "BP" };
    out.push_str(&format!(
        "ID   {}; {}; {}; {}; STD; {}; {} {unit}.\n",
        record.accessions.first().unwrap_or(&record.name),
        // Left empty rather than made up when the record has no version.
        record.version.map_or(String::new(), |v| format!("SV {v}")),
        if record.topology.is_empty() {
            "linear"
        } else {
            &record.topology
        },
        if record.molecule_type.is_empty() {
            "unassigned DNA"
        } else {
            &record.molecule_type
        },
        division(Flavor::Embl, &record.division),
        record.length.unwrap_or(0),
    ));
    let accessions = format!("{};", record.accessions.join("; "));
    section(out, "AC", &wrap(&accessions, WIDTH));
    let project = |x: &str| {
        x.strip_prefix("Project:")
            .or_else(|| x.strip_prefix("BioProject:"))
            .map(|id| format!("Project:{id};"))
    };
    let projects: Vec<String> = record.dbxrefs.iter().filter_map(|x| project(x)).collect();
    section(out, "PR", &projects);
    match other("dates") {
        Some(dates) => section(out, "DT", &text_lines(dates)),
        None if !record.date.is_empty() => {
            // Both lines are required; GenBank keeps only the last date.
            let dates = [
                format!("{} (Rel. 0, Created)", record.date),
                format!("{} (Rel. 0, Last updated, Version 0)", record.date),
            ];
            section(out, "DT", &dates);
        }
        None => {}
    }
    section(out, "DE", &wrap(or_dot(&record.description), WIDTH));
    let keywords = with_stop(&record.keywords.join("; "));
    section(out, "KW", &wrap(&keywords, WIDTH));
    section(out, "OS", &wrap(or_dot(&record.organism), WIDTH));
    let taxonomy = with_stop(&record.taxonomy.join("; "));
    coded(out, "OC", &wrap(&taxonomy, WIDTH));
    if let Some(organelle) = other("organelle") {
        coded(out, "OG", &text_lines(organelle));
    }
    for (i, reference) in record.references.iter().enumerate() {
        let number = reference.number.unwrap_or(i as i64 + 1);
        section(out, "RN", &[format!("[{number}]")]);
        if !reference.remark.is_empty() {
            coded(out, "RC", &wrap(&reference.remark, WIDTH));
        }
        if !reference.ranges.is_empty() {
            let ranges: Vec<String> = reference
                .ranges
                .iter()
                .map(|(a, b)| format!("{a}-{b}"))
                .collect();
            coded(out, "RP", &[ranges.join(", ")]);
        }
        for (database, value) in [
            ("MEDLINE", &reference.medline),
            ("PUBMED", &reference.pubmed),
        ] {
            if !value.is_empty() {
                coded(out, "RX", &[format!("{database}; {value}.")]);
            }
        }
        if !reference.consortium.is_empty() {
            coded(out, "RG", &wrap(&reference.consortium, WIDTH));
        }
        if !reference.authors.is_empty() {
            coded(out, "RA", &wrap(&format!("{};", reference.authors), WIDTH));
        }
        let title = match reference.title.as_str() {
            "" => ";".to_string(),
            title => format!("\"{title}\";"),
        };
        coded(out, "RT", &wrap(&title, WIDTH));
        if !reference.journal.is_empty() {
            coded(out, "RL", &wrap(&reference.journal, WIDTH));
        }
    }
    let links: Vec<String> = record
        .dbxrefs
        .iter()
        .filter(|x| project(x).is_none())
        .map(|x| {
            let link = x.replacen(':', "; ", 1);
            // The whole line, where the file had more fields.
            other("dr")
                .and_then(|lines| {
                    lines
                        .split('\n')
                        .find(|line| line.starts_with(&format!("{link};")))
                })
                .map_or_else(|| format!("{link}."), str::to_string)
        })
        .collect();
    section(out, "DR", &links);
    section(out, "CC", &comment_lines(record));
    if !record.features.is_empty() {
        out.push_str("XX\nFH   Key             Location/Qualifiers\nFH\n");
        features(record, "FT   ", out)?;
    }
    if !record.contig.is_empty() {
        section(out, "CO", &wrap_commas(&record.contig, WIDTH));
    }
    if let Some(sequence) = &record.sequence {
        let count = |letters: &str| sequence.chars().filter(|c| letters.contains(*c)).count();
        let (a, c, g, t) = (count("A"), count("C"), count("G"), count("TU"));
        let total = sequence.len();
        out.push_str(&format!(
            "XX\nSQ   Sequence {total} {unit}; {a} A; {c} C; {g} G; {t} T; {} other;\n",
            total - a - c - g - t
        ));
        for (_, last, text) in sequence_rows(sequence) {
            out.push_str(&format!("    {text:<66}{last:>10}\n"));
        }
    }
    Ok(())
}
