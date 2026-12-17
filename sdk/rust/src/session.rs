//! A BioLang session: the engine on its own thread.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bl_embed::{Engine, Failure, Interpreter, Pending, Sink};

use crate::convert::{from_engine, to_engine};
use crate::error::{Error, Result};
use crate::value::Value;

/// Where a session's printing goes: called with each piece of text a
/// script prints, and each warning (as `"Warning: ...\n"`).
type Output = Arc<dyn Fn(&str) + Send + Sync>;

/// A BioLang session: variables and functions persist from call to call.
///
/// Each session is one interpreter on a thread of its own, with the large
/// stack `bl run` gives it, so a deep recursion in a script is an error and
/// not a crash of your program. A session can be shared between threads
/// (`&Session` is `Send`); its calls take turns. Dropping it ends the thread.
///
/// Every BioLang builtin is a method: `bl.gc_content(&seq)` calls
/// `gc_content(seq)`. [`eval`](Session::eval) runs BioLang source, and
/// [`call`](Session::call) calls any function by name.
///
/// ```
/// use biolang::{Dna, Session};
///
/// let bl = Session::new()?;
/// let seq = Dna::new("ATGCGC");
/// assert!((bl.gc_content(&seq)? - 2.0 / 3.0).abs() < 1e-12);
/// bl.eval("fn double(x) { x * 2 }")?;
/// assert_eq!(bl.call("double", biolang::args![21])?, biolang::Value::Int(42));
/// # Ok::<(), biolang::Error>(())
/// ```
pub struct Session {
    engine: Engine,
    output: Arc<Mutex<Option<Output>>>,
    /// Held for each call, so calls from several threads take turns here
    /// rather than in the engine's queue, and an interrupt sent while one
    /// is held can only reach that call.
    calls: Mutex<()>,
}

/// A list of arguments: `args![seq, 3, "x"]` is a `Vec<Value>` of each one
/// converted with `Into<Value>`.
///
/// ```
/// use biolang::{args, Value};
/// assert_eq!(args![1, "a"], vec![Value::Int(1), Value::from("a")]);
/// ```
#[macro_export]
macro_rules! args {
    () => { ::std::vec::Vec::<$crate::Value>::new() };
    ($($value:expr),+ $(,)?) => { ::std::vec![$($crate::Value::from($value)),+] };
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Session {
    /// Starts a session.
    pub fn new() -> Result<Session> {
        let engine = Engine::start().map_err(|e| {
            Error::new(
                "EngineError",
                format!("the BioLang engine could not start: {e}"),
            )
        })?;
        Ok(Session {
            engine,
            output: Arc::new(Mutex::new(None)),
            calls: Mutex::new(()),
        })
    }

    /// The engine's version.
    pub fn version() -> &'static str {
        bl_embed::VERSION
    }

    /// The names of the builtin functions, sorted.
    pub fn builtin_names() -> Vec<String> {
        bl_embed::builtin_names()
    }

    /// Sends what scripts print, and their warnings, to `output` as it is
    /// printed, instead of to the program's stdout and stderr. `None`
    /// restores those.
    ///
    /// ```
    /// use std::sync::{Arc, Mutex};
    ///
    /// let bl = biolang::Session::new()?;
    /// let printed = Arc::new(Mutex::new(String::new()));
    /// let sink = printed.clone();
    /// bl.set_output(Some(move |text: &str| sink.lock().unwrap().push_str(text)));
    /// bl.eval(r#"println("hello")"#)?;
    /// assert_eq!(*printed.lock().unwrap(), "hello\n");
    /// # Ok::<(), biolang::Error>(())
    /// ```
    pub fn set_output<F: Fn(&str) + Send + Sync + 'static>(&self, output: Option<F>) {
        *lock(&self.output) = output.map(|f| Arc::new(f) as Output);
    }

    /// Runs `body` on the engine's thread, with printing going where
    /// [`set_output`](Session::set_output) says, and brings back its value.
    fn submit(
        &self,
        body: impl FnOnce(&mut Interpreter) -> std::result::Result<bl_core::value::Value, Failure>
            + Send
            + 'static,
    ) -> Pending<std::result::Result<Value, Failure>> {
        let output = lock(&self.output).clone();
        self.engine.submit(move |interpreter| {
            // Every call sets both, so nothing a failed call left behind lasts.
            match output {
                Some(output) => {
                    let printed: Sink = Arc::new({
                        let output = output.clone();
                        move |text: &str| output(text)
                    });
                    let warned: Sink =
                        Arc::new(move |message: &str| output(&format!("Warning: {message}\n")));
                    bl_embed::set_sinks(Some(printed), Some(warned));
                }
                None => bl_embed::set_sinks(None, None),
            }
            let result = body(interpreter).and_then(|value| {
                bl_embed::ensure_copy(&value)?;
                Ok(from_engine(&value))
            });
            bl_embed::set_sinks(None, None);
            result
        })
    }

    fn run(
        &self,
        body: impl FnOnce(&mut Interpreter) -> std::result::Result<bl_core::value::Value, Failure>
            + Send
            + 'static,
    ) -> Result<Value> {
        let _turn = lock(&self.calls);
        Ok(self.submit(body).wait()??)
    }

    /// Runs BioLang source and returns the value of its last expression.
    /// Variables and functions it defines stay in the session.
    pub fn eval(&self, source: &str) -> Result<Value> {
        let source = source.to_string();
        self.run(move |interpreter| bl_embed::eval_source(interpreter, &source))
    }

    /// [`eval`](Session::eval) that interrupts the call when it runs longer
    /// than `timeout`: it then fails with kind `Interrupted`, and the
    /// session goes on.
    pub fn eval_timeout(&self, source: &str, timeout: Duration) -> Result<Value> {
        let source = source.to_string();
        let _turn = lock(&self.calls);
        let pending = self.submit(move |interpreter| bl_embed::eval_source(interpreter, &source));
        if let Some(result) = pending.wait_timeout(timeout) {
            return Ok(result??);
        }
        // This thread holds the turn, so the engine is running this call or,
        // if it has not quite started, none: the interrupt reaches this call
        // at its next statement or function call, and is sent until it ends.
        loop {
            self.engine.interrupt();
            if let Some(result) = pending.wait_timeout(Duration::from_millis(10)) {
                return Ok(result??);
            }
        }
    }

    /// Calls a builtin, or a function the session defined, by name, with
    /// values: `bl.call("gc_content", args![seq])`. A function of a module
    /// imported under a name is `"name.function"`.
    pub fn call(&self, function: &str, arguments: Vec<Value>) -> Result<Value> {
        let arguments = arguments
            .into_iter()
            .map(to_engine)
            .collect::<Result<Vec<_>>>()?;
        let function = function.to_string();
        self.run(move |interpreter| bl_embed::call_function(interpreter, &function, arguments))
    }

    /// The required arguments and then the rest: what the generated `_with`
    /// methods call.
    pub(crate) fn call_with(
        &self,
        function: &str,
        mut arguments: Vec<Value>,
        more: Vec<Value>,
    ) -> Result<Value> {
        arguments.extend(more);
        self.call(function, arguments)
    }

    /// A session variable.
    pub fn get(&self, name: &str) -> Result<Value> {
        let name = name.to_string();
        self.run(move |interpreter| bl_embed::get_variable(interpreter, &name))
    }

    /// Defines a session variable, which BioLang code then reads by name.
    ///
    /// ```
    /// let bl = biolang::Session::new()?;
    /// bl.set("counts", vec![120, 45, 300])?;
    /// assert_eq!(bl.eval("sum(counts)")?, biolang::Value::Int(465));
    /// # Ok::<(), biolang::Error>(())
    /// ```
    pub fn set(&self, name: &str, value: impl Into<Value>) -> Result<()> {
        let value = to_engine(value.into())?;
        let name = name.to_string();
        self.run(move |interpreter| {
            bl_embed::set_variable(interpreter, &name, value).map(|()| bl_core::value::Value::Nil)
        })?;
        Ok(())
    }

    /// Asks the running call to stop, from another thread; it fails with
    /// kind `Interrupted`, and the session stays usable. Does nothing when
    /// no call is running.
    pub fn interrupt(&self) {
        self.engine.interrupt();
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Session")
    }
}
