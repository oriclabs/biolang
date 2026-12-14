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

/// Asked for up to `len` bytes of a file, starting at byte `offset`.
/// `Ok(None)`: the host does not hold this file. `Ok(Some(bytes))` with no
/// bytes: the end of the file. Lets a reader go through a file far larger
/// than memory, one piece at a time.
pub type ChunkHook = dyn Fn(&str, u64, usize) -> std::result::Result<Option<Vec<u8>>, String>;

thread_local! {
    static FILES: std::cell::RefCell<HashMap<String, Arc<Vec<u8>>>> =
        std::cell::RefCell::new(HashMap::new());
    static HOOK: std::cell::RefCell<Option<Arc<BytesHook>>> =
        const { std::cell::RefCell::new(None) };
    static CHUNK_HOOK: std::cell::RefCell<Option<Arc<ChunkHook>>> =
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

/// Install (or remove) the hook asked for pieces of files.
pub fn set_chunk_hook(hook: Option<Arc<ChunkHook>>) {
    CHUNK_HOOK.with(|h| *h.borrow_mut() = hook);
}

/// Up to `len` bytes of `path` from `offset`, from the registered files or
/// the chunk hook. `Ok(None)` when neither holds the file.
pub fn read_piece(
    path: &str,
    offset: u64,
    len: usize,
) -> std::result::Result<Option<Vec<u8>>, String> {
    if let Some(bytes) = FILES.with(|files| files.borrow().get(path).cloned()) {
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        let end = start.saturating_add(len).min(bytes.len());
        return Ok(Some(bytes[start..end].to_vec()));
    }
    match CHUNK_HOOK.with(|h| h.borrow().clone()) {
        Some(hook) => hook(path, offset, len),
        None => Ok(None),
    }
}

/// As [`read_piece`], for a path as a script wrote it.
pub fn read_piece_of(
    path: &str,
    offset: u64,
    len: usize,
) -> std::result::Result<Option<Vec<u8>>, String> {
    read_piece(&normalize(path), offset, len)
}

/// Reads a file the host holds, one piece at a time, so that a file larger
/// than memory can be streamed. Holds only the path and the position; each
/// read asks the registered files or the chunk hook for the next piece.
pub struct ChunkReader {
    path: String,
    offset: u64,
}

impl ChunkReader {
    /// A reader for `path`, or `None` when the host does not hold the file
    /// in pieces (the caller then falls back to fetching its text).
    pub fn open(path: &str) -> Option<ChunkReader> {
        let path = normalize(path);
        match read_piece(&path, 0, 0) {
            Ok(Some(_)) => Some(ChunkReader { path, offset: 0 }),
            _ => None,
        }
    }
}

impl std::io::Read for ChunkReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match read_piece(&self.path, self.offset, buf.len()) {
            Ok(Some(bytes)) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                self.offset += n as u64;
                Ok(n)
            }
            Ok(None) => Err(std::io::Error::other(format!(
                "'{}' is no longer available; add the file again",
                self.path
            ))),
            Err(reason) => Err(std::io::Error::other(reason)),
        }
    }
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
