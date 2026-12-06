//! Excel and OpenDocument spreadsheets: `.xlsx`, `.xlsm`, `.xlsb`, `.xls`
//! and `.ods`, read with the pure-Rust `calamine` crate.
//!
//! - `read_excel(path, {sheet, skip, header}?)` -> Table
//! - `excel_sheets(path)` -> List of sheet names
//!
//! A column of whole numbers becomes Int and other numbers Float, as
//! `read_csv` types them. Dates become ISO text, `2025-12-20`, or
//! `2025-12-20T08:30:00` when any cell in the column has a time of day, which
//! the date functions accept. Empty cells, empty text and cells holding an
//! Excel error (`#N/A`, `#DIV/0!`) are nil, as R's readxl reads them.
//!
//! Held to readxl in `tests/excel_tests.rs`.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};

pub fn excel_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_excel", Arity::Range(1, 2)),
        ("excel_sheets", Arity::Exact(1)),
    ]
}

pub fn is_excel_builtin(name: &str) -> bool {
    matches!(name, "read_excel" | "excel_sheets")
}

pub fn call_excel_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "read_excel" => read_excel(&args),
        "excel_sheets" => excel_sheets(&args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown Excel builtin '{name}'"),
            None,
        )),
    }
}

fn bad(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, message, None)
}

fn require_path(value: &Value, func: &str) -> Result<String> {
    match value {
        Value::Str(s) => Ok(s.as_str().to_string()),
        other => Err(bad(format!(
            "{func}(): the path must be text, got {}",
            other.type_of()
        ))),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_file_bytes(path: &str, func: &str) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}(): cannot read '{path}': {e}"),
            None,
        )
    })
}

#[cfg(target_arch = "wasm32")]
fn read_file_bytes(path: &str, func: &str) -> Result<Vec<u8>> {
    Err(BioLangError::runtime(
        ErrorKind::IOError,
        format!("{func}(): the browser build cannot open '{path}' by path; load the file's bytes instead"),
        None,
    ))
}

/// Which sheet to read.
pub enum SheetChoice {
    First,
    Named(String),
    /// 1-based, as Excel's tabs are counted.
    Position(usize),
}

pub struct ReadOptions {
    pub sheet: SheetChoice,
    pub skip: usize,
    pub header: bool,
}

fn read_excel(args: &[Value]) -> Result<Value> {
    let path = require_path(&args[0], "read_excel")?;
    let mut options = ReadOptions {
        sheet: SheetChoice::First,
        skip: 0,
        header: true,
    };
    match args.get(1) {
        None => {}
        Some(Value::Record(record)) => {
            for (key, value) in record.iter() {
                match (key.as_str(), value) {
                    ("sheet", Value::Str(name)) => options.sheet = SheetChoice::Named(name.as_str().to_string()),
                    ("sheet", Value::Int(n)) if *n >= 1 => options.sheet = SheetChoice::Position(*n as usize),
                    ("sheet", _) => {
                        return Err(bad(
                            "read_excel(): sheet must be a sheet's name or its position counting from 1".into(),
                        ))
                    }
                    ("skip", Value::Int(n)) if *n >= 0 => options.skip = *n as usize,
                    ("skip", _) => {
                        return Err(bad("read_excel(): skip must be a number of rows, 0 or more".into()))
                    }
                    ("header", Value::Bool(b)) => options.header = *b,
                    ("header", _) => return Err(bad("read_excel(): header must be true or false".into())),
                    (other, _) => {
                        return Err(bad(format!(
                            "read_excel(): unknown option '{other}'; the options are sheet, skip and header"
                        )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(bad(format!(
                "read_excel(): options must be a record such as {{sheet: \"cases\"}}, got {}",
                other.type_of()
            )))
        }
    }
    let bytes = read_file_bytes(&path, "read_excel")?;
    parse_excel_bytes(bytes, &options).map(Value::Table)
}

fn excel_sheets(args: &[Value]) -> Result<Value> {
    let path = require_path(&args[0], "excel_sheets")?;
    let bytes = read_file_bytes(&path, "excel_sheets")?;
    let names = sheet_names(bytes)?;
    Ok(Value::List(
        names
            .into_iter()
            .map(|n| Value::Str(n.into()))
            .collect::<Vec<_>>()
            .into(),
    ))
}

#[cfg(feature = "excel")]
mod reader {
    use super::*;
    use calamine::{open_workbook_auto_from_rs, Data, Reader};
    use std::io::Cursor;

    fn open(bytes: Vec<u8>) -> Result<calamine::Sheets<Cursor<Vec<u8>>>> {
        open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|e| {
            bad(format!(
                "read_excel(): this is not a spreadsheet calamine can read (.xlsx, .xlsm, .xlsb, .xls or .ods): {e}"
            ))
        })
    }

    pub fn sheet_names(bytes: Vec<u8>) -> Result<Vec<String>> {
        Ok(open(bytes)?.sheet_names())
    }

    /// One cell, before its column's type is settled.
    #[derive(Clone)]
    enum Cell {
        Empty,
        Number(f64),
        Text(String),
        Bool(bool),
        /// (year, month, day, hour, minute, second, millisecond)
        Date((u16, u8, u8, u8, u8, u8, u16)),
    }

    fn cell(data: &Data) -> Cell {
        match data {
            Data::Empty | Data::Error(_) => Cell::Empty,
            Data::Int(n) => Cell::Number(*n as f64),
            Data::Float(f) => Cell::Number(*f),
            Data::String(s) if s.is_empty() => Cell::Empty,
            Data::String(s) => Cell::Text(s.clone()),
            Data::Bool(b) => Cell::Bool(*b),
            Data::DateTime(d) if d.is_datetime() => Cell::Date(d.to_ymd_hms_milli()),
            // A duration (a time-of-day format on a number) stays a number of days.
            Data::DateTime(d) => Cell::Number(d.as_f64()),
            Data::DateTimeIso(s) | Data::DurationIso(s) => Cell::Text(s.clone()),
        }
    }

    pub fn parse_excel_bytes(bytes: Vec<u8>, options: &ReadOptions) -> Result<Table> {
        let mut book = open(bytes)?;
        let names = book.sheet_names();
        let name =
            match &options.sheet {
                SheetChoice::First => names
                    .first()
                    .cloned()
                    .ok_or_else(|| bad("read_excel(): the workbook has no sheets".into()))?,
                SheetChoice::Named(wanted) => names
                    .iter()
                    .find(|n| *n == wanted)
                    .cloned()
                    .ok_or_else(|| {
                        bad(format!(
                            "read_excel(): there is no sheet '{wanted}'; the sheets are {}",
                            names.join(", ")
                        ))
                    })?,
                SheetChoice::Position(at) => names.get(at - 1).cloned().ok_or_else(|| {
                    bad(format!(
                        "read_excel(): the workbook has {} sheet(s), so there is no sheet {at}",
                        names.len()
                    ))
                })?,
            };
        let range = book
            .worksheet_range(&name)
            .map_err(|e| bad(format!("read_excel(): cannot read sheet '{name}': {e}")))?;
        let mut rows: Vec<Vec<Cell>> = range
            .rows()
            .skip(options.skip)
            .map(|row| row.iter().map(cell).collect())
            .collect();
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        for row in &mut rows {
            row.resize(width, Cell::Empty);
        }
        let names = if options.header && !rows.is_empty() {
            let header = rows.remove(0);
            column_names(&header)
        } else {
            (1..=width).map(|i| format!("column_{i}")).collect()
        };
        // Rows that are empty all the way to the end of the sheet are not data.
        while rows
            .last()
            .is_some_and(|r| r.iter().all(|c| matches!(c, Cell::Empty)))
        {
            rows.pop();
        }
        let columns: Vec<Vec<Value>> = (0..width)
            .map(|j| settle_column(rows.iter().map(|row| &row[j])))
            .collect();
        let table_rows = (0..rows.len())
            .map(|i| columns.iter().map(|column| column[i].clone()).collect())
            .collect();
        Ok(Table::new(names, table_rows))
    }

    fn column_names(header: &[Cell]) -> Vec<String> {
        let mut names: Vec<String> = Vec::with_capacity(header.len());
        for (i, c) in header.iter().enumerate() {
            let base = match c {
                Cell::Text(s) => s.trim().to_string(),
                Cell::Number(n) if n.fract() == 0.0 => format!("{}", *n as i64),
                Cell::Number(n) => n.to_string(),
                Cell::Bool(b) => b.to_string(),
                Cell::Date(d) => format!("{:04}-{:02}-{:02}", d.0, d.1, d.2),
                Cell::Empty => String::new(),
            };
            let base = if base.is_empty() {
                format!("column_{}", i + 1)
            } else {
                base
            };
            let mut name = base.clone();
            let mut k = 2;
            while names.contains(&name) {
                name = format!("{base}_{k}");
                k += 1;
            }
            names.push(name);
        }
        names
    }

    /// The values of one column, typed as a whole: Int when every number is
    /// whole, dates with a time only when some cell has one.
    fn settle_column<'a>(cells: impl Iterator<Item = &'a Cell> + Clone) -> Vec<Value> {
        let whole = cells
            .clone()
            .all(|c| !matches!(c, Cell::Number(n) if n.fract() != 0.0 || n.abs() >= 9.007e15));
        let timed = cells
            .clone()
            .any(|c| matches!(c, Cell::Date(d) if d.3 != 0 || d.4 != 0 || d.5 != 0 || d.6 != 0));
        cells
            .map(|c| match c {
                Cell::Empty => Value::Nil,
                Cell::Number(n) if whole => Value::Int(*n as i64),
                Cell::Number(n) => Value::Float(*n),
                Cell::Text(s) => Value::Str(s.as_str().into()),
                Cell::Bool(b) => Value::Bool(*b),
                Cell::Date(d) => {
                    let date = format!("{:04}-{:02}-{:02}", d.0, d.1, d.2);
                    let text = if !timed {
                        date
                    } else if d.6 != 0 {
                        format!("{date}T{:02}:{:02}:{:02}.{:03}", d.3, d.4, d.5, d.6)
                    } else {
                        format!("{date}T{:02}:{:02}:{:02}", d.3, d.4, d.5)
                    };
                    Value::Str(text.into())
                }
            })
            .collect()
    }
}

#[cfg(feature = "excel")]
pub use reader::{parse_excel_bytes, sheet_names};

#[cfg(not(feature = "excel"))]
pub fn parse_excel_bytes(_bytes: Vec<u8>, _options: &ReadOptions) -> Result<Table> {
    Err(bad(
        "read_excel(): this build of BioLang was made without Excel support".into(),
    ))
}

#[cfg(not(feature = "excel"))]
pub fn sheet_names(_bytes: Vec<u8>) -> Result<Vec<String>> {
    Err(bad(
        "excel_sheets(): this build of BioLang was made without Excel support".into(),
    ))
}
