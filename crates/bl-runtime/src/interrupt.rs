//! Cooperative interruption of a running program.
//!
//! An embedder that runs the interpreter on its own thread (a desktop
//! workbench, a notebook server) cannot kill that thread, so "stop" has to be
//! something the interpreter agrees to. The host installs a flag on the
//! interpreter's thread and sets it from any other thread; the interpreter
//! checks it at every statement and every call, and unwinds with
//! [`ErrorKind::Interrupted`] when it is set.
//!
//! The check sits between statements and calls, so a single builtin that
//! runs for a long time on its own (reading a large file, a matrix
//! decomposition) finishes before the interrupt is seen.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bl_core::error::{BioLangError, ErrorKind, Result};

thread_local! {
    static FLAG: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Install the flag this thread's interpreter checks, or remove it with
/// `None`. With no flag installed a check is a thread-local read and nothing
/// else, so hosts that never interrupt pay nothing they would notice.
pub fn set_interrupt_flag(flag: Option<Arc<AtomicBool>>) {
    FLAG.with(|cell| *cell.borrow_mut() = flag);
}

/// The flag installed on this thread, for a thread it starts to share.
pub fn interrupt_flag() -> Option<Arc<AtomicBool>> {
    FLAG.with(|cell| cell.borrow().clone())
}

/// A question other threads can ask too: whether the host asked this one to
/// stop.
pub fn stopper() -> impl Fn() -> bool + Sync {
    let flag = interrupt_flag();
    move || {
        flag.as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

/// Fail with [`ErrorKind::Interrupted`] if the host asked this thread to stop,
/// or with [`ErrorKind::MemoryError`] if memory is nearly gone.
///
/// The flag is left set: the host clears it before the next run. Clearing it
/// here would let the first check consume the request and the rest of the
/// unwinding program carry on.
#[inline]
pub fn check() -> Result<()> {
    let requested = FLAG.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    });
    if requested {
        Err(BioLangError::new(
            ErrorKind::Interrupted,
            "the run was stopped",
            None,
        ))
    } else {
        bl_core::memory::check()
    }
}
