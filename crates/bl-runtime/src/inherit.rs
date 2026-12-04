//! What a thread started by the interpreter takes with it.
//!
//! The capability policy, the stop flag and the output targets are per-thread,
//! so a worker thread starts with none: unrestricted, deaf to a stop request,
//! and printing to the terminal behind the back of a notebook or the REPL. Every thread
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
    output: crate::builtins::OutputTargets,
}

/// Capture what the current thread runs under.
pub fn capture() -> Inherited {
    Inherited {
        policy: crate::policy::current(),
        interrupt: crate::interrupt::interrupt_flag(),
        output: crate::builtins::capture_output(),
    }
}

impl Inherited {
    /// Put the captured policy and stop flag in force on this thread.
    pub fn install(self) {
        crate::policy::install(self.policy);
        crate::interrupt::set_interrupt_flag(self.interrupt);
        crate::builtins::install_output(self.output);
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_worker_thread_prints_where_its_parent_prints() {
        let captured = Arc::new(Mutex::new(String::new()));
        crate::builtins::set_output_buffer(Some(captured.clone()));
        super::spawn(|| crate::builtins::write_output("from the worker"))
            .join()
            .unwrap();
        std::thread::scope(|scope| {
            super::scoped(scope, || crate::builtins::write_output(" and the scoped one"));
        });
        crate::builtins::set_output_buffer(None);
        assert_eq!(*captured.lock().unwrap(), "from the worker and the scoped one");
    }
}
