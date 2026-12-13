//! What a thread does when there is no memory left for it.
//!
//! Rust ends the process when an allocation fails. A program that embeds the
//! engine may ask for something milder: its allocator calls [`stop`], which
//! tells the thread that waits for the engine and then never returns, so that
//! only the engine's threads stop (see `bl-embed`). Which threads those are is
//! kept here, where every crate that starts one can pass it on.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

thread_local! {
    /// The flag to set when there is no memory; null on a thread that is not
    /// the engine's. A plain pointer, as reading it must not allocate.
    static FLAG: Cell<*const AtomicBool> = const { Cell::new(std::ptr::null()) };
}

/// What a thread does without memory, to pass on to one it starts.
#[derive(Clone, Copy)]
pub struct WhenStarved(*const AtomicBool);

// SAFETY: the flag is an atomic that is never freed (see `watch`).
unsafe impl Send for WhenStarved {}
unsafe impl Sync for WhenStarved {}

/// Makes this thread set `flag` and stop when there is no memory for it.
pub fn watch(flag: Arc<AtomicBool>) {
    // Never freed: the thread may use memory until its very end.
    FLAG.with(|cell| cell.set(Arc::into_raw(flag)));
}

/// What this thread does, for a thread it is about to start.
pub fn current() -> WhenStarved {
    WhenStarved(FLAG.with(Cell::get))
}

impl WhenStarved {
    /// Makes this thread do the same.
    pub fn install(self) {
        FLAG.with(|cell| cell.set(self.0));
    }
}

/// For an allocator that has no memory to give. On a thread that is watched
/// this does not return; on any other it does nothing.
#[cold]
pub fn stop() {
    let Ok(flag) = FLAG.try_with(Cell::get) else {
        return;
    };
    if flag.is_null() {
        return;
    }
    // SAFETY: the pointer is from `Arc::into_raw`, which keeps the flag alive.
    unsafe { &*flag }.store(true, Ordering::SeqCst);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
