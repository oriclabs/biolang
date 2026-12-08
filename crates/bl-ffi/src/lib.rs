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
//! - Each session has its own lock: two threads calling one session take
//!   turns instead of racing.
//! - Every entry point catches panics, which must not unwind into C, and
//!   returns them as errors.
//! - Null pointers and text that is not UTF-8 are errors.
//! - One rule is left to the caller: a string this library returns is freed
//!   with `bl_string_free`, once. The SDKs do this for their users.

pub mod wire;

use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bl_core::value::Value;
use bl_runtime::Interpreter;
use serde_json::{json, Value as Json};

/// The version of the C interface: the functions and the wire format. It
/// changes when either does, which the engine's own version does not say.
pub const INTERFACE_VERSION: u32 = 1;

/// What a session prints, when the host asks for it as it happens.
#[derive(Clone, Copy)]
struct OutputCallback {
    function: extern "C" fn(*mut c_void, *const c_char),
    context: *mut c_void,
}

// SAFETY: the callback is only called on the thread that made the call it
// belongs to, while that call runs; the header asks the host for a context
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

struct Session {
    interpreter: Interpreter,
    output: Option<OutputCallback>,
}

type Registry = Mutex<HashMap<u64, Arc<Mutex<Session>>>>;

fn registry() -> &'static Registry {
    static SESSIONS: OnceLock<Registry> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn session(id: u64) -> Result<Arc<Mutex<Session>>, String> {
    registry()
        .lock()
        .map_err(|_| "the session registry is unusable after a panic".to_string())?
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
fn text_out(text: String) -> *mut c_char {
    // serde_json escapes a NUL inside a string, so a JSON result has none.
    CString::new(text)
        .unwrap_or_else(|_| CString::new("{\"ok\":false}").unwrap())
        .into_raw()
}

fn failure(kind: &str, message: impl Into<String>, output: String) -> Json {
    json!({"ok": false, "error": {"kind": kind, "message": message.into()}, "output": output})
}

/// Runs `body` with the session's printing captured, and returns the result
/// JSON. A panic anywhere inside becomes an error.
fn with_session(
    id: u64,
    body: impl FnOnce(&mut Interpreter) -> Result<Value, (String, String)>,
) -> Json {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let shared = match session(id) {
            Ok(shared) => shared,
            Err(message) => return failure("SessionError", message, String::new()),
        };
        // A panic in an earlier call poisons the lock; the session is still
        // whole (every call ends here or in the catch below), so carry on.
        let mut guard = shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let session = &mut *guard;

        let collected = Arc::new(Mutex::new(String::new()));
        match session.output {
            Some(callback) => {
                bl_runtime::builtins::set_output_sink(Some(Arc::new(move |text: &str| {
                    callback.send(text)
                })))
            }
            None => bl_runtime::builtins::set_output_buffer(Some(collected.clone())),
        }
        let warnings = collected.clone();
        let callback = session.output;
        bl_core::warnings::set_sink(Some(Arc::new(move |message: &str| {
            let line = format!("Warning: {message}\n");
            match callback {
                Some(callback) => callback.send(&line),
                None => {
                    if let Ok(mut out) = warnings.lock() {
                        out.push_str(&line);
                    }
                }
            }
        })));

        let result = body(&mut session.interpreter);

        bl_runtime::builtins::set_output_sink(None);
        bl_runtime::builtins::set_output_buffer(None);
        bl_core::warnings::set_sink(None);
        let output = collected.lock().map(|s| s.clone()).unwrap_or_default();
        match result {
            Ok(value) => json!({"ok": true, "value": wire::encode(&value), "output": output}),
            Err((kind, message)) => failure(&kind, message, output),
        }
    }));
    outcome.unwrap_or_else(|panic| {
        bl_runtime::builtins::set_output_sink(None);
        bl_runtime::builtins::set_output_buffer(None);
        bl_core::warnings::set_sink(None);
        let message = panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "the engine panicked".into());
        failure("Panic", message, String::new())
    })
}

fn engine_error(error: bl_core::error::BioLangError, source: Option<&str>) -> (String, String) {
    let message = match source {
        Some(source) => error.format_with_source(source),
        None => error.message.clone(),
    };
    (format!("{:?}", error.kind), message)
}

/// Runs BioLang source in a session.
pub fn eval(id: u64, source: &str) -> Json {
    with_session(id, |interpreter| {
        let tokens = bl_lexer::Lexer::new(source)
            .tokenize()
            .map_err(|e| engine_error(e, Some(source)))?;
        let parsed = bl_parser::Parser::new(tokens)
            .parse()
            .map_err(|e| engine_error(e, Some(source)))?;
        if let Some(error) = parsed.errors.into_iter().next() {
            return Err(engine_error(error, Some(source)));
        }
        interpreter
            .run(&parsed.program)
            .map_err(|e| engine_error(e, Some(source)))
    })
}

/// Calls a function, a builtin or one the session defined, with arguments
/// given as a JSON array of wire values.
pub fn call(id: u64, name: &str, arguments: &str) -> Json {
    with_session(id, |interpreter| {
        let arguments = match decode_text(arguments)? {
            Value::List(items) => items.as_ref().clone(),
            _ => {
                return Err((
                    "ArgumentError".into(),
                    "the arguments are a JSON array".into(),
                ))
            }
        };
        interpreter
            .call_named_value(name, arguments)
            .map_err(|e| engine_error(e, None))
    })
}

/// A session variable's value.
pub fn get(id: u64, name: &str) -> Json {
    with_session(id, |interpreter| {
        interpreter
            .env()
            .lookup(name)
            .cloned()
            .ok_or_else(|| ("NameError".into(), format!("undefined variable '{name}'")))
    })
}

/// Defines a session variable from a wire value; the result's value is nil.
pub fn set(id: u64, name: &str, value: &str) -> Json {
    with_session(id, |interpreter| {
        if !is_identifier(name) {
            return Err((
                "ArgumentError".into(),
                format!("'{name}' is not a variable name"),
            ));
        }
        let value = decode_text(value)?;
        interpreter.env_mut().define(name.to_string(), value);
        Ok(Value::Nil)
    })
}

fn decode_text(text: &str) -> Result<Value, (String, String)> {
    let json: Json = serde_json::from_str(text)
        .map_err(|e| ("ArgumentError".to_string(), format!("not JSON: {e}")))?;
    wire::decode(&json).map_err(|e| ("ArgumentError".to_string(), e))
}

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Opens a session.
pub fn open() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let session = Session {
        interpreter: Interpreter::new(),
        output: None,
    };
    if let Ok(mut sessions) = registry().lock() {
        sessions.insert(id, Arc::new(Mutex::new(session)));
        id
    } else {
        0
    }
}

/// Closes a session; false when there was none.
pub fn close(id: u64) -> bool {
    registry()
        .lock()
        .map(|mut sessions| sessions.remove(&id).is_some())
        .unwrap_or(false)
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

/// Closes a session: 0 when it was open, -1 when there was none.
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
/// # Safety
/// `callback`, when not null, must stay callable, and `context` valid for it,
/// until the callback is replaced or the session closed. It is called only
/// on the thread making a call, during that call.
#[no_mangle]
pub unsafe extern "C" fn bl_session_set_output(
    session: u64,
    callback: Option<extern "C" fn(*mut c_void, *const c_char)>,
    context: *mut c_void,
) -> i32 {
    let Ok(shared) = self::session(session) else {
        return -1;
    };
    let mut guard = shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.output = callback.map(|function| OutputCallback { function, context });
    0
}

/// Runs BioLang source. Returns result JSON for `bl_string_free`:
/// `{"ok": true, "value": ..., "output": "..."}` or
/// `{"ok": false, "error": {"kind": "...", "message": "..."}, "output": "..."}`.
///
/// # Safety
/// `source` is null or a NUL-terminated string valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_eval(session: u64, source: *const c_char) -> *mut c_char {
    let result = match text_in(source, "the source") {
        Ok(source) => eval(session, source),
        Err(message) => failure("ArgumentError", message, String::new()),
    };
    text_out(result.to_string())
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
    let result = match (
        text_in(name, "the name"),
        text_in(arguments, "the arguments"),
    ) {
        (Ok(name), Ok(arguments)) => call(session, name, arguments),
        (Err(message), _) | (_, Err(message)) => failure("ArgumentError", message, String::new()),
    };
    text_out(result.to_string())
}

/// A session variable, as result JSON.
///
/// # Safety
/// `name` is null or a NUL-terminated string valid for the call.
#[no_mangle]
pub unsafe extern "C" fn bl_get(session: u64, name: *const c_char) -> *mut c_char {
    let result = match text_in(name, "the name") {
        Ok(name) => get(session, name),
        Err(message) => failure("ArgumentError", message, String::new()),
    };
    text_out(result.to_string())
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
    let result = match (text_in(name, "the name"), text_in(value, "the value")) {
        (Ok(name), Ok(value)) => set(session, name, value),
        (Err(message), _) | (_, Err(message)) => failure("ArgumentError", message, String::new()),
    };
    text_out(result.to_string())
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
