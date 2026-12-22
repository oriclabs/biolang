//! The Rust half of the `biolang` R package: R values to BioLang values and
//! back, and sessions. The R half (`R/biolang.R`) turns results into values,
//! errors and warnings.
//!
//! R is single-threaded, so the engine thread (see `bl_embed`) never touches
//! R. What a script prints is collected there and written to the R console
//! from R's own thread while it waits, every 50 ms, so it appears as it
//! happens. Warnings go back to R to be raised as R warnings. While waiting,
//! R's own thread checks for Ctrl-C through `R_ToplevelExec`, which returns
//! instead of jumping out through Rust frames, and interrupts the call.
//!
//! Every function returns `list(ok = TRUE, value = ..., warnings = ...)` or
//! `list(ok = FALSE, kind = ..., message = ..., warnings = ...)`; the R
//! side signals the error, so no R error ever unwinds through Rust.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bl_core::matrix::Matrix;
use bl_core::value::{RecordMap, Table, Value};
use bl_embed::{Engine, Failure, Pending};
use extendr_api::prelude::*;

const MAX_DEPTH: usize = 200;
const POLL: Duration = Duration::from_millis(50);

extern "C" {
    fn R_ToplevelExec(fun: Option<unsafe extern "C" fn(*mut c_void)>, data: *mut c_void) -> i32;
    fn R_CheckUserInterrupt();
}

unsafe extern "C" fn check_interrupt(_: *mut c_void) {
    R_CheckUserInterrupt();
}

/// Whether the user pressed Ctrl-C (or Esc in RGui). `R_ToplevelExec`
/// catches the jump an interrupt makes and reports it as FALSE.
fn user_interrupted() -> bool {
    unsafe { R_ToplevelExec(Some(check_interrupt), std::ptr::null_mut()) == 0 }
}

struct Session {
    engine: Option<Engine>,
    printed: Arc<Mutex<String>>,
    warned: Arc<Mutex<Vec<String>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn print_collected(printed: &Mutex<String>) {
    let text = std::mem::take(&mut *lock(printed));
    if !text.is_empty() {
        // A C string ends at a NUL, so drop any.
        print_r_output(text.replace('\0', ""));
    }
}

// ── Results ────────────────────────────────────────────────────────────────

fn result(outcome: std::result::Result<Robj, Failure>, warnings: Vec<String>) -> Robj {
    let warnings = Robj::from(warnings);
    let list = match outcome {
        Ok(value) => List::from_names_and_values(
            ["ok", "value", "warnings"],
            [Robj::from(true), value, warnings],
        ),
        Err(failure) => List::from_names_and_values(
            ["ok", "kind", "message", "warnings"],
            [
                Robj::from(false),
                Robj::from(failure.kind),
                Robj::from(failure.message),
                warnings,
            ],
        ),
    };
    list.map(Robj::from).unwrap_or_else(|_| Robj::from(()))
}

fn failed(kind: &str, message: impl Into<String>) -> Robj {
    result(Err(Failure::new(kind, message)), Vec::new())
}

fn argument_error(message: impl Into<String>) -> Failure {
    Failure::new("ArgumentError", message)
}

// ── Pointers ───────────────────────────────────────────────────────────────

/// The `Session` behind an R object, when it is one this package made.
/// extendr checks the Rust type of pointers it made; the tag check first
/// keeps a pointer some other package made from being read as one of ours.
fn ours<T: 'static>(object: &Robj) -> Option<ExternalPtr<T>> {
    if !object.is_external_pointer() {
        return None;
    }
    let tag = unsafe { object.external_ptr_tag() };
    if tag.as_str() != Some(std::any::type_name::<T>()) {
        return None;
    }
    ExternalPtr::<T>::try_from(object.clone()).ok()
}

/// Runs a job on the session's engine thread, printing what it prints as
/// it goes, and interrupting it on Ctrl-C.
fn run(
    session: &Robj,
    job: impl FnOnce(&mut bl_embed::Interpreter) -> std::result::Result<Value, Failure> + Send + 'static,
) -> Robj {
    let Some(pointer) = ours::<Session>(session) else {
        return failed("SessionError", "not a BioLang session");
    };
    let Some(engine) = pointer.engine.as_ref() else {
        return failed("SessionError", "the session is closed");
    };
    let pending: Pending<std::result::Result<Value, Failure>> = engine.submit(job);
    let outcome = loop {
        if let Some(done) = pending.wait_timeout(POLL) {
            break done;
        }
        print_collected(&pointer.printed);
        if user_interrupted() {
            engine.interrupt();
            break pending.wait();
        }
    };
    print_collected(&pointer.printed);
    let warnings = std::mem::take(&mut *lock(&pointer.warned));
    let outcome = match outcome {
        Ok(Ok(value)) => bl_embed::ensure_copy(&value).and_then(|()| {
            to_r(&value).map_err(|e| Failure::new("ConversionError", e.to_string()))
        }),
        Ok(Err(failure)) | Err(failure) => Err(failure),
    };
    result(outcome, warnings)
}

// ── R to BioLang ───────────────────────────────────────────────────────────

fn from_r(object: &Robj, depth: usize) -> std::result::Result<Value, Failure> {
    if depth > MAX_DEPTH {
        return Err(argument_error(format!(
            "the value nests more than {MAX_DEPTH} deep"
        )));
    }
    if object.is_null() {
        return Ok(Value::Nil);
    }
    if object.inherits("bl_value") {
        return ours::<Value>(object)
            .map(|held| (*held).clone())
            .ok_or_else(|| {
                argument_error("this bl_value no longer holds a value (was it saved and reloaded?)")
            });
    }
    for (class, kind) in [
        ("bl_dna", "dna"),
        ("bl_rna", "rna"),
        ("bl_protein", "protein"),
    ] {
        if object.inherits(class) {
            let letters = object
                .as_str()
                .ok_or_else(|| argument_error(format!("a {class} holds one string")))?;
            return bl_embed::sequence(kind, letters);
        }
    }
    refuse_dates(object)?;
    if object.inherits("data.frame") {
        return data_frame(object, depth);
    }
    if object.inherits("bl_set") {
        return Ok(Value::Set(elements(object, depth)?));
    }
    if object.inherits("bl_tuple") {
        return Ok(Value::Tuple(elements(object, depth)?));
    }
    match object.rtype() {
        Rtype::Logicals | Rtype::Integers | Rtype::Doubles | Rtype::Strings => {
            if let Some(dim) = object.dim() {
                if dim.len() == 2 && object.rtype() != Rtype::Strings {
                    return matrix(object, &dim);
                }
            }
            let mut items = elements(object, depth)?;
            // R has no scalars: a vector of one is the value, unless I()
            // says it is a list of one.
            if items.len() == 1 && !object.inherits("AsIs") {
                Ok(items.remove(0))
            } else {
                Ok(Value::List(items.into()))
            }
        }
        Rtype::List => {
            let list = List::try_from(object.clone()).map_err(|e| argument_error(e.to_string()))?;
            // `named list()` has names, none of them, and is an empty record;
            // `list()` has no names and is an empty list.
            let named = object
                .names()
                .is_some_and(|mut n| list.is_empty() || n.any(|name| !name.is_empty()));
            if named {
                let mut fields = RecordMap::new();
                for (name, field) in list.iter() {
                    if name.is_empty() {
                        return Err(argument_error("a record's fields all have names; one is unnamed"));
                    }
                    fields.insert(name.to_string(), from_r(&field, depth + 1)?);
                }
                Ok(Value::Record(fields.into()))
            } else {
                Ok(Value::List(elements(object, depth)?.into()))
            }
        }
        Rtype::Function | Rtype::Builtin | Rtype::Special => Err(argument_error(
            "an R function cannot be passed to BioLang yet; define the function with bl_eval(\"fn ...\") and pass its name",
        )),
        other => Err(argument_error(format!("BioLang has no value for an R {other:?}"))),
    }
}

/// BioLang has no date or time type, and R keeps dates as numbers (days or
/// seconds since 1970) with a class: sent as they are, they became Floats
/// without a word. They are refused instead, as the Python SDK refuses
/// `datetime`; `format(x)` sends the ISO text, which BioLang's date
/// builtins read.
fn refuse_dates(object: &Robj) -> std::result::Result<(), Failure> {
    for class in ["Date", "POSIXct", "POSIXlt", "difftime"] {
        if object.inherits(class) {
            return Err(argument_error(format!(
                "BioLang has no date or time type, so an R {class} cannot be sent; send it as text with format(x), which BioLang's date builtins read"
            )));
        }
    }
    Ok(())
}

/// The elements of a vector or list, with NA as nil and a factor as its labels.
fn elements(object: &Robj, depth: usize) -> std::result::Result<Vec<Value>, Failure> {
    refuse_dates(object)?;
    bl_embed::ensure_values(object.len())?;
    if object.inherits("factor") {
        let levels: Vec<String> = object
            .get_attrib("levels")
            .and_then(|l| {
                l.as_str_vector()
                    .map(|v| v.iter().map(|s| s.to_string()).collect())
            })
            .unwrap_or_default();
        let codes = object.as_integer_slice().unwrap_or_default();
        return Ok(codes
            .iter()
            .map(|&code| match levels.get((code as usize).wrapping_sub(1)) {
                Some(label) if code != i32::MIN => Value::Str(label.clone()),
                _ => Value::Nil,
            })
            .collect());
    }
    Ok(match object.rtype() {
        Rtype::Logicals => object
            .as_logical_slice()
            .unwrap_or_default()
            .iter()
            .map(|b| {
                if b.is_na() {
                    Value::Nil
                } else {
                    Value::Bool(b.is_true())
                }
            })
            .collect(),
        Rtype::Integers => object
            .as_integer_slice()
            .unwrap_or_default()
            .iter()
            .map(|&n| {
                if n == i32::MIN {
                    Value::Nil
                } else {
                    Value::Int(n as i64)
                }
            })
            .collect(),
        Rtype::Doubles => object
            .as_real_slice()
            .unwrap_or_default()
            .iter()
            .map(|&x| {
                if x.is_na() {
                    Value::Nil
                } else {
                    Value::Float(x)
                }
            })
            .collect(),
        Rtype::Strings => Strings::try_from(object.clone())
            .map_err(|e| argument_error(e.to_string()))?
            .iter()
            .map(|s| {
                if s.is_na() {
                    Value::Nil
                } else {
                    Value::Str(s.as_str().to_string())
                }
            })
            .collect(),
        Rtype::List => List::try_from(object.clone())
            .map_err(|e| argument_error(e.to_string()))?
            .values()
            .map(|item| from_r(&item, depth + 1))
            .collect::<std::result::Result<_, _>>()?,
        Rtype::Null => Vec::new(),
        other => {
            return Err(argument_error(format!(
                "BioLang has no value for an R {other:?}"
            )))
        }
    })
}

fn data_frame(object: &Robj, depth: usize) -> std::result::Result<Value, Failure> {
    let list = List::try_from(object.clone()).map_err(|e| argument_error(e.to_string()))?;
    let mut columns = Vec::new();
    let mut cells: Vec<Vec<Value>> = Vec::new();
    for (name, column) in list.iter() {
        columns.push(name.to_string());
        cells.push(elements(&column, depth + 1)?);
    }
    let rows = cells.first().map_or(0, Vec::len);
    if cells.iter().any(|c| c.len() != rows) {
        return Err(argument_error(
            "the data frame's columns have different lengths",
        ));
    }
    let mut columns_iter: Vec<std::vec::IntoIter<Value>> =
        cells.into_iter().map(Vec::into_iter).collect();
    let table_rows = (0..rows)
        .map(|_| {
            columns_iter
                .iter_mut()
                .map(|c| c.next().unwrap_or(Value::Nil))
                .collect()
        })
        .collect();
    let mut table = Table::new(columns, table_rows);
    // The variable dictionary BioLang gave the data frame, handed back.
    let meta = object.get_attrib("biolang_meta").filter(|meta| !meta.is_null());
    if let Some(meta) = meta {
        let meta = from_r(&meta, depth + 1)?;
        table.meta = bl_core::value::TableMeta::from_value(&meta)
            .map_err(|e| argument_error(format!("the data frame's biolang_meta: {e}")))?
            .subset(&table.columns);
    }
    Ok(Value::Table(table))
}

fn matrix(object: &Robj, dim: &Integers) -> std::result::Result<Value, Failure> {
    // R keeps a matrix's dim valid, but C code can set any attribute;
    // check it before indexing by it. (NA is i32::MIN, so negative too.)
    let (rows, cols) = (dim.elt(0).inner(), dim.elt(1).inner());
    if rows < 0 || cols < 0 {
        return Err(argument_error("a matrix's dimensions are counts"));
    }
    let (nrow, ncol) = (rows as usize, cols as usize);
    let column_major: Vec<f64> = match object.rtype() {
        Rtype::Doubles => object.as_real_slice().unwrap_or_default().to_vec(),
        Rtype::Integers => object
            .as_integer_slice()
            .unwrap_or_default()
            .iter()
            .map(|&n| if n == i32::MIN { f64::NAN } else { n as f64 })
            .collect(),
        _ => return Err(argument_error("a matrix for BioLang holds numbers")),
    };
    if column_major.len() != nrow * ncol {
        return Err(argument_error(
            "a matrix's dimensions do not match its number of values",
        ));
    }
    bl_embed::ensure_values(nrow.saturating_mul(ncol) / 7)?;
    // R stores a matrix column by column; BioLang row by row.
    let mut data = Vec::with_capacity(nrow * ncol);
    for i in 0..nrow {
        for j in 0..ncol {
            data.push(column_major[j * nrow + i]);
        }
    }
    let mut built = Matrix::new(data, nrow, ncol).map_err(argument_error)?;
    if let Some(mut names) = object.dimnames() {
        let mut take = || {
            names.next().and_then(|n| {
                n.as_str_vector()
                    .map(|v| v.iter().map(|s| s.to_string()).collect())
            })
        };
        built.row_names = take();
        built.col_names = take();
    }
    // A design's categories, as model_matrix() gave them.
    if let Some(levels) = object.get_attrib("levels").and_then(|l| l.as_list()) {
        built.levels = Some(
            levels
                .iter()
                .filter_map(|(factor, categories)| {
                    Some((factor.to_string(), categories.as_string_vector()?))
                })
                .collect(),
        );
    }
    Ok(Value::Matrix(built.into()))
}

// ── BioLang to R ───────────────────────────────────────────────────────────

/// An Int R can hold as an integer; outside that range (or NA's own bit
/// pattern) it becomes a double.
fn r_int(n: i64) -> Option<i32> {
    i32::try_from(n).ok().filter(|&n| n != i32::MIN)
}

fn classed(mut object: Robj, class: &str) -> Result<Robj> {
    let mut classes: Vec<String> = object
        .class()
        .map(|c| c.map(String::from).collect())
        .unwrap_or_default();
    classes.insert(0, class.to_string());
    object.set_class(classes)?;
    Ok(object)
}

/// A text R can hold: up to 2,147,483,647 bytes.
fn r_text(text: &str) -> Result<&str> {
    if i32::try_from(text.len()).is_ok() {
        return Ok(text);
    }
    Err(Error::Other(format!(
        "a text of {} characters is longer than R's longest, {}; \
         work on it in bl_eval() and return what you need of it",
        text.len(),
        i32::MAX
    )))
}

fn to_r(value: &Value) -> Result<Robj> {
    Ok(match value {
        Value::Nil => Robj::from(()),
        Value::Bool(b) => Robj::from(*b),
        Value::Int(n) => match r_int(*n) {
            Some(n) => Robj::from(n),
            None => Robj::from(*n as f64),
        },
        Value::Float(x) => Robj::from(*x),
        Value::Str(s) => Robj::from(r_text(s)?),
        // A list of one scalar would come back as R's vector of one, which
        // is a single value to BioLang: sent back, it was no longer a list
        // (a record holding a list of one interval lost it). Marked I(), as
        // a list of one is sent, it stays a list both ways.
        Value::List(items) if items.len() == 1 => {
            let object = vector(items)?;
            if object.rtype() == Rtype::List {
                object
            } else {
                classed(object, "AsIs")?
            }
        }
        Value::List(items) => vector(items)?,
        Value::Set(items) => classed(vector(items)?, "bl_set")?,
        Value::Tuple(items) => classed(vector(items)?, "bl_tuple")?,
        Value::Record(fields) | Value::Map(fields) => {
            let names: Vec<&str> = fields.keys().map(String::as_str).collect();
            let values = fields.values().map(to_r).collect::<Result<Vec<_>>>()?;
            let mut record: Robj = List::from_names_and_values(names, values)?.into();
            if fields.is_empty() {
                // So that it goes back as a record and not as a list.
                record.set_attrib("names", Vec::<String>::new())?;
            }
            record
        }
        Value::DNA(seq) => classed(Robj::from(r_text(&seq.data)?), "bl_dna")?,
        Value::RNA(seq) => classed(Robj::from(r_text(&seq.data)?), "bl_rna")?,
        Value::Protein(seq) => classed(Robj::from(r_text(&seq.data)?), "bl_protein")?,
        Value::Table(table) => {
            let columns = (0..table.columns.len())
                .map(|j| {
                    let column: Vec<Value> = table.rows.iter().map(|row| row[j].clone()).collect();
                    vector(&column)
                })
                .collect::<Result<Vec<_>>>()?;
            let mut frame: Robj = List::from_names_and_values(&table.columns, columns)?.into();
            let row_names: Vec<i32> = (1..=table.rows.len() as i32).collect();
            frame.set_attrib("row.names", row_names)?;
            frame.set_class(["data.frame"])?;
            // The variable dictionary (missing codes, labels, measures) as an
            // attribute, so the data frame handed back keeps it.
            if let Some(meta) = table.meta.as_ref().filter(|meta| !meta.is_empty()) {
                frame.set_attrib("biolang_meta", to_r(&meta.to_value())?)?;
            }
            frame
        }
        Value::Matrix(matrix) => {
            let mut column_major = Vec::with_capacity(matrix.data.len());
            for j in 0..matrix.ncol {
                for i in 0..matrix.nrow {
                    column_major.push(matrix.data[i * matrix.ncol + j]);
                }
            }
            let mut object = Robj::from(column_major);
            object.set_attrib("dim", [matrix.nrow as i32, matrix.ncol as i32])?;
            if matrix.row_names.is_some() || matrix.col_names.is_some() {
                let names = |n: &Option<Vec<String>>| {
                    n.as_ref().map_or(Robj::from(()), |n| Robj::from(n.clone()))
                };
                object.set_attrib(
                    "dimnames",
                    List::from_values([names(&matrix.row_names), names(&matrix.col_names)]),
                )?;
            }
            if let Some(levels) = matrix.levels.as_ref().filter(|levels| !levels.is_empty()) {
                object.set_attrib(
                    "levels",
                    List::from_pairs(
                        levels
                            .iter()
                            .map(|(factor, categories)| (factor, Robj::from(categories.clone()))),
                    ),
                )?;
            }
            object
        }
        other => classed(ExternalPtr::new(other.clone()).into(), "bl_value")?,
    })
}

/// A BioLang list as an R vector when its values are all one kind of
/// scalar (nil as NA), and as an R list otherwise.
fn vector(items: &[Value]) -> Result<Robj> {
    #[derive(PartialEq, Clone, Copy)]
    enum Kind {
        Bool,
        Int,
        Double,
        Str,
    }
    let mut kind: Option<Kind> = None;
    let mut simple = !items.is_empty();
    for item in items {
        let this = match item {
            Value::Nil => continue,
            Value::Bool(_) => Kind::Bool,
            Value::Int(n) if r_int(*n).is_some() => Kind::Int,
            Value::Int(_) | Value::Float(_) => Kind::Double,
            Value::Str(s) => {
                r_text(s)?;
                Kind::Str
            }
            _ => {
                simple = false;
                break;
            }
        };
        kind = Some(match (kind, this) {
            (None, k) => k,
            (Some(a), b) if a == b => a,
            (Some(Kind::Int), Kind::Double) | (Some(Kind::Double), Kind::Int) => Kind::Double,
            _ => {
                simple = false;
                break;
            }
        });
    }
    let Some(kind) = kind.filter(|_| simple) else {
        let values = items.iter().map(to_r).collect::<Result<Vec<_>>>()?;
        return Ok(List::from_values(values).into());
    };
    Ok(match kind {
        Kind::Bool => Logicals::from_values(items.iter().map(|v| match v {
            Value::Bool(b) => Rbool::from(*b),
            _ => Rbool::na(),
        }))
        .into(),
        Kind::Int => Integers::from_values(items.iter().map(|v| match v {
            Value::Int(n) => Rint::from(*n as i32),
            _ => Rint::na(),
        }))
        .into(),
        Kind::Double => Doubles::from_values(items.iter().map(|v| match v {
            Value::Int(n) => Rfloat::from(*n as f64),
            Value::Float(x) => Rfloat::from(*x),
            _ => Rfloat::na(),
        }))
        .into(),
        Kind::Str => Strings::from_values(items.iter().map(|v| match v {
            Value::Str(s) => Rstr::from(s.as_str()),
            _ => Rstr::na(),
        }))
        .into(),
    })
}

// ── Functions R calls ──────────────────────────────────────────────────────

/// Opens a session: an external pointer that ends the engine thread when R
/// frees it.
/// @noRd
#[extendr]
fn session_open() -> Robj {
    let engine = match Engine::start() {
        Ok(engine) => engine,
        Err(e) => {
            return failed(
                "EngineError",
                format!("the BioLang engine could not start: {e}"),
            )
        }
    };
    let printed = Arc::new(Mutex::new(String::new()));
    let warned = Arc::new(Mutex::new(Vec::new()));
    let (p, w) = (printed.clone(), warned.clone());
    let sinks = engine.set_output(
        Some(Arc::new(move |text: &str| lock(&p).push_str(text))),
        Some(Arc::new(move |message: &str| {
            lock(&w).push(message.to_string())
        })),
    );
    if let Err(failure) = sinks {
        return result(Err(failure), Vec::new());
    }
    let session = Session {
        engine: Some(engine),
        printed,
        warned,
    };
    result(Ok(ExternalPtr::new(session).into()), Vec::new())
}

/// @noRd
#[extendr]
fn session_close(session: Robj) -> bool {
    match ours::<Session>(&session) {
        Some(mut pointer) => pointer.engine.take().is_some(),
        None => false,
    }
}

/// @noRd
#[extendr]
fn session_is_open(session: Robj) -> bool {
    ours::<Session>(&session).is_some_and(|p| p.engine.is_some())
}

/// @noRd
#[extendr]
fn session_eval(session: Robj, source: &str) -> Robj {
    let source = source.to_string();
    run(&session, move |interpreter| {
        bl_embed::eval_source(interpreter, &source)
    })
}

/// One argument of a builtin. `2` is a double in R, and most builtins that
/// count take only an Int, so a single whole number is sent as one, alone or
/// as an option in a named list. Vectors, matrices and data frames are data
/// and stay as they are.
fn call_argument(object: &Robj) -> std::result::Result<Value, Failure> {
    let whole = |value: Value| match value {
        Value::Float(x) if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 => {
            Value::Int(x as i64)
        }
        other => other,
    };
    let value = from_r(object, 0)?;
    Ok(match (object.rtype(), value) {
        (Rtype::Doubles, value) => whole(value),
        (Rtype::List, Value::Record(fields)) => Value::Record(
            fields
                .iter()
                .map(|(name, field)| (name.clone(), whole(field.clone())))
                .collect::<RecordMap>()
                .into(),
        ),
        (_, value) => value,
    })
}

/// @noRd
#[extendr]
fn session_call(session: Robj, function: &str, arguments: List) -> Robj {
    let arguments = match arguments
        .values()
        .map(|argument| call_argument(&argument))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(arguments) => arguments,
        Err(failure) => return result(Err(failure), Vec::new()),
    };
    let function = function.to_string();
    run(&session, move |interpreter| {
        bl_embed::call_function(interpreter, &function, arguments)
    })
}

/// @noRd
#[extendr]
fn session_get(session: Robj, name: &str) -> Robj {
    let name = name.to_string();
    run(&session, move |interpreter| {
        bl_embed::get_variable(interpreter, &name)
    })
}

/// @noRd
#[extendr]
fn session_assign(session: Robj, name: &str, value: Robj) -> Robj {
    let value = match from_r(&value, 0) {
        Ok(value) => value,
        Err(failure) => return result(Err(failure), Vec::new()),
    };
    let name = name.to_string();
    run(&session, move |interpreter| {
        bl_embed::set_variable(interpreter, &name, value).map(|()| Value::Nil)
    })
}

/// The type and display text of a held value.
/// @noRd
#[extendr]
fn value_describe(value: Robj) -> Vec<String> {
    match ours::<Value>(&value) {
        Some(held) => vec![held.type_of().to_string(), format!("{}", *held)],
        None => vec![
            "?".into(),
            "(no longer held; was it saved and reloaded?)".into(),
        ],
    }
}

/// Called once, when the package loads (`.onLoad`), and does nothing.
///
/// extendr keeps the R values Rust holds alive in a list it allocates the
/// first time any native call hands it one. That allocation can run R's
/// garbage collector while the value that triggered it is still unprotected:
/// a vector freed while it was being filled, seen as `bl$gc_content(...)`
/// failing with "SET_STRING_ELT() can only be applied to a 'character
/// vector'" or as a crash (tests/gc.R). Returning nothing hands extendr only
/// R's NULL, which is never collected, so its setup happens here, safely.
/// @noRd
#[extendr]
fn prepare() {}

/// @noRd
#[extendr]
fn engine_version() -> &'static str {
    bl_embed::VERSION
}

/// @noRd
#[extendr]
fn builtin_names() -> Vec<String> {
    bl_embed::builtin_names()
}

extendr_module! {
    mod biolang;
    fn session_open;
    fn session_close;
    fn session_is_open;
    fn session_eval;
    fn session_call;
    fn session_get;
    fn session_assign;
    fn value_describe;
    fn engine_version;
    fn builtin_names;
    fn prepare;
}
