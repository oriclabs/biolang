//! Alignment files: Clustal, Stockholm, PHYLIP and aligned FASTA.
//!
//! Written from the formats' own descriptions: the CLUSTAL W/X help for
//! Clustal, the Pfam and Rfam documentation and the HMMER User's Guide for
//! Stockholm 1.0, and the PHYLIP 3.6 documentation (sequence.html, main.html)
//! for PHYLIP, with the "relaxed" names of PhyML and RAxML.
//!
//! Every error names the line it was found on.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

/// One alignment. Every sequence, and every annotation that goes with the
/// columns, is as long as the alignment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Alignment {
    pub names: Vec<String>,
    pub sequences: Vec<String>,
    /// Clustal's line of `*`, `:` and `.` under the sequences.
    pub conservation: Option<String>,
    /// Stockholm `#=GF`: (tag, text), a line each, in order.
    pub about: Vec<(String, String)>,
    /// Stockholm `#=GS`: (sequence, tag, text), a line each, in order.
    pub about_sequences: Vec<(String, String, String)>,
    /// Stockholm `#=GC`: (tag, a character for each column).
    pub columns: Vec<(String, String)>,
    /// Stockholm `#=GR`: (sequence, tag, a character for each column).
    pub residues: Vec<(String, String, String)>,
}

impl Alignment {
    /// The number of columns.
    pub fn length(&self) -> usize {
        self.sequences.first().map_or(0, String::len)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Clustal,
    Stockholm,
    Phylip,
    Fasta,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Clustal => "clustal",
            Format::Stockholm => "stockholm",
            Format::Phylip => "phylip",
            Format::Fasta => "fasta",
        }
    }

    /// The format a file's first line with anything on it is written in.
    pub fn of_first_line(line: &str) -> Option<Format> {
        if line.starts_with("# STOCKHOLM") {
            Some(Format::Stockholm)
        } else if line.starts_with('>') {
            Some(Format::Fasta)
        } else if is_clustal_header(line) {
            Some(Format::Clustal)
        } else if phylip_header(line).is_some() {
            Some(Format::Phylip)
        } else {
            None
        }
    }
}

/// How a PHYLIP file has its names: in ten columns, or ended by a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    Strict,
    Relaxed,
}

/// Whether a PHYLIP file has each sequence whole, or all of them in blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Interleaved,
    Sequential,
}

/// What is wrong and the line it is on, counted from 1.
type Found<T> = Result<T, (usize, String)>;

fn spoken((line, message): (usize, String)) -> String {
    format!("line {line}: {message}")
}

/// A piece of a sequence, or of an annotation that goes with the columns.
/// Anything but printable ASCII would not be one column wide.
fn check_piece(piece: &str, line: usize) -> Found<()> {
    match piece.chars().find(|c| !c.is_ascii_graphic()) {
        Some(c) => Err((line, format!("{c:?} cannot be part of a sequence"))),
        None => Ok(()),
    }
}

// ── FASTA ────────────────────────────────────────────────────────────

/// The alignment of a FASTA file, whose sequences must be of one length. A
/// sequence's name is the first word after its `>`.
pub fn read_aligned_fasta(lines: &[String]) -> Result<Vec<Alignment>, String> {
    aligned_fasta(lines).map_err(spoken)
}

fn aligned_fasta(lines: &[String]) -> Found<Vec<Alignment>> {
    let mut out = Alignment::default();
    let mut starts = Vec::new();
    let mut seen = HashSet::new();
    for (i, line) in lines.iter().enumerate() {
        let number = i + 1;
        if let Some(title) = line.strip_prefix('>') {
            let name = title.split_whitespace().next().unwrap_or("").to_string();
            if name.is_empty() {
                return Err((number, "this sequence has no name".to_string()));
            }
            if !seen.insert(name.clone()) {
                return Err((number, format!("the sequence {name:?} is there twice")));
            }
            out.names.push(name);
            out.sequences.push(String::new());
            starts.push(number);
            continue;
        }
        let Some(sequence) = out.sequences.last_mut() else {
            if line.trim().is_empty() {
                continue;
            }
            let message = "a FASTA file starts with a line beginning >";
            return Err((number, message.to_string()));
        };
        for piece in line.split_whitespace() {
            check_piece(piece, number)?;
            sequence.push_str(piece);
        }
    }
    let length = out.length();
    if length == 0 && out.sequences.iter().all(String::is_empty) && !starts.is_empty() {
        let message = "the sequences are all empty, so there is nothing aligned";
        return Err((starts[0], message.to_string()));
    }
    if let Some(i) = out.sequences.iter().position(|s| s.len() != length) {
        return Err((
            starts[i],
            format!(
                "{:?} has {} letters and {:?} has {length}, so these sequences are not aligned; \
                 msa() aligns them",
                out.names[i],
                out.sequences[i].len(),
                out.names[0]
            ),
        ));
    }
    if out.names.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![out])
}

pub fn write_aligned_fasta(a: &Alignment) -> Result<String, String> {
    check_writable(a)?;
    check_spaceless(a, "a FASTA file")?;
    let mut out = String::new();
    for (name, sequence) in a.names.iter().zip(&a.sequences) {
        let _ = writeln!(out, ">{name}");
        for start in (0..sequence.len()).step_by(WRAP) {
            let end = (start + WRAP).min(sequence.len());
            let _ = writeln!(out, "{}", &sequence[start..end]);
        }
    }
    Ok(out)
}

// ── Clustal ──────────────────────────────────────────────────────────

/// Programs that write Clustal's layout under their own name.
const CLUSTAL_PROGRAMS: [&str; 7] = [
    "CLUSTAL",
    "MUSCLE",
    "PROBCONS",
    "MSAPROBS",
    "Kalign",
    "T-COFFEE",
    "Biopython",
];

fn is_clustal_header(line: &str) -> bool {
    CLUSTAL_PROGRAMS.iter().any(|p| line.starts_with(p))
}

/// The alignments of a Clustal file: one, or several one after another, each
/// with its own first line.
pub fn read_clustal(lines: &[String]) -> Result<Vec<Alignment>, String> {
    clustal(lines).map_err(spoken)
}

fn clustal(lines: &[String]) -> Found<Vec<Alignment>> {
    let mut out: Vec<Alignment> = Vec::new();
    let mut open: Option<ClustalReader> = None;
    for (i, line) in lines.iter().enumerate() {
        let number = i + 1;
        // Later on, a sequence may have such a name.
        let another = open.is_none() || line.contains("sequence alignment");
        if another && is_clustal_header(line) {
            if let Some(reader) = open.take() {
                out.push(reader.finish(i)?);
            }
            open = Some(ClustalReader::default());
            continue;
        }
        match &mut open {
            Some(reader) => reader.line(line, number)?,
            None if line.trim().is_empty() => {}
            None => {
                let message = "a Clustal file starts with a line beginning CLUSTAL";
                return Err((number, message.to_string()));
            }
        }
    }
    if let Some(reader) = open {
        out.push(reader.finish(lines.len())?);
    }
    Ok(out)
}

#[derive(Default)]
struct ClustalReader {
    alignment: Alignment,
    /// Sequences read in this block, and where they start on their lines.
    row: usize,
    column: usize,
    /// Columns before this block, and up to the end of it.
    before: usize,
    width: usize,
    blocks: usize,
    marks: String,
    any_marks: bool,
}

impl ClustalReader {
    fn line(&mut self, line: &str, number: usize) -> Found<()> {
        if line.trim().is_empty() {
            // An empty line ends a block; one of spaces may be a line of
            // marks with none on it, which ends it as well.
            return self.end_block(number);
        }
        if line.starts_with([' ', '\t']) {
            return self.marks_line(line, number);
        }
        let mut words = line.split_whitespace();
        let name = words.next().unwrap_or_default();
        let Some(piece) = words.next() else {
            let message = format!("there is no sequence after the name {name:?}");
            return Err((number, message));
        };
        let count = words.next();
        if words.next().is_some() {
            let message = "there should be a name, a sequence and perhaps a count";
            return Err((number, message.to_string()));
        }
        check_piece(piece, number)?;
        let a = &mut self.alignment;
        if self.row == 0 {
            self.width = self.before + piece.len();
            self.column = line[name.len()..]
                .find(piece)
                .map_or(0, |at| name.len() + at);
        }
        if self.blocks == 0 {
            if a.names.iter().any(|n| n == name) {
                return Err((number, format!("the sequence {name:?} is there twice")));
            }
            a.names.push(name.to_string());
            a.sequences.push(String::new());
        } else if a.names.get(self.row).map(String::as_str) != Some(name) {
            let message = match a.names.get(self.row) {
                Some(expected) => format!("{name:?} is where {expected:?} should be"),
                None => format!("{name:?} is not in the first block"),
            };
            return Err((number, message));
        }
        let sequence = &mut a.sequences[self.row];
        sequence.push_str(piece);
        if sequence.len() != self.width {
            let message = format!(
                "{name:?} has {} columns in this block and the first sequence {}",
                piece.len(),
                self.width - self.before
            );
            return Err((number, message));
        }
        if let Some(count) = count {
            let letters = sequence.bytes().filter(|b| !matches!(b, b'-' | b'.'));
            let letters = letters.count();
            if count.parse() != Ok(letters) {
                let message =
                    format!("the count after {name:?} is {count}, and it has {letters} letters");
                return Err((number, message));
            }
        }
        self.row += 1;
        Ok(())
    }

    fn marks_line(&mut self, line: &str, number: usize) -> Found<()> {
        let wrong = || {
            let message = "this is neither a sequence nor a line of *, : and . under one";
            (number, message.to_string())
        };
        let width = self.width - self.before;
        let inside = line.get(self.column..).ok_or_else(wrong)?.trim_end();
        let before = &line[..self.column];
        if self.row == 0
            || !before.trim().is_empty()
            || inside.len() > width
            || !inside.bytes().all(|b| b" *:.".contains(&b))
        {
            return Err(wrong());
        }
        self.any_marks = true;
        let _ = write!(self.marks, "{inside:width$}");
        self.end_block(number)
    }

    fn end_block(&mut self, number: usize) -> Found<()> {
        if self.row == 0 {
            return Ok(());
        }
        if let Some(missing) = self.alignment.names.get(self.row) {
            return Err((number, format!("{missing:?} is missing from this block")));
        }
        // A block with no marks under it.
        let _ = write!(self.marks, "{:w$}", "", w = self.width - self.marks.len());
        self.blocks += 1;
        self.row = 0;
        self.before = self.width;
        Ok(())
    }

    fn finish(mut self, number: usize) -> Found<Alignment> {
        self.end_block(number)?;
        if self.alignment.names.is_empty() {
            let message = "the Clustal file ends before any sequence";
            return Err((number, message.to_string()));
        }
        if self.any_marks {
            self.alignment.conservation = Some(self.marks);
        }
        Ok(self.alignment)
    }
}

// ── Stockholm ────────────────────────────────────────────────────────

/// Takes the lines of a Stockholm file one at a time, and gives each
/// alignment at the `//` that ends it.
#[derive(Default)]
pub struct StockholmReader {
    alignment: Option<Alignment>,
    rows: HashMap<String, usize>,
    /// Where each `#=GC` and `#=GR` line is kept, to go on with it.
    columns: HashMap<String, usize>,
    residues: HashMap<(String, String), usize>,
    line: usize,
}

impl StockholmReader {
    pub fn line(&mut self, line: &str) -> Result<Option<Alignment>, String> {
        self.line += 1;
        let number = self.line;
        self.take(line.trim_end(), number).map_err(spoken)
    }

    /// The end of the file, which must not come inside an alignment.
    pub fn finish(&self) -> Result<(), String> {
        if self.alignment.is_some() {
            let message = "the file ends inside an alignment, with no // after it";
            return Err(spoken((self.line, message.to_string())));
        }
        Ok(())
    }

    fn take(&mut self, line: &str, number: usize) -> Found<Option<Alignment>> {
        if line.is_empty() {
            return Ok(None);
        }
        let Some(a) = &mut self.alignment else {
            if !line.starts_with("# STOCKHOLM") {
                let message = "a Stockholm alignment starts with \"# STOCKHOLM 1.0\"";
                return Err((number, message.to_string()));
            }
            self.alignment = Some(Alignment::default());
            return Ok(None);
        };
        if line == "//" {
            let done = std::mem::take(a);
            *self = StockholmReader {
                line: number,
                ..StockholmReader::default()
            };
            return check_stockholm(done, number).map(Some);
        }
        if line.starts_with("# STOCKHOLM") {
            let message = "an alignment starts before the last one was ended with //";
            return Err((number, message.to_string()));
        }
        let short = |what: &str| (number, format!("a {what}"));
        if let Some(rest) = line.strip_prefix("#=GF ") {
            let (tag, text) = word(rest);
            a.about.push((tag.to_string(), text.to_string()));
        } else if let Some(rest) = line.strip_prefix("#=GS ") {
            let (name, rest) = word(rest);
            let (tag, text) = word(rest);
            if tag.is_empty() {
                return Err(short("#=GS line needs a sequence and a tag"));
            }
            let row = (name.to_string(), tag.to_string(), text.to_string());
            a.about_sequences.push(row);
        } else if let Some(rest) = line.strip_prefix("#=GC ") {
            let (tag, piece) = word(rest);
            if piece.is_empty() {
                return Err(short("#=GC line needs a tag and its characters"));
            }
            check_piece(piece, number)?;
            let at = *self.columns.entry(tag.to_string()).or_insert_with(|| {
                a.columns.push((tag.to_string(), String::new()));
                a.columns.len() - 1
            });
            a.columns[at].1.push_str(piece);
        } else if let Some(rest) = line.strip_prefix("#=GR ") {
            let (name, rest) = word(rest);
            let (tag, piece) = word(rest);
            if piece.is_empty() {
                let message = "#=GR line needs a sequence, a tag and its characters";
                return Err(short(message));
            }
            check_piece(piece, number)?;
            let key = (name.to_string(), tag.to_string());
            let at = *self.residues.entry(key).or_insert_with(|| {
                let row = (name.to_string(), tag.to_string(), String::new());
                a.residues.push(row);
                a.residues.len() - 1
            });
            a.residues[at].2.push_str(piece);
        } else if line.starts_with("#=") {
            let message = "a line starting #= must be #=GF, #=GS, #=GC or #=GR";
            return Err((number, message.to_string()));
        } else if !line.starts_with('#') {
            let (name, piece) = word(line);
            if piece.is_empty() {
                let message = format!("there is no sequence after the name {name:?}");
                return Err((number, message));
            }
            check_piece(piece, number)?;
            let at = *self.rows.entry(name.to_string()).or_insert_with(|| {
                a.names.push(name.to_string());
                a.sequences.push(String::new());
                a.names.len() - 1
            });
            a.sequences[at].push_str(piece);
        }
        Ok(None)
    }
}

/// The first word, and what follows the space after it.
fn word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    match text.split_once([' ', '\t']) {
        Some((word, rest)) => (word, rest.trim_start()),
        None => (text, ""),
    }
}

/// That everything in the alignment has as many columns, and belongs to a
/// sequence that is there.
fn check_stockholm(a: Alignment, number: usize) -> Found<Alignment> {
    let Some(first) = a.names.first() else {
        return Err((number, "the alignment has no sequences".to_string()));
    };
    let length = a.length();
    let check = |what: String, n: usize| {
        if n == length {
            return Ok(());
        }
        let message = format!("{what} has {n} columns and {first:?} has {length}");
        Err((number, message))
    };
    for (name, sequence) in a.names.iter().zip(&a.sequences) {
        check(format!("{name:?}"), sequence.len())?;
    }
    for (tag, text) in &a.columns {
        check(format!("#=GC {tag}"), text.len())?;
    }
    for (name, tag, text) in &a.residues {
        check(format!("#=GR {name} {tag}"), text.len())?;
    }
    let names: HashSet<&String> = a.names.iter().collect();
    let about = a.about_sequences.iter().map(|(name, ..)| ("#=GS", name));
    let residues = a.residues.iter().map(|(name, ..)| ("#=GR", name));
    for (mark, name) in about.chain(residues) {
        if !names.contains(name) {
            let message = format!("there is a {mark} line for {name:?}, which has no sequence");
            return Err((number, message));
        }
    }
    Ok(a)
}

// ── PHYLIP ───────────────────────────────────────────────────────────

/// The numbers of sequences and of columns on a PHYLIP file's first line.
fn phylip_header(line: &str) -> Option<(usize, usize)> {
    let mut words = line.split_whitespace();
    let numbers = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
    words.next().is_none().then_some(numbers)
}

/// The alignments of a PHYLIP file. The file does not say how its names are
/// written or how it is laid out, so what is not given is tried both ways,
/// and the file must make sense in one way only.
pub fn read_phylip(
    lines: &[String],
    names: Option<Names>,
    layout: Option<Layout>,
) -> Result<Vec<Alignment>, String> {
    let names = names.map_or(vec![Names::Relaxed, Names::Strict], |n| vec![n]);
    let layouts = [Layout::Interleaved, Layout::Sequential];
    let layouts = layout.map_or(layouts.to_vec(), |l| vec![l]);
    let mut read: Option<Vec<Alignment>> = None;
    let mut failure: Option<(usize, String)> = None;
    for &layout in &layouts {
        for &names in &names {
            match phylip(lines, names, layout) {
                Ok(alignments) => match &read {
                    Some(other) if *other != alignments => {
                        return Err("the file can be read in more than one way; say which with \
                                    names (\"strict\" or \"relaxed\") and layout \
                                    (\"interleaved\" or \"sequential\")"
                            .to_string())
                    }
                    _ => read = Some(alignments),
                },
                // The reading that got furthest is the likely one.
                Err(error) if failure.as_ref().is_none_or(|f| error.0 > f.0) => {
                    failure = Some(error);
                }
                Err(_) => {}
            }
        }
    }
    match (read, failure) {
        (Some(alignments), _) => Ok(alignments),
        (None, Some(error)) => Err(spoken(error)),
        (None, None) => Ok(Vec::new()),
    }
}

fn phylip(lines: &[String], names: Names, layout: Layout) -> Found<Vec<Alignment>> {
    let mut lines = lines
        .iter()
        .enumerate()
        .map(|(i, line)| (i + 1, line.as_str()))
        .filter(|(_, line)| !line.trim().is_empty())
        .peekable();
    let mut out = Vec::new();
    let mut last = 1;
    while let Some((number, line)) = lines.next() {
        let Some((rows, length)) = phylip_header(line) else {
            let message = if out.is_empty() {
                "the first line should be the number of sequences and of columns".to_string()
            } else {
                "there is more here than the first line says; another alignment would start \
                 with its numbers of sequences and columns"
                    .to_string()
            };
            return Err((number, message));
        };
        if rows == 0 || length == 0 {
            return Err((number, "an alignment of nothing".to_string()));
        }
        last = number;
        let mut a = Alignment::default();
        let mut next = |a: &Alignment| {
            let line = lines.next();
            if let Some((number, _)) = line {
                last = number;
            }
            let short = a.sequences.iter().position(|s| s.len() < length);
            line.ok_or_else(|| {
                let message = match short {
                    Some(i) => format!(
                        "the file ends where {:?} has {} of its {length} columns",
                        a.names[i],
                        a.sequences[i].len()
                    ),
                    None => format!("the file ends after {} of {rows} sequences", a.names.len()),
                };
                (last, message)
            })
        };
        for _ in 0..rows {
            let (number, line) = next(&a)?;
            let (name, rest) = phylip_name(line, names, number)?;
            if a.names.contains(&name) {
                return Err((number, format!("the sequence {name:?} is there twice")));
            }
            a.names.push(name);
            a.sequences.push(String::new());
            let row = a.names.len() - 1;
            phylip_piece(&mut a, row, rest, length, number)?;
            if layout == Layout::Sequential {
                while a.sequences[row].len() < length {
                    let (number, line) = next(&a)?;
                    phylip_piece(&mut a, row, line, length, number)?;
                }
            } else {
                same_width(&a, row, number)?;
            }
        }
        while a.length() < length {
            for row in 0..rows {
                let (number, line) = next(&a)?;
                phylip_piece(&mut a, row, line, length, number)?;
                same_width(&a, row, number)?;
            }
        }
        out.push(a);
    }
    Ok(out)
}

/// In blocks, every sequence goes on by as many columns as the first.
fn same_width(a: &Alignment, row: usize, number: usize) -> Found<()> {
    let (first, this) = (a.sequences[0].len(), a.sequences[row].len());
    if first == this && this > 0 {
        return Ok(());
    }
    let message = format!(
        "{:?} has {this} columns up to here and {:?} has {first}",
        a.names[row], a.names[0]
    );
    Err((number, message))
}

fn phylip_name(line: &str, names: Names, number: usize) -> Found<(String, &str)> {
    let (name, rest) = match names {
        Names::Relaxed => word(line),
        Names::Strict => {
            let end = line.char_indices().nth(10).map_or(line.len(), |(i, _)| i);
            line.split_at(end)
        }
    };
    let name = name.trim();
    if name.is_empty() {
        return Err((number, "there is no name before the sequence".to_string()));
    }
    Ok((name.to_string(), rest))
}

fn phylip_piece(
    a: &mut Alignment,
    row: usize,
    text: &str,
    length: usize,
    number: usize,
) -> Found<()> {
    for piece in text.split_whitespace() {
        check_piece(piece, number)?;
        if piece.contains('.') {
            let message = "PHYLIP does not use . in a sequence; a gap is -";
            return Err((number, message.to_string()));
        }
        a.sequences[row].push_str(piece);
    }
    let found = a.sequences[row].len();
    if found > length {
        let message = format!(
            "{:?} has {found} columns or more, and the first line says {length}",
            a.names[row]
        );
        return Err((number, message));
    }
    Ok(())
}

// ── Writing ──────────────────────────────────────────────────────────

/// Columns on a line.
const WRAP: usize = 60;

/// That the alignment can be written at all.
fn check_writable(a: &Alignment) -> Result<(), String> {
    if a.names.is_empty() || a.length() == 0 {
        return Err("there is nothing in the alignment to write".to_string());
    }
    let mut seen = HashSet::new();
    for (name, sequence) in a.names.iter().zip(&a.sequences) {
        if name.trim().is_empty() || name.contains(['\n', '\r']) {
            return Err(format!("{name:?} cannot be the name of a sequence"));
        }
        if !seen.insert(name) {
            return Err(format!("two sequences have the name {name:?}"));
        }
        if sequence.len() != a.length() {
            return Err(format!(
                "{name:?} has {} columns and {:?} has {}; the sequences must be aligned",
                sequence.len(),
                a.names[0],
                a.length()
            ));
        }
        check_piece(sequence, 0).map_err(|(_, m)| format!("{name:?}: {m}"))?;
    }
    Ok(())
}

/// A name that ends at the first space.
fn check_spaceless(a: &Alignment, format: &str) -> Result<(), String> {
    match a.names.iter().find(|n| n.contains(char::is_whitespace)) {
        Some(name) => Err(format!(
            "the name {name:?} has a space in it, which {format} cannot hold"
        )),
        None => Ok(()),
    }
}

/// The sequences with every gap as `-`; only Stockholm has `.` as well.
fn dashed(a: &Alignment) -> Vec<String> {
    a.sequences.iter().map(|s| s.replace('.', "-")).collect()
}

fn widest(names: &[String]) -> usize {
    names.iter().map(|n| n.chars().count()).max().unwrap_or(0)
}

pub fn write_clustal(a: &Alignment) -> Result<String, String> {
    check_writable(a)?;
    check_spaceless(a, "a Clustal file")?;
    let sequences = dashed(a);
    let name_width = widest(&a.names) + 6;
    let marks = a.conservation.as_ref();
    let marks = marks.filter(|m| m.len() == a.length() && m.is_ascii());
    let mut out = String::from("CLUSTAL multiple sequence alignment\n\n");
    for start in (0..a.length()).step_by(WRAP) {
        let end = (start + WRAP).min(a.length());
        out.push('\n');
        for (name, sequence) in a.names.iter().zip(&sequences) {
            let _ = writeln!(out, "{name:name_width$}{}", &sequence[start..end]);
        }
        if let Some(marks) = marks {
            let _ = writeln!(out, "{:name_width$}{}", "", &marks[start..end]);
        }
    }
    Ok(out)
}

pub fn write_stockholm(a: &Alignment) -> Result<String, String> {
    check_writable(a)?;
    check_spaceless(a, "a Stockholm file")?;
    if let Some(name) = a.names.iter().find(|n| n.starts_with('#') || *n == "//") {
        return Err(format!("{name:?} cannot be a name in a Stockholm file"));
    }
    let tagged = |tag: &str, text: &str| -> Result<(), String> {
        if tag.is_empty() || tag.contains(char::is_whitespace) || text.contains(['\n', '\r']) {
            return Err(format!(
                "the annotation {tag:?} must have a tag of one word and text of one line"
            ));
        }
        Ok(())
    };
    let marked = |tag: &str, text: &str| -> Result<(), String> {
        tagged(tag, text)?;
        if text.len() != a.length() || check_piece(text, 0).is_err() {
            return Err(format!(
                "the annotation {tag:?} must have one character for each of the {} columns",
                a.length()
            ));
        }
        Ok(())
    };
    let known = |name: &String| match a.names.contains(name) {
        true => Ok(()),
        false => Err(format!(
            "there is an annotation of {name:?}, which is not there"
        )),
    };
    let mut out = String::from("# STOCKHOLM 1.0\n");
    for (tag, text) in &a.about {
        tagged(tag, text)?;
        // The number of sequences, which may have changed since it was read.
        if tag == "SQ" {
            let _ = writeln!(out, "#=GF SQ {}", a.names.len());
        } else {
            let _ = writeln!(out, "{}", format!("#=GF {tag} {text}").trim_end());
        }
    }
    for (name, tag, text) in &a.about_sequences {
        known(name)?;
        tagged(tag, text)?;
        let _ = writeln!(out, "{}", format!("#=GS {name} {tag} {text}").trim_end());
    }
    for (name, tag, text) in &a.residues {
        known(name)?;
        marked(tag, text)?;
    }
    // Everything that goes with the columns starts at the same place.
    let residues = a.residues.iter();
    let residues = residues.map(|(name, tag, _)| name.chars().count() + tag.chars().count() + 6);
    let columns = a.columns.iter().map(|(tag, _)| tag.chars().count() + 5);
    let width = widest(&a.names);
    let width = residues.chain(columns).fold(width, usize::max) + 1;
    for (name, sequence) in a.names.iter().zip(&a.sequences) {
        let _ = writeln!(out, "{name:width$}{sequence}");
        for (_, tag, text) in a.residues.iter().filter(|(n, ..)| n == name) {
            let _ = writeln!(out, "{:width$}{text}", format!("#=GR {name} {tag}"));
        }
    }
    for (tag, text) in &a.columns {
        marked(tag, text)?;
        let _ = writeln!(out, "{:width$}{text}", format!("#=GC {tag}"));
    }
    out.push_str("//\n");
    Ok(out)
}

pub fn write_phylip(a: &Alignment, names: Names, layout: Layout) -> Result<String, String> {
    check_writable(a)?;
    let mut width = 10;
    match names {
        Names::Relaxed => {
            check_spaceless(a, "a PHYLIP file")
                .map_err(|m| format!("{m} without names: \"strict\""))?;
            // Names of nine letters or fewer make a file that is strict too.
            width = width.max(widest(&a.names) + 1);
        }
        Names::Strict => {
            for name in &a.names {
                if name.chars().count() > 10 || name.trim() != name {
                    return Err(format!(
                        "the name {name:?} does not fit in the ten letters of a strict PHYLIP \
                         file; use names: \"relaxed\", or give it a shorter one"
                    ));
                }
                if name.contains(['(', ')', '[', ']', ':', ';', ',']) {
                    return Err(format!(
                        "the name {name:?} has one of ( ) [ ] : ; , which strict PHYLIP keeps \
                         for trees; use names: \"relaxed\", or change it"
                    ));
                }
            }
        }
    }
    let length = a.length();
    let sequences = dashed(a);
    let piece = |row: usize, start: usize| &sequences[row][start..(start + WRAP).min(length)];
    let mut out = format!(" {} {length}\n", a.names.len());
    if layout == Layout::Sequential {
        for (row, name) in a.names.iter().enumerate() {
            let _ = writeln!(out, "{name:width$}{}", piece(row, 0));
            for start in (0..length).step_by(WRAP).skip(1) {
                let _ = writeln!(out, "{:width$}{}", "", piece(row, start));
            }
        }
        return Ok(out);
    }
    for start in (0..length).step_by(WRAP) {
        if start > 0 {
            out.push('\n');
        }
        for (row, name) in a.names.iter().enumerate() {
            let name = if start == 0 { name.as_str() } else { "" };
            let _ = writeln!(out, "{name:width$}{}", piece(row, start));
        }
    }
    Ok(out)
}
