use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, StreamValue, Table, Value};
use std::io::BufRead;
use std::sync::Arc;

// Hook for fetching URL content (used by WASM to load CSV from same-origin HTTP).
// Set via `set_fetch_hook()` from the WASM bridge.
thread_local! {
    static FETCH_HOOK: std::cell::RefCell<Option<Arc<dyn Fn(&str) -> std::result::Result<String, String>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Set the fetch hook (called from br-wasm to enable HTTP CSV loading).
pub fn set_fetch_hook(hook: Option<Arc<dyn Fn(&str) -> std::result::Result<String, String>>>) {
    FETCH_HOOK.with(|h| *h.borrow_mut() = hook);
}

pub fn try_fetch_url(url: &str) -> Option<std::result::Result<String, String>> {
    FETCH_HOOK.with(|h| {
        let hook = h.borrow();
        hook.as_ref().map(|f| f(url))
    })
}

/// Fetch a URL as text: through the browser's hook when one is installed,
/// directly otherwise. `None` only where neither exists (a build with no
/// network of its own and no hook).
///
/// `try_fetch_url` alone is not enough for a builtin that needs the web: the
/// hook exists only in the browser, so a caller that stops there works in the
/// Workbench and reports "no fetch hook available" in the CLI.
pub fn fetch_url_text(url: &str) -> Option<std::result::Result<String, String>> {
    if let Some(result) = try_fetch_url(url) {
        return Some(result);
    }
    #[cfg(feature = "native")]
    {
        Some(
            crate::http::shared_agent()
                .get(url)
                .call()
                .map_err(|e| e.to_string())
                .and_then(|response| response.into_string().map_err(|e| e.to_string())),
        )
    }
    #[cfg(not(feature = "native"))]
    {
        None
    }
}

pub fn csv_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("csv", Arity::Range(1, 2)),
        ("read_csv", Arity::Range(1, 2)),
        ("tsv", Arity::Range(1, 2)),
        ("read_tsv", Arity::Range(1, 2)),
        ("write_csv", Arity::Range(2, 3)),
        ("write_tsv", Arity::Exact(2)),
    ]
}

pub fn is_csv_builtin(name: &str) -> bool {
    matches!(
        name,
        "csv" | "read_csv" | "tsv" | "read_tsv" | "write_csv" | "write_tsv"
    )
}

pub fn call_csv_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        // `csv` and `tsv` are aliases (aliases.rs): the same function, so a
        // fix to one reaches the other. They had drifted: only `csv` streamed,
        // only `read_csv` read URLs and the browser's in-memory files.
        "csv" | "read_csv" => builtin_read_csv(name, args),
        "tsv" | "read_tsv" => builtin_read_tsv(name, args),
        "write_csv" => builtin_write_csv(args),
        "write_tsv" => builtin_write_tsv(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown csv builtin '{name}'"),
            None,
        )),
    }
}

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

/// A CSV or TSV file open for reading, decompressed if its name ends in `.gz`.
/// Without a file system, the file comes from the program around this one.
#[cfg(not(feature = "native"))]
fn open_delimited(path: &str) -> Result<Box<dyn BufRead + Send>> {
    crate::bio_wasm::open_source(path, "csv")
}

#[cfg(feature = "native")]
fn open_delimited(path: &str) -> Result<Box<dyn BufRead + Send>> {
    let file = std::fs::File::open(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("csv: cannot open '{path}': {e}"),
            None,
        )
    })?;
    if path.ends_with(".gz") || path.ends_with(".bgz") {
        return Ok(Box::new(std::io::BufReader::with_capacity(
            128 * 1024,
            flate2::read::MultiGzDecoder::new(file),
        )));
    }
    Ok(Box::new(std::io::BufReader::with_capacity(
        128 * 1024,
        file,
    )))
}

/// Splits a row into its fields. A quote opens a quoted field only where the
/// field starts, so the one in `5" end` is a character like any other. A
/// quoted field may hold the separator, `""` for a quote, and line breaks.
#[derive(Default)]
struct Fields {
    done: Vec<String>,
    current: String,
    quoted: bool,
}

impl Fields {
    /// Takes in one line of the file. `true` when the row ends with it, and
    /// `false` when a quoted field goes on to the next.
    fn add(&mut self, line: &str, sep: char) -> bool {
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if self.quoted {
                if c != '"' {
                    self.current.push(c);
                } else if chars.peek() == Some(&'"') {
                    chars.next();
                    self.current.push('"');
                } else {
                    self.quoted = false;
                }
            } else if c == '"' && self.current.trim().is_empty() {
                self.current.clear();
                self.quoted = true;
            } else if c == sep {
                self.done.push(std::mem::take(&mut self.current));
            } else {
                self.current.push(c);
            }
        }
        if self.quoted {
            self.current.push('\n');
            return false;
        }
        self.done.push(std::mem::take(&mut self.current));
        true
    }
}

/// How a file is written: what `read_csv`'s options say.
#[derive(Clone)]
struct Layout {
    sep: char,
    header: bool,
    /// What a line that is a comment starts with.
    comment: Option<String>,
    /// Lines before the header, or before the rows of a file without one.
    skip: usize,
}

/// The rows of a CSV or TSV, for the table and the stream alike.
struct CsvReader {
    reader: Box<dyn BufRead + Send>,
    /// Where the rows are from, for errors.
    source: String,
    layout: Layout,
    columns: Vec<String>,
    line: String,
    number: usize,
    /// The first row, read to learn how many columns there are.
    first: Option<(usize, Vec<String>)>,
}

impl CsvReader {
    fn new(reader: Box<dyn BufRead + Send>, source: &str, layout: &Layout) -> Result<Self> {
        let mut csv = Self {
            reader,
            source: source.to_string(),
            layout: layout.clone(),
            columns: Vec::new(),
            line: String::new(),
            number: 0,
            first: None,
        };
        for _ in 0..layout.skip {
            if !csv.next_line()? {
                break;
            }
        }
        let header = csv.fields()?;
        if !layout.header {
            let columns = header.as_ref().map_or(0, |(_, fields)| fields.len());
            csv.columns = (1..=columns).map(|i| format!("col{i}")).collect();
            csv.first = header;
            return Ok(csv);
        }
        csv.columns = header.map(|(_, names)| names).unwrap_or_default();
        csv.first = csv.fields()?;
        // R writes a table's row names without a name for their column. R and
        // pandas read such a file this way too.
        let values = csv.first.as_ref().map_or(0, |(_, fields)| fields.len());
        let comment = csv.columns.first().is_some_and(|c| c.starts_with('#'));
        if !csv.columns.is_empty() && !comment && values == csv.columns.len() + 1 {
            let named = csv
                .first
                .as_ref()
                .is_some_and(|(_, f)| !f[values - 1].is_empty());
            if named {
                csv.columns.insert(0, "row_names".to_string());
            }
        }
        Ok(csv)
    }

    fn error(&self, line: usize, why: impl std::fmt::Display) -> BioLangError {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("csv: '{}', line {line}: {why}", self.source),
            None,
        )
    }

    /// Reads the next line into `self.line`, without its end. `false` at the
    /// end of the file.
    fn next_line(&mut self) -> Result<bool> {
        self.line.clear();
        self.number += 1;
        match self.reader.read_line(&mut self.line) {
            Ok(0) => return Ok(false),
            Ok(_) => {}
            Err(error) => {
                let why = bl_core::line_reader::unreadable(&error);
                return Err(self.error(self.number, why));
            }
        }
        if self.number == 1 && self.line.starts_with('\u{feff}') {
            self.line.drain(..'\u{feff}'.len_utf8());
        }
        let length = self.line.trim_end_matches(['\n', '\r']).len();
        self.line.truncate(length);
        Ok(true)
    }

    /// Reads up to the next line that is not blank. `false` at the end.
    fn next_row_line(&mut self) -> Result<bool> {
        loop {
            if !self.next_line()? {
                return Ok(false);
            }
            let comment = self.layout.comment.as_ref();
            let skip = self.line.trim().is_empty()
                || comment.is_some_and(|mark| self.line.starts_with(mark.as_str()));
            if !skip {
                return Ok(true);
            }
        }
    }

    /// The fields of the row that starts on the line just read, and that
    /// line's number.
    fn split(&mut self) -> Result<(usize, Vec<String>)> {
        let start = self.number;
        let mut fields = Fields::default();
        while !fields.add(&self.line, self.layout.sep) {
            if !self.next_line()? {
                return Err(self.error(
                    start,
                    "a value opens with a quote that is never closed. Two quotes (\"\") \
                     stand for one inside a quoted value",
                ));
            }
        }
        Ok((start, fields.done))
    }

    fn fields(&mut self) -> Result<Option<(usize, Vec<String>)>> {
        if !self.next_row_line()? {
            return Ok(None);
        }
        self.split().map(Some)
    }

    /// The next row's texts given to `make`, with the line the row starts on.
    fn next_row<T>(
        &mut self,
        make: impl FnOnce(&Self, usize, &mut dyn Iterator<Item = &str>) -> Result<T>,
    ) -> Result<Option<T>> {
        if let Some((line, fields)) = self.first.take() {
            return make(self, line, &mut fields.iter().map(String::as_str)).map(Some);
        }
        if !self.next_row_line()? {
            return Ok(None);
        }
        // Most rows have no quotes, and need no copy of their text.
        if !self.line.contains('"') {
            return make(self, self.number, &mut self.line.split(self.layout.sep)).map(Some);
        }
        let (line, fields) = self.split()?;
        make(self, line, &mut fields.iter().map(String::as_str)).map(Some)
    }

    /// A row's values, with nil for those it leaves out at its end.
    fn values(&self, line: usize, texts: &mut dyn Iterator<Item = &str>) -> Result<Vec<Value>> {
        let count = self.columns.len();
        let mut row = Vec::with_capacity(count);
        for text in texts {
            if row.len() < count {
                row.push(parse_field(text));
            } else if !text.trim().is_empty() {
                // The usual reason, in files of bioinformatics programs.
                let hint = match self.columns.first() {
                    Some(name) if name.starts_with('#') && self.layout.comment.is_none() => {
                        ". If the lines that start with # are comments, use {comment: \"#\"}"
                    }
                    _ => "",
                };
                return Err(self.error(
                    line,
                    format!("the row has more values than there are columns ({count}){hint}"),
                ));
            }
        }
        row.resize(count, Value::Nil);
        Ok(row)
    }
}

/// The whole of a CSV or TSV. `open` gives the text from its start, and may
/// be asked twice.
fn read_delimited(
    open: impl Fn() -> Result<Box<dyn BufRead + Send>>,
    source: &str,
    layout: &Layout,
) -> Result<Value> {
    let mut csv = CsvReader::new(open()?, source, layout)?;
    let mut rows: Vec<Vec<Value>> = Vec::new();
    while let Some(row) = csv.next_row(CsvReader::values)? {
        bl_core::memory::push(&mut rows, row, "the result")?;
    }

    // Each cell's type is guessed on its own, so a chromosome column holding
    // 7, 17 and X reads as two Ints and a Str. A column with text in it is a
    // text column, as R and pandas read it.
    let mixed: Vec<usize> = (0..csv.columns.len())
        .filter(|&column| {
            let cells = || rows.iter().map(|row| &row[column]);
            cells().any(|v| matches!(v, Value::Str(_)))
                && cells().any(|v| !matches!(v, Value::Str(_) | Value::Nil))
        })
        .collect();
    if !mixed.is_empty() {
        // Its numbers get back the text the file has: 007 and 1e5 are not 7
        // and 100000. Most files have none, and are read once.
        let mut csv = CsvReader::new(open()?, source, layout)?;
        for row in &mut rows {
            csv.next_row(|_, _, texts| {
                let mut at = 0;
                for &column in &mixed {
                    let text = texts.nth(column - at).unwrap_or("");
                    at = column + 1;
                    if !matches!(row[column], Value::Str(_) | Value::Nil) {
                        row[column] = Value::Str(text.trim().to_string());
                    }
                }
                Ok(())
            })?;
        }
    }
    Ok(Value::Table(Table::new(csv.columns, rows)))
}

/// Parse a field value, auto-detecting type.
fn parse_field(s: &str) -> Value {
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed == "NA"
        || trimmed == "na"
        || trimmed == "N/A"
        || trimmed == "null"
        || trimmed == "."
    {
        return Value::Nil;
    }
    if trimmed == "true" || trimmed == "TRUE" {
        return Value::Bool(true);
    }
    if trimmed == "false" || trimmed == "FALSE" {
        return Value::Bool(false);
    }
    if let Ok(i) = trimmed.parse::<i64>() {
        return Value::Int(i);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return Value::Float(f);
    }
    Value::Str(trimmed.to_string())
}

/// `read_csv`, and its alias `csv`. `name` is the one the script called, so
/// errors use it.
fn builtin_read_csv(name: &str, args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], name)?;
    let accepted = ["sep", "separator", "header", "comment", "skip", "stream"];
    let options = crate::text_files::options_arg(&args, 1, name, &accepted)?;
    let layout = layout_of(&options, path, name)?;
    // `{stream: true}` reads row by row instead of loading the file.
    if options.get("stream").is_some_and(Value::is_truthy) {
        return read_csv_stream(path, &layout);
    }

    // HTTP/HTTPS URL: use fetch hook (WASM) or ureq (native)
    if path.starts_with("http://") || path.starts_with("https://") {
        return read_csv_from_url(path, &layout);
    }

    // Without a file system, the program around this one holds the files: in
    // pieces, which can be compressed, or else as text.
    let in_pieces = crate::browser_files::ChunkReader::open(path).is_some();
    if cfg!(not(feature = "native")) && in_pieces {
        return read_delimited(|| open_delimited(path), path, &layout);
    }
    if let Some(result) = try_fetch_url(path) {
        match result {
            Ok(text) if !text.starts_with("ERROR:") => {
                return parse_csv_text(text, path, &layout);
            }
            _ => {} // Fall through to filesystem
        }
    }

    read_delimited(|| open_delimited(path), path, &layout)
}

fn read_csv_from_url(url: &str, layout: &Layout) -> Result<Value> {
    // Try the WASM fetch hook first
    if let Some(result) = try_fetch_url(url) {
        let text = result.map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_csv: fetch error for '{url}': {e}"),
                None,
            )
        })?;
        return parse_csv_text(text, url, layout);
    }

    // Native fallback: try ureq if available
    #[cfg(feature = "native")]
    {
        // The shared agent: proxy, certificates and the redirect policy, as
        // every other request a script makes.
        let resp = crate::http::shared_agent().get(url).call().map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_csv: HTTP error for '{url}': {e}"),
                None,
            )
        })?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_csv: read error for '{url}': {e}"),
                None,
            )
        })?;
        // Known by its first bytes: an address need not end in `.gz`.
        if bytes.starts_with(&[0x1f, 0x8b]) {
            let bytes: Arc<[u8]> = bytes.into();
            return read_delimited(
                || {
                    let decoder =
                        flate2::read::MultiGzDecoder::new(std::io::Cursor::new(bytes.clone()));
                    Ok(Box::new(std::io::BufReader::new(decoder)))
                },
                url,
                layout,
            );
        }
        let text = String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        parse_csv_text(text, url, layout)
    }

    #[cfg(not(feature = "native"))]
    {
        Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("read_csv: no fetch hook available for URL '{url}'"),
            None,
        ))
    }
}

/// A CSV whose text is in memory already.
fn parse_csv_text(text: String, source: &str, layout: &Layout) -> Result<Value> {
    let text: Arc<[u8]> = text.into_bytes().into();
    read_delimited(
        || Ok(Box::new(std::io::Cursor::new(text.clone()))),
        source,
        layout,
    )
}

/// `read_tsv`, and its alias `tsv`.
/// `read_tsv(path, options)` is `read_csv` with a tab as the default
/// separator: it takes the same options (`header`, `stream`, `sep`) and reads
/// URLs the same way.
fn builtin_read_tsv(name: &str, mut args: Vec<Value>) -> Result<Value> {
    require_str(&args[0], name)?;
    let mut options = match args.get(1) {
        None => RecordMap::new(),
        Some(Value::Record(m)) | Some(Value::Map(m)) => (**m).clone(),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "{name}() options must be a record like {{header: true}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    if !options.contains_key("separator") {
        options
            .entry("sep".to_string())
            .or_insert_with(|| Value::Str("\t".into()));
    }
    args.truncate(1);
    args.push(Value::Record(options.into()));
    builtin_read_csv(name, args)
}

/// What the options of `read_csv` say, and the file's name where they do not.
fn layout_of(options: &RecordMap, path: &str, func: &str) -> Result<Layout> {
    use crate::text_files::{bool_option, str_option};
    let one = |text: &str| {
        let mut letters = text.chars();
        match (letters.next(), letters.next()) {
            (Some(sep), None) => Ok(sep),
            _ => Err(BioLangError::type_error(
                format!("{func}(): sep must be one character, got \"{text}\""),
                None,
            )),
        }
    };
    let name = path.trim_end_matches(".gz").trim_end_matches(".bgz");
    let sep = match separator(options, func)? {
        Some(sep) => one(sep)?,
        None if name.ends_with(".tsv") || name.ends_with(".tab") => '\t',
        None => ',',
    };
    let comment = str_option(options, "comment", func)?;
    Ok(Layout {
        sep,
        header: bool_option(options, "header", func)?.unwrap_or(true),
        comment: comment.filter(|mark| !mark.is_empty()).map(str::to_string),
        skip: match options.get("skip") {
            None | Some(Value::Nil) => 0,
            Some(lines) => bl_core::bio_rows::whole_number(lines, func)?,
        },
    })
}

/// The option `sep`, which can be written out as `separator`.
fn separator<'a>(options: &'a RecordMap, func: &str) -> Result<Option<&'a str>> {
    use crate::text_files::str_option;
    Ok(str_option(options, "sep", func)?.or(str_option(options, "separator", func)?))
}

/// Write a Table to a delimited file.
fn write_delimited(table: &Table, path: &str, sep: &str, write_header: bool) -> Result<Value> {
    use std::io::Write;
    #[cfg(feature = "files")]
    let mut file = bl_bio::io::OutputFile::create(path)?;
    #[cfg(not(feature = "files"))]
    let mut file = std::fs::File::create(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("write_csv: cannot create '{path}': {e}"),
            None,
        )
    })?;

    let nrows = table.num_rows();

    if write_header {
        let header_line: Vec<String> = table
            .columns
            .iter()
            .map(|name| quote_if_needed(name, sep))
            .collect();
        writeln!(file, "{}", header_line.join(sep)).map_err(|e| {
            BioLangError::runtime(ErrorKind::IOError, format!("write_csv: {e}"), None)
        })?;
    }

    for row in table.rows.iter() {
        let fields: Vec<String> = row.iter().map(|v| format_csv_field(v, sep)).collect();
        writeln!(file, "{}", fields.join(sep)).map_err(|e| {
            BioLangError::runtime(ErrorKind::IOError, format!("write_csv: {e}"), None)
        })?;
    }

    #[cfg(feature = "files")]
    file.finish()?;

    let mut result = RecordMap::new();
    result.insert("rows".to_string(), Value::Int(nrows as i64));
    result.insert("cols".to_string(), Value::Int(table.columns.len() as i64));
    result.insert("output".to_string(), Value::Str(path.to_string()));
    Ok(Value::Record((result).into()))
}

fn quote_if_needed(text: &str, sep: &str) -> String {
    if text.contains(sep) || text.contains(['"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// A number as every reader of such files takes it, and as Python and R write
/// it: with an exponent where the zeros would be most of it. A p-value of
/// 1e-200 is not 200 zeros.
fn short_number(f: f64) -> String {
    if f != 0.0 && f.is_finite() && !(1e-4..1e16).contains(&f.abs()) {
        format!("{f:e}")
    } else {
        f.to_string()
    }
}

fn format_csv_field(val: &Value, sep: &str) -> String {
    match val {
        Value::Nil => String::new(),
        Value::Str(s) => quote_if_needed(s, sep),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => short_number(*f),
        Value::Bool(b) => b.to_string(),
        other => quote_if_needed(&other.to_string(), sep),
    }
}

fn needs_table(func: &str, other: &Value) -> String {
    let hint = match other {
        Value::Matrix(_) => "; to_table() makes one of a Matrix",
        _ => "",
    };
    format!("{func}() requires Table, got {}{hint}", other.type_of())
}

fn builtin_write_csv(args: Vec<Value>) -> Result<Value> {
    let table = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                needs_table("write_csv", other),
                None,
            ))
        }
    };
    let path = require_str(&args[1], "write_csv")?;
    let accepted = ["sep", "separator", "header"];
    let options = crate::text_files::options_arg(&args, 2, "write_csv", &accepted)?;
    let sep = separator(&options, "write_csv")?.unwrap_or(",");
    let header = crate::text_files::bool_option(&options, "header", "write_csv")?.unwrap_or(true);
    write_delimited(table, path, sep, header)
}

fn builtin_write_tsv(args: Vec<Value>) -> Result<Value> {
    let table = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                needs_table("write_tsv", other),
                None,
            ))
        }
    };
    let path = require_str(&args[1], "write_tsv")?;
    write_delimited(table, path, "\t", true)
}

// ── Streaming CSV/TSV iterator ──────────────────────────────────

fn read_csv_stream(path: &str, layout: &Layout) -> Result<Value> {
    let mut csv = CsvReader::new(open_delimited(path)?, path, layout)?;
    let records = std::iter::from_fn(move || {
        let row = csv.next_row(CsvReader::values).transpose()?;
        Some(row.map(|row| bl_core::bio_rows::named(csv.columns.iter().cloned(), row)))
    });
    Ok(Value::Stream(StreamValue::from_results(
        format!("csv:{path}"),
        records,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_csv_parser_preserves_rows_and_quoted_fields() {
        let parsed = parse_csv_text(
            "gene,count,note\nBRCA1,452,\"tumor, suppressor\"\nTP53,890,guardian\n".into(),
            "x.csv",
            &Layout {
                sep: ',',
                header: true,
                comment: None,
                skip: 0,
            },
        )
        .unwrap();

        let Value::Table(table) = parsed else {
            panic!("expected table");
        };
        assert_eq!(table.columns, vec!["gene", "count", "note"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0][0], Value::Str("BRCA1".into()));
        assert_eq!(table.rows[0][1], Value::Int(452));
        assert_eq!(table.rows[0][2], Value::Str("tumor, suppressor".into()));
        assert_eq!(table.rows[1][0], Value::Str("TP53".into()));
    }

    /// Native only: a browser build has no HTTP client of its own, so
    /// without a hook it never connects and this server would wait forever.
    #[cfg(feature = "native")]
    #[test]
    fn a_url_is_fetched_directly_when_no_browser_hook_is_installed() {
        use std::io::{Read, Write};
        // A one-shot local server: the native CLI has no fetch hook, and the
        // builtins that resolve identifiers online must still reach the web.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let body = "{\"ok\":true}";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });

        set_fetch_hook(None);
        let fetched = fetch_url_text(&format!("http://127.0.0.1:{port}/x"));
        server.join().unwrap();
        assert_eq!(fetched, Some(Ok("{\"ok\":true}".to_string())));
    }

    #[cfg(feature = "native")]
    #[test]
    fn a_compressed_table_is_read_from_an_address() {
        use std::io::{Read, Write};
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        encoder.write_all(b"gene\tn\nTP53\t7\n").unwrap();
        let body = encoder.finish().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0u8; 1024]);
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        });

        set_fetch_hook(None);
        let url = format!("http://127.0.0.1:{port}/counts.tsv.gz");
        let read = builtin_read_tsv("read_tsv", vec![Value::Str(url)]);
        server.join().unwrap();
        let Value::Table(table) = read.unwrap() else {
            panic!("expected a table");
        };
        assert_eq!(table.columns, vec!["gene", "n"]);
        assert_eq!(table.rows[0][1], Value::Int(7));
    }

    #[test]
    fn the_browser_hook_is_used_when_one_is_installed() {
        set_fetch_hook(Some(Arc::new(|url| Ok(format!("hooked {url}")))));
        let fetched = fetch_url_text("https://example.invalid/data");
        set_fetch_hook(None);
        assert_eq!(
            fetched,
            Some(Ok("hooked https://example.invalid/data".to_string()))
        );
    }
}
