//! Pure-Rust statistical dataset importers for SPSS (`.sav` / `.zsav`) and Stata (`.dta`).
//!
//! Populates both tabular rows and [`TableMeta`] variable dictionaries
//! (dataset label, variable labels, value labels, declared user-missing codes/ranges,
//! and measurement levels) without any C toolchain (`ReadStat`) dependency.
//! The byte-level parsers [`parse_sav_bytes`] and [`parse_dta_bytes`] are
//! WASM-safe; the filesystem-backed `read_sav(path)` and `read_dta(path)`
//! builtins work on native builds.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{
    canonical_code_key, Arity, ColumnMeta, MeasureLevel, MissingSpec, Table, TableMeta, Value,
    ValueLabelMap,
};
use std::collections::HashMap;
use std::sync::Arc;

pub fn stat_formats_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_sav", Arity::Exact(1)),
        ("read_dta", Arity::Exact(1)),
        ("read_pzfx", Arity::Range(1, 3)),
        ("pzfx_tables", Arity::Exact(1)),
        ("read_xpt", Arity::Range(1, 2)),
        ("xpt_members", Arity::Exact(1)),
        ("read_sas", Arity::Exact(1)),
        ("read_mzml", Arity::Range(1, 2)),
        ("mzml_chromatograms", Arity::Exact(1)),
    ]
}

pub fn is_stat_formats_builtin(name: &str) -> bool {
    matches!(
        name,
        "read_sav"
            | "read_dta"
            | "read_pzfx"
            | "pzfx_tables"
            | "read_xpt"
            | "xpt_members"
            | "read_sas"
            | "read_mzml"
            | "mzml_chromatograms"
    )
}

pub fn call_stat_formats_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "read_sav" => builtin_read_sav(args),
        "read_dta" => builtin_read_dta(args),
        "read_pzfx" => builtin_read_pzfx(args),
        "pzfx_tables" => builtin_pzfx_tables(args),
        "read_xpt" => builtin_read_xpt(args),
        "xpt_members" => builtin_xpt_members(args),
        "read_sas" => builtin_read_sas(args),
        "read_mzml" => builtin_read_mzml(args),
        "mzml_chromatograms" => builtin_mzml_chromatograms(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown stat format builtin '{name}'"),
            None,
        )),
    }
}

fn require_path(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        other => Err(BioLangError::type_error(
            format!("{func}(): path must be Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_read_sav(args: Vec<Value>) -> Result<Value> {
    let path = require_path(&args[0], "read_sav")?;
    let bytes = read_file_bytes(&path, "read_sav")?;
    let table = parse_sav_bytes(&bytes)?;
    Ok(Value::Table(table))
}

/// read_pzfx(path, table?, {strike}) — one table of a GraphPad Prism .pzfx
/// file, by number (from 1, the default) or title, as R's pzfx::read_pzfx.
fn builtin_read_pzfx(args: Vec<Value>) -> Result<Value> {
    use crate::pzfx::{Strike, Which};
    let func = "read_pzfx";
    let path = require_path(&args[0], func)?;
    let mut options = None;
    let which = match args.get(1) {
        None => Which::Index(1),
        Some(Value::Int(i)) if *i >= 1 => Which::Index(*i as usize),
        Some(Value::Str(title)) => Which::Title(title.clone()),
        Some(Value::Record(r)) if args.len() == 2 => {
            options = Some(r.clone());
            Which::Index(1)
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("{func}(): table must be a number from 1 or a title, got {other}"),
                None,
            ))
        }
    };
    if let Some(value) = args.get(2) {
        match value {
            Value::Record(r) => options = Some(r.clone()),
            other => {
                return Err(BioLangError::type_error(
                    format!("{func}(): options must be Record, got {}", other.type_of()),
                    None,
                ))
            }
        }
    }
    let mut strike = Strike::Exclude;
    if let Some(options) = options {
        for (key, value) in options.iter() {
            match (key.as_str(), value) {
                ("strike", Value::Str(s)) if s == "exclude" => strike = Strike::Exclude,
                ("strike", Value::Str(s)) if s == "keep" => strike = Strike::Keep,
                ("strike", Value::Str(s)) if s == "star" => strike = Strike::Star,
                ("strike", other) => {
                    return Err(BioLangError::type_error(
                        format!(
                        "{func}(): strike must be \"exclude\", \"keep\" or \"star\", got {other}"
                    ),
                        None,
                    ))
                }
                (other, _) => {
                    return Err(BioLangError::type_error(
                        format!("{func}(): unknown option '{other}' (expected: strike)"),
                        None,
                    ))
                }
            }
        }
    }
    let text = crate::pzfx::decode_text(&read_file_bytes(&path, func)?);
    Ok(Value::Table(crate::pzfx::parse_pzfx(
        &text, &which, strike,
    )?))
}

/// pzfx_tables(path) — the titles of a .pzfx file's tables.
fn builtin_pzfx_tables(args: Vec<Value>) -> Result<Value> {
    let path = require_path(&args[0], "pzfx_tables")?;
    let text = crate::pzfx::decode_text(&read_file_bytes(&path, "pzfx_tables")?);
    let titles = crate::pzfx::pzfx_table_titles(&text)?;
    Ok(Value::List(
        titles
            .into_iter()
            .map(Value::Str)
            .collect::<Vec<_>>()
            .into(),
    ))
}

/// read_xpt(path, dataset?) — one dataset of a SAS transport file (version
/// 5 or 8), by number (from 1, the default) or name.
fn builtin_read_xpt(args: Vec<Value>) -> Result<Value> {
    use crate::xport::Member;
    let path = require_path(&args[0], "read_xpt")?;
    let which = match args.get(1) {
        None => Member::Index(1),
        Some(Value::Int(i)) if *i >= 1 => Member::Index(*i as usize),
        Some(Value::Str(name)) => Member::Name(name.clone()),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("read_xpt(): dataset must be a number from 1 or a name, got {other}"),
                None,
            ))
        }
    };
    let bytes = read_file_bytes(&path, "read_xpt")?;
    Ok(Value::Table(crate::xport::parse_xpt_bytes(&bytes, &which)?))
}

/// read_sas(path) — a SAS dataset (.sas7bdat), compressed or not.
fn builtin_read_sas(args: Vec<Value>) -> Result<Value> {
    let path = require_path(&args[0], "read_sas")?;
    let bytes = read_file_bytes(&path, "read_sas")?;
    Ok(Value::Table(crate::sas7bdat::parse_sas7bdat_bytes(&bytes)?))
}

/// read_mzml(path, {ms_level, peaks}) — the spectra of an mzML file, one row
/// each, with their peaks as `mz` and `intensity` lists unless `peaks: false`.
fn builtin_read_mzml(args: Vec<Value>) -> Result<Value> {
    let func = "read_mzml";
    let path = require_path(&args[0], func)?;
    let mut options = crate::mzml::SpectrumOptions {
        ms_levels: Vec::new(),
        peaks: true,
    };
    match args.get(1) {
        None => {}
        Some(Value::Record(r)) => {
            for (key, value) in r.iter() {
                match (key.as_str(), value) {
                    // 2.0 too: R writes every plain number so.
                    ("ms_level", level) if level.as_whole().is_some() => {
                        options.ms_levels = level.as_whole().into_iter().collect();
                    }
                    ("ms_level", Value::List(items)) => {
                        for item in items.iter() {
                            match item.as_whole() {
                                Some(n) => options.ms_levels.push(n),
                                None => {
                                    return Err(BioLangError::type_error(
                                        format!("{func}(): ms_level must be Int or a list of Int, got {item}"),
                                        None,
                                    ))
                                }
                            }
                        }
                    }
                    ("peaks", Value::Bool(b)) => options.peaks = *b,
                    ("ms_level", other) | ("peaks", other) => {
                        return Err(BioLangError::type_error(
                            format!("{func}(): {key} cannot be {other}"),
                            None,
                        ))
                    }
                    (other, _) => {
                        return Err(BioLangError::type_error(
                            format!(
                                "{func}(): unknown option '{other}' (expected: ms_level, peaks)"
                            ),
                            None,
                        ))
                    }
                }
            }
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("{func}(): options must be Record, got {}", other.type_of()),
                None,
            ))
        }
    }
    let bytes = read_file_bytes(&path, func)?;
    Ok(Value::Table(crate::mzml::parse_mzml_spectra(
        &bytes, options,
    )?))
}

/// mzml_chromatograms(path) — the chromatograms of an mzML file (TIC, SRM...).
fn builtin_mzml_chromatograms(args: Vec<Value>) -> Result<Value> {
    let path = require_path(&args[0], "mzml_chromatograms")?;
    let bytes = read_file_bytes(&path, "mzml_chromatograms")?;
    Ok(Value::Table(crate::mzml::parse_mzml_chromatograms(&bytes)?))
}

/// xpt_members(path) — the names of the datasets in a SAS transport file.
fn builtin_xpt_members(args: Vec<Value>) -> Result<Value> {
    let path = require_path(&args[0], "xpt_members")?;
    let names = crate::xport::xpt_member_names(&read_file_bytes(&path, "xpt_members")?)?;
    Ok(Value::List(
        names.into_iter().map(Value::Str).collect::<Vec<_>>().into(),
    ))
}

fn builtin_read_dta(args: Vec<Value>) -> Result<Value> {
    let path = require_path(&args[0], "read_dta")?;
    let bytes = read_file_bytes(&path, "read_dta")?;
    let table = parse_dta_bytes(&bytes)?;
    Ok(Value::Table(table))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_file_bytes(path: &str, func: &str) -> Result<Vec<u8>> {
    bl_core::memory::ensure_file(path, &format!("{func}()"))?;
    std::fs::read(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}(): cannot read '{path}': {e}"),
            None,
        )
    })
}

/// The browser has no filesystem: the bytes come from the host page (see
/// `browser_files`).
#[cfg(target_arch = "wasm32")]
pub(crate) fn read_file_bytes(path: &str, func: &str) -> Result<Vec<u8>> {
    crate::browser_files::read_registered(path, func)
}

// ===========================================================================
// Low-level endianness cursor
// ===========================================================================

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
    le: bool,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8], le: bool) -> Self {
        Self { data, pos: 0, le }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn ensure(&self, n: usize, ctx: &str) -> Result<()> {
        if self
            .pos
            .checked_add(n)
            .map(|end| end <= self.data.len())
            .unwrap_or(false)
        {
            Ok(())
        } else {
            Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("{ctx}: unexpected end of file at offset {}", self.pos),
                None,
            ))
        }
    }

    fn read_bytes(&mut self, n: usize, ctx: &str) -> Result<&'a [u8]> {
        self.ensure(n, ctx)?;
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn skip(&mut self, n: usize, ctx: &str) -> Result<()> {
        self.ensure(n, ctx)?;
        self.pos += n;
        Ok(())
    }

    fn read_u8(&mut self, ctx: &str) -> Result<u8> {
        Ok(self.read_bytes(1, ctx)?[0])
    }

    fn read_i8(&mut self, ctx: &str) -> Result<i8> {
        Ok(self.read_u8(ctx)? as i8)
    }

    fn read_u16(&mut self, ctx: &str) -> Result<u16> {
        let b: [u8; 2] = self.read_bytes(2, ctx)?.try_into().unwrap();
        Ok(if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }

    fn read_i16(&mut self, ctx: &str) -> Result<i16> {
        Ok(self.read_u16(ctx)? as i16)
    }

    fn read_u32(&mut self, ctx: &str) -> Result<u32> {
        let b: [u8; 4] = self.read_bytes(4, ctx)?.try_into().unwrap();
        Ok(if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    fn read_i32(&mut self, ctx: &str) -> Result<i32> {
        Ok(self.read_u32(ctx)? as i32)
    }

    fn read_u64(&mut self, ctx: &str) -> Result<u64> {
        let b: [u8; 8] = self.read_bytes(8, ctx)?.try_into().unwrap();
        Ok(if self.le {
            u64::from_le_bytes(b)
        } else {
            u64::from_be_bytes(b)
        })
    }

    #[cfg(feature = "zlib")]
    fn read_i64(&mut self, ctx: &str) -> Result<i64> {
        Ok(self.read_u64(ctx)? as i64)
    }

    fn read_f32(&mut self, ctx: &str) -> Result<f32> {
        Ok(f32::from_bits(self.read_u32(ctx)?))
    }

    fn read_f64(&mut self, ctx: &str) -> Result<f64> {
        Ok(f64::from_bits(self.read_u64(ctx)?))
    }
}

fn decode_text(bytes: &[u8]) -> String {
    let nul_trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(ix) => &bytes[..ix],
        None => bytes,
    };
    match std::str::from_utf8(nul_trimmed) {
        Ok(s) => s.trim_end_matches([' ', '\0', '\r', '\n']).to_string(),
        Err(_) => nul_trimmed
            .iter()
            .map(|&b| b as char)
            .collect::<String>()
            .trim_end_matches([' ', '\0', '\r', '\n'])
            .to_string(),
    }
}

pub(crate) fn number_to_value(x: f64) -> Value {
    if !x.is_finite() {
        return Value::Nil;
    }
    if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
        Value::Int(x as i64)
    } else {
        Value::Float(x)
    }
}

// ===========================================================================
// 1. SPSS System File (.sav / .zsav) pure-Rust parser
// ===========================================================================

#[derive(Debug, Clone)]
struct SavVarSlot {
    /// 1-based slot index in the SPSS dictionary (referenced by Record Type 4).
    slot_index: usize,
    /// `0` = numeric, `> 0` = string byte length, `-1` = continuation slot.
    var_type: i32,
    short_name: String,
    long_name: Option<String>,
    label: Option<String>,
    missing_values: Vec<MissingSpec>,
    value_labels: ValueLabelMap,
    measure: Option<MeasureLevel>,
    /// The print format word: type, width and decimals.
    print_fmt: i32,
}

#[derive(Debug, Clone)]
struct SavLogicalCol {
    name: String,
    /// Slot indices (0-based into case slots) belonging to this logical variable.
    slots: Vec<usize>,
    /// `0` = numeric; `> 0` = declared string byte width.
    string_width: usize,
    /// For a string: each segment as (slots it occupies, bytes of text in
    /// them). A string up to 255 bytes is one segment. A longer one is
    /// stored as several 255-byte segments, each padded out to 256 bytes of
    /// slots, and the padding byte is not part of the text.
    segments: Vec<(usize, usize)>,
    /// Set when the numbers in the column count time from an epoch.
    temporal: Option<Temporal>,
    meta: ColumnMeta,
}

/// Parse an SPSS `.sav` (or `.zsav` on native builds) byte buffer into a BioLang [`Table`]
/// complete with [`TableMeta`] variable labels, value labels, missing codes, and measurement levels.
pub fn parse_sav_bytes(bytes: &[u8]) -> Result<Table> {
    if bytes.len() < 176 {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            "read_sav(): file too short to be a valid SPSS .sav file (< 176 bytes)",
            None,
        ));
    }
    let magic = &bytes[0..4];
    if magic != b"$FL2" && magic != b"$FL3" {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!(
                "read_sav(): invalid SPSS magic {:?} (expected \"$FL2\" or \"$FL3\")",
                String::from_utf8_lossy(magic)
            ),
            None,
        ));
    }

    // Detect byte order from layout_code at offset 64 (must be 2 or 3).
    let layout_le = u32::from_le_bytes(bytes[64..68].try_into().unwrap());
    let layout_be = u32::from_be_bytes(bytes[64..68].try_into().unwrap());
    let le = if layout_le == 2 || layout_le == 3 {
        true
    } else if layout_be == 2 || layout_be == 3 {
        false
    } else {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("read_sav(): unsupported SPSS layout code {layout_le:#x}"),
            None,
        ));
    };

    let mut cur = Cursor::new(bytes, le);
    cur.pos = 68;
    let nominal_case_size = cur.read_i32("read_sav")? as usize;
    let compression = cur.read_i32("read_sav")?;
    let _weight_index = cur.read_i32("read_sav")?;
    let ncases = cur.read_i32("read_sav")?;
    let bias = cur.read_f64("read_sav")?;
    let _creation_date = cur.read_bytes(9, "read_sav")?;
    let _creation_time = cur.read_bytes(8, "read_sav")?;
    let file_label = decode_text(cur.read_bytes(64, "read_sav")?);
    cur.skip(3, "read_sav")?; // padding to 176

    let mut slots: Vec<SavVarSlot> = Vec::new();
    let mut sysmis: f64 = -f64::MAX;
    let mut long_names: HashMap<String, String> = HashMap::new();
    let mut very_long_strings: HashMap<String, usize> = HashMap::new();
    let mut display_measures: Vec<MeasureLevel> = Vec::new();
    let mut pending_val_labels: Vec<([u8; 8], String)> = Vec::new();
    let mut long_string_val_labels: HashMap<String, ValueLabelMap> = HashMap::new();

    loop {
        let rec_type = cur.read_i32("read_sav")?;
        match rec_type {
            2 => {
                // Variable Record
                let var_type = cur.read_i32("read_sav")?;
                let has_var_label = cur.read_i32("read_sav")?;
                let n_missing = cur.read_i32("read_sav")?;
                let print_fmt = cur.read_i32("read_sav")?;
                let _write_fmt = cur.read_i32("read_sav")?;
                let short_name = decode_text(cur.read_bytes(8, "read_sav")?);

                let label = if has_var_label == 1 {
                    let lbl_len = cur.read_i32("read_sav")?.max(0) as usize;
                    let raw = cur.read_bytes(lbl_len, "read_sav")?;
                    let padded = (lbl_len + 3) & !3;
                    if padded > lbl_len {
                        cur.skip(padded - lbl_len, "read_sav")?;
                    }
                    let txt = decode_text(raw);
                    if txt.is_empty() {
                        None
                    } else {
                        Some(txt)
                    }
                } else {
                    None
                };

                let mut missing_values = Vec::new();
                let abs_missing = n_missing.unsigned_abs() as usize;
                if abs_missing > 0 {
                    let mut raw_mv = Vec::with_capacity(abs_missing);
                    for _ in 0..abs_missing {
                        let b: [u8; 8] = cur.read_bytes(8, "read_sav")?.try_into().unwrap();
                        raw_mv.push(b);
                    }
                    if var_type == 0 {
                        let to_f = |b: [u8; 8]| -> f64 {
                            if le {
                                f64::from_le_bytes(b)
                            } else {
                                f64::from_be_bytes(b)
                            }
                        };
                        match n_missing {
                            1..=3 => {
                                for b in raw_mv {
                                    missing_values
                                        .push(MissingSpec::Value(number_to_value(to_f(b))));
                                }
                            }
                            -2 if raw_mv.len() >= 2 => {
                                let lo = to_f(raw_mv[0]);
                                let hi = to_f(raw_mv[1]);
                                missing_values.push(MissingSpec::Range {
                                    low: lo.min(hi),
                                    high: lo.max(hi),
                                });
                            }
                            -3 if raw_mv.len() >= 3 => {
                                let lo = to_f(raw_mv[0]);
                                let hi = to_f(raw_mv[1]);
                                missing_values.push(MissingSpec::Range {
                                    low: lo.min(hi),
                                    high: lo.max(hi),
                                });
                                missing_values
                                    .push(MissingSpec::Value(number_to_value(to_f(raw_mv[2]))));
                            }
                            _ => {}
                        }
                    } else if var_type > 0 {
                        for b in raw_mv {
                            let s = decode_text(&b);
                            missing_values.push(MissingSpec::Value(Value::Str(s)));
                        }
                    }
                }

                let slot_index = slots.len() + 1;
                slots.push(SavVarSlot {
                    slot_index,
                    var_type,
                    short_name,
                    long_name: None,
                    label,
                    missing_values,
                    value_labels: ValueLabelMap::new(),
                    measure: None,
                    print_fmt,
                });
            }
            3 => {
                // Value Label Record (followed by Record Type 4)
                let label_count = cur.read_i32("read_sav")?.max(0) as usize;
                pending_val_labels.clear();
                for _ in 0..label_count {
                    let val_bytes: [u8; 8] = cur.read_bytes(8, "read_sav")?.try_into().unwrap();
                    let lbl_len = cur.read_u8("read_sav")? as usize;
                    let lbl_raw = cur.read_bytes(lbl_len, "read_sav")?;
                    let total = 1 + lbl_len;
                    let pad = (8 - (total % 8)) % 8;
                    if pad > 0 {
                        cur.skip(pad, "read_sav")?;
                    }
                    pending_val_labels.push((val_bytes, decode_text(lbl_raw)));
                }
            }
            4 => {
                // Value Label Variables Record
                let var_count = cur.read_i32("read_sav")?.max(0) as usize;
                for _ in 0..var_count {
                    let target_slot = cur.read_i32("read_sav")? as usize;
                    if let Some(slot) = slots.iter_mut().find(|s| s.slot_index == target_slot) {
                        for (val_bytes, lbl) in &pending_val_labels {
                            let key = if slot.var_type == 0 {
                                let x = if le {
                                    f64::from_le_bytes(*val_bytes)
                                } else {
                                    f64::from_be_bytes(*val_bytes)
                                };
                                canonical_code_key(&number_to_value(x))
                            } else {
                                Some(decode_text(val_bytes))
                            };
                            if let Some(k) = key {
                                slot.value_labels.insert(k, lbl.clone());
                            }
                        }
                    }
                }
                pending_val_labels.clear();
            }
            6 => {
                // Document Record
                let n_lines = cur.read_i32("read_sav")?.max(0) as usize;
                cur.skip(n_lines * 80, "read_sav")?;
            }
            7 => {
                // Extension Record
                let subtype = cur.read_i32("read_sav")?;
                let size = cur.read_i32("read_sav")?.max(0) as usize;
                let count = cur.read_i32("read_sav")?.max(0) as usize;
                let payload = cur.read_bytes(size.saturating_mul(count), "read_sav")?;
                match subtype {
                    4 if payload.len() >= 24 => {
                        let mut pcur = Cursor::new(payload, le);
                        if let Ok(s) = pcur.read_f64("read_sav") {
                            sysmis = s;
                        }
                    }
                    11 if size == 4 && count > 0 => {
                        let n_non_cont = slots.iter().filter(|s| s.var_type >= 0).count();
                        let stride = if n_non_cont > 0 && count == n_non_cont * 3 {
                            3
                        } else if n_non_cont > 0 && count == n_non_cont * 2 {
                            2
                        } else {
                            3
                        };
                        let mut pcur = Cursor::new(payload, le);
                        let n_entries = count / stride;
                        for _ in 0..n_entries {
                            let m = pcur.read_i32("read_sav").unwrap_or(0);
                            for _ in 1..stride {
                                let _ = pcur.read_i32("read_sav");
                            }
                            let lv = match m {
                                1 => MeasureLevel::Nominal,
                                2 => MeasureLevel::Ordinal,
                                3 => MeasureLevel::Scale,
                                _ => MeasureLevel::Nominal,
                            };
                            display_measures.push(lv);
                        }
                    }
                    13 => {
                        // Long variable names: SHORT=LongName separated by \t
                        let text = decode_text(payload);
                        for pair in text.split('\t') {
                            if let Some((short, long)) = pair.split_once('=') {
                                let s = short.trim().to_ascii_uppercase();
                                let l = long.trim().to_string();
                                if !s.is_empty() && !l.is_empty() {
                                    long_names.insert(s, l);
                                }
                            }
                        }
                    }
                    14 => {
                        // Very long string lengths: SHORT=Length separated by \t
                        let text = decode_text(payload);
                        for pair in text.split('\t') {
                            if let Some((short, len_s)) = pair.split_once('=') {
                                if let Ok(len) = len_s.trim().parse::<usize>() {
                                    very_long_strings
                                        .insert(short.trim().to_ascii_uppercase(), len);
                                }
                            }
                        }
                    }
                    21 => {
                        // Long string value labels
                        let mut pcur = Cursor::new(payload, le);
                        while pcur.remaining() >= 4 {
                            let Ok(vname_len) = pcur.read_i32("read_sav") else {
                                break;
                            };
                            if vname_len <= 0 {
                                break;
                            }
                            let Ok(vname_bytes) = pcur.read_bytes(vname_len as usize, "read_sav")
                            else {
                                break;
                            };
                            let vname = decode_text(vname_bytes);
                            let Ok(_width) = pcur.read_i32("read_sav") else {
                                break;
                            };
                            let Ok(n_labels) = pcur.read_i32("read_sav") else {
                                break;
                            };
                            let mut map = ValueLabelMap::new();
                            for _ in 0..n_labels.max(0) {
                                let Ok(vlen) = pcur.read_i32("read_sav") else {
                                    break;
                                };
                                let Ok(vb) = pcur.read_bytes(vlen.max(0) as usize, "read_sav")
                                else {
                                    break;
                                };
                                let Ok(llen) = pcur.read_i32("read_sav") else {
                                    break;
                                };
                                let Ok(lb) = pcur.read_bytes(llen.max(0) as usize, "read_sav")
                                else {
                                    break;
                                };
                                map.insert(decode_text(vb), decode_text(lb));
                            }
                            if !map.is_empty() {
                                long_string_val_labels.insert(vname, map);
                            }
                        }
                    }
                    _ => {}
                }
            }
            999 => {
                // Dictionary termination record (4-byte filler = 0)
                let _filler = cur.read_i32("read_sav")?;
                break;
            }
            other => {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!(
                        "read_sav(): unexpected SPSS record type {other} at offset {}",
                        cur.pos - 4
                    ),
                    None,
                ));
            }
        }
    }

    // Apply display measures (subtype 11) and long names (subtype 13) to non-continuation slots
    let mut dm_iter = display_measures.into_iter();
    for slot in &mut slots {
        if slot.var_type >= 0 {
            if let Some(m) = dm_iter.next() {
                slot.measure = Some(m);
            }
            if let Some(ln) = long_names.get(&slot.short_name.to_ascii_uppercase()) {
                slot.long_name = Some(ln.clone());
            }
        }
    }

    // Group slots into logical columns (handling continuation slots and very-long strings)
    let mut logical_cols: Vec<SavLogicalCol> = Vec::new();
    let mut si = 0usize;
    while si < slots.len() {
        let slot = &slots[si];
        if slot.var_type < 0 {
            si += 1;
            continue;
        }
        let name = slot
            .long_name
            .clone()
            .unwrap_or_else(|| slot.short_name.clone());
        let mut col_slots = vec![si];
        let mut string_width = if slot.var_type > 0 {
            slot.var_type as usize
        } else {
            0
        };
        let mut meta = ColumnMeta {
            label: slot.label.clone(),
            value_labels: slot.value_labels.clone(),
            missing_values: slot.missing_values.clone(),
            measure: slot.measure,
        };
        if let Some(extra_vl) = long_string_val_labels.get(&name) {
            for (k, v) in extra_vl {
                meta.value_labels.insert(k.clone(), v.clone());
            }
        }

        let temporal = if slot.var_type == 0 {
            Temporal::from_spss_format(slot.print_fmt)
        } else {
            None
        };
        let mut segments = Vec::new();

        // Consume continuation slots (-1)
        si += 1;
        while si < slots.len() && slots[si].var_type == -1 {
            col_slots.push(si);
            si += 1;
        }
        if string_width > 0 {
            segments.push((col_slots.len(), string_width));
        }

        // If very long string (> 255 bytes), merge subsequent segments
        if let Some(&full_len) = very_long_strings.get(&slot.short_name.to_ascii_uppercase()) {
            string_width = full_len;
            let n_segments = (full_len + 251) / 252;
            for _ in 1..n_segments {
                if si < slots.len() && slots[si].var_type > 0 {
                    let width = slots[si].var_type as usize;
                    let first = col_slots.len();
                    col_slots.push(si);
                    si += 1;
                    while si < slots.len() && slots[si].var_type == -1 {
                        col_slots.push(si);
                        si += 1;
                    }
                    segments.push((col_slots.len() - first, width));
                }
            }
        }

        logical_cols.push(SavLogicalCol {
            name,
            slots: col_slots,
            string_width,
            segments,
            temporal,
            meta,
        });
    }

    let case_slots = if nominal_case_size > 0 {
        nominal_case_size
    } else {
        slots.len()
    };

    // Decode data section into flat stream of slot cells
    let raw_data = &bytes[cur.pos..];
    let decoded_rows = match compression {
        0 => decode_sav_uncompressed(raw_data, le, case_slots, ncases, sysmis, &logical_cols)?,
        1 => decode_sav_bytecode(
            raw_data,
            le,
            bias,
            case_slots,
            ncases,
            sysmis,
            &logical_cols,
        )?,
        2 => decode_sav_zlib(
            bytes,
            cur.pos,
            le,
            bias,
            case_slots,
            ncases,
            sysmis,
            &logical_cols,
        )?,
        other => {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_sav(): unsupported SPSS compression mode {other}"),
                None,
            ))
        }
    };

    // -1 stands for a writer that did not know the number.
    if ncases > 0 && case_slots > 0 && decoded_rows.len() < ncases as usize {
        return Err(sav_cut_short(format!(
            "the file says it has {ncases} cases and holds {}",
            decoded_rows.len()
        )));
    }

    let col_names: Vec<String> = logical_cols.iter().map(|c| c.name.clone()).collect();
    let mut meta = TableMeta {
        dataset_label: if file_label.is_empty() {
            None
        } else {
            Some(file_label)
        },
        columns: Default::default(),
    };
    let temporal: Vec<Option<Temporal>> = logical_cols.iter().map(|c| c.temporal).collect();
    let mut decoded_rows = decoded_rows;
    apply_temporal(&mut decoded_rows, &temporal);
    for c in logical_cols {
        if !c.meta.is_empty() {
            meta.columns.insert(c.name, c.meta);
        }
    }
    let meta_opt = if meta.is_empty() {
        None
    } else {
        Some(Arc::new(meta))
    };

    Ok(Table::new(col_names, decoded_rows).with_meta(meta_opt))
}

#[derive(Clone, Copy)]
enum SavSlotCell {
    Numeric(Option<f64>),
    Bytes([u8; 8]),
}

/// A column whose numbers count time from an epoch.
///
/// SPSS and Stata have no date type on disk: a date is a number and a display
/// format that says to show it as one. Read without the format, 2024-01-15 is
/// 13924656000 in one file and 23390 in the other. BioLang's date functions
/// work on ISO 8601 text, so that is what such a column becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Temporal {
    /// Seconds since 1582-10-14, shown as a date.
    SpssDate,
    /// Seconds since 1582-10-14, shown with the time of day.
    SpssDateTime,
    /// Days since 1960-01-01.
    StataDate,
    /// Milliseconds since 1960-01-01.
    StataDateTime,
    /// Days since 1960-01-01.
    SasDate,
    /// Seconds since 1960-01-01.
    SasDateTime,
}

/// 1582-10-14 and 1960-01-01, in days from 1970-01-01.
const SPSS_EPOCH_DAYS: i64 = -141_428;
const STATA_EPOCH_DAYS: i64 = -3_653;

impl Temporal {
    /// From the type code in an SPSS print format. Durations (TIME, DTIME,
    /// MTIME) and the names of weekdays and months stay numbers.
    fn from_spss_format(print_fmt: i32) -> Option<Temporal> {
        match (print_fmt >> 16) & 0xFF {
            // DATE, ADATE, JDATE, MOYR, QYR, WKYR, EDATE, SDATE
            20 | 23 | 24 | 28 | 29 | 30 | 38 | 39 => Some(Temporal::SpssDate),
            // DATETIME, YMDHMS
            22 | 41 => Some(Temporal::SpssDateTime),
            _ => None,
        }
    }

    /// From a Stata display format. Weekly, monthly, quarterly and yearly
    /// formats count other units and stay numbers.
    fn from_stata_format(format: &str) -> Option<Temporal> {
        let format = format
            .trim()
            .trim_start_matches('%')
            .trim_start_matches('-');
        if format.starts_with("td") || format.starts_with('d') {
            Some(Temporal::StataDate)
        } else if format.starts_with("tc") || format.starts_with("tC") {
            Some(Temporal::StataDateTime)
        } else {
            None
        }
    }

    /// The value as text, or `None` to leave a number that is no date alone.
    fn format(self, x: f64) -> Option<String> {
        // 1e15 is beyond year 9999 in every unit here (days, seconds,
        // milliseconds) and small enough to convert to a day count without
        // overflow.
        if !x.is_finite() || x.abs() > 1e15 {
            return None;
        }
        // (days from 1970-01-01, milliseconds into the day)
        let (days, millis) = match self {
            Temporal::SpssDate | Temporal::SpssDateTime => {
                let total = (x * 1000.0).round();
                let day = (total / 86_400_000.0).floor();
                (
                    day as i64 + SPSS_EPOCH_DAYS,
                    (total - day * 86_400_000.0) as i64,
                )
            }
            Temporal::StataDate | Temporal::SasDate => (x.floor() as i64 + STATA_EPOCH_DAYS, 0),
            Temporal::SasDateTime => {
                let total = (x * 1000.0).round();
                let day = (total / 86_400_000.0).floor();
                (
                    day as i64 + STATA_EPOCH_DAYS,
                    (total - day * 86_400_000.0) as i64,
                )
            }
            Temporal::StataDateTime => {
                let total = x.round();
                let day = (total / 86_400_000.0).floor();
                (
                    day as i64 + STATA_EPOCH_DAYS,
                    (total - day * 86_400_000.0) as i64,
                )
            }
        };
        let (year, month, day) = civil_from_days(days);
        if !(1..=9999).contains(&year) {
            return None;
        }
        let date = format!("{year:04}-{month:02}-{day:02}");
        match self {
            Temporal::SpssDate | Temporal::StataDate | Temporal::SasDate => Some(date),
            Temporal::SpssDateTime | Temporal::StataDateTime | Temporal::SasDateTime => {
                let seconds = millis / 1000;
                let (h, m, sec) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
                let fraction = millis % 1000;
                if fraction == 0 {
                    Some(format!("{date}T{h:02}:{m:02}:{sec:02}"))
                } else {
                    Some(format!("{date}T{h:02}:{m:02}:{sec:02}.{fraction:03}"))
                }
            }
        }
    }
}

/// The calendar date a number of days from 1970-01-01, in the proleptic
/// Gregorian calendar (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Rewrite the columns that hold dates, in place.
pub(crate) fn apply_temporal(rows: &mut [Vec<Value>], temporal: &[Option<Temporal>]) {
    if temporal.iter().all(Option::is_none) {
        return;
    }
    for row in rows {
        for (cell, kind) in row.iter_mut().zip(temporal) {
            let Some(kind) = kind else { continue };
            let number = match cell {
                Value::Int(n) => *n as f64,
                Value::Float(f) => *f,
                _ => continue,
            };
            if let Some(text) = kind.format(number) {
                *cell = Value::Str(text.into());
            }
        }
    }
}

fn is_sav_sysmis(x: f64, sysmis: f64) -> bool {
    !x.is_finite() || x == sysmis || x <= -1.79769313486231e308
}

fn assemble_sav_row(
    slot_cells: &[SavSlotCell],
    le: bool,
    sysmis: f64,
    cols: &[SavLogicalCol],
) -> Vec<Value> {
    let mut row = Vec::with_capacity(cols.len());
    for col in cols {
        if col.string_width == 0 {
            let cell = slot_cells
                .get(col.slots[0])
                .copied()
                .unwrap_or(SavSlotCell::Numeric(None));
            let val = match cell {
                SavSlotCell::Numeric(Some(x)) if !is_sav_sysmis(x, sysmis) => number_to_value(x),
                SavSlotCell::Numeric(_) => Value::Nil,
                SavSlotCell::Bytes(b) => {
                    let x = if le {
                        f64::from_le_bytes(b)
                    } else {
                        f64::from_be_bytes(b)
                    };
                    if is_sav_sysmis(x, sysmis) {
                        Value::Nil
                    } else {
                        number_to_value(x)
                    }
                }
            };
            row.push(val);
        } else {
            let mut buf = Vec::with_capacity(col.slots.len() * 8);
            let mut next = 0usize;
            for &(slot_count, width) in &col.segments {
                let start = buf.len();
                for &si in col.slots.iter().skip(next).take(slot_count) {
                    match slot_cells.get(si).copied() {
                        Some(SavSlotCell::Bytes(b)) => buf.extend_from_slice(&b),
                        Some(SavSlotCell::Numeric(Some(x))) => {
                            let b = if le { x.to_le_bytes() } else { x.to_be_bytes() };
                            buf.extend_from_slice(&b);
                        }
                        _ => buf.extend_from_slice(&[b' '; 8]),
                    }
                }
                next += slot_count;
                // Drop what pads the segment out to whole slots.
                buf.truncate(start + width.min(buf.len() - start));
            }
            if buf.len() > col.string_width {
                buf.truncate(col.string_width);
            }
            row.push(Value::Str(decode_text(&buf)));
        }
    }
    row
}

fn sav_cut_short(what: String) -> BioLangError {
    BioLangError::runtime(
        ErrorKind::IOError,
        format!("read_sav(): {what}; it is cut short or damaged"),
        None,
    )
}

fn decode_sav_uncompressed(
    data: &[u8],
    le: bool,
    case_slots: usize,
    ncases: i32,
    sysmis: f64,
    cols: &[SavLogicalCol],
) -> Result<Vec<Vec<Value>>> {
    if case_slots == 0 {
        return Ok(Vec::new());
    }
    let row_bytes = case_slots * 8;
    let max_rows = if ncases >= 0 {
        (ncases as usize).min(data.len() / row_bytes)
    } else {
        if !data.len().is_multiple_of(row_bytes) {
            return Err(sav_cut_short("the file ends inside a case".into()));
        }
        data.len() / row_bytes
    };
    let mut rows = Vec::with_capacity(max_rows);
    let mut cells = vec![SavSlotCell::Numeric(None); case_slots];
    for r in 0..max_rows {
        let base = r * row_bytes;
        for s in 0..case_slots {
            let chunk: [u8; 8] = data[base + s * 8..base + (s + 1) * 8].try_into().unwrap();
            cells[s] = SavSlotCell::Bytes(chunk);
        }
        bl_core::memory::room(&mut rows, "the result")?;
        rows.push(assemble_sav_row(&cells, le, sysmis, cols));
    }
    Ok(rows)
}

fn decode_sav_bytecode(
    data: &[u8],
    le: bool,
    bias: f64,
    case_slots: usize,
    ncases: i32,
    sysmis: f64,
    cols: &[SavLogicalCol],
) -> Result<Vec<Vec<Value>>> {
    if case_slots == 0 {
        return Ok(Vec::new());
    }
    let target_rows = if ncases >= 0 {
        Some(ncases as usize)
    } else {
        None
    };
    // A code of one byte is the least a value takes.
    let most = data.len() / case_slots;
    let mut rows = Vec::with_capacity(target_rows.unwrap_or(0).min(most));
    let mut cells = vec![SavSlotCell::Numeric(None); case_slots];
    let mut slot_pos = 0usize;
    let mut pos = 0usize;
    let mut cmd_buf = [0u8; 8];
    let mut cmd_ix = 8usize;

    loop {
        if let Some(t) = target_rows {
            if rows.len() >= t {
                break;
            }
        }
        if cmd_ix >= 8 {
            if pos + 8 > data.len() {
                break;
            }
            cmd_buf.copy_from_slice(&data[pos..pos + 8]);
            pos += 8;
            cmd_ix = 0;
        }
        let code = cmd_buf[cmd_ix];
        cmd_ix += 1;
        let cell = match code {
            0 => continue, // padding
            252 => break,
            253 => {
                if pos + 8 > data.len() {
                    break;
                }
                let b: [u8; 8] = data[pos..pos + 8].try_into().unwrap();
                pos += 8;
                SavSlotCell::Bytes(b)
            }
            254 => SavSlotCell::Bytes([b' '; 8]),
            255 => SavSlotCell::Numeric(None),
            1..=251 => SavSlotCell::Numeric(Some((code as f64) - bias)),
        };
        cells[slot_pos] = cell;
        slot_pos += 1;
        if slot_pos == case_slots {
            bl_core::memory::room(&mut rows, "the result")?;
            rows.push(assemble_sav_row(&cells, le, sysmis, cols));
            slot_pos = 0;
        }
    }
    if slot_pos != 0 {
        return Err(sav_cut_short("the file ends inside a case".into()));
    }
    Ok(rows)
}

#[cfg(feature = "zlib")]
fn decode_sav_zlib(
    full_file: &[u8],
    zheader_pos: usize,
    le: bool,
    bias: f64,
    case_slots: usize,
    ncases: i32,
    sysmis: f64,
    cols: &[SavLogicalCol],
) -> Result<Vec<Vec<Value>>> {
    use std::io::Read;

    let mut cur = Cursor::new(&full_file[zheader_pos..], le);
    let _zheader_ofs = cur.read_i64("read_sav")?;
    let ztrailer_ofs = cur.read_i64("read_sav")? as usize;
    let _ztrailer_len = cur.read_i64("read_sav")?;
    if ztrailer_ofs >= full_file.len() {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            "read_sav(): invalid .zsav trailer offset",
            None,
        ));
    }
    let mut tcur = Cursor::new(&full_file[ztrailer_ofs..], le);
    let _zbias = tcur.read_i64("read_sav")?;
    let _zero = tcur.read_i64("read_sav")?;
    let _block_size = tcur.read_i32("read_sav")?;
    let n_blocks = tcur.read_i32("read_sav")?.max(0) as usize;

    let mut decompressed = Vec::new();
    for _ in 0..n_blocks {
        let _uncomp_ofs = tcur.read_i64("read_sav")?;
        let comp_ofs = tcur.read_i64("read_sav")? as usize;
        let _uncomp_len = tcur.read_i32("read_sav")?;
        let comp_len = tcur.read_i32("read_sav")?.max(0) as usize;
        if comp_ofs + comp_len > full_file.len() {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                "read_sav(): truncated .zsav compressed block",
                None,
            ));
        }
        let mut decoder = flate2::read::ZlibDecoder::new(&full_file[comp_ofs..comp_ofs + comp_len]);
        decoder.read_to_end(&mut decompressed).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_sav(): zlib decompression failed: {e}"),
                None,
            )
        })?;
    }
    decode_sav_bytecode(&decompressed, le, bias, case_slots, ncases, sysmis, cols)
}

#[cfg(not(feature = "zlib"))]
fn decode_sav_zlib(
    _full_file: &[u8],
    _zheader_pos: usize,
    _le: bool,
    _bias: f64,
    _case_slots: usize,
    _ncases: i32,
    _sysmis: f64,
    _cols: &[SavLogicalCol],
) -> Result<Vec<Vec<Value>>> {
    Err(BioLangError::runtime(
        ErrorKind::IOError,
        "read_sav(): ZLIB-compressed .zsav files require native build",
        None,
    ))
}

// ===========================================================================
// 2. Stata Dataset (.dta) pure-Rust parser (versions 114, 115, 117, 118, 119)
// ===========================================================================

/// Parse a Stata `.dta` file (Stata 10–18, versions 114/115/117/118/119) into
/// a BioLang [`Table`] with full [`TableMeta`] (dataset label, variable labels,
/// value labels, and Stata system/extended missing `.` / `.a`–`.z` mapped to `Nil`).
pub fn parse_dta_bytes(bytes: &[u8]) -> Result<Table> {
    if bytes.starts_with(b"<stata_dta>") {
        parse_dta_modern(bytes)
    } else if !bytes.is_empty() && (bytes[0] == 114 || bytes[0] == 115) {
        parse_dta_classic(bytes)
    } else {
        Err(BioLangError::runtime(
            ErrorKind::IOError,
            "read_dta(): unrecognized Stata .dta header (supported versions: 114, 115, 117, 118, 119)",
            None,
        ))
    }
}

fn find_tag(haystack: &[u8], tag: &[u8], start: usize) -> Option<usize> {
    if tag.is_empty() || start + tag.len() > haystack.len() {
        return None;
    }
    haystack[start..]
        .windows(tag.len())
        .position(|w| w == tag)
        .map(|rel| start + rel)
}

fn extract_tag_slice<'a>(
    bytes: &'a [u8],
    open: &[u8],
    close: &[u8],
    start: usize,
) -> Result<&'a [u8]> {
    let open_ix = find_tag(bytes, open, start).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("read_dta(): missing tag {}", String::from_utf8_lossy(open)),
            None,
        )
    })?;
    let body_start = open_ix + open.len();
    let close_ix = find_tag(bytes, close, body_start).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!(
                "read_dta(): missing closing tag {}",
                String::from_utf8_lossy(close)
            ),
            None,
        )
    })?;
    Ok(&bytes[body_start..close_ix])
}

fn dta_byte_val(v: i8) -> Value {
    if v >= 101 {
        Value::Nil
    } else {
        Value::Int(v as i64)
    }
}

fn dta_int_val(v: i16) -> Value {
    if v >= 32741 {
        Value::Nil
    } else {
        Value::Int(v as i64)
    }
}

fn dta_long_val(v: i32) -> Value {
    if v >= 2_147_483_621 {
        Value::Nil
    } else {
        Value::Int(v as i64)
    }
}

fn dta_float_val(v: f32) -> Value {
    if !v.is_finite() || v >= 1.7014118e38_f32 {
        Value::Nil
    } else {
        Value::Float(v as f64)
    }
}

fn dta_double_val(v: f64) -> Value {
    if !v.is_finite() || v >= 8.988465674311579e307_f64 {
        Value::Nil
    } else {
        Value::Float(v)
    }
}

fn parse_dta_value_label_table(
    cur: &mut Cursor<'_>,
    labname_width: usize,
) -> Result<(String, ValueLabelMap)> {
    let _len = cur.read_u32("read_dta")?;
    let labname = decode_text(cur.read_bytes(labname_width, "read_dta")?);
    cur.skip(3, "read_dta")?; // 3 padding bytes
    let n = cur.read_u32("read_dta")? as usize;
    let txtlen = cur.read_u32("read_dta")? as usize;

    let mut offsets = Vec::with_capacity(n);
    for _ in 0..n {
        offsets.push(cur.read_u32("read_dta")? as usize);
    }
    let mut vals = Vec::with_capacity(n);
    for _ in 0..n {
        vals.push(cur.read_i32("read_dta")?);
    }
    let txt = cur.read_bytes(txtlen, "read_dta")?;

    let mut map = ValueLabelMap::new();
    for i in 0..n {
        let off = offsets[i];
        if off < txt.len() {
            let lbl = decode_text(&txt[off..]);
            map.insert(vals[i].to_string(), lbl);
        }
    }
    Ok((labname, map))
}

fn parse_dta_modern(bytes: &[u8]) -> Result<Table> {
    let header = extract_tag_slice(bytes, b"<header>", b"</header>", 0)?;
    let release_str = decode_text(extract_tag_slice(header, b"<release>", b"</release>", 0)?);
    let release: u16 = release_str.parse().map_err(|_| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("read_dta(): invalid Stata release '{release_str}'"),
            None,
        )
    })?;
    if !matches!(release, 117 | 118 | 119) {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!(
                "read_dta(): unsupported XML Stata release {release} (expected 117, 118, or 119)"
            ),
            None,
        ));
    }

    let bo_str = decode_text(extract_tag_slice(
        header,
        b"<byteorder>",
        b"</byteorder>",
        0,
    )?);
    let le = match bo_str.as_str() {
        "LSF" => true,
        "MSF" => false,
        other => {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_dta(): unknown Stata byteorder '{other}'"),
                None,
            ))
        }
    };

    let k_bytes = extract_tag_slice(header, b"<K>", b"</K>", 0)?;
    let mut kcur = Cursor::new(k_bytes, le);
    let nvar: usize = if release == 119 {
        kcur.read_u32("read_dta")? as usize
    } else {
        kcur.read_u16("read_dta")? as usize
    };

    let n_bytes = extract_tag_slice(header, b"<N>", b"</N>", 0)?;
    let mut ncur = Cursor::new(n_bytes, le);
    let nobs: usize = if release == 117 {
        ncur.read_u32("read_dta")? as usize
    } else {
        ncur.read_u64("read_dta")? as usize
    };

    let lbl_slice = extract_tag_slice(header, b"<label>", b"</label>", 0)?;
    let dataset_label = if !lbl_slice.is_empty() {
        let mut lcur = Cursor::new(lbl_slice, le);
        let len = if release == 117 {
            lcur.read_u8("read_dta")? as usize
        } else {
            lcur.read_u16("read_dta")? as usize
        };
        let raw = lcur.read_bytes(len.min(lcur.remaining()), "read_dta")?;
        let s = decode_text(raw);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    } else {
        None
    };

    // Sizes differ between 117 and 118/119
    let varname_w = if release == 117 { 33 } else { 129 };
    let vlbl_name_w = if release == 117 { 33 } else { 129 };
    let var_label_w = if release == 117 { 81 } else { 321 };

    let vtypes_slice = extract_tag_slice(bytes, b"<variable_types>", b"</variable_types>", 0)?;
    let mut vtcur = Cursor::new(vtypes_slice, le);
    let mut var_types = Vec::with_capacity(nvar);
    for _ in 0..nvar {
        var_types.push(vtcur.read_u16("read_dta")?);
    }

    let varnames_slice = extract_tag_slice(bytes, b"<varnames>", b"</varnames>", 0)?;
    let mut col_names = Vec::with_capacity(nvar);
    for i in 0..nvar {
        let off = i * varname_w;
        let end = (off + varname_w).min(varnames_slice.len());
        col_names.push(decode_text(&varnames_slice[off..end]));
    }

    // Display formats: `%td` marks a count of days as a date.
    let format_w = if release == 117 { 49 } else { 57 };
    let temporal: Vec<Option<Temporal>> =
        match extract_tag_slice(bytes, b"<formats>", b"</formats>", 0) {
            Ok(formats) => (0..nvar)
                .map(|i| {
                    let off = (i * format_w).min(formats.len());
                    let end = (off + format_w).min(formats.len());
                    Temporal::from_stata_format(&decode_text(&formats[off..end]))
                })
                .collect(),
            Err(_) => vec![None; nvar],
        };

    let vln_slice = extract_tag_slice(bytes, b"<value_label_names>", b"</value_label_names>", 0)?;
    let mut col_lbl_names = Vec::with_capacity(nvar);
    for i in 0..nvar {
        let off = i * vlbl_name_w;
        let end = (off + vlbl_name_w).min(vln_slice.len());
        col_lbl_names.push(decode_text(&vln_slice[off..end]));
    }

    let vlbls_slice = extract_tag_slice(bytes, b"<variable_labels>", b"</variable_labels>", 0)?;
    let mut col_var_labels = Vec::with_capacity(nvar);
    for i in 0..nvar {
        let off = i * var_label_w;
        let end = (off + var_label_w).min(vlbls_slice.len());
        let s = decode_text(&vlbls_slice[off..end]);
        col_var_labels.push(if s.is_empty() { None } else { Some(s) });
    }

    // Parse optional <strls> GSO table for strL (type 32768) columns
    let mut strls_map: HashMap<(u32, u64), String> = HashMap::new();
    if let Ok(strls_slice) = extract_tag_slice(bytes, b"<strls>", b"</strls>", 0) {
        let mut scur = Cursor::new(strls_slice, le);
        while scur.remaining() >= 20 {
            let tag = scur.read_bytes(3, "read_dta")?;
            if tag != b"GSO" {
                break;
            }
            let v = scur.read_u32("read_dta")?;
            let o = if release == 117 {
                scur.read_u32("read_dta")? as u64
            } else {
                scur.read_u64("read_dta")?
            };
            let t = scur.read_u8("read_dta")?;
            let len = scur.read_u32("read_dta")? as usize;
            let raw = scur.read_bytes(len, "read_dta")?;
            let s = if t == 129 {
                decode_text(raw)
            } else {
                String::from_utf8_lossy(raw).to_string()
            };
            strls_map.insert((v, o), s);
        }
    }

    // Parse <data> rows
    let data_slice = extract_tag_slice(bytes, b"<data>", b"</data>", 0)?;
    let mut dcur = Cursor::new(data_slice, le);
    let mut rows = Vec::with_capacity(nobs);
    for _ in 0..nobs {
        let mut row = Vec::with_capacity(nvar);
        for &vt in &var_types {
            let val = match vt {
                65530 => dta_byte_val(dcur.read_i8("read_dta")?),
                65529 => dta_int_val(dcur.read_i16("read_dta")?),
                65528 => dta_long_val(dcur.read_i32("read_dta")?),
                65527 => dta_float_val(dcur.read_f32("read_dta")?),
                65526 => dta_double_val(dcur.read_f64("read_dta")?),
                32768 => {
                    // strL 8-byte reference (v, o)
                    let (v, o) = if release == 117 {
                        let v = dcur.read_u32("read_dta")?;
                        let o = dcur.read_u32("read_dta")? as u64;
                        (v, o)
                    } else {
                        let raw = dcur.read_bytes(8, "read_dta")?;
                        let v = u16::from_le_bytes([raw[0], raw[1]]) as u32;
                        let mut ob = [0u8; 8];
                        ob[..6].copy_from_slice(&raw[2..8]);
                        let o = u64::from_le_bytes(ob);
                        (v, o)
                    };
                    Value::Str(strls_map.get(&(v, o)).cloned().unwrap_or_default())
                }
                1..=2045 => {
                    let s = decode_text(dcur.read_bytes(vt as usize, "read_dta")?);
                    Value::Str(s)
                }
                other => {
                    return Err(BioLangError::runtime(
                        ErrorKind::IOError,
                        format!("read_dta(): unsupported Stata variable type code {other}"),
                        None,
                    ))
                }
            };
            row.push(val);
        }
        bl_core::memory::room(&mut rows, "the result")?;
        rows.push(row);
    }

    // Parse <value_labels>
    let mut label_tables: HashMap<String, ValueLabelMap> = HashMap::new();
    if let Ok(vl_section) = extract_tag_slice(bytes, b"<value_labels>", b"</value_labels>", 0) {
        let mut pos = 0usize;
        while let Some(lbl_open) = find_tag(vl_section, b"<lbl>", pos) {
            let body_start = lbl_open + 5;
            let Some(lbl_close) = find_tag(vl_section, b"</lbl>", body_start) else {
                break;
            };
            let mut lcur = Cursor::new(&vl_section[body_start..lbl_close], le);
            if let Ok((name, map)) = parse_dta_value_label_table(&mut lcur, vlbl_name_w) {
                label_tables.insert(name, map);
            }
            pos = lbl_close + 6;
        }
    }

    let meta_opt = build_dta_meta(
        dataset_label,
        &col_names,
        &col_var_labels,
        &col_lbl_names,
        &label_tables,
        &var_types,
    );
    let mut rows = rows;
    apply_temporal(&mut rows, &temporal);
    Ok(Table::new(col_names, rows).with_meta(meta_opt))
}

fn parse_dta_classic(bytes: &[u8]) -> Result<Table> {
    if bytes.len() < 109 {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            "read_dta(): classic Stata .dta file truncated (< 109 bytes)",
            None,
        ));
    }
    let byteorder = bytes[1];
    let le = match byteorder {
        1 => false, // HILO (big-endian)
        2 => true,  // LOHI (little-endian)
        other => {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_dta(): invalid classic Stata byteorder {other}"),
                None,
            ))
        }
    };

    let mut cur = Cursor::new(bytes, le);
    cur.pos = 4; // ds_format, byteorder, filetype, unused
    let nvar = cur.read_u16("read_dta")? as usize;
    let nobs = cur.read_u32("read_dta")? as usize;
    let ds_lbl = decode_text(cur.read_bytes(81, "read_dta")?);
    let dataset_label = if ds_lbl.is_empty() {
        None
    } else {
        Some(ds_lbl)
    };
    let _timestamp = cur.read_bytes(18, "read_dta")?;

    let mut var_types_u8 = Vec::with_capacity(nvar);
    for _ in 0..nvar {
        var_types_u8.push(cur.read_u8("read_dta")?);
    }

    let mut col_names = Vec::with_capacity(nvar);
    for _ in 0..nvar {
        col_names.push(decode_text(cur.read_bytes(33, "read_dta")?));
    }
    // srtlist: (nvar + 1) * 2 bytes
    cur.skip((nvar + 1) * 2, "read_dta")?;
    // fmtlist: nvar * 49 bytes. `%td` marks a count of days as a date.
    let mut temporal = Vec::with_capacity(nvar);
    for _ in 0..nvar {
        temporal.push(Temporal::from_stata_format(&decode_text(
            cur.read_bytes(49, "read_dta")?,
        )));
    }

    let mut col_lbl_names = Vec::with_capacity(nvar);
    for _ in 0..nvar {
        col_lbl_names.push(decode_text(cur.read_bytes(33, "read_dta")?));
    }
    let mut col_var_labels = Vec::with_capacity(nvar);
    for _ in 0..nvar {
        let s = decode_text(cur.read_bytes(81, "read_dta")?);
        col_var_labels.push(if s.is_empty() { None } else { Some(s) });
    }

    // Expansion fields: loop until data_type == 0 && len == 0
    loop {
        let dtype = cur.read_u8("read_dta")?;
        let elen = cur.read_u32("read_dta")? as usize;
        if dtype == 0 && elen == 0 {
            break;
        }
        cur.skip(elen, "read_dta")?;
    }

    // Data rows
    let mut rows = Vec::with_capacity(nobs);
    for _ in 0..nobs {
        let mut row = Vec::with_capacity(nvar);
        for &vt in &var_types_u8 {
            let val = match vt {
                251 => dta_byte_val(cur.read_i8("read_dta")?),
                252 => dta_int_val(cur.read_i16("read_dta")?),
                253 => dta_long_val(cur.read_i32("read_dta")?),
                254 => dta_float_val(cur.read_f32("read_dta")?),
                255 => dta_double_val(cur.read_f64("read_dta")?),
                1..=244 => Value::Str(decode_text(cur.read_bytes(vt as usize, "read_dta")?)),
                other => {
                    return Err(BioLangError::runtime(
                        ErrorKind::IOError,
                        format!("read_dta(): unsupported classic Stata type byte {other}"),
                        None,
                    ))
                }
            };
            row.push(val);
        }
        bl_core::memory::room(&mut rows, "the result")?;
        rows.push(row);
    }

    // Trailing value labels
    let mut label_tables: HashMap<String, ValueLabelMap> = HashMap::new();
    while cur.remaining() >= 48 {
        match parse_dta_value_label_table(&mut cur, 33) {
            Ok((name, map)) if !name.is_empty() => {
                label_tables.insert(name, map);
            }
            _ => break,
        }
    }

    let mapped_types: Vec<u16> = var_types_u8
        .iter()
        .map(|&b| match b {
            251 => 65530,
            252 => 65529,
            253 => 65528,
            254 => 65527,
            255 => 65526,
            n => n as u16,
        })
        .collect();

    let meta_opt = build_dta_meta(
        dataset_label,
        &col_names,
        &col_var_labels,
        &col_lbl_names,
        &label_tables,
        &mapped_types,
    );
    let mut rows = rows;
    apply_temporal(&mut rows, &temporal);
    Ok(Table::new(col_names, rows).with_meta(meta_opt))
}

fn build_dta_meta(
    dataset_label: Option<String>,
    col_names: &[String],
    col_var_labels: &[Option<String>],
    col_lbl_names: &[String],
    label_tables: &HashMap<String, ValueLabelMap>,
    var_types: &[u16],
) -> Option<Arc<TableMeta>> {
    let mut meta = TableMeta {
        dataset_label,
        columns: Default::default(),
    };
    for i in 0..col_names.len() {
        let vl = col_lbl_names
            .get(i)
            .and_then(|ln| {
                if ln.is_empty() {
                    None
                } else {
                    label_tables.get(ln)
                }
            })
            .cloned()
            .unwrap_or_default();
        let is_numeric = matches!(var_types.get(i).copied().unwrap_or(0), 65526..=65530);
        let measure = if !vl.is_empty() || !is_numeric {
            Some(MeasureLevel::Nominal)
        } else {
            Some(MeasureLevel::Scale)
        };
        let cm = ColumnMeta {
            label: col_var_labels.get(i).cloned().flatten(),
            value_labels: vl,
            missing_values: Vec::new(),
            measure,
        };
        if !cm.is_empty() {
            meta.columns.insert(col_names[i].clone(), cm);
        }
    }
    if meta.is_empty() {
        None
    } else {
        Some(Arc::new(meta))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table_ops::call_table_builtin;

    /// A sentinel or damaged value in a date column is no date; converting
    /// it to a day count must not overflow.
    #[test]
    fn numbers_far_outside_the_calendar_stay_numbers() {
        let kinds = [
            Temporal::SpssDate,
            Temporal::SpssDateTime,
            Temporal::StataDate,
            Temporal::StataDateTime,
            Temporal::SasDate,
            Temporal::SasDateTime,
        ];
        for kind in kinds {
            for x in [f64::MAX, f64::MIN, -9.2e18, 9.2e18, 1e300, -1e17] {
                assert_eq!(kind.format(x), None, "{kind:?} {x}");
            }
        }
    }

    /// Build a genuine binary SPSS `.sav` fixture (bytecode-compressed, with
    /// long variable names, variable labels, value labels, declared missing code 99,
    /// SYSMIS, and display measurement levels).
    fn build_test_sav_bytes() -> Vec<u8> {
        let mut buf = Vec::new();
        // Record 1: 176-byte header
        buf.extend_from_slice(b"$FL2");
        let prod = b"@(#) SPSS DATA FILE biolang-test";
        buf.extend_from_slice(prod);
        buf.resize(64, b' ');
        buf.extend_from_slice(&2i32.to_le_bytes()); // layout_code = 2 (LE)
        buf.extend_from_slice(&3i32.to_le_bytes()); // nominal_case_size = 3 slots
        buf.extend_from_slice(&1i32.to_le_bytes()); // compression = 1 (bytecode)
        buf.extend_from_slice(&0i32.to_le_bytes()); // weight_index = 0
        buf.extend_from_slice(&3i32.to_le_bytes()); // ncases = 3
        buf.extend_from_slice(&100.0f64.to_le_bytes()); // bias = 100.0
        buf.extend_from_slice(b"05 Dec 26"); // creation_date (9)
        buf.extend_from_slice(b"12:00:00"); // creation_time (8)
        let flbl = b"District Health Survey";
        buf.extend_from_slice(flbl);
        buf.resize(173, b' ');
        buf.extend_from_slice(&[0u8; 3]);
        assert_eq!(buf.len(), 176);

        // Variable 1: SEX (numeric, labeled, nominal)
        buf.extend_from_slice(&2i32.to_le_bytes()); // rec_type 2
        buf.extend_from_slice(&0i32.to_le_bytes()); // numeric
        buf.extend_from_slice(&1i32.to_le_bytes()); // has_var_label
        buf.extend_from_slice(&0i32.to_le_bytes()); // n_missing = 0
        buf.extend_from_slice(&0x0005_0800i32.to_le_bytes()); // print fmt F8.0
        buf.extend_from_slice(&0x0005_0800i32.to_le_bytes()); // write fmt F8.0
        buf.extend_from_slice(b"SEX     ");
        let lbl1 = b"Respondent Sex";
        buf.extend_from_slice(&(lbl1.len() as i32).to_le_bytes());
        buf.extend_from_slice(lbl1);
        while buf.len() % 4 != 0 {
            buf.push(b' ');
        }

        // Variable 2: AGE (numeric, missing code 99, scale)
        buf.extend_from_slice(&2i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes()); // 1 discrete missing code (99)
        buf.extend_from_slice(&0x0005_0800i32.to_le_bytes());
        buf.extend_from_slice(&0x0005_0800i32.to_le_bytes());
        buf.extend_from_slice(b"AGE     ");
        let lbl2 = b"Age in years";
        buf.extend_from_slice(&(lbl2.len() as i32).to_le_bytes());
        buf.extend_from_slice(lbl2);
        while buf.len() % 4 != 0 {
            buf.push(b' ');
        }
        buf.extend_from_slice(&99.0f64.to_le_bytes());

        // Variable 3: SITE (8-byte string)
        buf.extend_from_slice(&2i32.to_le_bytes());
        buf.extend_from_slice(&8i32.to_le_bytes()); // string width 8
        buf.extend_from_slice(&0i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
        buf.extend_from_slice(&0x0001_0800i32.to_le_bytes());
        buf.extend_from_slice(&0x0001_0800i32.to_le_bytes());
        buf.extend_from_slice(b"SITE    ");

        // Record 3 + 4: Value labels for SEX (slot 1): 1=Male, 2=Female
        buf.extend_from_slice(&3i32.to_le_bytes());
        buf.extend_from_slice(&2i32.to_le_bytes()); // 2 labels
        for (code, label) in [(1.0f64, "Male"), (2.0f64, "Female")] {
            buf.extend_from_slice(&code.to_le_bytes());
            buf.push(label.len() as u8);
            buf.extend_from_slice(label.as_bytes());
            let pad = (8 - ((1 + label.len()) % 8)) % 8;
            buf.extend(std::iter::repeat_n(b' ', pad));
        }
        buf.extend_from_slice(&4i32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes()); // 1 variable
        buf.extend_from_slice(&1i32.to_le_bytes()); // slot index 1 (SEX)

        // Record 7 subtype 11: display parameters [measure, width, align] x 3 vars
        buf.extend_from_slice(&7i32.to_le_bytes());
        buf.extend_from_slice(&11i32.to_le_bytes());
        buf.extend_from_slice(&4i32.to_le_bytes());
        buf.extend_from_slice(&9i32.to_le_bytes());
        for m in [1i32, 3i32, 1i32] {
            buf.extend_from_slice(&m.to_le_bytes()); // measure
            buf.extend_from_slice(&8i32.to_le_bytes()); // width
            buf.extend_from_slice(&0i32.to_le_bytes()); // align
        }

        // Record 7 subtype 13: long variable names
        let lnames = b"SEX=sex\tAGE=age_years\tSITE=clinic_site";
        buf.extend_from_slice(&7i32.to_le_bytes());
        buf.extend_from_slice(&13i32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&(lnames.len() as i32).to_le_bytes());
        buf.extend_from_slice(lnames);

        // Record 999: dictionary termination
        buf.extend_from_slice(&999i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());

        // Data section (bytecode compressed, bias=100):
        // Row 1: sex=1 (101), age=40 (140), site="North   " (253)
        // Row 2: sex=2 (102), age=99 (199 -> declared missing!), site="South   " (253)
        // Row 3: sex=1 (101), age=60 (160), site=SYSMIS? No, "East    " (253)
        // Cluster 1 (8 commands): [101, 140, 253, 102, 199, 253, 101, 160]
        buf.extend_from_slice(&[101, 140, 253, 102, 199, 253, 101, 160]);
        buf.extend_from_slice(b"North   ");
        buf.extend_from_slice(b"South   ");
        // Cluster 2: [253, 252, 0, 0, 0, 0, 0, 0]
        buf.extend_from_slice(&[253, 252, 0, 0, 0, 0, 0, 0]);
        buf.extend_from_slice(b"East    ");

        buf
    }

    #[test]
    fn parses_spss_sav_with_variable_dictionary_and_missing_codes() {
        let bytes = build_test_sav_bytes();
        let tbl = parse_sav_bytes(&bytes).unwrap();

        assert_eq!(tbl.columns, vec!["sex", "age_years", "clinic_site"]);
        assert_eq!(tbl.num_rows(), 3);
        assert_eq!(
            tbl.meta.as_ref().and_then(|m| m.dataset_label.as_deref()),
            Some("District Health Survey")
        );

        let sex_meta = tbl.col_meta("sex").unwrap();
        assert_eq!(sex_meta.label.as_deref(), Some("Respondent Sex"));
        assert_eq!(sex_meta.measure, Some(MeasureLevel::Nominal));
        assert_eq!(
            sex_meta.value_labels.get("1").map(String::as_str),
            Some("Male")
        );
        assert_eq!(
            sex_meta.value_labels.get("2").map(String::as_str),
            Some("Female")
        );

        let age_meta = tbl.col_meta("age_years").unwrap();
        assert_eq!(age_meta.label.as_deref(), Some("Age in years"));
        assert_eq!(age_meta.measure, Some(MeasureLevel::Scale));
        assert!(tbl.is_missing(1, &Value::Int(99)));

        // Because 99 is declared missing in the .sav dictionary, col_mean(age_years)
        // must average only 40 and 60 -> 50.0 (not 66.33!).
        let mean = call_table_builtin(
            "col_mean",
            vec![Value::Table(tbl.clone()), Value::Str("age_years".into())],
        )
        .unwrap();
        match mean {
            Value::Float(m) => assert!((m - 50.0).abs() < 1e-9, "got {m}"),
            other => panic!("expected Float, got {other:?}"),
        }

        // String column values
        assert_eq!(tbl.rows[0][2], Value::Str("North".into()));
        assert_eq!(tbl.rows[2][2], Value::Str("East".into()));
    }

    /// Build a genuine Stata 118 binary `.dta` fixture with variable labels,
    /// value labels, numeric + string columns, and a Stata missing value (`.`).
    fn build_test_dta_118_bytes() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"<stata_dta><header>");
        buf.extend_from_slice(b"<release>118</release>");
        buf.extend_from_slice(b"<byteorder>LSF</byteorder>");
        buf.extend_from_slice(b"<K>");
        buf.extend_from_slice(&3u16.to_le_bytes()); // 3 vars
        buf.extend_from_slice(b"</K><N>");
        buf.extend_from_slice(&3u64.to_le_bytes()); // 3 obs
        buf.extend_from_slice(b"</N><label>");
        let dlabel = b"Clinic Cohort 2026";
        buf.extend_from_slice(&(dlabel.len() as u16).to_le_bytes());
        buf.extend_from_slice(dlabel);
        buf.extend_from_slice(b"</label><timestamp></timestamp></header>");

        // <variable_types>: byte (65530), double (65526), str6 (6)
        buf.extend_from_slice(b"<variable_types>");
        buf.extend_from_slice(&65530u16.to_le_bytes());
        buf.extend_from_slice(&65526u16.to_le_bytes());
        buf.extend_from_slice(&6u16.to_le_bytes());
        buf.extend_from_slice(b"</variable_types>");

        // <varnames> (129 bytes each)
        buf.extend_from_slice(b"<varnames>");
        for name in ["vaccinated", "bmi", "region"] {
            let mut slot = [0u8; 129];
            slot[..name.len()].copy_from_slice(name.as_bytes());
            buf.extend_from_slice(&slot);
        }
        buf.extend_from_slice(b"</varnames>");

        // <value_label_names> (129 bytes each)
        buf.extend_from_slice(b"<value_label_names>");
        for lname in ["yn_lbl", "", ""] {
            let mut slot = [0u8; 129];
            slot[..lname.len()].copy_from_slice(lname.as_bytes());
            buf.extend_from_slice(&slot);
        }
        buf.extend_from_slice(b"</value_label_names>");

        // <variable_labels> (321 bytes each)
        buf.extend_from_slice(b"<variable_labels>");
        for vlbl in [
            "Vaccination status",
            "Body mass index (kg/m2)",
            "Region code",
        ] {
            let mut slot = [0u8; 321];
            slot[..vlbl.len()].copy_from_slice(vlbl.as_bytes());
            buf.extend_from_slice(&slot);
        }
        buf.extend_from_slice(b"</variable_labels>");

        // <data>: 3 rows (row 2 has Stata missing byte = 101 and missing double = 9e307)
        buf.extend_from_slice(b"<data>");
        // Row 1: 1, 24.5, "Metro\0"
        buf.push(1u8);
        buf.extend_from_slice(&24.5f64.to_le_bytes());
        buf.extend_from_slice(b"Metro\0");
        // Row 2: 0, 28.0, "Rural\0"
        buf.push(0u8);
        buf.extend_from_slice(&28.0f64.to_le_bytes());
        buf.extend_from_slice(b"Rural\0");
        // Row 3: missing byte (101 = '.'), missing double (9.0e307), "Rural\0"
        buf.push(101u8);
        buf.extend_from_slice(&9.0e307_f64.to_le_bytes());
        buf.extend_from_slice(b"Rural\0");
        buf.extend_from_slice(b"</data>");

        // <value_labels>: yn_lbl -> {0: "No", 1: "Yes"}
        buf.extend_from_slice(b"<value_labels><lbl>");
        let txt = b"No\0Yes\0";
        let payload_len = (4 + 4 + 2 * 4 + 2 * 4 + txt.len()) as u32;
        buf.extend_from_slice(&payload_len.to_le_bytes());
        let mut ln = [0u8; 129];
        ln[..6].copy_from_slice(b"yn_lbl");
        buf.extend_from_slice(&ln);
        buf.extend_from_slice(&[0u8; 3]);
        buf.extend_from_slice(&2u32.to_le_bytes()); // n = 2
        buf.extend_from_slice(&(txt.len() as u32).to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // off[0] = 0 ("No")
        buf.extend_from_slice(&3u32.to_le_bytes()); // off[1] = 3 ("Yes")
        buf.extend_from_slice(&0i32.to_le_bytes()); // val[0] = 0
        buf.extend_from_slice(&1i32.to_le_bytes()); // val[1] = 1
        buf.extend_from_slice(txt);
        buf.extend_from_slice(b"</lbl></value_labels></stata_dta>");

        buf
    }

    #[test]
    fn parses_stata_118_dta_with_labels_and_missing_values() {
        let bytes = build_test_dta_118_bytes();
        let tbl = parse_dta_bytes(&bytes).unwrap();

        assert_eq!(tbl.columns, vec!["vaccinated", "bmi", "region"]);
        assert_eq!(tbl.num_rows(), 3);
        assert_eq!(
            tbl.meta.as_ref().and_then(|m| m.dataset_label.as_deref()),
            Some("Clinic Cohort 2026")
        );

        assert_eq!(tbl.rows[0][0], Value::Int(1));
        assert_eq!(tbl.rows[1][0], Value::Int(0));
        assert_eq!(tbl.rows[2][0], Value::Nil); // Stata '.' byte missing
        assert_eq!(tbl.rows[2][1], Value::Nil); // Stata '.' double missing
        assert_eq!(tbl.rows[0][2], Value::Str("Metro".into()));

        let vax = tbl.col_meta("vaccinated").unwrap();
        assert_eq!(vax.label.as_deref(), Some("Vaccination status"));
        assert_eq!(vax.value_labels.get("0").map(String::as_str), Some("No"));
        assert_eq!(vax.value_labels.get("1").map(String::as_str), Some("Yes"));
        assert_eq!(vax.measure, Some(MeasureLevel::Nominal));

        let bmi = tbl.col_meta("bmi").unwrap();
        assert_eq!(bmi.label.as_deref(), Some("Body mass index (kg/m2)"));
        assert_eq!(bmi.measure, Some(MeasureLevel::Scale));
    }
}
