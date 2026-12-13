//! Reading the formats that hold one record on each line (SAM, VCF, BED, GFF,
//! bedGraph), the same way on the desktop and in the browser.
//!
//! A line that is not a record ends the reading with an error that names it. A
//! file cut short by a failed copy, or a compressed one that is damaged, must
//! not read as a shorter file.

use std::io::BufRead;

use crate::error::{BioLangError, ErrorKind, Result};
use crate::value::{StreamValue, Value};

/// What one line is.
#[derive(Debug, PartialEq)]
pub enum Line<T> {
    Record(T),
    /// A header, a comment or a blank line.
    Skip,
    /// The records end here, and other content follows.
    End,
}

impl<T> Line<T> {
    pub fn map<U>(self, change: impl FnOnce(T) -> U) -> Line<U> {
        match self {
            Line::Record(record) => Line::Record(change(record)),
            Line::Skip => Line::Skip,
            Line::End => Line::End,
        }
    }
}

/// A line's record, or why it is not one.
pub type Parsed<T> = std::result::Result<Line<T>, String>;

/// A file's lines, counted.
pub struct LineReader {
    reader: Box<dyn BufRead + Send>,
    line: String,
    number: u64,
    /// Where the lines are from, for errors: "read_bed(): 'peaks.bed'".
    source: String,
}

impl LineReader {
    pub fn new(reader: Box<dyn BufRead + Send>, func: &str, path: &str) -> Self {
        Self {
            reader,
            line: String::new(),
            number: 0,
            source: format!("{func}(): '{path}'"),
        }
    }

    /// The lines of a text that a function is given, rather than a file.
    pub fn of_text(text: &str, func: &str) -> Self {
        Self {
            reader: Box::new(std::io::Cursor::new(text.as_bytes().to_vec())),
            line: String::new(),
            number: 0,
            source: format!("{func}(): in the text"),
        }
    }

    /// The next record, or `None` at the end.
    pub fn next_record<T>(
        &mut self,
        mut parse: impl FnMut(&str) -> Parsed<T>,
    ) -> Result<Option<T>> {
        loop {
            self.line.clear();
            match self.reader.read_line(&mut self.line) {
                Ok(0) => return Ok(None),
                Ok(_) => self.number += 1,
                Err(error) => {
                    self.number += 1;
                    return Err(self.error(unreadable(&error)));
                }
            }
            match parse(self.line.trim_end_matches(['\n', '\r'])) {
                Ok(Line::Record(record)) => return Ok(Some(record)),
                Ok(Line::Skip) => {}
                Ok(Line::End) => return Ok(None),
                Err(why) => return Err(self.error(why)),
            }
        }
    }

    fn error(&self, why: String) -> BioLangError {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{}, line {}: {why}", self.source, self.number),
            None,
        )
    }

    /// Every record.
    pub fn all<T>(mut self, mut parse: impl FnMut(&str) -> Parsed<T>) -> Result<Vec<T>> {
        let mut records = Vec::new();
        while let Some(record) = self.next_record(&mut parse)? {
            crate::memory::push(&mut records, record, "the result")?;
        }
        Ok(records)
    }

    /// The records as a stream, which gives the error where they stop.
    pub fn stream(
        mut self,
        label: String,
        mut parse: impl FnMut(&str) -> Parsed<Value> + Send + 'static,
    ) -> Value {
        Value::Stream(StreamValue::from_results(
            label,
            std::iter::from_fn(move || self.next_record(&mut parse).transpose()),
        ))
    }
}

/// Why a line could not be read, in words that help.
pub fn unreadable(error: &std::io::Error) -> String {
    match error.kind() {
        // BAM readers use this kind for damage of every sort.
        std::io::ErrorKind::InvalidData if error.to_string().contains("UTF-8") => {
            "the text is not UTF-8. Save the file as UTF-8, or, if it is compressed, \
             check that its name ends in .gz"
                .to_string()
        }
        std::io::ErrorKind::UnexpectedEof => {
            format!("the file ends too early; it may be a copy that was cut short ({error})")
        }
        _ => format!("cannot read it ({error}); the file may be damaged"),
    }
}

/// The first `N` columns of a line, or why it has too few. `name` is the
/// format's, for the error.
pub fn columns<'a, const N: usize>(
    line: &'a str,
    least: usize,
    name: &str,
) -> std::result::Result<[&'a str; N], String> {
    let mut found = [""; N];
    let mut count = 0;
    for column in line.split('\t').take(N) {
        found[count] = column;
        count += 1;
    }
    if count < least {
        return Err(format!(
            "it has {count} column{}, and {name} has at least {least}, with tabs between them. \
             The file may be cut short",
            if count == 1 { "" } else { "s" }
        ));
    }
    Ok(found)
}

/// A column that holds a number of the type asked for.
pub fn whole<T: std::str::FromStr>(text: &str, name: &str) -> std::result::Result<T, String> {
    text.parse()
        .map_err(|_| format!("the {name} is '{text}', and it should be a number"))
}

/// A column that holds a number: an Int when it is written as one.
pub fn number(text: &str, name: &str) -> std::result::Result<Value, String> {
    if let Ok(whole) = text.parse() {
        return Ok(Value::Int(whole));
    }
    whole(text, name).map(Value::Float)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(text: &str) -> LineReader {
        LineReader::new(
            Box::new(std::io::Cursor::new(text.as_bytes().to_vec())),
            "read_x",
            "a.x",
        )
    }

    fn number(line: &str) -> Parsed<Value> {
        match line {
            "" => Ok(Line::Skip),
            "end" => Ok(Line::End),
            _ => whole(line, "count").map(|n| Line::Record(Value::Int(n))),
        }
    }

    #[test]
    fn lines_are_records_up_to_the_end() {
        let all = reader("1\n\n2\r\nend\nx\n").all(number).unwrap();
        assert_eq!(all, [Value::Int(1), Value::Int(2)]);
    }

    #[test]
    fn an_error_names_the_line() {
        let error = reader("1\n\nx\n").all(number).unwrap_err();
        assert!(
            error.message.starts_with("read_x(): 'a.x', line 3: "),
            "{error}"
        );
        assert!(error.message.contains("count is 'x'"), "{error}");
    }

    #[test]
    fn a_stream_gives_the_error_where_it_stops() {
        let Value::Stream(stream) = reader("1\nx\n2\n").stream("x".into(), number) else {
            panic!("a stream");
        };
        assert_eq!(stream.next_checked().unwrap(), Some(Value::Int(1)));
        assert!(stream.next_checked().is_err());
        // And goes on giving it.
        assert!(stream.next_checked().is_err());
    }

    #[test]
    fn text_that_is_not_utf8_is_an_error_in_a_stream_too() {
        let reader = LineReader::new(
            Box::new(std::io::Cursor::new(b"1\ncaf\xe9\n".to_vec())),
            "x",
            "a.x",
        );
        let Value::Stream(stream) = reader.stream("x".into(), number) else {
            panic!("a stream");
        };
        let error = stream.try_collect_all().unwrap_err();
        assert!(error.message.contains("line 2: the text is not UTF-8"));
    }
}
