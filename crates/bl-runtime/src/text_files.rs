//! Text files for the line-by-line readers that work the same everywhere:
//! from the disk, or in a build with no file system from what the host page
//! holds. Gzipped files (`.gz`, `.bgz`) are decompressed on the way.

use std::io::{BufRead, Cursor};

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{RecordMap, Value};

/// A file's lines, without their line endings. Text that is not UTF-8 is
/// read as Latin-1, as old files with accented author names are.
pub(crate) struct TextLines {
    reader: Box<dyn BufRead + Send>,
    buf: Vec<u8>,
}

impl TextLines {
    #[cfg(feature = "native")]
    pub fn open(path: &str, func: &str) -> Result<Self> {
        Ok(Self::over(bl_bio::io::open_text(path, func)?))
    }

    #[cfg(not(feature = "native"))]
    pub fn open(path: &str, func: &str) -> Result<Self> {
        Ok(Self::over(crate::bio_wasm::open_source(path, func)?))
    }

    /// The lines of text already in memory.
    pub fn of(text: String) -> Self {
        Self::over(Box::new(Cursor::new(text.into_bytes())))
    }

    fn over(reader: Box<dyn BufRead + Send>) -> Self {
        TextLines {
            reader,
            buf: Vec::new(),
        }
    }
}

impl Iterator for TextLines {
    type Item = std::io::Result<String>;

    fn next(&mut self) -> Option<Self::Item> {
        self.buf.clear();
        match self.reader.read_until(b'\n', &mut self.buf) {
            Ok(0) => None,
            Err(error) => Some(Err(error)),
            Ok(_) => {
                while matches!(self.buf.last(), Some(b'\n' | b'\r')) {
                    self.buf.pop();
                }
                Some(Ok(match std::str::from_utf8(&self.buf) {
                    Ok(text) => text.to_string(),
                    Err(_) => self.buf.iter().map(|&b| char::from(b)).collect(),
                }))
            }
        }
    }
}

/// Whether a file is compressed, by its name.
pub(crate) fn compressed(path: &str) -> bool {
    path.ends_with(".gz") || path.ends_with(".bgz")
}

/// A file open for reading, decompressed if its name says it is compressed.
pub(crate) fn open(path: &str) -> std::io::Result<Box<dyn BufRead + Send>> {
    let file = std::io::BufReader::new(bl_core::disk::File::open(path)?);
    #[cfg(feature = "files")]
    if compressed(path) {
        let decoder = flate2::read::MultiGzDecoder::new(file);
        return Ok(Box::new(std::io::BufReader::new(decoder)));
    }
    Ok(Box::new(file))
}

/// Everything a decompressor gives, as text. The size of the compressed file
/// says little about it, so there must be memory for each piece.
pub(crate) fn read_all(
    mut reader: impl BufRead,
    what: &str,
    failed: impl Fn(std::io::Error) -> BioLangError,
) -> Result<String> {
    let mut bytes = Vec::new();
    loop {
        let piece = reader.fill_buf().map_err(&failed)?;
        if piece.is_empty() {
            break;
        }
        bl_core::memory::room_for(&mut bytes, piece.len(), what)?;
        bytes.extend_from_slice(piece);
        let count = piece.len();
        reader.consume(count);
    }
    String::from_utf8(bytes)
        .map_err(|e| failed(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
}

// ── Arguments, options and values ────────────────────────────────────

pub(crate) fn type_error(func: &str, message: impl std::fmt::Display) -> BioLangError {
    BioLangError::type_error(format!("{func}(): {message}"), None)
}

/// A file or text that does not hold what it should, as the streaming
/// readers report it.
pub(crate) fn bad_file(func: &str, message: impl std::fmt::Display) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, format!("{func}(): {message}"), None)
}

pub(crate) fn str_arg<'a>(args: &'a [Value], i: usize, func: &str, what: &str) -> Result<&'a str> {
    match args.get(i) {
        Some(Value::Str(s)) => Ok(s),
        Some(other) => Err(type_error(
            func,
            format!("{what} must be Str, got {}", other.type_of()),
        )),
        None => Err(type_error(func, format!("{what} is missing"))),
    }
}

/// The options record at argument `i`; empty when it is absent or nil. Warns
/// about a key that is not one of `accepted`.
pub(crate) fn options_arg(
    args: &[Value],
    i: usize,
    func: &str,
    accepted: &[&str],
) -> Result<RecordMap> {
    match args.get(i) {
        None | Some(Value::Nil) => Ok(RecordMap::new()),
        Some(Value::Record(map)) | Some(Value::Map(map)) => {
            crate::options::warn_unknown(func, map, accepted);
            Ok((**map).clone())
        }
        Some(other) => Err(type_error(
            func,
            format!("options must be a Record, got {}", other.type_of()),
        )),
    }
}

/// An option that must be a `Bool`; `None` when it is not given.
pub(crate) fn bool_option(opts: &RecordMap, key: &str, func: &str) -> Result<Option<bool>> {
    match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(type_error(
            func,
            format!("{key} must be true or false, got {}", other.type_of()),
        )),
    }
}

/// An option that must be a `Str`; `None` when it is not given.
pub(crate) fn str_option<'a>(
    opts: &'a RecordMap,
    key: &str,
    func: &str,
) -> Result<Option<&'a str>> {
    match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s)),
        Some(other) => Err(type_error(
            func,
            format!("{key} must be Str, got {}", other.type_of()),
        )),
    }
}

pub(crate) fn record(fields: Vec<(&str, Value)>) -> Value {
    let map: RecordMap = fields
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
    Value::Record(map.into())
}

pub(crate) fn list(values: impl IntoIterator<Item = Value>) -> Value {
    Value::List(values.into_iter().collect::<Vec<_>>().into())
}
