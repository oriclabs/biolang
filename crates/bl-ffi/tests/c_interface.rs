//! The C interface, called as C calls it: through the exported functions,
//! with C strings. The conformance cases are the ones every SDK runs.

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::Mutex;

use biolang::{
    bl_call, bl_eval, bl_get, bl_handle_release, bl_interface_version, bl_register_package,
    bl_session_close, bl_session_open, bl_session_set_output, bl_set, bl_string_free, bl_version,
};
use serde_json::Value as Json;

/// Takes a result string from the library, frees it, and parses it.
fn result(text: *mut c_char) -> Json {
    assert!(!text.is_null());
    let json = unsafe { CStr::from_ptr(text) }
        .to_str()
        .unwrap()
        .to_string();
    unsafe { bl_string_free(text) };
    serde_json::from_str(&json).unwrap_or_else(|e| panic!("not JSON ({e}): {json}"))
}

fn c(text: &str) -> CString {
    CString::new(text).unwrap()
}

fn eval(session: u64, source: &str) -> Json {
    result(unsafe { bl_eval(session, c(source).as_ptr()) })
}

#[test]
fn the_conformance_cases_pass() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../sdk/conformance/cases.json"
    );
    let cases: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(cases["interface_version"], bl_interface_version());
    let mut failures = Vec::new();
    for case in cases["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let session = bl_session_open();
        for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let got = if let Some(source) = step["eval"].as_str() {
                eval(session, source)
            } else if let Some(function) = step["call"].as_str() {
                let args = c(&step["args"].to_string());
                result(unsafe { bl_call(session, c(function).as_ptr(), args.as_ptr()) })
            } else if let Some(variable) = step["set"].as_str() {
                let value = c(&step["value"].to_string());
                result(unsafe { bl_set(session, c(variable).as_ptr(), value.as_ptr()) })
            } else if let Some(variable) = step["get"].as_str() {
                result(unsafe { bl_get(session, c(variable).as_ptr()) })
            } else if let Some(handle) = step["release"].as_u64() {
                serde_json::json!({"ok": bl_handle_release(session, handle) == 0})
            } else {
                panic!("{name}: step {i} has no operation");
            };
            let expect = &step["expect"];
            let mut wrong = Vec::new();
            if got["ok"] != expect["ok"] {
                wrong.push("ok");
            }
            if expect.get("value").is_some() && got["value"] != expect["value"] {
                wrong.push("value");
            }
            if expect.get("output").is_some() && got["output"] != expect["output"] {
                wrong.push("output");
            }
            if expect.get("error_kind").is_some() && got["error"]["kind"] != expect["error_kind"] {
                wrong.push("error_kind");
            }
            if let Some(part) = expect["error_contains"].as_str() {
                if !got["error"]["message"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(part)
                {
                    wrong.push("error_contains");
                }
            }
            if !wrong.is_empty() {
                failures.push(format!("{name}, step {i}: {wrong:?} wrong in {got}"));
            }
        }
        assert_eq!(bl_session_close(session), 0);
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn a_handle_is_the_value_until_it_is_released() {
    let session = bl_session_open();
    let made = eval(
        session,
        r#"[variant("chr1", 100, "A", "G"), interval("chr2", 1, 5)]"#,
    );
    assert_eq!(made["value"][0]["$handle"], 1, "{made}");
    assert_eq!(made["value"][0]["type"], "Variant", "{made}");
    assert_eq!(made["value"][0]["fields"]["pos"], 100, "{made}");
    assert_eq!(made["value"][1]["$handle"], 2, "{made}");
    // What came out goes back in whole: the extra keys are only for showing.
    let back = c(&format!("[{}]", made["value"][0]));
    let snp = result(unsafe { bl_call(session, c("is_snp").as_ptr(), back.as_ptr()) });
    assert_eq!(snp["value"], true, "{snp}");
    assert_eq!(bl_handle_release(session, 1), 0);
    assert_eq!(bl_handle_release(session, 1), -1);
    let gone = result(unsafe { bl_call(session, c("is_snp").as_ptr(), back.as_ptr()) });
    assert_eq!(gone["error"]["kind"], "ArgumentError", "{gone}");
    // Handles belong to their session.
    let other = bl_session_open();
    let elsewhere = c(r#"[{"$handle": 2}]"#);
    let wrong = result(unsafe { bl_call(other, c("len").as_ptr(), elsewhere.as_ptr()) });
    assert_eq!(wrong["ok"], false, "{wrong}");
    assert_eq!(bl_session_close(other), 0);
    assert_eq!(bl_session_close(session), 0);
    assert_eq!(bl_handle_release(session, 2), -1);
}

#[test]
fn versions_are_reported() {
    let version = unsafe { CStr::from_ptr(bl_version()) }.to_str().unwrap();
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    assert_eq!(bl_interface_version(), 1);
}

#[test]
fn a_closed_or_invented_session_is_an_error_not_a_crash() {
    let session = bl_session_open();
    assert_ne!(session, 0);
    assert_eq!(bl_session_close(session), 0);
    // Closed twice, and used after closing.
    assert_eq!(bl_session_close(session), -1);
    let got = eval(session, "1");
    assert_eq!(got["ok"], false);
    assert_eq!(got["error"]["kind"], "SessionError");
    assert_eq!(eval(987_654_321, "1")["error"]["kind"], "SessionError");
}

#[test]
fn null_and_invalid_text_are_errors() {
    let session = bl_session_open();
    let got = result(unsafe { bl_eval(session, std::ptr::null()) });
    assert_eq!(got["error"]["kind"], "ArgumentError");
    let got = result(unsafe { bl_call(session, c("len").as_ptr(), std::ptr::null()) });
    assert_eq!(got["error"]["kind"], "ArgumentError");
    // 0xFF is never UTF-8.
    let bad = [b'1', 0xFF, 0];
    let got = result(unsafe { bl_eval(session, bad.as_ptr() as *const c_char) });
    assert!(
        got["error"]["message"].as_str().unwrap().contains("UTF-8"),
        "{got}"
    );
    unsafe { bl_string_free(std::ptr::null_mut()) };
    bl_session_close(session);
}

#[test]
fn sessions_are_separate() {
    let (a, b) = (bl_session_open(), bl_session_open());
    eval(a, "let x = 1");
    assert_eq!(eval(b, "x")["ok"], false);
    assert_eq!(eval(a, "x")["value"], 1);
    bl_session_close(a);
    bl_session_close(b);
}

#[test]
fn threads_sharing_a_session_take_turns() {
    let session = bl_session_open();
    eval(session, "let counter = 0");
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..25 {
                    let got = eval(session, "counter = counter + 1");
                    assert_eq!(got["ok"], true, "{got}");
                }
            });
        }
    });
    assert_eq!(eval(session, "counter")["value"], 200);
    bl_session_close(session);
}

static PRINTED: Mutex<String> = Mutex::new(String::new());

extern "C" fn collect(context: *mut c_void, text: *const c_char) {
    assert_eq!(context as usize, 7);
    let text = unsafe { CStr::from_ptr(text) }.to_str().unwrap();
    PRINTED.lock().unwrap().push_str(text);
}

#[test]
fn printing_can_be_streamed_to_a_callback() {
    let session = bl_session_open();
    let context = 7usize as *mut c_void;
    assert_eq!(
        unsafe { bl_session_set_output(session, Some(collect), context) },
        0
    );
    let got = eval(session, "println(\"one\")\nprintln(\"two\")\n3");
    assert_eq!(got["value"], 3);
    assert_eq!(got["output"], "");
    assert_eq!(*PRINTED.lock().unwrap(), "one\ntwo\n");
    // With the callback taken away, printing is in the result again.
    assert_eq!(
        unsafe { bl_session_set_output(session, None, std::ptr::null_mut()) },
        0
    );
    assert_eq!(eval(session, "print(\"back\")")["output"], "back");
    assert_eq!(
        unsafe { bl_session_set_output(0, None, std::ptr::null_mut()) },
        -1
    );
    bl_session_close(session);
}

#[test]
fn a_deep_recursion_does_not_overflow_the_callers_stack() {
    // Run on a thread with a .NET-sized stack: the engine must not use it.
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let session = bl_session_open();
            eval(
                session,
                "fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }",
            );
            let got = eval(session, "depth(590)");
            assert_eq!(got["value"], 590, "{got}");
            // Past the interpreter's limit it is an error, not a crash.
            let got = eval(session, "depth(100000)");
            assert_eq!(got["error"]["kind"], "RecursionLimit", "{got}");
            bl_session_close(session);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_running_call_can_be_interrupted() {
    let session = bl_session_open();
    std::thread::scope(|scope| {
        let running = scope.spawn(|| eval(session, "let n = 0\nwhile true { n = n + 1 }"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(biolang::bl_session_interrupt(session), 0);
        let got = running.join().unwrap();
        assert_eq!(got["error"]["kind"], "Interrupted", "{got}");
    });
    assert_eq!(eval(session, "1 + 1")["value"], 2);
    assert_eq!(biolang::bl_session_interrupt(987_654_321), -1);
    bl_session_close(session);
}

#[test]
fn closing_a_session_stops_the_call_running_on_it() {
    // Closing used to return at once while the running call went on for
    // ever (and interrupt then said there was no session).
    let session = bl_session_open();
    std::thread::scope(|scope| {
        let running = scope.spawn(|| eval(session, "let n = 0\nwhile true { n = n + 1 }"));
        // A call queued behind it fails without starting.
        let queued = scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(150));
            eval(session, "1 + 1")
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        let started = std::time::Instant::now();
        assert_eq!(bl_session_close(session), 0);
        let got = running.join().unwrap();
        assert_eq!(got["error"]["kind"], "Interrupted", "{got}");
        let got = queued.join().unwrap();
        assert_eq!(got["ok"], false, "{got}");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    });
    assert_eq!(biolang::bl_session_interrupt(session), -1);
    assert_eq!(bl_session_close(session), -1);
    assert_eq!(eval(session, "1")["error"]["kind"], "SessionError");
}

/// A callback's state: whether it has been called, and whether it was
/// called after the host was told it no longer would be.
struct Retired {
    calls: std::sync::atomic::AtomicUsize,
    retired: std::sync::atomic::AtomicBool,
    late: std::sync::atomic::AtomicBool,
}

extern "C" fn count_call(context: *mut c_void, _text: *const c_char) {
    use std::sync::atomic::Ordering;
    let state = unsafe { &*(context as *const Retired) };
    if state.retired.load(Ordering::SeqCst) {
        state.late.store(true, Ordering::SeqCst);
    }
    state.calls.fetch_add(1, Ordering::SeqCst);
    // Long enough that a replacement lands while a call is under way.
    std::thread::sleep(std::time::Duration::from_millis(2));
}

/// Prints in a loop on `session` while `retire` takes the callback away,
/// and reports whether the old callback was called after `retire` returned.
/// A host frees a callback (a .NET delegate, a Dart closure) once it is
/// replaced or the session closed, so a later call would be a crash.
fn called_after(retire: impl FnOnce(u64)) -> bool {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let state = Box::leak(Box::new(Retired {
        calls: AtomicUsize::new(0),
        retired: AtomicBool::new(false),
        late: AtomicBool::new(false),
    }));
    let session = bl_session_open();
    let context = state as *const Retired as *mut c_void;
    unsafe { bl_session_set_output(session, Some(count_call), context) };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            eval(
                session,
                "let n = 0\nwhile n < 2000 { print(\".\")\nn = n + 1 }",
            )
        });
        while state.calls.load(Ordering::SeqCst) < 5 {
            std::thread::yield_now();
        }
        retire(session);
        state.retired.store(true, Ordering::SeqCst);
        // Let the call go on printing for a while, then stop it.
        std::thread::sleep(std::time::Duration::from_millis(100));
        biolang::bl_session_interrupt(session);
    });
    bl_session_close(session);
    state.late.load(Ordering::SeqCst)
}

#[test]
fn a_replaced_callback_is_not_called_once_the_replacement_returns() {
    let late = called_after(|session| unsafe {
        bl_session_set_output(session, None, std::ptr::null_mut());
    });
    assert!(
        !late,
        "the old callback was called after bl_session_set_output returned"
    );
}

#[test]
fn a_callback_is_not_called_once_its_session_is_closed() {
    let late = called_after(|session| {
        bl_session_close(session);
    });
    assert!(
        !late,
        "the callback was called after bl_session_close returned"
    );
}

#[test]
fn a_registered_package_is_imported_by_name() {
    let session = bl_session_open();
    let bundle = serde_json::json!({
        "schema": 1, "name": "calc", "version": "0.1.0", "capabilities": [],
        "modules": {"calc": "fn twice(x) { x * 2 }\n"}
    })
    .to_string();
    let registered = result(unsafe { bl_register_package(session, c(&bundle).as_ptr()) });
    assert_eq!(registered["ok"], true, "{registered}");
    assert_eq!(registered["value"], "calc");
    let value = eval(session, "import \"calc\" as c\nc.twice(21)");
    assert_eq!(value["value"], 42, "{value}");
    let refused = result(unsafe { bl_register_package(session, c("{}").as_ptr()) });
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["error"]["kind"], "PackageError", "{refused}");
    bl_session_close(session);
}
