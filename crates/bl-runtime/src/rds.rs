//! R's saved objects: `.rds` files (one object, from `saveRDS`) and
//! `.RData` / `.rda` files (named objects, from `save`).
//!
//! The format is R's serialization, versions 2 and 3, in XDR (big-endian)
//! or native little-endian binary, gzip-compressed or not. Each object is a
//! flags word (type, whether it has attributes, a tag, is an object) and
//! then its contents; vectors carry their attributes after their elements,
//! pairlists before. Versions 3 and up may store a vector in an alternative
//! form (ALTREP): compact integer and real sequences, wrapped vectors and
//! deferred strings are read; others are refused by name.
//!
//! What comes back: a data frame as a Table (character row names, when it
//! has them, in a first column `rownames`); a factor as its labels; a Date
//! as `YYYY-MM-DD` text and a POSIXct time as UTC text; a matrix as a Table
//! of its columns; a list as a record when every element is named, else a
//! list; a vector of one value as that value. NA is nil. S4 objects (such
//! as a SummarizedExperiment), environments and functions are refused, with
//! their class.

use std::io::Read;

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

fn bad(func: &str, message: impl std::fmt::Display) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, format!("{func}(): {message}"), None)
}

pub fn rds_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_rds", Arity::Exact(1)),
        ("read_rdata", Arity::Exact(1)),
    ]
}

pub fn is_rds_builtin(name: &str) -> bool {
    matches!(name, "read_rds" | "read_rdata")
}

pub fn call_rds_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    let path = match &args[0] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("{name}() takes a file path, not {}", other.type_of()),
                None,
            ))
        }
    };
    let bytes = crate::stat_formats::read_file_bytes(&path, name)?;
    match name {
        "read_rds" => read_rds_bytes(&bytes, name),
        _ => read_rdata_bytes(&bytes, name),
    }
}

/// The bytes after any gzip layer. bzip2 and xz (`saveRDS(compress =
/// "xz")`) are named in the error.
fn decompress(bytes: &[u8], func: &str) -> Result<Vec<u8>> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::MultiGzDecoder::new(bytes)
            .read_to_end(&mut out)
            .map_err(|e| bad(func, format!("the file does not decompress: {e}")))?;
        return Ok(out);
    }
    if bytes.starts_with(b"BZh") || bytes.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0]) {
        return Err(bad(
            func,
            "the file is compressed with bzip2 or xz; save it again with saveRDS(x, compress = TRUE) (gzip), or uncompressed",
        ));
    }
    Ok(bytes.to_vec())
}

pub fn read_rds_bytes(bytes: &[u8], func: &str) -> Result<Value> {
    let plain = decompress(bytes, func)?;
    let mut r = Reader::new(&plain, func)?;
    let obj = r.item()?;
    to_value(&obj, func)
}

/// An .RData file: `RDX2` or `RDX3`, then a pairlist of the saved objects.
pub fn read_rdata_bytes(bytes: &[u8], func: &str) -> Result<Value> {
    let plain = decompress(bytes, func)?;
    let rest = plain
        .strip_prefix(b"RDX3\n")
        .or_else(|| plain.strip_prefix(b"RDX2\n"))
        .ok_or_else(|| {
            bad(
                func,
                "not an .RData file (it does not start with RDX2 or RDX3)",
            )
        })?;
    let mut r = Reader::new(rest, func)?;
    let obj = r.item()?;
    let mut out = RecordMap::new();
    if let R::Pairs(items) = &obj.value {
        for (tag, value) in items {
            out.insert(tag.clone().unwrap_or_default(), to_value(value, func)?);
        }
    }
    Ok(Value::Record(out.into()))
}

/// One R object as read: its value and attributes.
#[derive(Debug, Clone)]
struct Obj {
    value: R,
    attrs: Vec<(String, Obj)>,
}

#[derive(Debug, Clone)]
enum R {
    Null,
    Sym(String),
    Pairs(Vec<(Option<String>, Obj)>),
    Lgl(Vec<Option<bool>>),
    Int(Vec<Option<i32>>),
    Real(Vec<f64>),
    Cplx(Vec<(f64, f64)>),
    Str(Vec<Option<String>>),
    List(Vec<Obj>),
    Raw(Vec<u8>),
    Char(Option<String>),
    /// Something that is not data: an environment, function, S4 object...
    Other(&'static str),
}

impl Obj {
    fn plain(value: R) -> Obj {
        Obj {
            value,
            attrs: Vec::new(),
        }
    }
    fn attr(&self, name: &str) -> Option<&Obj> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    fn classes(&self) -> Vec<String> {
        match self.attr("class").map(|c| &c.value) {
            Some(R::Str(v)) => v.iter().flatten().cloned().collect(),
            _ => Vec::new(),
        }
    }
    fn strings(&self) -> Option<Vec<Option<String>>> {
        match &self.value {
            R::Str(v) => Some(v.clone()),
            _ => None,
        }
    }
}

const NA_INT: i32 = i32::MIN;

/// R's NA for doubles: a NaN whose low word is 1954.
fn is_na_real(v: f64) -> bool {
    v.is_nan() && (v.to_bits() & 0xFFFF_FFFF) == 1954
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    big_endian: bool,
    refs: Vec<Obj>,
    func: &'a str,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], func: &'a str) -> Result<Reader<'a>> {
        let big_endian =
            match bytes.get(..2) {
                Some(b"X\n") => true,
                Some(b"B\n") => false,
                Some(b"A\n") => return Err(bad(
                    func,
                    "the file is in R's ASCII form; save it again with saveRDS(x, ascii = FALSE)",
                )),
                _ => {
                    return Err(bad(
                        func,
                        "not a file R saved (it does not start with R's serialization header)",
                    ))
                }
            };
        let mut r = Reader {
            bytes,
            at: 2,
            big_endian,
            refs: Vec::new(),
            func,
        };
        let version = r.int()?;
        let _writer = r.int()?;
        let _min_reader = r.int()?;
        match version {
            2 => {}
            3 => {
                let n = r.int()?;
                r.take(n.max(0) as usize)?; // the native encoding's name
            }
            v => {
                return Err(bad(
                    func,
                    format!("serialization version {v} is not one this reader knows (2 or 3)"),
                ))
            }
        }
        Ok(r)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| bad(self.func, "the file ends early"))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn int(&mut self) -> Result<i32> {
        let b: [u8; 4] = self.take(4)?.try_into().unwrap();
        Ok(if self.big_endian {
            i32::from_be_bytes(b)
        } else {
            i32::from_le_bytes(b)
        })
    }

    fn real(&mut self) -> Result<f64> {
        let b: [u8; 8] = self.take(8)?.try_into().unwrap();
        Ok(if self.big_endian {
            f64::from_be_bytes(b)
        } else {
            f64::from_le_bytes(b)
        })
    }

    /// A vector's length: -1 then two words for one past 2^31.
    fn length(&mut self) -> Result<usize> {
        let n = self.int()?;
        if n >= 0 {
            return Ok(n as usize);
        }
        let hi = self.int()? as u64;
        let lo = self.int()? as u32 as u64;
        Ok(((hi << 32) | lo) as usize)
    }

    /// A pairlist of attributes, as name and value.
    fn attributes(&mut self) -> Result<Vec<(String, Obj)>> {
        let obj = self.item()?;
        Ok(match obj.value {
            R::Pairs(items) => items
                .into_iter()
                .map(|(k, v)| (k.unwrap_or_default(), v))
                .collect(),
            _ => Vec::new(),
        })
    }

    fn item(&mut self) -> Result<Obj> {
        let flags = self.int()?;
        let kind = flags & 0xFF;
        let has_attr = flags & (1 << 9) != 0;
        let has_tag = flags & (1 << 10) != 0;
        let levels = flags >> 12;
        Ok(match kind {
            254 => Obj::plain(R::Null),
            242 | 241 | 253 | 252 | 251 | 250 => Obj::plain(R::Other("an environment")),
            255 => {
                let mut index = (flags >> 8) as usize;
                if index == 0 {
                    index = self.int()? as usize;
                }
                self.refs
                    .get(index.wrapping_sub(1))
                    .cloned()
                    .ok_or_else(|| bad(self.func, "a reference to an object not read"))?
            }
            247 | 248 | 249 => {
                // persistent name, package or namespace: a string vector
                let _ = self.int()?;
                let n = self.length()?;
                for _ in 0..n {
                    self.item()?;
                }
                let obj = Obj::plain(R::Other(if kind == 249 {
                    "a namespace"
                } else {
                    "a package environment"
                }));
                self.refs.push(obj.clone());
                obj
            }
            1 => {
                let name = match self.item()?.value {
                    R::Char(Some(s)) => s,
                    _ => String::new(),
                };
                let obj = Obj::plain(R::Sym(name));
                self.refs.push(obj.clone());
                obj
            }
            4 => {
                let slot = self.refs.len();
                self.refs.push(Obj::plain(R::Other("an environment")));
                let _locked = self.int()?;
                self.item()?; // enclosure
                self.item()?; // frame
                self.item()?; // hash table
                self.item()?; // attributes
                self.refs[slot].clone()
            }
            2 | 3 | 5 | 6 | 17 | 239 | 240 => {
                // A pairlist (or call, closure, promise): read along its
                // cdr chain without recursing into it
                let mut items = Vec::new();
                let mut attrs = Vec::new();
                let (mut has_attr, mut has_tag, mut kind) = (has_attr, has_tag, kind);
                loop {
                    let a = if has_attr {
                        self.attributes()?
                    } else {
                        Vec::new()
                    };
                    if attrs.is_empty() {
                        attrs = a;
                    }
                    let tag = if has_tag {
                        match self.item()?.value {
                            R::Sym(s) => Some(s),
                            R::Char(s) => s,
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let car = self.item()?;
                    items.push((tag, car));
                    // The cdr: the next pair, or the end
                    let flags = self.int()?;
                    let next = flags & 0xFF;
                    if next == 254 {
                        break;
                    }
                    if matches!(next, 2 | 239) {
                        has_attr = flags & (1 << 9) != 0;
                        has_tag = flags & (1 << 10) != 0;
                        kind = next;
                        continue;
                    }
                    // A cdr that is not a pair (rare): put the flags back
                    self.at -= 4;
                    let rest = self.item()?;
                    items.push((None, rest));
                    break;
                }
                let value = match kind {
                    2 | 239 => R::Pairs(items),
                    3 => R::Other("a function"),
                    _ => R::Other("an R expression"),
                };
                Obj { value, attrs }
            }
            22 => {
                let slot = self.refs.len();
                self.refs.push(Obj::plain(R::Other("an external pointer")));
                self.item()?;
                self.item()?;
                if has_attr {
                    self.attributes()?;
                }
                self.refs[slot].clone()
            }
            23 => {
                self.refs.push(Obj::plain(R::Other("a weak reference")));
                if has_attr {
                    self.attributes()?;
                }
                Obj::plain(R::Other("a weak reference"))
            }
            7 | 8 => {
                let n = self.int()?.max(0) as usize;
                self.take(n)?;
                Obj::plain(R::Other("a built-in function"))
            }
            9 => {
                let n = self.int()?;
                if n == -1 {
                    Obj::plain(R::Char(None))
                } else {
                    let raw = self.take(n.max(0) as usize)?;
                    // levels 64 (UTF-8) and ASCII read as UTF-8; latin1 (4) by byte
                    let text = if levels & 4 != 0 && levels & 8 == 0 {
                        raw.iter().map(|&b| b as char).collect()
                    } else {
                        String::from_utf8_lossy(raw).into_owned()
                    };
                    Obj::plain(R::Char(Some(text)))
                }
            }
            10 | 13 => {
                let n = self.length()?;
                let mut v = Vec::with_capacity(n.min(1 << 24));
                for _ in 0..n {
                    let x = self.int()?;
                    v.push(if x == NA_INT { None } else { Some(x) });
                }
                let value = if kind == 10 {
                    R::Lgl(v.into_iter().map(|x| x.map(|b| b != 0)).collect())
                } else {
                    R::Int(v)
                };
                self.vector_attrs(value, has_attr)?
            }
            14 => {
                let n = self.length()?;
                let mut v = Vec::with_capacity(n.min(1 << 24));
                for _ in 0..n {
                    v.push(self.real()?);
                }
                self.vector_attrs(R::Real(v), has_attr)?
            }
            15 => {
                let n = self.length()?;
                let mut v = Vec::with_capacity(n.min(1 << 24));
                for _ in 0..n {
                    v.push((self.real()?, self.real()?));
                }
                self.vector_attrs(R::Cplx(v), has_attr)?
            }
            16 => {
                let n = self.length()?;
                let mut v = Vec::with_capacity(n.min(1 << 24));
                for _ in 0..n {
                    v.push(match self.item()?.value {
                        R::Char(s) => s,
                        _ => None,
                    });
                }
                self.vector_attrs(R::Str(v), has_attr)?
            }
            19 | 20 => {
                let n = self.length()?;
                let mut v = Vec::with_capacity(n.min(1 << 20));
                for _ in 0..n {
                    v.push(self.item()?);
                }
                self.vector_attrs(R::List(v), has_attr)?
            }
            24 => {
                let n = self.length()?;
                let raw = self.take(n)?.to_vec();
                self.vector_attrs(R::Raw(raw), has_attr)?
            }
            25 => {
                let attrs = if has_attr {
                    self.attributes()?
                } else {
                    Vec::new()
                };
                Obj {
                    value: R::Other("an S4 object"),
                    attrs,
                }
            }
            238 => self.altrep()?,
            21 => {
                return Err(bad(
                    self.func,
                    "the file holds compiled R code (byte code), not data",
                ))
            }
            other => {
                return Err(bad(
                    self.func,
                    format!("an R object of type {other}, which this reader does not know"),
                ))
            }
        })
    }

    fn vector_attrs(&mut self, value: R, has_attr: bool) -> Result<Obj> {
        let attrs = if has_attr {
            self.attributes()?
        } else {
            Vec::new()
        };
        Ok(Obj { value, attrs })
    }

    /// ALTREP: the class (and package and type), the state, the attributes.
    fn altrep(&mut self) -> Result<Obj> {
        let info = self.item()?;
        let state = self.item()?;
        let attr_obj = self.item()?;
        let attrs: Vec<(String, Obj)> = match attr_obj.value {
            R::Pairs(items) => items
                .into_iter()
                .map(|(k, v)| (k.unwrap_or_default(), v))
                .collect(),
            _ => Vec::new(),
        };
        let class = match &info.value {
            R::Pairs(items) => match items.first().map(|(_, o)| &o.value) {
                Some(R::Sym(s)) => s.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        };
        let value = match class.as_str() {
            "compact_intseq" => match &state.value {
                R::Real(v) if v.len() >= 3 => {
                    let (n, start, step) = (v[0] as i64, v[1] as i64, v[2] as i64);
                    R::Int((0..n).map(|i| Some((start + i * step) as i32)).collect())
                }
                _ => return Err(bad(self.func, "a compact integer sequence without its length and start")),
            },
            "compact_realseq" => match &state.value {
                R::Real(v) if v.len() >= 3 => {
                    let (n, start, step) = (v[0] as i64, v[1], v[2]);
                    R::Real((0..n).map(|i| start + i as f64 * step).collect())
                }
                _ => return Err(bad(self.func, "a compact real sequence without its length and start")),
            },
            "deferred_string" => {
                // the state is a pairlist whose first value is the vector to
                // be written as text
                let source = match &state.value {
                    R::Pairs(items) => items.first().map(|(_, o)| o.value.clone()),
                    other => Some(other.clone()),
                };
                match source {
                    Some(R::Int(v)) => R::Str(v.iter().map(|x| x.map(|n| n.to_string())).collect()),
                    Some(R::Real(v)) => R::Str(v.iter().map(|x| if is_na_real(*x) { None } else { Some(r_number(*x)) }).collect()),
                    Some(R::Str(v)) => R::Str(v),
                    _ => return Err(bad(self.func, "a deferred string vector of a kind this reader does not know")),
                }
            }
            c if c.starts_with("wrap_") => match state.value {
                R::List(mut items) if !items.is_empty() => {
                    let inner = items.swap_remove(0);
                    let mut obj = inner;
                    if !attrs.is_empty() {
                        obj.attrs = attrs.clone();
                    }
                    return Ok(obj);
                }
                _ => return Err(bad(self.func, "a wrapped vector without its values")),
            },
            other => {
                return Err(bad(
                    self.func,
                    format!("the file holds an R vector in the alternative form '{other}' (from a package); save it again after x[] <- x, or as a plain data frame"),
                ))
            }
        };
        Ok(Obj { value, attrs })
    }
}

/// A number as R's as.character writes it (15 significant digits).
fn r_number(v: f64) -> String {
    if v.is_finite() && v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{:.15}", v);
    let s = format!("{}", s.parse::<f64>().unwrap_or(v));
    s
}

fn days_to_date(days: i64) -> String {
    // civil from days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

/// One element of a column: the value at `i`.
fn element(obj: &Obj, i: usize) -> Value {
    let classes = obj.classes();
    let has = |c: &str| classes.iter().any(|k| k == c);
    match &obj.value {
        R::Int(v) if has("factor") => {
            let levels = obj
                .attr("levels")
                .and_then(Obj::strings)
                .unwrap_or_default();
            match v.get(i).copied().flatten() {
                Some(k) if k >= 1 => levels
                    .get(k as usize - 1)
                    .cloned()
                    .flatten()
                    .map_or(Value::Nil, Value::Str),
                _ => Value::Nil,
            }
        }
        R::Int(v) if has("Date") => v
            .get(i)
            .copied()
            .flatten()
            .map_or(Value::Nil, |d| Value::Str(days_to_date(d as i64))),
        R::Real(v) if has("Date") => match v.get(i) {
            Some(x) if !x.is_nan() => Value::Str(days_to_date(x.floor() as i64)),
            _ => Value::Nil,
        },
        R::Real(v) if has("POSIXct") => match v.get(i) {
            Some(x) if !x.is_nan() => {
                let secs = x.floor() as i64;
                let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
                Value::Str(format!(
                    "{} {:02}:{:02}:{:02}",
                    days_to_date(days),
                    rem / 3600,
                    rem % 3600 / 60,
                    rem % 60
                ))
            }
            _ => Value::Nil,
        },
        R::Int(v) => v
            .get(i)
            .copied()
            .flatten()
            .map_or(Value::Nil, |n| Value::Int(n as i64)),
        R::Lgl(v) => v.get(i).copied().flatten().map_or(Value::Nil, Value::Bool),
        R::Real(v) => match v.get(i) {
            Some(x) if is_na_real(*x) => Value::Nil,
            Some(x) => Value::Float(*x),
            None => Value::Nil,
        },
        R::Str(v) => v.get(i).cloned().flatten().map_or(Value::Nil, Value::Str),
        R::Cplx(v) => v.get(i).map_or(Value::Nil, |(re, im)| {
            Value::Str(format!("{}{:+}i", r_number(*re), *im))
        }),
        R::Raw(v) => v.get(i).map_or(Value::Nil, |b| Value::Int(*b as i64)),
        _ => Value::Nil,
    }
}

fn len_of(obj: &Obj) -> usize {
    match &obj.value {
        R::Lgl(v) => v.len(),
        R::Int(v) => v.len(),
        R::Real(v) => v.len(),
        R::Cplx(v) => v.len(),
        R::Str(v) => v.len(),
        R::Raw(v) => v.len(),
        R::List(v) => v.len(),
        R::Pairs(v) => v.len(),
        _ => 0,
    }
}

fn is_atomic(obj: &Obj) -> bool {
    matches!(
        obj.value,
        R::Lgl(_) | R::Int(_) | R::Real(_) | R::Cplx(_) | R::Str(_) | R::Raw(_)
    )
}

fn names_of(obj: &Obj) -> Option<Vec<String>> {
    obj.attr("names")
        .and_then(Obj::strings)
        .map(|v| v.into_iter().map(Option::unwrap_or_default).collect())
}

fn to_value(obj: &Obj, func: &str) -> Result<Value> {
    let classes = obj.classes();
    if let R::Other(what) = obj.value {
        let class = if classes.is_empty() {
            String::new()
        } else {
            format!(" of class {}", classes.join("/"))
        };
        return Err(bad(
            func,
            format!("the file holds {what}{class}; read_rds reads data frames, matrices, vectors, factors and lists"),
        ));
    }
    if classes.iter().any(|c| c == "data.frame") {
        return data_frame(obj, func);
    }
    if is_atomic(obj) {
        if let Some(dim) = obj.attr("dim") {
            if let R::Int(d) = &dim.value {
                if d.len() == 2 {
                    return matrix(obj, d[0].unwrap_or(0) as usize, d[1].unwrap_or(0) as usize);
                }
            }
        }
        let n = len_of(obj);
        let names = names_of(obj);
        if let Some(names) = names.filter(|n| n.iter().all(|s| !s.is_empty())) {
            let mut map = RecordMap::new();
            for (i, k) in names.into_iter().enumerate() {
                map.insert(k, element(obj, i));
            }
            return Ok(Value::Record(map.into()));
        }
        if n == 1 {
            return Ok(element(obj, 0));
        }
        return Ok(Value::List(
            (0..n).map(|i| element(obj, i)).collect::<Vec<_>>().into(),
        ));
    }
    match &obj.value {
        R::Null => Ok(Value::Nil),
        R::Sym(s) => Ok(Value::Str(s.clone())),
        R::Char(s) => Ok(s.clone().map_or(Value::Nil, Value::Str)),
        R::List(items) => {
            let names =
                names_of(obj).filter(|n| n.iter().all(|s| !s.is_empty()) && n.len() == items.len());
            match names {
                Some(names) => {
                    let mut map = RecordMap::new();
                    for (k, v) in names.into_iter().zip(items) {
                        map.insert(k, to_value(v, func)?);
                    }
                    Ok(Value::Record(map.into()))
                }
                None => Ok(Value::List(
                    items
                        .iter()
                        .map(|v| to_value(v, func))
                        .collect::<Result<Vec<_>>>()?
                        .into(),
                )),
            }
        }
        R::Pairs(items) => {
            let mut map = RecordMap::new();
            for (i, (k, v)) in items.iter().enumerate() {
                map.insert(
                    k.clone().unwrap_or_else(|| format!("V{}", i + 1)),
                    to_value(v, func)?,
                );
            }
            Ok(Value::Record(map.into()))
        }
        _ => Ok(Value::Nil),
    }
}

fn data_frame(obj: &Obj, func: &str) -> Result<Value> {
    let R::List(cols) = &obj.value else {
        return Err(bad(func, "a data frame that is not a list of columns"));
    };
    let names =
        names_of(obj).unwrap_or_else(|| (1..=cols.len()).map(|i| format!("V{i}")).collect());
    // Rows: the row names' length (c(NA, -n) is the compact form of 1:n)
    let row_names = obj.attr("row.names");
    let n = match row_names.map(|r| &r.value) {
        Some(R::Int(v)) if v.len() == 2 && v[0].is_none() => {
            v[1].unwrap_or(0).unsigned_abs() as usize
        }
        Some(_) => row_names.map(len_of).unwrap_or(0),
        None => cols.first().map(len_of).unwrap_or(0),
    };
    let text_rows = row_names.and_then(Obj::strings);
    let mut columns: Vec<String> = Vec::new();
    if text_rows.is_some() {
        columns.push("rownames".into());
    }
    for (c, name) in cols.iter().zip(&names) {
        if !is_atomic(c) {
            return Err(bad(func, format!("the column {name} is a list or a data frame inside the data frame; read_rds reads plain columns")));
        }
        columns.push(name.clone());
    }
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        let mut row = Vec::with_capacity(columns.len());
        if let Some(t) = &text_rows {
            row.push(t.get(i).cloned().flatten().map_or(Value::Nil, Value::Str));
        }
        for c in cols {
            row.push(element(c, i));
        }
        rows.push(row);
    }
    Ok(Value::Table(Table::new(columns, rows)))
}

fn matrix(obj: &Obj, nrow: usize, ncol: usize) -> Result<Value> {
    let dimnames = obj.attr("dimnames");
    let (rown, coln) = match dimnames.map(|d| &d.value) {
        Some(R::List(v)) if v.len() == 2 => (v[0].strings(), v[1].strings()),
        _ => (None, None),
    };
    let mut columns = Vec::with_capacity(ncol + 1);
    if rown.is_some() {
        columns.push("rownames".to_string());
    }
    for j in 0..ncol {
        columns.push(
            coln.as_ref()
                .and_then(|c| c.get(j).cloned().flatten())
                .unwrap_or_else(|| format!("V{}", j + 1)),
        );
    }
    let mut rows = Vec::with_capacity(nrow);
    for i in 0..nrow {
        let mut row = Vec::with_capacity(columns.len());
        if let Some(r) = &rown {
            row.push(r.get(i).cloned().flatten().map_or(Value::Nil, Value::Str));
        }
        for j in 0..ncol {
            row.push(element(obj, j * nrow + i));
        }
        rows.push(row);
    }
    Ok(Value::Table(Table::new(columns, rows)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days_to_date(0), "1970-01-01");
        assert_eq!(days_to_date(19_000), "2022-01-08");
        assert_eq!(days_to_date(-1), "1969-12-31");
    }

    #[test]
    fn na_real() {
        let na = f64::from_bits(0x7FF0_0000_0000_07A2);
        assert!(is_na_real(na));
        assert!(!is_na_real(f64::NAN));
    }
}
