//! Files the host hands to the runtime, for readers that need bytes
//! (`read_sav`, `read_dta`, `read_excel`, `excel_sheets`, `read_pzfx`) in
//! builds with no filesystem: the browser.
//!
//! A host either registers a file's bytes up front (`register_file`, which
//! `bl-wasm` exports to JavaScript) or installs a hook that is asked for a
//! path on demand (the browser bridge's `__blFetch.syncBytes`). Registered
//! files are looked up first. Native builds read the disk and do not use
//! this.

use std::collections::HashMap;
use std::sync::Arc;

use bl_core::error::{BioLangError, ErrorKind, Result};

/// Asked for a file's bytes by path; `Err` carries the host's reason.
pub type BytesHook = dyn Fn(&str) -> std::result::Result<Vec<u8>, String>;

thread_local! {
    static FILES: std::cell::RefCell<HashMap<String, Arc<Vec<u8>>>> =
        std::cell::RefCell::new(HashMap::new());
    static HOOK: std::cell::RefCell<Option<Arc<BytesHook>>> =
        const { std::cell::RefCell::new(None) };
}

/// One spelling for a path: forward slashes, no leading `./`.
fn normalize(path: &str) -> String {
    let forward = path.replace('\\', "/");
    let mut rest = forward.as_str();
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped;
    }
    rest.to_string()
}

/// Make `bytes` readable at `path`, replacing any file registered there.
pub fn register_file(path: &str, bytes: Vec<u8>) {
    FILES.with(|files| {
        files.borrow_mut().insert(normalize(path), Arc::new(bytes));
    });
}

/// Forget the file registered at `path`.
pub fn unregister_file(path: &str) {
    FILES.with(|files| {
        files.borrow_mut().remove(&normalize(path));
    });
}

/// Forget every registered file.
pub fn clear_files() {
    FILES.with(|files| files.borrow_mut().clear());
}

/// Install (or remove) the hook asked for files that were not registered.
pub fn set_bytes_hook(hook: Option<Arc<BytesHook>>) {
    HOOK.with(|h| *h.borrow_mut() = hook);
}

/// The bytes of `path` from the registered files or the host's hook; an
/// error naming `func` otherwise.
pub fn read_registered(path: &str, func: &str) -> Result<Vec<u8>> {
    let key = normalize(path);
    if let Some(bytes) = FILES.with(|files| files.borrow().get(&key).cloned()) {
        return Ok(bytes.as_ref().clone());
    }
    let hook = HOOK.with(|h| h.borrow().clone());
    match hook {
        Some(hook) => hook(&key).map_err(|reason| {
            BioLangError::runtime(ErrorKind::IOError, format!("{func}(): {reason}"), None)
        }),
        None => Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!(
                "{func}(): '{path}' has not been provided. This build has no filesystem; \
                 the host page must hand the file over first (register_file in the \
                 JavaScript API, or add it to the workspace)."
            ),
            None,
        )),
    }
}
