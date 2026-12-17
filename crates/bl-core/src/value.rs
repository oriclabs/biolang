use crate::ast::{Param, Stmt};
pub use crate::bio_rows::{aligned_read_record, aligned_read_row, ALIGNED_READ_FIELDS};
use crate::span::Spanned;
use crate::sparse_matrix::SparseMatrix;
use crate::types::Type;
pub use bio_core::{BioSequence, GenomicInterval, Kmer, Strand};
use std::any::Any;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Runtime values in BioLang.
/// The fields of a record or map, in the order they were written.
///
/// Insertion-ordered so that a table built from records has its columns in
/// the order the script gave them, the same on every run. Equality ignores
/// order: `{a: 1, b: 2} == {b: 2, a: 1}`.
pub type RecordMap = indexmap::IndexMap<String, Value>;

/// An open database a builtin hands out (sqlite()). The language sees it as
/// an opaque value of type `Database`; it travels in `Value::CompiledClosure`,
/// the one variant that holds any Rust value, and `inner` is the connection
/// the builtin that made it reads back.
pub struct DatabaseHandle {
    /// The file it was opened from, or ":memory:".
    pub path: String,
    pub inner: Box<dyn Any + Send + Sync>,
}

#[derive(Debug, Clone)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// Lists are `Arc`-backed so `Value::clone()` is O(1) (a refcount bump)
    /// instead of an O(n) deep copy. Mutation sites use `Arc::make_mut` /
    /// rebuild-then-wrap (copy-on-write), matching the language's existing
    /// "operations return a new value" semantics.
    List(Arc<Vec<Value>>),
    /// Maps are `Arc`-backed for the same reason as `List` (see above).
    Map(Arc<RecordMap>),
    /// Records are `Arc`-backed for the same reason as `List` (see above).
    Record(Arc<RecordMap>),

    /// User-defined function / closure
    Function(Arc<FunctionValue>),

    /// Built-in native function
    NativeFunction {
        name: String,
        arity: Arity,
    },

    /// Formula expression (~expr) stored as unevaluated AST
    Formula(Box<Spanned<crate::ast::Expr>>),

    /// DNA sequence — compact 2-bit encoded storage
    DNA(BioSequence),
    /// RNA sequence
    RNA(BioSequence),
    /// Protein sequence (amino acid single-letter codes)
    Protein(BioSequence),

    /// Lazy stream — yields Values one at a time without loading all into memory.
    Stream(StreamValue),

    /// Tabular data with named columns (R tibble-like).
    Table(Table),

    /// A single genomic interval (chrom:start-end).
    Interval(GenomicInterval),

    /// Dense numeric matrix.
    /// Behind an `Arc` for the same reason `SparseMatrix` is: `Value` is cloned
    /// constantly — every record spread, every argument pass, every pipeline
    /// stage — and a dense matrix is the largest thing the interpreter carries.
    /// Inline, a 29,629 x 3,000 residual matrix cost 711 MB *per clone*, which
    /// is how a single-cell pipeline whose largest genuine allocation is 711 MB
    /// peaked at 9 GB. Reads go through `Deref`, so `m.data` and `m.nrow` are
    /// unchanged; only construction sites had to learn `.into()`.
    Matrix(Arc<crate::matrix::Matrix>),

    /// Range value: `1..10` or `1..=10`
    Range {
        start: i64,
        end: i64,
        inclusive: bool,
    },

    /// Enum variant value
    EnumValue(Arc<EnumInstance>),

    /// A callable function backed by an external plugin subprocess.
    PluginFunction(Arc<PluginFunctionValue>),

    /// Set type: ordered Vec with dedup
    Set(Vec<Value>),

    /// Tuple: fixed-size, position-indexed, immutable collection
    Tuple(Vec<Value>),

    /// Regex value: pattern + flags
    Regex {
        pattern: String,
        flags: String,
    },

    /// Future (lazy thunk) — result of calling an async fn
    Future(Arc<Mutex<FutureState>>),

    /// 2-bit encoded k-mer for efficient sequence analysis
    Kmer(Kmer),

    /// Compressed sparse row matrix (for single-cell RNA-seq, etc.)
    /// Reference-counted, like `List` and unlike `Matrix`.
    ///
    /// Held inline, every clone of this Value deep-copied indptr, indices and
    /// data. Interpreter values are cloned constantly — every argument passed
    /// to a builtin, every variable read — so reading one gene across fifteen
    /// thousand cells copied a hundred-megabyte matrix fifteen thousand times
    /// and took seven minutes. An Arc makes the clone a refcount bump.
    SparseMatrix(Arc<SparseMatrix>),

    /// Compiled bytecode closure (opaque, used by bl-jit VM).
    CompiledClosure(Arc<dyn Any + Send + Sync>),

    /// Gene annotation
    Gene(Arc<GeneValue>),

    /// Genetic variant (VCF-like)
    Variant(Arc<VariantValue>),

    /// Genome assembly reference
    Genome(Arc<GenomeValue>),

    /// Quality scores (Phred+33 encoded)
    Quality(Vec<u8>),

    /// Aligned sequencing read (SAM/BAM record)
    AlignedRead(Arc<bio_core::AlignedRead>),
}

/// The fields of a [`Value::EnumValue`]. Held behind a pointer so the
/// variant does not set the size of every `Value`.
#[derive(Debug, Clone)]
pub struct EnumInstance {
    pub enum_name: String,
    pub variant: String,
    pub fields: Vec<Value>,
}

/// The scope a function was made in: its place among the interpreter's scopes,
/// and the mark of that scope. Parallel and lazy work runs in a copy of the
/// interpreter, where another scope can have the same place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosureScope {
    pub at: usize,
    pub mark: u64,
}

/// The fields of a [`Value::Function`]. Held behind a pointer so the
/// variant does not set the size of every `Value`.
#[derive(Debug, Clone)]
pub struct FunctionValue {
    pub name: Option<String>,
    pub params: Vec<Param>,
    pub body: Vec<Spanned<Stmt>>,
    /// Captured environment (lexical scope at definition time)
    pub closure_env: Option<ClosureScope>,
    /// Documentation string from `## ...` comments
    pub doc: Option<String>,
    /// Whether this is a generator function (fn*)
    pub is_generator: bool,
    /// The file the function is written in. Recorded only while a run is
    /// being traced, so that a pipe inside a function imported from another
    /// file is reported against that file and not the caller's.
    pub file: Option<Arc<std::path::PathBuf>>,
    /// What the decorators above it ask of a call; `None` for most functions.
    pub decorated: Option<Box<Decorated>>,
}

/// What the decorators above a function, `async` and named returns ask of a
/// call.
///
/// It belongs to the function and not to its name: another function of the
/// same name has nothing of it, and the function keeps it wherever it goes.
#[derive(Clone, Default)]
pub struct Decorated {
    /// `@validate`: the arguments are checked against the types declared.
    pub validate: bool,
    /// `@vectorize`: called for each item of a list given first.
    pub vectorize: bool,
    /// `@time_it`: says how long each call took.
    pub time_it: bool,
    /// `async fn`: a call gives a future.
    pub is_async: bool,
    /// `@parallel`, and the number of threads if it says one.
    pub parallel: Option<Option<usize>>,
    /// The names of named returns; empty without.
    pub named_returns: Vec<String>,
    /// `@once`: the first call's result. Copies of the function share it.
    pub once: Option<Arc<Mutex<Option<Kept>>>>,
    /// `@memoize`: the results so far, by arguments. Copies share it.
    pub memoize: Option<Arc<Mutex<std::collections::HashMap<String, Kept>>>>,
}

/// A result that `@once` or `@memoize` keeps.
#[derive(Clone)]
pub struct Kept {
    pub value: Value,
    /// Whether it is, or holds, a function. Interpreters that run beside each
    /// other share what is kept, and cannot all use such a function.
    pub has_function: bool,
}

/// Without what `@once` and `@memoize` have kept, which changes from one call
/// to the next.
impl fmt::Debug for Decorated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decorated")
            .field("validate", &self.validate)
            .field("vectorize", &self.vectorize)
            .field("time_it", &self.time_it)
            .field("is_async", &self.is_async)
            .field("parallel", &self.parallel)
            .field("named_returns", &self.named_returns)
            .field("once", &self.once.is_some())
            .field("memoize", &self.memoize.is_some())
            .finish()
    }
}

/// The fields of a [`Value::PluginFunction`]. Held behind a pointer so the
/// variant does not set the size of every `Value`.
#[derive(Debug, Clone)]
pub struct PluginFunctionValue {
    pub plugin_name: String,
    pub operation: String,
    pub plugin_dir: PathBuf,
    pub kind: String,
    pub entrypoint: String,
}

/// The fields of a [`Value::Gene`]. Held behind a pointer so the
/// variant does not set the size of every `Value`.
#[derive(Debug, Clone)]
pub struct GeneValue {
    pub symbol: String,
    pub gene_id: String,
    pub chrom: String,
    pub start: i64,
    pub end: i64,
    pub strand: String,
    pub biotype: String,
    pub description: String,
}

/// The fields of a [`Value::Variant`]. Held behind a pointer so the
/// variant does not set the size of every `Value`.
#[derive(Debug, Clone)]
pub struct VariantValue {
    pub chrom: String,
    pub pos: i64,
    pub id: String,
    pub ref_allele: String,
    pub alt_allele: String,
    /// QUAL; `None` when the file has `.` (missing).
    pub quality: Option<f64>,
    pub filter: String,
    pub info: RecordMap,
    /// The first sample's GT, such as `0/1` or `1|1`; empty when the file
    /// has no sample columns or no GT.
    pub genotype: String,
}

/// A sequence read from a file, typed by its letters: Protein when it has a
/// letter no nucleotide code uses (E, F, I, J, L, O, P, Q, Z, or a `*` stop),
/// RNA when it has U and no T, DNA otherwise. IUPAC ambiguity codes and X
/// (often used to mask bases) do not make a sequence a protein.
pub fn sequence_value(data: String) -> Value {
    let bytes = data.as_bytes();
    let protein_only = |b: &u8| {
        matches!(
            b.to_ascii_uppercase(),
            b'E' | b'F' | b'I' | b'J' | b'L' | b'O' | b'P' | b'Q' | b'Z' | b'*'
        )
    };
    if bytes.iter().any(protein_only) {
        Value::Protein(BioSequence { data })
    } else if bytes.iter().any(|b| b.eq_ignore_ascii_case(&b'U'))
        && !bytes.iter().any(|b| b.eq_ignore_ascii_case(&b'T'))
    {
        Value::RNA(BioSequence { data })
    } else {
        Value::DNA(BioSequence { data })
    }
}

/// Which alleles a genotype carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zygosity {
    HomRef,
    Het,
    HomAlt,
}

impl VariantValue {
    /// The zygosity of the first sample's genotype. `None` when there is no
    /// genotype, when it is missing (`./.`), or for a single called allele
    /// other than a lone `0`.
    pub fn zygosity(&self) -> Option<Zygosity> {
        zygosity(&self.genotype)
    }

    /// The INFO column as it appears in a VCF file: `.` when empty.
    pub fn info_text(&self) -> String {
        if self.info.is_empty() {
            return ".".to_string();
        }
        self.info
            .iter()
            .map(|(key, value)| match value {
                // INFO as read from a file, not yet parsed.
                Value::Str(raw) if key == "_raw" => raw.clone(),
                Value::Bool(true) => key.clone(),
                _ => format!("{key}={value}"),
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    /// QUAL as a value: Float, or nil when missing (`.` in the file).
    pub fn quality_value(&self) -> Value {
        match self.quality {
            Some(q) => Value::Float(q),
            None => Value::Nil,
        }
    }

    /// QUAL as VCF text: `.` when missing.
    pub fn quality_text(&self) -> String {
        match self.quality {
            Some(q) => format!("{q:.0}"),
            None => ".".to_string(),
        }
    }

    /// One table row, with the columns `write_vcf` reads back.
    pub fn to_record(&self) -> RecordMap {
        let mut record = RecordMap::with_capacity(9);
        record.insert("chrom".into(), Value::Str(self.chrom.clone()));
        record.insert("pos".into(), Value::Int(self.pos));
        record.insert("id".into(), Value::Str(self.id.clone()));
        record.insert("ref".into(), Value::Str(self.ref_allele.clone()));
        record.insert("alt".into(), Value::Str(self.alt_allele.clone()));
        record.insert("qual".into(), self.quality_value());
        record.insert("filter".into(), Value::Str(self.filter.clone()));
        record.insert("info".into(), Value::Str(self.info_text()));
        record.insert(
            "genotype".into(),
            if self.genotype.is_empty() {
                Value::Nil
            } else {
                Value::Str(self.genotype.clone())
            },
        );
        record
    }
}

/// The zygosity of a GT string such as `0/1`, `1|1` or `0/0`. Missing alleles
/// (`.`) are left out: `./1` has one called allele and no zygosity.
pub fn zygosity(gt: &str) -> Option<Zygosity> {
    if gt.is_empty() {
        return None;
    }
    let called: Vec<u32> = gt
        .split(['/', '|'])
        .filter(|a| *a != ".")
        .map(|a| a.parse().ok())
        .collect::<Option<Vec<u32>>>()?;
    match called.as_slice() {
        [] => None,
        alleles if alleles.iter().all(|&a| a == 0) => Some(Zygosity::HomRef),
        [_] => None,
        alleles if alleles.windows(2).any(|w| w[0] != w[1]) => Some(Zygosity::Het),
        _ => Some(Zygosity::HomAlt),
    }
}

/// The GT of one VCF sample column, given the FORMAT column that names its
/// fields. Empty when FORMAT has no GT.
pub fn sample_genotype(format: &str, sample: &str) -> String {
    match format.split(':').position(|key| key == "GT") {
        Some(i) => sample.split(':').nth(i).unwrap_or("").to_string(),
        None => String::new(),
    }
}

/// The fields of a [`Value::Genome`]. Held behind a pointer so the
/// variant does not set the size of every `Value`.
#[derive(Debug, Clone)]
pub struct GenomeValue {
    pub name: String,
    pub species: String,
    pub assembly: String,
    pub chromosomes: Vec<(String, i64)>,
}

/// State for a Future value (lazy thunk from async fn).
#[derive(Debug, Clone)]
pub enum FutureState {
    /// Not yet evaluated — holds the function's params, body, and closure env
    Pending {
        params: Vec<Param>,
        body: Vec<Spanned<Stmt>>,
        closure_env: Option<ClosureScope>,
        args: Vec<Value>,
        /// Arguments passed by name, bound when the future is awaited.
        named: Vec<(String, Value)>,
    },
    /// Already evaluated
    Resolved(Value),
}

/// Statistical measurement level for a table column (SPSS / Stata / Stevens taxonomy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MeasureLevel {
    Nominal,
    Ordinal,
    Scale,
}

impl MeasureLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            MeasureLevel::Nominal => "nominal",
            MeasureLevel::Ordinal => "ordinal",
            MeasureLevel::Scale => "scale",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "nominal" | "nom" | "categorical" | "factor" => Some(Self::Nominal),
            "ordinal" | "ord" | "ordered" => Some(Self::Ordinal),
            "scale" | "continuous" | "interval" | "ratio" | "numeric" => Some(Self::Scale),
            _ => None,
        }
    }
}

/// Canonical string lookup key for a coded value in value-label maps.
/// Normalizes integral floats (e.g. `1.0` from SPSS/Stata numeric storage)
/// to `"1"` so `Int(1)` and `Float(1.0)` resolve the same label.
pub fn canonical_code_key(val: &Value) -> Option<String> {
    match val {
        Value::Int(i) => Some(i.to_string()),
        Value::Float(f) if f.is_finite() => {
            if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
                Some((*f as i64).to_string())
            } else {
                Some(f.to_string())
            }
        }
        Value::Str(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn values_match_code(val: &Value, code: &Value) -> bool {
    match (val, code) {
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => {
            a.is_finite() && b.is_finite() && (a - b).abs() == 0.0
        }
        (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => {
            b.is_finite() && (*a as f64 - b).abs() == 0.0
        }
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        _ => false,
    }
}

/// User-declared missing value specification for a table column.
/// Supports discrete codes (e.g. `99` = Refused, `-9` = N/A, `".a"`)
/// and inclusive numeric ranges (e.g. `98..=99`).
#[derive(Debug, Clone, PartialEq)]
pub enum MissingSpec {
    Value(Value),
    Range { low: f64, high: f64 },
}

impl MissingSpec {
    pub fn matches(&self, val: &Value) -> bool {
        match self {
            MissingSpec::Value(code) => values_match_code(val, code),
            MissingSpec::Range { low, high } => match val {
                Value::Int(i) => {
                    let x = *i as f64;
                    x >= *low && x <= *high
                }
                Value::Float(f) => f.is_finite() && *f >= *low && *f <= *high,
                _ => false,
            },
        }
    }

    pub fn display_short(&self) -> String {
        match self {
            MissingSpec::Value(v) => format!("{v}"),
            MissingSpec::Range { low, high } => format!("{low}..{high}"),
        }
    }
}

/// Insertion-ordered map from canonical coded keys (e.g. `"1"`) to display labels (e.g. `"Male"`).
pub type ValueLabelMap = indexmap::IndexMap<String, String>;

/// Variable-dictionary metadata for a single column (SPSS / Stata style).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ColumnMeta {
    /// Human-readable variable label (e.g. "Systolic blood pressure (mmHg)").
    pub label: Option<String>,
    /// Value labels mapping canonical coded keys (e.g. `"1"` -> `"Male"`).
    pub value_labels: ValueLabelMap,
    /// User-defined missing codes or inclusive numeric ranges.
    pub missing_values: Vec<MissingSpec>,
    /// Statistical measurement level (Nominal, Ordinal, Scale).
    pub measure: Option<MeasureLevel>,
}

impl ColumnMeta {
    pub fn is_empty(&self) -> bool {
        self.label.is_none()
            && self.value_labels.is_empty()
            && self.missing_values.is_empty()
            && self.measure.is_none()
    }

    pub fn is_user_missing(&self, val: &Value) -> bool {
        self.missing_values.iter().any(|spec| spec.matches(val))
    }

    pub fn label_for(&self, val: &Value) -> Option<&str> {
        let key = canonical_code_key(val)?;
        self.value_labels.get(&key).map(|s| s.as_str())
    }
}

/// Dataset-level and per-column variable dictionary attached to a [`Table`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableMeta {
    pub dataset_label: Option<String>,
    pub columns: indexmap::IndexMap<String, ColumnMeta>,
}

impl TableMeta {
    /// The dictionary as plain values, so a language binding can carry it
    /// beside a table's rows and hand it back unchanged:
    ///
    /// ```text
    /// {dataset_label: Str or nil,
    ///  columns: {<column>: {label: Str or nil,
    ///                       value_labels: {<code>: Str, ...},
    ///                       missing: [<code> or {low: Float, high: Float}, ...],
    ///                       measure: "nominal" | "ordinal" | "scale" or nil}}}
    /// ```
    ///
    /// [`TableMeta::from_value`] reads it back to an equal dictionary.
    pub fn to_value(&self) -> Value {
        let text = |s: &Option<String>| s.clone().map_or(Value::Nil, Value::Str);
        let mut columns = RecordMap::new();
        for (name, column) in &self.columns {
            let labels: RecordMap = column
                .value_labels
                .iter()
                .map(|(code, label)| (code.clone(), Value::Str(label.clone())))
                .collect();
            let missing: Vec<Value> = column
                .missing_values
                .iter()
                .map(|spec| match spec {
                    MissingSpec::Value(code) => code.clone(),
                    MissingSpec::Range { low, high } => Value::Record(
                        RecordMap::from([
                            ("low".to_string(), Value::Float(*low)),
                            ("high".to_string(), Value::Float(*high)),
                        ])
                        .into(),
                    ),
                })
                .collect();
            let entry = RecordMap::from([
                ("label".to_string(), text(&column.label)),
                ("value_labels".to_string(), Value::Record(labels.into())),
                ("missing".to_string(), Value::List(missing.into())),
                (
                    "measure".to_string(),
                    column
                        .measure
                        .map_or(Value::Nil, |m| Value::Str(m.as_str().to_string())),
                ),
            ]);
            columns.insert(name.clone(), Value::Record(entry.into()));
        }
        Value::Record(
            RecordMap::from([
                ("dataset_label".to_string(), text(&self.dataset_label)),
                ("columns".to_string(), Value::Record(columns.into())),
            ])
            .into(),
        )
    }

    /// The dictionary [`TableMeta::to_value`] wrote, or what is wrong with
    /// the value. Missing keys are empty, so `{}` is an empty dictionary.
    pub fn from_value(value: &Value) -> std::result::Result<TableMeta, String> {
        // Hosts with fewer kinds of value send some forms differently: R
        // sends an empty record as an empty list and a one-item list as the
        // item itself. Both are read as meant.
        static EMPTY: std::sync::OnceLock<RecordMap> = std::sync::OnceLock::new();
        fn fields<'a>(value: &'a Value, what: &str) -> std::result::Result<&'a RecordMap, String> {
            match value {
                Value::Record(map) | Value::Map(map) => Ok(map),
                Value::List(items) if items.is_empty() => Ok(EMPTY.get_or_init(RecordMap::new)),
                other => Err(format!("{what} must be a record, got {}", other.type_of())),
            }
        }
        fn text(value: Option<&Value>, what: &str) -> std::result::Result<Option<String>, String> {
            match value {
                None | Some(Value::Nil) => Ok(None),
                Some(Value::Str(s)) => Ok(Some(s.clone())),
                Some(other) => Err(format!("{what} must be text, got {}", other.type_of())),
            }
        }
        fn number(value: Option<&Value>, what: &str) -> std::result::Result<f64, String> {
            match value {
                Some(Value::Int(n)) => Ok(*n as f64),
                Some(Value::Float(x)) => Ok(*x),
                _ => Err(format!("{what} must be a number")),
            }
        }
        let top = fields(value, "the table's dictionary")?;
        let mut meta = TableMeta {
            dataset_label: text(top.get("dataset_label"), "dataset_label")?,
            columns: indexmap::IndexMap::new(),
        };
        if let Some(columns) = top.get("columns").filter(|v| !matches!(v, Value::Nil)) {
            for (name, entry) in fields(columns, "columns")? {
                let entry = fields(entry, &format!("the dictionary of column '{name}'"))?;
                let mut column = ColumnMeta {
                    label: text(entry.get("label"), "label")?,
                    ..ColumnMeta::default()
                };
                if let Some(labels) = entry
                    .get("value_labels")
                    .filter(|v| !matches!(v, Value::Nil))
                {
                    for (code, label) in fields(labels, "value_labels")? {
                        let label = text(Some(label), "a value label")?.unwrap_or_default();
                        column.value_labels.insert(code.clone(), label);
                    }
                }
                let missing: Vec<Value> = match entry.get("missing") {
                    None | Some(Value::Nil) => Vec::new(),
                    Some(Value::List(items)) => items.iter().cloned().collect(),
                    Some(one) => vec![one.clone()],
                };
                {
                    {
                        for item in missing.iter() {
                            column.missing_values.push(match item {
                                Value::Record(range) | Value::Map(range) => MissingSpec::Range {
                                    low: number(range.get("low"), "a missing range's low")?,
                                    high: number(range.get("high"), "a missing range's high")?,
                                },
                                Value::Int(_)
                                | Value::Float(_)
                                | Value::Str(_)
                                | Value::Bool(_) => MissingSpec::Value(item.clone()),
                                other => {
                                    return Err(format!(
                                    "a missing code must be a number, text or true/false, got {}",
                                    other.type_of()
                                ))
                                }
                            });
                        }
                    }
                }
                column.measure = match text(entry.get("measure"), "measure")? {
                    None => None,
                    Some(level) => Some(MeasureLevel::parse(&level).ok_or_else(|| {
                        format!("measure must be nominal, ordinal or scale, got '{level}'")
                    })?),
                };
                meta.columns.insert(name.clone(), column);
            }
        }
        Ok(meta)
    }

    pub fn is_empty(&self) -> bool {
        self.dataset_label.is_none() && self.columns.values().all(|c| c.is_empty())
    }

    pub fn subset(&self, kept_columns: &[String]) -> Option<Arc<TableMeta>> {
        let mut out = TableMeta {
            dataset_label: self.dataset_label.clone(),
            columns: indexmap::IndexMap::new(),
        };
        for name in kept_columns {
            if let Some(cm) = self.columns.get(name) {
                if !cm.is_empty() {
                    out.columns.insert(name.clone(), cm.clone());
                }
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(Arc::new(out))
        }
    }
}

/// Row-major table with named columns and optional variable dictionary metadata.
#[derive(Debug, Clone)]
pub struct Table {
    pub columns: Vec<String>,
    /// Shared, so passing a table to a function or binding it to another
    /// name copies a pointer, not every row. Read through it as a `Vec`;
    /// to change rows use [`Table::rows_mut`], which copies them first only
    /// if another table still shares them.
    pub rows: Arc<Vec<Vec<Value>>>,
    /// Max display width per column (None = default 40).
    pub max_col_width: Option<usize>,
    /// Optional SPSS/Stata-style variable dictionary (variable labels, value
    /// labels, declared missing codes, measurement levels). `None` for plain
    /// tables so there is zero overhead when unused.
    pub meta: Option<Arc<TableMeta>>,
}

impl Table {
    /// Short type name for each column, in the vocabulary dplyr and pandas
    /// users read: `int`, `dbl`, `str`, `bool`.
    ///
    /// Derived from the values rather than a declared schema, because BioLang
    /// tables carry no column types. Nil is ignored so one missing value does
    /// not turn a numeric column into `any`, and a genuinely mixed column says
    /// `any` rather than claiming a type it does not have.
    pub fn column_types(&self) -> Vec<&'static str> {
        (0..self.columns.len())
            .map(|index| {
                let mut saw_int = false;
                let mut saw_float = false;
                let mut saw_str = false;
                let mut saw_bool = false;
                let mut saw_other = false;
                for row in self.rows.iter() {
                    match row.get(index) {
                        None | Some(Value::Nil) => {}
                        Some(Value::Int(_)) => saw_int = true,
                        Some(Value::Float(_)) => saw_float = true,
                        Some(Value::Str(_)) => saw_str = true,
                        Some(Value::Bool(_)) => saw_bool = true,
                        Some(_) => saw_other = true,
                    }
                }
                match (saw_other, saw_str, saw_bool, saw_float, saw_int) {
                    (true, ..) => "any",
                    (_, true, false, false, false) => "str",
                    (_, false, true, false, false) => "bool",
                    // An int mixed with floats is still a numeric column.
                    (_, false, false, true, _) => "dbl",
                    (_, false, false, false, true) => "int",
                    (_, false, false, false, false) => "nil",
                    _ => "any",
                }
            })
            .collect()
    }

    /// The rows, to change in place.
    pub fn rows_mut(&mut self) -> &mut Vec<Vec<Value>> {
        Arc::make_mut(&mut self.rows)
    }

    /// The rows by value: taken without copying when no other table shares them.
    pub fn into_rows(self) -> Vec<Vec<Value>> {
        Arc::try_unwrap(self.rows).unwrap_or_else(|shared| (*shared).clone())
    }

    pub fn new(columns: Vec<String>, rows: Vec<Vec<Value>>) -> Self {
        Self {
            columns,
            rows: Arc::new(rows),
            max_col_width: None,
            meta: None,
        }
    }

    /// A table over rows another table already holds, without copying them.
    pub fn shared(columns: Vec<String>, rows: Arc<Vec<Vec<Value>>>) -> Self {
        Self {
            columns,
            rows,
            max_col_width: None,
            meta: None,
        }
    }

    pub fn empty() -> Self {
        Self {
            columns: Vec::new(),
            rows: Arc::new(Vec::new()),
            max_col_width: None,
            meta: None,
        }
    }

    /// Attach optional variable-dictionary metadata.
    pub fn with_meta(mut self, meta: Option<Arc<TableMeta>>) -> Self {
        self.meta = meta;
        self
    }

    /// Mutable access to the table's variable dictionary (copy-on-write).
    pub fn meta_mut(&mut self) -> &mut TableMeta {
        let arc = self
            .meta
            .get_or_insert_with(|| Arc::new(TableMeta::default()));
        Arc::make_mut(arc)
    }

    /// Look up variable-dictionary metadata for a column by name.
    pub fn col_meta(&self, name: &str) -> Option<&ColumnMeta> {
        self.meta.as_ref()?.columns.get(name)
    }

    /// Look up variable-dictionary metadata for a column by index.
    pub fn col_meta_at(&self, col_ix: usize) -> Option<&ColumnMeta> {
        let name = self.columns.get(col_ix)?;
        self.col_meta(name)
    }

    /// True if `val` is system-missing (`Nil` or non-finite `Float`) OR matches
    /// any user-declared missing code/range on column `col_ix`.
    pub fn is_missing(&self, col_ix: usize, val: &Value) -> bool {
        match val {
            Value::Nil => true,
            Value::Float(f) if !f.is_finite() => true,
            _ => self
                .col_meta_at(col_ix)
                .map(|m| m.is_user_missing(val))
                .unwrap_or(false),
        }
    }

    /// Look up a value label for `val` in column `col_ix`, if defined.
    pub fn value_label(&self, col_ix: usize, val: &Value) -> Option<&str> {
        self.col_meta_at(col_ix)?.label_for(val)
    }

    /// Extract valid (non-missing) finite numeric values from column `col_ix`,
    /// automatically excluding both system `Nil`/NaN and user-declared missing codes.
    pub fn valid_numeric_column(&self, col_ix: usize) -> Vec<f64> {
        let mut out = Vec::new();
        for row in self.rows.iter() {
            let Some(val) = row.get(col_ix) else {
                continue;
            };
            if self.is_missing(col_ix, val) {
                continue;
            }
            match val {
                Value::Int(i) => out.push(*i as f64),
                Value::Float(f) if f.is_finite() => out.push(*f),
                _ => {}
            }
        }
        out
    }

    /// Propagate variable-dictionary metadata for a subset of columns.
    pub fn subset_meta(&self, kept_columns: &[String]) -> Option<Arc<TableMeta>> {
        self.meta.as_ref()?.subset(kept_columns)
    }

    /// Return a new table where all cells matching column-level user-missing
    /// specifications are replaced with `Value::Nil`.
    pub fn apply_missing(&self) -> Table {
        if self.meta.is_none() {
            return self.clone();
        }
        let rows: Vec<Vec<Value>> = self
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .enumerate()
                    .map(|(ci, val)| {
                        if self.is_missing(ci, val) {
                            Value::Nil
                        } else {
                            val.clone()
                        }
                    })
                    .collect()
            })
            .collect();
        Table {
            columns: self.columns.clone(),
            rows: Arc::new(rows),
            max_col_width: self.max_col_width,
            meta: self.meta.clone(),
        }
    }

    /// Return a new table where coded values with defined value labels are
    /// replaced by their `Value::Str` label (and user-missing cells become `Nil`).
    /// When `target_cols` is `None`, applies to every column that has value labels.
    pub fn decode_labels(&self, target_cols: Option<&[String]>) -> Table {
        let Some(meta) = &self.meta else {
            return self.clone();
        };
        let col_active: Vec<bool> = self
            .columns
            .iter()
            .map(|name| {
                let has_labels = meta
                    .columns
                    .get(name)
                    .map(|m| !m.value_labels.is_empty())
                    .unwrap_or(false);
                if !has_labels {
                    return false;
                }
                match target_cols {
                    Some(wanted) => wanted.iter().any(|w| w == name),
                    None => true,
                }
            })
            .collect();
        let rows: Vec<Vec<Value>> = self
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .enumerate()
                    .map(|(ci, val)| {
                        if !col_active.get(ci).copied().unwrap_or(false) {
                            return val.clone();
                        }
                        if self.is_missing(ci, val) {
                            return Value::Nil;
                        }
                        if let Some(lbl) = self.value_label(ci, val) {
                            Value::Str(lbl.to_string())
                        } else {
                            val.clone()
                        }
                    })
                    .collect()
            })
            .collect();
        Table {
            columns: self.columns.clone(),
            rows: Arc::new(rows),
            max_col_width: self.max_col_width,
            meta: self.meta.clone(),
        }
    }

    /// Set the max display width per column.
    pub fn with_col_width(mut self, width: usize) -> Self {
        self.max_col_width = Some(width);
        self
    }

    pub fn num_rows(&self) -> usize {
        self.rows.len()
    }

    pub fn num_cols(&self) -> usize {
        self.columns.len()
    }

    pub fn col_index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }

    /// The column of a VCF field: `ref`, `REF` as in the file, or `ref_` as
    /// vcf_parse() names it.
    pub fn vcf_col(&self, name: &str) -> Option<usize> {
        self.col_index(name)
            .or_else(|| self.col_index(&name.to_uppercase()))
            .or_else(|| self.col_index(&format!("{name}_")))
    }

    /// The table of a list of Variants, which is what read_vcf() gives, with
    /// the columns of [`VariantValue::to_record`]. `None` when the list holds
    /// anything else.
    pub fn from_variants(items: &[Value]) -> Option<Table> {
        let mut rows = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Value::Variant(variant) => {
                    rows.push(variant.to_record().into_iter().map(|(_, v)| v).collect())
                }
                _ => return None,
            }
        }
        let columns = [
            "chrom", "pos", "id", "ref", "alt", "qual", "filter", "info", "genotype",
        ];
        Some(Table::new(
            columns.iter().map(|c| c.to_string()).collect(),
            rows,
        ))
    }

    /// Convert row i to a Record, with its fields in column order.
    pub fn row_to_record(&self, i: usize) -> RecordMap {
        let mut map = RecordMap::new();
        if let Some(row) = self.rows.get(i) {
            for (ci, col) in self.columns.iter().enumerate() {
                if let Some(val) = row.get(ci) {
                    map.insert(col.clone(), val.clone());
                }
            }
        }
        map
    }

    /// Build a Table from a list of Records. Column order from first record.
    pub fn from_records(records: &[RecordMap]) -> Self {
        if records.is_empty() {
            return Self::empty();
        }
        // The first record's fields, in the order they were written. A
        // RecordMap keeps insertion order, so this is the same on every run.
        let columns: Vec<String> = records[0].keys().cloned().collect();

        let rows: Vec<Vec<Value>> = records
            .iter()
            .map(|rec| {
                columns
                    .iter()
                    .map(|c| rec.get(c).cloned().unwrap_or(Value::Nil))
                    .collect()
            })
            .collect();

        Self {
            columns,
            rows: Arc::new(rows),
            max_col_width: None,
            meta: None,
        }
    }
}

impl PartialEq for Table {
    fn eq(&self, other: &Self) -> bool {
        self.columns == other.columns && self.rows == other.rows
    }
}

/// Why a stream ended before its data did.
///
/// An iterator yields values and has no way to hand back an error, so a reader
/// that meets a record it cannot parse says why here and then ends. Whoever
/// drains the stream (`next_checked`, `try_collect_all`) turns that into an
/// error, rather than a damaged file reading as a shorter one. Streams made
/// from another stream (`map`, `filter`, `take`...) share its failure, so the
/// error reaches the end of the pipeline.
#[derive(Clone, Default)]
pub struct StreamFailure(Arc<Mutex<Option<crate::error::BioLangError>>>);

impl StreamFailure {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that the data could not be read, and why. The first reason is
    /// kept.
    pub fn report(&self, message: impl Into<String>) {
        self.report_error(crate::error::BioLangError::runtime(
            crate::error::ErrorKind::IOError,
            message,
            None,
        ));
    }

    /// Record the error that ended the stream, such as one raised by the
    /// function a lazy `map` calls. The first is kept.
    pub fn report_error(&self, error: crate::error::BioLangError) {
        let mut slot = self.0.lock().unwrap();
        if slot.is_none() {
            *slot = Some(error);
        }
    }

    pub fn error(&self) -> Option<crate::error::BioLangError> {
        self.0.lock().unwrap().clone()
    }
}

/// A lazy stream backed by a shared iterator.
/// Streams are consumed once — calling next() advances the iterator.
/// After exhaustion, `is_exhausted()` returns true and subsequent iteration
/// attempts can be detected (use `check_not_exhausted()` for error reporting).
#[derive(Clone)]
pub struct StreamValue {
    pub label: String,
    inner: Arc<Mutex<Box<dyn Iterator<Item = Value> + Send>>>,
    // One allocation for the flags and the failure: a Value holds a stream
    // inline, and every Value pays for its size.
    state: Arc<StreamState>,
}

struct StreamState {
    exhausted: std::sync::atomic::AtomicBool,
    started: std::sync::atomic::AtomicBool,
    failure: StreamFailure,
}

impl StreamValue {
    pub fn new(label: impl Into<String>, iter: Box<dyn Iterator<Item = Value> + Send>) -> Self {
        Self::with_failure(label, iter, StreamFailure::new())
    }

    /// A stream whose iterator reports, through `failure`, why it ended early.
    pub fn with_failure(
        label: impl Into<String>,
        iter: Box<dyn Iterator<Item = Value> + Send>,
        failure: StreamFailure,
    ) -> Self {
        Self {
            label: label.into(),
            inner: Arc::new(Mutex::new(iter)),
            state: Arc::new(StreamState {
                exhausted: std::sync::atomic::AtomicBool::new(false),
                started: std::sync::atomic::AtomicBool::new(false),
                failure,
            }),
        }
    }

    /// A stream of results: it ends at the first error, and gives it. What a
    /// reader returns when a file may turn out to be damaged half way.
    pub fn from_results(
        label: impl Into<String>,
        mut results: impl Iterator<Item = Result<Value, crate::error::BioLangError>> + Send + 'static,
    ) -> Self {
        let failure = StreamFailure::new();
        let report = failure.clone();
        let mut done = false;
        let values = std::iter::from_fn(move || {
            if done {
                return None;
            }
            let value = match results.next() {
                Some(Ok(value)) => Some(value),
                Some(Err(error)) => {
                    report.report_error(error);
                    None
                }
                None => None,
            };
            done = value.is_none();
            value
        });
        Self::with_failure(label, Box::new(values), failure)
    }

    /// A stream made from this one (`iter` pulls from it), sharing its failure.
    pub fn derive(
        &self,
        label: impl Into<String>,
        iter: Box<dyn Iterator<Item = Value> + Send>,
    ) -> Self {
        Self::with_failure(label, iter, self.state.failure.clone())
    }

    /// Why the stream ended early, if it did.
    pub fn failure(&self) -> Option<crate::error::BioLangError> {
        self.state.failure.error()
    }

    /// The slot this stream's failure is kept in, for code that feeds a
    /// stream from another thread and must say why it stopped.
    pub fn failure_handle(&self) -> StreamFailure {
        self.state.failure.clone()
    }

    /// The next value, or the reason the stream ended early once it has.
    pub fn next_checked(&self) -> Result<Option<Value>, crate::error::BioLangError> {
        match self.next() {
            Some(value) => Ok(Some(value)),
            None => match self.failure() {
                Some(error) => Err(error),
                None => Ok(None),
            },
        }
    }

    /// Everything left in the stream, or the reason it ended early.
    pub fn try_collect_all(&self) -> Result<Vec<Value>, crate::error::BioLangError> {
        let mut items = Vec::new();
        while let Some(value) = self.next_checked()? {
            crate::memory::push(&mut items, value, &self.label)?;
        }
        Ok(items)
    }

    /// Pull the next value from the stream. Returns None when exhausted.
    pub fn next(&self) -> Option<Value> {
        self.state
            .started
            .store(true, std::sync::atomic::Ordering::Relaxed);
        // What the caller keeps of the stream may be all of it.
        let result = match crate::memory::check() {
            Ok(()) => self.inner.lock().unwrap().next(),
            Err(error) => {
                self.state.failure.report_error(error);
                None
            }
        };
        if result.is_none() {
            self.state
                .exhausted
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        result
    }

    /// Returns true if this stream has been fully consumed.
    pub fn is_exhausted(&self) -> bool {
        self.state
            .exhausted
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Returns true if iteration has started on this stream.
    pub fn is_started(&self) -> bool {
        self.state
            .started
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Collect all remaining items into a Vec.
    pub fn collect_all(&self) -> Vec<Value> {
        let mut items = Vec::new();
        while let Some(v) = self.next() {
            items.push(v);
        }
        items
    }

    /// Create a stream from an existing Vec (useful for testing and list-to-stream).
    pub fn from_list(label: impl Into<String>, items: Vec<Value>) -> Self {
        Self::new(label, Box::new(items.into_iter()))
    }
}

impl fmt::Debug for StreamValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Stream({})", self.label)
    }
}

impl PartialEq for StreamValue {
    fn eq(&self, other: &Self) -> bool {
        // Streams are identity-compared (same Arc)
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

/// Describes how many arguments a native function accepts.
#[derive(Debug, Clone, PartialEq)]
pub enum Arity {
    Exact(usize),
    AtLeast(usize),
    Range(usize, usize),
}

impl Value {
    pub fn type_of(&self) -> Type {
        match self {
            Value::Nil => Type::Nil,
            Value::Bool(_) => Type::Bool,
            Value::Int(_) => Type::Int,
            Value::Float(_) => Type::Float,
            Value::Str(_) => Type::Str,
            Value::List(_) => Type::List,
            Value::Map(_) => Type::Map,
            Value::Record(_) => Type::Record,
            Value::Function(_) => Type::Function,
            Value::NativeFunction { .. } => Type::Function,
            Value::Formula(_) => Type::Formula,
            Value::DNA(_) => Type::DNA,
            Value::RNA(_) => Type::RNA,
            Value::Protein(_) => Type::Protein,
            Value::Stream(_) => Type::Stream,
            Value::Table(_) => Type::Table,
            Value::Interval(_) => Type::Interval,
            Value::Matrix(_) => Type::Matrix,
            Value::Range { .. } => Type::Range,
            Value::EnumValue(_) => Type::Enum,
            Value::PluginFunction(_) => Type::Function,
            Value::Set(_) => Type::Set,
            Value::Tuple(_) => Type::Tuple,
            Value::Regex { .. } => Type::Regex,
            Value::Future(_) => Type::Future,
            Value::Kmer(_) => Type::Kmer,
            Value::SparseMatrix(_) => Type::SparseMatrix,
            Value::CompiledClosure(h) if h.is::<DatabaseHandle>() => Type::Database,
            Value::CompiledClosure(_) => Type::Function,
            Value::Gene(_) => Type::Gene,
            Value::Variant(_) => Type::Variant,
            Value::Genome(_) => Type::Genome,
            Value::Quality(_) => Type::Quality,
            Value::AlignedRead(_) => Type::AlignedRead,
        }
    }

    /// Added to an error about a Float found where an Int is needed. Since
    /// `/` gives a Float, that Float is often a quotient meant as an index or
    /// a count; but the value does not say where it came from (`sleep(0.5)`
    /// divides nothing), so the hint offers `/` as a cause, not a diagnosis.
    pub fn int_hint(&self) -> &'static str {
        if matches!(self, Value::Float(_)) {
            "; if it came from `/`, which always gives a Float (5 / 2 is 2.5), use idiv(a, b) for a whole-number quotient, otherwise int(x) or round(x)"
        } else {
            ""
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Nil => false,
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Map(m) => !m.is_empty(),
            Value::Record(r) => !r.is_empty(),
            Value::Table(t) => !t.rows.is_empty(),
            Value::Matrix(m) => m.nrow > 0 && m.ncol > 0,
            Value::Range {
                start,
                end,
                inclusive,
            } => {
                if *inclusive {
                    end >= start
                } else {
                    end > start
                }
            }
            Value::Set(items) => !items.is_empty(),
            Value::Tuple(items) => !items.is_empty(),
            Value::Kmer(_) => true,
            Value::SparseMatrix(sm) => sm.nnz() > 0,
            Value::Quality(q) => !q.is_empty(),
            _ => true,
        }
    }

    pub fn is_callable(&self) -> bool {
        matches!(self, Value::Function(_) | Value::NativeFunction { .. })
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// A whole number, such as a position or a count. R and JSON write 100 as
    /// 100.0, so a Float without a fraction is one.
    pub fn as_whole(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            Value::Float(f) if f.fract() == 0.0 && f.abs() < 9e15 => Some(*f as i64),
            _ => None,
        }
    }

    /// A name, such as a chromosome or a gene. A column of names that are all
    /// numbers, such as chromosomes 1 and 2 or Entrez genes, is read from a
    /// file as numbers, so a whole number is a name too.
    pub fn as_name(&self) -> Option<std::borrow::Cow<'_, str>> {
        match self {
            Value::Str(s) => Some(s.as_str().into()),
            other => other.as_whole().map(|n| n.to_string().into()),
        }
    }

    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(n) => Some(*n as f64),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

/// If `items` is a uniform list of Records (all same keys), convert to Table for display.
fn list_of_records_as_table(items: &[Value]) -> Option<Table> {
    // Extract keys from first record
    let first_keys: Vec<String> = match &items[0] {
        Value::Record(m) => {
            let mut keys: Vec<String> = m.keys().cloned().collect();
            keys.sort();
            keys
        }
        _ => return None,
    };
    // Verify all items are Records with the same keys
    for item in &items[1..] {
        match item {
            Value::Record(m) => {
                let mut keys: Vec<String> = m.keys().cloned().collect();
                keys.sort();
                if keys != first_keys {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let rows: Vec<Vec<Value>> = items
        .iter()
        .map(|item| {
            if let Value::Record(m) = item {
                first_keys
                    .iter()
                    .map(|k| m.get(k).cloned().unwrap_or(Value::Nil))
                    .collect()
            } else {
                vec![]
            }
        })
        .collect();
    Some(Table::new(first_keys, rows))
}

/// Flatten a value string so it occupies exactly one line of a table cell.
///
/// A table row is one line. A cell holding a newline does not merely look
/// untidy -- it splits the row in two and every column after it loses its
/// alignment, including the rows below. Width arithmetic goes wrong at the
/// same time, because a newline counts as one character while occupying none.
///
/// This is ordinary data, not an edge case: BioContainers descriptions from
/// Quay are Markdown, GFF attributes carry embedded newlines, and any CSV
/// field quoted across lines does too. Carriage returns and tabs are replaced
/// for the same reason -- both move the cursor and neither is one column wide.
///
/// Substitution is one character for one character, so a caller that has
/// already measured the string does not have to measure it again.
pub fn single_line_cell(value: &str) -> String {
    const BREAKS: [char; 3] = ['\n', '\r', '\t'];
    if !value.contains(BREAKS) {
        return value.to_string();
    }
    value
        .chars()
        .map(|c| if BREAKS.contains(&c) { ' ' } else { c })
        .collect()
}

/// A value as one table cell: on one line, and a small non-zero float in
/// scientific notation (4.1e-8), which would otherwise print as a long run of
/// zeros that the column width cuts off before any digit shows.
pub fn table_cell(value: &Value) -> String {
    if let Value::Float(x) = value {
        if x.is_finite() && *x != 0.0 && x.abs() < 1e-4 {
            return scientific(*x);
        }
    }
    single_line_cell(&format!("{value}"))
}

/// Scientific notation with at most 4 significant digits, trailing zeros
/// dropped: 4.1e-8, 1.235e-12.
fn scientific(x: f64) -> String {
    let text = format!("{x:.3e}");
    match text.split_once('e') {
        Some((mantissa, exponent)) if mantissa.contains('.') => {
            let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
            format!("{mantissa}e{exponent}")
        }
        _ => text,
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nil => write!(f, "nil"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(v) => {
                if v.fract() == 0.0 {
                    write!(f, "{v:.1}")
                } else {
                    write!(f, "{v}")
                }
            }
            Value::Str(s) => write!(f, "{s}"),
            Value::List(items) => {
                // Auto-table: if all items are Records with the same keys, display as table
                if items.len() >= 2 {
                    if let Some(table) = list_of_records_as_table(items) {
                        return write!(f, "{}", Value::Table(table));
                    }
                }
                write!(f, "[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, "]")
            }
            Value::Map(map) | Value::Record(map) => {
                // A HashMap iterates in a different order every run, so the
                // same record printed twice used to come back with its fields
                // rearranged — the homepage example rendered six different ways
                // across twelve clicks. Sort, matching `keys()`, `values()` and
                // `table()`, so a printed record is stable and diffable.
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort_unstable();
                write!(f, "{{")?;
                for (i, k) in keys.into_iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    let v = &map[k];
                    write!(f, "{k}: {v}")?;
                }
                write!(f, "}}")
            }
            Value::Function(function_) => {
                let FunctionValue { name, .. } = &**function_;
                write!(f, "<fn {}>", name.as_deref().unwrap_or("anonymous"))
            }
            Value::NativeFunction { name, .. } => write!(f, "<builtin {name}>"),
            Value::Formula(_) => write!(f, "<formula>"),
            Value::DNA(seq) => write!(f, "DNA({})", seq.data),
            Value::RNA(seq) => write!(f, "RNA({})", seq.data),
            Value::Protein(seq) => write!(f, "Protein({})", seq.data),
            Value::Stream(s) => write!(f, "<stream {}>", s.label),
            Value::Table(t) => {
                write!(f, "Table: {} rows x {} cols", t.num_rows(), t.num_cols())?;
                // set_dataset_label's label, so it is seen where the table is.
                match t.meta.as_ref().and_then(|m| m.dataset_label.as_deref()) {
                    Some(label) => writeln!(f, ", dataset label {label:?}")?,
                    None => writeln!(f)?,
                }
                if t.columns.is_empty() {
                    return write!(f, "(empty)");
                }
                // Compute column widths (header vs data), cap per column
                let show = t.rows.len().min(20);
                let mut widths: Vec<usize> = t.columns.iter().map(|c| c.chars().count()).collect();
                for row in &t.rows[..show] {
                    for (i, val) in row.iter().enumerate() {
                        if i < widths.len() {
                            let s = table_cell(val);
                            widths[i] = widths[i].max(s.chars().count());
                        }
                    }
                }
                // Cap each column width
                let cap = t.max_col_width.unwrap_or(40);
                for w in &mut widths {
                    *w = (*w).min(cap);
                }
                // The type row is printed under the header, so its label has to
                // fit too: a clipped `<bool` reads as a rendering fault.
                let types = t.column_types();
                for (index, name) in types.iter().enumerate() {
                    if let Some(width) = widths.get_mut(index) {
                        *width = (*width).max(name.chars().count() + 2);
                    }
                }
                // Header
                let hdr: Vec<String> = t
                    .columns
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let clen = c.chars().count();
                        if clen < widths[i] {
                            format!("{}{}", c, " ".repeat(widths[i] - clen))
                        } else {
                            c.clone()
                        }
                    })
                    .collect();
                writeln!(f, " {}", hdr.join(" | "))?;
                // Column types under the headers, the way a tibble prints them.
                // Knowing a column is `str` rather than `int` is most of what
                // people are checking for when they print a table at all.
                let typed: Vec<String> = types
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let label = format!("<{name}>");
                        let len = label.chars().count();
                        let width = widths.get(i).copied().unwrap_or(len);
                        if len < width {
                            format!("{}{}", label, " ".repeat(width - len))
                        } else {
                            label.chars().take(width).collect()
                        }
                    })
                    .collect();
                writeln!(f, " {}", typed.join(" | "))?;
                // Separator
                let sep: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
                writeln!(f, " {}", sep.join("-+-"))?;
                // Data rows
                for row in &t.rows[..show] {
                    let vals: Vec<String> = row
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let s = table_cell(v);
                            let w = widths.get(i).copied().unwrap_or(0);
                            let slen = s.chars().count();
                            if slen > w {
                                let truncated: String =
                                    s.chars().take(w.saturating_sub(1)).collect();
                                format!("{}~", truncated)
                            } else if slen < w {
                                format!("{}{}", s, " ".repeat(w - slen))
                            } else {
                                s
                            }
                        })
                        .collect();
                    writeln!(f, " {}", vals.join(" | "))?;
                }
                if t.rows.len() > show {
                    write!(f, " # {} more rows", t.rows.len() - show)?;
                }
                Ok(())
            }
            Value::Interval(iv) => write!(f, "{iv}"),
            Value::Matrix(m) => write!(f, "{m}"),
            Value::Range {
                start,
                end,
                inclusive,
            } => {
                if *inclusive {
                    write!(f, "{start}..={end}")
                } else {
                    write!(f, "{start}..{end}")
                }
            }
            Value::EnumValue(enumvalue_) => {
                let EnumInstance {
                    enum_name,
                    variant,
                    fields,
                } = &**enumvalue_;
                if fields.is_empty() {
                    write!(f, "{enum_name}::{variant}")
                } else {
                    let args: Vec<String> = fields.iter().map(|v| format!("{v}")).collect();
                    write!(f, "{enum_name}::{variant}({})", args.join(", "))
                }
            }
            Value::PluginFunction(pluginfunction_) => {
                let PluginFunctionValue {
                    plugin_name,
                    operation,
                    ..
                } = &**pluginfunction_;
                write!(f, "<plugin:{plugin_name}.{operation}>")
            }
            Value::Set(items) => {
                write!(f, "#{{")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, "}}")
            }
            Value::Regex { pattern, flags } => write!(f, "/{pattern}/{flags}"),
            Value::Future(_) => write!(f, "<future>"),
            Value::Kmer(km) => write!(f, "{km}"),
            Value::SparseMatrix(sm) => write!(f, "{sm}"),
            Value::Tuple(items) => {
                write!(f, "(")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{item}")?;
                }
                if items.len() == 1 {
                    write!(f, ",")?;
                }
                write!(f, ")")
            }
            Value::CompiledClosure(h) => match h.downcast_ref::<DatabaseHandle>() {
                Some(db) => write!(f, "<Database {}>", db.path),
                None => write!(f, "<compiled fn>"),
            },
            Value::Gene(gene_) => {
                let GeneValue {
                    symbol,
                    chrom,
                    start,
                    end,
                    strand,
                    biotype,
                    ..
                } = &**gene_;
                // An unknown strand shows as ".", as in BED and GFF.
                let strand = if strand.is_empty() {
                    "."
                } else {
                    strand.as_str()
                };
                write!(
                    f,
                    "Gene({symbol} {chrom}:{start}-{end}:{strand} [{biotype}])"
                )
            }
            Value::Variant(variant_) => {
                let VariantValue {
                    chrom,
                    pos,
                    ref_allele,
                    alt_allele,
                    ..
                } = &**variant_;
                let quality = variant_.quality_text();
                write!(
                    f,
                    "Variant({chrom}:{pos} {ref_allele}>{alt_allele} Q={quality})"
                )
            }
            Value::Genome(genome_) => {
                let GenomeValue { name, assembly, .. } = &**genome_;
                write!(f, "Genome({name} {assembly})")
            }
            Value::Quality(scores) => {
                let ascii: String = scores.iter().map(|&b| (b + 33) as char).collect();
                write!(f, "Quality({ascii})")
            }
            Value::AlignedRead(r) => {
                write!(
                    f,
                    "AlignedRead({} {}:{} {})",
                    r.qname, r.rname, r.pos, r.cigar
                )
            }
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Nil, Value::Nil) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Int(a), Value::Float(b)) => (*a as f64) == *b,
            (Value::Float(a), Value::Int(b)) => *a == (*b as f64),
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::DNA(a), Value::DNA(b)) => a == b,
            (Value::RNA(a), Value::RNA(b)) => a == b,
            (Value::Protein(a), Value::Protein(b)) => a == b,
            (Value::Table(a), Value::Table(b)) => a == b,
            (Value::Interval(a), Value::Interval(b)) => a == b,
            (Value::Matrix(a), Value::Matrix(b)) => a == b,
            (
                Value::Range {
                    start: s1,
                    end: e1,
                    inclusive: i1,
                },
                Value::Range {
                    start: s2,
                    end: e2,
                    inclusive: i2,
                },
            ) => s1 == s2 && e1 == e2 && i1 == i2,
            (Value::EnumValue(a), Value::EnumValue(b)) => {
                a.enum_name == b.enum_name && a.variant == b.variant && a.fields == b.fields
            }
            (Value::PluginFunction(a), Value::PluginFunction(b)) => {
                a.plugin_name == b.plugin_name && a.operation == b.operation
            }
            (Value::Set(a), Value::Set(b)) => a == b,
            (Value::Tuple(a), Value::Tuple(b)) => a == b,
            (
                Value::Regex {
                    pattern: a,
                    flags: af,
                },
                Value::Regex {
                    pattern: b,
                    flags: bf,
                },
            ) => a == b && af == bf,
            (Value::Kmer(a), Value::Kmer(b)) => a == b,
            (Value::SparseMatrix(a), Value::SparseMatrix(b)) => a == b,
            (Value::CompiledClosure(a), Value::CompiledClosure(b)) => Arc::ptr_eq(a, b),
            (Value::Gene(a), Value::Gene(b)) => a.symbol == b.symbol && a.gene_id == b.gene_id,
            (Value::Variant(a), Value::Variant(b)) => {
                a.chrom == b.chrom
                    && a.pos == b.pos
                    && a.ref_allele == b.ref_allele
                    && a.alt_allele == b.alt_allele
            }
            (Value::Genome(a), Value::Genome(b)) => a.name == b.name && a.assembly == b.assembly,
            (Value::Quality(a), Value::Quality(b)) => a == b,
            (Value::AlignedRead(a), Value::AlignedRead(b)) => a == b,
            // By content, whatever order the fields were written in.
            (Value::Record(a), Value::Record(b)) => a == b,
            (Value::Map(a), Value::Map(b)) => a == b,
            _ => false,
        }
    }
}

#[cfg(test)]
mod table_type_tests {
    use super::*;

    fn table(columns: &[&str], rows: Vec<Vec<Value>>) -> Table {
        Table::new(columns.iter().map(|c| (*c).to_string()).collect(), rows)
    }

    #[test]
    fn infers_the_familiar_short_type_names() {
        let t = table(
            &["gene", "n", "score", "hit"],
            vec![vec![
                Value::Str("TP53".into()),
                Value::Int(3),
                Value::Float(1.5),
                Value::Bool(true),
            ]],
        );
        assert_eq!(t.column_types(), vec!["str", "int", "dbl", "bool"]);
    }

    #[test]
    fn a_missing_value_does_not_change_a_column_type() {
        let t = table(
            &["n"],
            vec![vec![Value::Int(1)], vec![Value::Nil], vec![Value::Int(3)]],
        );
        assert_eq!(t.column_types(), vec!["int"]);
    }

    #[test]
    fn ints_mixed_with_floats_are_one_numeric_column() {
        let t = table(&["x"], vec![vec![Value::Int(1)], vec![Value::Float(2.5)]]);
        assert_eq!(t.column_types(), vec!["dbl"]);
    }

    #[test]
    fn a_genuinely_mixed_column_says_any_rather_than_guessing() {
        let t = table(
            &["x"],
            vec![vec![Value::Int(1)], vec![Value::Str("a".into())]],
        );
        assert_eq!(t.column_types(), vec!["any"]);
    }

    #[test]
    fn an_all_nil_column_reports_nil() {
        let t = table(&["x"], vec![vec![Value::Nil]]);
        assert_eq!(t.column_types(), vec!["nil"]);
    }

    #[test]
    fn printing_puts_the_type_row_under_the_header_without_clipping_it() {
        let t = table(&["a"], vec![vec![Value::Bool(true)]]);
        let rendered = format!("{}", Value::Table(t));
        // A clipped `<bool` would read as a rendering fault.
        assert!(rendered.contains("<bool>"), "{rendered}");
        let lines: Vec<&str> = rendered.lines().collect();
        assert!(
            lines[2].contains("<bool>"),
            "type row misplaced:\n{rendered}"
        );
    }
}

#[cfg(test)]
mod single_line_cell_tests {
    use super::{single_line_cell, table_cell, Table, Value};

    #[test]
    fn a_tiny_float_cell_is_shown_in_scientific_notation() {
        assert_eq!(table_cell(&Value::Float(0.000000041)), "4.1e-8");
        assert_eq!(table_cell(&Value::Float(1.23456e-300)), "1.235e-300");
        assert_eq!(table_cell(&Value::Float(-2e-5)), "-2e-5");
        // Zero and ordinary numbers print as before.
        assert_eq!(table_cell(&Value::Float(0.0)), "0.0");
        assert_eq!(table_cell(&Value::Float(0.5)), "0.5");
        let table = Table::new(vec!["p".to_string()], vec![vec![Value::Float(4.1e-8)]]);
        let shown = format!("{}", Value::Table(table));
        assert!(shown.contains("4.1e-8"), "{shown}");
        assert!(!shown.contains("0.0000"), "{shown}");
    }

    // A table row is one line. These pin that a value carrying a newline is
    // flattened before it is measured or padded, because the failure is not
    // cosmetic: the row splits in two and every column after it, on every
    // later row, loses its alignment.

    #[test]
    fn text_without_breaks_is_returned_unchanged() {
        assert_eq!(single_line_cell("plain one-liner"), "plain one-liner");
    }

    #[test]
    fn newlines_carriage_returns_and_tabs_become_spaces() {
        assert_eq!(single_line_cell("a\nb\r\nc\td"), "a b  c d");
    }

    #[test]
    fn the_substitution_preserves_length() {
        // Callers measure with chars().count() and pad to match. If flattening
        // changed the count, the padding would be computed against a different
        // string from the one printed.
        let raw = "# Samtools\n\n> Tools for dealing with sam\tfiles";
        assert_eq!(single_line_cell(raw).chars().count(), raw.chars().count());
    }

    #[test]
    fn a_rendered_table_stays_on_one_line_per_row() {
        // The reported case: Quay returns Markdown descriptions, and the table
        // came out with rows split across three lines.
        let table = Table::new(
            vec!["name".to_string(), "note".to_string()],
            vec![
                vec![
                    Value::Str("samtools".into()),
                    Value::Str("# Samtools\n\n> Tools for dealing with sam".into()),
                ],
                vec![
                    Value::Str("bcftools".into()),
                    Value::Str("plain one-liner".into()),
                ],
            ],
        );
        let rendered = format!("{}", Value::Table(table.into()));
        let body: Vec<&str> = rendered
            .lines()
            .filter(|line| line.starts_with(" samtools") || line.starts_with(" bcftools"))
            .collect();
        assert_eq!(body.len(), 2, "expected one line per row in:\n{rendered}");

        // Both rows must be the same width, or the columns do not line up.
        assert_eq!(
            body[0].chars().count(),
            body[1].chars().count(),
            "rows are ragged:\n{rendered}"
        );
        assert!(
            !rendered.contains("\n\n>"),
            "a raw newline survived into the table:\n{rendered}"
        );
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    /// Every table cell, list item and variable is a `Value`, so its size is
    /// paid millions of times over. It was 208 bytes while Gene, Variant,
    /// Genome, the function variants and AlignedRead were stored inline.
    #[test]
    fn a_value_stays_small() {
        assert!(
            std::mem::size_of::<Value>() <= 56,
            "Value is {} bytes",
            std::mem::size_of::<Value>()
        );
    }

    #[test]
    fn copying_a_function_value_shares_its_body() {
        let function = Value::Function(Arc::new(FunctionValue {
            name: Some("f".into()),
            params: Vec::new(),
            body: Vec::new(),
            closure_env: None,
            doc: None,
            is_generator: false,
            file: None,
            decorated: None,
        }));
        let copy = function.clone();
        let (Value::Function(a), Value::Function(b)) = (&function, &copy) else {
            unreachable!()
        };
        assert!(Arc::ptr_eq(a, b));
    }

    fn big_table() -> Table {
        let rows = (0..1000)
            .map(|i| vec![Value::Int(i), Value::Str(format!("row{i}"))])
            .collect();
        Table::new(vec!["n".into(), "name".into()], rows)
    }

    #[test]
    fn copying_a_table_shares_its_rows() {
        let original = Value::Table(big_table());
        let copy = original.clone();
        let (Value::Table(a), Value::Table(b)) = (&original, &copy) else {
            unreachable!()
        };
        assert!(Arc::ptr_eq(&a.rows, &b.rows), "the rows were copied");
    }

    #[test]
    fn changing_a_copy_leaves_the_original_alone() {
        let original = big_table();
        let mut copy = original.clone();
        copy.rows_mut()[0][0] = Value::Int(-1);
        copy.rows_mut().truncate(10);
        assert_eq!(original.rows.len(), 1000);
        assert!(matches!(original.rows[0][0], Value::Int(0)));
        assert!(matches!(copy.rows[0][0], Value::Int(-1)));
    }

    #[test]
    fn rows_are_taken_without_copying_when_nothing_else_holds_them() {
        let table = big_table();
        let first_row = table.rows[0].as_ptr();
        let rows = table.into_rows();
        assert_eq!(rows[0].as_ptr(), first_row);

        let shared = big_table();
        let keep = shared.clone();
        assert_eq!(shared.into_rows().len(), 1000);
        assert_eq!(keep.rows.len(), 1000);
    }
}

#[cfg(test)]
mod table_meta_value_tests {
    use super::*;

    #[test]
    fn a_dictionary_goes_to_values_and_back_unchanged() {
        let mut meta = TableMeta {
            dataset_label: Some("Survey 2026".into()),
            columns: indexmap::IndexMap::new(),
        };
        let mut sex = ColumnMeta {
            label: Some("Sex".into()),
            measure: Some(MeasureLevel::Nominal),
            ..ColumnMeta::default()
        };
        sex.value_labels.insert("1".into(), "Male".into());
        sex.value_labels.insert("2".into(), "Female".into());
        sex.missing_values.push(MissingSpec::Value(Value::Int(9)));
        meta.columns.insert("sex".into(), sex);
        let score = ColumnMeta {
            missing_values: vec![
                MissingSpec::Value(Value::Float(-1.5)),
                MissingSpec::Value(Value::Str("NA".into())),
                MissingSpec::Range {
                    low: 900.0,
                    high: 999.0,
                },
            ],
            measure: Some(MeasureLevel::Scale),
            ..ColumnMeta::default()
        };
        meta.columns.insert("score".into(), score);
        meta.columns.insert("plain".into(), ColumnMeta::default());

        let back = TableMeta::from_value(&meta.to_value()).unwrap();
        assert_eq!(back, meta);
        assert_eq!(
            TableMeta::from_value(&TableMeta::default().to_value()).unwrap(),
            TableMeta::default()
        );
        assert_eq!(
            TableMeta::from_value(&Value::Record(RecordMap::new().into())).unwrap(),
            TableMeta::default()
        );
    }

    /// R sends `{}` as an empty list and `[99]` as 99.
    #[test]
    fn the_forms_r_sends_are_read_as_meant() {
        let entry = RecordMap::from([
            ("label".to_string(), Value::Nil),
            ("value_labels".to_string(), Value::List(Vec::new().into())),
            ("missing".to_string(), Value::Int(99)),
        ]);
        let top = RecordMap::from([(
            "columns".to_string(),
            Value::Record(
                RecordMap::from([("code".to_string(), Value::Record(entry.into()))]).into(),
            ),
        )]);
        let meta = TableMeta::from_value(&Value::Record(top.into())).unwrap();
        assert_eq!(
            meta.columns["code"].missing_values,
            vec![MissingSpec::Value(Value::Int(99))]
        );
        assert!(meta.columns["code"].value_labels.is_empty());
        let no_columns = RecordMap::from([("columns".to_string(), Value::List(Vec::new().into()))]);
        assert_eq!(
            TableMeta::from_value(&Value::Record(no_columns.into())).unwrap(),
            TableMeta::default()
        );
    }

    #[test]
    fn a_wrong_dictionary_says_what_is_wrong() {
        let bad = |text: &str| {
            let columns = RecordMap::from([(
                "a".to_string(),
                Value::Record(
                    RecordMap::from([("measure".to_string(), Value::Str(text.into()))]).into(),
                ),
            )]);
            let top = RecordMap::from([("columns".to_string(), Value::Record(columns.into()))]);
            TableMeta::from_value(&Value::Record(top.into())).unwrap_err()
        };
        assert!(
            bad("loud").contains("nominal, ordinal or scale"),
            "{}",
            bad("loud")
        );
        assert!(TableMeta::from_value(&Value::Int(1))
            .unwrap_err()
            .contains("must be a record"));
    }
}
