use wasm_bindgen::prelude::*;

use bl_core::ast::FormatSpec;
use bl_core::error::{BioLangError, ErrorKind};
use bl_core::value::{Arity, Value};
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::builtins::{set_display_sink, set_output_buffer};
use bl_runtime::csv::set_fetch_hook;
use bl_runtime::Interpreter;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

mod javascript;
mod marshalling;

thread_local! {
    /// `Option` so `evaluate` can TAKE the interpreter out, run user code while
    /// holding no borrow, and put it back. wasm32 cannot unwind, so a panic
    /// inside user code would otherwise leak the `RefMut` guard forever and
    /// every later call would fail with "RefCell already borrowed" — one bad
    /// example on a docs page broke every Run button after it until reload.
    /// With the value taken out, a panic just leaves `None` and the next call
    /// starts from a fresh interpreter.
    static INTERPRETER: RefCell<Option<Interpreter>> = RefCell::new(Some(browser_interpreter()));
    static OUTPUT_BUF: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    static NEXT_SESSION_ID: Cell<u32> = const { Cell::new(1) };
}

fn next_session_id() -> u32 {
    NEXT_SESSION_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    })
}

fn javascript_error_text(value: &JsValue, fallback: impl FnOnce() -> String) -> String {
    value
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(value, &JsValue::from_str("message"))
                .ok()
                .and_then(|message| message.as_string())
        })
        .unwrap_or_else(fallback)
}

fn browser_interpreter() -> Interpreter {
    let mut interpreter = Interpreter::new();
    interpreter.register_virtual_module(
        "statistics",
        include_str!("../../../packages/statistics/src/mod.bl"),
    );
    interpreter.register_virtual_module(
        "statistics/src/tests",
        include_str!("../../../packages/statistics/src/tests.bl"),
    );
    interpreter.register_virtual_module(
        "statistics/src/correction",
        include_str!("../../../packages/statistics/src/correction.bl"),
    );
    interpreter.register_virtual_module(
        "statistics/src/explore",
        include_str!("../../../packages/statistics/src/explore.bl"),
    );
    interpreter.register_virtual_module(
        "statistics/src/tasks",
        include_str!("../../../packages/statistics/src/tasks.bl"),
    );
    interpreter.register_virtual_module(
        "statistics/src/intervals",
        include_str!("../../../packages/statistics/src/intervals.bl"),
    );
    interpreter.register_virtual_module(
        "statistics/src/bayes",
        include_str!("../../../packages/statistics/src/bayes.bl"),
    );
    interpreter
}

// JavaScript binding for synchronous XHR fetch
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__blFetch"], js_name = "sync")]
    fn js_fetch_sync(url: &str) -> JsValue;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "syncBytes")]
    fn js_fetch_bytes_sync(url: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "readChunk")]
    fn js_read_chunk(path: &str, offset: f64, length: u32) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "createFile")]
    fn js_create_file(path: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "writeFile")]
    fn js_write_file(number: u32, bytes: &[u8]) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "closeFile")]
    fn js_close_file(number: u32, keep: bool) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "request")]
    fn js_request(request: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "wait")]
    fn js_wait(milliseconds: f64) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blFetch"], js_name = "variable")]
    fn js_variable(name: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["performance"], js_name = "now")]
    fn js_now() -> f64;

    #[wasm_bindgen(catch, js_namespace = ["window", "__blCallbacks"], js_name = "call")]
    fn js_host_callback(name: &str, args: &JsValue) -> Result<JsValue, JsValue>;
}

/// Bridge JS __blFetch.sync to a Rust closure for CSV and bio I/O.
fn js_fetch_closure(url: &str) -> std::result::Result<String, String> {
    let result = js_fetch_sync(url);
    if result.is_null() || result.is_undefined() {
        return Err(format!("fetch failed for '{url}'"));
    }
    if let Some(text) = result.as_string() {
        if text.starts_with("ERROR:") {
            Err(text[6..].to_string())
        } else {
            Ok(text)
        }
    } else {
        Err("fetch returned non-string".into())
    }
}

/// Set up fetch hooks so read_csv/read_fasta/read_fastq/read_vcf/read_bed/read_gff
/// can access local files and URLs in WASM via the JS __blFetch bridge.
fn install_fetch_hooks() {
    let hook: Arc<dyn Fn(&str) -> std::result::Result<String, String>> = Arc::new(js_fetch_closure);
    set_fetch_hook(Some(hook));
}

/// Bridge JS __blFetch.syncBytes (optional: older hosts do not define it) to
/// the runtime, for readers that need bytes (read_sav, read_dta, read_excel,
/// read_pzfx). It returns a Uint8Array, or a string starting "ERROR:".
fn js_fetch_bytes_closure(path: &str) -> std::result::Result<Vec<u8>, String> {
    let result = js_fetch_bytes_sync(path).map_err(|_| {
        format!(
            "'{path}' has not been provided, and this page cannot hand over files by path. \
             Give the file to the session first (registerFile in the JavaScript API)."
        )
    })?;
    if let Some(text) = result.as_string() {
        return Err(text.strip_prefix("ERROR:").unwrap_or(&text).to_string());
    }
    if result.is_instance_of::<js_sys::Uint8Array>()
        || result.is_instance_of::<js_sys::ArrayBuffer>()
    {
        return Ok(js_sys::Uint8Array::new(&result).to_vec());
    }
    Err(format!(
        "could not read '{path}': the page returned something other than bytes"
    ))
}

/// Bridge JS __blFetch.readChunk (optional: older hosts do not define it) to
/// the runtime, so the bio readers can go through a file the page holds one
/// piece at a time instead of copying it into memory whole. The page returns
/// a Uint8Array (empty at the end of the file), null when it does not hold
/// the file, or a string starting "ERROR:". It must not throw: a throw reads
/// as "no readChunk here", and the reader falls back to the file's text.
fn js_read_chunk_closure(
    path: &str,
    offset: u64,
    length: usize,
) -> std::result::Result<Option<Vec<u8>>, String> {
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    let Ok(result) = js_read_chunk(path, offset as f64, length) else {
        return Ok(None);
    };
    if result.is_null() || result.is_undefined() {
        return Ok(None);
    }
    if let Some(text) = result.as_string() {
        return Err(text.strip_prefix("ERROR:").unwrap_or(&text).to_string());
    }
    if result.is_instance_of::<js_sys::Uint8Array>()
        || result.is_instance_of::<js_sys::ArrayBuffer>()
    {
        return Ok(Some(js_sys::Uint8Array::new(&result).to_vec()));
    }
    Err(format!(
        "could not read '{path}': the page returned something other than bytes"
    ))
}

/// The files of the JavaScript program around the module, for the readers and
/// writers that open files themselves (`bl_core::disk`). Reading goes through
/// the files handed over and `__blFetch.readChunk`, as above. Writing needs
/// `createFile`, `writeFile` and `closeFile`, which only a host that allows it
/// has; each gives a string starting "ERROR:" when it fails.
#[cfg(target_arch = "wasm32")]
struct PageFiles;

#[cfg(target_arch = "wasm32")]
impl bl_core::disk::host::Host for PageFiles {
    fn read(
        &self,
        path: &str,
        offset: u64,
        length: usize,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        bl_runtime::browser_files::read_piece_of(path, offset, length)
    }

    fn create(&self, path: &str) -> std::result::Result<u32, String> {
        let answer = js_create_file(path)
            .map_err(|_| "files cannot be written from this page".to_string())?;
        match refusal(&answer) {
            Some(reason) => Err(reason),
            None => answer
                .as_f64()
                .map(|number| number as u32)
                .ok_or_else(|| "the page did not say which file to write to".to_string()),
        }
    }

    fn write(&self, number: u32, bytes: &[u8]) -> std::result::Result<(), String> {
        done(js_write_file(number, bytes))
    }

    fn close(&self, number: u32, keep: bool) -> std::result::Result<(), String> {
        done(js_close_file(number, keep))
    }
}

/// The database functions send their requests through `__blFetch.request`,
/// which takes and gives JSON. A host without it can still answer those that
/// only read an address, with `__blFetch.sync`.
#[cfg(all(target_arch = "wasm32", feature = "apis"))]
struct PageRequests;

#[cfg(all(target_arch = "wasm32", feature = "apis"))]
impl bl_apis::around::Host for PageRequests {
    fn send(
        &self,
        request: &bl_apis::around::Request,
    ) -> std::result::Result<bl_apis::around::Answer, String> {
        #[derive(serde::Deserialize)]
        struct Reply {
            status: u16,
            headers: std::collections::HashMap<String, String>,
            body: String,
        }
        let asked = serde_json::json!({
            "method": request.method,
            "url": request.url,
            "headers": request.headers,
            "body": request.body,
            "seconds": request.timeout_secs,
        });
        let Ok(answer) = js_request(&asked.to_string()) else {
            if request.body.is_some() {
                return Err("this page cannot send data".to_string());
            }
            return js_fetch_closure(request.url).map(|body| bl_apis::around::Answer {
                status: 200,
                body,
                ..Default::default()
            });
        };
        let text = answer
            .as_string()
            .ok_or_else(|| "the page gave no answer".to_string())?;
        if let Some(reason) = text.strip_prefix("ERROR:") {
            return Err(reason.to_string());
        }
        let reply: Reply = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        Ok(bl_apis::around::Answer {
            status: reply.status,
            headers: reply.headers,
            body: reply.body,
        })
    }

    fn now(&self) -> f64 {
        js_now()
    }

    fn wait(&self, milliseconds: f64) {
        let _ = js_wait(milliseconds);
    }

    fn variable(&self, name: &str) -> Option<String> {
        js_variable(name).ok()?.as_string()
    }
}

#[cfg(target_arch = "wasm32")]
fn refusal(answer: &JsValue) -> Option<String> {
    let text = answer.as_string()?;
    Some(text.strip_prefix("ERROR:").unwrap_or(&text).to_string())
}

#[cfg(target_arch = "wasm32")]
fn done(answer: Result<JsValue, JsValue>) -> std::result::Result<(), String> {
    let answer =
        answer.map_err(|error| javascript_error_text(&error, || "the page failed".to_string()))?;
    refusal(&answer).map_or(Ok(()), Err)
}

fn install_host_callback_hooks() {
    let hook = Arc::new(|name: &str, args: Vec<Value>| {
        let array = js_sys::Array::new_with_length(args.len() as u32);
        for (index, value) in args.iter().enumerate() {
            let converted = marshalling::value_to_js(value, 8 * 1024 * 1024).map_err(|error| {
                BioLangError::runtime(
                    ErrorKind::PluginError,
                    error
                        .as_string()
                        .unwrap_or_else(|| "cannot marshal host callback argument".into()),
                    None,
                )
            })?;
            array.set(index as u32, converted);
        }
        let result = js_host_callback(name, &array.into()).map_err(|error| {
            BioLangError::runtime(
                ErrorKind::PluginError,
                javascript_error_text(&error, || format!("JavaScript callback '{name}' failed")),
                None,
            )
        })?;
        marshalling::js_to_value(&result, &|_, _, _| None).map_err(|error| {
            BioLangError::runtime(
                ErrorKind::PluginError,
                error.as_string().unwrap_or_else(|| {
                    format!("JavaScript callback '{name}' returned an unsupported value")
                }),
                None,
            )
        })
    });
    bl_runtime::host_callback::set_host_callback_hook(Some(hook));
}

/// The system's allocator, which notes when it had no memory to give. Rust
/// then stops the module with a trap that does not say why.
struct Noting;

static RAN_OUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[global_allocator]
static ALLOCATOR: Noting = Noting;

fn noted(memory: *mut u8) -> *mut u8 {
    if memory.is_null() && !bl_core::bio_core::starved::can_do_without() {
        RAN_OUT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(target_arch = "wasm32")]
    grow_ahead();
    memory
}

/// The allocator grows the module's memory by 64 KB at a time, and each time
/// costs the browser more the larger the memory is: reading a million FASTQ
/// records spent nine tenths of its time there. So when the memory has grown,
/// this grows it by an eighth more, or by as much of that as there is room
/// for. Pages that are not written to cost nothing.
#[cfg(target_arch = "wasm32")]
fn grow_ahead() {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const PAGE: usize = 65_536;
    static SEEN: AtomicUsize = AtomicUsize::new(0);

    let pages = std::arch::wasm32::memory_size::<0>();
    if pages == SEEN.load(Ordering::Relaxed) {
        return;
    }
    let mut more = pages / 8 + 1;
    while more > 1 {
        let Ok(ahead) = Layout::from_size_align(more * PAGE, 8) else {
            return;
        };
        // Given back at once, it is free memory at the end of the heap, which
        // the allocator takes from before it grows again.
        // SAFETY: the layout is not empty, and the memory goes back unused.
        let memory = unsafe { std::hint::black_box(System.alloc(ahead)) };
        if !memory.is_null() {
            unsafe { System.dealloc(memory, ahead) };
            break;
        }
        more /= 2;
    }
    SEEN.store(std::arch::wasm32::memory_size::<0>(), Ordering::Relaxed);
}

// SAFETY: every call goes to the system's allocator with what it was given,
// and its answer comes back.
unsafe impl std::alloc::GlobalAlloc for Noting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        noted(std::alloc::System.alloc(layout))
    }

    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        noted(std::alloc::System.alloc_zeroed(layout))
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        noted(std::alloc::System.realloc(memory, layout, size))
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: std::alloc::Layout) {
        std::alloc::System.dealloc(memory, layout)
    }
}

/// Whether an allocation has failed: after a trap, whether that is why.
#[wasm_bindgen]
pub fn memory_ran_out() -> bool {
    RAN_OUT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Initialize the WASM module (set panic hook for better error messages).
#[wasm_bindgen]
pub fn init() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();

    // Install fetch hooks for CSV and bio I/O (FASTA, FASTQ, VCF, BED, GFF)
    #[cfg(target_arch = "wasm32")]
    bl_core::disk::host::set_host(Some(std::rc::Rc::new(PageFiles)));
    #[cfg(all(target_arch = "wasm32", feature = "apis"))]
    bl_apis::around::set_host(Some(std::rc::Rc::new(PageRequests)));
    install_fetch_hooks();
    install_host_callback_hooks();
    bl_runtime::browser_files::set_bytes_hook(Some(Arc::new(js_fetch_bytes_closure)));
    bl_runtime::browser_files::set_chunk_hook(Some(Arc::new(js_read_chunk_closure)));
}

/// Make a file's bytes readable at `path` by read_sav, read_dta, read_excel,
/// excel_sheets and read_pzfx, replacing any file registered there. Files
/// are shared by every session in this module.
#[wasm_bindgen]
pub fn register_file(path: &str, bytes: &[u8]) {
    bl_runtime::browser_files::register_file(path, bytes.to_vec());
}

fn text_answer(answer: bl_core::error::Result<(String, usize, bool, Option<String>)>) -> String {
    match answer {
        Ok((text, records, complete, problem)) => serde_json::json!({
            "ok": true, "text": text, "records": records, "complete": complete, "problem": problem,
        }),
        Err(e) => serde_json::json!({ "ok": false, "error": e.message }),
    }
    .to_string()
}

/// A BCF file as VCF text, header first, as `bcftools view` prints it: the
/// first `most` records (all when 0). The file is read through the files
/// handed over or `__blFetch.readChunk`, a piece at a time. JSON: {ok, text,
/// records, complete, problem} or {ok: false, error}.
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn bcf_to_vcf(path: &str, most: usize) -> String {
    text_answer(bl_bio::io::bcf_vcf_text(path, most))
}

/// A CRAM file as SAM text, header first, as `samtools view -h` prints it:
/// the first `most` reads (all when 0), or those in `region` ("" for the
/// whole file; it needs the .crai beside the file). `reference` is the
/// FASTA it was written against, with its .fai beside it, or "" when the
/// file carries its bases. JSON as bcf_to_vcf.
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn cram_to_sam(path: &str, reference: &str, region: &str, most: usize) -> String {
    let options = bl_bio::cram::CramOptions {
        reference: (!reference.is_empty()).then(|| reference.to_string()),
        region: (!region.is_empty()).then(|| region.to_string()),
    };
    text_answer(bl_bio::cram::cram_sam_text(path, &options, most))
}

/// A BCF read as VCF text, or a CRAM as SAM text, in pieces.
#[cfg(feature = "files")]
enum Pieces {
    Vcf(bl_bio::io::VcfPieces),
    Sam(bl_bio::cram::SamPieces),
}

#[cfg(feature = "files")]
thread_local! {
    static PIECES: RefCell<HashMap<u32, Pieces>> = RefCell::new(HashMap::new());
    static NEXT_PIECES: Cell<u32> = const { Cell::new(1) };
}

/// Open a BCF (`kind` "bcf") as VCF text, or a CRAM ("cram") as SAM text, to
/// read a piece at a time with `pieces_next`, as a large VCF or SAM is read:
/// the header and the first records to show, then the rest for whole-file
/// figures, never all of it at once. `reference` and `region` as cram_to_sam.
/// Returns the stream's number; close it with `pieces_close`.
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn pieces_open(kind: &str, path: &str, reference: &str, region: &str) -> Result<u32, JsValue> {
    let pieces = match kind {
        "bcf" => bl_bio::io::VcfPieces::open(path).map(Pieces::Vcf),
        "cram" => bl_bio::cram::SamPieces::open(
            path,
            &bl_bio::cram::CramOptions {
                reference: (!reference.is_empty()).then(|| reference.to_string()),
                region: (!region.is_empty()).then(|| region.to_string()),
            },
        )
        .map(Pieces::Sam),
        other => return Err(JsValue::from_str(&format!("no pieces for '{other}'"))),
    }
    .map_err(|e| JsValue::from_str(&e.message))?;
    let id = NEXT_PIECES.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    PIECES.with(|p| p.borrow_mut().insert(id, pieces));
    Ok(id)
}

/// The next piece of an open stream: whole records, about `chars`
/// characters (the header comes first); "" once done. An error says why the
/// file could not be read further.
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn pieces_next(id: u32, chars: usize) -> Result<String, JsValue> {
    PIECES.with(|p| {
        let mut all = p.borrow_mut();
        let pieces = all
            .get_mut(&id)
            .ok_or_else(|| JsValue::from_str("this file is no longer open"))?;
        match pieces {
            Pieces::Vcf(v) => v.next(chars),
            Pieces::Sam(s) => s.next(chars),
        }
        .map_err(|e| JsValue::from_str(&e.message))
    })
}

/// Where an open stream is, as JSON: {records, done, bytes} (records given,
/// whether the last has been, and the bytes of the file read so far).
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn pieces_info(id: u32) -> String {
    PIECES
        .with(|p| match p.borrow_mut().get_mut(&id) {
            Some(Pieces::Vcf(v)) => serde_json::json!({
                "records": v.records, "done": v.done, "bytes": v.bytes_read(),
            }),
            Some(Pieces::Sam(s)) => serde_json::json!({
                "records": s.records, "done": s.done, "bytes": s.bytes_read(),
            }),
            None => serde_json::json!({ "records": 0, "done": true, "bytes": 0 }),
        })
        .to_string()
}

/// From now on, a BCF stream's records end after INFO (no FORMAT or
/// samples, as `bcftools view -G`), or have them again; for a program that
/// counts records or reads only the first eight columns. No change to a CRAM.
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn pieces_sites_only(id: u32, on: bool) {
    PIECES.with(|p| {
        if let Some(Pieces::Vcf(v)) = p.borrow_mut().get_mut(&id) {
            v.set_sites_only(on);
        }
    })
}

/// Close a stream.
#[cfg(feature = "files")]
#[wasm_bindgen]
pub fn pieces_close(id: u32) {
    PIECES.with(|p| p.borrow_mut().remove(&id));
}

/// Forget the file registered at `path`.
#[wasm_bindgen]
pub fn unregister_file(path: &str) {
    bl_runtime::browser_files::unregister_file(path);
}

/// Forget every registered file.
#[wasm_bindgen]
pub fn clear_files() {
    bl_runtime::browser_files::clear_files();
}

/// Version of the Rust runtime compiled into this WebAssembly module.
///
/// JavaScript packages must use this value for compatibility checks rather
/// than reporting their independently versioned package.json version.
#[wasm_bindgen]
pub fn runtime_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// What this module was built with, as JSON: the runtime version, the builtin
/// groups and extras compiled in, and how many builtins it has. The same
/// description, with the build's target name, is in the module's
/// `biolang-build` custom section, readable before the module is run with
/// `WebAssembly.Module.customSections(module, "biolang-build")`.
#[wasm_bindgen]
pub fn build_info() -> String {
    let mut extras = Vec::new();
    if cfg!(feature = "import") {
        extras.push("import");
    }
    if cfg!(feature = "format") {
        extras.push("format");
    }
    if cfg!(feature = "qc") {
        extras.push("qc");
    }
    if cfg!(feature = "language") {
        extras.push("language");
    }
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "groups": bl_runtime::builtins::enabled_builtin_groups(),
        "extras": extras,
        "builtins": bl_runtime::builtins::all_builtin_names().len(),
    })
    .to_string()
}

/// Convert BioLang source into readable direct JavaScript SDK calls.
///
/// Ordinary code uses native JavaScript syntax and direct `bl.*` calls. Rare
/// declarations without a natural JavaScript form use structural SDK helpers.
/// The returned JavaScript never embeds or evaluates a BioLang source string.
#[wasm_bindgen]
pub fn transpile_javascript(source: &str) -> String {
    match javascript::transpile(source) {
        Ok(source) => serde_json::json!({ "ok": true, "source": source }).to_string(),
        Err(error) => serde_json::json!({ "ok": false, "error": error }).to_string(),
    }
}

/// Register an optional in-memory package in the shared legacy interpreter.
///
/// Modules supplied through this function remain outside the BioLang WASM
/// artifact. Isolated applications should call `WasmSession.register_module`.
/// The default browser interpreter separately embeds the small core statistics
/// modules that are available without registration.
///
/// @deprecated Use `WasmSession.register_module` for isolated state.
#[wasm_bindgen]
pub fn register_module(path: &str, source: &str) {
    INTERPRETER.with(|cell| register_module_in(cell, path, source));
}

fn register_module_in(cell: &RefCell<Option<Interpreter>>, path: &str, source: &str) {
    let mut slot = cell.borrow_mut();
    let interpreter = slot.get_or_insert_with(browser_interpreter);
    interpreter.register_virtual_module(path, source);
}

/// Take an interpreter out of its slot, creating a fresh one if a previous
/// call panicked and never put it back.
fn take_interpreter(cell: &RefCell<Option<Interpreter>>) -> Interpreter {
    cell.borrow_mut().take().unwrap_or_else(browser_interpreter)
}

fn put_interpreter(cell: &RefCell<Option<Interpreter>>, interp: Interpreter) {
    *cell.borrow_mut() = Some(interp);
}

/// A BioLang error as JavaScript throws it: an `Error` with the same message,
/// carrying `kind` (such as "NameError" or "DivisionByZero") and `hint` (the
/// error's suggestions, or undefined), so the npm layer can tell errors apart
/// without reading their text.
fn js_error(error: &BioLangError) -> JsValue {
    let thrown = js_sys::Error::new(&error.message);
    let kind = JsValue::from_str(&format!("{:?}", error.kind));
    let hint = if error.suggestions.is_empty() {
        JsValue::UNDEFINED
    } else {
        JsValue::from_str(&error.suggestions.join("\n"))
    };
    let _ = js_sys::Reflect::set(&thrown, &JsValue::from_str("kind"), &kind);
    let _ = js_sys::Reflect::set(&thrown, &JsValue::from_str("hint"), &hint);
    thrown.into()
}

/// The parse errors of a program as one error: the first, with every
/// message joined as before.
fn parse_failure(errors: &[BioLangError]) -> BioLangError {
    let mut first = errors[0].clone();
    first.message = errors
        .iter()
        .map(|error| error.message.clone())
        .collect::<Vec<_>>()
        .join("; ");
    first
}

fn execute_value_in(
    cell: &RefCell<Option<Interpreter>>,
    source: &str,
) -> Result<Value, BioLangError> {
    let mut interpreter = take_interpreter(cell);
    let result = (|| {
        let tokens = Lexer::new(source).tokenize()?;
        let parsed = Parser::new(tokens).parse()?;
        if parsed.has_errors() {
            return Err(parse_failure(&parsed.errors));
        }
        interpreter.run(&parsed.program)
    })();
    put_interpreter(cell, interpreter);
    result
}

/// What a record, map or table has under a name that need not be one that
/// BioLang code can write after a dot, such as the gene HLA-A.
fn named_part(value: &Value, name: &str) -> Option<Value> {
    match value {
        Value::Record(map) | Value::Map(map) => map.get(name).cloned(),
        Value::Table(table) => {
            let column = table.col_index(name)?;
            let cells = table.rows.iter().map(|row| row[column].clone());
            Some(Value::List(cells.collect::<Vec<_>>().into()))
        }
        _ => None,
    }
}

fn field_value_in(
    interpreter: &mut Interpreter,
    value: Value,
    field: &str,
    optional: bool,
) -> Result<Value, BioLangError> {
    let previous_scope = interpreter.env_mut().push_scope();
    interpreter
        .env_mut()
        .define("__js_field_target".into(), value);
    let source = format!(
        "__js_field_target{}{}",
        if optional { "?." } else { "." },
        field
    );
    let result = (|| {
        let tokens = Lexer::new(&source).tokenize()?;
        let parsed = Parser::new(tokens).parse()?;
        if parsed.has_errors() {
            return Err(parse_failure(&parsed.errors));
        }
        interpreter.run(&parsed.program)
    })();
    interpreter.env_mut().pop_scope(previous_scope);
    result
}

/// Evaluate BioLang source code in the legacy module-level interpreter.
///
/// This state is shared by every caller of the module-level API. Concurrent or
/// security-sensitive embedders should construct `WasmSession` instead.
/// Returns JSON: `{ok, value, type, structured, results, trace, output}`, or,
/// for a failed run, `{ok, error, results, trace, output}` with what it
/// displayed and printed before the error.
///
/// @deprecated Use `WasmSession.evaluate` for isolated state.
#[wasm_bindgen]
pub fn evaluate(source: &str) -> String {
    INTERPRETER.with(|cell| evaluate_in(cell, source))
}

fn evaluate_in(cell: &RefCell<Option<Interpreter>>, source: &str) -> String {
    // Set up output capture
    let buf = OUTPUT_BUF.with(|b| {
        if let Ok(mut s) = b.lock() {
            s.clear();
        }
        b.clone()
    });
    set_output_buffer(Some(buf.clone()));
    // There is no stderr in a browser: a warning joins the run's output.
    let warnings = buf.clone();
    bl_core::warnings::set_sink(Some(std::sync::Arc::new(move |message: &str| {
        if let Ok(mut out) = warnings.lock() {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("Warning: ");
            out.push_str(message);
            out.push('\n');
        }
    })));

    // Values handed to print/println are promoted to typed results. Without
    // this, `println(table)` — the spelling every example uses — produced only
    // ASCII and the Tables view stayed empty.
    let displayed: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let collector = displayed.clone();
    // Every displayed value, with the line that produced it, so the editor can
    // annotate the source as well as fill the Output pane.
    let traced: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let tracer = traced.clone();
    let line_index = LineIndex::new(source);
    set_display_sink(Some(Arc::new(
        move |value: &Value, offset: Option<usize>| {
            if let (Some(offset), Ok(mut trace)) = (offset, tracer.lock()) {
                if trace.len() < MAX_DISPLAYED_RESULTS {
                    trace.push(serde_json::json!({
                        "line": line_index.line_of(offset),
                        "text": preview_of(value),
                    }));
                }
            }
            if let Some(structured) = structured_value(value) {
                if let Ok(mut seen) = collector.lock() {
                    if seen.len() < MAX_DISPLAYED_RESULTS {
                        seen.push(structured);
                    }
                }
            }
        },
    )));

    // Held as a plain local, NOT a RefCell borrow, so a panic below cannot
    // poison the module for every subsequent call.
    let mut owned = take_interpreter(cell);
    let result = (|interp: &mut Interpreter| -> serde_json::Value {
        // Lex
        let tokens = match Lexer::new(source).tokenize() {
            Ok(t) => t,
            Err(e) => {
                return serde_json::json!({
                    "ok": false,
                    "error": e.message,
                    "output": drain_output(&buf),
                });
            }
        };

        // Parse
        let parse_result = match Parser::new(tokens).parse() {
            Ok(p) => p,
            Err(e) => {
                return serde_json::json!({
                    "ok": false,
                    "error": e.message,
                    "output": drain_output(&buf),
                });
            }
        };

        if parse_result.has_errors() {
            let msg = parse_result
                .errors
                .iter()
                .map(|e| e.message.clone())
                .collect::<Vec<_>>()
                .join("; ");
            return serde_json::json!({
                "ok": false,
                "error": msg,
                "output": drain_output(&buf),
            });
        }

        // Execute
        match interp.run(&parse_result.program) {
            Ok(value) => {
                let type_name = value.type_of().to_string();
                let preview = format_value(&value);
                let final_structured = structured_value(&value);
                let mut results = displayed
                    .lock()
                    .map(|seen| seen.clone())
                    .unwrap_or_default();
                // A script that both prints a value and returns it would
                // otherwise report the same table twice.
                if let Some(ref last) = final_structured {
                    if results.last() != Some(last) {
                        results.push(last.clone());
                    }
                }
                serde_json::json!({
                    "ok": true,
                    "value": preview,
                    "type": type_name,
                    "structured": final_structured,
                    "results": results,
                    "trace": traced.lock().map(|trace| trace.clone()).unwrap_or_default(),
                    "output": drain_output(&buf),
                })
            }
            // What the run displayed before it failed is still the caller's.
            Err(e) => {
                serde_json::json!({
                    "ok": false,
                    "error": e.message,
                    "results": displayed.lock().map(|seen| seen.clone()).unwrap_or_default(),
                    "trace": traced.lock().map(|trace| trace.clone()).unwrap_or_default(),
                    "output": drain_output(&buf),
                })
            }
        }
    })(&mut owned);

    put_interpreter(cell, owned);
    set_output_buffer(None);
    bl_core::warnings::set_sink(None);
    set_display_sink(None);
    result.to_string()
}

/// Reset the shared legacy module-level interpreter state.
///
/// @deprecated Use `WasmSession.reset` for isolated state.
#[wasm_bindgen]
pub fn reset() {
    INTERPRETER.with(reset_in);
}

fn reset_in(cell: &RefCell<Option<Interpreter>>) {
    // Always install a working interpreter, even if a previous panic left None.
    let mut slot = cell.borrow_mut();
    match slot.as_mut() {
        Some(interpreter) => interpreter.reset(),
        None => *slot = Some(browser_interpreter()),
    }
}

/// List variables in the shared legacy module-level interpreter.
/// Returns a JSON array.
///
/// @deprecated Use `WasmSession.list_variables` for isolated state.
#[wasm_bindgen]
pub fn list_variables() -> String {
    INTERPRETER.with(list_variables_in)
}

fn list_variables_in(cell: &RefCell<Option<Interpreter>>) -> String {
    {
        let slot = cell.borrow();
        let Some(interp) = slot.as_ref() else {
            return "[]".to_string();
        };
        let vars = interp.env().list_global_vars();
        let mut entries: Vec<serde_json::Value> = vars
            .into_iter()
            .filter(|(name, v)| {
                *name != "_"
                    && !name.starts_with("__const_")
                    && !matches!(v, Value::NativeFunction { .. })
            })
            .map(|(name, val)| {
                let (length, rows, columns) = value_shape(val);
                let type_name = val.type_of().to_string();
                let (members, members_truncated) = value_members(val);
                serde_json::json!({
                    "name": name,
                    // `type` remains for older browser-console consumers.
                    "type": type_name,
                    "typeName": type_name,
                    "preview": value_preview(val),
                    "sizeBytes": approximate_value_bytes(val),
                    "sizeApproximate": value_size_is_approximate(val),
                    "length": length,
                    "rows": rows,
                    "columns": columns,
                    "members": members,
                    "membersTruncated": members_truncated,
                })
            })
            .collect();
        entries.sort_by(|left, right| {
            left.get("name")
                .and_then(serde_json::Value::as_str)
                .cmp(&right.get("name").and_then(serde_json::Value::as_str))
        });
        serde_json::Value::Array(entries).to_string()
    }
}

/// Return one bounded page from the shared legacy module-level interpreter.
/// Container values are never formatted wholesale: at most 100 rows and 50
/// columns cross the WASM boundary per call.
///
/// @deprecated Use `WasmSession.inspect_variable` for isolated state.
#[wasm_bindgen]
pub fn inspect_variable(name: &str, offset: usize, limit: usize) -> String {
    INTERPRETER.with(|cell| inspect_variable_in(cell, name, offset, limit))
}

fn inspect_variable_in(
    cell: &RefCell<Option<Interpreter>>,
    name: &str,
    offset: usize,
    limit: usize,
) -> String {
    const MAX_ROWS: usize = 100;
    {
        let slot = cell.borrow();
        let Some(interpreter) = slot.as_ref() else {
            return serde_json::json!({ "ok": false, "error": "The browser interpreter is not initialized." }).to_string();
        };
        let Some(value) = interpreter.env().lookup(name) else {
            return serde_json::json!({ "ok": false, "error": format!("Variable '{name}' no longer exists.") }).to_string();
        };
        let page = variable_page(name, value, offset, limit.clamp(1, MAX_ROWS));
        serde_json::json!({ "ok": true, "page": page }).to_string()
    }
}

/// Serialize a variable from the shared legacy module-level interpreter,
/// stopping before the response can exceed the caller's byte cap. Large native
/// exports use the streaming path in `bl_runtime::value_export` instead of
/// crossing this in-memory boundary.
///
/// @deprecated Use `WasmSession.export_variable` for isolated state.
#[wasm_bindgen]
pub fn export_variable(name: &str, format: &str, maximum_bytes: usize) -> Result<Vec<u8>, JsValue> {
    INTERPRETER.with(|cell| export_variable_in(cell, name, format, maximum_bytes))
}

fn export_variable_in(
    cell: &RefCell<Option<Interpreter>>,
    name: &str,
    format: &str,
    maximum_bytes: usize,
) -> Result<Vec<u8>, JsValue> {
    let format = bl_runtime::value_export::ValueExportFormat::parse(format)
        .map_err(|error| JsValue::from_str(&error))?;
    {
        let slot = cell.borrow();
        let interpreter = slot
            .as_ref()
            .ok_or_else(|| JsValue::from_str("The browser interpreter is not initialized."))?;
        let value = interpreter
            .env()
            .lookup(name)
            .ok_or_else(|| JsValue::from_str(&format!("Variable '{name}' no longer exists.")))?;
        bl_runtime::value_export::export_value_capped(value, format, maximum_bytes)
            .map_err(|error| JsValue::from_str(&error))
    }
}

impl WasmSession {
    /// Run `call` with BioLang's printed output and warnings going to this
    /// session's buffer, so JavaScript can show them (see take_output).
    ///
    /// A JavaScript callback may call back into this session while an outer
    /// call is capturing; only the outermost call installs and removes the
    /// buffer, so the outer call's later output is not lost.
    fn capturing_output<T>(&self, call: impl FnOnce() -> T) -> T {
        let outermost = self.capture_depth.get() == 0;
        if outermost {
            set_output_buffer(Some(self.output.clone()));
            let warnings = self.output.clone();
            bl_core::warnings::set_sink(Some(Arc::new(move |message: &str| {
                if let Ok(mut out) = warnings.lock() {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str("Warning: ");
                    out.push_str(message);
                    out.push('\n');
                }
            })));
        }
        self.capture_depth.set(self.capture_depth.get() + 1);
        let result = call();
        self.capture_depth.set(self.capture_depth.get() - 1);
        if outermost {
            bl_core::warnings::set_sink(None);
            set_output_buffer(None);
        }
        result
    }
}

/// A genuinely isolated browser interpreter owned by one JavaScript SDK
/// session. Module-level functions remain available for compatibility, but
/// new SDK sessions use this class so variables and resets never cross session
/// boundaries within the same worker or Node process.
#[wasm_bindgen]
pub struct WasmSession {
    interpreter: RefCell<Option<Interpreter>>,
    handles: RefCell<HashMap<u32, Value>>,
    session_id: u32,
    generation: Cell<u32>,
    next_handle: Cell<u32>,
    /// What BioLang printed during direct calls (eval_value, call_value),
    /// until JavaScript takes it with take_output.
    output: Arc<Mutex<String>>,
    /// How many capturing calls are running (see capturing_output).
    capture_depth: Cell<u32>,
}

#[wasm_bindgen]
impl WasmSession {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            interpreter: RefCell::new(Some(browser_interpreter())),
            handles: RefCell::new(HashMap::new()),
            session_id: next_session_id(),
            generation: Cell::new(1),
            next_handle: Cell::new(1),
            output: Arc::new(Mutex::new(String::new())),
            capture_depth: Cell::new(0),
        }
    }

    /// What BioLang printed (and warned) during direct calls since the last
    /// take. `evaluate` returns its output in its result instead.
    pub fn take_output(&self) -> String {
        self.output
            .lock()
            .map(|mut text| std::mem::take(&mut *text))
            .unwrap_or_default()
    }

    pub fn evaluate(&self, source: &str) -> String {
        evaluate_in(&self.interpreter, source)
    }

    pub fn reset(&self) {
        reset_in(&self.interpreter);
        self.handles.borrow_mut().clear();
        self.generation.set(self.generation.get().wrapping_add(1));
        self.next_handle.set(1);
    }

    pub fn register_module(&self, path: &str, source: &str) {
        register_module_in(&self.interpreter, path, source);
    }

    pub fn list_variables(&self) -> String {
        list_variables_in(&self.interpreter)
    }

    pub fn inspect_variable(&self, name: &str, offset: usize, limit: usize) -> String {
        inspect_variable_in(&self.interpreter, name, offset, limit)
    }

    pub fn export_variable(
        &self,
        name: &str,
        format: &str,
        maximum_bytes: usize,
    ) -> Result<Vec<u8>, JsValue> {
        export_variable_in(&self.interpreter, name, format, maximum_bytes)
    }

    /// Evaluate source and return the actual BioLang value as JavaScript data.
    /// Values above `maximum_inline_bytes` stay in Rust and return a handle.
    pub fn eval_value(
        &self,
        source: &str,
        maximum_inline_bytes: usize,
    ) -> Result<JsValue, JsValue> {
        let value = self
            .capturing_output(|| execute_value_in(&self.interpreter, source))
            .map_err(|error| js_error(&error))?;
        self.marshal_or_store(value, maximum_inline_bytes)
    }

    /// Call a BioLang function with JavaScript values without constructing or
    /// parsing BioLang source.
    pub fn call_value(
        &self,
        name: &str,
        arguments: &JsValue,
        maximum_inline_bytes: usize,
    ) -> Result<JsValue, JsValue> {
        validate_host_identifier(name)?;
        let handles = self.handles.borrow();
        let converted = marshalling::js_to_value(arguments, &|session, id, generation| {
            if session != self.session_id || generation != self.generation.get() {
                return None;
            }
            handles.get(&id).cloned()
        })?;
        drop(handles);
        let Value::List(arguments) = converted else {
            return Err(JsValue::from_str("callValue arguments must be an array"));
        };
        let mut interpreter = take_interpreter(&self.interpreter);
        let result = self
            .capturing_output(|| interpreter.call_named_value(name, arguments.as_ref().clone()))
            .map_err(|error| js_error(&error));
        put_interpreter(&self.interpreter, interpreter);
        self.marshal_or_store(result?, maximum_inline_bytes)
    }

    /// Call a BioLang function with separate positional and named JavaScript
    /// values. This keeps notebook JavaScript readable without serializing a
    /// call back into BioLang source.
    pub fn call_value_named(
        &self,
        name: &str,
        positional: &JsValue,
        named: &JsValue,
        maximum_inline_bytes: usize,
    ) -> Result<JsValue, JsValue> {
        validate_host_identifier(name)?;
        let handles = self.handles.borrow();
        let resolve = |session, id, generation| {
            if session != self.session_id || generation != self.generation.get() {
                return None;
            }
            handles.get(&id).cloned()
        };
        let positional = marshalling::js_to_value(positional, &resolve)?;
        let named = marshalling::js_to_value(named, &resolve)?;
        drop(handles);
        let Value::List(positional) = positional else {
            return Err(JsValue::from_str(
                "callNamed positional arguments must be an array",
            ));
        };
        let named = match named {
            Value::Record(values) | Value::Map(values) => values
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            _ => {
                return Err(JsValue::from_str(
                    "callNamed named arguments must be an object",
                ))
            }
        };
        let mut interpreter = take_interpreter(&self.interpreter);
        let result = self
            .capturing_output(|| {
                interpreter.call_named_value_with_named(name, positional.as_ref().clone(), named)
            })
            .map_err(|error| js_error(&error));
        put_interpreter(&self.interpreter, interpreter);
        self.marshal_or_store(result?, maximum_inline_bytes)
    }

    /// Format one JavaScript value with BioLang's f-string mini-language.
    pub fn format_value(&self, value: &JsValue, spec: &str) -> Result<String, JsValue> {
        let handles = self.handles.borrow();
        let converted = marshalling::js_to_value(value, &|session, id, generation| {
            if session != self.session_id || generation != self.generation.get() {
                return None;
            }
            handles.get(&id).cloned()
        })?;
        let spec = FormatSpec::parse(spec).map_err(|message| JsValue::from_str(&message))?;
        Ok(bl_runtime::interpreter::format_interpolated_value(
            &converted, &spec,
        ))
    }

    /// Read a field without copying an opaque value out of its owning session.
    pub fn field_value(
        &self,
        value: &JsValue,
        field: &str,
        optional: bool,
        maximum_inline_bytes: usize,
    ) -> Result<JsValue, JsValue> {
        let handles = self.handles.borrow();
        let converted = marshalling::js_to_value(value, &|session, id, generation| {
            if session != self.session_id || generation != self.generation.get() {
                return None;
            }
            handles.get(&id).cloned()
        })?;
        drop(handles);
        if let Some(found) = named_part(&converted, field) {
            return self.marshal_or_store(found, maximum_inline_bytes);
        }
        validate_host_identifier(field)?;
        let mut interpreter = take_interpreter(&self.interpreter);
        let result = field_value_in(&mut interpreter, converted, field, optional)
            .map_err(|error| js_error(&error));
        put_interpreter(&self.interpreter, interpreter);
        self.marshal_or_store(result?, maximum_inline_bytes)
    }

    /// Define a BioLang variable directly from JavaScript data.
    pub fn set_value(&self, name: &str, value: &JsValue) -> Result<(), JsValue> {
        validate_host_identifier(name)?;
        let handles = self.handles.borrow();
        let converted = marshalling::js_to_value(value, &|session, id, generation| {
            if session != self.session_id || generation != self.generation.get() {
                return None;
            }
            handles.get(&id).cloned()
        })?;
        drop(handles);
        let mut slot = self.interpreter.borrow_mut();
        let interpreter = slot.get_or_insert_with(browser_interpreter);
        interpreter.env_mut().define(name.to_string(), converted);
        Ok(())
    }

    /// Read a named BioLang variable as JavaScript data or a session handle.
    pub fn get_value(&self, name: &str, maximum_inline_bytes: usize) -> Result<JsValue, JsValue> {
        validate_host_identifier(name)?;
        let value = self
            .interpreter
            .borrow()
            .as_ref()
            .and_then(|interpreter| interpreter.env().lookup(name).cloned())
            .ok_or_else(|| JsValue::from_str(&format!("undefined variable '{name}'")))?;
        self.marshal_or_store(value, maximum_inline_bytes)
    }

    /// Register a synchronous JavaScript callback as a callable BioLang native
    /// function in this interpreter only.
    pub fn register_host_function(
        &self,
        name: &str,
        minimum_arguments: usize,
        maximum_arguments: usize,
    ) -> Result<(), JsValue> {
        validate_host_identifier(name)?;
        if maximum_arguments < minimum_arguments {
            return Err(JsValue::from_str(
                "maximum callback arguments cannot be below the minimum",
            ));
        }
        let arity = if maximum_arguments == usize::MAX {
            Arity::AtLeast(minimum_arguments)
        } else if maximum_arguments == minimum_arguments {
            Arity::Exact(minimum_arguments)
        } else {
            Arity::Range(minimum_arguments, maximum_arguments)
        };
        let mut slot = self.interpreter.borrow_mut();
        let interpreter = slot.get_or_insert_with(browser_interpreter);
        if let Some(existing) = interpreter.env().lookup(name) {
            let is_same_host_slot = matches!(
                existing,
                Value::NativeFunction { name, .. }
                    if name.starts_with(bl_runtime::host_callback::HOST_CALLBACK_PREFIX)
            );
            if !is_same_host_slot {
                return Err(JsValue::from_str(&format!(
                    "cannot replace existing BioLang value '{name}' with a JavaScript callback"
                )));
            }
        }
        interpreter.env_mut().define(
            name.to_string(),
            Value::NativeFunction {
                name: format!(
                    "{}{}",
                    bl_runtime::host_callback::HOST_CALLBACK_PREFIX,
                    name
                ),
                arity,
            },
        );
        Ok(())
    }

    pub fn handle_page(
        &self,
        id: u32,
        generation: u32,
        offset: usize,
        limit: usize,
    ) -> Result<JsValue, JsValue> {
        let handles = self.handles.borrow();
        let value = self.valid_handle(&handles, id, generation)?;
        marshalling::handle_page(value, offset, limit)
    }

    pub fn handle_float64(
        &self,
        id: u32,
        generation: u32,
    ) -> Result<js_sys::Float64Array, JsValue> {
        let handles = self.handles.borrow();
        marshalling::handle_float64(self.valid_handle(&handles, id, generation)?)
    }

    pub fn release_handle(&self, id: u32, generation: u32) -> bool {
        if generation != self.generation.get() {
            return false;
        }
        self.handles.borrow_mut().remove(&id).is_some()
    }

    pub fn handle_count(&self) -> usize {
        self.handles.borrow().len()
    }
}

impl WasmSession {
    fn marshal_or_store(
        &self,
        value: Value,
        maximum_inline_bytes: usize,
    ) -> Result<JsValue, JsValue> {
        // A text, such as a picture or the text of a file, is of no use as a
        // handle: JavaScript has no method that would read it from one.
        if let Value::Str(text) = &value {
            return Ok(JsValue::from_str(text));
        }
        if let Ok(inline) = marshalling::value_to_js(&value, maximum_inline_bytes) {
            return Ok(inline);
        }
        let id = self.next_handle.get();
        self.next_handle.set(id.checked_add(1).unwrap_or(1));
        let descriptor =
            marshalling::handle_descriptor(self.session_id, id, self.generation.get(), &value)?;
        self.handles.borrow_mut().insert(id, value);
        Ok(descriptor)
    }

    fn valid_handle<'a>(
        &self,
        handles: &'a HashMap<u32, Value>,
        id: u32,
        generation: u32,
    ) -> Result<&'a Value, JsValue> {
        if generation != self.generation.get() {
            return Err(JsValue::from_str("BioLang handle is stale after reset"));
        }
        handles
            .get(&id)
            .ok_or_else(|| JsValue::from_str("BioLang handle was disposed or does not exist"))
    }
}

fn validate_host_identifier(name: &str) -> Result<(), JsValue> {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return Err(JsValue::from_str("BioLang name cannot be empty"));
    };
    if !(first == '_' || first.is_ascii_alphabetic())
        || characters.any(|character| !(character == '_' || character.is_ascii_alphanumeric()))
    {
        return Err(JsValue::from_str(&format!(
            "'{name}' is not a valid BioLang identifier"
        )));
    }
    Ok(())
}

impl Default for WasmSession {
    fn default() -> Self {
        Self::new()
    }
}

fn variable_page(name: &str, value: &Value, offset: usize, limit: usize) -> serde_json::Value {
    const MAX_COLUMNS: usize = 50;
    let type_name = value.type_of().to_string();
    match value {
        Value::Table(table) => {
            let end = offset.saturating_add(limit).min(table.rows.len());
            let shown_columns = table.columns.len().min(MAX_COLUMNS);
            let mut columns = vec!["#".to_string()];
            columns.extend(table.columns.iter().take(shown_columns).cloned());
            let rows = table
                .rows
                .get(offset..end)
                .unwrap_or(&[])
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let mut cells = vec![serde_json::json!(offset + index + 1)];
                    cells.extend(row.iter().take(shown_columns).map(variable_cell));
                    cells
                })
                .collect::<Vec<_>>();
            page_json(
                name,
                &type_name,
                "table",
                offset,
                table.rows.len(),
                columns,
                rows,
                table.columns.len() > shown_columns,
            )
        }
        Value::Matrix(matrix) => matrix_page(
            name,
            &type_name,
            "matrix",
            offset,
            limit,
            matrix.nrow,
            matrix.ncol,
            matrix.row_names.as_ref(),
            matrix.col_names.as_ref(),
            |row, column| serde_json::json!(matrix.get(row, column)),
        ),
        Value::SparseMatrix(matrix) => matrix_page(
            name,
            &type_name,
            "sparse-matrix",
            offset,
            limit,
            matrix.nrow,
            matrix.ncol,
            matrix.row_names.as_ref(),
            matrix.col_names.as_ref(),
            |row, column| serde_json::json!(matrix.get(row, column)),
        ),
        Value::List(items) => collection_page(name, &type_name, items, offset, limit),
        Value::Set(items) | Value::Tuple(items) => {
            collection_page(name, &type_name, items, offset, limit)
        }
        Value::Map(fields) | Value::Record(fields) => {
            // Hash-map iteration is stable while the value is unchanged. Avoid
            // allocating and sorting every key merely to show one small page.
            let rows = fields
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(key, item)| {
                    vec![
                        serde_json::json!(key),
                        serde_json::json!(item.type_of().to_string()),
                        variable_cell(item),
                    ]
                })
                .collect::<Vec<_>>();
            page_json(
                name,
                &type_name,
                "record",
                offset,
                fields.len(),
                vec!["Field".into(), "Type".into(), "Value".into()],
                rows,
                false,
            )
        }
        Value::Str(text) => text_page(name, &type_name, "text", text, offset, limit, 240),
        Value::DNA(sequence) | Value::RNA(sequence) | Value::Protein(sequence) => text_page(
            name,
            &type_name,
            "sequence",
            &sequence.data,
            offset,
            limit,
            120,
        ),
        Value::Quality(scores) => {
            let end = offset.saturating_add(limit).min(scores.len());
            let rows = scores
                .get(offset..end)
                .unwrap_or(&[])
                .iter()
                .enumerate()
                .map(|(index, score)| {
                    vec![
                        serde_json::json!(offset + index + 1),
                        serde_json::json!(score),
                    ]
                })
                .collect();
            page_json(
                name,
                &type_name,
                "quality",
                offset,
                scores.len(),
                vec!["Position".into(), "Score".into()],
                rows,
                false,
            )
        }
        _ => page_json(
            name,
            &type_name,
            "scalar",
            0,
            1,
            vec!["Value".into()],
            vec![vec![variable_cell(value)]],
            false,
        ),
    }
}

fn collection_page(
    name: &str,
    type_name: &str,
    items: &[Value],
    offset: usize,
    limit: usize,
) -> serde_json::Value {
    let end = offset.saturating_add(limit).min(items.len());
    let rows = items
        .get(offset..end)
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(index, item)| {
            vec![
                serde_json::json!(offset + index + 1),
                serde_json::json!(item.type_of().to_string()),
                variable_cell(item),
            ]
        })
        .collect::<Vec<_>>();
    page_json(
        name,
        type_name,
        "collection",
        offset,
        items.len(),
        vec!["#".into(), "Type".into(), "Value".into()],
        rows,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn matrix_page(
    name: &str,
    type_name: &str,
    kind: &str,
    offset: usize,
    limit: usize,
    nrow: usize,
    ncol: usize,
    row_names: Option<&Vec<String>>,
    column_names: Option<&Vec<String>>,
    value_at: impl Fn(usize, usize) -> serde_json::Value,
) -> serde_json::Value {
    const MAX_COLUMNS: usize = 50;
    let shown_columns = ncol.min(MAX_COLUMNS);
    let end = offset.saturating_add(limit).min(nrow);
    let mut columns = vec!["Row".to_string()];
    columns.extend((0..shown_columns).map(|column| {
        column_names
            .and_then(|names| names.get(column))
            .cloned()
            .unwrap_or_else(|| (column + 1).to_string())
    }));
    let rows = (offset..end)
        .map(|row| {
            let mut cells = vec![serde_json::json!(row_names
                .and_then(|names| names.get(row))
                .cloned()
                .unwrap_or_else(|| (row + 1).to_string()))];
            cells.extend((0..shown_columns).map(|column| value_at(row, column)));
            cells
        })
        .collect();
    page_json(
        name,
        type_name,
        kind,
        offset,
        nrow,
        columns,
        rows,
        ncol > shown_columns,
    )
}

fn text_page(
    name: &str,
    type_name: &str,
    kind: &str,
    text: &str,
    offset: usize,
    limit: usize,
    chunk: usize,
) -> serde_json::Value {
    let character_count = text.chars().count();
    let total = character_count.div_ceil(chunk);
    let end = offset.saturating_add(limit).min(total);
    let mut characters = text.chars().skip(offset.saturating_mul(chunk));
    let rows = (offset..end)
        .map(|index| {
            vec![
                serde_json::json!(index + 1),
                serde_json::json!(characters.by_ref().take(chunk).collect::<String>()),
            ]
        })
        .collect();
    page_json(
        name,
        type_name,
        kind,
        offset,
        total,
        vec!["Chunk".into(), "Value".into()],
        rows,
        false,
    )
}

fn page_json(
    name: &str,
    type_name: &str,
    kind: &str,
    offset: usize,
    total: usize,
    columns: Vec<String>,
    rows: Vec<Vec<serde_json::Value>>,
    columns_truncated: bool,
) -> serde_json::Value {
    let next_offset = offset.saturating_add(rows.len());
    serde_json::json!({
        "name": name, "typeName": type_name, "kind": kind, "offset": offset,
        "nextOffset": next_offset, "total": total, "columns": columns, "rows": rows,
        "truncated": next_offset < total, "columnsTruncated": columns_truncated,
    })
}

fn variable_cell(value: &Value) -> serde_json::Value {
    match value {
        Value::Nil => serde_json::Value::Null,
        Value::Bool(value) => serde_json::Value::Bool(*value),
        Value::Int(value) => serde_json::json!(value),
        Value::Float(value) => json_float(*value),
        Value::Str(value) => serde_json::json!(truncate_chars(value, 240)),
        _ => serde_json::json!(value_preview(value)),
    }
}

fn truncate_chars(value: &str, maximum: usize) -> String {
    if value.chars().count() <= maximum {
        return value.to_string();
    }
    let mut shortened = value
        .chars()
        .take(maximum.saturating_sub(1))
        .collect::<String>();
    shortened.push('…');
    shortened
}

fn value_preview(value: &Value) -> String {
    match value {
        Value::Nil => "nil".into(),
        Value::Bool(value) => value.to_string(),
        Value::Int(value) => value.to_string(),
        Value::Float(value) => value.to_string(),
        Value::Str(value) => format!("\"{}\"", truncate_chars(value, 60)),
        Value::List(values) => format!("[{} items]", values.len()),
        Value::Map(values) => format!("{{{} entries}}", values.len()),
        Value::Record(values) => format!("{{{} fields}}", values.len()),
        Value::Table(table) => format!("[{} × {}]", table.num_rows(), table.num_cols()),
        Value::Matrix(matrix) => format!("Matrix({} × {})", matrix.nrow, matrix.ncol),
        Value::SparseMatrix(matrix) => format!(
            "Sparse({} × {}, {} non-zero)",
            matrix.nrow,
            matrix.ncol,
            matrix.nnz()
        ),
        Value::DNA(sequence) => format!("{} bp", sequence.data.len()),
        Value::RNA(sequence) => format!("{} nt", sequence.data.len()),
        Value::Protein(sequence) => format!("{} aa", sequence.data.len()),
        Value::Quality(values) => format!("Quality({} scores)", values.len()),
        Value::Set(values) => format!("Set({} items)", values.len()),
        Value::Tuple(values) => format!("Tuple({} items)", values.len()),
        Value::Function(function_) => {
            let bl_core::value::FunctionValue { params, .. } = &**function_;
            format!("fn({} parameters)", params.len())
        }
        Value::NativeFunction { name, .. } => format!("<builtin {name}>"),
        Value::Formula(_) => "~expression".into(),
        Value::Stream(stream) => format!("Stream({})", truncate_chars(&stream.label, 60)),
        Value::Interval(interval) => truncate_chars(&interval.to_string(), 80),
        Value::Range {
            start,
            end,
            inclusive,
        } => {
            if *inclusive {
                format!("{start}..={end}")
            } else {
                format!("{start}..{end}")
            }
        }
        Value::EnumValue(enumvalue_) => {
            let bl_core::value::EnumInstance {
                enum_name,
                variant,
                fields,
                ..
            } = &**enumvalue_;
            format!("{enum_name}::{variant}({} fields)", fields.len())
        }
        Value::PluginFunction(pluginfunction_) => {
            let bl_core::value::PluginFunctionValue {
                plugin_name,
                operation,
                ..
            } = &**pluginfunction_;
            format!("<plugin:{plugin_name}.{operation}>")
        }
        Value::Regex { pattern, flags } => format!("/{}/{flags}", truncate_chars(pattern, 60)),
        Value::Future(_) => "<future>".into(),
        Value::Kmer(kmer) => format!("Kmer({})", kmer.decode()),
        Value::CompiledClosure(_) => "<compiled function>".into(),
        Value::Gene(gene_) => {
            let bl_core::value::GeneValue { symbol, .. } = &**gene_;
            format!("Gene({})", truncate_chars(symbol, 60))
        }
        Value::Variant(variant_) => {
            let bl_core::value::VariantValue { chrom, pos, .. } = &**variant_;
            format!("Variant({}:{pos})", truncate_chars(chrom, 50))
        }
        Value::Genome(genome_) => {
            let bl_core::value::GenomeValue { name, .. } = &**genome_;
            format!("Genome({})", truncate_chars(name, 60))
        }
        Value::AlignedRead(read) => format!(
            "AlignedRead({} {}:{})",
            truncate_chars(&read.qname, 30),
            truncate_chars(&read.rname, 30),
            read.pos
        ),
    }
}

fn value_shape(value: &Value) -> (Option<usize>, Option<usize>, Option<usize>) {
    match value {
        Value::List(values) => (Some(values.len()), None, None),
        Value::Set(values) | Value::Tuple(values) => (Some(values.len()), None, None),
        Value::Map(values) | Value::Record(values) => (Some(values.len()), None, None),
        Value::Table(table) => (None, Some(table.num_rows()), Some(table.num_cols())),
        Value::Matrix(matrix) => (None, Some(matrix.nrow), Some(matrix.ncol)),
        Value::SparseMatrix(matrix) => (None, Some(matrix.nrow), Some(matrix.ncol)),
        Value::Str(value) => (Some(value.chars().count()), None, None),
        Value::DNA(sequence) | Value::RNA(sequence) | Value::Protein(sequence) => {
            (Some(sequence.data.len()), None, None)
        }
        Value::Quality(values) => (Some(values.len()), None, None),
        _ => (None, None, None),
    }
}

fn value_size_is_approximate(value: &Value) -> bool {
    matches!(
        value,
        Value::List(_)
            | Value::Map(_)
            | Value::Record(_)
            | Value::Table(_)
            | Value::Set(_)
            | Value::Tuple(_)
    )
}

fn approximate_value_bytes(value: &Value) -> usize {
    const SAMPLE: usize = 32;
    let base = std::mem::size_of::<Value>();
    let extrapolate = |sample: usize, measured: usize, total: usize| {
        if sample == 0 {
            base
        } else {
            base.saturating_add(measured.saturating_mul(total).div_ceil(sample))
        }
    };
    match value {
        Value::Str(value) => base + value.len(),
        Value::List(values) => {
            let sample = values.len().min(SAMPLE);
            extrapolate(
                sample,
                values
                    .iter()
                    .take(sample)
                    .map(approximate_value_bytes)
                    .sum(),
                values.len(),
            )
        }
        Value::Map(values) | Value::Record(values) => {
            let sample = values.len().min(SAMPLE);
            extrapolate(
                sample,
                values
                    .iter()
                    .take(sample)
                    .map(|(key, value)| key.len() + approximate_value_bytes(value))
                    .sum(),
                values.len(),
            )
        }
        Value::Table(table) => {
            let sample = table.rows.len().min(SAMPLE);
            let measured = table
                .rows
                .iter()
                .take(sample)
                .flatten()
                .map(approximate_value_bytes)
                .sum();
            table
                .columns
                .iter()
                .map(String::len)
                .sum::<usize>()
                .saturating_add(extrapolate(sample, measured, table.rows.len()))
        }
        Value::DNA(sequence) | Value::RNA(sequence) | Value::Protein(sequence) => {
            base + sequence.data.len()
        }
        Value::Matrix(matrix) => base + matrix.data.len() * std::mem::size_of::<f64>(),
        Value::SparseMatrix(matrix) => {
            base + matrix.data.len() * std::mem::size_of::<f64>()
                + matrix.indices.len() * std::mem::size_of::<usize>()
                + matrix.indptr.len() * std::mem::size_of::<usize>()
        }
        Value::Set(values) | Value::Tuple(values) => {
            let sample = values.len().min(SAMPLE);
            extrapolate(
                sample,
                values
                    .iter()
                    .take(sample)
                    .map(approximate_value_bytes)
                    .sum(),
                values.len(),
            )
        }
        Value::Quality(values) => base + values.len(),
        _ => base,
    }
}

fn value_members(value: &Value) -> (Vec<String>, bool) {
    const MAX_MEMBERS: usize = 50;
    let (mut members, total) = match value {
        Value::Record(fields) | Value::Map(fields) => (
            fields.keys().take(MAX_MEMBERS).cloned().collect(),
            fields.len(),
        ),
        Value::Table(table) => (
            table.columns.iter().take(MAX_MEMBERS).cloned().collect(),
            table.columns.len(),
        ),
        Value::Gene(_) => (
            vec![
                "symbol",
                "gene_id",
                "chrom",
                "start",
                "end",
                "strand",
                "biotype",
                "description",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            8,
        ),
        Value::Variant(_) => (
            vec![
                "chrom",
                "pos",
                "id",
                "ref_allele",
                "alt_allele",
                "quality",
                "filter",
                "info",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            8,
        ),
        Value::Genome(_) => (
            vec!["name", "species", "assembly", "chromosomes"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            4,
        ),
        _ => (Vec::new(), 0),
    };
    members.sort();
    (members, total > MAX_MEMBERS)
}

/// Tokenize source code for syntax highlighting. Returns JSON array of token spans.
#[wasm_bindgen]
pub fn tokenize(source: &str) -> String {
    match Lexer::new(source).tokenize() {
        Ok(tokens) => {
            let spans: Vec<serde_json::Value> = tokens
                .iter()
                .map(|tok| {
                    serde_json::json!({
                        "kind": token_kind_class(&tok.kind),
                        "start": tok.span.start,
                        "end": tok.span.end,
                    })
                })
                .collect();
            serde_json::Value::Array(spans).to_string()
        }
        Err(_) => "[]".to_string(),
    }
}

/// Return parser diagnostics with byte offsets and line/column locations.
/// This is intentionally filesystem-free so browser and native editors agree.
#[cfg(feature = "language")]
#[wasm_bindgen]
pub fn language_diagnostics(source: &str) -> String {
    serde_json::to_string(&bl_language::diagnose(source)).unwrap_or_else(|error| {
        serde_json::json!([{
            "severity": "error",
            "message": error.to_string(),
            "start": 0,
            "end": 1,
            "line": 0,
            "column": 0,
            "endLine": 0,
            "endColumn": 1
        }])
        .to_string()
    })
}

/// Return builtin and keyword completions matching a prefix.
#[cfg(feature = "language")]
#[wasm_bindgen]
pub fn language_completions(prefix: &str) -> String {
    serde_json::to_string(&bl_language::completions(prefix)).unwrap_or_else(|_| "[]".into())
}

/// Return a compact builtin signature, or JSON null when the name is unknown.
#[cfg(feature = "language")]
#[wasm_bindgen]
pub fn language_signature(name: &str) -> String {
    serde_json::to_string(&bl_language::builtin_signature(name)).unwrap_or_else(|_| "null".into())
}

/// Convert Python, R, Jupyter, or R Markdown and return a structured validation result.
#[cfg(feature = "import")]
#[wasm_bindgen]
pub fn import_source(source: &str, format: &str, filename: &str) -> String {
    match bl_import::import_source(source, format, filename) {
        Ok(result) => serde_json::json!({ "ok": true, "result": result }).to_string(),
        Err(error) => serde_json::json!({ "ok": false, "error": error }).to_string(),
    }
}

/// Validate a BioLang script or BioLang notebook without executing it.
#[cfg(feature = "import")]
#[wasm_bindgen]
pub fn validate_import(source: &str, notebook: bool) -> String {
    serde_json::to_string(&bl_import::validate_biolang(source, notebook)).unwrap_or_else(|error| {
        serde_json::json!({ "valid": false, "diagnostics": [{ "message": error.to_string() }] })
            .to_string()
    })
}

/// List all builtin functions available in this WASM build.
/// Returns a JSON array of `{name, arity}` records.
#[wasm_bindgen]
pub fn list_builtins() -> String {
    // Return the full catalog from the REPL catalog constants embedded here
    INTERPRETER.with(|c| {
        let slot = c.borrow();
        let Some(interp) = slot.as_ref() else {
            return "[]".to_string();
        };
        let vars = interp.env().list_global_vars();
        let builtins: Vec<serde_json::Value> = vars
            .into_iter()
            .filter_map(|(name, val)| {
                if let Value::NativeFunction { arity, .. } = val {
                    Some(serde_json::json!({
                        "name": name,
                        "arity": format!("{:?}", arity),
                    }))
                } else {
                    None
                }
            })
            .collect();
        serde_json::Value::Array(builtins).to_string()
    })
}

fn drain_output(buf: &Arc<Mutex<String>>) -> String {
    if let Ok(mut s) = buf.lock() {
        let out = s.clone();
        s.clear();
        out
    } else {
        String::new()
    }
}

fn format_value(val: &Value) -> String {
    match val {
        Value::Nil => "nil".into(),
        Value::Bool(b) => format!("{b}"),
        Value::Int(n) => format!("{n}"),
        Value::Float(f) => format!("{f}"),
        Value::Str(s) => format!("\"{s}\""),
        _ => format!("{val}"),
    }
}

fn json_cell(value: &Value) -> serde_json::Value {
    match value {
        Value::Nil => serde_json::Value::Null,
        Value::Bool(value) => serde_json::Value::Bool(*value),
        Value::Int(value) => serde_json::json!(value),
        Value::Float(value) => json_float(*value),
        Value::Str(value) => serde_json::Value::String(value.clone()),
        _ => serde_json::Value::String(format_value(value)),
    }
}

/// Upper bound on typed results collected from print/println in one run, so a
/// loop that prints a table per iteration cannot grow the response unbounded.
const MAX_DISPLAYED_RESULTS: usize = 32;

/// Start offsets of every line, for turning a statement span into a line number.
///
/// Built once per run rather than counting newlines per printed value, which
/// would be quadratic in a script that prints inside a loop.
struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    fn new(source: &str) -> Self {
        let mut starts = vec![0usize];
        starts.extend(
            source
                .char_indices()
                .filter(|(_, character)| *character == '\n')
                .map(|(offset, _)| offset + 1),
        );
        Self { starts }
    }

    /// 1-based line containing `offset`.
    fn line_of(&self, offset: usize) -> usize {
        match self.starts.binary_search(&offset) {
            Ok(index) => index + 1,
            Err(index) => index,
        }
    }
}

/// A one-line rendering of a value for an inline annotation.
fn preview_of(value: &Value) -> String {
    const MAX_WIDTH: usize = 80;
    let text = match value {
        // A whole SVG document beside the line that drew it is noise; the plot
        // itself is already in the Output pane.
        Value::Str(text) if text.trim_start().starts_with("<svg") => "<plot>".to_string(),
        other => format_value(other),
    };
    let single_line = text.replace(['\n', '\r'], " ");
    if single_line.chars().count() <= MAX_WIDTH {
        return single_line;
    }
    let truncated: String = single_line.chars().take(MAX_WIDTH).collect();
    format!("{truncated}…")
}

fn structured_value(value: &Value) -> Option<serde_json::Value> {
    const MAX_ROWS: usize = 500;
    match value {
        // Plots are SVG strings. Recognising them here matches the CLI event
        // stream and lets `println(plot)` render as a figure rather than
        // dumping the whole document into the text log.
        Value::Str(text) if text.trim_start().starts_with("<svg") => Some(serde_json::json!({
            "kind": "plot",
            "format": "svg",
            "data": text,
        })),
        Value::Table(table) => Some(serde_json::json!({
            "kind": "table",
            "name": "Result table",
            "columns": table.columns,
            "rows": table.rows.iter().take(MAX_ROWS)
                .map(|row| row.iter().map(json_cell).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            "totalRows": table.rows.len(),
            "truncated": table.rows.len() > MAX_ROWS,
        })),
        Value::Matrix(matrix) => Some(serde_json::json!({
            "kind": "matrix",
            "name": "Result matrix",
            "columnNames": matrix.col_names.clone().unwrap_or_else(|| {
                (0..matrix.ncol).map(|column| format!("C{}", column + 1)).collect()
            }),
            "rows": (0..matrix.nrow.min(MAX_ROWS))
                .map(|row| matrix.row(row).into_iter().map(json_float).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            "totalRows": matrix.nrow,
            "truncated": matrix.nrow > MAX_ROWS,
        })),
        Value::Record(record) => Some(serde_json::json!({
            "kind": "record",
            "name": "Result record",
            "value": record.iter()
                .map(|(key, value)| (key.clone(), json_cell(value)))
                .collect::<serde_json::Map<_, _>>(),
        })),
        Value::List(items)
            if !items.is_empty() && items.iter().all(|item| matches!(item, Value::Record(_))) =>
        {
            let mut columns = items
                .iter()
                .flat_map(|item| match item {
                    Value::Record(record) => record.keys().cloned().collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>();
            columns.sort();
            columns.dedup();
            let rows = items
                .iter()
                .take(MAX_ROWS)
                .map(|item| match item {
                    Value::Record(record) => columns
                        .iter()
                        .map(|column| {
                            record
                                .get(column)
                                .map(json_cell)
                                .unwrap_or(serde_json::Value::Null)
                        })
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>();
            Some(serde_json::json!({
                "kind": "table",
                "name": "Result records",
                "columns": columns,
                "rows": rows,
                "totalRows": items.len(),
                "truncated": items.len() > MAX_ROWS,
            }))
        }
        Value::List(items) => Some(serde_json::json!({
            "kind": "table",
            "name": "Result list",
            "columns": ["Value"],
            "rows": items.iter().take(MAX_ROWS)
                .map(|value| vec![json_cell(value)])
                .collect::<Vec<_>>(),
            "totalRows": items.len(),
            "truncated": items.len() > MAX_ROWS,
        })),
        _ => None,
    }
}

/// JSON has no representation for NaN or infinities. BioLang evaluation
/// rejects their creation, but keep result formatting defensive if an internal
/// numerical routine ever supplies one.
fn json_float(value: f64) -> serde_json::Value {
    if value.is_finite() {
        return serde_json::json!(value);
    }
    serde_json::Value::String(value.to_string())
}

fn token_kind_class(kind: &bl_lexer::TokenKind) -> &'static str {
    use bl_lexer::TokenKind::*;
    match kind {
        Int(_) | Float(_) => "number",
        Str(_) | FStr(_) => "string",
        DnaLit(_) | RnaLit(_) | ProteinLit(_) | QualLit(_) => "bio",
        Ident(_) => "ident",
        Let | Fn | If | Else | For | In | While | Break | Continue | Match | Return | Assert
        | Try | Catch | Pipeline | Import | Yield | Enum | Struct | Async | Await | Trait
        | Impl | Const | With | Then | Unless | Guard | Do | End | When | Defer | As | Stage
        | Parallel | Not | From | Given | Otherwise | Retry | Where | Into => "keyword",
        True | False | Nil => "literal",
        PipeOp | TapPipe => "pipe",
        Plus | PlusPlus | Minus | Star | StarStar | Slash | Percent | PlusEq | MinusEq | StarEq
        | SlashEq | QuestionQuestion | QuestionDot | QuestionEq | EqEq | Neq | Lt | Gt | Le
        | Ge | And | Or | Bang | Eq | Tilde | Dot | Arrow | FatArrow | DotDot | DotDotEq
        | DotDotDot | At | Amp | Caret | Shl | Shr => "operator",
        RegexLit(_, _) => "string",
        LParen | RParen | LBrace | RBrace | LBracket | RBracket | Bar | HashLBrace => "delimiter",
        Colon | Comma => "punctuation",
        DocComment(_) | Comment { .. } => "comment",
        Newline | Eof => "whitespace",
    }
}

/// Format BioLang source into the canonical layout.
///
/// The browser build has no language server, so without this the web workbench
/// would be the one place `bl fmt` cannot reach — and a formatter people cannot
/// rely on everywhere is one they stop running.
#[cfg(feature = "format")]
#[wasm_bindgen]
pub fn format(source: &str, indent: usize) -> String {
    let options = bl_fmt::FormatOptions {
        indent_width: indent.clamp(1, 16),
        ..bl_fmt::FormatOptions::default()
    };
    bl_fmt::format_source(source, options)
}

/// The language's reserved words, as a JSON array.
///
/// A page that decides what it can run before the interpreter has loaded has
/// to tell `unless (x)` from a call to a function named `unless`. It kept its
/// own list of keywords for that, which fell behind the lexer's.
#[wasm_bindgen]
pub fn list_keywords() -> String {
    serde_json::json!(bl_lexer::TokenKind::KEYWORDS).to_string()
}

/// Quality metrics for a sequencing file preview, as JSON.
///
/// Returns `null` when the format has no metrics or the sample is unusable.
/// Shared with the Desktop build through `bl-qc` so both report the same
/// numbers rather than two implementations quietly disagreeing.
#[cfg(feature = "qc")]
#[wasm_bindgen]
pub fn qc_metrics(kind: &str, text: &str) -> String {
    match bl_qc::metrics_for(kind, text) {
        Some(metrics) => serde_json::to_string(&metrics).unwrap_or_else(|_| "null".into()),
        None => "null".into(),
    }
}

#[cfg(test)]
mod embedded_package_tests {
    /// Every file of the statistics package must be compiled in: the browser
    /// has no disk to load a missing one from, so `import "statistics"` fails
    /// as a whole if `mod.bl` imports a file that was not registered.
    #[test]
    fn every_statistics_source_file_is_registered() {
        let source = include_str!("lib.rs");
        let fingerprint = include_str!("../../../scripts/lib/wasm-fingerprint.mjs");
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/statistics/src");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if !name.ends_with(".bl") {
                continue;
            }
            let include = format!("include_str!(\"../../../packages/statistics/src/{name}\")");
            assert!(
                source.contains(&include),
                "{name} is not registered in browser_interpreter()"
            );
            let listed = format!("\"packages/statistics/src/{name}\"");
            assert!(
                fingerprint.contains(&listed),
                "{name} is missing from WASM_EMBEDDED_FILES"
            );
            checked += 1;
        }
        assert!(checked >= 7);
    }
}

#[cfg(test)]
mod variable_inspector_tests {
    use super::*;
    use bl_core::value::Table;

    #[test]
    fn table_pages_are_bounded_and_report_the_next_offset() {
        let table = Value::Table(Table::new(
            vec!["value".into()],
            (0..250).map(|value| vec![Value::Int(value)]).collect(),
        ));
        let page = variable_page("observations", &table, 40, 20);
        assert_eq!(page["rows"].as_array().unwrap().len(), 20);
        assert_eq!(page["nextOffset"], 60);
        assert_eq!(page["total"], 250);
        assert_eq!(page["truncated"], true);
    }

    #[test]
    fn wide_matrices_never_cross_more_than_fifty_columns() {
        let matrix = bl_core::matrix::Matrix::zeros(2, 75);
        let page = variable_page("wide", &Value::Matrix(matrix.into()), 0, 20);
        // One row-label column plus fifty data columns.
        assert_eq!(page["columns"].as_array().unwrap().len(), 51);
        assert_eq!(page["columnsTruncated"], true);
    }

    #[test]
    fn collection_summary_does_not_format_all_items() {
        let items = Value::List((0..10_000).map(Value::Int).collect::<Vec<_>>().into());
        assert_eq!(value_preview(&items), "[10000 items]");
        assert!(value_size_is_approximate(&items));
        assert!(approximate_value_bytes(&items) > 10_000);
    }

    #[test]
    fn member_summaries_and_text_pages_stay_bounded() {
        let table = Value::Table(Table::new(
            (0..75).map(|index| format!("column_{index}")).collect(),
            Vec::new(),
        ));
        let (members, truncated) = value_members(&table);
        assert_eq!(members.len(), 50);
        assert!(truncated);

        let text = "A".repeat(1_000_000);
        let page = variable_page("sequence", &Value::Str(text), 0, 2);
        assert_eq!(page["rows"].as_array().unwrap().len(), 2);
        assert_eq!(page["rows"][0][1].as_str().unwrap().len(), 240);
    }
}

#[cfg(test)]
mod keyword_list_tests {
    #[test]
    fn the_browser_build_publishes_the_lexers_keywords() {
        let listed: Vec<String> = serde_json::from_str(&super::list_keywords()).unwrap();
        assert!(listed.iter().any(|word| word == "unless"));
        assert_eq!(listed.len(), bl_lexer::TokenKind::KEYWORDS.len());
    }
}

#[cfg(test)]
mod failed_run_tests {
    use super::evaluate_in;

    #[test]
    fn a_failed_run_returns_what_it_displayed_before_the_error() {
        let cell = std::cell::RefCell::new(None);
        let run = |source: &str| -> serde_json::Value {
            serde_json::from_str(&evaluate_in(&cell, source)).unwrap()
        };
        let got = run("let t = [{x: 1, y: 2}, {x: 2, y: 4}] |> to_table()\n\
             println(plot(t))\n\
             println(t)\n\
             missing_name");
        assert_eq!(got["ok"], false);
        assert!(got["error"].as_str().unwrap().contains("missing_name"));
        assert!(got["output"].as_str().unwrap().contains("<svg"));
        let results = got["results"].as_array().unwrap();
        assert_eq!(results.len(), 2, "{results:?}");
        assert_eq!(results[0]["kind"], "plot");
        assert!(results[0]["data"].as_str().unwrap().contains("<svg"));
        assert_eq!(got["trace"][0]["line"], 2);
        assert_eq!(got["trace"][1]["line"], 3);
        assert!(got.get("value").is_none() && got.get("structured").is_none());

        // Nothing of it stays for the next run.
        assert_eq!(run("1 / 0")["results"], serde_json::json!([]));
        assert_eq!(run("3")["results"], serde_json::json!([]));
    }
}
