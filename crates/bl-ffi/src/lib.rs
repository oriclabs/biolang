//! The BioLang engine behind a C interface, for SDKs in languages that call C:
//! C# (P/Invoke), Dart (`dart:ffi`), Go (cgo), Swift, Kotlin/JNI and C itself.
//!
//! `include/biolang.h` declares the interface and README.md explains it. The
//! interface is small on purpose; everything unsafe about it is in this file.
//!
//! What keeps the boundary memory-safe:
//! - A session is a number, looked up in a registry, not a pointer. A closed,
//!   stale or invented session is an error; it cannot reach freed memory.
//! - Values cross as JSON text (see [`wire`]), copied both ways, so the host
//!   never holds a pointer into the engine's memory.
//! - Each session's interpreter runs on a thread of its own ([`bl_embed`]),
//!   with the stack `bl run` has: calls from several host threads take turns,
//!   and a deep recursion cannot overflow the host's stack.
//! - Every entry point catches panics, which must not unwind into C, and
//!   returns them as errors.
//! - Null pointers and text that is not UTF-8 are errors.
//! - One rule is left to the caller: a string this library returns is freed
//!   with `bl_string_free`, once. The SDKs do this for their users.

pub mod wire;

use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bl_core::value::Value;
use bl_embed::{Engine, Failure};
use bl_runtime::Interpreter;
use serde_json::json;

/// The version of the C interface: the functions and the wire format. It
/// changes when either does, which the engine's own version does not say.
pub const INTERFACE_VERSION: u32 = 1;

/// What a session prints, when the host asks for it as it happens.
#[derive(Clone, Copy)]
struct OutputCallback {
    function: extern "C" fn(*mut c_void, *const c_char),
    context: *mut c_void,
}

// SAFETY: the callback is called on the session's engine thread, only while
// a call the host made is running and the host waits for it; the header asks
// the host for a function safe to call from another thread and a context
// that stays valid while the callback is set.
unsafe impl Send for OutputCallback {}
unsafe impl Sync for OutputCallback {}

impl OutputCallback {
    fn send(&self, text: &str) {
        // Text with a NUL in it is cut there: C strings end at the first.
        let text = text.split('\0').next().unwrap_or_default();
        if let Ok(text) = CString::new(text) {
            (self.function)(self.context, text.as_ptr());
        }
    }
}

/// Where a session's printing goes. The engine thread looks it up under the
/// lock for every piece of text, and replacing it takes the same lock, so
/// once `bl_session_set_output` or `bl_session_close` returns, the old
/// callback is not called again: the host may free it. Shared on its own,
/// not through the session, so the engine thread never owns its session
/// (dropping that there would wait on itself).
type OutputSlot = Arc<Mutex<Option<OutputCallback>>>;

struct Session {
    engine: Engine,
    output: OutputSlot,
    /// Set by `close`: a call queued behind the one running then fails at
    /// once instead of starting on a session that is going away.
    closed: Arc<AtomicBool>,
    /// The values sent out by handle, until released or the session closes.
    handles: Mutex<wire::Handles>,
}

type Registry = Mutex<HashMap<u64, Arc<Session>>>;

fn registry() -> &'static Registry {
    static SESSIONS: OnceLock<Registry> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn session(id: u64) -> Result<Arc<Session>, String> {
    lock(registry())
        .get(&id)
        .cloned()
        .ok_or_else(|| format!("there is no open session {id}"))
}

/// Text from C: null and invalid UTF-8 are errors.
///
/// # Safety
/// `text` is null or points to a NUL-terminated string that stays valid for
/// the call.
unsafe fn text_in<'a>(text: *const c_char, what: &str) -> Result<&'a str, String> {
    if text.is_null() {
        return Err(format!("{what} is a null pointer"));
    }
    CStr::from_ptr(text)
        .to_str()
        .map_err(|_| format!("{what} is not UTF-8"))
}

/// A string for C, which it frees with `bl_string_free`.
/// Runs an exported function's body and returns its result for C. Nothing
/// it does can unwind into C: a panic, even in turning the result into a
/// string, becomes an error result.
fn respond(body: impl FnOnce() -> String) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| text_out(body())))
        .unwrap_or_else(|_| text_out(failure("Panic", "the C interface panicked", String::new())))
}

fn text_out(text: String) -> *mut c_char {
    // serde_json escapes a NUL inside a string, so a JSON result has none.
    CString::new(text)
        .unwrap_or_else(|_| CString::new("{\"ok\":false}").unwrap())
        .into_raw()
}

fn failure(kind: &str, message: impl Into<String>, output: String) -> String {
    json!({"ok": false, "error": {"kind": kind, "message": message.into()}, "output": output})
        .to_string()
}

/// Runs `body` on the session's engine thread with its printing captured or
/// streamed, and returns the result JSON. A panic anywhere becomes an error.
/// The value is written as JSON text straight from the BioLang value; one
/// with no wire form is kept in the session's handles.
fn with_session(
    id: u64,
    body: impl FnOnce(&mut Interpreter) -> Result<Value, Failure> + Send + 'static,
) -> String {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let session = match session(id) {
            Ok(session) => session,
            Err(message) => return failure("SessionError", message, String::new()),
        };
        let slot = session.output.clone();
        let closed = session.closed.clone();
        // Held here too, so a call that panics still gives what it printed.
        let collected = Arc::new(Mutex::new(String::new()));
        let printing = collected.clone();
        let ran = session.engine.run(move |interpreter| {
            if closed.load(Ordering::SeqCst) {
                return Err(Failure::new(
                    "Interrupted",
                    "the session was closed before this call started",
                ));
            }
            // Every call sets both, so nothing a failed call left behind lasts.
            let printed: bl_embed::Sink = Arc::new(move |text: &str| match &*lock(&slot) {
                // Called with the lock held; see OutputSlot.
                Some(callback) => callback.send(text),
                None => lock(&printing).push_str(text),
            });
            let warned = printed.clone();
            bl_runtime::builtins::set_output_sink(Some(printed));
            bl_core::warnings::set_sink(Some(Arc::new(move |message: &str| {
                warned(&format!("Warning: {message}\n"))
            })));
            let result = body(interpreter);
            bl_runtime::builtins::set_output_sink(None);
            bl_core::warnings::set_sink(None);
            result
        });
        let output = std::mem::take(&mut *lock(&collected));
        match ran.and_then(|result| result) {
            Ok(value) => match wire::reply(&value, &output, &mut lock(&session.handles)) {
                Ok(text) => text,
                Err(error) => failure(&error.kind, error.message, output),
            },
            Err(error) => failure(&error.kind, error.message, output),
        }
    }));
    outcome.unwrap_or_else(|_| failure("Panic", "the C interface panicked", String::new()))
}

/// Runs BioLang source in a session.
pub fn eval(id: u64, source: &str) -> String {
    let source = source.to_string();
    with_session(id, move |interpreter| {
        bl_embed::eval_source(interpreter, &source)
    })
}

/// Calls a function, a builtin or one the session defined, with arguments
/// given as a JSON array of wire values.
pub fn call(id: u64, name: &str, arguments: &str) -> String {
    let arguments = match decode_text(id, arguments) {
        // Unshared, so the list is taken, not copied.
        Ok(Value::List(items)) => Arc::try_unwrap(items).unwrap_or_else(|items| (*items).clone()),
        Ok(_) => {
            return failure(
                "ArgumentError",
                "the arguments are a JSON array",
                String::new(),
            )
        }
        Err(error) => return failure(&error.kind, error.message, String::new()),
    };
    let name = name.to_string();
    with_session(id, move |interpreter| {
        bl_embed::call_function(interpreter, &name, arguments)
    })
}

/// Registers a package bundle in a session; the result's value is the
/// package's name.
pub fn register_package(id: u64, bundle: &str) -> String {
    let bundle = bundle.to_string();
    with_session(id, move |interpreter| {
        bl_embed::register_package(interpreter, &bundle)
    })
}

/// A session variable's value.
pub fn get(id: u64, name: &str) -> String {
    let name = name.to_string();
    with_session(id, move |interpreter| {
        bl_embed::get_variable(interpreter, &name)
    })
}

/// Defines a session variable from a wire value; the result's value is nil.
pub fn set(id: u64, name: &str, value: &str) -> String {
    let value = match decode_text(id, value) {
        Ok(value) => value,
        Err(error) => return failure(&error.kind, error.message, String::new()),
    };
    let name = name.to_string();
    with_session(id, move |interpreter| {
        bl_embed::set_variable(interpreter, &name, value).map(|()| Value::Nil)
    })
}

/// Wire values from JSON text, read straight into BioLang values, with the
/// session's handles resolved. With no such session there are no handles;
/// the call that follows says the session is missing.
fn decode_text(id: u64, text: &str) -> Result<Value, Failure> {
    bl_core::memory::ensure(text.len(), "the value").map_err(|e| Failure::from_error(&e, None))?;
    let decoded = match session(id) {
        Ok(session) => wire::decode_text(text, &lock(&session.handles)),
        Err(_) => wire::decode_text(text, &wire::Handles::default()),
    };
    // The reader gives every error as text, one for want of memory too.
    decoded.map_err(|e| match e.strip_prefix("MemoryError: ") {
        Some(message) => Failure::new("MemoryError", message),
        None => Failure::new("ArgumentError", e),
    })
}

/// Opens a session; 0 if its thread could not be started.
pub fn open() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Ok(engine) = Engine::start() else {
        return 0;
    };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let session = Session {
        engine,
        output: Arc::new(Mutex::new(None)),
        closed: Arc::new(AtomicBool::new(false)),
        handles: Mutex::new(wire::Handles::default()),
    };
    lock(registry()).insert(id, Arc::new(session));
    id
}

/// Closes a session; false when there was none. A call running on it is
/// interrupted (it returns an "Interrupted" error), calls queued behind it
/// fail without starting, and close returns once they have all returned.
/// Closing used to return at once and leave a running call going for ever.
pub fn close(id: u64) -> bool {
    let removed = lock(registry()).remove(&id);
    match removed {
        Some(session) => {
            // From here a call still running keeps its printing in its
            // result, so the host may free the callback.
            *lock(&session.output) = None;
            // In this order: a call that starts after the flag is set sees
            // it and stops; one already running is marked busy, so the
            // interrupt reaches it.
            session.closed.store(true, Ordering::SeqCst);
            session.engine.interrupt();
            // Runs after every call queued before it, so when it returns the
            // engine is idle and the session can go.
            let _ = session.engine.run(|_| ());
            true
        }
        None => false,
    }
}

/// Forgets a value the session sent out by handle; false when there is no
/// such session or handle. Closing the session forgets them all.
pub fn release(id: u64, handle: u64) -> bool {
    match session(id) {
        Ok(session) => lock(&session.handles).release(handle),
        Err(_) => false,
    }
}

/// Asks the session's running call to stop; false when there is no session.
pub fn interrupt(id: u64) -> bool {
    match session(id) {
        Ok(session) => {
            session.engine.interrupt();
            true
        }
        Err(_) => false,
    }
}

// ── The C interface ────────────────────────────────────────────────────────

/// The engine's version, as a static string the caller must not free.
#[no_mangle]
pub extern "C" fn bl_version() -> *const c_char {
    static VERSION: OnceLock<CString> = OnceLock::new();
    VERSION
        .get_or_init(|| CString::new(env!("CARGO_PKG_VERSION")).unwrap())
        .as_ptr()
}

/// The version of this interface and its wire format.
#[no_mangle]
pub extern "C" fn bl_interface_version() -> u32 {
    INTERFACE_VERSION
}

/// Opens a session; 0 if it could not be opened.
#[no_mangle]
pub extern "C" fn bl_session_open() -> u64 {
    catch_unwind(open).unwrap_or(0)
}

/// Closes a session: 0 when it was open, -1 when there was none. A call
/// running on the session from another thread is interrupted and returns an
/// "Interrupted" error; this waits for it before returning.
#[no_mangle]
pub extern "C" fn bl_session_close(session: u64) -> i32 {
    match catch_unwind(|| close(session)) {
        Ok(true) => 0,
        _ => -1,
    }
}

/// Sends what the session prints to `callback` as it is printed, or, with a
/// null callback, back in each result's "output". 0, or -1 for no session.
///
/// Once this returns, the old callback is not called again, even by a call
/// that is still running; it waits for one under way to return.
///
/// # Safety
/// `callback`, when not null, must stay callable, and `context` valid for it,
/// until the callback is replaced or the session closed. It is called on the
/// session's engine thread, during a call, while the caller waits, and must
/// not call this function or `bl_session_close` for its own session.
#[no_mangle]
pub unsafe extern "C" fn bl_session_set_output(
    session: u64,
    callback: Option<extern "C" fn(*mut c_void, *const c_char)>,
    context: *mut c_void,
) -> i32 {
    let replaced = catch_unwind(AssertUnwindSafe(|| {
        let session = self::session(session).ok()?;
        *lock(&session.output) = callback.map(|function| OutputCallback { function, context });
        Some(())
    }));
    match replaced {
        Ok(Some(())) => 0,
        _ => -1,
    }
}

/// Asks the session's running call to stop: it fails with kind
/// "Interrupted" at its next statement or call, and the session stays usable.
/// Callable from any thread while another waits on the call. 0, or -1 for no
/// session.
#[no_mangle]
pub extern "C" fn bl_session_interrupt(session: u64) -> i32 {
    match catch_unwind(|| interrupt(session)) {
        Ok(true) => 0,
        _ => -1,
    }
}

/// Runs BioLang source. Returns result JSON for `bl_string_free`:
/// `{"ok": true, "value": ..., "output": "..."}` or
/// `{"ok": false, "error": {"kind": "...", "message": "..."}, "output": "..."}`.
///
/// # Safety
/// `source` is null or a NUL-terminated string valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_eval(session: u64, source: *const c_char) -> *mut c_char {
    respond(|| match text_in(source, "the source") {
        Ok(source) => eval(session, source),
        Err(message) => failure("ArgumentError", message, String::new()),
    })
}

/// Registers a package bundle (JSON) in the session. Returns result JSON, as
/// `bl_eval` does; the value is the package's name.
///
/// # Safety
/// `bundle` is null or a NUL-terminated string valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_register_package(session: u64, bundle: *const c_char) -> *mut c_char {
    respond(|| match text_in(bundle, "the bundle") {
        Ok(bundle) => register_package(session, bundle),
        Err(message) => failure("ArgumentError", message, String::new()),
    })
}

/// Calls a function by name with a JSON array of wire values. Returns result
/// JSON, as `bl_eval` does.
///
/// # Safety
/// `name` and `arguments` are null or NUL-terminated strings valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_call(
    session: u64,
    name: *const c_char,
    arguments: *const c_char,
) -> *mut c_char {
    respond(|| {
        match (
            text_in(name, "the name"),
            text_in(arguments, "the arguments"),
        ) {
            (Ok(name), Ok(arguments)) => call(session, name, arguments),
            (Err(message), _) | (_, Err(message)) => {
                failure("ArgumentError", message, String::new())
            }
        }
    })
}

/// A session variable, as result JSON.
///
/// # Safety
/// `name` is null or a NUL-terminated string valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_get(session: u64, name: *const c_char) -> *mut c_char {
    respond(|| match text_in(name, "the name") {
        Ok(name) => get(session, name),
        Err(message) => failure("ArgumentError", message, String::new()),
    })
}

/// Defines a session variable from a wire value, as result JSON.
///
/// # Safety
/// `name` and `value` are null or NUL-terminated strings valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_set(
    session: u64,
    name: *const c_char,
    value: *const c_char,
) -> *mut c_char {
    respond(
        || match (text_in(name, "the name"), text_in(value, "the value")) {
            (Ok(name), Ok(value)) => set(session, name, value),
            (Err(message), _) | (_, Err(message)) => {
                failure("ArgumentError", message, String::new())
            }
        },
    )
}

/// Forgets a value the session sent out as `{"$handle": n}`, so its memory
/// can go: 0, or -1 when there is no such session or handle.
#[no_mangle]
pub extern "C" fn bl_handle_release(session: u64, handle: u64) -> i32 {
    match catch_unwind(|| release(session, handle)) {
        Ok(true) => 0,
        _ => -1,
    }
}

/// Frees a string this library returned. Null is ignored.
///
/// # Safety
/// `text` is null or a string from this library not yet freed.
#[no_mangle]
pub unsafe extern "C" fn bl_string_free(text: *mut c_char) {
    if !text.is_null() {
        drop(CString::from_raw(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_fails_or_panics_returns_what_it_printed() {
        let id = open();
        let read = |text: String| serde_json::from_str::<serde_json::Value>(&text).unwrap();
        let got = read(eval(
            id,
            "println(plot([{x: 1, y: 2}, {x: 2, y: 4}] |> to_table()))\nmissing_name",
        ));
        assert_eq!(got["error"]["kind"], "NameError");
        assert!(got["output"].as_str().unwrap().contains("</svg>"));
        let got = read(with_session(id, |interpreter| {
            bl_embed::eval_source(interpreter, "println(\"before\")")?;
            panic!("boom")
        }));
        assert_eq!(got["error"]["kind"], "Panic");
        assert_eq!(got["output"], "before\n");
        assert_eq!(read(eval(id, "1"))["output"], "");
        close(id);
    }
}
