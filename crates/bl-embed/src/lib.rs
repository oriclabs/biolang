//! Running the BioLang engine inside another program: the shared core of the
//! C interface (`bl-ffi`) and the Python and R packages.
//!
//! An [`Engine`] is one interpreter on a thread of its own, and every call
//! runs there, in order. That thread has the stack the `bl` command gives
//! the interpreter, so a deep recursion in a script reports an error instead
//! of overflowing a host thread's smaller stack and ending the host's process.
//! Its per-thread state (where printing goes, the random seed, the interrupt
//! flag) stays the same from one call to the next, as it does in a script.
//! And because the host's thread only waits, it can ask a running call to
//! stop ([`Engine::interrupt`]); that is how Ctrl-C works in Python.

mod memory;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use bl_core::error::{BioLangError, ErrorKind};
use bl_core::value::Value;
pub use bl_runtime::Interpreter;

/// The engine's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The stack the interpreter thread gets: on 64-bit desktops, the same as
/// `bl run`, so what runs there runs here. It is address space reserved,
/// not memory used.
#[cfg(not(any(target_pointer_width = "32", target_os = "android", target_os = "ios")))]
pub const STACK_SIZE: usize = 256 * 1024 * 1024;

/// On 32-bit systems, Android and iOS, 64 MB. A 32-bit process has room for
/// only about 13 threads of 256 MB, so as many sessions; with 64 MB, about
/// 60. The deepest recursion the interpreter allows (600 calls, see the
/// test below) needed at most 8 MB in a 32-bit release build and 16 MB in a
/// 64-bit one, so this keeps four to eight times that.
#[cfg(any(target_pointer_width = "32", target_os = "android", target_os = "ios"))]
pub const STACK_SIZE: usize = 64 * 1024 * 1024;

/// What went wrong in a call, for the host to report in its own way.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    /// The error's kind, such as `NameError`, `TypeError`, `Interrupted`, or
    /// `ArgumentError` for a value the host could not convert.
    pub kind: String,
    pub message: String,
}

impl Failure {
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        Failure {
            kind: kind.into(),
            message: message.into(),
        }
    }

    /// An engine error; with the source, the message points into it.
    pub fn from_error(error: &BioLangError, source: Option<&str>) -> Self {
        let message = match source {
            Some(source) => error.format_with_source(source),
            None => error.message.clone(),
        };
        Failure::new(format!("{:?}", error.kind), message)
    }
}

/// Where printed text or warnings go.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

type Job = Box<dyn FnOnce(&mut Interpreter) + Send>;

/// Whether a call is running, so an interrupt that arrives when none is
/// cannot stop the next one.
struct Running {
    flag: Arc<AtomicBool>,
    busy: Mutex<bool>,
    /// Set when the engine's thread asked for memory and there was none: it
    /// has stopped for good (see [`memory`]), and no call on it will answer.
    starved: Arc<AtomicBool>,
}

impl Running {
    fn starved(&self) -> bool {
        self.starved.load(Ordering::SeqCst)
    }
}

/// One interpreter on its own thread.
pub struct Engine {
    jobs: Option<mpsc::Sender<Job>>,
    running: Arc<Running>,
    worker: Option<thread::JoinHandle<()>>,
}

include!(concat!(env!("OUT_DIR"), "/bundled_packages.rs"));

/// The packages a release ships beside `bl` (packages/ in the repository),
/// compiled in by build.rs. An embedded engine has no such folder beside
/// it, so `import "statistics"` would otherwise fail in every SDK. They are
/// fallbacks: a package of the same name on disk is used first.
pub fn register_bundled_packages(interpreter: &mut Interpreter) {
    for (path, source) in BUNDLED_PACKAGES {
        interpreter.register_fallback_module(path, source);
    }
}

/// How many modules [`register_bundled_packages`] registers.
pub fn bundled_module_count() -> usize {
    BUNDLED_PACKAGES.len()
}

impl Engine {
    /// Starts the interpreter's thread.
    pub fn start() -> std::io::Result<Engine> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let running = Arc::new(Running {
            flag: Arc::new(AtomicBool::new(false)),
            busy: Mutex::new(false),
            starved: Arc::new(AtomicBool::new(false)),
        });
        let flag = running.flag.clone();
        let starved = running.starved.clone();
        let worker = thread::Builder::new()
            .name("biolang-engine".into())
            .stack_size(STACK_SIZE)
            .spawn(move || {
                bl_core::bio_core::starved::watch(starved);
                bl_runtime::interrupt::set_interrupt_flag(Some(flag));
                let mut interpreter = Interpreter::new();
                register_bundled_packages(&mut interpreter);
                for job in inbox {
                    job(&mut interpreter);
                }
            })?;
        Ok(Engine {
            jobs: Some(jobs),
            running,
            worker: Some(worker),
        })
    }

    /// Queues a call; it runs after the ones queued before it.
    pub fn submit<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Interpreter) -> R + Send + 'static,
    ) -> Pending<R> {
        let (reply, result) = mpsc::channel();
        let running = self.running.clone();
        let wrapped: Job = Box::new(move |interpreter| {
            *lock(&running.busy) = true;
            let outcome = catch_unwind(AssertUnwindSafe(|| job(interpreter)))
                .map_err(|panic| Failure::new("Panic", panic_message(&*panic)));
            {
                let mut busy = lock(&running.busy);
                running.flag.store(false, Ordering::SeqCst);
                *busy = false;
            }
            let _ = reply.send(outcome);
        });
        // If the thread is gone, the job (and the reply's sender with it) is
        // dropped, and waiting reports that the engine stopped.
        if let Some(jobs) = self.jobs.as_ref().filter(|_| !self.running.starved()) {
            let _ = jobs.send(wrapped);
        }
        Pending {
            result,
            running: self.running.clone(),
        }
    }

    /// Runs a call and waits for it.
    pub fn run<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Interpreter) -> R + Send + 'static,
    ) -> Result<R, Failure> {
        self.submit(job).wait()
    }

    /// Asks the running call to stop; it fails with kind `Interrupted` at its
    /// next statement or function call. Does nothing when no call is running.
    pub fn interrupt(&self) {
        let busy = lock(&self.running.busy);
        if *busy {
            self.running.flag.store(true, Ordering::SeqCst);
        }
    }

    /// Sends what scripts print, and their warnings, to these sinks instead
    /// of the process's stdout and stderr; `None` restores those.
    pub fn set_output(&self, printed: Option<Sink>, warned: Option<Sink>) -> Result<(), Failure> {
        self.run(move |_| {
            bl_runtime::builtins::set_output_sink(printed);
            bl_core::warnings::set_sink(warned);
        })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Closing the queue ends the thread after the call it is running.
        drop(self.jobs.take());
        if let Some(worker) = self.worker.take() {
            while !worker.is_finished() && !self.running.starved() {
                thread::sleep(Duration::from_millis(1));
            }
            if !self.running.starved() {
                let _ = worker.join();
            }
        }
    }
}

/// A queued call's result, when it comes.
pub struct Pending<R> {
    result: mpsc::Receiver<Result<R, Failure>>,
    running: Arc<Running>,
}

/// How often a waiting host looks whether the engine's thread has stopped for
/// want of memory. A result wakes it at once.
const LOOK: Duration = Duration::from_millis(100);

impl<R> Pending<R> {
    /// Waits for the result.
    pub fn wait(self) -> Result<R, Failure> {
        loop {
            if let Some(result) = self.wait_timeout(LOOK) {
                return result;
            }
        }
    }

    /// The result if it comes within `timeout`, or `None` while the call is
    /// still running.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<Result<R, Failure>> {
        match self.result.recv_timeout(timeout) {
            Ok(result) => Some(result),
            Err(_) if self.running.starved() => Some(Err(starved())),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Err(stopped())),
        }
    }
}

fn stopped() -> Failure {
    Failure::new("EngineError", "the engine's thread has stopped")
}

fn starved() -> Failure {
    Failure::new(
        "MemoryError",
        "BioLang ran out of memory, and this session has stopped. Open a new session; \
         the memory the old one used is free again when the program ends",
    )
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "the engine panicked".into())
}

/// Runs BioLang source; the value is the last expression's.
pub fn eval_source(interpreter: &mut Interpreter, source: &str) -> Result<Value, Failure> {
    let failure = |e: BioLangError| Failure::from_error(&e, Some(source));
    let tokens = bl_lexer::Lexer::new(source).tokenize().map_err(failure)?;
    let parsed = bl_parser::Parser::new(tokens).parse().map_err(failure)?;
    if let Some(error) = parsed.errors.into_iter().next() {
        return Err(failure(error));
    }
    interpreter.run(&parsed.program).map_err(failure)
}

/// Registers a package bundle (JSON; see `bl_runtime::package_bundle`), so
/// the session imports it by name and its code runs within the capabilities
/// it declares. The value is the package's name.
pub fn register_package(interpreter: &mut Interpreter, bundle: &str) -> Result<Value, Failure> {
    interpreter
        .register_package(bundle)
        .map(|name| Value::Str(name.into()))
        .map_err(|message| Failure::new("PackageError", message))
}

/// Calls a builtin, or a function the session defined, by name.
pub fn call_function(
    interpreter: &mut Interpreter,
    name: &str,
    arguments: Vec<Value>,
) -> Result<Value, Failure> {
    interpreter
        .call_named_value(name, arguments)
        .map_err(|e| Failure::from_error(&e, None))
}

/// Calls a function value BioLang gave the host (a closure, a builtin).
pub fn call_value(
    interpreter: &mut Interpreter,
    function: &Value,
    arguments: Vec<Value>,
) -> Result<Value, Failure> {
    if function.type_of().to_string() != "Function" {
        return Err(Failure::new(
            "ArgumentError",
            format!("a {} is not a function", function.type_of()),
        ));
    }
    interpreter
        .call_function_value(function, arguments)
        .map_err(|e| Failure::from_error(&e, None))
}

/// The fields of a value with fields (a Variant, an Interval, an aligned
/// read, a record...), as BioLang's `to_record` gives them.
pub fn fields(value: &Value) -> Option<bl_core::value::RecordMap> {
    bl_runtime::value_fields::to_record(value)
}

/// A session variable.
pub fn get_variable(interpreter: &Interpreter, name: &str) -> Result<Value, Failure> {
    interpreter
        .env()
        .lookup(name)
        .cloned()
        .ok_or_else(|| Failure::new("NameError", format!("undefined variable '{name}'")))
}

/// Defines a session variable.
pub fn set_variable(
    interpreter: &mut Interpreter,
    name: &str,
    value: Value,
) -> Result<(), Failure> {
    if !is_identifier(name) {
        return Err(Failure::new(
            "ArgumentError",
            format!("'{name}' is not a variable name"),
        ));
    }
    interpreter.env_mut().define(name.to_string(), value);
    Ok(())
}

/// A DNA, RNA or protein value, checked and uppercased as the engine's
/// `dna()`, `rna()` and `protein()` do it, so a sequence from a host is held
/// to the same rules as one written in a script. `kind` is "dna", "rna" or
/// "protein".
pub fn sequence(kind: &str, text: &str) -> Result<Value, Failure> {
    if !matches!(kind, "dna" | "rna" | "protein") {
        return Err(Failure::new(
            "ArgumentError",
            format!("'{kind}' is not dna, rna or protein"),
        ));
    }
    // Read and checked in a copy or two.
    bl_core::memory::ensure(text.len().saturating_mul(2), "the sequence")
        .map_err(|e| Failure::from_error(&e, None))?;
    // The host passed the value, so a bad one is an argument error there,
    // whatever the engine calls it inside a script.
    bl_runtime::seq::call_seq_builtin(kind, vec![Value::Str(text.to_string())])
        .map_err(|e| Failure::new("ArgumentError", e.message))
}

/// Whether `name` can name a variable.
pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The names of the builtin functions, sorted.
pub fn builtin_names() -> Vec<String> {
    let mut names: Vec<String> = bl_runtime::builtins::all_builtin_arities()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Fails with a `MemoryError` if there is no room for the host's copy of
/// `value`.
pub fn ensure_copy(value: &Value) -> Result<(), Failure> {
    bl_core::memory::ensure(bl_core::memory::copy_size(value), "the result")
        .map_err(|e| Failure::from_error(&e, None))
}

/// Fails with a `MemoryError` if there is no room for a list of `count`
/// values.
pub fn ensure_values(count: usize) -> Result<(), Failure> {
    bl_core::memory::ensure(
        count.saturating_mul(std::mem::size_of::<Value>()),
        &format!("a list of {count} values"),
    )
    .map_err(|e| Failure::from_error(&e, None))
}

/// Whether the error kind means the host asked the call to stop.
pub fn is_interrupted(failure: &Failure) -> bool {
    failure.kind == format!("{:?}", ErrorKind::Interrupted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn eval(engine: &Engine, source: &'static str) -> Result<Value, Failure> {
        engine.run(move |interpreter| eval_source(interpreter, source))?
    }

    #[test]
    fn calls_run_in_order_and_keep_their_variables() {
        let engine = Engine::start().unwrap();
        eval(&engine, "let x = 2").unwrap();
        assert_eq!(eval(&engine, "x * 21").unwrap(), Value::Int(42));
    }

    #[test]
    fn recursion_reaches_the_engine_limit_and_past_it_is_an_error() {
        // The interpreter refuses to recurse past 600 calls; up to there it
        // needs more stack than a host thread's 1 to 8 MB.
        let engine = Engine::start().unwrap();
        eval(
            &engine,
            "fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }",
        )
        .unwrap();
        assert_eq!(eval(&engine, "depth(590)").unwrap(), Value::Int(590));
        let failure = eval(&engine, "depth(100000)").unwrap_err();
        assert_eq!(failure.kind, "RecursionLimit", "{failure:?}");
    }

    #[test]
    fn a_function_of_a_module_imported_under_a_name_can_be_called() {
        // The SDKs call by name; "gc.double" was looked up as one variable.
        let engine = Engine::start().unwrap();
        let result = engine
            .run(|interpreter| {
                interpreter.register_virtual_module("gc_tools.bl", "fn double(x) { x * 2 }");
                eval_source(interpreter, "import \"gc_tools.bl\" as gc")?;
                call_function(interpreter, "gc.double", vec![Value::Int(21)])
            })
            .unwrap();
        assert_eq!(result.unwrap(), Value::Int(42));
        let missing = engine
            .run(|interpreter| call_function(interpreter, "gc.triple", vec![Value::Int(1)]))
            .unwrap()
            .unwrap_err();
        assert_eq!(missing.kind, "NameError", "{missing:?}");
        let unknown = engine
            .run(|interpreter| call_function(interpreter, "nope.f", vec![]))
            .unwrap()
            .unwrap_err();
        assert_eq!(unknown.kind, "NameError", "{unknown:?}");
    }

    #[test]
    fn the_random_seed_holds_between_calls() {
        let engine = Engine::start().unwrap();
        eval(&engine, "set_seed(7)").unwrap();
        let first = eval(&engine, "random()").unwrap();
        eval(&engine, "set_seed(7)").unwrap();
        assert_eq!(eval(&engine, "random()").unwrap(), first);
    }

    #[test]
    fn a_running_call_can_be_interrupted_and_the_engine_goes_on() {
        let engine = Engine::start().unwrap();
        let pending = engine.submit(|i| eval_source(i, "let n = 0\nwhile true { n = n + 1 }"));
        assert!(pending.wait_timeout(Duration::from_millis(200)).is_none());
        engine.interrupt();
        let failure = pending.wait().unwrap().unwrap_err();
        assert!(is_interrupted(&failure), "{failure:?}");
        assert_eq!(eval(&engine, "1 + 1").unwrap(), Value::Int(2));
    }

    #[test]
    fn an_interrupt_with_nothing_running_does_not_stop_the_next_call() {
        let engine = Engine::start().unwrap();
        engine.interrupt();
        assert_eq!(eval(&engine, "1 + 1").unwrap(), Value::Int(2));
    }

    #[test]
    fn a_panic_is_a_failure_and_the_engine_goes_on() {
        let engine = Engine::start().unwrap();
        let failure = engine.run(|_| -> i32 { panic!("boom") }).unwrap_err();
        assert_eq!(failure, Failure::new("Panic", "boom"));
        assert_eq!(eval(&engine, "3").unwrap(), Value::Int(3));
    }

    #[test]
    fn work_too_large_for_memory_is_an_error_and_the_session_goes_on() {
        let engine = Engine::start().unwrap();
        let failure = eval(&engine, "zeros(100000000, 100000000)").unwrap_err();
        assert_eq!(failure.kind, "MemoryError", "{failure:?}");
        let caught = eval(&engine, "try { range(0, 1 << 60) } catch e { 7 }").unwrap();
        assert_eq!(caught, Value::Int(7));
        assert_eq!(eval(&engine, "3").unwrap(), Value::Int(3));
    }

    #[test]
    fn a_failed_allocation_stops_the_session_and_not_the_program() {
        let engine = Engine::start().unwrap();
        // More than a process can address, so it fails on every system.
        let failure = engine
            .run(|_| std::hint::black_box(Vec::<u8>::with_capacity(1 << 60)).len())
            .unwrap_err();
        assert_eq!(failure.kind, "MemoryError", "{failure:?}");
        // So does every later call, at once.
        assert_eq!(eval(&engine, "3").unwrap_err().kind, "MemoryError");
        drop(engine);
        let other = Engine::start().unwrap();
        assert_eq!(eval(&other, "3").unwrap(), Value::Int(3));
    }

    #[test]
    fn a_failed_allocation_on_a_worker_thread_stops_only_the_session() {
        let engine = Engine::start().unwrap();
        let failure = engine
            .run(|_| {
                let starved = bl_core::bio_core::starved::current();
                std::thread::scope(|scope| {
                    scope
                        .spawn(move || {
                            starved.install();
                            std::hint::black_box(Vec::<u8>::with_capacity(1 << 60)).len()
                        })
                        .join()
                        .unwrap()
                })
            })
            .unwrap_err();
        assert_eq!(failure.kind, "MemoryError", "{failure:?}");
    }

    #[test]
    fn printing_and_warnings_go_to_the_sinks() {
        let engine = Engine::start().unwrap();
        let printed = Arc::new(Mutex::new(String::new()));
        let warned = Arc::new(AtomicUsize::new(0));
        let (p, w) = (printed.clone(), warned.clone());
        engine
            .set_output(
                Some(Arc::new(move |text: &str| p.lock().unwrap().push_str(text))),
                Some(Arc::new(move |_: &str| {
                    w.fetch_add(1, Ordering::SeqCst);
                })),
            )
            .unwrap();
        eval(&engine, "println(\"hi\")\nprint(2)").unwrap();
        assert_eq!(*printed.lock().unwrap(), "hi\n2");
    }

    #[test]
    fn sequences_follow_the_engine_rules() {
        let dna = sequence("dna", "acgn").unwrap();
        assert!(matches!(&dna, Value::DNA(s) if s.data == "ACGN"), "{dna:?}");
        let refused = sequence("dna", "ACGZ").unwrap_err();
        assert_eq!(refused.kind, "ArgumentError");
        assert!(refused.message.contains("'Z'"), "{refused:?}");
        assert!(sequence("rna", "ACGT").is_err());
        assert!(matches!(
            sequence("protein", "meep").unwrap(),
            Value::Protein(_)
        ));
        assert_eq!(sequence("codon", "A").unwrap_err().kind, "ArgumentError");
    }

    #[test]
    fn variables_need_names() {
        let engine = Engine::start().unwrap();
        let failure = engine
            .run(|i| set_variable(i, "not a name", Value::Nil))
            .unwrap()
            .unwrap_err();
        assert_eq!(failure.kind, "ArgumentError");
        assert!(builtin_names().iter().any(|n| n == "gc_content"));
    }
}
