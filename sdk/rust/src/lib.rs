#![doc = include_str!("../README.md")]

#[rustfmt::skip]
mod builtins_gen;
mod convert;
mod error;
mod returns;
mod session;
mod value;

pub use error::{Error, Result};
pub use session::Session;
pub use value::{Dna, Matrix, Opaque, Protein, Record, Rna, Table, TableMeta, Value};

/// The ordered map [`Record`] is, re-exported so its version always matches.
pub use indexmap;
