//! What a thread started by the interpreter takes with it.
//!
//! The capability policy and the stop flag are per-thread, so a worker thread
//! starts with neither: unrestricted, and deaf to a stop request. Every thread
//! the interpreter starts for user code goes through here instead, so the
//! script keeps its limits wherever it runs.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::{JoinHandle, Scope, ScopedJoinHandle};

use crate::policy::Policy;

/// The calling thread's policy and stop flag, to install on another thread.
#[derive(Clone)]
pub struct Inherited {
    policy: Policy,
    interrupt: Option<Arc<AtomicBool>>,
}

/// Capture what the current thread runs under.
pub fn capture() -> Inherited {
    Inherited {
        policy: crate::policy::current(),
        interrupt: crate::interrupt::interrupt_flag(),
    }
}

impl Inherited {
    /// Put the captured policy and stop flag in force on this thread.
    pub fn install(self) {
        crate::policy::install(self.policy);
        crate::interrupt::set_interrupt_flag(self.interrupt);
    }
}

/// `std::thread::spawn`, for a thread that runs user code.
pub fn spawn<F, T>(body: F) -> JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let inherited = capture();
    std::thread::spawn(move || {
        inherited.install();
        body()
    })
}

/// `Scope::spawn`, for a scoped thread that runs user code.
pub fn scoped<'scope, F, T>(scope: &'scope Scope<'scope, '_>, body: F) -> ScopedJoinHandle<'scope, T>
where
    F: FnOnce() -> T + Send + 'scope,
    T: Send + 'scope,
{
    let inherited = capture();
    scope.spawn(move || {
        inherited.install();
        body()
    })
}
