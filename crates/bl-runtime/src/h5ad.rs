//! `.h5ad` (AnnData on HDF5) and 10x Cell Ranger `.h5` readers.
//!
//! Pure Rust ([`hdf5_reader`]), so they work in native and browser builds:
//!
//! - `read_h5ad(path, {layers, raw, obsm})` gives the record `read_anndata`
//!   gives for a Zarr store: `matrix` (X), `genes`, `barcodes`, `obs` and
//!   `var` tables with every column, `layers`, `obsm`, and `raw` when present.
//! - `read_10x_h5(path, {gene_column, gex_only, genome})` gives the record
//!   `read_10x_sparse` gives for a matrix folder, from Cell Ranger 2 (one group
//!   per genome) or 3 and later (`matrix` with `features`). Like scanpy's
//!   `read_10x_h5`, it keeps Gene Expression features unless `gex_only: false`.
//!
//! The AnnData encodings read are those anndata 0.7 and later write: dense
//! arrays, `csr_matrix`/`csc_matrix` (and the older `h5sparse_format` groups),
//! `dataframe`, `categorical`, `string-array`, `nullable-integer`,
//! `nullable-boolean` and `nullable-string-array`; and the layout anndata
//! wrote before 0.7 (compound obs, var and obsm, categories in
//! `uns/<column>_categories`, `raw.X` and `raw.var`), which example datasets
//! such as CELLxGENE's pbmc3k still use. Compression may be gzip,
//! LZF (h5py's own filter, decoded here), shuffle and Fletcher32.

use std::collections::HashSet;
use std::sync::Arc;

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::matrix::Matrix;
use bl_core::sparse_matrix::SparseMatrix;
use bl_core::value::{Arity, RecordMap, Table, Value};
use hdf5_reader::dataset::Dataset;
use hdf5_reader::group::Group;
use hdf5_reader::{Datatype, FilterRegistry, Hdf5File, OpenOptions};

pub fn h5ad_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_h5ad", Arity::Range(1, 2)),
        ("read_10x_h5", Arity::Range(1, 2)),
    ]
}

pub fn is_h5ad_builtin(name: &str) -> bool {
    matches!(name, "read_h5ad" | "read_10x_h5")
}

pub fn call_h5ad_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "read_h5ad" => {
            let path = path_arg(&args[0], name)?;
            let options = h5ad_options(args.get(1), name)?;
            read_h5ad(&path, &options, name)
        }
        "read_10x_h5" => {
            let path = path_arg(&args[0], name)?;
            let options = tenx_options(args.get(1), name)?;
            read_10x_h5(&path, &options, name)
        }
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown h5ad builtin '{name}'"),
            None,
        )),
    }
}

fn io_error(message: impl Into<String>) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message.into(), None)
}

fn path_arg(value: &Value, func: &str) -> Result<String> {
    match value {
        Value::Str(s) => Ok(s.clone()),
        other => Err(BioLangError::type_error(
            format!("{func}(): path must be Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn options_record<'a>(value: Option<&'a Value>, func: &str) -> Result<Option<&'a RecordMap>> {
    match value {
        None => Ok(None),
        Some(Value::Record(r)) => Ok(Some(r)),
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{func}(): options must be a Record, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn bool_option(value: &Value, key: &str, func: &str) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(BioLangError::type_error(
            format!("{func}(): {key} must be Bool, got {}", other.type_of()),
            None,
        )),
    }
}

/// What `read_h5ad` reads besides X, obs and var.
#[derive(Clone, Debug)]
pub struct H5adOptions {
    pub layers: bool,
    pub raw: bool,
    pub obsm: bool,
}

impl Default for H5adOptions {
    fn default() -> Self {
        Self {
            layers: true,
            raw: true,
            obsm: true,
        }
    }
}

fn h5ad_options(value: Option<&Value>, func: &str) -> Result<H5adOptions> {
    let mut options = H5adOptions::default();
    if let Some(record) = options_record(value, func)? {
        for (key, value) in record.iter() {
            match key.as_str() {
                "layers" => options.layers = bool_option(value, key, func)?,
                "raw" => options.raw = bool_option(value, key, func)?,
                "obsm" => options.obsm = bool_option(value, key, func)?,
                other => {
                    return Err(BioLangError::type_error(
                        format!("{func}(): no option '{other}' (expected: layers, raw, obsm)"),
                        None,
                    ))
                }
            }
        }
    }
    Ok(options)
}

/// How `read_10x_h5` names and selects features.
#[derive(Clone, Debug)]
pub struct TenxOptions {
    /// 1: feature IDs (Ensembl); 2: names (symbols), as `read_10x`.
    pub gene_column: usize,
    pub gex_only: bool,
    pub genome: Option<String>,
}

impl Default for TenxOptions {
    fn default() -> Self {
        Self {
            gene_column: 2,
            gex_only: true,
            genome: None,
        }
    }
}

fn gene_column(value: &Value, func: &str) -> Result<usize> {
    match value {
        Value::Int(n) if *n == 1 || *n == 2 => Ok(*n as usize),
        Value::Int(n) => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}(): gene_column must be 1 (ID) or 2 (symbol), got {n}"),
            None,
        )),
        other => Err(BioLangError::type_error(
            format!("{func}(): gene_column must be Int, got {}", other.type_of()),
            None,
        )),
    }
}

fn tenx_options(value: Option<&Value>, func: &str) -> Result<TenxOptions> {
    let mut options = TenxOptions::default();
    // read_10x(path, 1) also works here.
    if let Some(Value::Int(_)) = value {
        options.gene_column = gene_column(value.unwrap(), func)?;
        return Ok(options);
    }
    if let Some(record) = options_record(value, func)? {
        for (key, value) in record.iter() {
            match key.as_str() {
                "gene_column" => options.gene_column = gene_column(value, func)?,
                "gex_only" => options.gex_only = bool_option(value, key, func)?,
                "genome" => match value {
                    Value::Str(s) => options.genome = Some(s.clone()),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("{func}(): genome must be Str, got {}", other.type_of()),
                            None,
                        ))
                    }
                },
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                        "{func}(): no option '{other}' (expected: gene_column, gex_only, genome)"
                    ),
                        None,
                    ))
                }
            }
        }
    }
    Ok(options)
}

// ── Opening ─────────────────────────────────────────────────────────────────

/// h5py's LZF filter (id 32000): liblzf's format, the decoded size in the
/// third client value.
fn lzf_decompress(input: &[u8], capacity: usize) -> std::result::Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(capacity.min(1 << 30));
    let mut i = 0;
    while i < input.len() {
        let control = input[i] as usize;
        i += 1;
        if control < 32 {
            let n = control + 1;
            let literal = input
                .get(i..i + n)
                .ok_or("LZF literal runs past the end of the chunk")?;
            out.extend_from_slice(literal);
            i += n;
        } else {
            let mut len = control >> 5;
            if len == 7 {
                len += *input.get(i).ok_or("LZF length runs past the end")? as usize;
                i += 1;
            }
            let low = *input.get(i).ok_or("LZF reference runs past the end")? as usize;
            i += 1;
            let back = ((control & 0x1f) << 8) + low + 1;
            if back > out.len() {
                return Err("LZF reference before the start of the chunk".into());
            }
            let start = out.len() - back;
            for k in 0..len + 2 {
                let byte = out[start + k];
                out.push(byte);
            }
        }
        if capacity > 0 && out.len() > capacity {
            return Err("LZF chunk decodes past its declared size".into());
        }
    }
    Ok(out)
}

fn open_options(file_len: usize) -> OpenOptions {
    let mut registry = FilterRegistry::new();
    registry.register(
        32000,
        Box::new(|description, data, _| {
            let capacity = description.client_data.get(2).copied().unwrap_or(0) as usize;
            lzf_decompress(data, capacity).map_err(hdf5_reader::error::Error::InvalidData)
        }),
    );
    // No single read may claim more than the file could hold compressed
    // (gzip tops out near 1000:1): a damaged size is refused, not allocated.
    let limit = file_len.saturating_mul(1100).max(64 << 20);
    OpenOptions::default()
        .with_filter_registry(registry)
        .with_max_read_bytes(limit)
}

const HDF5_MAGIC: &[u8; 8] = b"\x89HDF\r\n\x1a\n";

fn not_hdf5(path: &str, func: &str) -> BioLangError {
    io_error(format!(
        "{func}(): {path} is not an HDF5 file (.h5ad files and Cell Ranger .h5 matrices are)"
    ))
}

/// The superblock is at 0, or after a user block of 512, 1024, 2048... bytes.
fn has_hdf5_signature(bytes: &[u8]) -> bool {
    let mut offset = 0usize;
    while offset + 8 <= bytes.len() {
        if &bytes[offset..offset + 8] == HDF5_MAGIC {
            return true;
        }
        offset = if offset == 0 { 512 } else { offset * 2 };
    }
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn open(path: &str, func: &str) -> Result<Hdf5File> {
    let resolved = std::path::Path::new(path);
    if resolved.is_dir() {
        return Err(io_error(format!(
            "{func}(): {path} is a folder; an AnnData Zarr store is read with read_anndata(), \
             a Cell Ranger matrix folder with read_10x()"
        )));
    }
    let len = std::fs::metadata(resolved)
        .map_err(|e| io_error(format!("{func}(): cannot read '{path}': {e}")))?
        .len() as usize;
    let mut head = vec![0u8; len.min(64 << 10)];
    {
        use std::io::Read;
        let mut file = std::fs::File::open(resolved)
            .map_err(|e| io_error(format!("{func}(): cannot read '{path}': {e}")))?;
        let n = file
            .read(&mut head)
            .map_err(|e| io_error(format!("{func}(): cannot read '{path}': {e}")))?;
        head.truncate(n);
    }
    if !has_hdf5_signature(&head) {
        return Err(not_hdf5(path, func));
    }
    Hdf5File::open_with_options(resolved, open_options(len)).map_err(|e| damaged(path, func, &e))
}

#[cfg(target_arch = "wasm32")]
fn open(path: &str, func: &str) -> Result<Hdf5File> {
    let bytes = crate::browser_files::read_registered(path, func)?;
    if !has_hdf5_signature(&bytes[..bytes.len().min(64 << 10)]) {
        return Err(not_hdf5(path, func));
    }
    let len = bytes.len();
    Hdf5File::from_vec_with_options(bytes, open_options(len)).map_err(|e| damaged(path, func, &e))
}

fn damaged(path: &str, func: &str, error: &dyn std::fmt::Display) -> BioLangError {
    io_error(format!("{func}(): {path} cannot be read: {error}"))
}

/// Run a read, turning a panic inside the HDF5 decoder (a damaged file it
/// did not anticipate) into an error.
fn guarded<T>(path: &str, func: &str, read: impl FnOnce() -> Result<T>) -> Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)) {
        Ok(result) => result,
        Err(_) => Err(io_error(format!(
            "{func}(): {path} cannot be read: the file is damaged"
        ))),
    }
}

// ── HDF5 values ─────────────────────────────────────────────────────────────

/// One HDF5 file being read, for error messages.
struct Reader<'a> {
    path: &'a str,
    func: &'a str,
}

impl Reader<'_> {
    fn err(&self, what: &str, error: impl std::fmt::Display) -> BioLangError {
        io_error(format!(
            "{}(): {} cannot be read ({what}): {error}",
            self.func, self.path
        ))
    }

    fn invalid(&self, message: impl std::fmt::Display) -> BioLangError {
        io_error(format!("{}(): {}: {message}", self.func, self.path))
    }

    fn group(&self, parent: &Group, name: &str) -> Result<Group> {
        parent.group(name).map_err(|e| self.err(name, e))
    }

    fn dataset(&self, parent: &Group, name: &str) -> Result<Dataset> {
        parent.dataset(name).map_err(|e| self.err(name, e))
    }

    fn members(&self, group: &Group) -> Result<(Vec<String>, Vec<String>)> {
        group.member_names().map_err(|e| self.err(group.name(), e))
    }

    fn numbers(&self, d: &Dataset) -> Result<Vec<f64>> {
        macro_rules! read {
            ($t:ty) => {
                d.read_array::<$t>()
                    .map(|a| a.iter().map(|v| *v as f64).collect())
                    .map_err(|e| self.err(d.name(), e))
            };
        }
        match d.dtype() {
            Datatype::FloatingPoint { size: 4, .. } => read!(f32),
            Datatype::FloatingPoint { size: 8, .. } => read!(f64),
            Datatype::FixedPoint {
                size: 1,
                signed: true,
                ..
            } => read!(i8),
            Datatype::FixedPoint {
                size: 1,
                signed: false,
                ..
            } => read!(u8),
            Datatype::FixedPoint {
                size: 2,
                signed: true,
                ..
            } => read!(i16),
            Datatype::FixedPoint {
                size: 2,
                signed: false,
                ..
            } => read!(u16),
            Datatype::FixedPoint {
                size: 4,
                signed: true,
                ..
            } => read!(i32),
            Datatype::FixedPoint {
                size: 4,
                signed: false,
                ..
            } => read!(u32),
            Datatype::FixedPoint {
                size: 8,
                signed: true,
                ..
            } => read!(i64),
            Datatype::FixedPoint {
                size: 8,
                signed: false,
                ..
            } => read!(u64),
            Datatype::Enum { base, .. } => {
                let width = match base.as_ref() {
                    Datatype::FixedPoint { size, .. } => *size as usize,
                    _ => 0,
                };
                if width != 1 {
                    return Err(self.invalid(format!("{} is an enum of {width} bytes", d.name())));
                }
                let bytes = d.read_raw_bytes().map_err(|e| self.err(d.name(), e))?;
                Ok(bytes.iter().map(|b| *b as i8 as f64).collect())
            }
            other => Err(self.invalid(format!("{} holds {other:?}, not numbers", d.name()))),
        }
    }

    /// Integers kept exact (indices, pointers, codes, counts).
    fn integers(&self, d: &Dataset) -> Result<Vec<i64>> {
        macro_rules! read {
            ($t:ty) => {
                d.read_array::<$t>()
                    .map_err(|e| self.err(d.name(), e))?
                    .iter()
                    .map(|v| {
                        i64::try_from(*v)
                            .map_err(|_| self.invalid(format!("{} holds {v}", d.name())))
                    })
                    .collect()
            };
        }
        match d.dtype() {
            Datatype::FixedPoint {
                size: 1,
                signed: true,
                ..
            } => read!(i8),
            Datatype::FixedPoint {
                size: 1,
                signed: false,
                ..
            } => read!(u8),
            Datatype::FixedPoint {
                size: 2,
                signed: true,
                ..
            } => read!(i16),
            Datatype::FixedPoint {
                size: 2,
                signed: false,
                ..
            } => read!(u16),
            Datatype::FixedPoint {
                size: 4,
                signed: true,
                ..
            } => read!(i32),
            Datatype::FixedPoint {
                size: 4,
                signed: false,
                ..
            } => read!(u32),
            Datatype::FixedPoint {
                size: 8,
                signed: true,
                ..
            } => read!(i64),
            Datatype::FixedPoint {
                size: 8,
                signed: false,
                ..
            } => read!(u64),
            other => Err(self.invalid(format!("{} holds {other:?}, not integers", d.name()))),
        }
    }

    fn indices(&self, d: &Dataset, bound: usize, what: &str) -> Result<Vec<usize>> {
        self.integers(d)?
            .into_iter()
            .map(|v| {
                usize::try_from(v)
                    .ok()
                    .filter(|&i| i < bound)
                    .ok_or_else(|| self.invalid(format!("{what} holds {v}, outside 0..{bound}")))
            })
            .collect()
    }

    fn pointers(&self, d: &Dataset, len: usize, total: usize, what: &str) -> Result<Vec<usize>> {
        let pointers: Vec<usize> = self
            .integers(d)?
            .into_iter()
            .map(|v| usize::try_from(v).map_err(|_| self.invalid(format!("{what} holds {v}"))))
            .collect::<Result<_>>()?;
        if pointers.len() != len
            || pointers.first().copied() != Some(0)
            || pointers.last().copied() != Some(total)
            || pointers.windows(2).any(|w| w[0] > w[1])
        {
            return Err(self.invalid(format!("{what} does not fit the matrix it indexes")));
        }
        Ok(pointers)
    }

    fn strings(&self, d: &Dataset) -> Result<Vec<String>> {
        d.read_strings().map_err(|e| self.err(d.name(), e))
    }

    fn is_string(d: &Dataset) -> bool {
        match d.dtype() {
            Datatype::String { .. } => true,
            Datatype::VarLen { base, .. } => matches!(
                base.as_ref(),
                Datatype::FixedPoint { size: 1, .. } | Datatype::String { .. }
            ),
            _ => false,
        }
    }

    fn element_count(&self, d: &Dataset) -> Result<usize> {
        let n = d.num_elements().map_err(|e| self.err(d.name(), e))?;
        usize::try_from(n).map_err(|_| self.invalid(format!("{} is too large", d.name())))
    }
}

fn attributes(object: &Group) -> Vec<hdf5_reader::Attribute> {
    object.attributes().unwrap_or_default()
}

fn attribute_text(attrs: &[hdf5_reader::Attribute], name: &str) -> Option<String> {
    let a = attrs.iter().find(|a| a.name == name)?;
    a.read_string()
        .ok()
        .or_else(|| a.read_strings().ok().and_then(|v| v.into_iter().next()))
}

fn attribute_texts(attrs: &[hdf5_reader::Attribute], name: &str) -> Option<Vec<String>> {
    let a = attrs.iter().find(|a| a.name == name)?;
    if a.shape.iter().product::<u64>() == 0 && !a.shape.is_empty() {
        return Some(Vec::new());
    }
    a.read_strings()
        .ok()
        .or_else(|| a.read_string().ok().map(|s| vec![s]))
}

/// Integers from an attribute of any integer width or byte order.
fn attribute_integers(attrs: &[hdf5_reader::Attribute], name: &str) -> Option<Vec<i64>> {
    let a = attrs.iter().find(|a| a.name == name)?;
    let (size, signed, big) = match &a.datatype {
        Datatype::FixedPoint {
            size,
            signed,
            byte_order,
        } => (
            *size as usize,
            *signed,
            matches!(byte_order, hdf5_reader::ByteOrder::BigEndian),
        ),
        _ => return None,
    };
    if !(1..=8).contains(&size) || a.raw_data.len() % size != 0 {
        return None;
    }
    a.raw_data
        .chunks(size)
        .map(|chunk| integer_from_bytes(chunk, signed, big))
        .collect()
}

/// An integer of 1 to 8 bytes, either byte order; `None` past i64.
fn integer_from_bytes(chunk: &[u8], signed: bool, big: bool) -> Option<i64> {
    let size = chunk.len();
    let mut value: u64 = 0;
    for i in 0..size {
        let b = if big { chunk[size - 1 - i] } else { chunk[i] };
        value |= (b as u64) << (8 * i);
    }
    if signed && size < 8 && value & (1 << (8 * size - 1)) != 0 {
        value |= !0u64 << (8 * size);
    }
    if signed {
        Some(value as i64)
    } else {
        i64::try_from(value).ok()
    }
}

fn float_from_bytes(chunk: &[u8], big: bool) -> f64 {
    let mut bytes = chunk.to_vec();
    if big {
        bytes.reverse();
    }
    match bytes.len() {
        4 => f32::from_le_bytes(bytes.try_into().unwrap()) as f64,
        _ => f64::from_le_bytes(bytes.try_into().unwrap()),
    }
}

fn encoding(attrs: &[hdf5_reader::Attribute]) -> Option<String> {
    attribute_text(attrs, "encoding-type")
}

// ── Matrices ────────────────────────────────────────────────────────────────

/// Sort each row's entries by column, as `SparseMatrix` requires.
fn sort_rows(indptr: &[usize], indices: &mut [usize], data: &mut [f64]) {
    for r in 0..indptr.len().saturating_sub(1) {
        let (from, to) = (indptr[r], indptr[r + 1]);
        if indices[from..to].windows(2).all(|w| w[0] < w[1]) {
            continue;
        }
        let mut row: Vec<(usize, f64)> = indices[from..to]
            .iter()
            .copied()
            .zip(data[from..to].iter().copied())
            .collect();
        row.sort_by_key(|&(c, _)| c);
        for (k, (c, v)) in row.into_iter().enumerate() {
            indices[from + k] = c;
            data[from + k] = v;
        }
    }
}

/// Compressed-by-column arrays as compressed-by-row, columns ascending.
fn csc_to_csr(
    indptr: &[usize],
    indices: &[usize],
    data: &[f64],
    nrow: usize,
    ncol: usize,
) -> (Vec<usize>, Vec<usize>, Vec<f64>) {
    let mut row_ptr = vec![0usize; nrow + 1];
    for &r in indices {
        row_ptr[r + 1] += 1;
    }
    for r in 0..nrow {
        row_ptr[r + 1] += row_ptr[r];
    }
    let mut next = row_ptr.clone();
    let mut out_indices = vec![0usize; indices.len()];
    let mut out_data = vec![0.0; data.len()];
    for c in 0..ncol {
        for k in indptr[c]..indptr[c + 1] {
            let r = indices[k];
            out_indices[next[r]] = c;
            out_data[next[r]] = data[k];
            next[r] += 1;
        }
    }
    (row_ptr, out_indices, out_data)
}

/// A matrix element of an AnnData file.
enum Element {
    Dense(Matrix),
    Sparse(SparseMatrix),
    Frame(Table),
}

impl Element {
    fn shape(&self) -> (usize, usize) {
        match self {
            Element::Dense(m) => (m.nrow, m.ncol),
            Element::Sparse(s) => (s.nrow, s.ncol),
            Element::Frame(t) => (t.rows.len(), t.columns.len()),
        }
    }

    fn named(self, rows: &[String], columns: Option<&[String]>) -> Value {
        match self {
            Element::Dense(mut m) => {
                m.row_names = Some(rows.to_vec());
                m.col_names = columns.map(<[String]>::to_vec);
                Value::Matrix(Arc::new(m))
            }
            Element::Sparse(mut s) => {
                s.row_names = Some(rows.to_vec());
                s.col_names = columns.map(<[String]>::to_vec);
                Value::SparseMatrix(Arc::new(s))
            }
            Element::Frame(t) => Value::Table(t),
        }
    }
}

impl Reader<'_> {
    /// X, a layer, an obsm entry: `None` for the empty placeholder anndata
    /// writes for a missing element, or an encoding this reader skips.
    fn element(&self, parent: &Group, name: &str) -> Result<Option<Element>> {
        let (groups, datasets) = self.members(parent)?;
        if datasets.iter().any(|d| d == name) {
            let d = self.dataset(parent, name)?;
            let shape: Vec<usize> = d.shape().iter().map(|&n| n as usize).collect();
            if shape.is_empty() || self.element_count(&d)? == 0 && shape.iter().all(|&n| n == 0) {
                return Ok(None);
            }
            let (nrow, ncol) = match shape[..] {
                [n] => (n, 1),
                [r, c] => (r, c),
                _ => {
                    return Err(self.invalid(format!(
                        "{name} has {} dimensions; only matrices are read",
                        shape.len()
                    )))
                }
            };
            let data = self.numbers(&d)?;
            let matrix =
                Matrix::new(data, nrow, ncol).map_err(|e| self.invalid(format!("{name}: {e}")))?;
            return Ok(Some(Element::Dense(matrix)));
        }
        if !groups.iter().any(|g| g == name) {
            return Ok(None);
        }
        let g = self.group(parent, name)?;
        let attrs = attributes(&g);
        let kind = encoding(&attrs)
            .or_else(|| attribute_text(&attrs, "h5sparse_format").map(|f| format!("{f}_matrix")));
        match kind.as_deref() {
            Some("csr_matrix") | Some("csc_matrix") => {
                let shape = attribute_integers(&attrs, "shape")
                    .or_else(|| attribute_integers(&attrs, "h5sparse_shape"))
                    .filter(|s| s.len() == 2 && s.iter().all(|&n| n >= 0))
                    .ok_or_else(|| self.invalid(format!("sparse {name} has no shape")))?;
                let (nrow, ncol) = (shape[0] as usize, shape[1] as usize);
                let data = self.numbers(&self.dataset(&g, "data")?)?;
                let csr = kind.as_deref() == Some("csr_matrix");
                let (major, minor) = if csr { (nrow, ncol) } else { (ncol, nrow) };
                let indices = self.indices(
                    &self.dataset(&g, "indices")?,
                    minor.max(1),
                    &format!("{name}/indices"),
                )?;
                if indices.len() != data.len() {
                    return Err(self.invalid(format!("{name}: indices and data differ in length")));
                }
                let indptr = self.pointers(
                    &self.dataset(&g, "indptr")?,
                    major + 1,
                    data.len(),
                    &format!("{name}/indptr"),
                )?;
                let (indptr, mut indices, mut data) = if csr {
                    (indptr, indices, data)
                } else {
                    csc_to_csr(&indptr, &indices, &data, nrow, ncol)
                };
                sort_rows(&indptr, &mut indices, &mut data);
                Ok(Some(Element::Sparse(SparseMatrix {
                    indptr,
                    indices,
                    data,
                    nrow,
                    ncol,
                    row_names: None,
                    col_names: None,
                })))
            }
            Some("dataframe") => {
                let frame = self.frame(&g, name, "_index")?;
                Ok(Some(Element::Frame(frame.table)))
            }
            other => {
                eprintln!(
                    "{} {}(): {}: skipped {name}, an element encoded as {}",
                    bl_core::term::warning_label(),
                    self.func,
                    self.path,
                    other.unwrap_or("nothing anndata names")
                );
                Ok(None)
            }
        }
    }
}

// ── Data frames ─────────────────────────────────────────────────────────────

struct Frame {
    index: Vec<String>,
    table: Table,
}

fn nil_if_nan(v: f64) -> Value {
    if v.is_nan() {
        Value::Nil
    } else {
        Value::Float(v)
    }
}

impl Reader<'_> {
    /// A column of a dataframe: plain arrays and anndata's encoded groups.
    fn column(&self, frame: &Group, name: &str) -> Result<Option<Vec<Value>>> {
        let (groups, datasets) = self.members(frame)?;
        if datasets.iter().any(|d| d == name) {
            return self.array_values(&self.dataset(frame, name)?).map(Some);
        }
        if !groups.iter().any(|g| g == name) {
            return Err(self.invalid(format!(
                "{}/{name} is listed in column-order but missing",
                frame.name()
            )));
        }
        let g = self.group(frame, name)?;
        let attrs = attributes(&g);
        let kind = encoding(&attrs);
        let masked = |values: Vec<Value>| -> Result<Vec<Value>> {
            let mask = self.numbers(&self.dataset(&g, "mask")?)?;
            if mask.len() != values.len() {
                return Err(self.invalid(format!("{name}: mask and values differ in length")));
            }
            Ok(values
                .into_iter()
                .zip(mask)
                .map(|(v, missing)| if missing != 0.0 { Value::Nil } else { v })
                .collect())
        };
        match kind.as_deref() {
            Some("categorical") => {
                let categories = self.array_values(&self.dataset(&g, "categories")?)?;
                let codes = self.integers(&self.dataset(&g, "codes")?)?;
                codes
                    .into_iter()
                    .map(|code| {
                        if code < 0 {
                            Ok(Value::Nil)
                        } else {
                            categories.get(code as usize).cloned().ok_or_else(|| {
                                self.invalid(format!(
                                    "{name} has code {code} with {} categories",
                                    categories.len()
                                ))
                            })
                        }
                    })
                    .collect::<Result<Vec<_>>>()
                    .map(Some)
            }
            Some("nullable-integer") => {
                let values = self.integers(&self.dataset(&g, "values")?)?;
                masked(values.into_iter().map(Value::Int).collect()).map(Some)
            }
            Some("nullable-boolean") => {
                let values = self.numbers(&self.dataset(&g, "values")?)?;
                masked(values.into_iter().map(|v| Value::Bool(v != 0.0)).collect()).map(Some)
            }
            Some("nullable-string-array") => {
                let values = self.strings(&self.dataset(&g, "values")?)?;
                masked(values.into_iter().map(Value::Str).collect()).map(Some)
            }
            other => {
                eprintln!(
                    "{} {}(): {}: skipped column {name}, encoded as {}",
                    bl_core::term::warning_label(),
                    self.func,
                    self.path,
                    other.unwrap_or("nothing anndata names")
                );
                Ok(None)
            }
        }
    }

    /// The values of a one-dimensional array, as table cells.
    fn array_values(&self, d: &Dataset) -> Result<Vec<Value>> {
        if Self::is_string(d) {
            return Ok(self.strings(d)?.into_iter().map(Value::Str).collect());
        }
        match d.dtype() {
            Datatype::Enum { .. } => Ok(self
                .numbers(d)?
                .into_iter()
                .map(|v| Value::Bool(v != 0.0))
                .collect()),
            Datatype::FixedPoint { .. } => match self.integers(d) {
                Ok(values) => Ok(values.into_iter().map(Value::Int).collect()),
                // A u64 beyond i64: kept, as a float.
                Err(_) => Ok(self.numbers(d)?.into_iter().map(nil_if_nan).collect()),
            },
            _ => Ok(self.numbers(d)?.into_iter().map(nil_if_nan).collect()),
        }
    }

    /// obs, var, raw/var: the index first, then the columns in their order.
    fn frame(&self, g: &Group, what: &str, index_column: &str) -> Result<Frame> {
        let attrs = attributes(g);
        let index_name = attribute_text(&attrs, "_index").unwrap_or_else(|| "_index".into());
        // A plain string array, or (pandas 3 strings) a nullable-string-array.
        let (groups, datasets) = self.members(g)?;
        if !datasets.contains(&index_name) && !groups.contains(&index_name) {
            return Err(self.invalid(format!("{what} has no index ({index_name})")));
        }
        let index: Vec<String> = self
            .column(g, &index_name)?
            .ok_or_else(|| self.invalid(format!("{what}'s index cannot be read")))?
            .into_iter()
            .map(|v| match v {
                Value::Str(s) => s,
                Value::Nil => String::new(),
                other => other.to_string(),
            })
            .collect();
        let order = attribute_texts(&attrs, "column-order").unwrap_or_default();
        let index_column = if order.iter().any(|c| c == index_column) {
            "_index".to_string()
        } else {
            index_column.to_string()
        };
        let mut columns = vec![index_column];
        let mut values: Vec<Vec<Value>> = vec![index.iter().cloned().map(Value::Str).collect()];
        for name in &order {
            if let Some(column) = self.column(g, name)? {
                if column.len() != index.len() {
                    return Err(self.invalid(format!(
                        "{what}/{name} has {} values for {} rows",
                        column.len(),
                        index.len()
                    )));
                }
                columns.push(name.clone());
                values.push(column);
            }
        }
        let mut rows: Vec<Vec<Value>> = (0..index.len())
            .map(|_| Vec::with_capacity(columns.len()))
            .collect();
        for column in values {
            for (row, value) in rows.iter_mut().zip(column) {
                row.push(value);
            }
        }
        Ok(Frame {
            index,
            table: Table::new(columns, rows),
        })
    }

    /// obs or var: a dataframe group, or the compound dataset anndata wrote
    /// before 0.7.
    fn top_frame(&self, root: &Group, name: &str, index_column: &str) -> Result<Frame> {
        let (groups, datasets) = self.members(root)?;
        if datasets.iter().any(|d| d == name) {
            return self.legacy_frame(root, &self.dataset(root, name)?, name, index_column);
        }
        if !groups.iter().any(|g| g == name) {
            return Err(self.invalid(format!("it has no {name}, so it is not an AnnData file")));
        }
        self.frame(&self.group(root, name)?, name, index_column)
    }

    /// The fields of a compound dataset, each decoded for every element.
    fn compound(&self, d: &Dataset) -> Result<Vec<(String, Field)>> {
        let (size, fields) = match d.dtype() {
            Datatype::Compound { size, fields } => (*size as usize, fields.clone()),
            other => return Err(self.invalid(format!("{} holds {other:?}, not records", d.name()))),
        };
        let raw = d.read_raw_bytes().map_err(|e| self.err(d.name(), e))?;
        if size == 0 || raw.len() % size != 0 {
            return Err(self.invalid(format!("{} has a broken record size", d.name())));
        }
        let n = raw.len() / size;
        let reference = d.vlen_reference_size();
        let mut out = Vec::new();
        for field in fields {
            let offset = field.byte_offset as usize;
            let at = |i: usize, width: usize| -> Result<&[u8]> {
                raw.get(i * size + offset..i * size + offset + width)
                    .filter(|_| offset + width <= size)
                    .ok_or_else(|| {
                        self.invalid(format!("{}.{} runs past its record", d.name(), field.name))
                    })
            };
            let decoded = match &field.datatype {
                Datatype::FixedPoint {
                    size: w,
                    signed,
                    byte_order,
                } => {
                    let big = matches!(byte_order, hdf5_reader::ByteOrder::BigEndian);
                    let mut values = Vec::with_capacity(n);
                    for i in 0..n {
                        let bytes = at(i, *w as usize)?;
                        values.push(match integer_from_bytes(bytes, *signed, big) {
                            Some(v) => Value::Int(v),
                            None => Value::Float(
                                integer_from_bytes(bytes, false, big).unwrap_or(0) as f64,
                            ),
                        });
                    }
                    Field::Values(values)
                }
                Datatype::FloatingPoint {
                    size: w @ (4 | 8),
                    byte_order,
                } => {
                    let big = matches!(byte_order, hdf5_reader::ByteOrder::BigEndian);
                    let mut values = Vec::with_capacity(n);
                    for i in 0..n {
                        values.push(nil_if_nan(float_from_bytes(at(i, *w as usize)?, big)));
                    }
                    Field::Values(values)
                }
                Datatype::Enum { base, .. }
                    if matches!(base.as_ref(), Datatype::FixedPoint { size: 1, .. }) =>
                {
                    let mut values = Vec::with_capacity(n);
                    for i in 0..n {
                        values.push(Value::Bool(at(i, 1)?[0] != 0));
                    }
                    Field::Values(values)
                }
                Datatype::String {
                    size: hdf5_reader::StringSize::Fixed(w),
                    ..
                } => {
                    let mut values = Vec::with_capacity(n);
                    for i in 0..n {
                        let bytes = at(i, *w as usize)?;
                        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                        values.push(Value::Str(
                            String::from_utf8_lossy(&bytes[..end])
                                .trim_end()
                                .to_string(),
                        ));
                    }
                    Field::Values(values)
                }
                Datatype::String {
                    size: hdf5_reader::StringSize::Variable,
                    ..
                }
                | Datatype::VarLen { .. }
                    if Self::is_string_type(&field.datatype) =>
                {
                    let mut values = Vec::with_capacity(n);
                    for i in 0..n {
                        let bytes = d
                            .resolve_vlen_reference_bytes(at(i, reference)?, 1)
                            .map_err(|e| self.err(&field.name, e))?;
                        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                        values.push(Value::Str(
                            String::from_utf8_lossy(&bytes[..end]).to_string(),
                        ));
                    }
                    Field::Values(values)
                }
                Datatype::Array { base, dims } => {
                    let width: usize = dims.iter().map(|&k| k as usize).product();
                    let (element, big, float, signed) = match base.as_ref() {
                        Datatype::FloatingPoint { size, byte_order } => (
                            *size as usize,
                            matches!(byte_order, hdf5_reader::ByteOrder::BigEndian),
                            true,
                            false,
                        ),
                        Datatype::FixedPoint {
                            size,
                            signed,
                            byte_order,
                        } => (
                            *size as usize,
                            matches!(byte_order, hdf5_reader::ByteOrder::BigEndian),
                            false,
                            *signed,
                        ),
                        _ => (0, false, false, false),
                    };
                    if element == 0 || (float && element != 4 && element != 8) {
                        self.skipped(
                            &format!("{}.{}", d.name(), field.name),
                            "an array of non-numbers",
                        );
                        continue;
                    }
                    let mut flat = Vec::with_capacity(n * width);
                    for i in 0..n {
                        let bytes = at(i, element * width)?;
                        for chunk in bytes.chunks(element) {
                            flat.push(if float {
                                float_from_bytes(chunk, big)
                            } else {
                                integer_from_bytes(chunk, signed, big).unwrap_or(0) as f64
                            });
                        }
                    }
                    Field::Rows(flat, width)
                }
                other => {
                    self.skipped(
                        &format!("{}.{}", d.name(), field.name),
                        &format!("{other:?}"),
                    );
                    continue;
                }
            };
            out.push((field.name.clone(), decoded));
        }
        Ok(out)
    }

    fn is_string_type(datatype: &Datatype) -> bool {
        match datatype {
            Datatype::String { .. } => true,
            Datatype::VarLen { base, .. } => base.is_vlen_string_base(),
            _ => false,
        }
    }

    fn skipped(&self, what: &str, why: &str) {
        eprintln!(
            "{} {}(): {}: skipped {what}, {why}",
            bl_core::term::warning_label(),
            self.func,
            self.path
        );
    }

    /// obs or var as anndata before 0.7 wrote them: a compound dataset with
    /// an `index` field, categorical columns as codes into
    /// `uns/<column>_categories`.
    fn legacy_frame(
        &self,
        root: &Group,
        d: &Dataset,
        what: &str,
        index_column: &str,
    ) -> Result<Frame> {
        let fields = self.compound(d)?;
        let position = fields
            .iter()
            .position(|(name, _)| name == "index" || name == "_index")
            .or_else(|| {
                fields.iter().position(|(_, f)| {
                    matches!(f, Field::Values(v) if v.first().is_some_and(|x| matches!(x, Value::Str(_))))
                })
            })
            .ok_or_else(|| self.invalid(format!("{what} has no index field")))?;
        let index: Vec<String> = match &fields[position].1 {
            Field::Values(values) => values
                .iter()
                .map(|v| match v {
                    Value::Str(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect(),
            Field::Rows(..) => {
                return Err(self.invalid(format!("{what}'s index is not a list of names")))
            }
        };
        let uns = {
            let (groups, _) = self.members(root)?;
            if groups.iter().any(|g| g == "uns") {
                Some(self.group(root, "uns")?)
            } else {
                None
            }
        };
        let uns_datasets = match &uns {
            Some(g) => self.members(g)?.1,
            None => Vec::new(),
        };
        let mut names: Vec<String> = Vec::new();
        let mut columns: Vec<Vec<Value>> = Vec::new();
        for (i, (name, field)) in fields.into_iter().enumerate() {
            if i == position {
                continue;
            }
            let Field::Values(values) = field else {
                self.skipped(&format!("{what}.{name}"), "a column of arrays");
                continue;
            };
            let key = format!("{name}_categories");
            let values = match (&uns, uns_datasets.contains(&key)) {
                (Some(g), true) => {
                    let categories = self.array_values(&self.dataset(g, &key)?)?;
                    values
                        .into_iter()
                        .map(|code| match code {
                            Value::Int(c) if c < 0 => Ok(Value::Nil),
                            Value::Int(c) => categories.get(c as usize).cloned().ok_or_else(|| {
                                self.invalid(format!(
                                    "{what}.{name} has code {c} with {} categories",
                                    categories.len()
                                ))
                            }),
                            other => Ok(other),
                        })
                        .collect::<Result<Vec<_>>>()?
                }
                _ => values,
            };
            names.push(name);
            columns.push(values);
        }
        let index_column = if names.iter().any(|c| c == index_column) {
            "_index".to_string()
        } else {
            index_column.to_string()
        };
        let mut header = vec![index_column];
        header.extend(names);
        let mut rows: Vec<Vec<Value>> = index
            .iter()
            .map(|name| vec![Value::Str(name.clone())])
            .collect();
        for column in columns {
            for (row, value) in rows.iter_mut().zip(column) {
                row.push(value);
            }
        }
        Ok(Frame {
            index,
            table: Table::new(header, rows),
        })
    }

    /// obsm as anndata before 0.7 wrote it: one compound dataset, a field of
    /// fixed-size arrays per embedding.
    fn legacy_obsm(&self, d: &Dataset) -> Result<Vec<(String, Matrix)>> {
        let mut out = Vec::new();
        for (name, field) in self.compound(d)? {
            if let Field::Rows(flat, width) = field {
                let rows = if width == 0 { 0 } else { flat.len() / width };
                let matrix = Matrix::new(flat, rows, width)
                    .map_err(|e| self.invalid(format!("obsm {name}: {e}")))?;
                out.push((name, matrix));
            }
        }
        Ok(out)
    }
}

/// A decoded compound field: one value per record, or an array per record.
enum Field {
    Values(Vec<Value>),
    Rows(Vec<f64>, usize),
}

// ── read_h5ad ───────────────────────────────────────────────────────────────

fn strings_value(items: &[String]) -> Value {
    Value::List(
        items
            .iter()
            .cloned()
            .map(Value::Str)
            .collect::<Vec<_>>()
            .into(),
    )
}

fn is_cell_ranger(reader: &Reader, root: &Group) -> Result<bool> {
    let (groups, _) = reader.members(root)?;
    if groups.iter().any(|g| g == "matrix") {
        let (_, datasets) = reader.members(&reader.group(root, "matrix")?)?;
        if datasets.iter().any(|d| d == "barcodes") {
            return Ok(true);
        }
    }
    Ok(!tenx_v2_genomes(reader, root)?.is_empty())
}

/// Read a `.h5ad` file: the record `read_anndata` gives.
pub fn read_h5ad(path: &str, options: &H5adOptions, func: &str) -> Result<Value> {
    let file = open(path, func)?;
    guarded(path, func, || read_h5ad_file(&file, path, options, func))
}

fn read_h5ad_file(file: &Hdf5File, path: &str, options: &H5adOptions, func: &str) -> Result<Value> {
    let reader = Reader { path, func };
    let root = file.root_group().map_err(|e| reader.err("root group", e))?;
    let (groups, datasets) = reader.members(&root)?;
    let has = |name: &str| groups.iter().chain(datasets.iter()).any(|n| n == name);
    if !has("obs") && !has("X") && is_cell_ranger(&reader, &root)? {
        return Err(reader.invalid(
            "this is a Cell Ranger count matrix, not AnnData: read it with read_10x_h5()",
        ));
    }
    let obs = reader.top_frame(&root, "obs", "barcode")?;
    let var = reader.top_frame(&root, "var", "gene")?;
    let (n_obs, n_var) = (obs.index.len(), var.index.len());

    let x = reader.element(&root, "X")?;
    if let Some(x) = &x {
        if matches!(x, Element::Frame(_)) || x.shape() != (n_obs, n_var) {
            return Err(reader.invalid(format!(
                "X is {}x{} but obs has {n_obs} rows and var {n_var}",
                x.shape().0,
                x.shape().1
            )));
        }
    }
    let is_sparse = matches!(x, Some(Element::Sparse(_)));
    let matrix = match x {
        Some(x) => x.named(&obs.index, Some(&var.index)),
        None => Value::Nil,
    };

    let mut layers = RecordMap::new();
    layers.insert("X".into(), matrix.clone());
    if options.layers && groups.iter().any(|g| g == "layers") {
        let g = reader.group(&root, "layers")?;
        let (lg, ld) = reader.members(&g)?;
        for name in lg.iter().chain(ld.iter()) {
            if let Some(layer) = reader.element(&g, name)? {
                if layer.shape() != (n_obs, n_var) || matches!(layer, Element::Frame(_)) {
                    return Err(reader.invalid(format!("layer {name} is not {n_obs}x{n_var}")));
                }
                layers.insert(name.clone(), layer.named(&obs.index, Some(&var.index)));
            }
        }
    }

    let mut obsm = RecordMap::new();
    if options.obsm && datasets.iter().any(|d| d == "obsm") {
        for (name, matrix) in reader.legacy_obsm(&reader.dataset(&root, "obsm")?)? {
            if matrix.nrow != n_obs {
                return Err(reader.invalid(format!("obsm {name} does not have {n_obs} rows")));
            }
            obsm.insert(name, Element::Dense(matrix).named(&obs.index, None));
        }
    }
    if options.obsm && groups.iter().any(|g| g == "obsm") {
        let g = reader.group(&root, "obsm")?;
        let (mg, md) = reader.members(&g)?;
        for name in mg.iter().chain(md.iter()) {
            if let Some(element) = reader.element(&g, name)? {
                if element.shape().0 != n_obs {
                    return Err(reader.invalid(format!("obsm {name} does not have {n_obs} rows")));
                }
                obsm.insert(name.clone(), element.named(&obs.index, None));
            }
        }
    }

    let mut out = RecordMap::new();
    // raw/X and raw/var, or before anndata 0.7, raw.X and raw.var.
    let raw_parts = if !options.raw {
        None
    } else if groups.iter().any(|g| g == "raw") {
        let g = reader.group(&root, "raw")?;
        let raw_var = reader.top_frame(&g, "var", "gene")?;
        Some((reader.element(&g, "X")?, raw_var))
    } else if has("raw.X") && has("raw.var") {
        let raw_var = reader.top_frame(&root, "raw.var", "gene")?;
        Some((reader.element(&root, "raw.X")?, raw_var))
    } else {
        None
    };
    if let Some((raw_x, raw_var)) = raw_parts {
        if let Some(raw_x) = raw_x {
            if raw_x.shape() != (n_obs, raw_var.index.len()) {
                return Err(reader.invalid("raw/X does not match obs and raw/var"));
            }
            let mut raw = RecordMap::new();
            raw.insert(
                "matrix".into(),
                raw_x.named(&obs.index, Some(&raw_var.index)),
            );
            raw.insert("genes".into(), strings_value(&raw_var.index));
            raw.insert("var".into(), Value::Table(raw_var.table));
            out.insert("raw".into(), Value::Record(raw.into()));
        }
    }

    out.insert("matrix".into(), matrix);
    out.insert("genes".into(), strings_value(&var.index));
    out.insert("barcodes".into(), strings_value(&obs.index));
    out.insert("n_cells".into(), Value::Int(n_obs as i64));
    out.insert("n_genes".into(), Value::Int(n_var as i64));
    out.insert("is_sparse".into(), Value::Bool(is_sparse));
    out.insert("obs".into(), Value::Table(obs.table));
    out.insert("var".into(), Value::Table(var.table));
    out.insert("layers".into(), Value::Record(layers.into()));
    out.insert("obsm".into(), Value::Record(obsm.into()));
    Ok(Value::Record(out.into()))
}

// ── read_10x_h5 ─────────────────────────────────────────────────────────────

/// Cell Ranger 2: the groups holding a matrix, one per genome.
fn tenx_v2_genomes(reader: &Reader, root: &Group) -> Result<Vec<String>> {
    let (groups, _) = reader.members(root)?;
    let mut genomes = Vec::new();
    for name in groups {
        let (_, datasets) = reader.members(&reader.group(root, &name)?)?;
        if ["barcodes", "data", "indices", "indptr", "shape"]
            .iter()
            .all(|n| datasets.iter().any(|d| d == n))
        {
            genomes.push(name);
        }
    }
    Ok(genomes)
}

struct Features {
    ids: Vec<String>,
    names: Vec<String>,
    types: Vec<String>,
    genomes: Vec<String>,
}

/// Read a Cell Ranger `.h5` matrix: the record `read_10x_sparse` gives, or
/// with `dense`, the one `read_10x` gives.
pub fn read_10x_h5(path: &str, options: &TenxOptions, func: &str) -> Result<Value> {
    read_10x_h5_as(path, options, func, true)
}

pub fn read_10x_h5_as(
    path: &str,
    options: &TenxOptions,
    func: &str,
    sparse: bool,
) -> Result<Value> {
    let file = open(path, func)?;
    guarded(path, func, || {
        read_10x_file(&file, path, options, func, sparse)
    })
}

fn read_10x_file(
    file: &Hdf5File,
    path: &str,
    options: &TenxOptions,
    func: &str,
    sparse: bool,
) -> Result<Value> {
    let reader = Reader { path, func };
    let root = file.root_group().map_err(|e| reader.err("root group", e))?;
    let (groups, datasets) = reader.members(&root)?;
    let v3 = groups.iter().any(|g| g == "matrix");
    let v2 = if v3 {
        Vec::new()
    } else {
        tenx_v2_genomes(&reader, &root)?
    };
    if !v3 && v2.is_empty() {
        let anndata = groups
            .iter()
            .chain(datasets.iter())
            .any(|n| n == "obs" || n == "X");
        return Err(reader.invalid(if anndata {
            "this is an AnnData file, not a Cell Ranger matrix: read it with read_h5ad()"
        } else {
            "it holds no Cell Ranger matrix (a 'matrix' group, or one group per genome)"
        }));
    }
    let group = if v3 {
        reader.group(&root, "matrix")?
    } else {
        let name = match &options.genome {
            Some(genome) if v2.contains(genome) => genome.clone(),
            Some(genome) => {
                return Err(reader.invalid(format!(
                    "it has no genome '{genome}'; it has {}",
                    v2.join(", ")
                )))
            }
            None if v2.len() == 1 => v2[0].clone(),
            None => {
                return Err(reader.invalid(format!(
                    "it holds several genomes ({}); choose one with {{genome: \"{}\"}}",
                    v2.join(", "),
                    v2[0]
                )))
            }
        };
        reader.group(&root, &name)?
    };

    let barcodes = reader.strings(&reader.dataset(&group, "barcodes")?)?;
    let features = if v3 {
        let fg = reader.group(&group, "features")?;
        let ids = reader.strings(&reader.dataset(&fg, "id")?)?;
        let n = ids.len();
        let (_, present) = reader.members(&fg)?;
        let optional = |name: &str, fallback: &str| -> Result<Vec<String>> {
            if present.iter().any(|d| d == name) {
                reader.strings(&reader.dataset(&fg, name)?)
            } else {
                Ok(vec![fallback.to_string(); n])
            }
        };
        Features {
            names: optional("name", "")?,
            types: optional("feature_type", "Gene Expression")?,
            genomes: optional("genome", "")?,
            ids,
        }
    } else {
        let ids = reader.strings(&reader.dataset(&group, "genes")?)?;
        let n = ids.len();
        Features {
            names: reader.strings(&reader.dataset(&group, "gene_names")?)?,
            types: vec!["Gene Expression".to_string(); n],
            genomes: vec![group.name().trim_start_matches('/').to_string(); n],
            ids,
        }
    };
    let n_features = features.ids.len();
    if [&features.names, &features.types, &features.genomes]
        .iter()
        .any(|v| v.len() != n_features)
    {
        return Err(reader.invalid("the feature lists differ in length"));
    }

    let shape = reader.integers(&reader.dataset(&group, "shape")?)?;
    if shape.len() != 2 || shape[0] as usize != n_features || shape[1] as usize != barcodes.len() {
        return Err(reader.invalid(format!(
            "shape {shape:?} does not match {n_features} features and {} barcodes",
            barcodes.len()
        )));
    }
    // Features by barcodes, compressed by barcode: rows are cells already.
    let data = reader.numbers(&reader.dataset(&group, "data")?)?;
    let indices = reader.indices(
        &reader.dataset(&group, "indices")?,
        n_features.max(1),
        "indices",
    )?;
    if indices.len() != data.len() {
        return Err(reader.invalid("indices and data differ in length"));
    }
    let indptr = reader.pointers(
        &reader.dataset(&group, "indptr")?,
        barcodes.len() + 1,
        data.len(),
        "indptr",
    )?;

    // Which features to keep, in file order.
    let mut keep: Vec<bool> = features
        .types
        .iter()
        .map(|t| !options.gex_only || t == "Gene Expression")
        .collect();
    if v3 {
        if let Some(genome) = &options.genome {
            let known: Vec<&String> = {
                let mut seen = HashSet::new();
                features
                    .genomes
                    .iter()
                    .filter(|g| seen.insert(*g))
                    .collect()
            };
            if !known.contains(&genome) {
                return Err(reader.invalid(format!(
                    "it has no genome '{genome}'; it has {}",
                    known
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
            for (k, g) in keep.iter_mut().zip(&features.genomes) {
                *k = *k && g == genome;
            }
        }
    }
    let mut new_index = vec![usize::MAX; n_features];
    let mut kept = Vec::new();
    for (i, k) in keep.iter().enumerate() {
        if *k {
            new_index[i] = kept.len();
            kept.push(i);
        }
    }
    let mut out_ptr = Vec::with_capacity(indptr.len());
    let mut out_indices = Vec::with_capacity(indices.len());
    let mut out_data = Vec::with_capacity(data.len());
    out_ptr.push(0);
    for cell in 0..barcodes.len() {
        for k in indptr[cell]..indptr[cell + 1] {
            let j = new_index[indices[k]];
            if j != usize::MAX {
                out_indices.push(j);
                out_data.push(data[k]);
            }
        }
        out_ptr.push(out_indices.len());
    }
    sort_rows(&out_ptr, &mut out_indices, &mut out_data);

    let pick = |v: &[String]| kept.iter().map(|&i| v[i].clone()).collect::<Vec<_>>();
    let ids = pick(&features.ids);
    let names = pick(&features.names);
    let genes: Vec<String> = if options.gene_column == 1 {
        ids.clone()
    } else {
        names
            .iter()
            .zip(&ids)
            .map(|(n, id)| if n.is_empty() { id.clone() } else { n.clone() })
            .collect()
    };
    let matrix = SparseMatrix {
        indptr: out_ptr,
        indices: out_indices,
        data: out_data,
        nrow: barcodes.len(),
        ncol: kept.len(),
        row_names: Some(barcodes.clone()),
        col_names: Some(genes.clone()),
    };
    let matrix_value = if sparse {
        Value::SparseMatrix(Arc::new(matrix))
    } else {
        let mut rows = vec![vec![0.0; matrix.ncol]; matrix.nrow];
        for (r, row) in rows.iter_mut().enumerate() {
            for k in matrix.indptr[r]..matrix.indptr[r + 1] {
                row[matrix.indices[k]] = matrix.data[k];
            }
        }
        Value::List(
            rows.into_iter()
                .map(|row| {
                    Value::List(row.into_iter().map(Value::Float).collect::<Vec<_>>().into())
                })
                .collect::<Vec<_>>()
                .into(),
        )
    };

    let obs = Table::new(
        vec!["barcode".into()],
        barcodes
            .iter()
            .map(|b| vec![Value::Str(b.clone())])
            .collect(),
    );
    let types = pick(&features.types);
    let genomes = pick(&features.genomes);
    let var = Table::new(
        vec![
            "gene".into(),
            "gene_id".into(),
            "feature_type".into(),
            "genome".into(),
        ],
        (0..kept.len())
            .map(|i| {
                vec![
                    Value::Str(genes[i].clone()),
                    Value::Str(ids[i].clone()),
                    Value::Str(types[i].clone()),
                    Value::Str(genomes[i].clone()),
                ]
            })
            .collect(),
    );
    let mut layers = RecordMap::new();
    layers.insert("counts".into(), matrix_value.clone());
    let mut out = RecordMap::new();
    out.insert("matrix".into(), matrix_value);
    out.insert("genes".into(), strings_value(&genes));
    out.insert("barcodes".into(), strings_value(&barcodes));
    out.insert("obs".into(), Value::Table(obs));
    out.insert("var".into(), Value::Table(var));
    out.insert("layers".into(), Value::Record(layers.into()));
    out.insert("n_cells".into(), Value::Int(barcodes.len() as i64));
    out.insert("n_genes".into(), Value::Int(kept.len() as i64));
    out.insert("is_sparse".into(), Value::Bool(sparse));
    Ok(Value::Record(out.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lzf_round_trips_liblzf_output() {
        // Three literals, then a back reference: control 0xc0 copies 6 + 2
        // bytes from 0x02 + 1 = 3 bytes back.
        let compressed = [0x02, b'a', b'b', b'c', 0xc0, 0x02];
        let out = lzf_decompress(&compressed, 11).unwrap();
        assert_eq!(&out, b"abcabcabcab");
        assert!(lzf_decompress(&[0x05, b'a'], 0).is_err());
        assert!(lzf_decompress(&[0x20, 0x05], 0).is_err());
    }

    #[test]
    fn integer_attributes_of_any_width() {
        let attr = |datatype: Datatype, raw: Vec<u8>| hdf5_reader::Attribute {
            name: "shape".into(),
            datatype,
            shape: vec![2],
            raw_data: raw,
            decoded_strings: None,
        };
        let le = hdf5_reader::ByteOrder::LittleEndian;
        let a = attr(
            Datatype::FixedPoint {
                size: 4,
                signed: true,
                byte_order: le,
            },
            vec![7, 0, 0, 0, 0xff, 0xff, 0xff, 0xff],
        );
        assert_eq!(attribute_integers(&[a], "shape"), Some(vec![7, -1]));
        let b = attr(
            Datatype::FixedPoint {
                size: 2,
                signed: false,
                byte_order: hdf5_reader::ByteOrder::BigEndian,
            },
            vec![1, 0, 0, 2],
        );
        assert_eq!(attribute_integers(&[b], "shape"), Some(vec![256, 2]));
    }
}
