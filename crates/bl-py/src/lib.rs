//! `biolang._native`: the BioLang engine for Python. The package around it
//! is `python/biolang`; this module converts values and runs calls.
//!
//! Each `Session` is an engine thread (see `bl_embed`). A call releases the
//! GIL and waits for that thread, checking for Ctrl-C as it waits, so a long
//! run neither freezes other Python threads nor ignores an interrupt.
//! Printing goes to `sys.stdout` as it happens, which is where Jupyter looks.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use bl_core::matrix::Matrix;
use bl_core::value::{RecordMap, Table, Value};
use bl_embed::{Engine, Failure, Pending};
use pyo3::exceptions::{PyAttributeError, PyRuntimeError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyFrozenSet, PyInt, PyList, PySet, PyString, PyTuple};
use pyo3::IntoPyObjectExt;

/// How deep a Python value may nest: deeper is almost always a list or dict
/// that contains itself, which would otherwise recurse until the stack ends.
const MAX_DEPTH: usize = 200;

/// How often a waiting call looks for Ctrl-C.
const POLL: Duration = Duration::from_millis(50);

fn values(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("biolang._values")
}

/// A `biolang.BioLangError` carrying the failure's kind and message.
fn error(py: Python<'_>, failure: Failure) -> PyErr {
    let made = values(py).and_then(|m| {
        m.getattr("BioLangError")?
            .call1((failure.kind.clone(), failure.message.clone()))
    });
    match made {
        Ok(exception) => PyErr::from_value(exception),
        Err(err) => err,
    }
}

fn argument_error(py: Python<'_>, message: impl Into<String>) -> PyErr {
    error(py, Failure::new("ArgumentError", message))
}

// ── Values out ─────────────────────────────────────────────────────────────

/// A BioLang value as a Python one. `engine` is the session the value came
/// from: a stream pulls its items there.
fn to_python(py: Python<'_>, value: &Value, engine: &Weak<Engine>) -> PyResult<PyObject> {
    let all = |items: &[Value]| -> PyResult<Vec<PyObject>> {
        items.iter().map(|v| to_python(py, v, engine)).collect()
    };
    Ok(match value {
        Value::Nil => py.None(),
        Value::Bool(b) => b.into_py_any(py)?,
        Value::Int(n) => n.into_py_any(py)?,
        Value::Float(f) => f.into_py_any(py)?,
        Value::Str(s) => s.into_py_any(py)?,
        Value::List(items) => PyList::new(py, all(items)?)?.into_any().unbind(),
        Value::Tuple(items) => PyTuple::new(py, all(items)?)?.into_any().unbind(),
        Value::Set(items) => {
            let items = all(items)?;
            // A Python set needs hashable members; a BioLang set may hold lists.
            match PySet::new(py, &items) {
                Ok(set) => set.into_any().unbind(),
                Err(_) => PyList::new(py, items)?.into_any().unbind(),
            }
        }
        Value::Record(fields) | Value::Map(fields) => {
            let dict = PyDict::new(py);
            for (key, field) in fields.iter() {
                dict.set_item(key, to_python(py, field, engine)?)?;
            }
            dict.into_any().unbind()
        }
        Value::DNA(seq) => make(py, "DNA", (seq.data.clone(),))?,
        Value::RNA(seq) => make(py, "RNA", (seq.data.clone(),))?,
        Value::Protein(seq) => make(py, "Protein", (seq.data.clone(),))?,
        Value::Table(table) => {
            let rows = table
                .rows
                .iter()
                .map(|row| Ok(PyList::new(py, all(row)?)?.into_any().unbind()))
                .collect::<PyResult<Vec<_>>>()?;
            // The variable dictionary goes along as a plain dict, so a table
            // handed back keeps its missing codes and labels.
            let meta = match table.meta.as_ref().filter(|meta| !meta.is_empty()) {
                Some(meta) => to_python(py, &meta.to_value(), engine)?,
                None => py.None(),
            };
            make(py, "Table", (table.columns.clone(), rows, meta))?
        }
        Value::Matrix(matrix) => make(
            py,
            "Matrix",
            (
                matrix.nrow,
                matrix.ncol,
                matrix.data.clone(),
                matrix.row_names.clone(),
                matrix.col_names.clone(),
                match matrix.levels.as_ref().filter(|levels| !levels.is_empty()) {
                    Some(levels) => {
                        let dict = PyDict::new(py);
                        for (factor, categories) in levels {
                            dict.set_item(factor, categories.clone())?;
                        }
                        Some(dict)
                    }
                    None => None,
                },
            ),
        )?,
        other => Py::new(
            py,
            BioValue {
                value: other.clone(),
                engine: engine.clone(),
            },
        )?
        .into_any(),
    })
}

fn make<'py>(
    py: Python<'py>,
    class: &str,
    args: impl pyo3::call::PyCallArgs<'py>,
) -> PyResult<PyObject> {
    Ok(values(py)?.getattr(class)?.call1(args)?.unbind())
}

// ── Values in ──────────────────────────────────────────────────────────────

fn from_python(object: &Bound<'_, PyAny>, depth: usize) -> PyResult<Value> {
    let py = object.py();
    if depth > MAX_DEPTH {
        return Err(argument_error(
            py,
            format!(
                "the value nests more than {MAX_DEPTH} deep; does a list or dict contain itself?"
            ),
        ));
    }
    if object.is_none() {
        return Ok(Value::Nil);
    }
    if let Ok(b) = object.downcast::<PyBool>() {
        return Ok(Value::Bool(b.is_true()));
    }
    if object.is_instance_of::<PyInt>() {
        return object.extract::<i64>().map(Value::Int).map_err(|_| {
            argument_error(
                py,
                format!("{object} is too large for a BioLang Int (64 bits)"),
            )
        });
    }
    if let Ok(f) = object.downcast::<PyFloat>() {
        return Ok(Value::Float(f.value()));
    }
    if object.is_instance_of::<PyString>() {
        return Ok(Value::Str(object.extract::<String>()?));
    }
    if let Ok(held) = object.downcast::<BioValue>() {
        return Ok(held.get().value.clone());
    }
    let m = values(py)?;
    for (class, kind) in [("DNA", "dna"), ("RNA", "rna"), ("Protein", "protein")] {
        if object.is_instance(&m.getattr(class)?)? {
            let letters: String = object.getattr("seq")?.extract()?;
            return bl_embed::sequence(kind, &letters).map_err(|f| error(py, f));
        }
    }
    if object.is_instance(&m.getattr("Table")?)? {
        let columns: Vec<String> = object.getattr("columns")?.extract()?;
        let mut rows = Vec::new();
        let given = object.getattr("rows")?;
        let cells = given.len().unwrap_or(0).saturating_mul(columns.len());
        bl_embed::ensure_values(cells).map_err(|f| error(py, f))?;
        for row in given.try_iter()? {
            let row = row?;
            let cells = row
                .try_iter()?
                .map(|cell| from_python(&cell?, depth + 1))
                .collect::<PyResult<Vec<_>>>()?;
            if cells.len() != columns.len() {
                return Err(argument_error(
                    py,
                    format!(
                        "a table row has {} values for {} columns",
                        cells.len(),
                        columns.len()
                    ),
                ));
            }
            rows.push(cells);
        }
        let meta = match object.getattr("meta") {
            Ok(meta) if !meta.is_none() => {
                let meta = from_python(&meta, depth + 1)?;
                bl_core::value::TableMeta::from_value(&meta)
                    .map_err(|e| argument_error(py, format!("a table's meta: {e}")))?
                    .subset(&columns)
            }
            _ => None,
        };
        let mut table = Table::new(columns, rows);
        table.meta = meta;
        return Ok(Value::Table(table));
    }
    if object.is_instance(&m.getattr("Matrix")?)? {
        let mut matrix = Matrix::new(
            object.getattr("data")?.extract()?,
            object.getattr("nrow")?.extract()?,
            object.getattr("ncol")?.extract()?,
        )
        .map_err(|e| argument_error(py, e))?;
        matrix.row_names = object.getattr("row_names")?.extract()?;
        matrix.col_names = object.getattr("col_names")?.extract()?;
        if let Ok(levels) = object.getattr("levels")?.downcast::<PyDict>() {
            matrix.levels = Some(
                levels
                    .iter()
                    .map(|(factor, categories)| Ok((factor.extract()?, categories.extract()?)))
                    .collect::<PyResult<_>>()?,
            );
        }
        return Ok(Value::Matrix(matrix.into()));
    }
    if let Ok(dict) = object.downcast::<PyDict>() {
        let mut fields = RecordMap::new();
        for (key, field) in dict.iter() {
            let Ok(key) = key.extract::<String>() else {
                return Err(argument_error(
                    py,
                    format!("a record's keys are strings; this dict has the key {key}"),
                ));
            };
            fields.insert(key, from_python(&field, depth + 1)?);
        }
        return Ok(Value::Record(fields.into()));
    }
    let all = |items: Bound<'_, PyAny>| -> PyResult<Vec<Value>> {
        let count = items.len()?;
        bl_embed::ensure_values(count).map_err(|f| error(py, f))?;
        let mut values = Vec::with_capacity(count);
        for item in items.try_iter()? {
            values.push(from_python(&item?, depth + 1)?);
        }
        Ok(values)
    };
    if object.is_instance_of::<PyList>() {
        return Ok(Value::List(all(object.clone())?.into()));
    }
    if object.is_instance_of::<PyTuple>() {
        return Ok(Value::Tuple(all(object.clone())?));
    }
    // A Python set's members are already distinct.
    if object.is_instance_of::<PySet>() || object.is_instance_of::<PyFrozenSet>() {
        return Ok(Value::Set(all(object.clone())?));
    }
    if object.is_callable() && !object.is_instance_of::<pyo3::types::PyType>() {
        return Err(argument_error(
            py,
            "a Python function cannot be passed to BioLang yet; define the function with session.eval(\"fn ...\") and pass its name",
        ));
    }
    // NumPy, pandas, polars and Arrow values, mappings and sequences.
    let coerced = m.getattr("_coerce")?.call1((object,))?;
    if coerced.is(object) {
        return Err(argument_error(
            py,
            format!(
                "BioLang has no value for a Python {}",
                object.get_type().name()?
            ),
        ));
    }
    from_python(&coerced, depth + 1)
}

// ── Values Python cannot hold natively ─────────────────────────────────────

/// A BioLang value with no Python equivalent (a variant, an interval, a
/// stream, a function...), held as it is. Pass it back to BioLang and it
/// arrives unchanged. Its fields read as attributes (`v.pos`) or all at once
/// with `to_dict()`; a stream is a Python iterator; a function can be given
/// to `Session.call`.
#[pyclass(frozen, module = "biolang", name = "Value")]
struct BioValue {
    value: Value,
    /// The session it came from, not kept alive by it.
    engine: Weak<Engine>,
}

impl BioValue {
    fn fields(&self) -> Option<RecordMap> {
        match &self.value {
            // A stream's fields say where it is; reading them must not pull.
            Value::Stream(_) | Value::Record(_) | Value::Map(_) => None,
            other => bl_embed::fields(other),
        }
    }
}

#[pymethods]
impl BioValue {
    /// The BioLang type name.
    #[getter(r#type)]
    fn type_name(&self) -> String {
        self.value.type_of().to_string()
    }

    fn __str__(&self) -> String {
        format!("{}", self.value)
    }

    fn __repr__(&self) -> String {
        let text = format!("{}", self.value);
        let short: String = text.chars().take(60).collect();
        let more = if text.chars().count() > 60 { "..." } else { "" };
        format!("<biolang.Value {}: {short}{more}>", self.value.type_of())
    }

    /// A field, for a value with fields: `variant.pos`, `read.is_reverse`.
    fn __getattr__(&self, py: Python<'_>, name: &str) -> PyResult<PyObject> {
        match self.fields().as_ref().and_then(|fields| fields.get(name)) {
            Some(field) => to_python(py, field, &self.engine),
            None => Err(PyAttributeError::new_err(format!(
                "a BioLang {} has no field {name:?}",
                self.value.type_of()
            ))),
        }
    }

    /// The names `dir()` lists: `type`, `to_dict` and the value's fields,
    /// so they complete in an editor or notebook.
    fn __dir__(&self) -> Vec<String> {
        let mut names: Vec<String> = ["type", "to_dict"].map(String::from).to_vec();
        if let Some(fields) = self.fields() {
            names.extend(fields.keys().cloned());
        }
        names
    }

    /// The value's fields as a dict, as BioLang's `to_record` gives them.
    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        let Some(fields) = self.fields() else {
            return Err(PyTypeError::new_err(format!(
                "a BioLang {} has no fields",
                self.value.type_of()
            )));
        };
        to_python(py, &Value::Record(fields.into()), &self.engine)
    }

    /// `iter(v)` for a stream: the value is its own iterator. Any other
    /// value raises `TypeError`.
    fn __iter__(slf: PyRef<'_, Self>) -> PyResult<PyRef<'_, Self>> {
        if matches!(slf.value, Value::Stream(_)) {
            Ok(slf)
        } else {
            Err(PyTypeError::new_err(format!(
                "a BioLang {} is not iterable",
                slf.value.type_of()
            )))
        }
    }

    /// The stream's next item, pulled on its session's engine thread (where
    /// what the stream prints goes to Python); `StopIteration` at the end.
    fn __next__(&self, py: Python<'_>) -> PyResult<Option<PyObject>> {
        let Value::Stream(stream) = &self.value else {
            return Err(PyTypeError::new_err(format!(
                "a BioLang {} is not an iterator",
                self.value.type_of()
            )));
        };
        let stream = stream.clone();
        let pull = move || {
            stream
                .next_checked()
                .map_err(|e| Failure::from_error(&e, None))
        };
        let pulled = match self.engine.upgrade() {
            Some(engine) => {
                let pending = engine.submit(move |_| pull());
                wait(py, &engine, pending)?
            }
            // The session is closed; the stream holds what it needs.
            None => py.allow_threads(pull),
        };
        match pulled.map_err(|f| error(py, f))? {
            Some(item) => Ok(Some(to_python(py, &item, &self.engine)?)),
            None => Ok(None),
        }
    }
}

// ── Sessions ───────────────────────────────────────────────────────────────

/// Waits for a call without holding the GIL, and interrupts it on Ctrl-C.
fn wait<R: Send + 'static>(py: Python<'_>, engine: &Engine, pending: Pending<R>) -> PyResult<R> {
    let mut pending = pending;
    loop {
        let (back, done) = py.allow_threads(move || {
            let done = pending.wait_timeout(POLL);
            (pending, done)
        });
        pending = back;
        if let Some(done) = done {
            flush(py);
            return done.map_err(|f| error(py, f));
        }
        if let Err(signal) = py.check_signals() {
            engine.interrupt();
            let _ = py.allow_threads(move || pending.wait());
            flush(py);
            return Err(signal);
        }
    }
}

fn write(py: Python<'_>, text: &str) -> PyResult<()> {
    let stdout = py.import("sys")?.getattr("stdout")?;
    if !stdout.is_none() {
        stdout.call_method1("write", (text,))?;
    }
    Ok(())
}

fn flush(py: Python<'_>) {
    let _ = py
        .import("sys")
        .and_then(|sys| sys.getattr("stdout"))
        .and_then(|out| {
            if !out.is_none() {
                out.call_method0("flush")?;
            }
            Ok(())
        });
}

fn warn(py: Python<'_>, message: &str) -> PyResult<()> {
    let category = values(py)?.getattr("BioLangWarning")?;
    py.import("warnings")?
        .getattr("warn")?
        .call1((message, category, 2))?;
    Ok(())
}

/// A BioLang session: variables and functions persist from call to call.
/// Close it, or use it in a `with` block, to end its engine thread; one
/// that is garbage-collected ends then.
#[pyclass(frozen, module = "biolang", name = "Session")]
struct Session {
    engine: Mutex<Option<Arc<Engine>>>,
}

impl Session {
    fn engine(&self, py: Python<'_>) -> PyResult<Arc<Engine>> {
        let held = self.engine.lock().unwrap_or_else(|p| p.into_inner());
        held.clone()
            .ok_or_else(|| error(py, Failure::new("SessionError", "the session is closed")))
    }

    fn run(
        &self,
        py: Python<'_>,
        job: impl FnOnce(&mut bl_embed::Interpreter) -> Result<Value, Failure> + Send + 'static,
    ) -> PyResult<PyObject> {
        let engine = self.engine(py)?;
        let pending = engine.submit(job);
        let value = wait(py, &engine, pending)?.map_err(|f| error(py, f))?;
        bl_embed::ensure_copy(&value).map_err(|f| error(py, f))?;
        to_python(py, &value, &Arc::downgrade(&engine))
    }
}

#[pymethods]
impl Session {
    /// `Session()` starts a session: its own engine thread, with nothing
    /// defined yet beyond the builtins. What its code prints goes to Python's
    /// `sys.stdout`, and its warnings to `warnings.warn`. Raises
    /// `RuntimeError` if the engine cannot start.
    #[new]
    fn new(py: Python<'_>) -> PyResult<Self> {
        let engine = py.allow_threads(Engine::start).map_err(|e| {
            PyRuntimeError::new_err(format!("the BioLang engine could not start: {e}"))
        })?;
        let printed: bl_embed::Sink = Arc::new(|text: &str| {
            Python::with_gil(|py| {
                let _ = write(py, text);
            })
        });
        let warned: bl_embed::Sink = Arc::new(|message: &str| {
            Python::with_gil(|py| {
                if let Err(err) = warn(py, message) {
                    // A warnings filter set to "error" raises; report it
                    // rather than lose it, since it cannot be raised here.
                    err.print(py);
                }
            })
        });
        py.allow_threads(|| engine.set_output(Some(printed), Some(warned)))
            .map_err(|f| error(py, f))?;
        Ok(Session {
            engine: Mutex::new(Some(Arc::new(engine))),
        })
    }

    /// Runs BioLang source and returns the value of its last expression.
    fn eval(&self, py: Python<'_>, source: String) -> PyResult<PyObject> {
        self.run(py, move |interpreter| {
            bl_embed::eval_source(interpreter, &source)
        })
    }

    /// Calls a builtin, or a function this session defined, with Python
    /// values as its arguments. The function is a name, or a function value
    /// BioLang gave back (`s.eval("|x| x * 2")`).
    ///
    /// Keyword arguments are the record of options many builtins take last:
    /// `s.call("align", a, b, gap_open=-5)` is `align(a, b, {gap_open: -5})`.
    #[pyo3(signature = (function, /, *args, **options))]
    fn call(
        &self,
        py: Python<'_>,
        function: &Bound<'_, PyAny>,
        args: &Bound<'_, PyTuple>,
        options: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<PyObject> {
        let mut arguments = args
            .iter()
            .map(|arg| from_python(&arg, 0))
            .collect::<PyResult<Vec<_>>>()?;
        if let Some(options) = options.filter(|options| !options.is_empty()) {
            arguments.push(from_python(options.as_any(), 0)?);
        }
        if let Ok(name) = function.extract::<String>() {
            return self.run(py, move |interpreter| {
                bl_embed::call_function(interpreter, &name, arguments)
            });
        }
        let Ok(held) = function.downcast::<BioValue>() else {
            return Err(argument_error(
                py,
                format!(
                    "call() takes a function's name or a BioLang function, not a Python {}",
                    function.get_type().name()?
                ),
            ));
        };
        let function = held.get().value.clone();
        self.run(py, move |interpreter| {
            bl_embed::call_value(interpreter, &function, arguments)
        })
    }

    /// A session variable.
    fn get(&self, py: Python<'_>, name: String) -> PyResult<PyObject> {
        self.run(py, move |interpreter| {
            bl_embed::get_variable(interpreter, &name)
        })
    }

    /// Defines a session variable from a Python value.
    fn set(&self, py: Python<'_>, name: String, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = from_python(value, 0)?;
        self.run(py, move |interpreter| {
            bl_embed::set_variable(interpreter, &name, value).map(|()| Value::Nil)
        })?;
        Ok(())
    }

    /// `s["name"]`: a session variable, as `get` reads it. A name the session
    /// does not define raises `BioLangError`.
    fn __getitem__(&self, py: Python<'_>, name: String) -> PyResult<PyObject> {
        self.get(py, name)
    }

    /// `s["name"] = value`: defines a session variable from a Python value,
    /// as `set` does.
    fn __setitem__(&self, py: Python<'_>, name: String, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.set(py, name, value)
    }

    /// Asks the running call to stop, from another thread; it raises
    /// `BioLangError` with kind "Interrupted". Ctrl-C does this by itself.
    fn interrupt(&self, py: Python<'_>) -> PyResult<()> {
        self.engine(py)?.interrupt();
        Ok(())
    }

    /// Ends the session's engine thread. Using the session afterwards is an
    /// error; closing again does nothing.
    fn close(&self, py: Python<'_>) {
        let engine = self.engine.lock().unwrap_or_else(|p| p.into_inner()).take();
        // The thread may finish a running call first; wait without the GIL.
        py.allow_threads(move || drop(engine));
    }

    /// Whether `close` has been called (or the `with` block has ended).
    #[getter]
    fn closed(&self) -> bool {
        self.engine
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_none()
    }

    /// `with Session() as s:` gives the session itself.
    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    /// Closes the session at the end of a `with` block. An exception raised
    /// in the block is not swallowed.
    #[pyo3(signature = (*_exc))]
    fn __exit__(&self, py: Python<'_>, _exc: &Bound<'_, PyTuple>) -> bool {
        self.close(py);
        false
    }

    fn __repr__(&self) -> String {
        if self.closed() {
            "<biolang.Session closed>".into()
        } else {
            "<biolang.Session>".into()
        }
    }
}

/// The engine's version.
#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The names of BioLang's builtin functions.
#[pyfunction]
fn builtins() -> Vec<String> {
    bl_embed::builtin_names()
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Session>()?;
    m.add_class::<BioValue>()?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add_function(wrap_pyfunction!(builtins, m)?)?;
    Ok(())
}
