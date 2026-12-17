//! Between this crate's values and the engine's.

use std::sync::Arc;

use bl_core::value::{RecordMap, Table as EngineTable, Value as V};

use crate::error::{Error, Result};
use crate::value::{Dna, Matrix, Opaque, Protein, Record, Rna, Table, TableMeta, Value};

/// An engine value an [`Opaque`] carries.
#[derive(Clone)]
pub(crate) struct Engine(pub(crate) V);

/// A value as the engine holds it. Sequences are checked as `dna()`,
/// `rna()` and `protein()` check them; a malformed value is an
/// `ArgumentError`.
pub(crate) fn to_engine(value: Value) -> Result<V> {
    Ok(match value {
        Value::Nil => V::Nil,
        Value::Bool(b) => V::Bool(b),
        Value::Int(n) => V::Int(n),
        Value::Float(x) => V::Float(x),
        Value::Str(s) => V::Str(s),
        Value::Dna(s) => bl_embed::sequence("dna", s.as_str())?,
        Value::Rna(s) => bl_embed::sequence("rna", s.as_str())?,
        Value::Protein(s) => bl_embed::sequence("protein", s.as_str())?,
        Value::List(items) => V::List(Arc::new(items_to_engine(items)?)),
        Value::Tuple(items) => V::Tuple(items_to_engine(items)?),
        Value::Set(items) => {
            let mut set: Vec<V> = Vec::with_capacity(items.len());
            for item in items {
                let item = to_engine(item)?;
                if !set.contains(&item) {
                    set.push(item);
                }
            }
            V::Set(set)
        }
        Value::Record(fields) => V::Record(Arc::new(fields_to_engine(fields)?)),
        Value::Map(fields) => V::Map(Arc::new(fields_to_engine(fields)?)),
        Value::Table(table) => {
            if let Some((i, row)) = table
                .rows
                .iter()
                .enumerate()
                .find(|(_, row)| row.len() != table.columns.len())
            {
                return Err(Error::argument(format!(
                    "table row {i} has {} values for {} columns",
                    row.len(),
                    table.columns.len()
                )));
            }
            let rows = table
                .rows
                .into_iter()
                .map(items_to_engine)
                .collect::<Result<Vec<_>>>()?;
            let meta = table.meta.and_then(|meta| meta.0.subset(&table.columns));
            let mut built = EngineTable::new(table.columns, rows);
            built.meta = meta;
            V::Table(built)
        }
        Value::Matrix(m) => {
            let mut built =
                bl_core::matrix::Matrix::new(m.data, m.nrow, m.ncol).map_err(Error::argument)?;
            built.row_names = m.row_names;
            built.col_names = m.col_names;
            built.levels = m.levels;
            V::Matrix(built.into())
        }
        Value::Opaque(o) => o.inner.0,
    })
}

fn items_to_engine(items: Vec<Value>) -> Result<Vec<V>> {
    items.into_iter().map(to_engine).collect()
}

fn fields_to_engine(fields: Record) -> Result<RecordMap> {
    fields
        .into_iter()
        .map(|(key, value)| Ok((key, to_engine(value)?)))
        .collect()
}

/// An engine value as this crate's. A value with no form here is an
/// [`Opaque`] that carries it.
pub(crate) fn from_engine(value: &V) -> Value {
    match value {
        V::Nil => Value::Nil,
        V::Bool(b) => Value::Bool(*b),
        V::Int(n) => Value::Int(*n),
        V::Float(x) => Value::Float(*x),
        V::Str(s) => Value::Str(s.clone()),
        V::DNA(s) => Value::Dna(Dna::new(s.data.clone())),
        V::RNA(s) => Value::Rna(Rna::new(s.data.clone())),
        V::Protein(s) => Value::Protein(Protein::new(s.data.clone())),
        V::List(items) => Value::List(items_from_engine(items)),
        V::Tuple(items) => Value::Tuple(items_from_engine(items)),
        V::Set(items) => Value::Set(items_from_engine(items)),
        V::Record(fields) => Value::Record(fields_from_engine(fields)),
        V::Map(fields) => Value::Map(fields_from_engine(fields)),
        V::Table(table) => Value::Table(Table {
            columns: table.columns.clone(),
            rows: table
                .rows
                .iter()
                .map(|row| items_from_engine(row))
                .collect(),
            meta: table.meta.clone().map(TableMeta),
        }),
        V::Matrix(m) => Value::Matrix(Matrix {
            nrow: m.nrow,
            ncol: m.ncol,
            data: m.data.clone(),
            row_names: m.row_names.clone(),
            col_names: m.col_names.clone(),
            levels: m.levels.clone().filter(|levels| !levels.is_empty()),
        }),
        other => {
            // A sparse matrix's fields are all of its data: too much to
            // copy out for showing.
            let fields = match other {
                V::SparseMatrix(_) => None,
                other => bl_embed::fields(other),
            };
            Value::Opaque(Opaque {
                type_name: other.type_of().to_string(),
                text: other.to_string(),
                fields: fields.map(|f| fields_from_engine(&f)),
                inner: Engine(other.clone()),
            })
        }
    }
}

fn items_from_engine(items: &[V]) -> Vec<Value> {
    items.iter().map(from_engine).collect()
}

fn fields_from_engine(fields: &RecordMap) -> Record {
    fields
        .iter()
        .map(|(key, value)| (key.clone(), from_engine(value)))
        .collect()
}
