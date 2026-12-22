use bl_core::ast::*;
use bl_core::error::{BioLangError, ErrorKind, ModuleSource, Result, SpanFile, StackFrame};
use bl_core::span::Spanned;
use bl_core::value::RecordMap;
use bl_core::value::{Arity, BioSequence, ClosureScope, Kept, Value};

use crate::builtins::{call_builtin, register_builtins};
use crate::env::Environment;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// How deep BioLang calls may nest before the interpreter refuses.
///
/// This is a guard against aborting the process, not a language design choice.
/// Evaluating one BioLang call costs several Rust frames; measured against the
/// 256 MB stack `bl-cli` asks for, it is about 342 KB per level, so the real
/// ceiling is near 780.
///
/// That per-level figure was 477 KB until the fattest arms of `eval_expr` and
/// `exec_stmt` were moved into their own functions - a `match` frame is sized by
/// the union of every arm it holds, so two 200-line arms were charging every
/// recursive evaluation for locals it never used. See `eval_field_expr`.
///
/// The limit below sits under the ceiling with room to spare, so a runaway
/// recursion reports a BioLang error naming the span rather than dying with a
/// bare "overflowed its stack" from the operating system.
///
/// Raising this without also raising the stack size reintroduces the crash.
const MAX_CALL_DEPTH: usize = 600;

/// What may stand after an `@` above a function, besides a function of the
/// script's own.
const DECORATORS: [&str; 8] = [
    "compile",
    "memoize",
    "once",
    "parallel",
    "resources",
    "time_it",
    "validate",
    "vectorize",
];

/// How much of its own stack the interpreter may use in WebAssembly before
/// a call is refused as too deep.
///
/// Two stacks run out there, and neither can be caught once it does: the
/// module's stack in linear memory, which traps with "memory access out of
/// bounds" (it was 1 MB, and ran out near 200 nested BioLang calls), and the
/// JavaScript engine's own stack, which every WebAssembly frame also uses
/// (about 1 MB in V8, where it threw "Maximum call stack size exceeded"
/// between 170 and 335 calls, depending on the function). Either leaves the
/// session unusable. The engine's stack cannot be measured from inside the
/// module, but it grows with the module's: in V8 by about 0.3 bytes for each
/// byte, across the function shapes measured. So a call is refused once the
/// module's stack in use passes this budget, about 0.6 MB of V8's stack:
/// some 200 calls of a small function, 110 of a larger one. bl-wasm links a
/// 4 MB stack, which leaves the builtins room beyond the budget.
#[cfg(target_arch = "wasm32")]
const WASM_STACK_BUDGET: usize = 2 * 1024 * 1024;

/// Whether the interpreter has used up its WebAssembly stack budget. The
/// stack grows down, so the highest address of a local seen so far stands
/// for its top, and the distance down to this one is the stack in use.
#[cfg(target_arch = "wasm32")]
fn wasm_stack_exhausted() -> bool {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TOP: AtomicUsize = AtomicUsize::new(0);
    let marker = 0u8;
    let address = std::hint::black_box(&marker) as *const u8 as usize;
    let top = TOP.fetch_max(address, Ordering::Relaxed).max(address);
    top - address > WASM_STACK_BUDGET
}

fn virtual_module_path(key: &str) -> PathBuf {
    PathBuf::from(format!("<virtual>/{key}.bl"))
}

/// Iterator adapter that receives values from a generator thread via mpsc channel.
struct GeneratorIterator {
    rx: std::sync::mpsc::Receiver<Value>,
    /// For a lazy stream step: asks the worker for the next value, so the
    /// function it calls runs only for values someone takes.
    demand: Option<std::sync::mpsc::SyncSender<()>>,
}

impl Iterator for GeneratorIterator {
    type Item = Value;
    fn next(&mut self) -> Option<Value> {
        if let Some(demand) = &self.demand {
            // A worker that has finished no longer listens; what it sent is
            // still waiting in `rx`.
            let _ = demand.send(());
        }
        self.rx.recv().ok()
    }
}

/// The worker's end of a lazy `map`, `filter`, `flat_map` or `scan` on a
/// stream. The worker produces a value only once one has been asked for, so a
/// function with side effects runs once per value taken, and not at all after
/// the consumer stops. Values pass through a channel because the worker runs
/// the function on its own interpreter, on its own thread.
struct LazyOutput {
    tx: std::sync::mpsc::SyncSender<Value>,
    demand: std::sync::mpsc::Receiver<()>,
    asked: bool,
}

impl LazyOutput {
    fn channel() -> (LazyOutput, GeneratorIterator) {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Value>(1);
        let (demand_tx, demand) = std::sync::mpsc::sync_channel::<()>(1);
        (
            LazyOutput {
                tx,
                demand,
                asked: false,
            },
            GeneratorIterator {
                rx,
                demand: Some(demand_tx),
            },
        )
    }

    /// Wait until a value is wanted. False once nobody will ask again.
    fn wanted(&mut self) -> bool {
        if !self.asked {
            self.asked = self.demand.recv().is_ok();
        }
        self.asked
    }

    /// Hand over a value that was asked for. False if the consumer is gone.
    fn send(&mut self, value: Value) -> bool {
        self.asked = false;
        self.tx.send(value).is_ok()
    }
}

// SAFETY: Receiver is Send (values are Send)
unsafe impl Send for GeneratorIterator {}

/// What one turn of a lazy stream step gave: values to hand on (none, for a
/// `filter` that drops an item), the end of the source, or an error.
enum LazyStep {
    Values(Vec<Value>),
    End,
    Fail(BioLangError),
}

impl LazyStep {
    /// The step, or its failure when it gives a function that cannot leave.
    fn checked(self, interp: &Interpreter) -> Self {
        if let LazyStep::Values(values) = &self {
            for value in values {
                if let Err(error) = interp.may_leave(value, None) {
                    return LazyStep::Fail(error);
                }
            }
        }
        self
    }
}

/// Whether a value is, or holds, a function made in a scope for which `wanted`.
fn keeps_scope(value: &Value, wanted: &dyn Fn(ClosureScope) -> bool) -> bool {
    let inside = |value: &Value| keeps_scope(value, wanted);
    match value {
        Value::Function(function) => function.closure_env.is_some_and(wanted),
        Value::List(items) => items.iter().any(inside),
        Value::Set(items) | Value::Tuple(items) => items.iter().any(inside),
        Value::Map(map) | Value::Record(map) => map.values().any(inside),
        Value::Table(table) => table.rows.iter().any(|row| row.iter().any(inside)),
        Value::EnumValue(instance) => instance.fields.iter().any(inside),
        Value::Future(state) => match &*state.lock().unwrap() {
            bl_core::value::FutureState::Resolved(value) => inside(value),
            bl_core::value::FutureState::Pending {
                closure_env,
                args,
                named,
                ..
            } => {
                closure_env.is_some_and(wanted)
                    || args.iter().any(inside)
                    || named.iter().any(|(_, value)| inside(value))
            }
        },
        _ => false,
    }
}

/// The error for a function whose variables are in another interpreter.
#[cold]
fn stayed_behind(span: Option<bl_core::span::Span>) -> BioLangError {
    BioLangError::runtime(
        ErrorKind::TypeError,
        "a function made in parallel or lazy work cannot be used outside it, as the variables it uses stay behind",
        span,
    )
    .with_suggestion("return the values, and make the function from them afterwards")
}

/// Whether a lazy stream step may run on a worker thread. A browser build
/// cannot start threads; there the step runs when a value is asked for.
fn lazy_steps_use_threads() -> bool {
    #[cfg(test)]
    if NO_THREADS_IN_TEST.with(|flag| flag.get()) {
        return false;
    }
    cfg!(not(target_arch = "wasm32"))
}

#[cfg(test)]
thread_local! {
    /// Lets a test run lazy steps the way a browser build does.
    static NO_THREADS_IN_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A lazy stream step run on the thread that asks for its values: each
/// `next` runs the step until it gives a value, the source ends, or it fails.
struct PulledSteps<F> {
    interp: Interpreter,
    step: F,
    pending: std::collections::VecDeque<Value>,
    failure: bl_core::value::StreamFailure,
    done: bool,
    /// The steps run on the caller's thread, but draw numbers of their own, as
    /// they do where they have a thread.
    random: crate::stats::Random,
}

impl<F: FnMut(&mut Interpreter) -> LazyStep> Iterator for PulledSteps<F> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        loop {
            if let Some(value) = self.pending.pop_front() {
                return Some(value);
            }
            if self.done {
                return None;
            }
            let step = || (self.step)(&mut self.interp).checked(&self.interp);
            match self.random.during(step) {
                LazyStep::Values(values) => self.pending.extend(values),
                LazyStep::End => self.done = true,
                LazyStep::Fail(error) => {
                    self.failure.report_error(error);
                    self.done = true;
                }
            }
        }
    }
}

pub struct Interpreter {
    env: Environment,
    /// For an interpreter that works on a copy of another's variables: how
    /// many scopes the copy had, and `closures_made`. See `may_leave`.
    outer: (usize, u64),
    /// Whether the program has declared a `const`. Assignment has to refuse to
    /// overwrite one, and the marker it looks for costs a String and a walk to
    /// the global scope; skipping that when there is nothing to find takes the
    /// cost out of every assignment in every loop.
    declared_const: bool,
    /// Cache of loaded modules: canonical path → exported (name, value) pairs
    loaded_modules: HashMap<PathBuf, RecordMap>,
    /// Source modules supplied by an embedding front end without a filesystem.
    virtual_modules: HashMap<String, String>,
    /// Modules used only when the filesystem has none by that name: the
    /// packages an embedded engine carries in place of a `packages/` folder.
    fallback_modules: HashMap<String, String>,
    /// The `apis` package's functions once it has been auto-loaded
    /// (`Some(Ok)`), or why it could not be (`Some(Err)`): see
    /// [`Interpreter::autoload`].
    apis_autoload: Option<Result<RecordMap>>,
    /// The package whose code is running now, when its manifest limits what
    /// it may do: functions made meanwhile carry the limit, so they keep it
    /// wherever they are called from. See [`Interpreter::within_limit`].
    package_limit: Option<Arc<bl_core::value::PackageLimit>>,
    /// The limits of packages a host registered as virtual modules, by module
    /// key (the `apis` package compiled in among them).
    virtual_limits: HashMap<String, Arc<bl_core::value::PackageLimit>>,
    /// Set of modules currently being loaded (for circular import detection)
    loading_modules: HashSet<PathBuf>,
    /// Path of the currently executing file (for relative import resolution)
    current_file: Option<PathBuf>,
    /// Output capture buffer for TUI/Web IDE (if set, print/println write here instead of stdout)
    pub output_buffer: Option<std::sync::Arc<std::sync::Mutex<String>>>,
    /// Call stack for stack traces (F3)
    call_stack: Vec<StackFrame>,
    /// Yield collector for eager generator execution (legacy)
    yield_collector: Option<Vec<Value>>,
    /// Yield sender for lazy generator execution (channel-based)
    yield_sender: Option<std::sync::mpsc::SyncSender<Value>>,
    /// Profiling data: function name → (call_count, total_ns) (F14)
    pub profiling: Option<HashMap<String, (u64, u128)>>,
    /// What each `|>` stage did, when a front end asks: set to `Some(vec![])`
    /// before a run and read afterwards (`bl run --trace`).
    pub pipe_trace: Option<Vec<crate::pipe_trace::PipeStage>>,
    /// While tracing, the file of the function now running, when that is not
    /// the file being run: `current_file` changes only while a module loads.
    trace_file: Option<std::sync::Arc<PathBuf>>,
    /// Each imported module's path and text, so that an error raised in it is
    /// shown at its own line and not at a line of the file being run.
    module_sources: HashMap<PathBuf, (std::sync::Arc<PathBuf>, std::sync::Arc<ModuleSource>)>,
    /// Set by a call into another file, for the stack frame it pushes next:
    /// the `trace_file` of the caller, where the call is written.
    switched_from: Option<Option<std::sync::Arc<PathBuf>>>,
    /// Enable gradual type checking (opt-in)
    pub type_check: bool,
    /// Verbose mode: print each step to stderr as it executes
    pub verbose: bool,
    /// Expressions registered by `defer`, innermost last. Each block (and a
    /// whole program) remembers how many there were when it started and runs
    /// the ones added since, newest first, as it exits. See `exec_block`.
    defers: Vec<Spanned<Expr>>,
}

/// Scientific notation in the shape Python prints it.
///
/// Rust renders `1.2e-5`; Python renders `1.20e-05`, always signing the
/// exponent and padding it to two digits. The corpus uses `:.2e` almost
/// entirely for p-values next to figures readers know from Python, so it
/// follows Python here.
fn exponent_form(n: f64, precision: usize) -> String {
    let rust_form = format!("{n:.precision$e}");
    let Some((mantissa, exponent)) = rust_form.split_once('e') else {
        return rust_form;
    };
    let (sign, digits) = match exponent.strip_prefix('-') {
        Some(rest) => ('-', rest),
        None => ('+', exponent),
    };
    format!("{mantissa}e{sign}{digits:0>2}")
}

/// Render a value under an f-string format spec.
///
/// Precision and the `f`, `e` and `%` types only mean anything for numbers; for
/// anything else the value is rendered normally and only the width applies, so
/// `{name:>10}` pads a string as expected.
fn render_with_spec(value: &Value, spec: &bl_core::ast::FormatSpec) -> String {
    let number = match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    };

    let Some(n) = number else {
        return format!("{value}");
    };

    match (spec.kind, spec.precision) {
        (Some('%'), precision) => format!("{:.*}%", precision.unwrap_or(0), n * 100.0),
        (Some('e'), precision) => exponent_form(n, precision.unwrap_or(6)),
        (Some('f'), precision) => format!("{:.*}", precision.unwrap_or(6), n),
        // A bare `.N` means N decimal places, which is the one deliberate
        // divergence from Python. Python reads it as N *significant* digits and
        // renders 95.23 as `1e+02` under `.1`; every `.N` in this repo means
        // decimals, so following Python here would mangle its own tables.
        (None, Some(precision)) => format!("{n:.precision$}"),
        (None, None) => format!("{value}"),
        _ => format!("{value}"),
    }
}

/// Format one already-evaluated value exactly as BioLang string interpolation
/// would. Embedders use this to keep direct JavaScript notebook cells readable
/// without reimplementing BioLang's formatting rules in JavaScript.
pub fn format_interpolated_value(value: &Value, spec: &bl_core::ast::FormatSpec) -> String {
    let number = matches!(value, Value::Int(_) | Value::Float(_));
    spec.pad(render_with_spec(value, spec), number)
}

impl Interpreter {
    pub fn new() -> Self {
        let mut env = Environment::new();
        register_builtins(&mut env);
        Self {
            outer: (usize::MAX, 0),
            env,
            declared_const: false,
            loaded_modules: HashMap::new(),
            virtual_modules: HashMap::new(),
            fallback_modules: HashMap::new(),
            apis_autoload: None,
            package_limit: None,
            virtual_limits: HashMap::new(),
            loading_modules: HashSet::new(),
            current_file: None,
            output_buffer: None,
            call_stack: Vec::new(),
            yield_collector: None,
            yield_sender: None,
            profiling: None,
            pipe_trace: None,
            trace_file: None,
            module_sources: HashMap::new(),
            switched_from: None,
            type_check: false,
            verbose: false,
            defers: Vec::new(),
        }
    }

    pub fn with_env(mut env: Environment) -> Self {
        env.forget_outer();
        Self {
            outer: (env.scope_count(), env.closures_made()),
            env,
            declared_const: false,
            loaded_modules: HashMap::new(),
            virtual_modules: HashMap::new(),
            fallback_modules: HashMap::new(),
            apis_autoload: None,
            package_limit: None,
            virtual_limits: HashMap::new(),
            loading_modules: HashSet::new(),
            current_file: None,
            output_buffer: None,
            call_stack: Vec::new(),
            yield_collector: None,
            yield_sender: None,
            profiling: None,
            pipe_trace: None,
            trace_file: None,
            module_sources: HashMap::new(),
            switched_from: None,
            type_check: false,
            verbose: false,
            defers: Vec::new(),
        }
    }

    pub fn env(&self) -> &Environment {
        &self.env
    }

    pub fn env_mut(&mut self) -> &mut Environment {
        &mut self.env
    }

    /// The value a host names to call: a variable, or `module.function` for
    /// a module imported with `import "x.bl" as module`, which is a record of
    /// its exports. A dotted name was looked up as one variable, so the SDKs
    /// could not call a function of a module imported under a name.
    fn lookup_callable(&mut self, name: &str) -> Result<Value> {
        if let Some(found) = self.env.lookup(name) {
            return Ok(found.clone());
        }
        if let Some(found) = self.autoload(name, bl_core::span::Span::default()) {
            return Ok(found);
        }
        if let Some((module, field)) = name.split_once('.') {
            if let Some(Value::Record(fields) | Value::Map(fields)) = self.env.lookup(module) {
                if let Some(found) = fields.get(field) {
                    return Ok(found.clone());
                }
                return Err(BioLangError::name_error(
                    format!("undefined function '{name}': '{module}' has no '{field}'"),
                    None,
                ));
            }
        }
        Err(BioLangError::name_error(
            format!("undefined function '{name}'"),
            None,
        ))
    }

    /// Call a value already registered in the interpreter environment. This is
    /// the non-source interop path used by WASM hosts after they have converted
    /// JavaScript arguments into BioLang values.
    pub fn call_named_value(&mut self, name: &str, args: Vec<Value>) -> Result<Value> {
        let function = self.lookup_callable(name)?;
        self.call_value(&function, args, bl_core::span::Span::default())
    }

    /// Call a function value (a closure, a builtin, a partial) with
    /// already-evaluated arguments: what a host does with a function it got
    /// back from BioLang.
    pub fn call_function_value(&mut self, function: &Value, args: Vec<Value>) -> Result<Value> {
        self.call_value(function, args, bl_core::span::Span::default())
    }

    /// Call a registered function with already-evaluated positional and named
    /// values. This is the source-free host interop equivalent of `f(x,
    /// option: value)` and deliberately preserves the interpreter's own named
    /// argument rules.
    pub fn call_named_value_with_named(
        &mut self,
        name: &str,
        positional: Vec<Value>,
        named: Vec<(String, Value)>,
    ) -> Result<Value> {
        let function = self.lookup_callable(name)?;
        let span = bl_core::span::Span::default();
        match &function {
            Value::NativeFunction { .. } if named.is_empty() => {
                self.call_value(&function, positional, span)
            }
            Value::NativeFunction { .. } => Err(BioLangError::type_error(
                format!(
                    "{name}() takes positional arguments only, but got `{}:`. Pass the value positionally instead.",
                    named[0].0
                ),
                Some(span),
            )),
            Value::Function(function_) => {
                self.invoke_function(function_, positional, named, span)
            }
            _ => Err(BioLangError::type_error(
                format!("'{name}' is not callable"),
                Some(span),
            )),
        }
    }

    /// Canonical source paths imported by this interpreter run.
    /// The CLI hashes these paths in reproducible run records.
    pub fn loaded_module_paths(&self) -> Vec<PathBuf> {
        let mut paths = self
            .loaded_modules
            .keys()
            .filter(|path| {
                !path
                    .to_string_lossy()
                    .replace('\\', "/")
                    .starts_with("<virtual>/")
            })
            .cloned()
            .collect::<Vec<_>>();
        paths.sort();
        paths
    }

    /// Register a package bundle (see [`crate::package_bundle`]): its modules
    /// become importable by their keys, and its code runs within the
    /// capabilities it declares. A package registered again replaces the
    /// earlier one, and the next import loads the new code. Returns the
    /// package's name.
    pub fn register_package(&mut self, bundle: &str) -> std::result::Result<String, String> {
        let (bundle, limit) = crate::package_bundle::read_bundle(bundle)?;
        let name = bundle.name.clone();
        let mine = |key: &str| key == name || key.starts_with(&format!("{name}/"));
        // The earlier registration's modules, and what importing them made.
        self.virtual_modules.retain(|key, _| !mine(key));
        let stale: Vec<PathBuf> = self
            .loaded_modules
            .keys()
            .filter(|path| {
                bundle
                    .modules
                    .keys()
                    .any(|key| **path == virtual_module_path(key))
            })
            .cloned()
            .collect();
        for path in stale {
            self.loaded_modules.remove(&path);
        }
        self.virtual_limits.remove(&name);
        if name == "apis" {
            self.apis_autoload = None;
        }
        for (key, source) in bundle.modules {
            self.virtual_modules.insert(key, source);
        }
        if let Some(limit) = limit {
            self.virtual_limits.insert(name.clone(), limit);
        }
        Ok(name)
    }

    /// Register an in-memory BioLang module. Registrations survive `reset`;
    /// evaluated exports and user variables do not.
    pub fn register_virtual_module(&mut self, path: &str, source: &str) {
        self.virtual_modules
            .insert(path.replace('\\', "/"), source.to_string());
    }

    /// A function of the `apis` package (`ncbi_gene`, `uniprot_entry`, ...)
    /// named by a script or a host that did not `import "apis"`: the package
    /// is imported once, the first time one of its names is not otherwise
    /// defined, and the function returned. The database clients were
    /// builtins until 1.10, so scripts written for 1.9 call them without an
    /// import. A variable, a builtin or an imported function of the same name
    /// is found first, and a copy of the package installed on disk is
    /// imported in place of the one compiled in.
    pub fn autoload(&mut self, name: &str, span: bl_core::span::Span) -> Option<Value> {
        if APIS_EXPORTS.binary_search(&name).is_err() {
            return None;
        }
        if self.apis_autoload.is_none() {
            self.apis_autoload = Some(self.import_exports("apis", span));
        }
        self.apis_autoload
            .as_ref()?
            .as_ref()
            .ok()?
            .get(name)
            .cloned()
    }

    /// A name that is not defined: the `apis` package's function of that
    /// name, or, when the package could not be imported (a policy that
    /// grants no file reads, say), why not, rather than `undefined`. Any
    /// other name gets `undefined`, the error given.
    fn autoload_or(
        &mut self,
        name: &str,
        span: bl_core::span::Span,
        undefined: BioLangError,
    ) -> Result<Value> {
        if let Some(found) = self.autoload(name, span) {
            return Ok(found);
        }
        match &self.apis_autoload {
            Some(Err(failure)) if APIS_EXPORTS.binary_search(&name).is_ok() => Err(failure.clone()),
            _ => Err(undefined),
        }
    }

    /// The source of a fallback module: one the host registered, or a file
    /// of the `apis` package compiled into the runtime.
    /// `decorated`, with the limit of the package whose code is running, so
    /// a function made now runs within that limit wherever it is called.
    fn limited(
        &self,
        decorated: Option<Box<bl_core::value::Decorated>>,
    ) -> Option<Box<bl_core::value::Decorated>> {
        match &self.package_limit {
            None => decorated,
            Some(limit) => {
                let mut decorated = decorated.unwrap_or_default();
                decorated.limit = Some(limit.clone());
                Some(decorated)
            }
        }
    }

    /// Run `body` as code of the package `limit` describes: the policy in
    /// force narrows to what the package declares, and functions made in the
    /// meantime carry the limit. `None` narrows nothing, and widens nothing
    /// either: a module without a manifest that a package imports runs within
    /// whatever is in force.
    fn within_limit<T>(
        &mut self,
        limit: Option<Arc<bl_core::value::PackageLimit>>,
        body: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.package_limit, limit.clone());
        let outcome = match &limit {
            Some(limit) => {
                let narrowed = crate::policy::current().within(limit);
                crate::policy::with_policy(narrowed, || body(self))
            }
            None => body(self),
        };
        self.package_limit = previous;
        outcome
    }

    /// The limit of the package a module file belongs to: the nearest
    /// biolang.toml above it, if that manifest declares capabilities. An error
    /// when the manifest is for a BioLang this is not, or names a capability
    /// that does not exist.
    #[cfg(feature = "native")]
    fn limit_for_module(
        &self,
        resolved: &std::path::Path,
    ) -> std::result::Result<Option<Arc<bl_core::value::PackageLimit>>, String> {
        let Some(dir) = resolved
            .ancestors()
            .skip(1)
            .find(|dir| dir.join("biolang.toml").is_file())
        else {
            return Ok(None);
        };
        let manifest = crate::package::read_manifest(dir)?;
        Ok(
            crate::package::package_limit(&manifest.package)?.map(|limit| {
                let mut limit = (*limit).clone();
                limit.root = Some(dir.to_path_buf());
                Arc::new(limit)
            }),
        )
    }

    /// Register `limit` for the virtual modules of `package`: the key itself
    /// and every key under `package/`.
    pub fn set_virtual_limit(&mut self, key: &str, limit: Arc<bl_core::value::PackageLimit>) {
        self.virtual_limits.insert(key.to_string(), limit);
    }

    /// The limit for a virtual module: one a host registered for its package,
    /// or the compiled-in `apis` package's own.
    fn virtual_limit(&self, key: &str) -> Option<Arc<bl_core::value::PackageLimit>> {
        let package = key.split('/').next().unwrap_or(key);
        if let Some(limit) = self.virtual_limits.get(package) {
            return Some(limit.clone());
        }
        if package == "apis" && APIS_PACKAGE.iter().any(|(k, _)| *k == key) {
            return APIS_CAPABILITIES.map(|names| {
                Arc::new(bl_core::value::PackageLimit {
                    package: "apis".to_string(),
                    capabilities: names.iter().map(|n| n.to_string()).collect(),
                    root: None,
                })
            });
        }
        None
    }

    fn fallback_source(&self, key: &str) -> Option<String> {
        if let Some(source) = self.fallback_modules.get(key) {
            return Some(source.clone());
        }
        APIS_PACKAGE
            .iter()
            .find(|(path, _)| *path == key)
            .map(|(_, source)| source.to_string())
    }

    /// Register a module to use only when an import finds nothing by that
    /// name on disk, so a package the user installed or checked out still
    /// wins. An embedded engine registers the packages a release ships
    /// beside `bl` this way.
    pub fn register_fallback_module(&mut self, path: &str, source: &str) {
        self.fallback_modules
            .insert(path.replace('\\', "/"), source.to_string());
    }

    /// Reset the interpreter to a fresh state (re-register builtins, clear user vars).
    pub fn reset(&mut self) {
        self.env = Environment::new();
        register_builtins(&mut self.env);
        // The const markers went with the environment.
        self.declared_const = false;
        self.defers.clear();
        self.loaded_modules.clear();
        self.loading_modules.clear();
        self.apis_autoload = None;
        self.package_limit = None;
        self.current_file = None;
        self.call_stack.clear();
        self.yield_collector = None;
        self.yield_sender = None;
        self.profiling = None;
        // output_buffer intentionally preserved across reset
    }

    /// Run the gradual type checker on a parsed program and return warnings.
    pub fn check_program(&self, program: &Program) -> Vec<crate::checker::TypeWarning> {
        let mut checker = crate::checker::Checker::new();
        checker.check(program)
    }

    /// The items `[...value]` puts in a list: those of a List, Set or Range.
    fn spread_items(&self, value: &Value, span: bl_core::span::Span) -> Result<Vec<Value>> {
        match value {
            Value::List(_) | Value::Range { .. } => self.value_to_iter(value, span),
            Value::Set(items) => Ok(items.clone()),
            other => {
                let hint = match other {
                    Value::Str(_) => ": use chars(s) for its characters",
                    Value::Record(_) | Value::Map(_) => {
                        ": spread a record into a record, {...r}, or use keys(r) or values(r)"
                    }
                    _ => "",
                };
                Err(BioLangError::type_error(
                    format!(
                        "cannot spread {} into a list; `...` takes a List, Set or Range{hint}",
                        other.type_of()
                    ),
                    Some(span),
                ))
            }
        }
    }

    /// Convert a value to an iterable list of items (F1 helper).
    fn value_to_iter(&self, val: &Value, span: bl_core::span::Span) -> Result<Vec<Value>> {
        match val {
            Value::List(items) => bl_core::memory::copy(items),
            Value::Str(s) => Ok(s.chars().map(|c| Value::Str(c.to_string())).collect()),
            Value::Table(t) => Ok((0..t.num_rows())
                .map(|i| Value::Record((t.row_to_record(i)).into()))
                .collect()),
            Value::Map(m) | Value::Record(m) => Ok(m
                .iter()
                .map(|(k, v)| {
                    let mut rec = RecordMap::new();
                    rec.insert("key".to_string(), Value::Str(k.clone()));
                    rec.insert("value".to_string(), v.clone());
                    Value::Record((rec).into())
                })
                .collect()),
            Value::Range {
                start,
                end,
                inclusive,
            } => {
                // A span too wide to count is certainly too wide to build.
                let end_val = if *inclusive {
                    end.saturating_add(1)
                } else {
                    *end
                };
                let count = end_val
                    .checked_sub(*start)
                    .map_or(u64::MAX, |length| length.max(0) as u64);
                let count = usize::try_from(count).unwrap_or(usize::MAX);
                bl_core::memory::ensure(
                    count.saturating_mul(std::mem::size_of::<Value>()),
                    &format!("a list of the range's {count} numbers"),
                )?;
                Ok((*start..end_val).map(Value::Int).collect())
            }
            Value::Stream(s) => {
                if s.is_exhausted() {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!(
                            "stream already consumed: Stream({}) has been fully iterated. \
                             Streams can only be consumed once — use collect() on first use \
                             to store results if you need them again.",
                            s.label
                        ),
                        Some(span),
                    ));
                }
                Ok(s.try_collect_all()?)
            }
            Value::Set(items) => Ok(items.clone()),
            other => Err(BioLangError::type_error(
                format!("cannot iterate over {}", other.type_of()),
                Some(span),
            )),
        }
    }

    pub fn set_current_file(&mut self, path: Option<PathBuf>) {
        self.current_file = path;
    }

    pub fn current_file(&self) -> Option<&PathBuf> {
        self.current_file.as_ref()
    }

    pub fn run(&mut self, program: &Program) -> Result<Value> {
        // A new run may show every warning again; a module loading inside
        // one is the same run.
        if self.loading_modules.is_empty() {
            bl_core::warnings::reset();
        }
        let deferred_before = self.defers.len();
        let mut result = Ok(Value::Nil);
        for (i, stmt) in program.stmts.iter().enumerate() {
            if self.verbose {
                let label = verbose_stmt_label(&stmt.node);
                eprintln!(
                    "{}",
                    bl_core::term::err(
                        bl_core::term::DIM,
                        &format!("  [{}/{}] {label}", i + 1, program.stmts.len())
                    )
                );
            }
            match self.exec_stmt(stmt) {
                Ok(value) => result = Ok(value),
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        // A `defer` at the top level of a script (or of one REPL entry, or of
        // a module while it loads) runs when that program finishes.
        if self.defers.len() > deferred_before {
            result = self.run_defers(deferred_before, result);
        }
        result.map_err(misplaced_control_flow)
    }

    /// `fn name(...) { ... }`, with what stands above it. Apart from
    /// `exec_stmt`, whose frame every nested call pays for.
    #[inline(never)]
    fn declare_function(&mut self, stmt: &Spanned<Stmt>) -> Result<Value> {
        use bl_core::value::{Decorated, FunctionValue};

        let Stmt::Fn {
            name,
            params,
            body,
            doc,
            is_generator,
            decorators,
            is_async,
            named_returns,
            where_clause,
            ..
        } = &stmt.node
        else {
            unreachable!("only called for a function")
        };
        // A where clause is checked first, as a statement of the body.
        let mut body = body.clone();
        if let Some(condition) = where_clause {
            let failed = "where clause failed: precondition not met".to_string();
            let check = Stmt::Assert {
                condition: condition.clone(),
                message: Some(Spanned::new(Expr::Str(failed), condition.span)),
            };
            body.insert(0, Spanned::new(check, condition.span));
        }
        let decorated = (*is_async || !named_returns.is_empty()).then(|| {
            Box::new(Decorated {
                is_async: *is_async,
                named_returns: named_returns.iter().map(|(n, _)| n.clone()).collect(),
                ..Decorated::default()
            })
        });
        let decorated = self.limited(decorated);
        let mut func = Value::Function(Arc::new(FunctionValue {
            name: Some(name.clone()),
            params: params.clone(),
            body: body.clone(),
            closure_env: Some(self.env.current_scope_id()),
            doc: doc.clone(),
            is_generator: *is_generator,
            file: self.definition_file(),
            decorated,
        }));
        self.env.define(name.clone(), func.clone());
        if decorators.is_empty() {
            return Ok(Value::Nil);
        }
        // The one nearest the function comes first.
        for decorator in decorators.iter().rev() {
            let dec_name = decorator.name.as_str();
            match dec_name {
                "parallel" => {
                    let workers = match decorator.options.last() {
                        Some((_, value)) => {
                            let given = self.eval_expr(value)?;
                            Some(worker_count(&given, value.span)?)
                        }
                        None => None,
                    };
                    decorate(&mut func, dec_name, |d| d.parallel = Some(workers));
                }
                "compile" => {
                    #[cfg(feature = "bytecode")]
                    match crate::compiled::compile_function_to_closure(
                        name,
                        params,
                        &body,
                        *is_generator,
                        *is_async,
                    ) {
                        Ok(compiled) => func = compiled,
                        Err(e) => {
                            eprintln!("warning: @compile failed: {e}, falling back to interpreter");
                        }
                    }
                    #[cfg(not(feature = "bytecode"))]
                    eprintln!(
                        "warning: @compile requires 'bytecode' feature — falling back to interpreter"
                    );
                }
                "resources" => {
                    eprintln!("warning: @resources decorator is informational only — constraints not enforced");
                }
                "validate" => decorate(&mut func, dec_name, |d| d.validate = true),
                "vectorize" | "vec" => decorate(&mut func, dec_name, |d| d.vectorize = true),
                "memoize" | "memo" | "cache" => wrap(&mut func, "memoize"),
                "once" | "time_it" => wrap(&mut func, dec_name),
                _ => match self.env.lookup(dec_name).cloned() {
                    Some(decorator) => {
                        func = self.call_value(&decorator, vec![func], stmt.span)?;
                    }
                    None => {
                        let near = |known: &&&str| {
                            bl_core::bio_core::alignment::edit_distance(known, dec_name) <= 2
                        };
                        let meant = match DECORATORS.iter().find(near) {
                            Some(known) => format!("; did you mean @{known}?"),
                            None => String::new(),
                        };
                        bl_core::warnings::warn_once(&format!(
                            "there is no decorator @{dec_name}, so {name}() runs without it{meant}"
                        ));
                    }
                },
            }
        }
        self.env.define(name.clone(), func);
        Ok(Value::Nil)
    }

    #[inline(never)]
    pub fn exec_stmt(&mut self, stmt: &Spanned<Stmt>) -> Result<Value> {
        // Lets `print`/`println` report which statement produced a value, so a
        // structured front end can put the result next to the line that made
        // it rather than only in a linear log.
        crate::builtins::set_current_offset(Some(stmt.span.start));
        // Every loop body and function body is made of statements, so this is
        // where a host's request to stop is noticed.
        crate::interrupt::check()?;
        match &stmt.node {
            Stmt::Let { name, value, .. } => {
                let val = self.eval_expr(value)?;
                self.env.define(name.clone(), val);
                Ok(Value::Nil)
            }
            Stmt::Const { name, value, .. } => {
                let val = self.eval_expr(value)?;
                self.env.define(name.clone(), val);
                self.env
                    .define(format!("__const_{name}"), Value::Bool(true));
                self.declared_const = true;
                Ok(Value::Nil)
            }
            Stmt::Fn { .. } => self.declare_function(stmt),
            Stmt::Assign { name, value } => {
                // Only look for a const marker if the program declared one.
                // The probe allocates a String and then walks every scope to
                // the global one to find nothing, on every assignment in every
                // loop — and the overwhelming majority of programs declare no
                // consts at all.
                if self.declared_const && self.env.has(&format!("__const_{name}")) {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!("cannot reassign const binding '{name}'"),
                        Some(stmt.span),
                    ));
                }
                // `xs = push(xs, item)` is how every example builds a list, and
                // it was quadratic: evaluating the argument `xs` left the list
                // with two owners — the binding and the argument — so push had
                // to copy all of it to append one element. Handing push the only
                // reference makes the append amortised constant instead.
                //
                // The item is evaluated first, so an error in it cannot leave
                // the binding holding the Nil put there while the list is out.
                if let Some(item_expr) = self_appending_push(name, value) {
                    let item = self.eval_expr(item_expr)?;
                    if let Some(slot) = self.env.get_mut(name) {
                        if matches!(slot, Value::List(_)) {
                            let taken = std::mem::replace(slot, Value::Nil);
                            let pushed = call_builtin("push", vec![taken, item])?;
                            self.env.set(name, pushed, Some(stmt.span))?;
                            return Ok(Value::Nil);
                        }
                        // Not a list after all — fall through to the ordinary
                        // path so push reports the type error it always would.
                    }
                    let val = call_builtin(
                        "push",
                        vec![self.env.get(name, Some(stmt.span))?.clone(), item],
                    )?;
                    self.env.set(name, val, Some(stmt.span))?;
                    return Ok(Value::Nil);
                }
                // `xs = xs + [item]` is the other common way to grow a list in
                // a loop, and it was quadratic for the same reason push was:
                // the sum is a new list holding a copy of everything so far,
                // about 500 times slower than push at 20,000 items. The left
                // side is still read first (a second reference to the list,
                // not a copy); once the right side is evaluated, and if the
                // binding still holds that same list, the reference is dropped
                // and the list grown in place. Any other value takes the
                // ordinary path below.
                if let Some(rhs_expr) = self_appending_add(name, value) {
                    if let Some(Value::List(before)) = self.env.lookup(name) {
                        let before = std::sync::Arc::clone(before);
                        let rhs = self.eval_expr(rhs_expr)?;
                        if let Value::List(more) = &rhs {
                            if let Some(Value::List(items)) = self.env.get_mut(name) {
                                if std::sync::Arc::ptr_eq(items, &before) {
                                    drop(before);
                                    bl_core::memory::ensure(
                                        (items.len() + more.len())
                                            .saturating_mul(std::mem::size_of::<Value>()),
                                        "the joined list",
                                    )?;
                                    std::sync::Arc::make_mut(items).extend(more.iter().cloned());
                                    return Ok(Value::Nil);
                                }
                            }
                        }
                        let val = self.eval_binary(
                            BinaryOp::Add,
                            &Value::List(before),
                            &rhs,
                            value.span,
                        )?;
                        self.env.set(name, val, Some(stmt.span))?;
                        return Ok(Value::Nil);
                    }
                }

                let val = self.eval_expr(value)?;
                self.env.set(name, val, Some(stmt.span))?;
                Ok(Value::Nil)
            }
            Stmt::IndexAssign { name, index, value } => {
                self.exec_index_assign_stmt(stmt, name, index, value)
            }
            Stmt::Expr(expr) => self.eval_expr(expr),
            Stmt::Return(value) => {
                let val = match value {
                    Some(expr) => self.eval_expr(expr)?,
                    None => Value::Nil,
                };
                Err(BioLangError::return_val(val, Some(stmt.span)))
            }
            Stmt::For {
                pattern,
                iter,
                when_guard,
                body,
                else_body,
            } => self.exec_for_stmt(pattern, iter, when_guard, body, else_body),
            Stmt::While { condition, body } => {
                let mut last = Value::Nil;
                loop {
                    // A body with no statements never reaches exec_stmt's check.
                    crate::interrupt::check()?;
                    let cond = self.eval_expr(condition)?;
                    if !cond.is_truthy() {
                        break;
                    }
                    let prev = self.env.push_scope();
                    match self.exec_block(body) {
                        Ok(val) => last = val,
                        Err(e) if e.kind == ErrorKind::Break => {
                            self.env.pop_scope(prev);
                            break;
                        }
                        Err(e) if e.kind == ErrorKind::Continue => {
                            self.env.pop_scope(prev);
                            continue;
                        }
                        Err(e) if e.kind == ErrorKind::Return => {
                            self.env.pop_scope(prev);
                            return Err(e);
                        }
                        Err(e) => {
                            self.env.pop_scope(prev);
                            return Err(e);
                        }
                    }
                    self.env.pop_scope(prev);
                }
                Ok(last)
            }
            Stmt::Break => Err(BioLangError::new(
                ErrorKind::Break,
                "break",
                Some(stmt.span),
            )),
            Stmt::Continue => Err(BioLangError::new(
                ErrorKind::Continue,
                "continue",
                Some(stmt.span),
            )),
            Stmt::DestructLet { pattern, value } => self.exec_destruct_let_stmt(pattern, value),
            Stmt::Assert { condition, message } => {
                let val = self.eval_expr(condition)?;
                if !val.is_truthy() {
                    let msg = match message {
                        Some(expr) => format!("{}", self.eval_expr(expr)?),
                        None => format!("assertion failed: expression evaluated to {val}"),
                    };
                    Err(BioLangError::runtime(
                        ErrorKind::AssertionFailed,
                        msg,
                        Some(condition.span),
                    ))
                } else {
                    Ok(Value::Nil)
                }
            }
            Stmt::Pipeline { name, params, body } => {
                if params.is_empty() {
                    // No parameters: execute the pipeline immediately
                    let prev = self.env.push_scope();
                    let result = self.exec_block(body);
                    self.env.pop_scope(prev);
                    match result {
                        Ok(val) => {
                            // Also bind the pipeline name to its result
                            self.env.define(name.clone(), val.clone());
                            Ok(val)
                        }
                        Err(e) if e.kind == ErrorKind::Return => Ok(Value::Nil),
                        Err(e) => Err(BioLangError::runtime(
                            e.kind,
                            format!("in pipeline '{name}': {}", e.message),
                            e.span,
                        )),
                    }
                } else {
                    // Parameterized pipeline: define as a callable function (template)
                    let closure_env = self.env.current_scope_id();
                    let func =
                        Value::Function(std::sync::Arc::new(bl_core::value::FunctionValue {
                            name: Some(name.clone()),
                            params: params.clone(),
                            body: body.clone(),
                            closure_env: Some(closure_env),
                            doc: Some(format!("pipeline {name}")),
                            is_generator: false,
                            file: self.definition_file(),
                            decorated: self.limited(None),
                        }));
                    self.env.define(name.clone(), func);
                    Ok(Value::Nil)
                }
            }
            Stmt::Import { path, alias } => {
                let exports = self.import_exports(path, stmt.span)?;
                if let Some(alias_name) = alias {
                    self.env
                        .define(alias_name.clone(), Value::Record((exports).into()));
                } else {
                    for (name, value) in exports {
                        self.bind_imported(name, value);
                    }
                }
                Ok(Value::Nil)
            }
            Stmt::Yield(expr) => {
                let val = self.eval_expr(expr)?;
                self.may_leave(&val, Some(stmt.span))?;
                // Lazy generator: send via channel (blocks until consumer pulls)
                if let Some(ref sender) = self.yield_sender {
                    let _ = sender.send(val); // ignore error if consumer dropped
                    Ok(Value::Nil)
                } else if let Some(ref mut collector) = self.yield_collector {
                    // Legacy eager collector path
                    collector.push(val);
                    Ok(Value::Nil)
                } else {
                    Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "yield can only be used inside a generator function (fn*)",
                        Some(stmt.span),
                    ))
                }
            }
            Stmt::Enum { name, variants } => {
                for variant in variants {
                    if variant.fields.is_empty() {
                        // Unit variant — register as a value
                        self.env.define(
                            variant.name.clone(),
                            Value::EnumValue(std::sync::Arc::new(bl_core::value::EnumInstance {
                                enum_name: name.clone(),
                                variant: variant.name.clone(),
                                fields: Vec::new(),
                            })),
                        );
                    } else {
                        // Tuple variant — register as a constructor function
                        let enum_name = name.clone();
                        let variant_name = variant.name.clone();
                        let field_count = variant.fields.len();
                        let params: Vec<Param> = variant
                            .fields
                            .iter()
                            .map(|f| Param {
                                name: f.clone(),
                                type_ann: None,
                                default: None,
                                rest: false,
                            })
                            .collect();
                        // Build body that returns an EnumValue record
                        let body_stmts: Vec<Spanned<Stmt>> = Vec::new();
                        let closure_env = self.env.current_scope_id();
                        // Store as a native-like tagged function
                        // We'll use a special naming convention for enum constructors
                        self.env.define(
                            variant_name.clone(),
                            Value::Function(std::sync::Arc::new(bl_core::value::FunctionValue {
                                name: Some(format!("{}::{}", enum_name, variant_name)),
                                params,
                                body: body_stmts,
                                closure_env: Some(closure_env),
                                doc: None,
                                is_generator: false,
                                file: self.definition_file(),
                                decorated: self.limited(None),
                            })),
                        );
                        // Store metadata for the call handler
                        self.env.define(
                            format!("__enum_ctor_{}_{}", enum_name, variant_name),
                            Value::Record({
                                let mut m = RecordMap::new();
                                m.insert("enum_name".to_string(), Value::Str(enum_name.clone()));
                                m.insert("variant".to_string(), Value::Str(variant_name.clone()));
                                m.insert("field_count".to_string(), Value::Int(field_count as i64));
                                (m).into()
                            }),
                        );
                    }
                }
                Ok(Value::Nil)
            }
            Stmt::Struct { name, fields } => {
                // Store struct metadata
                let mut field_meta = Vec::new();
                for f in fields {
                    let mut meta = RecordMap::new();
                    meta.insert("name".to_string(), Value::Str(f.name.clone()));
                    meta.insert("has_default".to_string(), Value::Bool(f.default.is_some()));
                    if let Some(ref default_expr) = f.default {
                        let default_val = self.eval_expr(default_expr)?;
                        meta.insert("default".to_string(), default_val);
                    }
                    field_meta.push(Value::Record((meta).into()));
                }
                let mut struct_meta = RecordMap::new();
                struct_meta.insert("__type".to_string(), Value::Str("struct_def".to_string()));
                struct_meta.insert("name".to_string(), Value::Str(name.clone()));
                struct_meta.insert("fields".to_string(), Value::List((field_meta).into()));
                self.env.define(
                    format!("__struct_{name}"),
                    Value::Record((struct_meta).into()),
                );

                // Register constructor function
                let _struct_name = name.clone();
                let struct_fields = fields.clone();
                let params: Vec<Param> = struct_fields
                    .iter()
                    .map(|f| Param {
                        name: f.name.clone(),
                        type_ann: f.type_ann.clone(),
                        default: f.default.clone(),
                        rest: false,
                    })
                    .collect();
                let closure_env = self.env.current_scope_id();
                self.env.define(
                    name.clone(),
                    Value::Function(std::sync::Arc::new(bl_core::value::FunctionValue {
                        name: Some(name.clone()),
                        params,
                        body: Vec::new(), // sentinel: empty body means struct constructor
                        closure_env: Some(closure_env),
                        doc: None,
                        is_generator: false,
                        file: self.definition_file(),
                        decorated: self.limited(None),
                    })),
                );
                // Mark as struct constructor
                self.env
                    .define(format!("__struct_ctor_{name}"), Value::Bool(true));
                Ok(Value::Nil)
            }
            Stmt::Trait { name, methods } => {
                // Every method the trait names, and the default bodies of
                // those that have one, as functions closing over this scope.
                let closure_env = self.env.current_scope_id();
                let method_names: Vec<Value> =
                    methods.iter().map(|m| Value::Str(m.name.clone())).collect();
                let mut defaults = RecordMap::new();
                for method in methods {
                    if let Some(body) = &method.body {
                        defaults.insert(
                            method.name.clone(),
                            Value::Function(std::sync::Arc::new(bl_core::value::FunctionValue {
                                name: Some(method.name.clone()),
                                params: method.params.clone(),
                                body: body.clone(),
                                closure_env: Some(closure_env),
                                doc: None,
                                is_generator: false,
                                file: self.definition_file(),
                                decorated: self.limited(None),
                            })),
                        );
                    }
                }
                let mut meta = RecordMap::new();
                meta.insert("__type".to_string(), Value::Str("trait_def".to_string()));
                meta.insert("name".to_string(), Value::Str(name.clone()));
                meta.insert("methods".to_string(), Value::List((method_names).into()));
                meta.insert("defaults".to_string(), Value::Record(defaults.into()));
                self.env
                    .define(format!("__trait_{name}"), Value::Record((meta).into()));
                Ok(Value::Nil)
            }
            Stmt::Impl {
                type_name,
                trait_name,
                methods,
            } => {
                // The trait first, so that an impl of one that does not exist
                // defines nothing.
                let trait_meta = match trait_name {
                    Some(trait_n) => match self.env.lookup(&format!("__trait_{trait_n}")) {
                        Some(Value::Record(meta)) => Some((trait_n, meta.clone())),
                        _ => {
                            return Err(BioLangError::name_error(
                                format!(
                                    "impl {trait_n} for {type_name}: no trait named '{trait_n}' is declared"
                                ),
                                Some(stmt.span),
                            ))
                        }
                    },
                    None => None,
                };
                let mut defined = Vec::new();
                for method_stmt in methods {
                    if let Stmt::Fn {
                        name: method_name,
                        params,
                        body,
                        doc,
                        is_generator,
                        ..
                    } = &method_stmt.node
                    {
                        let closure_env = self.env.current_scope_id();
                        let func =
                            Value::Function(std::sync::Arc::new(bl_core::value::FunctionValue {
                                name: Some(method_name.clone()),
                                params: params.clone(),
                                body: body.clone(),
                                closure_env: Some(closure_env),
                                doc: doc.clone(),
                                is_generator: *is_generator,
                                file: self.definition_file(),
                                decorated: self.limited(None),
                            }));
                        self.env
                            .define(format!("__impl_{type_name}_{method_name}"), func);
                        defined.push(method_name.clone());
                    }
                }
                // Every method of the trait must now be defined for the type:
                // by this impl, or by the trait's default body.
                if let Some((trait_n, meta)) = trait_meta {
                    let defaults = match meta.get("defaults") {
                        Some(Value::Record(defaults)) => Some(defaults.clone()),
                        _ => None,
                    };
                    if let Some(Value::List(required)) = meta.get("methods") {
                        for req in required.iter() {
                            let Value::Str(method_name) = req else {
                                continue;
                            };
                            if defined.contains(method_name) {
                                continue;
                            }
                            let default = defaults
                                .as_ref()
                                .and_then(|defaults| defaults.get(method_name).cloned());
                            match default {
                                Some(func) => self
                                    .env
                                    .define(format!("__impl_{type_name}_{method_name}"), func),
                                None => {
                                    return Err(BioLangError::runtime(
                                        ErrorKind::TypeError,
                                        format!("impl {trait_n} for {type_name}: missing required method '{method_name}'"),
                                        Some(stmt.span),
                                    ))
                                }
                            }
                        }
                    }
                }
                Ok(Value::Nil)
            }
            Stmt::With { expr, body } => {
                let ctx = self.eval_expr(expr)?;
                let prev = self.env.push_scope();
                if let Value::Record(ref map) | Value::Map(ref map) = ctx {
                    for (k, v) in map.iter() {
                        self.env.define(k.clone(), v.clone());
                    }
                }
                let result = self.exec_block(body);
                self.env.pop_scope(prev);
                result.map(|_| Value::Nil)
            }
            Stmt::Unless { condition, body } => {
                let cond = self.eval_expr(condition)?;
                if !cond.is_truthy() {
                    let prev = self.env.push_scope();
                    let result = self.exec_block(body);
                    self.env.pop_scope(prev);
                    result
                } else {
                    Ok(Value::Nil)
                }
            }
            Stmt::Guard {
                condition,
                else_body,
            } => {
                let cond = self.eval_expr(condition)?;
                if !cond.is_truthy() {
                    let prev = self.env.push_scope();
                    let result = self.exec_block(else_body);
                    self.env.pop_scope(prev);
                    result
                } else {
                    Ok(Value::Nil)
                }
            }
            Stmt::Defer(expr) => {
                // Registered now, run when the enclosing block exits: see
                // `exec_block` and `run_defers`.
                self.defers.push(expr.clone());
                Ok(Value::Nil)
            }
            Stmt::ParallelFor {
                pattern,
                iter,
                body,
            } => {
                // In the tree-walking interpreter, parallel for runs sequentially.
                // A future bytecode/JIT backend can parallelize this.
                let iterable = self.eval_expr(iter)?;
                let items = self.value_to_iter(&iterable, iter.span)?;

                let mut last = Value::Nil;
                for item in items {
                    let prev = self.env.push_scope();
                    self.bind_for_pattern(pattern, item);
                    match self.exec_block(body) {
                        Ok(val) => last = val,
                        Err(e) if e.kind == ErrorKind::Break => {
                            self.env.pop_scope(prev);
                            break;
                        }
                        Err(e) if e.kind == ErrorKind::Continue => {
                            self.env.pop_scope(prev);
                            continue;
                        }
                        Err(e) => {
                            self.env.pop_scope(prev);
                            return Err(e);
                        }
                    }
                    self.env.pop_scope(prev);
                }
                Ok(last)
            }
            Stmt::Stage { name, expr } => {
                // Inside a pipeline block, stages just evaluate their expression
                let val = self.eval_expr(expr)?;
                // Store the stage result with its name for provenance
                self.env.define(format!("__stage_{name}"), val.clone());
                // And bind the plain name, which is the whole point of naming a
                // stage: `stage filtered -> data |> filter(...)` has to be able
                // to see the `data` stage above it. Only the prefixed name was
                // bound, so every multi-stage pipeline — the entire documented
                // feature — failed with "undefined variable" on its second stage.
                self.env.define(name.clone(), val.clone());
                Ok(val)
            }
            Stmt::NilAssign { name, value } => {
                // `name ?= expr` — only assign if name is nil or undefined
                let current = self.env.lookup(name).cloned().unwrap_or(Value::Nil);
                if current == Value::Nil {
                    let val = self.eval_expr(value)?;
                    if self.env.has(name) {
                        self.env.set(name, val, Some(stmt.span))?;
                    } else {
                        self.env.define(name.clone(), val);
                    }
                }
                Ok(Value::Nil)
            }
            Stmt::TypeAlias { name, target } => {
                // Store type alias as a string mapping for documentation/reflection
                self.env.define(
                    format!("__type_alias_{name}"),
                    Value::Str(target.name.clone()),
                );
                Ok(Value::Nil)
            }
            Stmt::FromImport { path, names } => {
                // `from "module" import name1, name2` binds those names and no
                // others. The module is loaded (once, and cached) exactly as
                // `import` loads it; it used to be imported whole first, which
                // put every other name it defines in scope as well.
                let exports = self.import_exports(path, stmt.span)?;
                for name in names {
                    if !exports.contains_key(name) {
                        return Err(BioLangError::import_error(
                            format!("name '{name}' not found in module '{path}'"),
                            Some(stmt.span),
                        ));
                    }
                }
                for name in names {
                    self.bind_imported(name.clone(), exports[name].clone());
                    // What the declaration of `name` recorded beside it: that
                    // it is a struct or a trait, or a const.
                    for prefix in NAME_MARKER_PREFIXES {
                        let marker = format!("{prefix}{name}");
                        if let Some(value) = exports.get(&marker) {
                            self.bind_imported(marker, value.clone());
                        }
                    }
                }
                // Methods belong to a type, not to a name: a value of a type
                // the module defines finds its methods whichever names were
                // imported, as it would if they had all been.
                for (key, value) in exports.iter() {
                    if key.starts_with("__impl_") {
                        self.bind_imported(key.clone(), value.clone());
                    }
                }
                Ok(Value::Nil)
            }
        }
    }

    /// Bind a name an import brings in. A const arriving this way has to
    /// switch on the check for it, as declaring it here would have.
    fn bind_imported(&mut self, name: String, value: Value) {
        if name.starts_with("__const_") {
            self.declared_const = true;
        }
        // A plugin operation named like a builtin replaces it for the rest of
        // the script, which went unnoticed: `consensus` stopped being the
        // builtin after `import "some-plugin"`.
        if let Value::PluginFunction(plugin) = &value {
            if matches!(
                self.env.lookup(&name),
                Some(Value::NativeFunction { name: builtin, .. }) if *builtin == name
            ) {
                bl_core::warnings::warn_once(&format!(
                    "plugin '{}' defines '{name}', which replaces the builtin '{name}' in this script; import it with `as` to keep both",
                    plugin.plugin_name
                ));
            }
        }
        self.env.define(name, value);
    }

    /// The names a module defines, for `import` and `from ... import`:
    /// loaded on first use and cached after that. A module supplied by the
    /// host, one on disk, a bundled fallback and a plugin are tried in turn.
    fn import_exports(&mut self, path: &str, span: bl_core::span::Span) -> Result<RecordMap> {
        #[cfg(feature = "native")]
        {
            let virtual_key = path.replace('\\', "/");
            if self.virtual_modules.contains_key(&virtual_key) {
                return self.load_virtual_module(path, Some(span));
            }
            match self.resolve_module_path(path, Some(span)) {
                Ok(resolved) if !apis_copy_is_older(&virtual_key, &resolved) => {
                    self.load_module(&resolved, Some(span))
                }
                _ if self.fallback_source(&virtual_key).is_some() => {
                    // From here on the module is an ordinary virtual one, so
                    // `from ... import` and repeated imports find it the same
                    // way.
                    let source = self.fallback_source(&virtual_key).expect("just checked");
                    self.virtual_modules.insert(virtual_key.clone(), source);
                    self.load_virtual_module(path, Some(span))
                }
                // An older copy, but none compiled in to use instead.
                Ok(resolved) => self.load_module(&resolved, Some(span)),
                Err(_) => {
                    // Fall back to plugin resolution.
                    let exports = crate::plugins::load_plugin(path)?;
                    if exports.is_empty() {
                        return Err(BioLangError::import_error(
                            format!("module or plugin '{path}' not found"),
                            Some(span),
                        ));
                    }
                    Ok(exports)
                }
            }
        }
        #[cfg(not(feature = "native"))]
        {
            // No files here: a module the host registered, or else a file of
            // the `apis` package compiled in (with the `apis` feature), so
            // `ncbi_gene` is auto-loaded in a browser build too.
            let virtual_key = path.replace('\\', "/");
            if !self.virtual_modules.contains_key(&virtual_key) {
                if let Some(source) = self.fallback_source(&virtual_key) {
                    self.virtual_modules.insert(virtual_key, source);
                }
            }
            self.load_virtual_module(path, Some(span))
        }
    }

    /// Bind a for-loop pattern to a value in the current scope.
    fn bind_for_pattern(&mut self, pattern: &ForPattern, item: Value) {
        match pattern {
            ForPattern::Single(var) => {
                self.env.define(var.clone(), item);
            }
            ForPattern::ListDestr(names) => {
                if let Value::List(ref elems) = item {
                    for (i, name) in names.iter().enumerate() {
                        self.env
                            .define(name.clone(), elems.get(i).cloned().unwrap_or(Value::Nil));
                    }
                } else if let Value::Tuple(ref elems) = item {
                    for (i, name) in names.iter().enumerate() {
                        self.env
                            .define(name.clone(), elems.get(i).cloned().unwrap_or(Value::Nil));
                    }
                } else {
                    self.env.define(names[0].clone(), item);
                }
            }
            ForPattern::RecordDestr(names) => {
                if let Value::Record(ref map) | Value::Map(ref map) = item {
                    for name in names {
                        self.env
                            .define(name.clone(), map.get(name).cloned().unwrap_or(Value::Nil));
                    }
                } else {
                    self.env.define(names[0].clone(), item);
                }
            }
            ForPattern::TupleDestr(names) => match &item {
                Value::Tuple(elems) => {
                    for (i, name) in names.iter().enumerate() {
                        self.env
                            .define(name.clone(), elems.get(i).cloned().unwrap_or(Value::Nil));
                    }
                }
                Value::List(elems) => {
                    for (i, name) in names.iter().enumerate() {
                        self.env
                            .define(name.clone(), elems.get(i).cloned().unwrap_or(Value::Nil));
                    }
                }
                _ => {
                    self.env.define(names[0].clone(), item);
                }
            },
        }
    }

    fn exec_block(&mut self, stmts: &[Spanned<Stmt>]) -> Result<Value> {
        let deferred_before = self.defers.len();
        let mut result = Ok(Value::Nil);
        for stmt in stmts {
            match self.exec_stmt(stmt) {
                Ok(value) => result = Ok(value),
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        if self.defers.len() > deferred_before {
            result = self.run_defers(deferred_before, result);
        }
        result
    }

    /// Run the expressions `defer` registered since the stack held `from`,
    /// newest first, and settle what the block they belong to evaluates to.
    ///
    /// The semantics, which are those of Swift and Zig:
    ///
    /// - A deferred expression runs when the block it was written in exits,
    ///   however it exits: reaching its end, `return`, `break`, `continue` or
    ///   an error. A function body is a block, and so is a whole script, whose
    ///   deferred expressions run when it finishes.
    /// - It runs in that block's scope, so it sees the block's variables as
    ///   they are at exit. Its value is discarded.
    /// - Several run in reverse order of registration (last in, first out).
    /// - Every one of them runs, even after an earlier one has failed.
    /// - If the block was already failing, its error is the one raised: a
    ///   failure during cleanup must not hide the failure that caused it. The
    ///   cleanup error is attached to it as a hint instead.
    /// - If the block was not failing (a value, `return`, `break` or
    ///   `continue`), the first failing deferred expression's error is raised,
    ///   so a cleanup that did not happen is never silent.
    /// - `return`, `break` and `continue` inside a deferred expression only
    ///   end that expression; they cannot change where the block goes next.
    /// - A request to stop the run (`Interrupted`) always wins.
    fn run_defers(&mut self, from: usize, mut result: Result<Value>) -> Result<Value> {
        while self.defers.len() > from {
            let expr = self.defers.pop().expect("length checked above");
            let failure = match self.eval_expr(&expr) {
                Ok(_) => continue,
                Err(error)
                    if matches!(
                        error.kind,
                        ErrorKind::Return | ErrorKind::Break | ErrorKind::Continue
                    ) =>
                {
                    continue
                }
                Err(error) => error,
            };
            let block_failing = match &result {
                Ok(_) => false,
                Err(error) => !matches!(
                    error.kind,
                    ErrorKind::Return | ErrorKind::Break | ErrorKind::Continue
                ),
            };
            if failure.kind == ErrorKind::Interrupted {
                result = Err(failure);
            } else if block_failing {
                if let Err(original) = &mut result {
                    if original.kind != ErrorKind::Interrupted {
                        original.suggestions.push(format!(
                            "a deferred expression also failed while unwinding: {failure}"
                        ));
                    }
                }
            } else {
                result = Err(failure);
            }
        }
        result
    }

    // ── Module loading (native only) ─────────────────────────────

    /// Resolve an import path to a canonical filesystem path.
    /// Where `import "path"` would load a module from, if it is a module
    /// (rather than a plugin) that exists. Used by static checks.
    #[cfg(feature = "native")]
    pub fn resolve_import(&self, import_path: &str) -> Option<PathBuf> {
        self.resolve_module_path(import_path, None).ok()
    }

    #[cfg(feature = "native")]
    fn resolve_module_path(
        &self,
        import_path: &str,
        span: Option<bl_core::span::Span>,
    ) -> Result<PathBuf> {
        let home_dir = crate::policy::user_home();
        let biolang_dir = home_dir.as_ref().map(|h| h.join(".biolang"));

        // Handle std/ and pkg/ prefixes
        if let Some(rest) = import_path.strip_prefix("std/") {
            // Standard library: ~/.biolang/stdlib/<rest>.bl
            if let Some(ref bl_dir) = biolang_dir {
                let std_file = bl_dir.join("stdlib").join(format!("{rest}.bl"));
                if std_file.is_file() {
                    return std_file.canonicalize().map_err(|e| {
                        BioLangError::import_error(
                            format!("cannot resolve '{import_path}': {e}"),
                            span,
                        )
                    });
                }
                let std_dir = bl_dir.join("stdlib").join(rest).join("main.bl");
                if std_dir.is_file() {
                    return std_dir.canonicalize().map_err(|e| {
                        BioLangError::import_error(
                            format!("cannot resolve '{import_path}': {e}"),
                            span,
                        )
                    });
                }
            }
            return Err(BioLangError::import_error(
                format!("standard library module '{import_path}' not found"),
                span,
            ));
        }
        if let Some(rest) = import_path.strip_prefix("pkg/") {
            // Package: honor `[lib].entry`, then legacy lib.bl or <rest>.bl.
            if let Some(ref bl_dir) = biolang_dir {
                let package_dir = bl_dir.join("packages").join(rest);
                if package_dir.is_dir() {
                    match crate::package::resolve_library_entry(&package_dir) {
                        Ok(Some(entry)) => return Ok(entry),
                        Ok(None) => {}
                        Err(e) => {
                            return Err(BioLangError::import_error(
                                format!("cannot resolve '{import_path}': {e}"),
                                span,
                            ));
                        }
                    }
                }
                let pkg_lib = package_dir.join("lib.bl");
                if pkg_lib.is_file() {
                    return pkg_lib.canonicalize().map_err(|e| {
                        BioLangError::import_error(
                            format!("cannot resolve '{import_path}': {e}"),
                            span,
                        )
                    });
                }
                let pkg_file = bl_dir.join("packages").join(format!("{rest}.bl"));
                if pkg_file.is_file() {
                    return pkg_file.canonicalize().map_err(|e| {
                        BioLangError::import_error(
                            format!("cannot resolve '{import_path}': {e}"),
                            span,
                        )
                    });
                }
            }
            return Err(BioLangError::import_error(
                format!("package '{import_path}' not found"),
                span,
            ));
        }

        let mut search_dirs: Vec<PathBuf> = Vec::new();

        // 1. Relative to importing file's directory (or CWD for REPL)
        if let Some(ref file) = self.current_file {
            if let Some(parent) = file.parent() {
                search_dirs.push(parent.to_path_buf());
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            search_dirs.push(cwd);
        }

        // 1b. Any `packages/` directory at or above the importing file and the
        //     working directory.
        //
        // A package's own modules import each other by package-qualified name —
        // `singlecell/src/core` from inside `packages/singlecell` — which only
        // resolves when the directory *containing* the packages is searched.
        // Without this, only `~/.biolang/packages` counted, so a package in the
        // repository could not be imported at all: `import "singlecell"` failed
        // even when run from inside that package's own directory, and so did
        // every example shipped with it.
        let mut package_roots: Vec<PathBuf> = Vec::new();
        for start in search_dirs.clone() {
            let mut dir = Some(start.as_path());
            while let Some(current) = dir {
                let candidate = current.join("packages");
                if candidate.is_dir() && !package_roots.contains(&candidate) {
                    package_roots.push(candidate);
                }
                dir = current.parent();
            }
        }
        search_dirs.extend(package_roots);

        // 2. BIOLANG_PATH env var
        if let Ok(bp) = std::env::var("BIOLANG_PATH") {
            let sep = if cfg!(windows) { ';' } else { ':' };
            for dir in bp.split(sep) {
                let p = PathBuf::from(dir);
                if p.is_dir() {
                    search_dirs.push(p);
                }
            }
        }

        // 3. ~/.biolang/stdlib/ (fallback for unqualified imports)
        if let Some(ref bl_dir) = biolang_dir {
            let stdlib_dir = bl_dir.join("stdlib");
            if stdlib_dir.is_dir() {
                search_dirs.push(stdlib_dir);
            }
        }

        // 4. ~/.biolang/packages/
        if let Some(ref bl_dir) = biolang_dir {
            let pkg_dir = bl_dir.join("packages");
            if pkg_dir.is_dir() {
                search_dirs.push(pkg_dir);
            }
        }

        // 4b. ~/.biolang/bundled-packages/
        //
        // Where the install scripts and `bl upgrade` put the packages a
        // release ships. It is a folder of its own, after the user's, because
        // it is replaced wholesale on every upgrade: sharing
        // `~/.biolang/packages` would overwrite whatever `bl install` put
        // there under the same name.
        if let Some(ref bl_dir) = biolang_dir {
            let bundled_dir = bl_dir.join("bundled-packages");
            if bundled_dir.is_dir() {
                search_dirs.push(bundled_dir);
            }
        }

        // 5. Packages shipped alongside the executable.
        //
        // Last on purpose. A release archive carries the packages that match
        // the binary it ships with, so this is the floor that makes
        // `import "statistics"` work on a machine that has only unpacked a
        // tarball — but a package the user checked out, or installed with
        // `bl install`, is the one they chose, and has to win. Searching this
        // first would let a bundled copy silently shadow it.
        //
        // Both layouts are tried: `bl` beside `packages/`, and `bin/bl` with
        // `packages/` one level up.
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                for candidate in [exe_dir.join("packages"), exe_dir.join("../packages")] {
                    if candidate.is_dir() && !search_dirs.contains(&candidate) {
                        search_dirs.push(candidate);
                    }
                }
            }
        }

        for dir in &search_dirs {
            // Try the path exactly as written. Only `<path>.bl` was attempted
            // before, so an import that already carried the extension resolved
            // to `utils.bl.bl` and never matched — which is how every example
            // and doc comment writing `import "lib/io.bl"` was written.
            if import_path.ends_with(".bl") {
                let literal = dir.join(import_path);
                if literal.is_file() {
                    return literal.canonicalize().map_err(|e| {
                        BioLangError::import_error(
                            format!("cannot resolve '{import_path}': {e}"),
                            span,
                        )
                    });
                }
            }
            // Try <path>.bl
            let as_file = dir.join(format!("{import_path}.bl"));
            if as_file.is_file() {
                return as_file.canonicalize().map_err(|e| {
                    BioLangError::import_error(format!("cannot resolve '{import_path}': {e}"), span)
                });
            }
            // A package manifest's explicit library entrypoint takes precedence
            // over the conventional <path>/main.bl module.
            let module_dir = dir.join(import_path);
            if module_dir.is_dir() {
                match crate::package::resolve_library_entry(&module_dir) {
                    Ok(Some(entry)) => return Ok(entry),
                    Ok(None) => {}
                    Err(e) => {
                        return Err(BioLangError::import_error(
                            format!("cannot resolve '{import_path}': {e}"),
                            span,
                        ));
                    }
                }
            }
            // Try <path>/main.bl
            let as_dir = module_dir.join("main.bl");
            if as_dir.is_file() {
                return as_dir.canonicalize().map_err(|e| {
                    BioLangError::import_error(format!("cannot resolve '{import_path}': {e}"), span)
                });
            }
        }

        Err(BioLangError::import_error(
            format!("module '{import_path}' not found"),
            span,
        ))
    }

    /// Load a module from a resolved path, returning its exports.
    #[cfg(feature = "native")]
    fn load_module(
        &mut self,
        resolved: &PathBuf,
        span: Option<bl_core::span::Span>,
    ) -> Result<RecordMap> {
        // Before the cache: a module loaded while trusted must not be handed
        // to code that is confined.
        crate::policy::check_import(resolved)?;

        // Check cache
        if let Some(exports) = self.loaded_modules.get(resolved) {
            return Ok(exports.clone());
        }

        // Circular import detection
        if self.loading_modules.contains(resolved) {
            return Err(BioLangError::import_error(
                format!("circular import detected: '{}'", resolved.display()),
                span,
            ));
        }

        self.loading_modules.insert(resolved.clone());

        // Read, lex and parse. A module that fails here is no longer being
        // loaded: leaving it in `loading_modules` would report every later
        // import of it, once fixed, as circular for the rest of the session.
        let parsed = (|| -> Result<(bl_core::ast::Program, String)> {
            let source = std::fs::read_to_string(resolved).map_err(|e| {
                BioLangError::import_error(
                    format!("cannot read '{}': {e}", resolved.display()),
                    span,
                )
            })?;
            let tokens = bl_lexer::Lexer::new(&source).tokenize().map_err(|e| {
                BioLangError::import_error(
                    format!("in module '{}': {}", resolved.display(), e.message),
                    span,
                )
            })?;
            let parse_result = bl_parser::Parser::new(tokens).parse().map_err(|e| {
                BioLangError::import_error(
                    format!("in module '{}': {}", resolved.display(), e.message),
                    span,
                )
            })?;
            if let Some(first_err) = parse_result.errors.first() {
                return Err(BioLangError::import_error(
                    format!("in module '{}': {}", resolved.display(), first_err.message),
                    span,
                ));
            }
            Ok((parse_result.program, source))
        })();
        let program = match parsed {
            Ok((program, source)) => {
                self.remember_module(resolved, source);
                program
            }
            Err(error) => {
                self.loading_modules.remove(resolved);
                return Err(error);
            }
        };

        // Execute in an isolated scope, saving/restoring current_file
        let prev_file = self.current_file.take();
        let prev_trace_file = self.trace_file.take();
        self.current_file = Some(resolved.clone());

        // A package's top level runs within what its manifest declares, and
        // the functions it defines keep that limit.
        #[cfg(feature = "native")]
        let limit = match self.limit_for_module(resolved) {
            Ok(limit) => limit,
            Err(message) => {
                self.current_file = prev_file;
                self.trace_file = prev_trace_file;
                self.loading_modules.remove(resolved);
                return Err(BioLangError::import_error(message, span));
            }
        };
        #[cfg(not(feature = "native"))]
        let limit = None;
        let prev_scope = self.env.push_scope();
        let run_result = self.within_limit(limit, |me| me.run(&program));
        let exports_vec = self.env.list_current_scope_vars();
        self.env.pop_scope(prev_scope);

        self.current_file = prev_file;
        self.trace_file = prev_trace_file;
        self.loading_modules.remove(resolved);

        // Propagate runtime errors from the module
        run_result.map_err(|error| self.locate_in_module(resolved, error))?;

        // Collect exports (filter out NativeFunctions from builtins that leaked in)
        let exports: RecordMap = exports_vec
            .into_iter()
            .filter(|(_, v)| !matches!(v, Value::NativeFunction { .. }))
            .collect();

        // Cache
        self.loaded_modules
            .insert(resolved.clone(), exports.clone());

        Ok(exports)
    }

    /// Load a module registered by an embedding without consulting the
    /// filesystem. Native and WASM hosts share this path.
    fn load_virtual_module(
        &mut self,
        import_path: &str,
        span: Option<bl_core::span::Span>,
    ) -> Result<RecordMap> {
        let key = import_path.replace('\\', "/");
        let resolved = virtual_module_path(&key);
        if let Some(exports) = self.loaded_modules.get(&resolved) {
            return Ok(exports.clone());
        }
        if self.loading_modules.contains(&resolved) {
            return Err(BioLangError::import_error(
                format!("circular import detected: '{key}'"),
                span,
            ));
        }
        let source = self.virtual_modules.get(&key).cloned().ok_or_else(|| {
            BioLangError::import_error(
                format!("module '{import_path}' is not registered in this embedded interpreter"),
                span,
            )
        })?;

        self.loading_modules.insert(resolved.clone());
        self.remember_module(&resolved, source.clone());
        let result = (|| -> Result<RecordMap> {
            let tokens = bl_lexer::Lexer::new(&source).tokenize().map_err(|error| {
                BioLangError::import_error(
                    format!("in virtual module '{key}': {}", error.message),
                    span,
                )
            })?;
            let parsed = bl_parser::Parser::new(tokens).parse().map_err(|error| {
                BioLangError::import_error(
                    format!("in virtual module '{key}': {}", error.message),
                    span,
                )
            })?;
            if let Some(error) = parsed.errors.first() {
                return Err(BioLangError::import_error(
                    format!("in virtual module '{key}': {}", error.message),
                    span,
                ));
            }

            let previous_file = self.current_file.take();
            let previous_trace_file = self.trace_file.take();
            self.current_file = Some(resolved.clone());
            let previous_scope = self.env.push_scope();
            let limit = self.virtual_limit(&key);
            let run_result = self.within_limit(limit, |me| me.run(&parsed.program));
            let exports = self.env.list_current_scope_vars();
            self.env.pop_scope(previous_scope);
            self.current_file = previous_file;
            self.trace_file = previous_trace_file;
            run_result.map_err(|error| self.locate_in_module(&resolved, error))?;

            Ok(exports
                .into_iter()
                .filter(|(_, value)| !matches!(value, Value::NativeFunction { .. }))
                .collect())
        })();
        self.loading_modules.remove(&resolved);
        let exports = result?;
        self.loaded_modules.insert(resolved, exports.clone());
        Ok(exports)
    }

    #[inline(never)]
    pub fn eval_expr(&mut self, expr: &Spanned<Expr>) -> Result<Value> {
        match &expr.node {
            Expr::Nil => Ok(Value::Nil),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Int(n) => Ok(Value::Int(*n)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::DnaLit(s) => Ok(Value::DNA(bl_core::value::BioSequence {
                data: s.to_uppercase(),
            })),
            Expr::RnaLit(s) => Ok(Value::RNA(bl_core::value::BioSequence {
                data: s.to_uppercase(),
            })),
            Expr::ProteinLit(s) => Ok(Value::Protein(bl_core::value::BioSequence {
                data: s.to_uppercase(),
            })),
            Expr::QualLit(s) => {
                let scores: Vec<u8> = s.bytes().map(|b| b.saturating_sub(33)).collect();
                Ok(Value::Quality(scores))
            }
            Expr::Ident(name) => match self.env.get(name, Some(expr.span)) {
                Ok(value) => Ok(value.clone()),
                Err(error) => self.autoload_or(name, expr.span, error),
            },
            Expr::Unary { op, expr: inner } => {
                let val = self.eval_expr(inner)?;
                match op {
                    UnaryOp::Neg => match val {
                        Value::Int(n) => n
                            .checked_neg()
                            .map(Value::Int)
                            .ok_or_else(|| overflow("-", expr.span)),
                        Value::Float(f) => Ok(Value::Float(-f)),
                        other => Err(BioLangError::type_error(
                            format!("cannot negate {}", other.type_of()),
                            Some(expr.span),
                        )),
                    },
                    UnaryOp::Not => Ok(Value::Bool(!val.is_truthy())),
                }
            }
            Expr::Binary { op, left, right } => {
                let lhs = self.eval_expr(left)?;
                // Short-circuit for && and ||
                match op {
                    BinaryOp::And => {
                        if !lhs.is_truthy() {
                            return Ok(Value::Bool(false));
                        }
                        let rhs = self.eval_expr(right)?;
                        return Ok(Value::Bool(rhs.is_truthy()));
                    }
                    BinaryOp::Or => {
                        if lhs.is_truthy() {
                            return Ok(Value::Bool(true));
                        }
                        let rhs = self.eval_expr(right)?;
                        return Ok(Value::Bool(rhs.is_truthy()));
                    }
                    _ => {}
                }
                let rhs = self.eval_expr(right)?;
                self.eval_binary(*op, &lhs, &rhs, expr.span)
            }
            Expr::Pipe { left, right } => self.eval_pipe(left, right),
            Expr::PipeInto { value, name } => {
                let val = self.eval_expr(value)?;
                self.env.define(name.clone(), val.clone());
                Ok(val)
            }
            Expr::Call { callee, args } => self.eval_call(callee, args, expr.span),
            Expr::Field {
                object,
                field,
                optional,
            } => self.eval_field_expr(expr, object, field, optional),
            Expr::Index { object, index } => self.eval_index_expr(expr, object, index, false),
            Expr::Lambda { params, body } => {
                let closure_env = self.env.current_scope_id();
                Ok(Value::Function(std::sync::Arc::new(
                    bl_core::value::FunctionValue {
                        name: None,
                        params: params.clone(),
                        body: vec![Spanned::new(Stmt::Return(Some(*body.clone())), body.span)],
                        closure_env: Some(closure_env),
                        doc: None,
                        is_generator: false,
                        file: self.definition_file(),
                        decorated: self.limited(None),
                    },
                )))
            }
            Expr::Block(stmts) => {
                let prev = self.env.push_scope();
                let result = self.exec_block(stmts);
                self.env.pop_scope(prev);
                match result {
                    Ok(val) => Ok(val),
                    Err(e) if e.kind == ErrorKind::Return => {
                        // Unwrap return value from error message (hacky but works for now)
                        Err(e)
                    }
                    Err(e) => Err(e),
                }
            }
            Expr::If {
                condition,
                then_body,
                else_body,
            } => {
                let cond = self.eval_expr(condition)?;
                if cond.is_truthy() {
                    let prev = self.env.push_scope();
                    let result = self.exec_block(then_body);
                    self.env.pop_scope(prev);
                    result
                } else if let Some(else_body) = else_body {
                    let prev = self.env.push_scope();
                    let result = self.exec_block(else_body);
                    self.env.pop_scope(prev);
                    result
                } else {
                    Ok(Value::Nil)
                }
            }
            Expr::List(items) => {
                let mut values = Vec::new();
                for item in items {
                    if let Expr::Spread(inner) = &item.node {
                        let collection = self.eval_expr(inner)?;
                        values.extend(self.spread_items(&collection, item.span)?);
                    } else {
                        values.push(self.eval_expr(item)?);
                    }
                }
                Ok(Value::List((values).into()))
            }
            // The parser makes a spread only as a list item.
            Expr::Spread(_) => Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "`...` spreads a collection into a list, a record or a call's arguments",
                Some(expr.span),
            )),
            Expr::Record(entries) => {
                let mut map = RecordMap::new();
                for entry in entries {
                    match entry {
                        RecordEntry::Field(key, value) => {
                            map.insert(key.clone(), self.eval_expr(value)?);
                        }
                        RecordEntry::Spread(spread_expr) => {
                            let val = self.eval_expr(spread_expr)?;
                            match val {
                                Value::Record(spread_map) | Value::Map(spread_map) => {
                                    map.extend(
                                        spread_map.iter().map(|(k, v)| (k.clone(), v.clone())),
                                    );
                                }
                                other => {
                                    return Err(BioLangError::type_error(
                                        format!("spread requires Record, got {}", other.type_of()),
                                        Some(spread_expr.span),
                                    ));
                                }
                            }
                        }
                    }
                }
                Ok(Value::Record((map).into()))
            }
            Expr::Formula(inner) => Ok(Value::Formula(Box::new(inner.as_ref().clone()))),
            Expr::Match {
                expr: subject,
                arms,
            } => self.eval_match(subject, arms),
            _ => self.eval_rarer_expr(expr),
        }
    }

    /// Apart from `eval_expr`, as is `eval_rarer_expr`: a function that calls
    /// itself goes through `eval_expr` several times at each level, so what its
    /// frame holds decides how deep it may go. In WebAssembly, where the stack
    /// is small, all arms in one function halved that.
    #[inline(never)]
    fn eval_match(
        &mut self,
        subject: &Spanned<Expr>,
        arms: &[bl_core::ast::MatchArm],
    ) -> Result<Value> {
        let val = self.eval_expr(subject)?;
        for arm in arms {
            if self.pattern_matches(&arm.pattern.node, &val)? {
                let prev = self.env.push_scope();
                // Bind pattern variables before evaluating guard
                match &arm.pattern.node {
                    Pattern::Ident(name) => {
                        // A variant's name is a test, not a binding.
                        if self.unit_variant(name).is_none() {
                            self.env.define(name.clone(), val.clone());
                        }
                    }
                    Pattern::EnumVariant { bindings, .. } => {
                        if let Value::EnumValue(enumvalue_) = &val {
                            let bl_core::value::EnumInstance { fields, .. } = &**enumvalue_;
                            for (name, field_val) in bindings.iter().zip(fields.iter()) {
                                self.env.define(name.clone(), field_val.clone());
                            }
                        }
                    }
                    Pattern::TypePattern { binding, .. } => {
                        if let Some(name) = binding {
                            if name != "_" {
                                self.env.define(name.clone(), val.clone());
                            }
                        }
                    }
                    _ => {}
                }
                // Evaluate guard if present
                if let Some(ref guard) = arm.guard {
                    let guard_val = self.eval_expr(guard)?;
                    if !guard_val.is_truthy() {
                        self.env.pop_scope(prev);
                        continue; // guard failed, try next arm
                    }
                }
                let result = self.eval_expr(&arm.body);
                self.env.pop_scope(prev);
                return result;
            }
        }
        Ok(Value::Nil) // no arm matched
    }

    #[inline(never)]
    fn eval_rarer_expr(&mut self, expr: &Spanned<Expr>) -> Result<Value> {
        match &expr.node {
            Expr::TryCatch {
                body,
                error_var,
                catch_body,
            } => {
                let prev = self.env.push_scope();
                let result = self.exec_block(body);
                self.env.pop_scope(prev);
                match result {
                    Ok(val) => Ok(val),
                    Err(e) if e.kind == ErrorKind::Return => Err(e), // propagate return
                    Err(e) if e.kind == ErrorKind::Break => Err(e),
                    Err(e) if e.kind == ErrorKind::Continue => Err(e),
                    // A stop request is not the script's to handle.
                    Err(e) if e.kind == ErrorKind::Interrupted => Err(e),
                    Err(e) => {
                        let prev = self.env.push_scope();
                        let var_name = error_var.clone().unwrap_or_else(|| "error".to_string());
                        self.env.define(var_name, Value::Str(e.message.clone()));
                        let result = self.exec_block(catch_body);
                        self.env.pop_scope(prev);
                        result
                    }
                }
            }
            Expr::NullCoalesce { left, right } => {
                // `record.field ?? default` and `record["key"] ?? default`: a
                // field or key the record does not have counts as nil here, as
                // `?.` does, so a default can be given for an optional one.
                // Only the access directly on the left is forgiven; anywhere
                // else a missing field stays an error, which is how a
                // misspelled one gets noticed.
                let lval = match &left.node {
                    Expr::Field { object, field, .. } => {
                        self.eval_field_expr(left, object, field, &true)?
                    }
                    Expr::Index { object, index } => {
                        self.eval_index_expr(left, object, index, true)?
                    }
                    _ => self.eval_expr(left)?,
                };
                if matches!(lval, Value::Nil) {
                    self.eval_expr(right)
                } else {
                    Ok(lval)
                }
            }
            Expr::StringInterp(parts) => {
                let mut result = String::new();
                for part in parts {
                    match part {
                        StringPart::Lit(s) => result.push_str(s),
                        StringPart::Expr(e) => {
                            let val = self.eval_expr(e)?;
                            result.push_str(&format!("{val}"));
                        }
                        StringPart::Formatted(e, spec) => {
                            let val = self.eval_expr(e)?;
                            result.push_str(&format_interpolated_value(&val, spec));
                        }
                    }
                }
                Ok(Value::Str(result))
            }
            Expr::Range {
                start,
                end,
                inclusive,
            } => {
                let s = self.eval_expr(start)?;
                let e = self.eval_expr(end)?;
                match (&s, &e) {
                    (Value::Int(a), Value::Int(b)) => Ok(Value::Range {
                        start: *a,
                        end: *b,
                        inclusive: *inclusive,
                    }),
                    _ => Err(BioLangError::type_error(
                        format!(
                            "range bounds must be Int, got {} and {}",
                            s.type_of(),
                            e.type_of()
                        ),
                        Some(expr.span),
                    )),
                }
            }
            Expr::ListComp {
                expr: body_expr,
                var,
                iter,
                condition,
            } => {
                let iterable = self.eval_expr(iter)?;
                let items = self.value_to_iter(&iterable, iter.span)?;
                let mut result = Vec::new();
                for item in items {
                    let prev = self.env.push_scope();
                    self.env.define(var.clone(), item);
                    let include = if let Some(cond) = condition {
                        self.eval_expr(cond)?.is_truthy()
                    } else {
                        true
                    };
                    if include {
                        bl_core::memory::room(&mut result, "the result")?;
                        result.push(self.eval_expr(body_expr)?);
                    }
                    self.env.pop_scope(prev);
                }
                Ok(Value::List((result).into()))
            }
            Expr::Ternary {
                value,
                condition,
                else_value,
            } => {
                let cond = self.eval_expr(condition)?;
                if cond.is_truthy() {
                    self.eval_expr(value)
                } else {
                    self.eval_expr(else_value)
                }
            }
            Expr::ChainedCmp { operands, ops } => {
                // Evaluate pairwise with short-circuit
                let mut left_val = self.eval_expr(&operands[0])?;
                for (i, op) in ops.iter().enumerate() {
                    let right_val = self.eval_expr(&operands[i + 1])?;
                    let cmp_result = self.eval_binary(*op, &left_val, &right_val, expr.span)?;
                    if !cmp_result.is_truthy() {
                        return Ok(Value::Bool(false));
                    }
                    left_val = right_val;
                }
                Ok(Value::Bool(true))
            }
            Expr::MapComp {
                key,
                value,
                var,
                iter,
                condition,
            } => {
                let iterable = self.eval_expr(iter)?;
                let items = self.value_to_iter(&iterable, iter.span)?;
                let mut result = RecordMap::new();
                for item in items {
                    let prev = self.env.push_scope();
                    self.env.define(var.clone(), item);
                    let include = if let Some(cond) = condition {
                        self.eval_expr(cond)?.is_truthy()
                    } else {
                        true
                    };
                    if include {
                        let k = self.eval_expr(key)?;
                        let v = self.eval_expr(value)?;
                        let k_str = match k {
                            Value::Str(s) => s,
                            other => format!("{other}"),
                        };
                        result.insert(k_str, v);
                    }
                    self.env.pop_scope(prev);
                }
                Ok(Value::Map((result).into()))
            }
            Expr::SetLiteral(items) => {
                let mut result = Vec::new();
                for item in items {
                    let val = self.eval_expr(item)?;
                    if !result.contains(&val) {
                        bl_core::memory::room(&mut result, "the result")?;
                        result.push(val);
                    }
                }
                Ok(Value::Set(result))
            }
            Expr::Regex { pattern, flags } => Ok(Value::Regex {
                pattern: pattern.clone(),
                flags: flags.clone(),
            }),
            Expr::StructLit { name, fields } => {
                // Struct literal: evaluate fields and produce a Record
                // with a __struct field for dispatch
                let mut given = Vec::with_capacity(fields.len());
                for (key, value) in fields {
                    given.push((key.clone(), self.eval_expr(value)?));
                }
                // A declared struct checks the fields and fills in the
                // defaults, exactly as `Name(field: value)` does.
                if let Some(declared) = self.struct_fields(name) {
                    return build_struct(name, &declared, Vec::new(), given, expr.span);
                }
                let mut map = RecordMap::new();
                map.insert("__struct".to_string(), Value::Str(name.clone()));
                for (key, value) in given {
                    map.insert(key, value);
                }
                Ok(Value::Record((map).into()))
            }
            Expr::TupleLit(items) => {
                let vals: Vec<Value> = items
                    .iter()
                    .map(|e| self.eval_expr(e))
                    .collect::<Result<_>>()?;
                Ok(Value::Tuple(vals))
            }
            Expr::Await(inner) => {
                let val = self.eval_expr(inner)?;
                match val {
                    Value::Future(state) => {
                        let guard = state.lock().unwrap();
                        match &*guard {
                            bl_core::value::FutureState::Resolved(v) => Ok(v.clone()),
                            bl_core::value::FutureState::Pending {
                                params,
                                body,
                                closure_env,
                                args,
                                named,
                                limit,
                            } => {
                                let params = params.clone();
                                let body = body.clone();
                                let closure_env = *closure_env;
                                let args = args.clone();
                                let named = named.clone();
                                let limit = limit.clone();
                                drop(guard);
                                // Execute the function synchronously
                                let span = expr.span;
                                let result = self.within_limit(limit, |me| {
                                    me.call_function(
                                        None,
                                        &params,
                                        &body,
                                        &closure_env,
                                        args,
                                        named,
                                        span,
                                    )
                                })?;
                                self.resolve_future(&state, &result);
                                Ok(result)
                            }
                        }
                    }
                    // Await on non-future is identity
                    other => Ok(other),
                }
            }
            Expr::In {
                left,
                right,
                negated,
            } => {
                let lhs = self.eval_expr(left)?;
                let rhs = self.eval_expr(right)?;
                let found = match &rhs {
                    Value::List(items) => items.contains(&lhs),
                    Value::Set(items) => items.contains(&lhs),
                    Value::Str(s) => {
                        if let Value::Str(needle) = &lhs {
                            s.contains(needle.as_str())
                        } else {
                            false
                        }
                    }
                    Value::Record(map) | Value::Map(map) => {
                        if let Value::Str(key) = &lhs {
                            map.contains_key(key)
                        } else {
                            false
                        }
                    }
                    Value::Range {
                        start,
                        end,
                        inclusive,
                    } => {
                        if let Value::Int(n) = &lhs {
                            if *inclusive {
                                *n >= *start && *n <= *end
                            } else {
                                *n >= *start && *n < *end
                            }
                        } else {
                            false
                        }
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("'in' not supported for {}", rhs.type_of()),
                            Some(expr.span),
                        ));
                    }
                };
                Ok(Value::Bool(if *negated { !found } else { found }))
            }
            Expr::DoBlock { params, body } => {
                let closure_env = self.env.current_scope_id();
                Ok(Value::Function(std::sync::Arc::new(
                    bl_core::value::FunctionValue {
                        name: None,
                        params: params.clone(),
                        body: body.clone(),
                        closure_env: Some(closure_env),
                        doc: None,
                        is_generator: false,
                        file: self.definition_file(),
                        decorated: self.limited(None),
                    },
                )))
            }
            Expr::TypeCast {
                expr: inner,
                target,
            } => {
                let val = self.eval_expr(inner)?;
                self.type_cast(val, target, expr.span)
            }
            Expr::ThenPipe { left, var, right } => {
                let lhs = self.eval_expr(left)?;
                let prev = self.env.push_scope();
                self.env.define(var.clone(), lhs);
                let result = self.eval_expr(right);
                self.env.pop_scope(prev);
                result
            }
            Expr::Slice {
                object,
                start,
                end,
                step,
            } => {
                let obj = self.eval_expr(object)?;
                let start_val = match start {
                    Some(s) => {
                        if let Value::Int(n) = self.eval_expr(s)? {
                            Some(n)
                        } else {
                            return Err(BioLangError::type_error(
                                "slice index must be Int",
                                Some(expr.span),
                            ));
                        }
                    }
                    None => None,
                };
                let end_val = match end {
                    Some(e) => {
                        if let Value::Int(n) = self.eval_expr(e)? {
                            Some(n)
                        } else {
                            return Err(BioLangError::type_error(
                                "slice index must be Int",
                                Some(expr.span),
                            ));
                        }
                    }
                    None => None,
                };
                let step_val = match step {
                    Some(s) => {
                        if let Value::Int(n) = self.eval_expr(s)? {
                            Some(n)
                        } else {
                            return Err(BioLangError::type_error(
                                "slice step must be Int",
                                Some(expr.span),
                            ));
                        }
                    }
                    None => None,
                };
                self.eval_slice(obj, start_val, end_val, step_val, expr.span)
            }
            Expr::TapPipe { left, right } => {
                // `x |>> f(a)` runs `f(x, a)` the way `|>` would, and `x |>> f`
                // or `x |>> |v| ...` calls it with `x`; a call that names the
                // placeholder `_` is run as written, with `_` bound to `x`.
                // Either way the result is dropped and `x` goes on, but an
                // error stops the pipeline like any other.
                let lhs = self.eval_expr(left)?;
                let prev = self.env.push_scope();
                self.env.define("_".to_string(), lhs.clone());
                let result = if mentions_placeholder(right) {
                    self.eval_expr(right)
                } else {
                    self.apply_pipe(lhs.clone(), right)
                };
                self.env.pop_scope(prev);
                result?;
                Ok(lhs)
            }
            Expr::Given { arms, otherwise } => {
                for (condition, body) in arms {
                    let cond = self.eval_expr(condition)?;
                    if cond.is_truthy() {
                        return self.eval_expr(body);
                    }
                }
                if let Some(default) = otherwise {
                    self.eval_expr(default)
                } else {
                    Ok(Value::Nil)
                }
            }
            Expr::Retry { count, delay, body } => {
                let max = match self.eval_expr(count)? {
                    Value::Int(n) => n,
                    _ => {
                        return Err(BioLangError::type_error(
                            "retry count must be Int",
                            Some(expr.span),
                        ))
                    }
                };
                let delay_ms = if let Some(d) = delay {
                    match self.eval_expr(d)? {
                        Value::Int(n) => n as u64,
                        Value::Float(f) => f as u64,
                        _ => 0,
                    }
                } else {
                    0
                };
                let mut last_err = None;
                for attempt in 0..max {
                    match self.exec_block(body) {
                        Ok(val) => return Ok(val),
                        Err(e) if e.kind == ErrorKind::Return => return Err(e),
                        // Retrying a stopped run would be the opposite of stopping.
                        Err(e) if e.kind == ErrorKind::Interrupted => return Err(e),
                        Err(e) => {
                            last_err = Some(e);
                            if attempt < max - 1 && delay_ms > 0 {
                                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                            }
                        }
                    }
                }
                Err(last_err.unwrap_or_else(|| {
                    BioLangError::runtime(
                        ErrorKind::TypeError,
                        "retry exhausted all attempts",
                        Some(expr.span),
                    )
                }))
            } // RecordSpread is now handled by the unified Expr::Record with RecordEntry::Spread
            _ => unreachable!("eval_expr() handles the other expressions"),
        }
    }

    /// Evaluate a slice operation on a list, string, or DNA sequence.
    fn eval_slice(
        &self,
        obj: Value,
        start: Option<i64>,
        end: Option<i64>,
        step: Option<i64>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let step = step.unwrap_or(1);
        if step == 0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "slice step cannot be zero",
                Some(span),
            ));
        }

        match obj {
            Value::List(ref items) => {
                let len = items.len() as i64;
                let s = resolve_slice_index(start.unwrap_or(0), len);
                let e = resolve_slice_index(end.unwrap_or(len), len);
                let result: Vec<Value> = if step > 0 {
                    (s..e)
                        .step_by(step as usize)
                        .filter_map(|i| items.get(i as usize).cloned())
                        .collect()
                } else {
                    let mut indices = Vec::new();
                    let mut i = if start.is_none() { len - 1 } else { s };
                    let stop = if end.is_none() { -1 } else { e };
                    while i > stop {
                        indices.push(i);
                        i += step;
                    }
                    indices
                        .into_iter()
                        .filter_map(|i| items.get(i as usize).cloned())
                        .collect()
                };
                Ok(Value::List((result).into()))
            }
            Value::Str(ref s) => {
                let chars: Vec<char> = s.chars().collect();
                let len = chars.len() as i64;
                let st = resolve_slice_index(start.unwrap_or(0), len);
                let en = resolve_slice_index(end.unwrap_or(len), len);
                let result: String = if step > 0 {
                    (st..en)
                        .step_by(step as usize)
                        .filter_map(|i| chars.get(i as usize))
                        .collect()
                } else {
                    let mut indices = Vec::new();
                    let mut i = if start.is_none() { len - 1 } else { st };
                    let stop = if end.is_none() { -1 } else { en };
                    while i > stop {
                        indices.push(i);
                        i += step;
                    }
                    indices
                        .into_iter()
                        .filter_map(|i| chars.get(i as usize))
                        .collect()
                };
                Ok(Value::Str(result))
            }
            Value::DNA(ref bio) => {
                let chars: Vec<char> = bio.data.chars().collect();
                let len = chars.len() as i64;
                let st = resolve_slice_index(start.unwrap_or(0), len);
                let en = resolve_slice_index(end.unwrap_or(len), len);
                let result: String = if step > 0 {
                    (st..en)
                        .step_by(step as usize)
                        .filter_map(|i| chars.get(i as usize))
                        .collect()
                } else {
                    let mut indices = Vec::new();
                    let mut i = if start.is_none() { len - 1 } else { st };
                    let stop = if end.is_none() { -1 } else { en };
                    while i > stop {
                        indices.push(i);
                        i += step;
                    }
                    indices
                        .into_iter()
                        .filter_map(|i| chars.get(i as usize))
                        .collect()
                };
                Ok(Value::DNA(BioSequence { data: result }))
            }
            _ => Err(BioLangError::type_error(
                format!("cannot slice {}", obj.type_of()),
                Some(span),
            )),
        }
    }

    /// Validate function arguments against their type annotations (@validate decorator).
    fn validate_args(
        &self,
        fn_name: &str,
        params: &[Param],
        args: &[Value],
        span: bl_core::span::Span,
    ) -> Result<()> {
        for (i, param) in params.iter().enumerate() {
            if let Some(ref type_ann) = param.type_ann {
                if let Some(arg) = args.get(i) {
                    let actual_type = format!("{}", arg.type_of());
                    if actual_type != type_ann.name
                        && !(type_ann.name == "Num"
                            && matches!(arg, Value::Int(_) | Value::Float(_)))
                    {
                        return Err(BioLangError::runtime(
                            ErrorKind::TypeError,
                            format!(
                                "@validate: {fn_name}() parameter '{}' expected {}, got {}",
                                param.name, type_ann.name, actual_type
                            ),
                            Some(span),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Cast/narrow a value to a target type.
    fn type_cast(&self, val: Value, target: &str, span: bl_core::span::Span) -> Result<Value> {
        match target {
            "Int" => match &val {
                Value::Int(_) => Ok(val),
                Value::Float(f) => Ok(Value::Int(*f as i64)),
                Value::Str(s) => s.parse::<i64>().map(Value::Int).map_err(|_| {
                    BioLangError::type_error(format!("cannot cast '{s}' to Int"), Some(span))
                }),
                Value::Bool(b) => Ok(Value::Int(if *b { 1 } else { 0 })),
                _ => Err(BioLangError::type_error(
                    format!("cannot cast {} to Int", val.type_of()),
                    Some(span),
                )),
            },
            "Float" => match &val {
                Value::Float(_) => Ok(val),
                Value::Int(n) => Ok(Value::Float(*n as f64)),
                Value::Str(s) => s.parse::<f64>().map(Value::Float).map_err(|_| {
                    BioLangError::type_error(format!("cannot cast '{s}' to Float"), Some(span))
                }),
                _ => Err(BioLangError::type_error(
                    format!("cannot cast {} to Float", val.type_of()),
                    Some(span),
                )),
            },
            "Str" => Ok(Value::Str(format!("{val}"))),
            "Bool" => Ok(Value::Bool(val.is_truthy())),
            "DNA" => match &val {
                Value::DNA(_) => Ok(val),
                Value::Str(s) => Ok(Value::DNA(BioSequence {
                    data: s.to_uppercase(),
                })),
                Value::RNA(seq) => Ok(Value::DNA(BioSequence {
                    // Uppercase first so both 'U' and 'u' are converted.
                    data: seq.data.to_ascii_uppercase().replace('U', "T"),
                })),
                _ => Err(BioLangError::type_error(
                    format!("cannot cast {} to DNA", val.type_of()),
                    Some(span),
                )),
            },
            "RNA" => match &val {
                Value::RNA(_) => Ok(val),
                Value::Str(s) => Ok(Value::RNA(BioSequence {
                    data: s.to_uppercase(),
                })),
                Value::DNA(seq) => Ok(Value::RNA(BioSequence {
                    // Uppercase first so both 'T' and 't' are converted.
                    data: seq.data.to_ascii_uppercase().replace('T', "U"),
                })),
                _ => Err(BioLangError::type_error(
                    format!("cannot cast {} to RNA", val.type_of()),
                    Some(span),
                )),
            },
            "List" => match val {
                Value::List(_) => Ok(val),
                Value::Set(items) => Ok(Value::List((items).into())),
                Value::Tuple(items) => Ok(Value::List((items).into())),
                _ => Ok(Value::List((vec![val]).into())),
            },
            _ => {
                // Identity cast if type name matches, otherwise error
                let actual = format!("{}", val.type_of());
                if actual == target {
                    Ok(val)
                } else {
                    Err(BioLangError::type_error(
                        format!("cannot cast {actual} to {target}"),
                        Some(span),
                    ))
                }
            }
        }
    }

    /// Field access, split out of `eval_expr`.
    ///
    /// This arm and `eval_index_expr` were 274 and 203 lines inside the main
    /// expression match. Rust sizes a stack frame from the union of every arm it
    /// contains, so those two inflated `eval_expr` to 100 KB - paid on every
    /// recursive evaluation, whether or not a field was involved. That was most
    /// of the ~477 KB of stack each BioLang call consumed, and the reason
    /// recursion ran out of stack after a hundred levels.
    ///
    /// `#[inline(never)]` is load-bearing: inlining these back would undo it.
    #[inline(never)]
    #[allow(clippy::ptr_arg)]
    fn eval_field_expr(
        &mut self,
        expr: &Spanned<Expr>,
        object: &Spanned<Expr>,
        field: &String,
        optional: &bool,
    ) -> Result<Value> {
        let obj = self.eval_expr(object)?;
        // Optional chaining: nil?.field → nil
        if *optional && matches!(obj, Value::Nil) {
            return Ok(Value::Nil);
        }
        match obj {
                Value::Record(ref map) | Value::Map(ref map) => match map.get(field) {
                    Some(val) => Ok(val.clone()),
                    None => {
                        if *optional {
                            return Ok(Value::Nil);
                        }
                        // UFCS: try looking up field as a function
                        if let Some(func) = self.env.lookup(field).cloned() {
                            if matches!(func, Value::Function(_) | Value::NativeFunction { .. }) {
                                return Err(BioLangError::name_error(
                                    format!("no field '{field}' on record"),
                                    Some(expr.span),
                                ));
                            }
                        }
                        Err(BioLangError::name_error(
                            format!("no field '{field}' on record"),
                            Some(expr.span),
                        ))
                    }
                },
                Value::Table(t) => match field.as_str() {
                    "columns" => Ok(Value::List(
                        t.columns.iter().map(|c| Value::Str(c.clone())).collect::<Vec<_>>().into(),
                    )),
                    "num_rows" => Ok(Value::Int(t.num_rows() as i64)),
                    "num_cols" => Ok(Value::Int(t.num_cols() as i64)),
                    col_name => {
                        // Access column by name → returns column as List
                        match t.col_index(col_name) {
                            Some(ci) => Ok(Value::List(
                                t.rows.iter().map(|row| row[ci].clone()).collect::<Vec<_>>().into(),
                            )),
                            None => Err(BioLangError::name_error(
                                format!("no column '{col_name}' on Table"),
                                Some(expr.span),
                            )),
                        }
                    }
                },
                Value::Interval(iv) => match field.as_str() {
                    "chrom" => Ok(Value::Str(iv.chrom.clone())),
                    "start" => Ok(Value::Int(iv.start)),
                    "end" => Ok(Value::Int(iv.end)),
                    "strand" => Ok(Value::Str(iv.strand.to_string())),
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on Interval"),
                        Some(expr.span),
                    )),
                },
                Value::Gene(gene_) => {
                    let bl_core::value::GeneValue {
                        symbol,
                        gene_id,
                        chrom,
                        start,
                        end,
                        strand,
                        biotype,
                        description,
                    } = &*gene_;
                    let (start, end) = (*start, *end);
                    match field.as_str() {
                    "symbol" => Ok(Value::Str(symbol.clone())),
                    "gene_id" => Ok(Value::Str(gene_id.clone())),
                    "chrom" => Ok(Value::Str(chrom.clone())),
                    "start" => Ok(Value::Int(start)),
                    "end" => Ok(Value::Int(end)),
                    "strand" => Ok(Value::Str(strand.clone())),
                    "biotype" => Ok(Value::Str(biotype.clone())),
                    "description" => Ok(Value::Str(description.clone())),
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on Gene"),
                        Some(expr.span),
                    )),
                } },
                Value::Variant(variant_) => {
                    let bl_core::value::VariantValue {
                        chrom,
                        pos,
                        id,
                        ref_allele,
                        alt_allele,
                        quality,
                        filter,
                        info,
                        genotype,
                    } = &*variant_;
                    let (pos, quality) = (*pos, *quality);
                    match field.as_str() {
                    "chrom" => Ok(Value::Str(chrom.clone())),
                    "pos" => Ok(Value::Int(pos)),
                    "id" => Ok(Value::Str(id.clone())),
                    "ref_allele" | "ref" => Ok(Value::Str(ref_allele.clone())),
                    "alt_allele" | "alt" => Ok(Value::Str(alt_allele.clone())),
                    "quality" | "qual" => Ok(match quality {
                        Some(q) => Value::Float(q),
                        None => Value::Nil,
                    }),
                    "filter" => Ok(Value::Str(filter.clone())),
                    "genotype" | "gt" if genotype.is_empty() => Ok(Value::Nil),
                    "genotype" | "gt" => Ok(Value::Str(genotype.clone())),
                    "info" => {
                        // Lazy INFO parsing: if _raw key present, parse it now
                        if info.len() == 1 {
                            if let Some(Value::Str(raw)) = info.get("_raw") {
                                if raw == "." || raw.is_empty() {
                                    return Ok(Value::Record(RecordMap::new().into()));
                                }
                                let mut map = RecordMap::new();
                                for part in raw.split(';') {
                                    if part.is_empty() { continue; }
                                    if let Some((key, val)) = part.split_once('=') {
                                        if val.contains(',') {
                                            let items: Vec<Value> = val.split(',').map(|v| {
                                                if v == "." { Value::Nil }
                                                else if let Ok(n) = v.parse::<i64>() { Value::Int(n) }
                                                else if let Ok(f) = v.parse::<f64>() { Value::Float(f) }
                                                else { Value::Str(v.to_string()) }
                                            }).collect();
                                            map.insert(key.to_string(), Value::List((items).into()));
                                        } else if val == "." {
                                            map.insert(key.to_string(), Value::Nil);
                                        } else if let Ok(n) = val.parse::<i64>() {
                                            map.insert(key.to_string(), Value::Int(n));
                                        } else if let Ok(f) = val.parse::<f64>() {
                                            map.insert(key.to_string(), Value::Float(f));
                                        } else {
                                            map.insert(key.to_string(), Value::Str(val.to_string()));
                                        }
                                    } else {
                                        map.insert(part.to_string(), Value::Bool(true));
                                    }
                                }
                                return Ok(Value::Record((map).into()));
                            }
                        }
                        Ok(Value::Record((info.clone()).into()))
                    }
                    // Computed variant classification properties
                    "is_snp" => {
                        let first_alt = alt_allele.split(',').next().unwrap_or("");
                        Ok(Value::Bool(bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt) == bl_core::bio_core::VariantType::Snp))
                    }
                    "is_indel" => {
                        let first_alt = alt_allele.split(',').next().unwrap_or("");
                        Ok(Value::Bool(bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt) == bl_core::bio_core::VariantType::Indel))
                    }
                    "is_transition" => {
                        let first_alt = alt_allele.split(',').next().unwrap_or("");
                        let is_snp = bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt) == bl_core::bio_core::VariantType::Snp;
                        Ok(Value::Bool(is_snp && bl_core::bio_core::vcf_ops::is_transition(ref_allele, first_alt)))
                    }
                    "is_transversion" => {
                        let first_alt = alt_allele.split(',').next().unwrap_or("");
                        let is_snp = bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt) == bl_core::bio_core::VariantType::Snp;
                        Ok(Value::Bool(is_snp && !bl_core::bio_core::vcf_ops::is_transition(ref_allele, first_alt)))
                    }
                    "variant_type" => {
                        let first_alt = alt_allele.split(',').next().unwrap_or("");
                        let vt = bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt);
                        let name = match vt {
                            bl_core::bio_core::VariantType::Snp => "Snp",
                            bl_core::bio_core::VariantType::Indel => "Indel",
                            bl_core::bio_core::VariantType::Mnp => "Mnp",
                            bl_core::bio_core::VariantType::Other => "Other",
                        };
                        Ok(Value::Str(name.to_string()))
                    }
                    "alt_alleles" => {
                        Ok(Value::List(alt_allele.split(',').map(|s| Value::Str(s.to_string())).collect::<Vec<_>>().into()))
                    }
                    "is_multiallelic" => Ok(Value::Bool(alt_allele.contains(','))),
                    "is_het" | "is_hom_ref" | "is_hom_alt" => {
                        use bl_core::value::Zygosity;
                        let want = match field.as_str() {
                            "is_het" => Zygosity::Het,
                            "is_hom_ref" => Zygosity::HomRef,
                            _ => Zygosity::HomAlt,
                        };
                        Ok(Value::Bool(variant_.zygosity() == Some(want)))
                    }
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on Variant"),
                        Some(expr.span),
                    )),
                } },
                Value::Genome(genome_) => {
                    let bl_core::value::GenomeValue {
                        name,
                        species,
                        assembly,
                        chromosomes,
                    } = &*genome_;
                    match field.as_str() {
                    "name" => Ok(Value::Str(name.clone())),
                    "species" => Ok(Value::Str(species.clone())),
                    "assembly" => Ok(Value::Str(assembly.clone())),
                    "chromosomes" => {
                        let chroms = chromosomes.iter().map(|(n, l)| {
                            let mut rec = RecordMap::new();
                            rec.insert("name".to_string(), Value::Str(n.clone()));
                            rec.insert("length".to_string(), Value::Int(*l));
                            Value::Record((rec).into())
                        }).collect::<Vec<_>>().into();
                        Ok(Value::List(chroms))
                    }
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on Genome"),
                        Some(expr.span),
                    )),
                } },
                Value::Quality(ref scores) => match field.as_str() {
                    "scores" => Ok(Value::List(scores.iter().map(|s| Value::Int(*s as i64)).collect::<Vec<_>>().into())),
                    "length" => Ok(Value::Int(scores.len() as i64)),
                    "mean" => {
                        if scores.is_empty() {
                            Ok(Value::Float(0.0))
                        } else {
                            let sum: f64 = scores.iter().map(|s| *s as f64).sum();
                            Ok(Value::Float(sum / scores.len() as f64))
                        }
                    }
                    "min" => Ok(Value::Int(scores.iter().copied().min().unwrap_or(0) as i64)),
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on Quality"),
                        Some(expr.span),
                    )),
                },
                Value::AlignedRead(ref read) => match field.as_str() {
                    "qname" => Ok(Value::Str(read.qname.clone())),
                    "flag" => Ok(Value::Int(read.flag as i64)),
                    "rname" => Ok(Value::Str(read.rname.clone())),
                    "pos" => Ok(Value::Int(read.pos)),
                    "mapq" => Ok(Value::Int(read.mapq as i64)),
                    "cigar" => Ok(Value::Str(read.cigar.clone())),
                    "rnext" => Ok(Value::Str(read.rnext.clone())),
                    "pnext" => Ok(Value::Int(read.pnext)),
                    "tlen" => Ok(Value::Int(read.tlen)),
                    "seq" => Ok(Value::DNA(BioSequence { data: read.seq.clone() })),
                    "qual" => Ok(Value::Quality(bl_core::bio_core::QualityOps::from_ascii(&read.qual))),
                    // Computed properties
                    "is_paired" => Ok(Value::Bool(read.is_paired())),
                    "is_proper_pair" => Ok(Value::Bool(read.is_proper_pair())),
                    "is_unmapped" => Ok(Value::Bool(read.is_unmapped())),
                    "is_mapped" => Ok(Value::Bool(read.is_mapped())),
                    "is_reverse" => Ok(Value::Bool(read.is_reverse())),
                    "is_read1" => Ok(Value::Bool(read.is_read1())),
                    "is_read2" => Ok(Value::Bool(read.is_read2())),
                    "is_duplicate" => Ok(Value::Bool(read.is_duplicate())),
                    "is_secondary" => Ok(Value::Bool(read.is_secondary())),
                    "is_supplementary" => Ok(Value::Bool(read.is_supplementary())),
                    "is_primary" => Ok(Value::Bool(read.is_primary())),
                    "aligned_length" => Ok(Value::Int(read.aligned_length())),
                    "query_length" => Ok(Value::Int(read.query_length())),
                    "end_pos" => Ok(Value::Int(read.end_pos())),
                    "interval" => Ok(Value::Interval(read.to_interval())),
                    "is_mate_unmapped" => Ok(Value::Bool(read.is_mate_unmapped())),
                    "is_mate_reverse" => Ok(Value::Bool(read.is_mate_reverse())),
                    "is_qc_fail" => Ok(Value::Bool(read.is_qc_fail())),
                    "cigar_ops" => Ok(crate::value_fields::cigar_ops(read)),
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on AlignedRead"),
                        Some(expr.span),
                    )),
                },
                Value::Matrix(ref m) => match field.as_str() {
                    "nrow" => Ok(Value::Int(m.nrow as i64)),
                    "ncol" => Ok(Value::Int(m.ncol as i64)),
                    "shape" => Ok(Value::List((vec![Value::Int(m.nrow as i64), Value::Int(m.ncol as i64)]).into())),
                    "row_names" => Ok(m.row_names.as_ref()
                        .map(|names| Value::List(names.iter().map(|s| Value::Str(s.clone())).collect::<Vec<_>>().into()))
                        .unwrap_or(Value::Nil)),
                    "col_names" => Ok(m.col_names.as_ref()
                        .map(|names| Value::List(names.iter().map(|s| Value::Str(s.clone())).collect::<Vec<_>>().into()))
                        .unwrap_or(Value::Nil)),
                    "data" => Ok(Value::List(m.data.iter().map(|v| Value::Float(*v)).collect::<Vec<_>>().into())),
                    other => Err(BioLangError::name_error(
                        format!("no field '{other}' on Matrix (available: nrow, ncol, shape, row_names, col_names, data)"),
                        Some(expr.span),
                    )),
                },
                other => Err(BioLangError::type_error(
                    format!("cannot access field on {}", other.type_of()),
                    Some(expr.span),
                )),
            }
    }

    /// Indexing, split out of `eval_expr`. See `eval_field_expr`.
    #[inline(never)]
    fn eval_index_expr(
        &mut self,
        expr: &Spanned<Expr>,
        object: &Spanned<Expr>,
        index: &Spanned<Expr>,
        missing_key_is_nil: bool,
    ) -> Result<Value> {
        let obj = self.eval_expr(object)?;
        let idx = self.eval_expr(index)?;
        match (&obj, &idx) {
            (Value::List(list), Value::Int(i)) => index_in(*i, list.len())
                .and_then(|at| list.get(at).cloned())
                .ok_or_else(|| out_of_bounds(*i, list.len(), "", expr.span)),
            (Value::Map(map) | Value::Record(map), Value::Str(key)) if missing_key_is_nil => {
                Ok(map.get(key).cloned().unwrap_or(Value::Nil))
            }
            (Value::Map(map) | Value::Record(map), Value::Str(key)) => {
                map.get(key).cloned().ok_or_else(|| {
                    BioLangError::name_error(format!("key '{key}' not found"), Some(expr.span))
                })
            }
            (Value::Table(t), Value::Int(i)) => match index_in(*i, t.num_rows()) {
                Some(row) => Ok(Value::Record((t.row_to_record(row)).into())),
                None => Err(out_of_bounds(*i, t.num_rows(), "row ", expr.span)),
            },
            // A matrix row, counted from 0 as lists and mat_col() count.
            (Value::Matrix(m), Value::Int(i)) => match index_in(*i, m.nrow) {
                Some(row) => Ok(Value::List(
                    m.row(row)
                        .into_iter()
                        .map(Value::Float)
                        .collect::<Vec<_>>()
                        .into(),
                )),
                None => Err(out_of_bounds(*i, m.nrow, "row ", expr.span)),
            },
            (Value::Table(t), Value::Str(col_name)) => match t.col_index(col_name) {
                Some(ci) => Ok(Value::List(
                    t.rows
                        .iter()
                        .map(|row| row[ci].clone())
                        .collect::<Vec<_>>()
                        .into(),
                )),
                None => Err(BioLangError::name_error(
                    format!("no column '{col_name}' in table"),
                    Some(expr.span),
                )),
            },
            (Value::Str(s), Value::Int(i)) => {
                // Counted in characters, as the index is: a negative index
                // counted back from the byte length landed on the wrong
                // character in any string with non-ASCII text in it.
                let len = s.chars().count();
                index_in(*i, len)
                    .and_then(|at| s.chars().nth(at))
                    .map(|c| Value::Str(c.to_string()))
                    .ok_or_else(|| out_of_bounds(*i, len, "", expr.span))
            }
            // Tuple indexing
            (Value::Tuple(items), Value::Int(i)) => index_in(*i, items.len())
                .and_then(|at| items.get(at).cloned())
                .ok_or_else(|| out_of_bounds(*i, items.len(), "tuple ", expr.span)),
            // Slicing: list[start..end] or str[start..end]
            (
                Value::List(list),
                Value::Range {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let (start, end) = range_bounds(*start, *end, *inclusive, list.len());
                Ok(Value::List(
                    (list.get(start..end).unwrap_or(&[]).to_vec()).into(),
                ))
            }
            (
                Value::Str(s),
                Value::Range {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let chars: Vec<char> = s.chars().collect();
                let (start, end) = range_bounds(*start, *end, *inclusive, chars.len());
                let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
                Ok(Value::Str(slice))
            }
            (
                Value::DNA(seq),
                Value::Range {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let chars: Vec<char> = seq.data.chars().collect();
                let (start, end) = range_bounds(*start, *end, *inclusive, chars.len());
                let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
                Ok(Value::DNA(BioSequence { data: slice }))
            }
            (
                Value::RNA(seq),
                Value::Range {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let chars: Vec<char> = seq.data.chars().collect();
                let (start, end) = range_bounds(*start, *end, *inclusive, chars.len());
                let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
                Ok(Value::RNA(BioSequence { data: slice }))
            }
            (
                Value::Protein(seq),
                Value::Range {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let chars: Vec<char> = seq.data.chars().collect();
                let (start, end) = range_bounds(*start, *end, *inclusive, chars.len());
                let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
                Ok(Value::Protein(BioSequence { data: slice }))
            }
            _ => Err(BioLangError::type_error(
                format!(
                    "cannot index {} with {}{}",
                    obj.type_of(),
                    idx.type_of(),
                    idx.int_hint()
                ),
                Some(expr.span),
            )),
        }
    }

    /// Indexed assignment, split out of `exec_stmt`.
    ///
    /// Kept out of the main statement match so its locals do not enlarge every
    /// frame that match occupies. See `eval_field_expr` for the measurement.
    #[inline(never)]
    fn exec_index_assign_stmt(
        &mut self,
        stmt: &Spanned<Stmt>,
        name: &str,
        index: &Spanned<Expr>,
        value: &Spanned<Expr>,
    ) -> Result<Value> {
        let index_value = self.eval_expr(index)?;
        let new_value = self.eval_expr(value)?;
        let span = stmt.span;
        let index_span = index.span;

        // Borrowed mutably rather than read out and stored back: the
        // binding stays the container's only owner, so make_mut updates
        // in place. Cloning first gives the Arc a second owner and
        // copies the whole container on every element write.
        let target = match self.env.get_mut(name) {
            Some(value) => value,
            None => {
                // Re-run through `get` so an unbound name still reports
                // the usual error, suggestion and all.
                self.env.get(name, Some(span))?;
                unreachable!("get_mut missed a name that get resolved")
            }
        };

        match target {
                Value::List(items) => {
                    let written = match index_value {
                        Value::Int(n) => n,
                        other => {
                            return Err(BioLangError::type_error(
                                format!("list index must be Int, got {}", other.type_of()),
                                Some(index_span),
                            ))
                        }
                    };
                    // A negative index counts from the end, as it does when
                    // reading: `xs[-1] = v` replaces the last item.
                    let Some(position) = index_in(written, items.len()) else {
                        return Err(out_of_bounds(written, items.len(), "", index_span));
                    };
                    let slots = std::sync::Arc::make_mut(items);
                    slots[position] = new_value;
                }
                Value::Map(entries) => {
                    let key = match index_value {
                        Value::Str(s) => s,
                        other => format!("{other}"),
                    };
                    std::sync::Arc::make_mut(entries).insert(key, new_value);
                }
                Value::Record(entries) => {
                    let key = match index_value {
                        Value::Str(s) => s,
                        other => format!("{other}"),
                    };
                    std::sync::Arc::make_mut(entries).insert(key, new_value);
                }
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "cannot assign into {} — only lists, maps and records support indexed assignment",
                            other.type_of()
                        ),
                        Some(span),
                    ))
                }
            }
        Ok(Value::Nil)
    }

    /// The `for` loop, split out of `exec_stmt`.
    ///
    /// Kept out of the main statement match so its locals do not enlarge every
    /// frame that match occupies. See `eval_field_expr` for the measurement.
    #[inline(never)]
    fn exec_for_stmt(
        &mut self,
        pattern: &ForPattern,
        iter: &Spanned<Expr>,
        when_guard: &Option<Spanned<Expr>>,
        body: &[Spanned<Stmt>],
        else_body: &Option<Vec<Spanned<Stmt>>>,
    ) -> Result<Value> {
        let iterable = self.eval_expr(iter)?;

        // Streams are consumed lazily — one item at a time, no materialization
        if let Value::Stream(ref s) = iterable {
            if s.is_exhausted() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "stream already consumed: Stream({}) has been fully iterated.",
                        s.label
                    ),
                    Some(iter.span),
                ));
            }
            let mut last = Value::Nil;
            let mut did_break = false;
            while let Some(item) = s.next_checked()? {
                // A body with no statements never reaches exec_stmt's check.
                crate::interrupt::check()?;
                let prev = self.env.push_scope();
                self.bind_for_pattern(pattern, item);
                if let Some(guard) = when_guard {
                    let cond = self.eval_expr(guard)?;
                    if !cond.is_truthy() {
                        self.env.pop_scope(prev);
                        continue;
                    }
                }
                match self.exec_block(body) {
                    Ok(val) => last = val,
                    Err(e) if e.kind == ErrorKind::Break => {
                        self.env.pop_scope(prev);
                        did_break = true;
                        break;
                    }
                    Err(e) if e.kind == ErrorKind::Continue => {
                        self.env.pop_scope(prev);
                        continue;
                    }
                    Err(e) => {
                        self.env.pop_scope(prev);
                        return Err(e);
                    }
                }
                self.env.pop_scope(prev);
            }
            if !did_break {
                if let Some(eb) = else_body {
                    last = self.exec_block(eb)?;
                }
            }
            return Ok(last);
        }

        // A range is counted through, not built as a list first.
        let items: Box<dyn Iterator<Item = Value>> = match iterable {
            // Longer than an Int can count: a mistake, and it would never end.
            Value::Range { start, end, .. } if end > start && end.checked_sub(start).is_none() => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("the range {start}..{end} is too large to count through"),
                    Some(iter.span),
                ));
            }
            Value::Range {
                start,
                end,
                inclusive: false,
            } => Box::new((start..end).map(Value::Int)),
            Value::Range { start, end, .. } => Box::new((start..=end).map(Value::Int)),
            ref other => Box::new(self.value_to_iter(other, iter.span)?.into_iter()),
        };

        let mut last = Value::Nil;
        let mut did_break = false;
        for item in items {
            // A body with no statements never reaches exec_stmt's check.
            crate::interrupt::check()?;
            let prev = self.env.push_scope();
            self.bind_for_pattern(pattern, item);
            // Evaluate `when` guard — skip iteration if false
            if let Some(guard) = when_guard {
                let cond = self.eval_expr(guard)?;
                if !cond.is_truthy() {
                    self.env.pop_scope(prev);
                    continue;
                }
            }
            match self.exec_block(body) {
                Ok(val) => last = val,
                Err(e) if e.kind == ErrorKind::Break => {
                    self.env.pop_scope(prev);
                    did_break = true;
                    break;
                }
                Err(e) if e.kind == ErrorKind::Continue => {
                    self.env.pop_scope(prev);
                    continue;
                }
                Err(e) if e.kind == ErrorKind::Return => {
                    self.env.pop_scope(prev);
                    return Err(e);
                }
                Err(e) => {
                    self.env.pop_scope(prev);
                    return Err(e);
                }
            }
            self.env.pop_scope(prev);
        }
        // `else` body runs if loop completed without break
        if !did_break {
            if let Some(eb) = else_body {
                last = self.exec_block(eb)?;
            }
        }
        Ok(last)
    }

    /// Destructuring `let`, split out of `exec_stmt`.
    ///
    /// Kept out of the main statement match so its locals do not enlarge every
    /// frame that match occupies. See `eval_field_expr` for the measurement.
    #[inline(never)]
    fn exec_destruct_let_stmt(
        &mut self,
        pattern: &DestructPattern,
        value: &Spanned<Expr>,
    ) -> Result<Value> {
        let val = self.eval_expr(value)?;
        match pattern {
            DestructPattern::List(names) => {
                let items = match &val {
                    Value::List(items) => items.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("cannot destructure {} as list", other.type_of()),
                            Some(value.span),
                        ))
                    }
                };
                for (i, name) in names.iter().enumerate() {
                    let item = items.get(i).cloned().unwrap_or(Value::Nil);
                    self.env.define(name.clone(), item);
                }
            }
            DestructPattern::ListWithRest {
                elements,
                rest_name,
            } => {
                let items = match &val {
                    Value::List(items) => items.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("cannot destructure {} as list", other.type_of()),
                            Some(value.span),
                        ))
                    }
                };
                for (i, name) in elements.iter().enumerate() {
                    let item = items.get(i).cloned().unwrap_or(Value::Nil);
                    self.env.define(name.clone(), item);
                }
                let rest: Vec<Value> = items.iter().skip(elements.len()).cloned().collect();
                self.env
                    .define(rest_name.clone(), Value::List((rest).into()));
            }
            DestructPattern::Record(names) => {
                let map = match &val {
                    Value::Record(m) | Value::Map(m) => m.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("cannot destructure {} as record", other.type_of()),
                            Some(value.span),
                        ))
                    }
                };
                for name in names {
                    let item = map.get(name).cloned().unwrap_or(Value::Nil);
                    self.env.define(name.clone(), item);
                }
            }
            DestructPattern::RecordWithRest { fields, rest_name } => {
                let map = match &val {
                    Value::Record(m) | Value::Map(m) => m.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("cannot destructure {} as record", other.type_of()),
                            Some(value.span),
                        ))
                    }
                };
                let field_set: HashSet<&String> = fields.iter().collect();
                for name in fields {
                    let item = map.get(name).cloned().unwrap_or(Value::Nil);
                    self.env.define(name.clone(), item);
                }
                let rest: RecordMap = map
                    .iter()
                    .filter(|(k, _)| !field_set.contains(k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                self.env
                    .define(rest_name.clone(), Value::Record((rest).into()));
            }
        }
        Ok(Value::Nil)
    }
    #[inline(never)]
    fn eval_pipe(&mut self, left: &Spanned<Expr>, right: &Spanned<Expr>) -> Result<Value> {
        let lhs = self.eval_expr(left)?;
        if self.pipe_trace.is_none() {
            return self.apply_pipe(lhs, right);
        }
        let rows_in = crate::pipe_trace::PipeSize::of(&lhs);
        // Registered before it runs, so that a stage is listed ahead of the
        // stages inside it.
        let file = match &self.trace_file {
            Some(file) => Some((**file).clone()),
            None => self.current_file.clone(),
        };
        let stage = self
            .pipe_trace
            .as_mut()
            .map(|stages| crate::pipe_trace::enter(stages, right.span, file));
        let started = std::time::Instant::now();
        let result = self.apply_pipe(lhs, right);
        let elapsed = started.elapsed();
        let rows_out = result.as_ref().ok().map(crate::pipe_trace::PipeSize::of);
        if let (Some(stages), Some(stage)) = (self.pipe_trace.as_mut(), stage) {
            crate::pipe_trace::finish(stages, stage, rows_in, rows_out, elapsed);
        }
        result
    }

    /// The file a function defined now is written in: an imported module's,
    /// always, and while tracing the file being run's as well.
    fn definition_file(&self) -> Option<std::sync::Arc<PathBuf>> {
        if let Some(file) = &self.trace_file {
            return Some(file.clone());
        }
        let current = self.current_file.as_ref()?;
        if let Some((path, _)) = self.module_sources.get(current) {
            return Some(path.clone());
        }
        self.pipe_trace.as_ref()?;
        Some(std::sync::Arc::new(current.clone()))
    }

    /// Keep an imported module's text for reporting errors raised in it.
    fn remember_module(&mut self, resolved: &PathBuf, text: String) {
        // Shown relative to the working directory when it is under it.
        let shown = std::env::current_dir()
            .ok()
            .and_then(|dir| {
                resolved
                    .strip_prefix(dir.canonicalize().unwrap_or(dir))
                    .ok()
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| resolved.clone());
        let source = ModuleSource {
            path: shown.display().to_string().replace('\\', "/"),
            text,
        };
        self.module_sources.insert(
            resolved.clone(),
            (
                std::sync::Arc::new(resolved.clone()),
                std::sync::Arc::new(source),
            ),
        );
    }

    /// Settle which file `error`'s span is in, if no function it left has:
    /// the module at `path`.
    fn locate_in_module(&self, path: &PathBuf, error: BioLangError) -> BioLangError {
        self.locate(
            self.module_sources
                .get(path)
                .map(|(_, source)| source.clone()),
            error,
        )
    }

    /// Settle which file `error`'s span is in as it leaves `function`, if no
    /// function it left before has: the file `function` is written in.
    fn locate_after_call(
        &self,
        function: &bl_core::value::FunctionValue,
        error: BioLangError,
    ) -> BioLangError {
        let module = function
            .file
            .as_ref()
            .and_then(|file| self.module_sources.get(&**file))
            .map(|(_, source)| source.clone());
        self.locate(module, error)
    }

    fn locate(
        &self,
        module: Option<std::sync::Arc<ModuleSource>>,
        mut error: BioLangError,
    ) -> BioLangError {
        let control = matches!(
            error.kind,
            ErrorKind::Return | ErrorKind::Break | ErrorKind::Continue
        );
        if matches!(error.span_file, SpanFile::Unknown) && !control {
            error.span_file = match module {
                Some(module) => SpanFile::Module(module),
                None => SpanFile::Run,
            };
        }
        error
    }

    /// While tracing, what `trace_file` has to become for a call of
    /// `function`: `None` when not tracing or already there.
    ///
    /// A function with no file was written in code that has none (a string
    /// run directly, a REPL line). Called from inside a module's function it
    /// still has to leave that module, or its stages are charged to it.
    fn trace_switch(
        &self,
        function: &bl_core::value::FunctionValue,
    ) -> Option<Option<std::sync::Arc<PathBuf>>> {
        match &function.file {
            Some(file) => {
                let here = self.trace_file.as_deref().or(self.current_file.as_ref());
                (here != Some(&**file)).then(|| Some(file.clone()))
            }
            // Written in the file being run, or in code with no file: a call
            // of it from a module's function leaves that module.
            None => self.trace_file.is_some().then_some(None),
        }
    }

    /// `lhs |> right`: call the right-hand side with `lhs` as its first argument.
    fn apply_pipe(&mut self, lhs: Value, right: &Spanned<Expr>) -> Result<Value> {
        // Pipe desugaring: `a |> f(b)` → `f(a, b)`
        // Also supports: `a |> |x| expr` (lambda application)
        match &right.node {
            Expr::Call { callee, args } => {
                // `a |> f(b, ...c, d: 1)` is `f(a, b, ...c, d: 1)`: the same
                // arguments, by position, spread and by name, as the call
                // written out. Names used to be dropped here, so `d: 1` went
                // to whichever parameter came next.
                let func = self.eval_expr(callee)?;
                let (positional, named) = self.eval_args(args, Some(lhs))?;
                self.call_evaluated(&func, positional, named, right.span)
            }
            Expr::Ident(_) => {
                // `a |> f` → `f(a)`
                let func = self.eval_expr(right)?;
                self.call_value(&func, vec![lhs], right.span)
            }
            Expr::Lambda { .. } => {
                // `a |> |x| expr` → evaluate lambda with a
                let func = self.eval_expr(right)?;
                self.call_value(&func, vec![lhs], right.span)
            }
            _ => {
                // For other expressions, evaluate RHS as a function and call it
                let func = self.eval_expr(right)?;
                self.call_value(&func, vec![lhs], right.span)
            }
        }
    }

    /// Evaluate a call's arguments, in order, into the values passed by
    /// position (with `...list` expanded) and those passed by name. `first`,
    /// when given, is a value already in hand that goes before them all: the
    /// left side of a pipe, or the object of a method call.
    fn eval_args(
        &mut self,
        args: &[Arg],
        first: Option<Value>,
    ) -> Result<(Vec<Value>, Vec<(String, Value)>)> {
        let mut positional = Vec::with_capacity(args.len() + usize::from(first.is_some()));
        positional.extend(first);
        let mut named = Vec::new();
        for arg in args {
            let val = self.eval_expr(&arg.value)?;
            match &arg.name {
                Some(name) => named.push((name.clone(), val)),
                None if arg.spread => match val {
                    // Spread: ...list expands into positional args
                    Value::List(items) => positional.extend(items.iter().cloned()),
                    other => positional.push(other),
                },
                None => positional.push(val),
            }
        }
        Ok((positional, named))
    }

    /// Call `func` with arguments already evaluated. Every way of calling a
    /// value with arguments written in the source ends here, so a direct call,
    /// a pipe and a method call agree on what the arguments mean.
    fn call_evaluated(
        &mut self,
        func: &Value,
        positional: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        if let Value::Function(function) = func {
            return self.invoke_function(function, positional, named, span);
        }
        // Builtins are positional. A named argument used to be dropped
        // here, which was silent and wrong rather than loud: `round(x,
        // digits: 2)` rounded to zero digits, and `ensembl_sequence(id,
        // type: "protein")` returned genomic DNA. Whether it errored at
        // all depended on whether the remaining positional count still
        // satisfied the arity, so the same mistake was sometimes an
        // ArityError and sometimes a wrong answer. Refuse it outright.
        if let Some((arg_name, _)) = named.first() {
            let what = match func {
                Value::NativeFunction { name, .. } => format!("{name}()"),
                other => other.type_of().to_string(),
            };
            return Err(BioLangError::type_error(
                format!(
                    "{what} takes positional arguments only, but got `{arg_name}:`. Pass the value positionally instead."
                ),
                Some(span),
            ));
        }
        self.call_value(func, positional, span)
    }

    #[inline(never)]
    fn eval_call(
        &mut self,
        callee: &Spanned<Expr>,
        args: &[Arg],
        span: bl_core::span::Span,
    ) -> Result<Value> {
        // UFCS: obj.method(args) → method(obj, args)
        if let Expr::Field { object, field, .. } = &callee.node {
            let obj = self.eval_expr(object)?;
            // Try genuine field access (callable field)
            let field_val = match &obj {
                Value::Record(map) | Value::Map(map) => map.get(field).cloned(),
                _ => None,
            };
            if let Some(fv) = field_val {
                // A plugin's operations are PluginFunction values: with
                // `import "motif-finder" as mf`, `mf.find_motifs(...)` was
                // "cannot call field" while `let f = mf.find_motifs` worked.
                if matches!(
                    fv,
                    Value::Function(_) | Value::NativeFunction { .. } | Value::PluginFunction(_)
                ) {
                    // Call the field value as a function
                    let (positional, named) = self.eval_args(args, None)?;
                    return self.call_evaluated(&fv, positional, named, span);
                }
            }
            // Impl dispatch: check __impl_{Type}_{method} BEFORE UFCS global lookup
            let type_name = self.runtime_type_name(&obj);
            let impl_key = format!("__impl_{type_name}_{field}");
            if let Some(func) = self.env.lookup(&impl_key).cloned() {
                if let Value::Function(_) = &func {
                    let (positional, named) = self.eval_args(args, Some(obj))?;
                    return self.call_evaluated(&func, positional, named, span);
                }
            }
            // UFCS fallback: look up field as a function, prepend obj as first arg
            if let Some(func) = self.env.lookup(field).cloned() {
                if matches!(func, Value::Function(_) | Value::NativeFunction { .. }) {
                    let (positional, named) = self.eval_args(args, Some(obj))?;
                    return self.call_evaluated(&func, positional, named, span);
                }
            }
            return Err(BioLangError::type_error(
                format!("cannot call field '{}' on {}", field, obj.type_of()),
                Some(span),
            ));
        }

        let func = self.eval_expr(callee)?;

        // Builtins that take closures read their own arguments: `case_when`
        // evaluates only the branch it picks. They are handed the arguments as
        // written, and evaluating them here as well ran every argument twice.
        if let Value::NativeFunction { name, .. } = &func {
            if is_written_args_hof(name) && args.iter().all(|arg| arg.name.is_none()) {
                return self.call_hof(name, args, span);
            }
        }

        let (positional, named) = self.eval_args(args, None)?;
        self.call_evaluated(&func, positional, named, span)
    }

    /// Whether a value made here can go back to the interpreter this one
    /// works for. A function cannot that was made here: the variables it uses
    /// are in this copy. There its scope would be another one, which gives it
    /// a wrong value, or is its own parent and never ends the search.
    fn may_leave(&self, value: &Value, span: Option<bl_core::span::Span>) -> Result<()> {
        let (scopes, made) = self.outer;
        if self.env.closures_made() == made || !keeps_scope(value, &|scope| scope.at >= scopes) {
            return Ok(());
        }
        Err(stayed_behind(span))
    }

    /// Keeps the value of a future for whoever awaits it next. One with a
    /// function in it is worked out again there when it was made in a copy of
    /// the interpreter, as its variables are in that copy.
    fn resolve_future(&self, state: &std::sync::Mutex<bl_core::value::FutureState>, value: &Value) {
        let copy = self.outer.0 != usize::MAX;
        if !copy || !keeps_scope(value, &|_| true) {
            *state.lock().unwrap() = bl_core::value::FutureState::Resolved(value.clone());
        }
    }

    /// Whether every function in a value can be called here. One that another
    /// interpreter kept for `@once` or `@memoize` may not.
    fn can_use(&self, kept: &Kept) -> bool {
        !kept.has_function || !keeps_scope(&kept.value, &|scope| !self.env.has_scope(scope))
    }

    /// A lazy `map`, `filter`, `flat_map` or `scan` on a stream. `step` pulls
    /// the next item from the source and runs the function on it. Its error
    /// ends the stream and is kept in `failure`, so draining the stream
    /// raises the error rather than stopping short as if the data had run out.
    fn lazy_stream<F>(
        &self,
        label: &'static str,
        failure: bl_core::value::StreamFailure,
        mut step: F,
    ) -> Value
    where
        F: FnMut(&mut Interpreter) -> LazyStep + Send + 'static,
    {
        let env_snapshot = self.env.clone();
        if !lazy_steps_use_threads() {
            let iter = PulledSteps {
                interp: Interpreter::with_env(env_snapshot),
                step,
                pending: std::collections::VecDeque::new(),
                failure: failure.clone(),
                done: false,
                random: crate::stats::Random::for_other_work(),
            };
            return Value::Stream(bl_core::value::StreamValue::with_failure(
                label,
                Box::new(iter),
                failure,
            ));
        }
        let worker_failure = failure.clone();
        let (mut out, iter) = LazyOutput::channel();
        crate::inherit::spawn(move || {
            let mut interp = Interpreter::with_env(env_snapshot);
            while out.wanted() {
                match step(&mut interp).checked(&interp) {
                    LazyStep::Values(values) => {
                        for (i, value) in values.into_iter().enumerate() {
                            if (i > 0 && !out.wanted()) || !out.send(value) {
                                return;
                            }
                        }
                    }
                    LazyStep::End => break,
                    LazyStep::Fail(error) => {
                        worker_failure.report_error(error);
                        break;
                    }
                }
            }
        });
        Value::Stream(bl_core::value::StreamValue::with_failure(
            label,
            Box::new(iter),
            failure,
        ))
    }

    /// `function` of `item(0)` to `item(n - 1)`, in that order, worked out on
    /// several threads: `workers`, or as many as there are processors.
    ///
    /// A result must not depend on the computer or on the number of threads.
    /// So each item starts with the variables as they are here, whatever the
    /// function assigned to them for the item before, and has random numbers
    /// of its own. What it assigns outside itself is lost.
    #[inline(never)]
    fn side_by_side(
        &mut self,
        function: &Value,
        n: usize,
        item: impl Fn(usize) -> Value + Sync,
        workers: Option<usize>,
        span: bl_core::span::Span,
    ) -> Result<Vec<Value>> {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        thread_local! {
            /// How many threads this one may divide its work over. Set in a
            /// worker: work inside parallel work shares the processors.
            static SHARE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
        }
        /// Gives the thread its share back, also when the work panics: with
        /// one worker that is the caller's own thread.
        struct Restore(Option<usize>);
        impl Drop for Restore {
            fn drop(&mut self) {
                SHARE.with(|share| share.set(self.0));
            }
        }
        let share = SHARE.with(std::cell::Cell::get);
        let most = share.unwrap_or_else(|| {
            if cfg!(target_arch = "wasm32") {
                return 1;
            }
            std::thread::available_parallelism().map_or(4, usize::from)
        });
        let threads = match workers {
            Some(_) if cfg!(target_arch = "wasm32") => 1,
            Some(asked) => asked.min(share.unwrap_or(asked)),
            None => most,
        }
        .min(n)
        .max(1);

        let random = crate::stats::Random::for_other_work();
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let env = &self.env;
        // Takes the next item until there are none. The items are handed out
        // in order, so when one fails, every item before it is finished too
        // and the first error in the list is always the one reported.
        let work = || -> std::result::Result<Vec<(usize, Value)>, (usize, BioLangError)> {
            let _restore =
                Restore(SHARE.with(|share| share.replace(Some((most / threads).max(1)))));
            let mut interp = Interpreter::with_env(env.clone());
            interp.env.keep_outer();
            let mut results = Vec::new();
            loop {
                if failed.load(Ordering::Relaxed) {
                    break Ok(results);
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break Ok(results);
                }
                let call = || {
                    bl_core::memory::room(&mut results, "the result")?;
                    let value = interp.call_value(function, vec![item(i)], span)?;
                    interp.may_leave(&value, Some(span))?;
                    interp.env.restore_outer();
                    Ok(value)
                };
                match random.for_item(i).during(call) {
                    Ok(value) => results.push((i, value)),
                    Err(error) => {
                        failed.store(true, Ordering::Relaxed);
                        break Err((i, error));
                    }
                }
            }
        };

        let parts = if threads == 1 {
            vec![work()]
        } else {
            std::thread::scope(|scope| {
                let started: Vec<_> = (0..threads)
                    .map(|_| crate::inherit::scoped(scope, &work))
                    .collect();
                started
                    .into_iter()
                    .map(|thread| {
                        thread
                            .join()
                            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                    })
                    .collect()
            })
        };

        let mut results = bl_core::memory::list(n)?;
        results.resize(n, Value::Nil);
        let mut first: Option<(usize, BioLangError)> = None;
        for part in parts {
            match part {
                Ok(part) => part.into_iter().for_each(|(i, value)| results[i] = value),
                Err(error) if first.as_ref().is_none_or(|first| error.0 < first.0) => {
                    first = Some(error);
                }
                Err(_) => {}
            }
        }
        match first {
            Some((_, error)) => Err(error),
            None => Ok(results),
        }
    }

    /// `map`, `filter`, `flat_map` and `each` over a list or a table with a
    /// function declared `@parallel`; None for anything else, which goes on
    /// one after another.
    #[inline(never)]
    fn parallel_call(
        &mut self,
        name: &str,
        collection: &Value,
        function: &Value,
        span: bl_core::span::Span,
    ) -> Option<Result<Value>> {
        let Value::Function(declared) = function else {
            return None;
        };
        let workers = declared.decorated.as_ref()?.parallel?;
        let results = match collection {
            Value::List(items) => {
                let item = |i: usize| items[i].clone();
                self.side_by_side(function, items.len(), item, workers, span)
            }
            Value::Table(table) => {
                let item = |i: usize| Value::Record(table.row_to_record(i).into());
                self.side_by_side(function, table.num_rows(), item, workers, span)
            }
            _ => return None,
        };
        let results = match results {
            Ok(results) => results,
            Err(error) => return Some(Err(error)),
        };
        Some(Ok(match (name, collection) {
            ("map", _) => Value::List(results.into()),
            ("flat_map", _) => {
                let mut flat = Vec::new();
                for mapped in results {
                    flatten_into(&mut flat, mapped);
                }
                Value::List(flat.into())
            }
            ("filter" | "where", Value::List(items)) => {
                let kept = items.iter().zip(results);
                let kept = kept.filter(|(_, keep)| keep.is_truthy());
                Value::List(
                    kept.map(|(item, _)| item.clone())
                        .collect::<Vec<_>>()
                        .into(),
                )
            }
            ("filter" | "where", Value::Table(table)) => {
                let kept = table.rows.iter().zip(results);
                let kept = kept.filter(|(_, keep)| keep.is_truthy());
                Value::Table(
                    bl_core::value::Table::new(
                        table.columns.clone(),
                        kept.map(|(row, _)| row.clone()).collect(),
                    )
                    .with_meta(table.meta.clone()),
                )
            }
            _ => Value::Nil,
        }))
    }

    /// Sorts with a compare function of the script: below 0 puts the first of
    /// the two before the second.
    fn sort_compared(
        &mut self,
        items: Vec<Value>,
        func: &Value,
        name: &str,
        span: bl_core::span::Span,
    ) -> Result<Vec<Value>> {
        bl_core::sorting::sort_with(items, |a, b| {
            let difference = match self.call_value(func, vec![a.clone(), b.clone()], span)? {
                Value::Int(n) => n as f64,
                Value::Float(n) => n,
                _ => {
                    return Err(BioLangError::type_error(
                        format!("{name} compare function must return Int or Float"),
                        Some(span),
                    ))
                }
            };
            Ok(difference
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal))
        })
    }

    fn call_value(
        &mut self,
        func: &Value,
        args: Vec<Value>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let result = self.call_value_here(func, args, span);
        match (result, func) {
            (Err(error), Value::Function(function)) => Err(self.locate_after_call(function, error)),
            (result, _) => result,
        }
    }

    /// `call_value`, leaving which file an error is in unsettled.
    #[inline(never)]
    fn call_value_here(
        &mut self,
        func: &Value,
        args: Vec<Value>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        // A closure with an expression body runs no statements, so `map` over
        // a large list would otherwise be uninterruptible.
        crate::interrupt::check()?;
        if let Value::Function(function) = func {
            if let Some(file) = self.trace_switch(function) {
                let previous = std::mem::replace(&mut self.trace_file, file);
                self.switched_from = Some(previous.clone());
                let result = self.call_value(func, args, span);
                self.switched_from = None;
                self.trace_file = previous;
                return result;
            }
        }
        match func {
            Value::NativeFunction { name, arity } => {
                // HOF builtins need interpreter access to call closures
                match name.as_str() {
                    "map" | "filter" | "reduce" | "sort" | "mutate" | "summarize" | "flat_map"
                    | "scan" | "mat_map" | "any" | "all" | "none" | "find" | "find_index"
                    | "try_call" | "take_while" | "ode_solve" | "nls" | "par_map"
                    | "par_filter" | "prop_test" | "await_all" | "stream_batch" | "scatter_by"
                    | "bench" | "where" | "case_when" | "each" | "tap" | "inspect"
                    | "group_apply" | "partition" | "sort_by" | "count_if" | "pipe_fuse" => {
                        return self.call_hof_with_values(name, args, span);
                    }
                    "memoize" | "once" | "time_it" => {
                        check_arity(name, arity, args.len(), span)?;
                        return self.wrap_function(name, args, span);
                    }
                    // A key function rather than a column name.
                    "group_by"
                        if args.len() == 2
                            && matches!(
                                args[1],
                                Value::Function(_)
                                    | Value::NativeFunction { .. }
                                    | Value::PluginFunction(_)
                                    | Value::CompiledClosure(_)
                            ) =>
                    {
                        let key = args[1].clone();
                        return crate::table_ops::group_by_with(&args[0], |item| {
                            self.call_value(&key, vec![item], span)
                        })
                        .map_err(|error| at_call(error, span));
                    }
                    _ => {}
                }
                check_arity(name, arity, args.len(), span)?;
                call_builtin(name, args).map_err(|error| at_call(error, span))
            }
            Value::Function(function_) => {
                self.invoke_function_here(function_, args, Vec::new(), span)
            }
            #[cfg(feature = "native")]
            Value::PluginFunction(pluginfunction_) => {
                let bl_core::value::PluginFunctionValue {
                    plugin_name,
                    operation,
                    plugin_dir,
                    kind,
                    entrypoint,
                } = &**pluginfunction_;
                crate::plugins::call_plugin(
                    plugin_name,
                    operation,
                    plugin_dir,
                    kind,
                    entrypoint,
                    args,
                )
            }
            #[cfg(feature = "bytecode")]
            Value::CompiledClosure(ref closure_any) => {
                crate::compiled::call_compiled_closure(closure_any, args)
            }
            other => Err(BioLangError::type_error(
                format!("{} is not callable", other.type_of()),
                Some(span),
            )),
        }
    }

    /// Handle HOF builtins with already-evaluated arguments.
    #[inline(never)]
    fn call_hof_with_values(
        &mut self,
        name: &str,
        mut args: Vec<Value>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        if let Some(first) = args.first_mut() {
            *first = ranges_as_lists(std::mem::replace(first, Value::Nil));
        }
        if let ("map" | "filter" | "where" | "flat_map" | "each", [collection, function]) =
            (name, &args[..])
        {
            if let Some(result) = self.parallel_call(name, collection, function, span) {
                return result;
            }
        }
        match name {
            // The value-taking twin of the arm in `call_hof`. The pipe and UFCS
            // paths land here with everything already evaluated, and this match
            // also ends in `unreachable!()`, so omitting `case_when` turned
            // `x |> case_when(...)` into an interpreter panic rather than an
            // error. Arguments are eager on this path, which only means every
            // branch value is computed before one is chosen.
            "case_when" => {
                if args.len() < 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "case_when() takes pairs of (predicate, value)",
                        Some(span),
                    ));
                }
                let (subject, pairs) = if args.len() % 2 == 1 {
                    (args[0].clone(), &args[1..])
                } else {
                    (Value::Nil, &args[..])
                };
                let pairs: Vec<Value> = pairs.to_vec();
                for pair in pairs.chunks(2) {
                    let [predicate, outcome] = pair else {
                        return Err(BioLangError::runtime(
                            ErrorKind::ArityError,
                            "case_when() needs a value for every predicate",
                            Some(span),
                        ));
                    };
                    let holds = match predicate {
                        Value::Function(_) | Value::NativeFunction { .. } => self
                            .call_value(predicate, vec![subject.clone()], span)?
                            .is_truthy(),
                        other => other.is_truthy(),
                    };
                    if holds {
                        return Ok(outcome.clone());
                    }
                }
                Ok(Value::Nil)
            }
            "map" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "map() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                let func = args.pop().unwrap();
                let collection = args.pop().unwrap();
                match collection {
                    Value::Table(t) => {
                        let mut result = bl_core::memory::list(t.num_rows())?;
                        for i in 0..t.num_rows() {
                            let row_rec = Value::Record((t.row_to_record(i)).into());
                            bl_core::memory::room(&mut result, "the result")?;
                            result.push(self.call_value(&func, vec![row_rec], span)?);
                        }
                        Ok(Value::List((result).into()))
                    }
                    Value::List(items) => {
                        let mut result = bl_core::memory::list(items.len())?;
                        for item in items.iter().cloned() {
                            bl_core::memory::room(&mut result, "the result")?;
                            result.push(self.call_value(&func, vec![item], span)?);
                        }
                        Ok(Value::List((result).into()))
                    }
                    Value::Stream(s) => {
                        if s.is_exhausted() {
                            return Err(BioLangError::runtime(
                                ErrorKind::TypeError,
                                format!(
                                    "stream already consumed: Stream({}) has been fully iterated. \
                                     Streams can only be consumed once — re-read the file or \
                                     collect() into a variable on first use.",
                                    s.label
                                ),
                                Some(span),
                            ));
                        }
                        let source = s.clone();
                        let failure = s.failure_handle();
                        let step = move |interp: &mut Interpreter| {
                            let Some(item) = source.next() else {
                                return LazyStep::End;
                            };
                            match interp.call_value(&func, vec![item], span) {
                                Ok(val) => LazyStep::Values(vec![val]),
                                Err(error) => LazyStep::Fail(error),
                            }
                        };
                        Ok(self.lazy_stream("map", failure, step))
                    }
                    other => Err(BioLangError::type_error(
                        format!(
                            "map() requires List, Stream, or Table, got {}",
                            other.type_of()
                        ),
                        Some(span),
                    )),
                }
            }
            "each" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "each() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                let func = args.pop().unwrap();
                let collection = args.pop().unwrap();
                match collection {
                    Value::List(items) => {
                        for item in items.iter().cloned() {
                            self.call_value(&func, vec![item], span)?;
                        }
                        Ok(Value::Nil)
                    }
                    Value::Stream(s) => {
                        if s.is_exhausted() {
                            return Err(BioLangError::runtime(
                                ErrorKind::TypeError,
                                format!(
                                    "stream already consumed: Stream({}) has been fully iterated. \
                                     Streams can only be consumed once — re-read the file or \
                                     collect() into a variable on first use.",
                                    s.label
                                ),
                                Some(span),
                            ));
                        }
                        while let Some(item) = s.next_checked()? {
                            self.call_value(&func, vec![item], span)?;
                        }
                        Ok(Value::Nil)
                    }
                    Value::Table(t) => {
                        for i in 0..t.num_rows() {
                            let row_rec = Value::Record((t.row_to_record(i)).into());
                            self.call_value(&func, vec![row_rec], span)?;
                        }
                        Ok(Value::Nil)
                    }
                    other => Err(BioLangError::type_error(
                        format!(
                            "each() requires List, Stream, or Table, got {}",
                            other.type_of()
                        ),
                        Some(span),
                    )),
                }
            }
            // `where` is registered as filter's alias, and reached this match
            // (from `t.where(...)` and `t |> where(...)`) with no arm, which
            // was an interpreter panic.
            "filter" | "where" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "filter() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                let func = args.pop().unwrap();
                let collection = args.pop().unwrap();
                match collection {
                    Value::Table(t) => {
                        let columns = t.columns.clone();
                        let mut kept_rows = Vec::new();
                        for i in 0..t.num_rows() {
                            let row_rec = Value::Record((t.row_to_record(i)).into());
                            let keep = self.call_value(&func, vec![row_rec], span)?;
                            if keep.is_truthy() {
                                kept_rows.push(t.rows[i].clone());
                            }
                        }
                        // Keeps the variable dictionary, as filter_by does.
                        Ok(Value::Table(
                            bl_core::value::Table::new(columns, kept_rows)
                                .with_meta(t.meta.clone()),
                        ))
                    }
                    Value::List(items) => {
                        let mut result = Vec::new();
                        for item in items.iter().cloned() {
                            let keep = self.call_value(&func, vec![item.clone()], span)?;
                            if keep.is_truthy() {
                                bl_core::memory::room(&mut result, "the result")?;
                                result.push(item);
                            }
                        }
                        Ok(Value::List((result).into()))
                    }
                    Value::Stream(s) => {
                        if s.is_exhausted() {
                            return Err(BioLangError::runtime(
                                ErrorKind::TypeError,
                                format!(
                                    "stream already consumed: Stream({}) has been fully iterated. \
                                     Streams can only be consumed once — re-read the file or \
                                     collect() into a variable on first use.",
                                    s.label
                                ),
                                Some(span),
                            ));
                        }
                        let source = s.clone();
                        let failure = s.failure_handle();
                        let step = move |interp: &mut Interpreter| {
                            let Some(item) = source.next() else {
                                return LazyStep::End;
                            };
                            match interp.call_value(&func, vec![item.clone()], span) {
                                Ok(keep) if keep.is_truthy() => LazyStep::Values(vec![item]),
                                Ok(_) => LazyStep::Values(Vec::new()),
                                Err(error) => LazyStep::Fail(error),
                            }
                        };
                        Ok(self.lazy_stream("filter", failure, step))
                    }
                    other => Err(BioLangError::type_error(
                        format!(
                            "filter() requires List, Stream, or Table, got {}",
                            other.type_of()
                        ),
                        Some(span),
                    )),
                }
            }
            "flat_map" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "flat_map() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                let func = args[1].clone();
                match &args[0] {
                    Value::List(l) => {
                        let mut result = Vec::new();
                        for item in l.iter().cloned() {
                            let mapped = self.call_value(&func, vec![item], span)?;
                            flatten_into(&mut result, mapped);
                        }
                        Ok(Value::List((result).into()))
                    }
                    Value::Table(t) => {
                        let mut result = Vec::new();
                        for i in 0..t.num_rows() {
                            let row_rec = Value::Record((t.row_to_record(i)).into());
                            let mapped = self.call_value(&func, vec![row_rec], span)?;
                            flatten_into(&mut result, mapped);
                        }
                        Ok(Value::List((result).into()))
                    }
                    Value::Stream(s) => {
                        if s.is_exhausted() {
                            return Err(BioLangError::runtime(
                                ErrorKind::TypeError,
                                format!(
                                    "stream already consumed: Stream({}) has been fully iterated.",
                                    s.label
                                ),
                                Some(span),
                            ));
                        }
                        let source = s.clone();
                        let failure = s.failure_handle();
                        let step = move |interp: &mut Interpreter| {
                            let Some(item) = source.next() else {
                                return LazyStep::End;
                            };
                            match interp.call_value(&func, vec![item], span) {
                                Ok(val) => {
                                    let mut values = Vec::new();
                                    flatten_into(&mut values, val);
                                    LazyStep::Values(values)
                                }
                                Err(error) => LazyStep::Fail(error),
                            }
                        };
                        Ok(self.lazy_stream("flat_map", failure, step))
                    }
                    other => Err(BioLangError::type_error(
                        format!(
                            "flat_map() requires List, Stream, or Table, got {}",
                            other.type_of()
                        ),
                        Some(span),
                    )),
                }
            }
            "scan" => {
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "scan() takes exactly 3 arguments (collection, initial, fn)",
                        Some(span),
                    ));
                }
                let (initial, func) = if args[2].is_callable() {
                    (args[1].clone(), args[2].clone())
                } else {
                    (args[2].clone(), args[1].clone())
                };
                match &args[0] {
                    Value::List(l) => {
                        let mut acc = initial;
                        let mut result = bl_core::memory::list(l.len())?;
                        for item in l.iter().cloned() {
                            acc = self.call_value(&func, vec![acc, item], span)?;
                            bl_core::memory::room(&mut result, "the result")?;
                            result.push(acc.clone());
                        }
                        Ok(Value::List((result).into()))
                    }
                    Value::Stream(s) => {
                        if s.is_exhausted() {
                            return Err(BioLangError::runtime(
                                ErrorKind::TypeError,
                                format!(
                                    "stream already consumed: Stream({}) has been fully iterated.",
                                    s.label
                                ),
                                Some(span),
                            ));
                        }
                        let source = s.clone();
                        let failure = s.failure_handle();
                        let mut acc = initial;
                        let step = move |interp: &mut Interpreter| {
                            let Some(item) = source.next() else {
                                return LazyStep::End;
                            };
                            match interp.call_value(&func, vec![acc.clone(), item], span) {
                                Ok(val) => {
                                    acc = val.clone();
                                    LazyStep::Values(vec![val])
                                }
                                Err(error) => LazyStep::Fail(error),
                            }
                        };
                        Ok(self.lazy_stream("scan", failure, step))
                    }
                    other => Err(BioLangError::type_error(
                        format!("scan() requires List or Stream, got {}", other.type_of()),
                        Some(span),
                    )),
                }
            }
            "reduce" => {
                if args.len() < 2 || args.len() > 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "reduce() takes 2-3 arguments (collection, fn[, initial])",
                        Some(span),
                    ));
                }
                // Auto-detect argument order when 3 args:
                //   reduce(collection, fn, initial) OR reduce(collection, initial, fn)
                let func = if args.len() == 3 {
                    if args[1].is_callable() {
                        args[1].clone()
                    } else {
                        args[2].clone()
                    }
                } else {
                    args[1].clone()
                };
                match &rows_as_lists(args[0].clone()) {
                    Value::List(l) => {
                        let items = l.clone();
                        let (mut acc, start) = if args.len() == 3 {
                            let initial = if args[1].is_callable() {
                                args[2].clone()
                            } else {
                                args[1].clone()
                            };
                            (initial, 0)
                        } else {
                            if items.is_empty() {
                                return Err(BioLangError::runtime(
                                    ErrorKind::TypeError,
                                    "reduce() on empty list requires initial value",
                                    Some(span),
                                ));
                            }
                            (items[0].clone(), 1)
                        };
                        for item in &items[start..] {
                            acc = self.call_value(&func, vec![acc, item.clone()], span)?;
                        }
                        Ok(acc)
                    }
                    Value::Stream(s) => {
                        if s.is_exhausted() {
                            return Err(BioLangError::runtime(
                                ErrorKind::TypeError,
                                format!(
                                    "stream already consumed: Stream({}) has been fully iterated. \
                                     Streams can only be consumed once — re-read the file or \
                                     collect() into a variable on first use.",
                                    s.label
                                ),
                                Some(span),
                            ));
                        }
                        let mut acc = if args.len() == 3 {
                            if args[1].is_callable() {
                                args[2].clone()
                            } else {
                                args[1].clone()
                            }
                        } else {
                            match s.next_checked()? {
                                Some(v) => v,
                                None => {
                                    return Err(BioLangError::runtime(
                                        ErrorKind::TypeError,
                                        "reduce() on empty stream requires initial value",
                                        Some(span),
                                    ))
                                }
                            }
                        };
                        while let Some(item) = s.next_checked()? {
                            acc = self.call_value(&func, vec![acc, item], span)?;
                        }
                        Ok(acc)
                    }
                    other => Err(BioLangError::type_error(
                        format!("reduce() requires List or Stream, got {}", other.type_of()),
                        Some(span),
                    )),
                }
            }
            "sort" => {
                if args.is_empty() || args.len() > 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "sort() takes 1-2 arguments (list[, compare_fn])",
                        Some(span),
                    ));
                }
                let mut items = match &args[0] {
                    Value::List(l) => l.clone(),
                    // A Set sorts into a List.
                    Value::Set(s) => Arc::new(s.clone()),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("sort() requires List or Set, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                if args.len() == 2 {
                    let func = args[1].clone();
                    items = self
                        .sort_compared(items.to_vec(), &func, "sort", span)?
                        .into();
                } else {
                    bl_core::sorting::sort_alike(Arc::make_mut(&mut items).as_mut_slice())
                        .map_err(|mut e| {
                            e.span.get_or_insert(span);
                            e
                        })?;
                }
                Ok(Value::List(items))
            }
            "mutate" => {
                // mutate(table, "col_name", |row| expr)
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "mutate() takes 3 arguments (table, col_name, fn)",
                        Some(span),
                    ));
                }
                let table = match &args[0] {
                    Value::Table(t) => t,
                    other => {
                        return Err(BioLangError::type_error(
                            format!("mutate() requires Table, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let col_name = match &args[1] {
                    Value::Str(s) => s.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("mutate() column name must be Str, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[2].clone();

                // Compute new column values
                let mut new_col_vals = Vec::new();
                for i in 0..table.num_rows() {
                    let row_rec = Value::Record((table.row_to_record(i)).into());
                    new_col_vals.push(self.call_value(&func, vec![row_rec], span)?);
                }

                // Build new table: add or replace column
                let mut columns = table.columns.clone();
                let mut rows = table.rows.to_vec();
                // The variable dictionary stays, except for a column whose
                // values were just replaced: its labels described the old ones.
                let kept: Vec<String> = table
                    .columns
                    .iter()
                    .filter(|c| **c != col_name)
                    .cloned()
                    .collect();
                let meta = table.meta.as_ref().and_then(|m| m.subset(&kept));

                if let Some(ci) = table.col_index(&col_name) {
                    // Replace existing column
                    for (ri, row) in rows.iter_mut().enumerate() {
                        row[ci] = new_col_vals[ri].clone();
                    }
                } else {
                    // Add new column
                    columns.push(col_name);
                    for (ri, row) in rows.iter_mut().enumerate() {
                        row.push(new_col_vals[ri].clone());
                    }
                }

                Ok(Value::Table(
                    bl_core::value::Table::new(columns, rows).with_meta(meta),
                ))
            }
            "summarize" => {
                // summarize(grouped_map, |key, subtable| record)
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "summarize() takes 2 arguments (grouped_map, fn)",
                        Some(span),
                    ));
                }
                let groups = match &args[0] {
                    Value::Map(m) => m.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "summarize() requires Map (from group_by), got {}",
                                other.type_of()
                            ),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();

                // `group_by` returns a Map, and a Map is a HashMap, so its
                // iteration order varies between runs. Summarising in that order
                // made the same script emit differently ordered rows each time,
                // which breaks diffs, snapshot tests and anyone re-running an
                // analysis to reproduce a figure. Sort by group key instead —
                // deterministic, and the order dplyr and pandas already give.
                let mut keys: Vec<&String> = groups.keys().collect();
                keys.sort_unstable();

                let mut records: Vec<RecordMap> = Vec::new();
                for key in keys {
                    let subtable = &groups[key];
                    let result = self.call_value(
                        &func,
                        vec![Value::Str(key.clone()), subtable.clone()],
                        span,
                    )?;
                    match result {
                        Value::Record(rec) => records.push(rec.as_ref().clone()),
                        other => {
                            return Err(BioLangError::type_error(
                                format!(
                                    "summarize() callback must return Record, got {}",
                                    other.type_of()
                                ),
                                Some(span),
                            ))
                        }
                    }
                }

                Ok(Value::Table(bl_core::value::Table::from_records(&records)))
            }
            "mat_map" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "mat_map() takes exactly 2 arguments (matrix, fn)",
                        Some(span),
                    ));
                }
                let m = match &args[0] {
                    Value::Matrix(m) => m.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("mat_map() requires Matrix, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                let mut new_data = Vec::with_capacity(m.data.len());
                for &val in &m.data {
                    let result = self.call_value(&func, vec![Value::Float(val)], span)?;
                    match result {
                        Value::Float(f) => new_data.push(f),
                        Value::Int(n) => new_data.push(n as f64),
                        _ => {
                            return Err(BioLangError::type_error(
                                "mat_map() closure must return a number",
                                Some(span),
                            ))
                        }
                    }
                }
                let result = bl_core::matrix::Matrix::new(new_data, m.nrow, m.ncol)
                    .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, Some(span)))?;
                Ok(Value::Matrix(result.into()))
            }
            "nls" => crate::nls::run(args, span, &mut |function, arguments| {
                self.call_value(function, arguments, span)
            }),
            "ode_solve" => {
                // ode_solve(f, y0, t_span) — RK4 integrator
                // f: |t, y| -> dy/dt (takes Float t + List y, returns List dy)
                // y0: List of initial values
                // t_span: List [t_start, t_end] or List [t_start, t_end, dt]
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "ode_solve() takes 3 arguments (f, y0, t_span)",
                        Some(span),
                    ));
                }
                let func = args[0].clone();
                let y0: Vec<f64> = match &args[1] {
                    Value::List(items) => items
                        .iter()
                        .map(|v| match v {
                            Value::Int(n) => Ok(*n as f64),
                            Value::Float(f) => Ok(*f),
                            _ => Err(BioLangError::type_error(
                                "ode_solve() y0 must be numeric list",
                                Some(span),
                            )),
                        })
                        .collect::<Result<Vec<_>>>()?,
                    Value::Int(n) => vec![*n as f64],
                    Value::Float(f) => vec![*f],
                    other => {
                        return Err(BioLangError::type_error(
                            format!("ode_solve() y0 must be List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let t_span: Vec<f64> = match &args[2] {
                    Value::List(items) => items
                        .iter()
                        .map(|v| match v {
                            Value::Int(n) => Ok(*n as f64),
                            Value::Float(f) => Ok(*f),
                            _ => Err(BioLangError::type_error(
                                "ode_solve() t_span must be numeric list",
                                Some(span),
                            )),
                        })
                        .collect::<Result<Vec<_>>>()?,
                    _ => return Err(BioLangError::type_error(
                        "ode_solve() t_span must be List [t_start, t_end] or [t_start, t_end, dt]",
                        Some(span),
                    )),
                };
                if t_span.len() < 2 || t_span.len() > 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "ode_solve() t_span must be [t_start, t_end] or [t_start, t_end, dt]",
                        Some(span),
                    ));
                }
                let t_start = t_span[0];
                let t_end = t_span[1];
                let dt = if t_span.len() == 3 {
                    t_span[2]
                } else {
                    (t_end - t_start) / 100.0
                };
                if dt <= 0.0 {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "ode_solve() dt must be positive",
                        Some(span),
                    ));
                }

                let n = y0.len();
                let mut t = t_start;
                let mut y = y0;
                let mut t_out = vec![Value::Float(t)];
                let mut y_out: Vec<Vec<Value>> = (0..n).map(|i| vec![Value::Float(y[i])]).collect();

                let call_f = |interp: &mut Self, t_val: f64, y_val: &[f64]| -> Result<Vec<f64>> {
                    let y_list = Value::List(
                        y_val
                            .iter()
                            .map(|&v| Value::Float(v))
                            .collect::<Vec<_>>()
                            .into(),
                    );
                    let result =
                        interp.call_value(&func, vec![Value::Float(t_val), y_list], span)?;
                    match result {
                        Value::List(items) => items
                            .iter()
                            .map(|v| match v {
                                Value::Int(n) => Ok(*n as f64),
                                Value::Float(f) => Ok(*f),
                                _ => Err(BioLangError::type_error(
                                    "ode_solve() f must return numeric list",
                                    Some(span),
                                )),
                            })
                            .collect(),
                        Value::Float(f) => Ok(vec![f]),
                        Value::Int(iv) => Ok(vec![iv as f64]),
                        _ => Err(BioLangError::type_error(
                            "ode_solve() f must return numeric list or number",
                            Some(span),
                        )),
                    }
                };

                let max_steps = ((t_end - t_start) / dt).ceil() as usize;
                for _ in 0..max_steps {
                    if t >= t_end - 1e-14 {
                        break;
                    }
                    let h = dt.min(t_end - t);

                    // RK4 steps
                    let k1 = call_f(self, t, &y)?;
                    let y_tmp: Vec<f64> = (0..n).map(|i| y[i] + 0.5 * h * k1[i]).collect();
                    let k2 = call_f(self, t + 0.5 * h, &y_tmp)?;
                    let y_tmp: Vec<f64> = (0..n).map(|i| y[i] + 0.5 * h * k2[i]).collect();
                    let k3 = call_f(self, t + 0.5 * h, &y_tmp)?;
                    let y_tmp: Vec<f64> = (0..n).map(|i| y[i] + h * k3[i]).collect();
                    let k4 = call_f(self, t + h, &y_tmp)?;

                    for i in 0..n {
                        y[i] += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
                    }
                    t += h;

                    t_out.push(Value::Float(t));
                    for i in 0..n {
                        y_out[i].push(Value::Float(y[i]));
                    }
                }

                let mut result = RecordMap::new();
                result.insert("t".to_string(), Value::List((t_out).into()));
                if n == 1 {
                    result.insert(
                        "y".to_string(),
                        Value::List((y_out.into_iter().next().unwrap()).into()),
                    );
                } else {
                    result.insert(
                        "y".to_string(),
                        Value::List(
                            y_out
                                .into_iter()
                                .map(|row| Value::List(row.into()))
                                .collect::<Vec<_>>()
                                .into(),
                        ),
                    );
                }
                Ok(Value::Record((result).into()))
            }
            "any" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "any() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("any() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                for item in items.iter().cloned() {
                    let result = self.call_value(&func, vec![item], span)?;
                    if result.is_truthy() {
                        return Ok(Value::Bool(true));
                    }
                }
                Ok(Value::Bool(false))
            }
            "all" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "all() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("all() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                for item in items.iter().cloned() {
                    let result = self.call_value(&func, vec![item], span)?;
                    if !result.is_truthy() {
                        return Ok(Value::Bool(false));
                    }
                }
                Ok(Value::Bool(true))
            }
            "none" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "none() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("none() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                for item in items.iter().cloned() {
                    let result = self.call_value(&func, vec![item], span)?;
                    if result.is_truthy() {
                        return Ok(Value::Bool(false));
                    }
                }
                Ok(Value::Bool(true))
            }
            "take_while" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "take_while() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("take_while() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                let mut result = Vec::new();
                for item in items.iter().cloned() {
                    let test = self.call_value(&func, vec![item.clone()], span)?;
                    if !test.is_truthy() {
                        break;
                    }
                    bl_core::memory::room(&mut result, "the result")?;
                    result.push(item);
                }
                Ok(Value::List((result).into()))
            }
            "find" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "find() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("find() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                for item in items.iter().cloned() {
                    let result = self.call_value(&func, vec![item.clone()], span)?;
                    if result.is_truthy() {
                        return Ok(item);
                    }
                }
                Ok(Value::Nil)
            }
            "find_index" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "find_index() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("find_index() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                for (i, item) in items.iter().enumerate() {
                    let result = self.call_value(&func, vec![item.clone()], span)?;
                    if result.is_truthy() {
                        return Ok(Value::Int(i as i64));
                    }
                }
                Ok(Value::Int(-1))
            }
            "try_call" => {
                if args.len() != 1 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "try_call() takes exactly 1 argument (fn)",
                        Some(span),
                    ));
                }
                let func = args[0].clone();
                match self.call_value(&func, vec![], span) {
                    Ok(val) => {
                        let mut rec = RecordMap::new();
                        rec.insert("ok".to_string(), Value::Bool(true));
                        rec.insert("value".to_string(), val);
                        rec.insert("error".to_string(), Value::Nil);
                        Ok(Value::Record((rec).into()))
                    }
                    Err(e) if e.kind == ErrorKind::Interrupted => Err(e),
                    Err(e) => {
                        let mut rec = RecordMap::new();
                        rec.insert("ok".to_string(), Value::Bool(false));
                        rec.insert("value".to_string(), Value::Nil);
                        rec.insert("error".to_string(), Value::Str(format!("{e}")));
                        Ok(Value::Record((rec).into()))
                    }
                }
            }
            "par_map" | "par_filter" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        format!("{name}() takes exactly 2 arguments (list, fn)"),
                        Some(span),
                    ));
                }
                let Value::List(items) = &args[0] else {
                    return Err(BioLangError::type_error(
                        format!("{name}() requires List, got {}", args[0].type_of()),
                        Some(span),
                    ));
                };
                let item = |i: usize| items[i].clone();
                let results = self.side_by_side(&args[1], items.len(), item, None, span)?;
                if name == "par_map" {
                    return Ok(Value::List(results.into()));
                }
                let kept = items.iter().zip(results);
                let kept = kept.filter(|(_, keep)| keep.is_truthy());
                Ok(Value::List(
                    kept.map(|(item, _)| item.clone())
                        .collect::<Vec<_>>()
                        .into(),
                ))
            }
            // await_all: resolve a list of futures concurrently using threads
            "await_all" => {
                if args.len() != 1 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "await_all() takes exactly 1 argument (list of futures)",
                        Some(span),
                    ));
                }
                let futures = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("await_all() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let env_snapshot = self.env.clone();

                // One future, run to its value on an interpreter of its own.
                let resolve = |val: Value, env: Environment| -> Result<Value> {
                    match val {
                        Value::Future(state) => {
                            let guard = state.lock().unwrap();
                            match &*guard {
                                bl_core::value::FutureState::Resolved(v) => Ok(v.clone()),
                                bl_core::value::FutureState::Pending {
                                    params,
                                    body,
                                    closure_env,
                                    args,
                                    named,
                                    limit,
                                } => {
                                    let params = params.clone();
                                    let body = body.clone();
                                    let closure_env = *closure_env;
                                    let args = args.clone();
                                    let named = named.clone();
                                    let limit = limit.clone();
                                    drop(guard);
                                    let mut interp = Interpreter::with_env(env);
                                    let result = interp.within_limit(limit, |interp| {
                                        interp.call_function(
                                            None,
                                            &params,
                                            &body,
                                            &closure_env,
                                            args,
                                            named,
                                            span,
                                        )
                                    })?;
                                    interp.may_leave(&result, Some(span))?;
                                    interp.resolve_future(&state, &result);
                                    Ok(result)
                                }
                            }
                        }
                        other => Ok(other),
                    }
                };

                // A browser build cannot start threads ("failed to spawn
                // thread"): there the futures run one after another.
                let thread_results: Vec<std::result::Result<Value, BioLangError>> =
                    if cfg!(target_arch = "wasm32") {
                        futures
                            .iter()
                            .cloned()
                            .map(|val| {
                                crate::stats::Random::for_other_work()
                                    .during(|| resolve(val, env_snapshot.clone()))
                            })
                            .collect()
                    } else {
                        std::thread::scope(|s| {
                            let handles: Vec<_> = futures
                                .iter()
                                .cloned()
                                .map(|val| {
                                    let env = env_snapshot.clone();
                                    let resolve = &resolve;
                                    crate::inherit::scoped(s, move || resolve(val, env))
                                })
                                .collect();
                            handles.into_iter().map(|h| h.join().unwrap()).collect()
                        })
                    };

                let mut results = bl_core::memory::list(thread_results.len())?;
                for r in thread_results {
                    bl_core::memory::room(&mut results, "the result")?;
                    results.push(r?);
                }
                Ok(Value::List((results).into()))
            }
            // GAP 3: stream_batch — process stream in batches with a function
            "stream_batch" => {
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "stream_batch() takes exactly 3 arguments (stream, n, fn)",
                        Some(span),
                    ));
                }
                let stream = match &args[0] {
                    Value::Stream(s) => s.clone(),
                    Value::List(items) => bl_core::value::StreamValue::from_list(
                        "list",
                        bl_core::memory::copy(items)?,
                    ),
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "stream_batch() requires Stream or List, got {}",
                                other.type_of()
                            ),
                            Some(span),
                        ))
                    }
                };
                let n = match &args[1] {
                    Value::Int(n) => *n as usize,
                    other => {
                        return Err(BioLangError::type_error(
                            format!("stream_batch() n must be Int, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[2].clone();
                let mut results = Vec::new();
                loop {
                    let mut batch = Vec::new();
                    for _ in 0..n {
                        match stream.next_checked()? {
                            Some(v) => batch.push(v),
                            None => break,
                        }
                    }
                    if batch.is_empty() {
                        break;
                    }
                    let batch_val = Value::List((batch).into());
                    let result = self.call_value(&func, vec![batch_val], span)?;
                    bl_core::memory::room(&mut results, "the result")?;
                    results.push(result);
                }
                Ok(Value::List((results).into()))
            }
            // GAP 4: scatter_by — group items by key function
            "scatter_by" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "scatter_by() takes exactly 2 arguments (list, key_fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("scatter_by() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let key_fn = args[1].clone();
                let mut groups: std::collections::HashMap<String, Vec<Value>> =
                    std::collections::HashMap::new();
                for item in items.iter().cloned() {
                    let key = self.call_value(&key_fn, vec![item.clone()], span)?;
                    let key_str = format!("{key}");
                    groups.entry(key_str).or_default().push(item);
                }
                let map: RecordMap = groups
                    .into_iter()
                    .map(|(k, v)| (k, Value::List((v).into())))
                    .collect();
                Ok(Value::Map((map).into()))
            }
            // GAP 4: bench — benchmark a function
            "bench" => {
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "bench() takes exactly 3 arguments (fn, args, iterations)",
                        Some(span),
                    ));
                }
                let func = args[0].clone();
                let call_args = match &args[1] {
                    Value::List(l) => bl_core::memory::copy(l)?,
                    _ => vec![args[1].clone()],
                };
                let iterations = match &args[2] {
                    Value::Int(n) if *n >= 0 => *n as usize,
                    Value::Int(n) => {
                        return Err(BioLangError::type_error(
                            format!("bench() iterations must not be negative, got {n}"),
                            Some(span),
                        ))
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!("bench() iterations must be Int, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };

                let mut times = Vec::new();
                for _ in 0..iterations {
                    let start = std::time::Instant::now();
                    let _ = self.call_value(&func, call_args.clone(), span)?;
                    let elapsed = start.elapsed().as_nanos() as i64;
                    times.push(elapsed);
                }

                let mean = times.iter().sum::<i64>() / times.len().max(1) as i64;
                let min_ns = *times.iter().min().unwrap_or(&0);
                let max_ns = *times.iter().max().unwrap_or(&0);

                let mut rec = RecordMap::new();
                rec.insert("mean_ns".to_string(), Value::Int(mean));
                rec.insert("min_ns".to_string(), Value::Int(min_ns));
                rec.insert("max_ns".to_string(), Value::Int(max_ns));
                rec.insert("iterations".to_string(), Value::Int(iterations as i64));
                Ok(Value::Record((rec).into()))
            }
            "tap" | "inspect" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        format!("{name}() takes exactly 2 arguments (value, fn)"),
                        Some(span),
                    ));
                }
                let value = args[0].clone();
                let func = args[1].clone();
                self.call_value(&func, vec![value.clone()], span)?;
                Ok(value)
            }
            "group_apply" => {
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "group_apply() takes exactly 3 arguments (table, key_col, fn)",
                        Some(span),
                    ));
                }
                let table = match &args[0] {
                    Value::Table(t) => t.clone(),
                    Value::List(items) => {
                        // Group a list of records by a key
                        let key_col = match &args[1] {
                            Value::Str(s) => s.clone(),
                            _ => {
                                return Err(BioLangError::type_error(
                                    "group_apply() key must be a string",
                                    Some(span),
                                ))
                            }
                        };
                        let func = args[2].clone();
                        let mut groups: std::collections::BTreeMap<String, Vec<Value>> =
                            std::collections::BTreeMap::new();
                        for item in items.iter().cloned() {
                            let key = match item {
                                Value::Record(ref m) | Value::Map(ref m) => match m.get(&key_col) {
                                    Some(v) => format!("{v}"),
                                    None => "nil".to_string(),
                                },
                                _ => format!("{item}"),
                            };
                            groups.entry(key).or_default().push(item.clone());
                        }
                        let mut results = Vec::new();
                        for (key, group) in &groups {
                            let result = self.call_value(
                                &func,
                                vec![Value::Str(key.clone()), Value::List((group.clone()).into())],
                                span,
                            )?;
                            bl_core::memory::room(&mut results, "the result")?;
                            results.push(result);
                        }
                        return Ok(Value::List((results).into()));
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!(
                                "group_apply() requires Table or List, got {}",
                                args[0].type_of()
                            ),
                            Some(span),
                        ))
                    }
                };
                let key_col = match &args[1] {
                    Value::Str(s) => s.clone(),
                    _ => {
                        return Err(BioLangError::type_error(
                            "group_apply() key must be a string",
                            Some(span),
                        ))
                    }
                };
                let func = args[2].clone();
                let col_idx = table.col_index(&key_col).ok_or_else(|| {
                    BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!("column '{key_col}' not found in table"),
                        Some(span),
                    )
                })?;
                // Group rows by key column value
                let mut groups: std::collections::BTreeMap<String, Vec<RecordMap>> =
                    std::collections::BTreeMap::new();
                for i in 0..table.num_rows() {
                    let key = format!("{}", table.rows[i][col_idx]);
                    groups.entry(key).or_default().push(table.row_to_record(i));
                }
                let mut results = Vec::new();
                for (key, group_rows) in &groups {
                    let group_list: Vec<Value> = group_rows
                        .iter()
                        .map(|r| Value::Record((r.clone()).into()))
                        .collect();
                    let result = self.call_value(
                        &func,
                        vec![Value::Str(key.clone()), Value::List((group_list).into())],
                        span,
                    )?;
                    bl_core::memory::room(&mut results, "the result")?;
                    results.push(result);
                }
                Ok(Value::List((results).into()))
            }
            "prop_test" => {
                if args.len() != 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "prop_test() takes exactly 3 arguments (property_fn, generator_fn, iterations)",
                        Some(span),
                    ));
                }
                let prop_fn = args[0].clone();
                let gen_fn = args[1].clone();
                let iterations = match &args[2] {
                    Value::Int(n) => *n,
                    _ => {
                        return Err(BioLangError::type_error(
                            "prop_test() iterations must be Int",
                            Some(span),
                        ))
                    }
                };
                for i in 0..iterations {
                    let input = self.call_value(&gen_fn, vec![Value::Int(i)], span)?;
                    let result = self.call_value(&prop_fn, vec![input.clone()], span)?;
                    if !result.is_truthy() {
                        let mut rec = RecordMap::new();
                        rec.insert("passed".to_string(), Value::Bool(false));
                        rec.insert("iteration".to_string(), Value::Int(i));
                        rec.insert("failing_input".to_string(), input);
                        return Ok(Value::Record((rec).into()));
                    }
                }
                let mut rec = RecordMap::new();
                rec.insert("passed".to_string(), Value::Bool(true));
                rec.insert("iterations".to_string(), Value::Int(iterations));
                Ok(Value::Record((rec).into()))
            }
            "partition" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "partition() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("partition() requires List, got {}", other.type_of()),
                            Some(span),
                        ))
                    }
                };
                let func = args[1].clone();
                let mut matching = Vec::new();
                let mut rest = Vec::new();
                for item in items.iter().cloned() {
                    let result = self.call_value(&func, vec![item.clone()], span)?;
                    if result.is_truthy() {
                        matching.push(item);
                    } else {
                        rest.push(item);
                    }
                }
                Ok(Value::List(
                    (vec![Value::List((matching).into()), Value::List((rest).into())]).into(),
                ))
            }
            "sort_by" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "sort_by() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                // If first arg is a Stream, collect it into a List with a warning
                if let Value::Stream(ref stream) = args[0] {
                    eprintln!(
                        "{} sort_by() must collect the entire stream into memory to sort.",
                        bl_core::term::warning_label()
                    );
                    eprintln!(
                        "  Tip: kmer_count() already returns results sorted by count (descending)."
                    );
                    eprintln!(
                        "  Use head(n) to get the top N entries without sorting: |> head(20)"
                    );
                    let mut items = Vec::new();
                    loop {
                        match stream.next_checked()? {
                            Some(v) => {
                                if items.len() % 100_000 == 0
                                    && !items.is_empty()
                                    && bl_core::term::live_progress()
                                {
                                    eprint!("\r\x1b[2K  Collected {} items...", items.len());
                                }
                                bl_core::memory::room(&mut items, "the result")?;
                                items.push(v);
                            }
                            None => break,
                        }
                    }
                    if items.len() >= 100_000 {
                        eprintln!(
                            "{}  Collected {} items — sorting...",
                            if bl_core::term::live_progress() {
                                "\r\x1b[2K"
                            } else {
                                ""
                            },
                            items.len()
                        );
                    }
                    args[0] = Value::List((items).into());
                }
                let func = args[1].clone();
                // Detect if it's a 2-arg comparator or 1-arg key function
                let is_comparator = match &func {
                    Value::Function(function_) => {
                        let bl_core::value::FunctionValue { params, .. } = &**function_;
                        params.len() >= 2
                    }
                    Value::NativeFunction { name, arity }
                        if name.starts_with(crate::host_callback::HOST_CALLBACK_PREFIX) =>
                    {
                        match arity {
                            Arity::Exact(count) => *count >= 2,
                            Arity::Range(_, maximum) => *maximum >= 2,
                            Arity::AtLeast(minimum) => *minimum >= 2,
                        }
                    }
                    _ => false,
                };

                if is_comparator {
                    // 2-arg comparator mode: sort_by(coll, |a, b| a.x - b.x)
                    let coll_to_items = |coll: &Value| -> Result<(Vec<Value>, bool, Vec<String>)> {
                        match coll {
                            Value::List(l) => Ok((bl_core::memory::copy(l)?, false, vec![])),
                            Value::Table(tbl) => {
                                let cols = tbl.columns.clone();
                                let items: Vec<Value> = tbl
                                    .rows
                                    .iter()
                                    .map(|row| {
                                        let mut rec = RecordMap::new();
                                        for (j, col) in cols.iter().enumerate() {
                                            if j < row.len() {
                                                rec.insert(col.clone(), row[j].clone());
                                            }
                                        }
                                        Value::Record((rec).into())
                                    })
                                    .collect();
                                Ok((items, true, cols))
                            }
                            other => Err(BioLangError::type_error(
                                format!(
                                    "sort_by() requires List or Table, got {}",
                                    other.type_of()
                                ),
                                Some(span),
                            )),
                        }
                    };
                    let (mut items, is_table, cols) = coll_to_items(&args[0])?;
                    let meta = match &args[0] {
                        Value::Table(tbl) => tbl.meta.clone(),
                        _ => None,
                    };
                    items = self.sort_compared(items, &func, "sort_by", span)?;
                    if is_table {
                        // Convert records back to table rows
                        let mut rows = bl_core::memory::list(items.len())?;
                        for item in &items {
                            if let Value::Record(rec) = item {
                                let row: Vec<Value> = cols
                                    .iter()
                                    .map(|c| rec.get(c).cloned().unwrap_or(Value::Nil))
                                    .collect();
                                rows.push(row);
                            }
                        }
                        Ok(Value::Table(
                            bl_core::value::Table::new(cols, rows).with_meta(meta),
                        ))
                    } else {
                        Ok(Value::List((items).into()))
                    }
                } else {
                    // 1-arg key function mode: sort_by(coll, |r| r.score)
                    // A list key, such as [r.chrom, r.start], orders by its first
                    // element and breaks ties with the next; a shorter list that
                    // matches so far comes first.
                    let cmp_keys = bl_core::sorting::value_order;
                    match &args[0] {
                        Value::List(l) => {
                            let items = l.clone();
                            let mut keyed: Vec<(Value, Value)> =
                                bl_core::memory::list(items.len())?;
                            for item in items.iter().cloned() {
                                let key = self.call_value(&func, vec![item.clone()], span)?;
                                keyed.push((key, item));
                            }
                            keyed.sort_by(|(ka, _), (kb, _)| cmp_keys(ka, kb));
                            Ok(Value::List(
                                keyed.into_iter().map(|(_, v)| v).collect::<Vec<_>>().into(),
                            ))
                        }
                        Value::Table(tbl) => {
                            let cols = &tbl.columns;
                            let mut keyed: Vec<(Value, usize)> = Vec::with_capacity(tbl.rows.len());
                            for (i, row) in tbl.rows.iter().enumerate() {
                                let mut rec = RecordMap::new();
                                for (j, col) in cols.iter().enumerate() {
                                    if j < row.len() {
                                        rec.insert(col.clone(), row[j].clone());
                                    }
                                }
                                let key = self.call_value(
                                    &func,
                                    vec![Value::Record((rec).into())],
                                    span,
                                )?;
                                keyed.push((key, i));
                            }
                            keyed.sort_by(|(ka, _), (kb, _)| cmp_keys(ka, kb));
                            let sorted_rows: Vec<Vec<Value>> =
                                keyed.iter().map(|(_, i)| tbl.rows[*i].clone()).collect();
                            Ok(Value::Table(
                                bl_core::value::Table::new(cols.clone(), sorted_rows)
                                    .with_meta(tbl.meta.clone()),
                            ))
                        }
                        other => Err(BioLangError::type_error(
                            format!("sort_by() requires List or Table, got {}", other.type_of()),
                            Some(span),
                        )),
                    }
                }
            }
            "count_if" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "count_if() takes exactly 2 arguments (list, fn)",
                        Some(span),
                    ));
                }
                let func = args[1].clone();
                let mut count = 0i64;
                // Stream: count in place without materializing
                if let Value::Stream(s) = &args[0] {
                    while let Some(item) = s.next_checked()? {
                        let result = self.call_value(&func, vec![item], span)?;
                        if result.is_truthy() {
                            count += 1;
                        }
                    }
                    return Ok(Value::Int(count));
                }
                let items = match &args[0] {
                    Value::List(l) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "count_if() requires List or Stream, got {}",
                                other.type_of()
                            ),
                            Some(span),
                        ))
                    }
                };
                for item in items.iter().cloned() {
                    let result = self.call_value(&func, vec![item], span)?;
                    if result.is_truthy() {
                        count += 1;
                    }
                }
                Ok(Value::Int(count))
            }
            // `pipe_fuse(list, f, g, ...)`: each item through f, then g, in one
            // pass, as `list |> map(f) |> map(g)` would give without the
            // lists between. It used to return the list untouched.
            "pipe_fuse" => {
                let items = match args.first() {
                    Some(Value::List(l)) => l.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "pipe_fuse(list, f, ...) first arg must be List, got {}",
                                other.map_or_else(
                                    || "nothing".to_string(),
                                    |value| value.type_of().to_string()
                                )
                            ),
                            Some(span),
                        ))
                    }
                };
                let steps = &args[1..];
                if let Some(step) = steps.iter().find(|step| !is_callable(step)) {
                    return Err(BioLangError::type_error(
                        format!(
                            "pipe_fuse() steps must be functions, got {}",
                            step.type_of()
                        ),
                        Some(span),
                    ));
                }
                let mut out = bl_core::memory::list(items.len())?;
                for item in items.iter().cloned() {
                    let mut value = item;
                    for step in steps {
                        value = self.call_value(step, vec![value], span)?;
                    }
                    out.push(value);
                }
                Ok(Value::List(out.into()))
            }
            _ => unreachable!(),
        }
    }

    #[inline(never)]
    /// Call a function value with the arguments already evaluated. Every call
    /// path ends here: by name, through a record field or module, by method
    /// syntax, or from the host.
    /// Call a user-defined function the way a call written in the source
    /// does: constructors, `async`, generators, decorators and named returns
    /// included, with arguments by position and by name.
    ///
    /// `f(a, b, c: 1)`, `a |> f(b, c: 1)`, `a.f(b, c: 1)` and a function value
    /// called by a builtin all come through here, so they cannot disagree.
    /// They used to: a direct call skipped `@memoize`, `@vectorize`, named
    /// returns and struct constructors, and the pipe dropped argument names.
    fn invoke_function(
        &mut self,
        function: &std::sync::Arc<bl_core::value::FunctionValue>,
        positional: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        if let Some(file) = self.trace_switch(function) {
            let previous = std::mem::replace(&mut self.trace_file, file);
            self.switched_from = Some(previous.clone());
            let result = self.invoke_function(function, positional, named, span);
            self.switched_from = None;
            self.trace_file = previous;
            return result;
        }
        self.invoke_function_here(function, positional, named, span)
            .map_err(|error| self.locate_after_call(function, error))
    }

    /// `invoke_function`, leaving which file an error is in unsettled.
    fn invoke_function_here(
        &mut self,
        function_: &std::sync::Arc<bl_core::value::FunctionValue>,
        args: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let bl_core::value::FunctionValue {
            name: fn_name,
            params,
            body,
            closure_env,
            is_generator,
            decorated,
            ..
        } = &**function_;
        if let Some(ref name) = fn_name {
            // Struct constructor: a function with no body, marked as one.
            if body.is_empty() && self.env.has(&format!("__struct_ctor_{name}")) {
                return self.call_struct_constructor(name, params, &args, &named, span);
            }
            // Enum variant constructor.
            if let Some(built) = Self::build_variant(function_, &args, &named, span) {
                return built;
            }
        }
        if decorated.as_ref().is_some_and(|d| d.is_async) {
            let future_state = bl_core::value::FutureState::Pending {
                params: params.clone(),
                body: body.clone(),
                closure_env: *closure_env,
                args,
                named,
                limit: decorated.as_ref().and_then(|d| d.limit.clone()),
            };
            return Ok(Value::Future(std::sync::Arc::new(std::sync::Mutex::new(
                future_state,
            ))));
        }
        if *is_generator {
            let name = fn_name.clone();
            let params = params.clone();
            let body = body.clone();
            let closure_env = *closure_env;
            let env_snapshot = self.env.clone();
            // A generator of a package runs within the package's limit, on
            // whichever thread it runs.
            let limit = decorated.as_ref().and_then(|d| d.limit.clone());
            if !lazy_steps_use_threads() {
                // No threads to pause a generator on: run it to the
                // end now and hand its values on as a stream.
                let mut interp = Interpreter::with_env(env_snapshot);
                interp.yield_collector = Some(Vec::new());
                crate::stats::Random::for_other_work().during(|| {
                    interp.within_limit(limit, |interp| {
                        interp.call_function(
                            name.as_deref(),
                            &params,
                            &body,
                            &closure_env,
                            args,
                            named,
                            span,
                        )
                    })
                })?;
                let values = interp.yield_collector.take().unwrap_or_default();
                return Ok(Value::Stream(bl_core::value::StreamValue::new(
                    "generator",
                    Box::new(values.into_iter()),
                )));
            }
            let (tx, rx) = std::sync::mpsc::sync_channel::<Value>(1);
            let failure = bl_core::value::StreamFailure::new();
            let worker_failure = failure.clone();
            crate::inherit::spawn(move || {
                let mut interp = Interpreter::with_env(env_snapshot);
                interp.yield_sender = Some(tx);
                if let Err(error) = interp.within_limit(limit, |interp| {
                    interp.call_function(
                        name.as_deref(),
                        &params,
                        &body,
                        &closure_env,
                        args,
                        named,
                        span,
                    )
                }) {
                    worker_failure.report_error(error);
                }
                // drop sender on return → receiver gets None
            });
            let iter = GeneratorIterator { rx, demand: None };
            return Ok(Value::Stream(bl_core::value::StreamValue::with_failure(
                "generator",
                Box::new(iter),
                failure,
            )));
        }
        match decorated {
            None => self.call_function(
                fn_name.as_deref(),
                params,
                body,
                closure_env,
                args,
                named,
                span,
            ),
            // A function of a package runs within the package's limit; one
            // called from code of the same package already does.
            Some(decorated)
                if decorated.limit.as_ref().is_some_and(|limit| {
                    !self
                        .package_limit
                        .as_ref()
                        .is_some_and(|current| **current == **limit)
                }) =>
            {
                let limit = decorated.limit.clone();
                self.within_limit(limit, |me| {
                    me.call_decorated(function_, decorated, args, named, span)
                })
            }
            Some(decorated) => self.call_decorated(function_, decorated, args, named, span),
        }
    }

    /// A call of a function with decorators. They are applied from the outside
    /// in: the check of the arguments, the clock, `@once`, `@memoize`, each
    /// item of a list, and the names of what it returns.
    #[inline(never)]
    fn call_decorated(
        &mut self,
        function: &bl_core::value::FunctionValue,
        decorated: &bl_core::value::Decorated,
        args: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let name = function.name.as_deref().unwrap_or("the function");
        if decorated.validate {
            self.validate_args(name, &function.params, &args, span)?;
        }
        let started = decorated.time_it.then(wall_clock).flatten();
        let result = self.call_kept(function, decorated, args, named, span);
        if let Some(started) = started {
            eprintln!(
                "time_it: {name} took {:.3} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        result
    }

    /// The result `@once` or `@memoize` has kept of an earlier call, or else
    /// that of this one, kept for the next. Nothing is locked during the call:
    /// a recursive function asks for its smaller cases meanwhile.
    fn call_kept(
        &mut self,
        function: &bl_core::value::FunctionValue,
        decorated: &bl_core::value::Decorated,
        args: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        fn lock<T>(kept: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
            // What is kept is whole also after a panic elsewhere.
            kept.lock().unwrap_or_else(|e| e.into_inner())
        }
        let keep = |value: &Value| Kept {
            value: value.clone(),
            has_function: keeps_scope(value, &|_| true),
        };
        let known = decorated.once.as_ref().and_then(|o| lock(o).clone());
        if let Some(known) = known.filter(|known| self.can_use(known)) {
            return Ok(known.value);
        }
        let result = match &decorated.memoize {
            None => self.call_each(function, decorated, args, named, span)?,
            Some(results) => {
                let key = if named.is_empty() {
                    format!("{args:?}")
                } else {
                    format!("{args:?} {named:?}")
                };
                let known = lock(results).get(&key).cloned();
                match known.filter(|known| self.can_use(known)) {
                    Some(known) => known.value,
                    None => {
                        let result = self.call_each(function, decorated, args, named, span)?;
                        lock(results).insert(key, keep(&result));
                        result
                    }
                }
            }
        };
        if let Some(once) = &decorated.once {
            *lock(once) = Some(keep(&result));
        }
        Ok(result)
    }

    /// The call itself, or with `@vectorize` one for each item of a list.
    fn call_each(
        &mut self,
        function: &bl_core::value::FunctionValue,
        decorated: &bl_core::value::Decorated,
        args: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let mut call = |args: Vec<Value>, named: Vec<(String, Value)>| {
            let (params, body) = (&function.params, &function.body);
            self.call_function(
                function.name.as_deref(),
                params,
                body,
                &function.closure_env,
                args,
                named,
                span,
            )
            .map(|result| with_names(result, &decorated.named_returns))
        };
        if !decorated.vectorize {
            return call(args, named);
        }
        let Some(Value::List(items)) = args.first().cloned() else {
            return call(args, named);
        };
        let mut results = bl_core::memory::list(items.len())?;
        for item in items.iter().cloned() {
            let mut item_args = vec![item];
            item_args.extend(args[1..].iter().cloned());
            results.push(call(item_args, named.clone())?);
        }
        Ok(Value::List(results.into()))
    }

    /// `memoize(f)`, `once(f)` and `time_it(f)` called as functions: a copy
    /// of `f` that caches, runs once or reports its time as one declared with
    /// the decorator does. These used to hand `f` back unchanged.
    fn wrap_function(
        &mut self,
        kind: &str,
        args: Vec<Value>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let Some(Value::Function(function)) = args.into_iter().next() else {
            return Err(BioLangError::type_error(
                format!("{kind}() needs a function written in BioLang (a fn or a |x| lambda)"),
                Some(span),
            ));
        };
        if function.is_generator {
            return Err(BioLangError::type_error(
                format!("{kind}() cannot wrap a generator function"),
                Some(span),
            ));
        }
        let mut wrapped = Value::Function(function);
        wrap(&mut wrapped, kind);
        Ok(wrapped)
    }

    /// The enum value `function` builds, when it is the constructor of a
    /// variant with fields: `None` for any other function.
    ///
    /// Such a variant is registered as a function with no body, named
    /// `Enum::Variant`, whose parameters are the variant's fields. Running it
    /// as a function returns nil, which is what `Circle(radius: 2)`,
    /// `shapes.Circle(2)` and `2.Circle()` used to give.
    fn build_variant(
        function: &bl_core::value::FunctionValue,
        positional: &[Value],
        named: &[(String, Value)],
        span: bl_core::span::Span,
    ) -> Option<Result<Value>> {
        let full_name = function.name.as_deref()?;
        let (enum_name, variant) = full_name.split_once("::")?;
        if !function.body.is_empty() {
            return None;
        }
        let wrong = |why: String| {
            let fields: Vec<&str> = function.params.iter().map(|p| p.name.as_str()).collect();
            Some(Err(BioLangError::type_error(
                format!("{full_name}({}) {why}", fields.join(", ")),
                Some(span),
            )))
        };
        let mut fields: Vec<Option<Value>> = vec![None; function.params.len()];
        if positional.len() > fields.len() {
            return wrong(format!(
                "takes {} value(s), but got {}",
                fields.len(),
                positional.len() + named.len()
            ));
        }
        for (slot, value) in fields.iter_mut().zip(positional) {
            *slot = Some(value.clone());
        }
        for (name, value) in named {
            let Some(index) = function.params.iter().position(|p| &p.name == name) else {
                return wrong(format!("has no field `{name}`"));
            };
            if fields[index].is_some() {
                return wrong(format!("was given `{name}` twice"));
            }
            fields[index] = Some(value.clone());
        }
        if let Some(missing) = fields.iter().position(Option::is_none) {
            return wrong(format!("is missing `{}`", function.params[missing].name));
        }
        Some(Ok(Value::EnumValue(std::sync::Arc::new(
            bl_core::value::EnumInstance {
                enum_name: enum_name.to_string(),
                variant: variant.to_string(),
                fields: fields.into_iter().flatten().collect(),
            },
        ))))
    }

    #[allow(clippy::too_many_arguments)]
    fn call_function(
        &mut self,
        name: Option<&str>,
        params: &[Param],
        body: &[Spanned<Stmt>],
        closure_env: &Option<ClosureScope>,
        positional: Vec<Value>,
        named: Vec<(String, Value)>,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        if closure_env.is_some_and(|scope| !self.env.has_scope(scope)) {
            return Err(stayed_behind(Some(span)));
        }
        // Refuse to recurse past what the stack can carry.
        //
        // Without this, a runaway recursion aborts the process: "thread
        // 'bl-main' has overflowed its stack", no BioLang error, no line number,
        // nothing catchable. The interpreter spends several Rust frames per
        // BioLang call, so the 64 MB stack in bl-cli runs out somewhere past a
        // hundred levels - shallow enough that ordinary tree recursion reaches
        // it. A limit set below that turns the crash into an ordinary error the
        // program can report, and points at the function that ran away.
        if self.call_stack.len() >= MAX_CALL_DEPTH {
            return Err(BioLangError::runtime(
                ErrorKind::RecursionLimit,
                format!(
                    "maximum recursion depth ({MAX_CALL_DEPTH}) exceeded - a function is probably calling itself without a base case"
                ),
                Some(span),
            ));
        }
        #[cfg(target_arch = "wasm32")]
        if wasm_stack_exhausted() {
            return Err(BioLangError::runtime(
                ErrorKind::RecursionLimit,
                format!(
                    "maximum recursion depth exceeded at depth {} (the WebAssembly stack is nearly full) - a function is probably calling itself without a base case",
                    self.call_stack.len()
                ),
                Some(span),
            ));
        }

        // Check if this is an enum constructor call
        // Enum constructors have names like "EnumName::VariantName" and empty body
        let func_name_for_stack = "anonymous".to_string();

        // Stack trace: push frame
        // The file the call is written in: the caller's, when the call has
        // already moved into the file of the function it calls.
        let caller = match self.switched_from.take() {
            Some(caller) => caller,
            None => self.trace_file.clone(),
        };
        let here = caller.as_deref().or(self.current_file.as_ref());
        let module = here
            .and_then(|path| self.module_sources.get(path))
            .map(|(_, source)| source.clone());
        let file = match &module {
            Some(module) => Some(module.path.clone()),
            None => self.current_file.as_ref().map(|p| p.display().to_string()),
        };
        // `span` is the call, in the caller's file: an error about the call
        // itself (a missing argument) is placed there, not in the function's.
        let call_file = match &module {
            Some(module) => SpanFile::Module(module.clone()),
            None => SpanFile::Run,
        };
        self.call_stack.push(StackFrame {
            function_name: func_name_for_stack.clone(),
            span: Some(span),
            file,
            module,
        });

        // Profiling: record start time
        let profile_start = if self.profiling.is_some() {
            Some(std::time::Instant::now())
        } else {
            None
        };

        // Create a new scope under the closure environment
        let prev = match closure_env {
            Some(scope) => self.env.push_scope_under(scope.at),
            None => self.env.push_scope(),
        };

        // Bind parameters (with rest param support)
        let mut pos_idx = 0;
        for param in params {
            if param.rest {
                // Rest param: collect all remaining positional args into a List
                let rest_vals: Vec<Value> = positional[pos_idx..].to_vec();
                self.env
                    .define(param.name.clone(), Value::List((rest_vals).into()));
                pos_idx = positional.len();
            } else {
                let val = if let Some((_, v)) = named.iter().find(|(n, _)| n == &param.name) {
                    v.clone()
                } else if pos_idx < positional.len() {
                    let v = positional[pos_idx].clone();
                    pos_idx += 1;
                    v
                } else if let Some(default) = &param.default {
                    self.eval_expr(default)?
                } else {
                    self.env.pop_scope(prev);
                    self.call_stack.pop();
                    let message = match name {
                        Some(name) => {
                            format!("{name}() is missing an argument for '{}'", param.name)
                        }
                        None => format!("missing argument '{}'", param.name),
                    };
                    let mut error =
                        BioLangError::runtime(ErrorKind::ArityError, message, Some(span));
                    error.span_file = call_file;
                    return Err(error);
                };
                self.env.define(param.name.clone(), val);
            }
        }

        // Execute body
        let result = self.exec_block(body);
        self.env.pop_scope(prev);
        self.call_stack.pop();

        // Profiling: record elapsed
        if let (Some(start), Some(ref mut prof)) = (profile_start, &mut self.profiling) {
            let elapsed = start.elapsed().as_nanos();
            let entry = prof.entry(func_name_for_stack).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += elapsed;
        }

        match result {
            Ok(val) => Ok(val),
            Err(e) if e.kind == ErrorKind::Return => {
                Ok(e.return_value.map(|v| *v).unwrap_or(Value::Nil))
            }
            // A `break` or `continue` cannot reach a loop in the caller: the
            // loop it was written for would have caught it.
            Err(e) if matches!(e.kind, ErrorKind::Break | ErrorKind::Continue) => {
                let mut e = misplaced_control_flow(e);
                if e.call_stack.is_empty() && !self.call_stack.is_empty() {
                    e.call_stack = self.call_stack.clone();
                }
                Err(e)
            }
            Err(mut e) => {
                // Attach stack trace to error
                if e.call_stack.is_empty() && !self.call_stack.is_empty() {
                    e.call_stack = self.call_stack.clone();
                }
                Err(e)
            }
        }
    }

    /// Handle higher-order function builtins (map, filter, reduce, sort).
    #[inline(never)]
    fn call_hof(&mut self, name: &str, args: &[Arg], span: bl_core::span::Span) -> Result<Value> {
        match name {
            // `case_when(pred, value, pred, value, ...)` — the first value whose
            // predicate holds.
            //
            // It was registered as a builtin and listed on the method and UFCS
            // dispatch paths, but never on the plain-call one and never given an
            // implementation here. A direct call fell through to the bio
            // dispatcher and died with "unknown bio builtin 'case_when'", while
            // the piped form reached this function, matched nothing, and hit the
            // `unreachable!()` at the bottom — a panic, from a builtin the
            // metadata advertises and the docs demonstrate.
            //
            // Both spellings are documented, so both work. Piping supplies a
            // subject as the leading argument, leaving an odd count; a plain
            // call has none and an even one. Predicates receive the subject,
            // which is what lets the documented `|_| ...` form ignore it and
            // close over a row instead.
            "case_when" => {
                if args.len() < 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "case_when() takes pairs of (predicate, value)",
                        Some(span),
                    ));
                }
                let (subject, pairs) = if args.len() % 2 == 1 {
                    (self.eval_expr(&args[0].value)?, &args[1..])
                } else {
                    (Value::Nil, args)
                };
                for pair in pairs.chunks(2) {
                    let [test, outcome] = pair else {
                        return Err(BioLangError::runtime(
                            ErrorKind::ArityError,
                            "case_when() needs a value for every predicate",
                            Some(span),
                        ));
                    };
                    let predicate = self.eval_expr(&test.value)?;
                    let holds = match &predicate {
                        Value::Function(_) | Value::NativeFunction { .. } => self
                            .call_value(&predicate, vec![subject.clone()], span)?
                            .is_truthy(),
                        other => other.is_truthy(),
                    };
                    if holds {
                        return self.eval_expr(&outcome.value);
                    }
                }
                Ok(Value::Nil)
            }
            "map" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "map() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                let list = ranges_as_lists(self.eval_expr(&args[0].value)?);
                let func = self.eval_expr(&args[1].value)?;
                if let Some(result) = self.parallel_call("map", &list, &func, span) {
                    return result;
                }
                if let Value::Table(t) = &list {
                    let mut result = Vec::new();
                    for i in 0..t.num_rows() {
                        let row_rec = Value::Record((t.row_to_record(i)).into());
                        bl_core::memory::room(&mut result, "the result")?;
                        result.push(self.call_value(&func, vec![row_rec], span)?);
                    }
                    return Ok(Value::List((result).into()));
                }
                let is_stream = matches!(&list, Value::Stream(_));
                let mut result = Vec::new();
                match list {
                    Value::List(l) => {
                        for item in l.iter() {
                            bl_core::memory::room(&mut result, "the result")?;
                            result.push(self.call_value(&func, vec![item.clone()], span)?);
                        }
                    }
                    Value::Stream(s) => {
                        while let Some(item) = s.next_checked()? {
                            bl_core::memory::room(&mut result, "the result")?;
                            result.push(self.call_value(&func, vec![item], span)?);
                        }
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "map() first argument must be List, Stream, or Table, got {}",
                                other.type_of()
                            ),
                            Some(span),
                        ))
                    }
                }
                if is_stream {
                    Ok(Value::Stream(bl_core::value::StreamValue::from_list(
                        "map", result,
                    )))
                } else {
                    Ok(Value::List((result).into()))
                }
            }
            "filter" => {
                if args.len() != 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "filter() takes exactly 2 arguments (collection, fn)",
                        Some(span),
                    ));
                }
                let list = ranges_as_lists(self.eval_expr(&args[0].value)?);
                let func = self.eval_expr(&args[1].value)?;
                if let Some(result) = self.parallel_call("filter", &list, &func, span) {
                    return result;
                }
                if let Value::Table(t) = &list {
                    let columns = t.columns.clone();
                    let mut kept_rows = Vec::new();
                    for i in 0..t.num_rows() {
                        let row_rec = Value::Record((t.row_to_record(i)).into());
                        let keep = self.call_value(&func, vec![row_rec], span)?;
                        if keep.is_truthy() {
                            kept_rows.push(t.rows[i].clone());
                        }
                    }
                    // Keeps the variable dictionary, as filter_by does.
                    return Ok(Value::Table(
                        bl_core::value::Table::new(columns, kept_rows).with_meta(t.meta.clone()),
                    ));
                }
                let is_stream = matches!(&list, Value::Stream(_));
                let mut result = Vec::new();
                match list {
                    Value::List(l) => {
                        for item in l.iter() {
                            let keep = self.call_value(&func, vec![item.clone()], span)?;
                            if keep.is_truthy() {
                                bl_core::memory::room(&mut result, "the result")?;
                                result.push(item.clone());
                            }
                        }
                    }
                    Value::Stream(s) => {
                        while let Some(item) = s.next_checked()? {
                            let keep = self.call_value(&func, vec![item.clone()], span)?;
                            if keep.is_truthy() {
                                bl_core::memory::room(&mut result, "the result")?;
                                result.push(item);
                            }
                        }
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "filter() first argument must be List, Stream, or Table, got {}",
                                other.type_of()
                            ),
                            Some(span),
                        ))
                    }
                }
                if is_stream {
                    Ok(Value::Stream(bl_core::value::StreamValue::from_list(
                        "filter", result,
                    )))
                } else {
                    Ok(Value::List((result).into()))
                }
            }
            "reduce" => {
                if args.len() < 2 || args.len() > 3 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "reduce() takes 2-3 arguments (collection, fn[, initial])",
                        Some(span),
                    ));
                }
                let list = rows_as_lists(ranges_as_lists(self.eval_expr(&args[0].value)?));
                let second = self.eval_expr(&args[1].value)?;
                let third = match args.get(2) {
                    Some(arg) => Some(self.eval_expr(&arg.value)?),
                    None => None,
                };
                // reduce(collection, fn, initial) or reduce(collection, initial, fn),
                // as the piped form already takes.
                let (func, initial) = match third {
                    Some(third) if !second.is_callable() => (third, Some(second)),
                    third => (second, third),
                };
                match list {
                    Value::List(items) => {
                        let (mut acc, start) = if let Some(initial) = initial {
                            (initial, 0)
                        } else {
                            if items.is_empty() {
                                return Err(BioLangError::runtime(
                                    ErrorKind::TypeError,
                                    "reduce() on empty list requires initial value",
                                    Some(span),
                                ));
                            }
                            (items[0].clone(), 1)
                        };
                        for item in &items[start..] {
                            acc = self.call_value(&func, vec![acc, item.clone()], span)?;
                        }
                        Ok(acc)
                    }
                    Value::Stream(s) => {
                        let mut acc = if let Some(initial) = initial {
                            initial
                        } else {
                            match s.next_checked()? {
                                Some(v) => v,
                                None => {
                                    return Err(BioLangError::runtime(
                                        ErrorKind::TypeError,
                                        "reduce() on empty stream requires initial value",
                                        Some(span),
                                    ))
                                }
                            }
                        };
                        while let Some(item) = s.next_checked()? {
                            acc = self.call_value(&func, vec![acc, item], span)?;
                        }
                        Ok(acc)
                    }
                    other => Err(BioLangError::type_error(
                        format!(
                            "reduce() first argument must be List, Table or Stream, got {}",
                            other.type_of()
                        ),
                        Some(span),
                    )),
                }
            }
            "sort" => {
                if args.is_empty() || args.len() > 2 {
                    return Err(BioLangError::runtime(
                        ErrorKind::ArityError,
                        "sort() takes 1-2 arguments (list[, compare_fn])",
                        Some(span),
                    ));
                }
                let list = ranges_as_lists(self.eval_expr(&args[0].value)?);
                let mut items = match list {
                    Value::List(l) => l,
                    // A Set sorts into a List.
                    Value::Set(s) => Arc::new(s),
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "sort() first argument must be List or Set, got {}",
                                other.type_of()
                            ),
                            Some(span),
                        ))
                    }
                };

                if args.len() == 2 {
                    let func = self.eval_expr(&args[1].value)?;
                    items = self
                        .sort_compared(items.to_vec(), &func, "sort", span)?
                        .into();
                } else {
                    // Default sort
                    bl_core::sorting::sort_alike(Arc::make_mut(&mut items).as_mut_slice())
                        .map_err(|mut e| {
                            e.span.get_or_insert(span);
                            e
                        })?;
                }
                Ok(Value::List(items))
            }
            // Everything else routed here by the HOF gate is handled by the
            // value-based dispatcher: evaluate the args and delegate.
            _ => {
                let mut vals = Vec::new();
                for arg in args {
                    vals.push(self.eval_expr(&arg.value)?);
                }
                self.call_hof_with_values(name, vals, span)
            }
        }
    }

    fn eval_binary(
        &mut self,
        op: BinaryOp,
        lhs: &Value,
        rhs: &Value,
        span: bl_core::span::Span,
    ) -> Result<Value> {
        // Try built-in operations first
        let result = match op {
            BinaryOp::Add => match (lhs, rhs) {
                (Value::Int(a), Value::Int(b)) => a
                    .checked_add(*b)
                    .map(Value::Int)
                    .ok_or_else(|| overflow("+", span)),
                (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
                (Value::Int(a), Value::Float(b)) => Ok(Value::Float(*a as f64 + b)),
                (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a + *b as f64)),
                (Value::Str(a), Value::Str(b)) => {
                    bl_core::memory::ensure(a.len() + b.len(), "the joined text")?;
                    Ok(Value::Str([a.as_str(), b.as_str()].concat()))
                }
                (Value::List(a), Value::List(b)) => {
                    let items = a.len() + b.len();
                    bl_core::memory::ensure(
                        items.saturating_mul(std::mem::size_of::<Value>()),
                        "the joined list",
                    )?;
                    let mut result = bl_core::memory::copy(a)?;
                    result.extend(b.iter().cloned());
                    Ok(Value::List(result.into()))
                }
                _ => {
                    let mut err = BioLangError::type_error(
                        format!("cannot add {} and {}", lhs.type_of(), rhs.type_of()),
                        Some(span),
                    );
                    // Suggest type conversion for common Str + number mismatches
                    match (lhs, rhs) {
                        (Value::Str(_), Value::Int(_) | Value::Float(_))
                        | (Value::Int(_) | Value::Float(_), Value::Str(_)) => {
                            err = err.with_suggestion(
                                "use int() or float() to convert strings to numbers, or str() to convert numbers to strings",
                            );
                        }
                        _ => {}
                    }
                    Err(err)
                }
            },
            BinaryOp::Sub => numeric_op(lhs, rhs, i64::checked_sub, |a, b| a - b, "-", span),
            BinaryOp::Mul => match (lhs, rhs) {
                // String repeat: "ATG" * 3
                (Value::Str(s), Value::Int(n)) | (Value::Int(n), Value::Str(s)) if *n >= 0 => {
                    let n = usize::try_from(*n).unwrap_or(usize::MAX);
                    let total = s.len().saturating_mul(n);
                    bl_core::memory::ensure(total, "the repeated text")?;
                    Ok(Value::Str(s.repeat(n)))
                }
                _ => numeric_op(lhs, rhs, i64::checked_mul, |a, b| a * b, "*", span),
            },
            BinaryOp::Pow => match (lhs, rhs) {
                (Value::Int(a), Value::Int(b)) if *b >= 0 => u32::try_from(*b)
                    .ok()
                    .and_then(|exponent| a.checked_pow(exponent))
                    .map(Value::Int)
                    .ok_or_else(|| overflow("**", span)),
                (Value::Int(a), Value::Int(b)) => Ok(Value::Float((*a as f64).powf(*b as f64))),
                (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a.powf(*b))),
                (Value::Int(a), Value::Float(b)) => Ok(Value::Float((*a as f64).powf(*b))),
                (Value::Float(a), Value::Int(b)) => Ok(Value::Float(a.powf(*b as f64))),
                _ => Err(BioLangError::type_error(
                    format!(
                        "cannot exponentiate {} and {}",
                        lhs.type_of(),
                        rhs.type_of()
                    ),
                    Some(span),
                )),
            },
            BinaryOp::Div => {
                // Check for division by zero
                match rhs {
                    Value::Int(0) => {
                        return Err(BioLangError::runtime(
                            ErrorKind::DivisionByZero,
                            "division by zero",
                            Some(span),
                        ))
                    }
                    Value::Float(f) if *f == 0.0 => {
                        return Err(BioLangError::runtime(
                            ErrorKind::DivisionByZero,
                            "division by zero",
                            Some(span),
                        ))
                    }
                    _ => {}
                }
                // `/` divides as R, Python 3 and JavaScript do: 5 / 2 is 2.5.
                // idiv() is the Int division that rounds toward zero.
                if let (Value::Int(a), Value::Int(b)) = (lhs, rhs) {
                    return Ok(Value::Float(*a as f64 / *b as f64));
                }
                numeric_op(lhs, rhs, i64::checked_div, |a, b| a / b, "/", span)
            }
            BinaryOp::Mod => {
                if let Value::Int(0) = rhs {
                    return Err(BioLangError::runtime(
                        ErrorKind::DivisionByZero,
                        "modulo by zero",
                        Some(span),
                    ));
                }
                numeric_op(
                    lhs,
                    rhs,
                    |a, b| Some(a.wrapping_rem(b)),
                    |a, b| a % b,
                    "%",
                    span,
                )
            }
            BinaryOp::Eq => Ok(Value::Bool(lhs == rhs)),
            BinaryOp::Neq => Ok(Value::Bool(lhs != rhs)),
            BinaryOp::Lt => compare_op(lhs, rhs, |o| o.is_lt(), span),
            BinaryOp::Gt => compare_op(lhs, rhs, |o| o.is_gt(), span),
            BinaryOp::Le => compare_op(lhs, rhs, |o| o.is_le(), span),
            BinaryOp::Ge => compare_op(lhs, rhs, |o| o.is_ge(), span),
            BinaryOp::BitAnd => match (lhs, rhs) {
                (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
                _ => Err(BioLangError::type_error(
                    format!("cannot bitwise AND {} and {}", lhs.type_of(), rhs.type_of()),
                    Some(span),
                )),
            },
            BinaryOp::BitXor => match (lhs, rhs) {
                (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a ^ b)),
                _ => Err(BioLangError::type_error(
                    format!("cannot bitwise XOR {} and {}", lhs.type_of(), rhs.type_of()),
                    Some(span),
                )),
            },
            BinaryOp::Shl => match (lhs, rhs) {
                (Value::Int(a), Value::Int(b)) => u32::try_from(*b)
                    .ok()
                    .and_then(|amount| a.checked_shl(amount))
                    .map(Value::Int)
                    .ok_or_else(|| overflow("<<", span)),
                _ => Err(BioLangError::type_error(
                    format!("cannot shift {} and {}", lhs.type_of(), rhs.type_of()),
                    Some(span),
                )),
            },
            BinaryOp::Shr => match (lhs, rhs) {
                (Value::Int(a), Value::Int(b)) => u32::try_from(*b)
                    .ok()
                    .and_then(|amount| a.checked_shr(amount))
                    .map(Value::Int)
                    .ok_or_else(|| overflow(">>", span)),
                _ => Err(BioLangError::type_error(
                    format!("cannot shift {} and {}", lhs.type_of(), rhs.type_of()),
                    Some(span),
                )),
            },
            BinaryOp::Concat => match (lhs, rhs) {
                (Value::List(a), Value::List(b)) => {
                    let mut result = bl_core::memory::copy(a)?;
                    result.extend(b.iter().cloned());
                    Ok(Value::List(result.into()))
                }
                (Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{a}{b}"))),
                (Value::DNA(a), Value::DNA(b)) => Ok(Value::DNA(bl_core::value::BioSequence {
                    data: format!("{}{}", a.data, b.data),
                })),
                (Value::RNA(a), Value::RNA(b)) => Ok(Value::RNA(bl_core::value::BioSequence {
                    data: format!("{}{}", a.data, b.data),
                })),
                (Value::Protein(a), Value::Protein(b)) => {
                    Ok(Value::Protein(bl_core::value::BioSequence {
                        data: format!("{}{}", a.data, b.data),
                    }))
                }
                // Rows of one table then the other, as concat() does.
                (Value::Table(_), Value::Table(_)) => {
                    crate::table_ops::call_table_builtin("concat", vec![lhs.clone(), rhs.clone()])
                }
                _ => Err(BioLangError::type_error(
                    format!(
                        "cannot concatenate {} and {} (++ requires matching types)",
                        lhs.type_of(),
                        rhs.type_of()
                    ),
                    Some(span),
                )),
            },
            BinaryOp::And | BinaryOp::Or => {
                unreachable!("short-circuit handled in eval_expr")
            }
        };

        // If built-in failed, try operator overloading via impl methods
        if result.is_err() {
            let op_name = match op {
                BinaryOp::Add => "add",
                BinaryOp::Sub => "sub",
                BinaryOp::Mul => "mul",
                BinaryOp::Div => "div",
                BinaryOp::Mod => "mod_",
                BinaryOp::Pow => "pow",
                BinaryOp::Eq => "eq",
                BinaryOp::Lt => "lt",
                BinaryOp::Gt => "gt",
                BinaryOp::BitAnd => "bit_and",
                BinaryOp::BitXor => "bit_xor",
                BinaryOp::Shl => "shl",
                BinaryOp::Shr => "shr",
                BinaryOp::Concat => "concat",
                _ => return result,
            };
            let type_name = self.runtime_type_name(lhs);
            let impl_key = format!("__impl_{type_name}_{op_name}");
            if let Some(func) = self.env.lookup(&impl_key).cloned() {
                if let Value::Function(function_) = &func {
                    return self.invoke_function(
                        function_,
                        vec![lhs.clone(), rhs.clone()],
                        vec![],
                        span,
                    );
                }
            }
        }

        result
    }

    /// Get the runtime type name for UFCS trait dispatch.
    fn runtime_type_name(&self, val: &Value) -> String {
        match val {
            Value::Record(map) => {
                // Check for struct identity
                if let Some(Value::Str(name)) = map.get("__struct") {
                    return name.clone();
                }
                "Record".to_string()
            }
            other => format!("{}", other.type_of()),
        }
    }

    /// `Name(...)` for a declared struct: positional values fill the fields
    /// in declaration order, named ones fill the field they name, and a field
    /// left out takes its default.
    fn call_struct_constructor(
        &mut self,
        struct_name: &str,
        params: &[Param],
        args: &[Value],
        named: &[(String, Value)],
        span: bl_core::span::Span,
    ) -> Result<Value> {
        let fields: Vec<(String, Option<Value>)> = match self.struct_fields(struct_name) {
            Some(fields) => fields,
            // The declaration's metadata is always defined next to the
            // constructor; this only guards against a shadowed marker.
            None => {
                let mut fields = Vec::with_capacity(params.len());
                for param in params {
                    let default = match &param.default {
                        Some(expr) => Some(self.eval_expr(expr)?),
                        None => None,
                    };
                    fields.push((param.name.clone(), default));
                }
                fields
            }
        };
        build_struct(struct_name, &fields, args.to_vec(), named.to_vec(), span)
    }

    /// The fields of the struct declared as `name`, each with its default
    /// (evaluated once, when the struct was declared), or `None` when no
    /// struct by that name has been declared.
    fn struct_fields(&self, name: &str) -> Option<Vec<(String, Option<Value>)>> {
        let Some(Value::Record(meta)) = self.env.lookup(&format!("__struct_{name}")) else {
            return None;
        };
        let Some(Value::List(fields)) = meta.get("fields") else {
            return None;
        };
        Some(
            fields
                .iter()
                .filter_map(|field| match field {
                    Value::Record(field) => {
                        let Some(Value::Str(field_name)) = field.get("name") else {
                            return None;
                        };
                        let has_default =
                            matches!(field.get("has_default"), Some(Value::Bool(true)));
                        let default = if has_default {
                            Some(field.get("default").cloned().unwrap_or(Value::Nil))
                        } else {
                            None
                        };
                        Some((field_name.clone(), default))
                    }
                    _ => None,
                })
                .collect(),
        )
    }

    /// The enum `name` is a unit variant of, when the name in scope is one.
    fn unit_variant(&self, name: &str) -> Option<String> {
        match self.env.lookup(name) {
            Some(Value::EnumValue(found)) if found.variant == name && found.fields.is_empty() => {
                Some(found.enum_name.clone())
            }
            _ => None,
        }
    }

    fn pattern_matches(&mut self, pattern: &Pattern, value: &Value) -> Result<bool> {
        match pattern {
            Pattern::Wildcard => Ok(true),
            // A name that is a unit variant in scope (`Red`) matches only that
            // variant of that enum. Any other name matches and binds.
            Pattern::Ident(name) => Ok(match self.unit_variant(name) {
                Some(wanted) => matches!(
                    value,
                    Value::EnumValue(found)
                        if found.variant == *name
                            && found.enum_name == wanted
                            && found.fields.is_empty()
                ),
                None => true,
            }),
            Pattern::Literal(lit) => {
                let lit_val = self.eval_expr(lit)?;
                Ok(lit_val == *value)
            }
            Pattern::EnumVariant { variant, bindings } => {
                if let Value::EnumValue(enumvalue_) = value {
                    let bl_core::value::EnumInstance {
                        variant: vname,
                        fields,
                        ..
                    } = &**enumvalue_;
                    Ok(vname == variant && fields.len() == bindings.len())
                } else {
                    Ok(false)
                }
            }
            Pattern::TypePattern { type_name, .. } => {
                let val_type = format!("{}", value.type_of());
                Ok(val_type == *type_name)
            }
            Pattern::Or(alternatives) => {
                for alt in alternatives {
                    if self.pattern_matches(&alt.node, value)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
        }
    }
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether `value` can be called like a function.
fn is_callable(value: &Value) -> bool {
    matches!(
        value,
        Value::Function(_)
            | Value::NativeFunction { .. }
            | Value::PluginFunction(_)
            | Value::CompiledClosure(_)
    )
}

/// Changes what a call of `func` does. A function that is not run by the
/// interpreter, such as one of `@compile`, cannot be changed, and says so.
fn decorate(
    func: &mut Value,
    decorator: &str,
    change: impl FnOnce(&mut bl_core::value::Decorated),
) {
    match func {
        Value::Function(function) => change(
            Arc::make_mut(function)
                .decorated
                .get_or_insert_with(Default::default),
        ),
        other => bl_core::warnings::warn_once(&format!(
            "@{decorator} has no effect above a decorator that gives a {}",
            other.type_of()
        )),
    }
}

/// `@memoize`, `@once` and `@time_it`, or the functions of those names. What
/// is kept starts empty, apart from that of the function wrapped.
fn wrap(func: &mut Value, kind: &str) {
    decorate(func, kind, |d| match kind {
        "memoize" => d.memoize = Some(Arc::default()),
        "once" => d.once = Some(Arc::default()),
        _ => d.time_it = true,
    });
}

/// A tuple or list as a record of the names the function gives its returns.
fn with_names(result: Value, names: &[String]) -> Value {
    let items = match &result {
        _ if names.is_empty() => return result,
        Value::Tuple(items) => items.as_slice(),
        Value::List(items) => items.as_slice(),
        _ => return result,
    };
    let mut record = RecordMap::new();
    for (i, name) in names.iter().enumerate() {
        record.insert(name.clone(), items.get(i).cloned().unwrap_or(Value::Nil));
    }
    Value::Record(record.into())
}

/// The time now, where there is a clock to read: the browser build has none
/// that `Instant` can use.
fn wall_clock() -> Option<std::time::Instant> {
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(std::time::Instant::now())
    }
}

/// A builtin knows what went wrong but not where it was called from.
fn at_call(mut error: BioLangError, span: bl_core::span::Span) -> BioLangError {
    if error.span.is_none() {
        error.span = Some(span);
    }
    error
}

/// The `workers` of `@parallel(workers: n)`.
fn worker_count(value: &Value, span: bl_core::span::Span) -> Result<usize> {
    let count = match value {
        Value::Int(n) => usize::try_from(*n).ok(),
        Value::Float(x) if x.fract() == 0.0 && (1.0..=512.0).contains(x) => Some(*x as usize),
        _ => None,
    };
    count.filter(|n| (1..=512).contains(n)).ok_or_else(|| {
        BioLangError::type_error(
            format!("@parallel: workers must be a whole number from 1 to 512, got {value}"),
            Some(span),
        )
    })
}

/// Every marker a declaration records beside the name it declares, as
/// `{prefix}{name}`. `from ... import name` brings these along with the name.
const NAME_MARKER_PREFIXES: [&str; 5] = [
    "__const_",
    "__struct_",
    "__struct_ctor_",
    "__trait_",
    "__type_alias_",
];

/// The builtins that take closures and read their arguments as written (see
/// `call_hof`), when called directly by name.
fn is_written_args_hof(name: &str) -> bool {
    matches!(
        name,
        "map"
            | "filter"
            | "reduce"
            | "sort"
            | "mutate"
            | "summarize"
            | "flat_map"
            | "scan"
            | "mat_map"
            | "any"
            | "all"
            | "none"
            | "find"
            | "find_index"
            | "try_call"
            | "take_while"
            | "ode_solve"
            | "nls"
            | "par_map"
            | "par_filter"
            | "prop_test"
            | "await_all"
            | "stream_batch"
            | "scatter_by"
            | "bench"
            | "each"
            | "tap"
            | "inspect"
            | "group_apply"
            | "partition"
            | "sort_by"
            | "case_when"
            | "count_if"
    )
}

/// An instance of the struct `name`, whose fields (in declaration order, each
/// with its default if it has one) are `fields`: `positional` fills them in
/// order and `named` fills the one each names. A field given no value takes
/// its default; one with no default is an error, as is a value for a field
/// the struct does not have or two values for one field.
fn build_struct(
    name: &str,
    fields: &[(String, Option<Value>)],
    positional: Vec<Value>,
    named: Vec<(String, Value)>,
    span: bl_core::span::Span,
) -> Result<Value> {
    let field_list = || {
        fields
            .iter()
            .map(|(field, _)| field.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if positional.len() > fields.len() {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            format!(
                "struct {name} has {} field(s) ({}), but got {} values",
                fields.len(),
                field_list(),
                positional.len()
            ),
            Some(span),
        ));
    }
    let mut slots: Vec<Option<Value>> = vec![None; fields.len()];
    for (slot, value) in slots.iter_mut().zip(positional) {
        *slot = Some(value);
    }
    for (field, value) in named {
        let Some(index) = fields.iter().position(|(declared, _)| *declared == field) else {
            return Err(BioLangError::type_error(
                format!(
                    "struct {name} has no field '{field}' (fields: {})",
                    field_list()
                ),
                Some(span),
            ));
        };
        if slots[index].is_some() {
            return Err(BioLangError::type_error(
                format!("struct {name}: field '{field}' was given twice"),
                Some(span),
            ));
        }
        slots[index] = Some(value);
    }
    let mut record = RecordMap::new();
    record.insert("__struct".to_string(), Value::Str(name.to_string()));
    for ((field, default), slot) in fields.iter().zip(slots) {
        let value = match (slot, default) {
            (Some(value), _) => value,
            (None, Some(default)) => default.clone(),
            (None, None) => {
                return Err(BioLangError::runtime(
                    ErrorKind::ArityError,
                    format!("struct {name}: missing field '{field}'"),
                    Some(span),
                ))
            }
        };
        record.insert(field.clone(), value);
    }
    Ok(Value::Record(record.into()))
}

/// `return`, `break` and `continue` travel as errors until the function or
/// loop they belong to catches them. One that reaches the top of a program, or
/// (for `break` and `continue`) the edge of a function, had nothing to belong
/// to, and used to be reported as `Break: break` or a bare `Return:`. Say what
/// is wrong instead. A top-level `return` is an error rather than a way to end
/// a script early, because `exit()` already does that and a `return` that was
/// meant to be inside a function should not silently stop the program.
fn misplaced_control_flow(error: BioLangError) -> BioLangError {
    let message = match error.kind {
        ErrorKind::Return => "'return' outside a function",
        ErrorKind::Break => "'break' outside a loop",
        ErrorKind::Continue => "'continue' outside a loop",
        _ => return error,
    };
    let mut misplaced = BioLangError::new(ErrorKind::ControlFlow, message, error.span);
    misplaced.span_file = error.span_file;
    misplaced.call_stack = error.call_stack;
    if error.kind == ErrorKind::Return {
        misplaced
            .with_suggestion("to stop a script early, call exit() — return only leaves a function")
    } else {
        misplaced
    }
}

/// Integers are 64-bit and do not wrap: a result that does not fit is an
/// error, where it used to be a silently wrong number.
fn overflow(operation: &str, span: bl_core::span::Span) -> BioLangError {
    BioLangError::type_error(
        format!(
            "integer overflow in '{operation}': the result does not fit in a 64-bit Int. \
             Use a Float (for example 2.0 ** 64) if an approximate value is enough."
        ),
        Some(span),
    )
}

fn numeric_op(
    lhs: &Value,
    rhs: &Value,
    int_op: fn(i64, i64) -> Option<i64>,
    float_op: fn(f64, f64) -> f64,
    op_name: &str,
    span: bl_core::span::Span,
) -> Result<Value> {
    match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => int_op(*a, *b)
            .map(Value::Int)
            .ok_or_else(|| overflow(op_name, span)),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(float_op(*a, *b))),
        (Value::Int(a), Value::Float(b)) => Ok(Value::Float(float_op(*a as f64, *b))),
        (Value::Float(a), Value::Int(b)) => Ok(Value::Float(float_op(*a, *b as f64))),
        _ => Err(BioLangError::type_error(
            format!(
                "cannot apply '{op_name}' to {} and {}",
                lhs.type_of(),
                rhs.type_of()
            ),
            Some(span),
        )),
    }
}

fn compare_op(
    lhs: &Value,
    rhs: &Value,
    pred: fn(std::cmp::Ordering) -> bool,
    span: bl_core::span::Span,
) -> Result<Value> {
    // Nil compared to anything → false (useful for missing VCF fields, etc.)
    if matches!(lhs, Value::Nil) || matches!(rhs, Value::Nil) {
        return Ok(Value::Bool(false));
    }
    // Auto-unwrap single-element lists; for multi-element, compare first element.
    // This supports VCF INFO fields like AF=0.35,0.10 where v.info.AF is a List.
    let lhs = match lhs {
        Value::List(items) if !items.is_empty() => &items[0],
        other => other,
    };
    let rhs = match rhs {
        Value::List(items) if !items.is_empty() => &items[0],
        other => other,
    };
    // A comparison with NaN has no ordering, and every ordered comparison
    // with it is false. Treating it as "equal" made `NaN <= x` true.
    let numbers = |a: f64, b: f64| a.partial_cmp(&b);
    let ordering = match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
        (Value::Float(a), Value::Float(b)) => numbers(*a, *b),
        (Value::Int(a), Value::Float(b)) => numbers(*a as f64, *b),
        (Value::Float(a), Value::Int(b)) => numbers(*a, *b as f64),
        (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
        _ => {
            return Err(BioLangError::type_error(
                format!("cannot compare {} and {}", lhs.type_of(), rhs.type_of()),
                Some(span),
            ))
        }
    };
    Ok(Value::Bool(ordering.is_some_and(pred)))
}

fn check_arity(name: &str, arity: &Arity, count: usize, span: bl_core::span::Span) -> Result<()> {
    let ok = match arity {
        Arity::Exact(n) => count == *n,
        Arity::AtLeast(n) => count >= *n,
        Arity::Range(min, max) => count >= *min && count <= *max,
    };
    if !ok {
        let expected = match arity {
            Arity::Exact(n) => format!("{n}"),
            Arity::AtLeast(n) => format!("at least {n}"),
            Arity::Range(min, max) => format!("{min}-{max}"),
        };
        Err(BioLangError::runtime(
            ErrorKind::ArityError,
            format!("{name}() expected {expected} arguments, got {count}"),
            Some(span),
        ))
    } else {
        Ok(())
    }
}

/// Produce a short human-readable label for a statement (used in verbose mode).
fn verbose_stmt_label(stmt: &Stmt) -> String {
    match stmt {
        Stmt::Let { name, .. } => format!("let {name}"),
        Stmt::Const { name, .. } => format!("const {name}"),
        Stmt::Assign { name, .. } => format!("{name} = ..."),
        Stmt::Expr(expr) => verbose_expr_label(&expr.node),
        Stmt::Fn { name, .. } => format!("fn {name}()"),
        Stmt::Return { .. } => "return".into(),
        Stmt::While { .. } => "while ...".into(),
        Stmt::For { pattern, .. } => format!("for {pattern:?} in ..."),
        Stmt::Import { path, .. } => format!("import \"{path}\""),
        Stmt::Break => "break".into(),
        Stmt::Continue => "continue".into(),
        _ => "...".into(),
    }
}

/// Resolve a slice index, handling negative indices (Python-style).
/// Where index `i` falls in a collection of `len` items: counted from the
/// start when it is 0 or more, from the end when it is negative (-1 is the
/// last item). `None` when it falls outside.
fn index_in(i: i64, len: usize) -> Option<usize> {
    let at = if i < 0 {
        (len as i64).checked_add(i)?
    } else {
        i
    };
    (0..len as i64).contains(&at).then_some(at as usize)
}

/// The error for index `i` outside a collection of `len` items, reporting the
/// index as it was written. A negative one used to be shown after it had
/// wrapped around as an unsigned number: `index 18446744073709551613`.
fn out_of_bounds(i: i64, len: usize, what: &str, span: bl_core::span::Span) -> BioLangError {
    BioLangError::runtime(
        ErrorKind::IndexOutOfBounds,
        format!("{what}index {i} out of bounds (len {len})"),
        Some(span),
    )
}

/// The part of a collection of `len` items that `xs[start..end]` (or
/// `start..=end`) selects, as a range of positions that is always valid:
/// negative bounds count from the end, as an index does, and bounds past
/// either end are clamped, so a range reaching outside selects what is there.
fn range_bounds(start: i64, end: i64, inclusive: bool, len: usize) -> (usize, usize) {
    let len = len as i64;
    let from_end = |bound: i64| if bound < 0 { len + bound } else { bound };
    let start = from_end(start).clamp(0, len);
    let end = from_end(end)
        .saturating_add(i64::from(inclusive))
        .clamp(0, len);
    (start as usize, end.max(start) as usize)
}

fn resolve_slice_index(idx: i64, len: i64) -> i64 {
    if idx < 0 {
        (len + idx).max(0)
    } else {
        idx.min(len)
    }
}

fn verbose_expr_label(expr: &Expr) -> String {
    match expr {
        Expr::Call { callee, .. } => {
            let fname = verbose_expr_label(&callee.node);
            format!("{fname}()")
        }
        Expr::Pipe { left, right } => {
            let l = verbose_expr_label(&left.node);
            let r = verbose_expr_label(&right.node);
            format!("{l} |> {r}")
        }
        Expr::PipeInto { value, name } => {
            let v = verbose_expr_label(&value.node);
            format!("{v} |> into {name}")
        }
        Expr::Ident(name) => name.clone(),
        Expr::Field { object, field, .. } => {
            format!("{}.{field}", verbose_expr_label(&object.node))
        }
        _ => "expr".into(),
    }
}

/// Recognise `name = name + rhs` and hand back `rhs`.
fn self_appending_add<'a>(name: &str, value: &'a Spanned<Expr>) -> Option<&'a Spanned<Expr>> {
    let Expr::Binary {
        op: BinaryOp::Add,
        left,
        right,
    } = &value.node
    else {
        return None;
    };
    match &left.node {
        Expr::Ident(first) if first == name => Some(right),
        _ => None,
    }
}

/// Recognise `name = push(name, item)` and hand back the item expression.
///
/// Only the exact shape qualifies: two positional arguments, no names, no
/// spread, and the first naming the same binding being assigned. Anything else
/// takes the ordinary path.
fn self_appending_push<'a>(name: &str, value: &'a Spanned<Expr>) -> Option<&'a Spanned<Expr>> {
    let Expr::Call { callee, args } = &value.node else {
        return None;
    };
    let Expr::Ident(func) = &callee.node else {
        return None;
    };
    if func != "push" || args.len() != 2 {
        return None;
    }
    if args.iter().any(|a| a.name.is_some() || a.spread) {
        return None;
    }
    match &args[0].value.node {
        Expr::Ident(first) if first == name => Some(&args[1].value),
        _ => None,
    }
}

/// A range given to `map`, `filter`, `each`, `flat_map` and the other
/// higher-order functions is the list of its numbers, as it is in a `for`
/// loop. `0..3 |> map(f)` used to fail with "requires List".
/// A table as the list of its rows, each a record.
fn rows_as_lists(value: Value) -> Value {
    match value {
        Value::Table(table) => Value::List(
            (0..table.rows.len())
                .map(|i| Value::Record(table.row_to_record(i).into()))
                .collect::<Vec<_>>()
                .into(),
        ),
        other => other,
    }
}

fn ranges_as_lists(value: Value) -> Value {
    match value {
        Value::Range {
            start,
            end,
            inclusive,
        } => {
            let stop = if inclusive { end + 1 } else { end };
            Value::List((start..stop).map(Value::Int).collect::<Vec<_>>().into())
        }
        other => other,
    }
}

#[cfg(test)]
mod lazy_steps_without_threads {
    use super::*;

    /// Runs `code` the way a browser build does, where no thread can start.
    fn eval(code: &str) -> Result<Value> {
        NO_THREADS_IN_TEST.with(|flag| flag.set(true));
        let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
        let program = bl_parser::Parser::new(tokens).parse().unwrap().program;
        let result = Interpreter::new().run(&program);
        NO_THREADS_IN_TEST.with(|flag| flag.set(false));
        result
    }

    fn ints(values: &[i64]) -> Value {
        Value::List(
            values
                .iter()
                .map(|v| Value::Int(*v))
                .collect::<Vec<_>>()
                .into(),
        )
    }

    #[test]
    fn map_filter_flat_map_and_scan_run_on_a_stream() {
        let code = "to_stream([1, 2, 3, 4]) |> map(|x| x * 10) |> filter(|x| x > 10)                     |> flat_map(|x| [x, x + 1]) |> scan(0, |a, x| a + x) |> collect()";
        assert_eq!(eval(code).unwrap(), ints(&[20, 41, 71, 102, 142, 183]));
    }

    #[test]
    fn a_step_runs_only_for_values_taken() {
        // The third value would divide by zero; it is never asked for.
        let code = "to_stream([1, 2, 0]) |> map(|x| 10 / x) |> take(2) |> collect()";
        assert_eq!(eval(code).unwrap(), ints(&[10, 5]));
    }

    #[test]
    fn a_step_error_is_raised_when_the_stream_is_drained() {
        let error = eval("to_stream([1, 0]) |> map(|x| 10 / x) |> collect()").unwrap_err();
        assert!(
            error.message.to_lowercase().contains("zero"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_generator_yields_its_values() {
        let code = "fn* nums() {
 yield 1
 yield 2
 yield 3
}
nums() |> map(|x| x + 1) |> collect()";
        assert_eq!(eval(code).unwrap(), ints(&[2, 3, 4]));
    }
}

/// Whether `expr` uses the tap pipe's placeholder `_` outside any lambda
/// (a lambda's own `_` is its parameter, not the piped value).
fn mentions_placeholder(expr: &Spanned<Expr>) -> bool {
    let any = |items: &[Spanned<Expr>]| items.iter().any(mentions_placeholder);
    match &expr.node {
        Expr::Ident(name) => name == "_",
        Expr::Unary { expr, .. }
        | Expr::Spread(expr)
        | Expr::Await(expr)
        | Expr::TypeCast { expr, .. }
        | Expr::Field { object: expr, .. } => mentions_placeholder(expr),
        Expr::Binary { left, right, .. }
        | Expr::Pipe { left, right }
        | Expr::NullCoalesce { left, right }
        | Expr::In { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => mentions_placeholder(left) || mentions_placeholder(right),
        Expr::Call { callee, args } => {
            mentions_placeholder(callee) || args.iter().any(|arg| mentions_placeholder(&arg.value))
        }
        Expr::List(items) | Expr::SetLiteral(items) | Expr::TupleLit(items) => any(items),
        Expr::ChainedCmp { operands, .. } => any(operands),
        Expr::Record(entries) => entries.iter().any(|entry| match entry {
            RecordEntry::Field(_, value) | RecordEntry::Spread(value) => {
                mentions_placeholder(value)
            }
        }),
        Expr::StringInterp(parts) => parts.iter().any(|part| match part {
            StringPart::Lit(_) => false,
            StringPart::Expr(value) | StringPart::Formatted(value, _) => {
                mentions_placeholder(value)
            }
        }),
        Expr::Ternary {
            value,
            condition,
            else_value,
        } => {
            mentions_placeholder(value)
                || mentions_placeholder(condition)
                || mentions_placeholder(else_value)
        }
        Expr::Slice {
            object,
            start,
            end,
            step,
        } => {
            mentions_placeholder(object)
                || [start, end, step]
                    .into_iter()
                    .flatten()
                    .any(|part| mentions_placeholder(part))
        }
        _ => false,
    }
}

/// Add what a flat_map function returned: a list's items, a table's rows
/// (as records), or the value itself.
fn flatten_into(result: &mut Vec<Value>, mapped: Value) {
    match mapped {
        Value::List(inner) => result.extend(inner.iter().cloned()),
        Value::Table(table) => result
            .extend((0..table.num_rows()).map(|i| Value::Record(table.row_to_record(i).into()))),
        other => result.push(other),
    }
}

include!(concat!(env!("OUT_DIR"), "/apis_package.rs"));

/// Whether `resolved`, the file found on disk for the import `key`, belongs
/// to a copy of the `apis` package older than the one compiled in. The copy
/// installed with `bl install apis` is there to bring a fix sooner than the
/// next release, so once a release carries a newer one, the old copy would
/// only hide its fixes: the compiled-in package is imported instead, and a
/// note says so once.
pub(crate) fn apis_copy_is_older(key: &str, resolved: &std::path::Path) -> bool {
    if APIS_VERSION.is_empty() || !(key == "apis" || key.starts_with("apis/")) {
        return false;
    }
    let Some(manifest) = resolved
        .ancestors()
        .map(|dir| dir.join("biolang.toml"))
        .find(|file| file.is_file())
    else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return false;
    };
    let Some(version) = text.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix("version")?
            .trim_start()
            .strip_prefix('=')?;
        Some(value.trim().trim_matches('"').to_string())
    }) else {
        return false;
    };
    let older = version_parts(&version) < version_parts(APIS_VERSION);
    if older {
        static NOTED: std::sync::Once = std::sync::Once::new();
        NOTED.call_once(|| {
            eprintln!(
                "note: the apis package at {} is version {version}, older than the {APIS_VERSION} built into this BioLang, so the built-in one is used. `bl install apis` updates the installed copy; deleting it does too.",
                manifest.parent().unwrap_or(&manifest).display()
            );
        });
    }
    older
}

/// "1.10.2" as numbers, for comparing versions; a part that is not a number
/// counts as 0.
pub(crate) fn version_parts(version: &str) -> Vec<u64> {
    version
        .split(['.', '-', '+'])
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

#[cfg(test)]
mod growing_a_list_in_place {
    use super::*;

    fn run(code: &str) -> Result<Value> {
        let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
        let program = bl_parser::Parser::new(tokens).parse().unwrap().program;
        Interpreter::new().run(&program)
    }

    fn text(code: &str) -> String {
        format!("{}", run(code).unwrap())
    }

    #[test]
    fn the_list_grows_and_a_copy_taken_before_is_left_alone() {
        assert_eq!(
            text("let l = []\nfor i in range(0, 5) { l = l + [i] }\nl"),
            "[0, 1, 2, 3, 4]"
        );
        assert_eq!(
            text("let l = [1]\nlet kept = l\nl = l + [2]\nl = l + [3, 4]\n[kept, l]"),
            "[[1], [1, 2, 3, 4]]"
        );
    }

    #[test]
    fn the_left_side_is_read_before_the_right_is_evaluated() {
        // The right side replaces the list; the sum is of the list as it was.
        let code = "let l = [1]\nfn swap() { l = [9]\n[2] }\nl = l + swap()\nl";
        assert_eq!(text(code), "[1, 2]");
    }

    #[test]
    fn other_values_add_as_before() {
        assert_eq!(text("let i = 1\ni = i + 2\ni"), "3");
        assert_eq!(text("let s = \"a\"\ns = s + \"b\"\ns"), "ab");
        let error = run("let l = [1]\nl = l + 2\nl").unwrap_err();
        assert!(
            format!("{error}").contains("cannot add List and Int"),
            "{error}"
        );
    }
}
