//! BioLang values in Rust.

use std::fmt;
use std::ops::Deref;

use crate::error::{Error, Result};

/// A record or map: fields by name, in the order they were added.
pub type Record = indexmap::IndexMap<String, Value>;

/// A BioLang value.
///
/// Every value a call returns is one of these, and every argument is one
/// (anything that is `Into<Value>`: numbers, strings, slices, sequences,
/// tables...). `6.0` stays a [`Value::Float`] and `6` an [`Value::Int`].
///
/// ```
/// use biolang::{Dna, Value};
///
/// assert_eq!(Value::from(3), Value::Int(3));
/// assert_eq!(Value::from(vec![1.5, 2.5]), Value::List(vec![Value::Float(1.5), Value::Float(2.5)]));
/// assert_eq!(Value::from(Dna::new("ATGC")).type_name(), "DNA");
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    /// `nil`, and a missing value.
    #[default]
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Dna(Dna),
    Rna(Rna),
    Protein(Protein),
    List(Vec<Value>),
    /// A record, `{gene: "TP53", score: 0.5}`.
    Record(Record),
    /// A map, which unlike a record may have any text as a key.
    Map(Record),
    /// A set: distinct values, in the order they were added. Duplicates are
    /// dropped when it reaches BioLang.
    Set(Vec<Value>),
    Tuple(Vec<Value>),
    Table(Table),
    Matrix(Matrix),
    /// A value with no Rust form of its own: a variant, an interval, a
    /// stream, a function...
    Opaque(Opaque),
}

impl Value {
    /// The value's BioLang type: `Int`, `Str`, `DNA`, `Table`, `Variant`...
    pub fn type_name(&self) -> &str {
        match self {
            Value::Nil => "Nil",
            Value::Bool(_) => "Bool",
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Str(_) => "Str",
            Value::Dna(_) => "DNA",
            Value::Rna(_) => "RNA",
            Value::Protein(_) => "Protein",
            Value::List(_) => "List",
            Value::Record(_) => "Record",
            Value::Map(_) => "Map",
            Value::Set(_) => "Set",
            Value::Tuple(_) => "Tuple",
            Value::Table(_) => "Table",
            Value::Matrix(_) => "Matrix",
            Value::Opaque(o) => &o.type_name,
        }
    }

    /// Whether this is `nil`.
    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }

    /// A Float, or an Int widened to one.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(n) => Some(*n as f64),
            _ => None,
        }
    }

    /// An Int.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// A Bool.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The text of a Str, or the letters of a sequence.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            Value::Dna(s) => Some(s.as_str()),
            Value::Rna(s) => Some(s.as_str()),
            Value::Protein(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// The items of a List, Set or Tuple.
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(items) | Value::Set(items) | Value::Tuple(items) => Some(items),
            _ => None,
        }
    }

    /// The fields of a Record or Map.
    pub fn as_record(&self) -> Option<&Record> {
        match self {
            Value::Record(fields) | Value::Map(fields) => Some(fields),
            _ => None,
        }
    }

    /// A Table.
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }

    /// A field of a Record or Map, or of a value with fields (a Variant...);
    /// `None` when there is no such field.
    pub fn get(&self, field: &str) -> Option<&Value> {
        match self {
            Value::Record(fields) | Value::Map(fields) => fields.get(field),
            Value::Opaque(o) => o.fields.as_ref()?.get(field),
            _ => None,
        }
    }

    /// A record from `(name, value)` pairs, in their order.
    ///
    /// ```
    /// let options = biolang::Value::record([("ambiguous", "count")]);
    /// assert_eq!(options.get("ambiguous"), Some(&biolang::Value::from("count")));
    /// ```
    pub fn record<K: Into<String>, V: Into<Value>>(
        fields: impl IntoIterator<Item = (K, V)>,
    ) -> Value {
        Value::Record(
            fields
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        )
    }
}

/// Values written as BioLang writes them: `[1, 2.5, "a"]`,
/// `{gene: "TP53"}`, `dna"ATGC"`. A table is shown by its size.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn items(
            f: &mut fmt::Formatter<'_>,
            open: &str,
            items: &[Value],
            close: &str,
        ) -> fmt::Result {
            f.write_str(open)?;
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{item:#}")?;
            }
            f.write_str(close)
        }
        fn fields(f: &mut fmt::Formatter<'_>, open: &str, fields: &Record) -> fmt::Result {
            f.write_str(open)?;
            for (i, (key, value)) in fields.iter().enumerate() {
                if i > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{key}: {value:#}")?;
            }
            f.write_str("}")
        }
        match self {
            Value::Nil => f.write_str("nil"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) if x.is_finite() && x.fract() == 0.0 && x.abs() < 1e16 => {
                write!(f, "{x:.1}")
            }
            Value::Float(x) => write!(f, "{x}"),
            // A string inside a list or record is quoted; on its own, not.
            Value::Str(s) if f.alternate() => write!(f, "{s:?}"),
            Value::Str(s) => f.write_str(s),
            Value::Dna(s) => write!(f, "dna\"{s}\""),
            Value::Rna(s) => write!(f, "rna\"{s}\""),
            Value::Protein(s) => write!(f, "protein\"{s}\""),
            Value::List(list) => items(f, "[", list, "]"),
            Value::Set(set) => items(f, "set([", set, "])"),
            Value::Tuple(tuple) => items(f, "(", tuple, ")"),
            Value::Record(record) => fields(f, "{", record),
            Value::Map(map) => fields(f, "map{", map),
            Value::Table(t) => write!(
                f,
                "<Table {} rows x {} columns>",
                t.rows.len(),
                t.columns.len()
            ),
            Value::Matrix(m) => write!(f, "<Matrix {} x {}>", m.nrow, m.ncol),
            Value::Opaque(o) => f.write_str(&o.text),
        }
    }
}

macro_rules! sequence_type {
    ($(#[$doc:meta])* $name:ident, $kind:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            /// The sequence from its letters. BioLang checks and uppercases
            /// them when the value reaches it, as its own
            #[doc = concat!("`", $kind, "()`")]
            /// does: a letter it does not take is an error of kind
            /// `ArgumentError` then.
            pub fn new(letters: impl Into<String>) -> Self {
                $name(letters.into())
            }

            /// The letters.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// The letters, as a `String`.
            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl Deref for $name {
            type Target = str;
            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(letters: &str) -> Self {
                $name(letters.to_string())
            }
        }

        impl From<$name> for Value {
            fn from(seq: $name) -> Value {
                Value::$name(seq)
            }
        }

        impl TryFrom<Value> for $name {
            type Error = Error;
            fn try_from(value: Value) -> Result<$name> {
                match value {
                    Value::$name(seq) => Ok(seq),
                    other => Err(Error::wrong_type(stringify!($name), &other)),
                }
            }
        }
    };
}

sequence_type!(
    /// A DNA sequence: `Dna::new("ATGC")`, BioLang's `dna"ATGC"`.
    Dna,
    "dna"
);
sequence_type!(
    /// An RNA sequence: `Rna::new("AUGC")`, BioLang's `rna"AUGC"`.
    Rna,
    "rna"
);
sequence_type!(
    /// A protein sequence: `Protein::new("MKV")`, BioLang's `protein"MKV"`.
    Protein,
    "protein"
);

/// A BioLang table: named columns, in order, and rows of values.
///
/// ```
/// use biolang::{Table, Value};
///
/// let t = Table::new(["gene", "count"], vec![
///     vec![Value::from("TP53"), Value::from(120)],
///     vec![Value::from("MYC"), Value::from(45)],
/// ]).unwrap();
/// assert_eq!(t.column("count").unwrap(), vec![&Value::Int(120), &Value::Int(45)]);
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    /// The column names, in order.
    pub columns: Vec<String>,
    /// The rows, each with one value per column.
    pub rows: Vec<Vec<Value>>,
    /// The table's variable dictionary, when BioLang gave it one: column
    /// labels, value labels, codes declared missing and measurement levels,
    /// as `set_label`, `set_value_labels`, `set_missing` and `set_measure` set
    /// them. It goes back with the table, so a later call such as `col_mean`
    /// still leaves out the missing codes. Read it with `col_meta`.
    pub meta: Option<TableMeta>,
}

/// A table's variable dictionary, carried as BioLang made it. It has no
/// fields of its own: `Session::col_meta(table, col)` gives a column's entry.
/// When columns are dropped or renamed in Rust, the entries of columns the
/// table no longer has are left out on the way back.
#[derive(Clone, PartialEq)]
pub struct TableMeta(pub(crate) std::sync::Arc<bl_core::value::TableMeta>);

impl fmt::Debug for TableMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let columns: Vec<&String> = self.0.columns.keys().collect();
        f.debug_struct("TableMeta")
            .field("columns", &columns)
            .finish()
    }
}

impl Table {
    /// A table, or an error of kind `ArgumentError` when a row has a
    /// different number of values than there are columns, or a column is
    /// named twice.
    pub fn new<S: Into<String>>(
        columns: impl IntoIterator<Item = S>,
        rows: Vec<Vec<Value>>,
    ) -> Result<Table> {
        let columns: Vec<String> = columns.into_iter().map(Into::into).collect();
        for (i, c) in columns.iter().enumerate() {
            if columns[..i].contains(c) {
                return Err(Error::argument(format!("the column '{c}' is named twice")));
            }
        }
        if let Some((i, row)) = rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.len() != columns.len())
        {
            return Err(Error::argument(format!(
                "row {i} has {} values for {} columns",
                row.len(),
                columns.len()
            )));
        }
        Ok(Table {
            columns,
            rows,
            meta: None,
        })
    }

    /// A table from records, with the columns in the order given. A record
    /// without one of the columns has nil there; a field that is not one of
    /// the columns is an error, so a misspelt name is not dropped quietly.
    pub fn from_records<S: Into<String>>(
        columns: impl IntoIterator<Item = S>,
        records: &[Record],
    ) -> Result<Table> {
        let columns: Vec<String> = columns.into_iter().map(Into::into).collect();
        let mut rows = Vec::with_capacity(records.len());
        for (i, record) in records.iter().enumerate() {
            if let Some(key) = record.keys().find(|k| !columns.contains(k)) {
                return Err(Error::argument(format!(
                    "record {i} has '{key}', which is not one of the columns {columns:?}"
                )));
            }
            rows.push(
                columns
                    .iter()
                    .map(|c| record.get(c).cloned().unwrap_or_default())
                    .collect(),
            );
        }
        Table::new(columns, rows)
    }

    /// One column's values, or `None` when there is no such column.
    pub fn column(&self, name: &str) -> Option<Vec<&Value>> {
        let j = self.columns.iter().position(|c| c == name)?;
        Some(self.rows.iter().map(|row| &row[j]).collect())
    }

    /// The rows as records.
    pub fn records(&self) -> Vec<Record> {
        self.rows
            .iter()
            .map(|row| {
                self.columns
                    .iter()
                    .cloned()
                    .zip(row.iter().cloned())
                    .collect()
            })
            .collect()
    }

    /// How many rows.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl From<Table> for Value {
    fn from(table: Table) -> Value {
        Value::Table(table)
    }
}

/// A BioLang matrix of numbers, stored row by row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Matrix {
    pub nrow: usize,
    pub ncol: usize,
    /// `nrow * ncol` numbers, row by row.
    pub data: Vec<f64>,
    pub row_names: Option<Vec<String>>,
    pub col_names: Option<Vec<String>>,
    /// For a design from `model_matrix`, the categories of each factor, the
    /// reference first; `None` for any other matrix. A contrast with
    /// `versus` needs them.
    pub levels: Option<Vec<(String, Vec<String>)>>,
}

impl Matrix {
    /// A matrix of `nrow` rows and `ncol` columns, row by row; an error of
    /// kind `ArgumentError` when there are not `nrow * ncol` numbers.
    pub fn new(nrow: usize, ncol: usize, data: Vec<f64>) -> Result<Matrix> {
        if nrow.checked_mul(ncol) != Some(data.len()) {
            return Err(Error::argument(format!(
                "{} numbers do not make {nrow} rows of {ncol}",
                data.len()
            )));
        }
        Ok(Matrix {
            nrow,
            ncol,
            data,
            ..Matrix::default()
        })
    }

    /// The number at a row and column.
    ///
    /// # Panics
    /// When the row or column is out of range.
    pub fn at(&self, row: usize, column: usize) -> f64 {
        assert!(
            row < self.nrow && column < self.ncol,
            "({row}, {column}) is outside the matrix"
        );
        self.data[row * self.ncol + column]
    }
}

impl From<Matrix> for Value {
    fn from(matrix: Matrix) -> Value {
        Value::Matrix(matrix)
    }
}

/// A BioLang value with no Rust form (a variant, an interval, a stream, a
/// function...): its type, how BioLang shows it, and its fields when it has
/// them. Passing it back to a session gives BioLang the value itself; it
/// lives as long as this does, in any session of the program.
#[derive(Clone)]
pub struct Opaque {
    pub(crate) type_name: String,
    pub(crate) text: String,
    pub(crate) fields: Option<Record>,
    pub(crate) inner: crate::convert::Engine,
}

impl Opaque {
    /// The BioLang type: `Variant`, `Interval`, `Stream`, `Function`...
    pub fn type_name(&self) -> &str {
        &self.type_name
    }

    /// How BioLang shows the value: `chr1:100 A>G`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Its fields, as BioLang's `to_record` gives them, when it has fields.
    pub fn fields(&self) -> Option<&Record> {
        self.fields.as_ref()
    }
}

impl fmt::Debug for Opaque {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<BioLang {}> {}", self.type_name, self.text)
    }
}

/// Two opaque values are equal when BioLang says they are.
impl PartialEq for Opaque {
    fn eq(&self, other: &Opaque) -> bool {
        self.inner.0 == other.inner.0
    }
}

impl From<Opaque> for Value {
    fn from(opaque: Opaque) -> Value {
        Value::Opaque(opaque)
    }
}

// ── Into Value ─────────────────────────────────────────────────────────

impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}

macro_rules! from_int {
    ($($t:ty),*) => {$(
        impl From<$t> for Value {
            fn from(n: $t) -> Value {
                Value::Int(n.into())
            }
        }
    )*};
}
from_int!(i8, i16, i32, i64, u8, u16, u32);

impl From<f64> for Value {
    fn from(x: f64) -> Value {
        Value::Float(x)
    }
}

impl From<f32> for Value {
    fn from(x: f32) -> Value {
        Value::Float(x.into())
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::Str(s.to_string())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Str(s)
    }
}

impl From<Record> for Value {
    fn from(fields: Record) -> Value {
        Value::Record(fields)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(items: Vec<T>) -> Value {
        Value::List(items.into_iter().map(Into::into).collect())
    }
}

impl<T: Clone + Into<Value>> From<&[T]> for Value {
    fn from(items: &[T]) -> Value {
        Value::List(items.iter().cloned().map(Into::into).collect())
    }
}

impl<T: Into<Value>, const N: usize> From<[T; N]> for Value {
    fn from(items: [T; N]) -> Value {
        Value::List(items.into_iter().map(Into::into).collect())
    }
}

/// `None` is nil.
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Value {
        value.map_or(Value::Nil, Into::into)
    }
}

/// A reference is copied: `bl.gc_content(&seq)` leaves `seq` to you.
impl<T: Clone + Into<Value>> From<&T> for Value {
    fn from(value: &T) -> Value {
        value.clone().into()
    }
}

// ── Out of Value ───────────────────────────────────────────────────────

macro_rules! try_from_value {
    ($t:ty, $type_name:literal, $($pattern:pat => $out:expr),+) => {
        impl TryFrom<Value> for $t {
            type Error = Error;
            fn try_from(value: Value) -> Result<$t> {
                match value {
                    $($pattern => Ok($out),)+
                    other => Err(Error::wrong_type($type_name, &other)),
                }
            }
        }
    };
}

try_from_value!(f64, "Float", Value::Float(x) => x, Value::Int(n) => n as f64);
try_from_value!(i64, "Int", Value::Int(n) => n);
try_from_value!(bool, "Bool", Value::Bool(b) => b);
try_from_value!(String, "Str", Value::Str(s) => s);
try_from_value!(Vec<Value>, "List", Value::List(items) => items);
try_from_value!(Table, "Table", Value::Table(t) => t);
try_from_value!(Record, "Record", Value::Record(r) | Value::Map(r) => r);
try_from_value!(Matrix, "Matrix", Value::Matrix(m) => m);
