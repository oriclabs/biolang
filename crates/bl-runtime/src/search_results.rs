//! The result files of sequence searches: `read_blast` and `parse_blast`,
//! `read_hmmer` and `parse_hmmer`. Each gives a table with one row per
//! alignment, in file order, with the program's own column names and
//! positions (1-based, the end included).
//!
//! The layouts are from the programs' documentation: the BLAST+ Command Line
//! Applications User Manual (`-outfmt 5`, `6`, `7`, `14` and `16`) with
//! NCBI's BlastOutput and BlastOutput2 schemas, and the HMMER 3.4 User's
//! Guide, "Tabular output formats".

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};
use quick_xml::events::Event;

use crate::text_files::{bad_file, bool_option, options_arg, str_arg, type_error, TextLines};

pub fn search_results_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_blast", Arity::Range(1, 2)),
        ("parse_blast", Arity::Range(1, 2)),
        ("read_hmmer", Arity::Exact(1)),
        ("parse_hmmer", Arity::Exact(1)),
    ]
}

pub fn is_search_results_builtin(name: &str) -> bool {
    matches!(
        name,
        "read_blast" | "parse_blast" | "read_hmmer" | "parse_hmmer"
    )
}

pub fn call_search_results_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "read_blast" => builtin_blast_results("read_blast", &args, true),
        "parse_blast" => builtin_blast_results("parse_blast", &args, false),
        "read_hmmer" => builtin_hmmer_results("read_hmmer", &args, true),
        "parse_hmmer" => builtin_hmmer_results("parse_hmmer", &args, false),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown search result builtin '{name}'"),
            None,
        )),
    }
}

/// What is wrong with a file, and where.
type Parsed<T> = std::result::Result<T, String>;

/// The lines of the file or text given, and what messages call it.
fn source(args: &[Value], func: &str, from_file: bool) -> Result<(TextLines, String)> {
    if from_file {
        let path = str_arg(args, 0, func, "path")?;
        Ok((TextLines::open(path, func)?, format!("{path}, ")))
    } else {
        let text = str_arg(args, 0, func, "text")?;
        Ok((TextLines::of(text.to_string()), String::new()))
    }
}

/// Lines with their numbers, for messages.
struct Numbered {
    lines: TextLines,
    number: usize,
}

impl Numbered {
    fn next(&mut self) -> Parsed<Option<String>> {
        self.number += 1;
        match self.lines.next() {
            None => Ok(None),
            Some(Ok(line)) => Ok(Some(line)),
            Some(Err(error)) => Err(format!("line {}: {error}", self.number)),
        }
    }

    fn error(&self, message: impl std::fmt::Display) -> String {
        format!("line {}: {message}", self.number)
    }
}

/// A number as these programs print them; not `inf` or `nan`, which Rust
/// would take too.
fn float(text: &str) -> Option<f64> {
    text.parse().ok().filter(|x: &f64| x.is_finite())
}

// ── BLAST ────────────────────────────────────────────────────────────

/// What a tabular column holds.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Float,
    Text,
}

/// The columns `-outfmt 6` and `7` can have: the name used to ask for one,
/// how `# Fields:` in outfmt 7 calls it, and what it holds (BLAST+ manual,
/// "Options for the command-line applications"; `blastp -help`).
const BLAST_COLUMNS: &[(&str, &str, Kind)] = &[
    ("qseqid", "query id", Kind::Text),
    ("qgi", "query gi", Kind::Text),
    ("qacc", "query acc.", Kind::Text),
    ("qaccver", "query acc.ver", Kind::Text),
    ("qlen", "query length", Kind::Int),
    ("sseqid", "subject id", Kind::Text),
    ("sallseqid", "subject ids", Kind::Text),
    ("sgi", "subject gi", Kind::Text),
    ("sallgi", "subject gis", Kind::Text),
    ("sacc", "subject acc.", Kind::Text),
    ("saccver", "subject acc.ver", Kind::Text),
    ("sallacc", "subject accs.", Kind::Text),
    ("slen", "subject length", Kind::Int),
    ("qstart", "q. start", Kind::Int),
    ("qend", "q. end", Kind::Int),
    ("sstart", "s. start", Kind::Int),
    ("send", "s. end", Kind::Int),
    ("qseq", "query seq", Kind::Text),
    ("sseq", "subject seq", Kind::Text),
    ("evalue", "evalue", Kind::Float),
    ("bitscore", "bit score", Kind::Float),
    ("score", "score", Kind::Int),
    ("length", "alignment length", Kind::Int),
    ("pident", "% identity", Kind::Float),
    ("nident", "identical", Kind::Int),
    ("mismatch", "mismatches", Kind::Int),
    ("positive", "positives", Kind::Int),
    ("gapopen", "gap opens", Kind::Int),
    ("gaps", "gaps", Kind::Int),
    ("ppos", "% positives", Kind::Float),
    ("frames", "query/sbjct frames", Kind::Text),
    ("qframe", "query frame", Kind::Int),
    ("sframe", "sbjct frame", Kind::Int),
    ("btop", "BTOP", Kind::Text),
    ("staxid", "subject tax id", Kind::Text),
    ("ssciname", "subject sci name", Kind::Text),
    ("scomname", "subject com name", Kind::Text),
    ("sblastname", "subject blast name", Kind::Text),
    ("sskingdom", "subject super kingdom", Kind::Text),
    ("staxids", "subject tax ids", Kind::Text),
    ("sscinames", "subject sci names", Kind::Text),
    ("scomnames", "subject com names", Kind::Text),
    ("sblastnames", "subject blast names", Kind::Text),
    ("sskingdoms", "subject super kingdoms", Kind::Text),
    ("stitle", "subject title", Kind::Text),
    ("salltitles", "subject titles", Kind::Text),
    ("sstrand", "subject strand", Kind::Text),
    ("qcovs", "% query coverage per subject", Kind::Float),
    ("qcovhsp", "% query coverage per hsp", Kind::Float),
    ("qcovus", "% query coverage per uniq subject", Kind::Float),
    // As older versions head them.
    ("qcovs", "% subject coverage", Kind::Float),
    ("qcovhsp", "% hsp coverage", Kind::Float),
];

/// What BLAST writes when no columns are asked for, also called `std`.
const STANDARD: [&str; 12] = [
    "qseqid", "sseqid", "pident", "length", "mismatch", "gapopen", "qstart", "qend", "sstart",
    "send", "evalue", "bitscore",
];

/// What the XML layouts hold besides the standard columns.
const XML_EXTRA: [&str; 14] = [
    "qlen", "slen", "score", "nident", "positive", "gaps", "qframe", "sframe", "qseq", "sseq",
    "midline", "sacc", "stitle", "qtitle",
];

fn kind_of(column: &str) -> Kind {
    BLAST_COLUMNS
        .iter()
        .find(|(name, _, _)| *name == column)
        .map_or(Kind::Text, |(_, _, kind)| *kind)
}

/// read_blast(path, {columns, no_hits}), parse_blast(text, ...).
fn builtin_blast_results(func: &str, args: &[Value], from_file: bool) -> Result<Value> {
    let opts = options_arg(args, 1, func, &["columns", "no_hits"])?;
    let columns = columns_option(&opts, func)?;
    let no_hits = bool_option(&opts, "no_hits", func)?.unwrap_or(false);
    let (lines, place) = source(args, func, from_file)?;
    let mut warnings = Vec::new();
    let table = blast_table(lines, columns, no_hits, &mut warnings);
    for warning in warnings {
        bl_core::warnings::warn_once(&format!("{func}(): {place}{warning}"));
    }
    table
        .map(Value::Table)
        .map_err(|reason| bad_file(func, format!("{place}{reason}")))
}

/// The `columns` option: what was given to `-outfmt`, as a List or as the
/// string itself, where `std` stands for the usual twelve.
fn columns_option(opts: &RecordMap, func: &str) -> Result<Option<Vec<String>>> {
    let words: Vec<String> = match opts.get("columns") {
        None | Some(Value::Nil) => return Ok(None),
        Some(Value::Str(text)) => text.split_whitespace().map(String::from).collect(),
        Some(Value::List(items)) => items
            .iter()
            .map(|item| match item {
                Value::Str(name) => Ok(name.clone()),
                other => Err(type_error(
                    func,
                    format!("columns must be names, but hold {}", other.type_of()),
                )),
            })
            .collect::<Result<_>>()?,
        Some(other) => {
            return Err(type_error(
                func,
                format!("columns must be a List or Str, got {}", other.type_of()),
            ))
        }
    };
    let mut names: Vec<String> = Vec::new();
    for (i, word) in words.iter().enumerate() {
        match word.as_str() {
            "6" | "7" if i == 0 => {}
            "std" => names.extend(STANDARD.map(String::from)),
            _ => names.push(word.clone()),
        }
    }
    if names.is_empty() {
        names.extend(STANDARD.map(String::from));
    }
    for (i, name) in names.iter().enumerate() {
        if names[..i].contains(name) {
            return Err(type_error(func, format!("columns names {name} twice")));
        }
    }
    Ok(Some(names))
}

fn blast_table(
    mut lines: TextLines,
    columns: Option<Vec<String>>,
    no_hits: bool,
    warnings: &mut Vec<String>,
) -> Parsed<Table> {
    // XML and tables are told apart by the first line that is not blank.
    let mut blank = 0;
    let first = loop {
        match lines.next() {
            None => {
                let names = columns.unwrap_or_else(|| STANDARD.map(String::from).to_vec());
                return Ok(Table::new(names, Vec::new()));
            }
            Some(Err(error)) => return Err(format!("line {}: {error}", blank + 1)),
            Some(Ok(line)) if line.trim().is_empty() => blank += 1,
            // NCBI's website puts a status comment before a table.
            Some(Ok(line)) if line.trim() == "<p><!--" => {
                blank += 1;
                for line in lines.by_ref() {
                    blank += 1;
                    if line.is_ok_and(|line| line.trim() == "<PRE>") {
                        break;
                    }
                }
            }
            Some(Ok(line)) => break line,
        }
    };
    let start = first.trim_start_matches('\u{feff}').trim_start();
    if start.starts_with("<?xml") || start.starts_with("<Blast") || start.starts_with("<!DOCTYPE B")
    {
        if columns.is_some() {
            warnings.push("the columns option is for tables; BLAST XML has its own".into());
        }
        let mut text = format!("{}{start}\n", "\n".repeat(blank));
        for line in lines {
            text.push_str(&line.map_err(|error| error.to_string())?);
            text.push('\n');
        }
        return blast_xml(&text, no_hits);
    }
    if start.starts_with('<') {
        return Err(format!(
            "line {}: this is a web page, not BLAST results; download them as XML or as a hit \
             table (text)",
            blank + 1
        ));
    }
    if start.starts_with("BLAST") || start.starts_with("TBLAST") {
        return Err(format!(
            "line {}: this is BLAST's report for reading by eye; run it with -outfmt 5, 6 or 7, \
             or convert a saved search with blast_formatter",
            blank + 1
        ));
    }
    blast_tabular(first, blank + 1, lines, columns, no_hits, warnings)
}

// Tables (-outfmt 6 and 7)

/// The columns a `# Fields:` line names.
fn named_fields(fields: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for field in fields.split(", ") {
        let field = field.trim();
        let known = BLAST_COLUMNS
            .iter()
            .filter(|(_, long, _)| *long == field)
            .map(|(name, _, _)| name.to_string())
            .find(|name| !names.contains(name));
        let mut name = known.unwrap_or_else(|| field.to_string());
        while names.contains(&name) {
            name.push('_');
        }
        names.push(name);
    }
    // The usual twelve are headed "query acc.ver" and "subject acc.ver"; they
    // keep the names the same columns have in outfmt 6.
    for (accession, id) in [("qaccver", "qseqid"), ("saccver", "sseqid")] {
        if !names.iter().any(|n| n == id) {
            if let Some(name) = names.iter_mut().find(|n| *n == accession) {
                *name = id.into();
            }
        }
    }
    names
}

/// The state between two `# BLASTP ...` headings of outfmt 7.
#[derive(Default)]
struct Search {
    query: String,
    iteration: Option<i64>,
    /// What `# N hits found` promised, and the line it is on.
    promised: Option<(usize, usize)>,
    rows: usize,
}

impl Search {
    /// Warns when hits are missing, as from a file cut short.
    fn finish(&self, warnings: &mut Vec<String>) {
        if let Some((hits, line)) = self.promised {
            if hits != self.rows {
                warnings.push(format!(
                    "line {line}: '# {hits} hits found' for {}, but {} rows follow",
                    self.query, self.rows
                ));
            }
        }
    }
}

fn blast_tabular(
    first: String,
    number: usize,
    lines: TextLines,
    given: Option<Vec<String>>,
    no_hits: bool,
    warnings: &mut Vec<String>,
) -> Parsed<Table> {
    let mut lines = Numbered { lines, number };
    let mut columns = given.clone();
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut iterations: Vec<Value> = Vec::new();
    let mut search = Search::default();
    let mut next = Some(first);
    while let Some(line) = next {
        if let Some(comment) = line.strip_prefix('#') {
            let comment = comment.trim();
            if let Some((key, value)) = comment.split_once(": ") {
                match key {
                    "Query" => {
                        let id = value.split_whitespace().next().unwrap_or_default();
                        search.query = id.to_string();
                    }
                    "Iteration" => {
                        // PSI-BLAST's round; the website writes 0 for the rest.
                        search.iteration = value.trim().parse().ok().filter(|n| *n > 0);
                    }
                    "Fields" if given.is_none() => {
                        let named = named_fields(value);
                        match &columns {
                            Some(known) if *known != named && !rows.is_empty() => {
                                return Err(lines.error(
                                    "the fields are not those of the searches before it; read \
                                     the two separately",
                                ))
                            }
                            _ => columns = Some(named),
                        }
                    }
                    _ => {}
                }
            } else if let Some(hits) = comment
                .strip_suffix(" hits found")
                .and_then(|n| n.trim().parse::<usize>().ok())
            {
                search.promised = Some((hits, lines.number));
                if hits == 0 && no_hits {
                    let columns = columns.get_or_insert_with(|| STANDARD.map(String::from).into());
                    rows.push(no_hit_row(columns, &search.query));
                    iterations.push(search.iteration.map_or(Value::Nil, Value::Int));
                }
            } else if !comment.contains(' ') || comment.contains("BLAST") {
                // "# BLASTP 2.16.0+" starts the next search.
                search.finish(warnings);
                search = Search::default();
            }
        } else if !line.trim().is_empty()
            && !line.starts_with("Search has CONVERGED")
            // The website's end of a table.
            && line.trim() != "</PRE>"
        {
            let columns = columns.get_or_insert_with(|| STANDARD.map(String::from).into());
            rows.push(blast_row(&line, columns, &lines)?);
            iterations.push(search.iteration.map_or(Value::Nil, Value::Int));
            search.rows += 1;
        }
        next = lines.next()?;
    }
    search.finish(warnings);
    let mut columns = columns.unwrap_or_else(|| STANDARD.map(String::from).to_vec());
    if iterations.iter().any(|i| !matches!(i, Value::Nil)) {
        columns.push("iteration".into());
        for (row, iteration) in rows.iter_mut().zip(iterations) {
            row.push(iteration);
        }
    }
    Ok(Table::new(columns, rows))
}

/// A query nothing was found for: its name and no more.
fn no_hit_row(columns: &[String], query: &str) -> Vec<Value> {
    columns
        .iter()
        .map(|column| match column.as_str() {
            "qseqid" | "qacc" | "qaccver" => Value::Str(query.to_string()),
            _ => Value::Nil,
        })
        .collect()
}

fn blast_row(line: &str, columns: &[String], at: &Numbered) -> Parsed<Vec<Value>> {
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() != columns.len() {
        return Err(at.error(match fields.len() {
            1 => "no tabs in the line; BLAST tables (-outfmt 6 and 7) have their fields \
                  separated by tabs"
                .to_string(),
            n => format!(
                "{n} fields, not {}; give the columns asked of -outfmt as \
                 {{columns: \"qseqid sseqid ...\"}}",
                columns.len()
            ),
        }));
    }
    columns
        .iter()
        .zip(fields)
        .map(|(column, field)| blast_value(column, field.trim()).map_err(|e| at.error(e)))
        .collect()
}

/// One field as its column's type. BLAST writes N/A for what it does not
/// know.
fn blast_value(column: &str, field: &str) -> Parsed<Value> {
    let number = match kind_of(column) {
        _ if field == "N/A" => Some(Value::Nil),
        Kind::Text => Some(Value::Str(field.to_string())),
        Kind::Int => field.parse().ok().map(Value::Int),
        Kind::Float => float(field).map(Value::Float),
    };
    number.ok_or_else(|| {
        format!("{column} should be a number, got '{field}'; if the columns are others, name them")
    })
}

// XML (-outfmt 5, and 14 and 16)

/// The elements open around the one being read, and what they have said.
#[derive(Default)]
struct XmlSearch {
    stack: Vec<String>,
    text: String,
    /// The file's one query, in the old layout that names it only there.
    outer: RecordMap,
    query: RecordMap,
    hit: RecordMap,
    hsp: RecordMap,
    iteration: Option<i64>,
    psiblast: bool,
    found: bool,
    rows: Vec<(Vec<Value>, Option<i64>)>,
    seen: bool,
}

fn blast_xml(text: &str, no_hits: bool) -> Parsed<Table> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut state = XmlSearch::default();
    let line = |at: u64| {
        let end = text.len().min(at as usize);
        text.as_bytes()[..end]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1
    };
    loop {
        let event = reader
            .read_event()
            .map_err(|error| format!("line {}: {error}", line(reader.error_position())))?;
        let here = reader.buffer_position();
        let result = match event {
            Event::Start(e) => {
                let name = e.local_name();
                let name: &str = name.as_ref();
                state.open(name)
            }
            Event::End(_) => state.close(no_hits),
            Event::Empty(_) => Ok(()),
            Event::Text(t) => {
                state.text.push_str(&t.into_inner());
                Ok(())
            }
            Event::CData(t) => {
                state.text.push_str(&t.into_inner());
                Ok(())
            }
            Event::GeneralRef(entity) => {
                let entity = format!("&{};", &*entity.into_inner());
                quick_xml::escape::unescape(&entity)
                    .map(|plain| state.text.push_str(&plain))
                    .map_err(|error| error.to_string())
            }
            Event::Eof => break,
            _ => Ok(()),
        };
        result.map_err(|reason| format!("line {}: {reason}", line(here)))?;
        // The website appends a status comment in a web page's paragraph.
        let rest = &text.as_bytes()[here as usize..];
        if state.seen && state.stack.is_empty() && rest.trim_ascii_start().starts_with(b"<p>") {
            break;
        }
    }
    if let Some(inner) = state.stack.last() {
        return Err(format!(
            "line {}: the file ends inside <{inner}>; it was cut short",
            text.lines().count()
        ));
    }
    if !state.seen {
        return Err("line 1: this XML is not BLAST's".into());
    }
    let mut columns: Vec<String> = STANDARD
        .iter()
        .chain(&XML_EXTRA)
        .map(|c| c.to_string())
        .collect();
    if state.psiblast {
        columns.push("iteration".into());
    }
    let rows = state.rows.into_iter().map(|(mut row, iteration)| {
        if state.psiblast {
            row.push(iteration.map_or(Value::Nil, Value::Int));
        }
        row
    });
    Ok(Table::new(columns, rows.collect()))
}

/// Text of a field collected from the XML.
fn said<'a>(fields: &'a RecordMap, key: &str) -> Option<&'a str> {
    match fields.get(key) {
        Some(Value::Str(text)) => Some(text),
        _ => None,
    }
}

impl XmlSearch {
    fn open(&mut self, name: &str) -> Parsed<()> {
        if self.stack.is_empty() {
            match name {
                "BlastOutput" | "BlastXML2" | "BlastOutput2" => self.seen = true,
                _ if self.seen => {}
                _ => {
                    return Err(format!(
                        "the XML starts with <{name}>, so it is not BLAST's"
                    ))
                }
            }
        }
        match name {
            "BlastOutput" => self.outer.clear(),
            "Iteration" | "Search" => {
                self.query.clear();
                self.found = false;
            }
            "Hit" => self.hit.clear(),
            "Hsp" => self.hsp.clear(),
            _ => {}
        }
        self.text.clear();
        self.stack.push(name.to_string());
        Ok(())
    }

    /// The end of an element. Both layouts come out the same here: the old
    /// one writes `<Hsp_evalue>` inside `<Hsp>`, the new one `<evalue>`.
    fn close(&mut self, no_hits: bool) -> Parsed<()> {
        let name = self.stack.pop().unwrap_or_default();
        let mut text = std::mem::take(&mut self.text);
        // The spaces at either end of a midline are part of it.
        if !name.ends_with("midline") {
            text = text.trim().to_string();
        }
        let parent = self.stack.last().map(String::as_str).unwrap_or_default();
        let field = name
            .strip_prefix(parent)
            .and_then(|rest| rest.strip_prefix('_'))
            .unwrap_or(&name);
        match (parent, field) {
            ("BlastOutput", "program") | ("Report", "program") => {
                self.psiblast = text == "psiblast";
            }
            ("BlastOutput", "query-ID" | "query-def" | "query-len") => {
                self.outer.insert(field.into(), Value::Str(text));
            }
            ("Iteration", "iter-num") => self.iteration = text.parse().ok(),
            ("Iteration", "query-ID" | "query-def" | "query-len") => {
                self.query.insert(field.into(), Value::Str(text));
            }
            ("Search", "query-id") => {
                self.query.insert("query-ID".into(), Value::Str(text));
            }
            ("Search", "query-title") => {
                self.query.insert("query-def".into(), Value::Str(text));
            }
            ("Search", "query-len") => {
                self.query.insert(field.into(), Value::Str(text));
            }
            ("Hit", "id" | "def" | "accession" | "len") => {
                self.hit.insert(field.into(), Value::Str(text));
            }
            // Identical sequences share a hit; it goes by the first.
            ("HitDescr", "id" | "title" | "accession") => {
                let key = if field == "title" { "def" } else { field };
                if !self.hit.contains_key(key) {
                    self.hit.insert(key.into(), Value::Str(text));
                }
            }
            ("Hsp", _) => {
                self.hsp.insert(field.into(), Value::Str(text));
            }
            _ => {}
        }
        match name.as_str() {
            "Hsp" => {
                let row = self.row()?;
                self.rows.push((row, self.iteration));
                self.found = true;
            }
            "Iteration" | "Search" if no_hits && !self.found && !self.query.is_empty() => {
                let (id, title, length) = self.query_names()?;
                let mut row = vec![Value::Nil; STANDARD.len() + XML_EXTRA.len()];
                row[0] = id;
                row[STANDARD.len()] = length;
                row[STANDARD.len() + XML_EXTRA.len() - 1] = title;
                self.rows.push((row, self.iteration));
                // An <Iteration> may stand around this <Search>.
                self.found = true;
            }
            _ => {}
        }
        Ok(())
    }

    /// The query's id, title and length.
    fn query_names(&self) -> Parsed<(Value, Value, Value)> {
        let get = |key: &str| said(&self.query, key).or_else(|| said(&self.outer, key));
        let id = get("query-ID").unwrap_or_default();
        let title = get("query-def").unwrap_or_default();
        let (id, title) = given_name(id, title, &["Query_", "lcl|Query_"]);
        let length = match get("query-len") {
            None => Value::Nil,
            Some(text) => Value::Int(
                text.parse()
                    .map_err(|_| format!("the query's length is '{text}'"))?,
            ),
        };
        Ok((text_or_nil(id), text_or_nil(title), length))
    }

    /// The table row of the Hsp just read.
    fn row(&self) -> Parsed<Vec<Value>> {
        let hsp = |key: &str| said(&self.hsp, key).filter(|text| !text.is_empty());
        let need = |key: &str| hsp(key).ok_or_else(|| format!("this Hsp has no {key}"));
        let bad = |key: &str, text: &str| format!("the Hsp's {key} is '{text}', not a number");
        let int = |key: &str| -> Parsed<i64> {
            let text = need(key)?;
            text.parse().map_err(|_| bad(key, text))
        };
        let number = |key: &str| -> Parsed<f64> {
            let text = need(key)?;
            float(text).ok_or_else(|| bad(key, text))
        };
        let maybe = |key: &str| -> Parsed<Value> {
            match hsp(key) {
                None => Ok(Value::Nil),
                Some(_) => int(key).map(Value::Int),
            }
        };
        // The new layout gives nucleotides a strand instead of a frame.
        let frame = |frame: &str, strand: &str| -> Parsed<Value> {
            match hsp(strand) {
                Some("Plus") => Ok(Value::Int(1)),
                Some("Minus") => Ok(Value::Int(-1)),
                _ => maybe(frame),
            }
        };

        let (qseqid, qtitle, qlen) = self.query_names()?;
        let hit = |key: &str| said(&self.hit, key).unwrap_or_default();
        let (sseqid, stitle) = given_name(
            hit("id"),
            // Identical sequences are listed one after the other.
            hit("def").split(" >").next().unwrap_or_default(),
            &["gnl|BL_ORD_ID|"],
        );
        // The accession of a database without ids is only a running number.
        let sacc = match hit("accession") {
            a if hit("id").ends_with(&format!("BL_ORD_ID|{a}")) => "",
            a => a,
        };
        let slen = match hit("len") {
            "" => Value::Nil,
            text => Value::Int(
                text.parse()
                    .map_err(|_| format!("the hit's length is '{text}'"))?,
            ),
        };
        let (qseq, sseq) = (need("qseq")?, need("hseq")?);
        let length = int("align-len")?;
        if qseq.chars().count() as i64 != length || sseq.chars().count() as i64 != length {
            return Err(format!(
                "the aligned sequences do not have the {length} letters of align-len"
            ));
        }
        let identity = int("identity")?;
        // Older versions leave these out when they are 0.
        let gaps = match hsp("gaps") {
            None => 0,
            Some(_) => int("gaps")?,
        };
        let runs = |aligned: &str| {
            let aligned = aligned.as_bytes();
            let opens = |i: &usize| aligned[*i] == b'-' && (*i == 0 || aligned[*i - 1] != b'-');
            (0..aligned.len()).filter(opens).count() as i64
        };
        Ok(vec![
            qseqid,
            text_or_nil(sseqid),
            Value::Float(100.0 * identity as f64 / length.max(1) as f64),
            Value::Int(length),
            Value::Int(length - identity - gaps),
            Value::Int(runs(qseq) + runs(sseq)),
            Value::Int(int("query-from")?),
            Value::Int(int("query-to")?),
            Value::Int(int("hit-from")?),
            Value::Int(int("hit-to")?),
            Value::Float(number("evalue")?),
            Value::Float(number("bit-score")?),
            qlen,
            slen,
            Value::Int(int("score")?),
            Value::Int(identity),
            maybe("positive")?,
            Value::Int(gaps),
            frame("query-frame", "query-strand")?,
            frame("hit-frame", "hit-strand")?,
            Value::Str(qseq.to_string()),
            Value::Str(sseq.to_string()),
            said(&self.hsp, "midline").map_or(Value::Nil, |m| Value::Str(m.to_string())),
            text_or_nil(sacc),
            text_or_nil(stitle),
            qtitle,
        ])
    }
}

fn text_or_nil(text: &str) -> Value {
    match text {
        "" => Value::Nil,
        text => Value::Str(text.to_string()),
    }
}

/// The id and title of a sequence. Where BLAST made the id up, the real one
/// is the first word of the title, which is also what its tables show.
fn given_name<'a>(id: &'a str, title: &'a str, made_up: &[&str]) -> (&'a str, &'a str) {
    let number = made_up.iter().find_map(|prefix| id.strip_prefix(prefix));
    let made_up = number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !made_up || title.is_empty() || title == "No definition line" {
        return (id, title);
    }
    match title.split_once(char::is_whitespace) {
        Some((name, rest)) => (name, rest.trim_start()),
        None => (title, ""),
    }
}

// ── HMMER ────────────────────────────────────────────────────────────

/// The columns of `--tblout`, in order (HMMER guide, "The target hits
/// table"), then the description.
const TBLOUT: &[(&str, Kind)] = &[
    ("target", Kind::Text),
    ("target_acc", Kind::Text),
    ("query", Kind::Text),
    ("query_acc", Kind::Text),
    ("evalue", Kind::Float),
    ("bitscore", Kind::Float),
    ("bias", Kind::Float),
    ("best_evalue", Kind::Float),
    ("best_bitscore", Kind::Float),
    ("best_bias", Kind::Float),
    ("exp", Kind::Float),
    ("reg", Kind::Int),
    ("clu", Kind::Int),
    ("ov", Kind::Int),
    ("env", Kind::Int),
    ("dom", Kind::Int),
    ("rep", Kind::Int),
    ("inc", Kind::Int),
];

/// The columns of `--domtblout` (HMMER guide, "The domain hits table").
const DOMTBLOUT: &[(&str, Kind)] = &[
    ("target", Kind::Text),
    ("target_acc", Kind::Text),
    ("target_len", Kind::Int),
    ("query", Kind::Text),
    ("query_acc", Kind::Text),
    ("query_len", Kind::Int),
    ("evalue", Kind::Float),
    ("bitscore", Kind::Float),
    ("bias", Kind::Float),
    ("domain", Kind::Int),
    ("n_domains", Kind::Int),
    ("c_evalue", Kind::Float),
    ("i_evalue", Kind::Float),
    ("domain_bitscore", Kind::Float),
    ("domain_bias", Kind::Float),
    ("hmm_start", Kind::Int),
    ("hmm_end", Kind::Int),
    ("ali_start", Kind::Int),
    ("ali_end", Kind::Int),
    ("env_start", Kind::Int),
    ("env_end", Kind::Int),
    ("acc", Kind::Float),
];

/// read_hmmer(path), parse_hmmer(text) — the two tables told apart by their
/// heading.
fn builtin_hmmer_results(func: &str, args: &[Value], from_file: bool) -> Result<Value> {
    let (lines, place) = source(args, func, from_file)?;
    hmmer_table(lines)
        .map(Value::Table)
        .map_err(|reason| bad_file(func, format!("{place}{reason}")))
}

fn hmmer_table(lines: TextLines) -> Parsed<Table> {
    let mut lines = Numbered { lines, number: 0 };
    let mut layout: Option<&[(&str, Kind)]> = None;
    let mut rows = Vec::new();
    while let Some(line) = lines.next()? {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            let words: Vec<&str> = comment.split_whitespace().collect();
            if words.starts_with(&["target", "name"]) {
                let heading = match () {
                    _ if words.contains(&"hmmfrom") => {
                        return Err(lines.error(
                            "this table is from nhmmer, whose columns are others; read_hmmer() \
                             reads those of hmmsearch, hmmscan, phmmer and jackhmmer",
                        ))
                    }
                    _ if words.contains(&"mdl") => {
                        return Err(lines
                            .error("this table is from Infernal (cmsearch or cmscan), not HMMER"))
                    }
                    _ if words.contains(&"tlen") => DOMTBLOUT,
                    _ => TBLOUT,
                };
                if layout.is_some_and(|known| known.len() != heading.len()) {
                    return Err(lines.error(
                        "a second kind of table starts here; read --tblout and --domtblout \
                         files separately",
                    ));
                }
                layout = Some(heading);
            }
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        // Without a heading, the sixth field tells: a query length is whole,
        // a score has a decimal.
        let layout = *layout.get_or_insert_with(|| {
            let whole = |text: &&str| text.bytes().all(|b| b.is_ascii_digit());
            if words.get(5).is_some_and(whole) {
                DOMTBLOUT
            } else {
                TBLOUT
            }
        });
        if words.len() < layout.len() {
            return Err(lines.error(format!(
                "{} fields, not the {} of a HMMER {} line",
                words.len(),
                layout.len(),
                if layout.len() == TBLOUT.len() {
                    "--tblout"
                } else {
                    "--domtblout"
                }
            )));
        }
        let mut row = Vec::with_capacity(layout.len() + 1);
        for ((column, kind), word) in layout.iter().zip(&words) {
            let value = match kind {
                Kind::Text if *word == "-" => Some(Value::Nil),
                Kind::Text => Some(Value::Str(word.to_string())),
                Kind::Int => word.parse().ok().map(Value::Int),
                Kind::Float => float(word).map(Value::Float),
            };
            row.push(value.ok_or_else(|| {
                lines.error(format!("{column} should be a number, got '{word}'"))
            })?);
        }
        row.push(match description(&line, layout.len()) {
            "" | "-" => Value::Nil,
            text => Value::Str(text.to_string()),
        });
        rows.push(row);
    }
    let columns = layout
        .unwrap_or(TBLOUT)
        .iter()
        .map(|(name, _)| *name)
        .chain(["description"])
        .map(String::from);
    Ok(Table::new(columns.collect(), rows))
}

/// What follows the first `fields` words, its own spacing kept.
fn description(line: &str, fields: usize) -> &str {
    let mut rest = line.trim_start();
    for _ in 0..fields {
        rest = match rest.find(char::is_whitespace) {
            Some(end) => rest[end..].trim_start(),
            None => "",
        };
    }
    rest.trim_end()
}
