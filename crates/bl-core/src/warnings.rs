//! Warnings a builtin raises about its inputs: shown once per run, and sent
//! where the front end wants them.
//!
//! A warning repeated for every iteration of a loop buries the output, so each
//! distinct message is shown once. "Once" is per run, not per process: a REPL,
//! a notebook server or any host that runs several scripts calls [`reset`]
//! between them, or the first script to trip a warning silences it for good.
//!
//! The sink and the set of messages already shown belong to the thread, like
//! the policy, the stop flag and the output targets, so two runs on two
//! threads neither clear each other's set nor take each other's sink. A
//! thread a run starts for its own work takes both with it through
//! [`capture`] and [`Context::install`], so its warnings count as that run's.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// Where a front end wants warnings delivered instead of stderr.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

/// One run's warning state: where warnings go and which have been shown.
/// Cloning shares the set, which is how a worker thread joins its parent's run.
#[derive(Clone, Default)]
pub struct Context {
    sink: Option<Sink>,
    seen: Arc<Mutex<HashSet<String>>>,
}

impl Context {
    /// Put this state in force on the current thread.
    pub fn install(self) {
        CONTEXT.with(|cell| *cell.borrow_mut() = self);
    }
}

thread_local! {
    static CONTEXT: RefCell<Context> = RefCell::new(Context::default());
}

/// The current thread's warning state, to install on a thread it starts.
pub fn capture() -> Context {
    CONTEXT.with(|cell| cell.borrow().clone())
}

/// Deliver this thread's warnings to `sink` instead of stderr, or back to
/// stderr with `None`. The sink receives the message alone: no prefix and no
/// colour.
pub fn set_sink(sink: Option<Sink>) {
    CONTEXT.with(|cell| cell.borrow_mut().sink = sink);
}

/// Start a new run on this thread: every warning may be shown again. The old
/// set is left to whichever threads still share it.
pub fn reset() {
    CONTEXT.with(|cell| cell.borrow_mut().seen = Arc::default());
}

/// Show `message` unless this run has already shown it.
pub fn warn_once(message: &str) {
    let context = capture();
    let first = match context.seen.lock() {
        Ok(mut seen) => seen.insert(message.to_string()),
        Err(_) => return,
    };
    if !first {
        return;
    }
    match context.sink {
        Some(sink) => sink(message),
        None => {
            // Colour only for a person at a terminal: escape codes in a log
            // file or another program's input are noise.
            use std::io::IsTerminal;
            let colour = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
            if colour {
                eprintln!("\x1b[33mWarning:\x1b[0m {message}");
            } else {
                eprintln!("Warning: {message}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collector() -> (Arc<Mutex<Vec<String>>>, Sink) {
        let got: Arc<Mutex<Vec<String>>> = Arc::default();
        let into = got.clone();
        (
            got,
            Arc::new(move |m: &str| into.lock().unwrap().push(m.to_string())),
        )
    }

    #[test]
    fn a_warning_is_shown_once_per_run_and_again_after_a_reset() {
        let (got, sink) = collector();
        set_sink(Some(sink));
        reset();
        warn_once("a");
        warn_once("a");
        warn_once("b");
        assert_eq!(*got.lock().unwrap(), ["a", "b"]);
        reset();
        warn_once("a");
        assert_eq!(got.lock().unwrap().len(), 3);
        set_sink(None);
    }

    #[test]
    fn another_threads_run_neither_clears_this_one_nor_takes_its_sink() {
        let (got, sink) = collector();
        set_sink(Some(sink));
        reset();
        warn_once("mine");

        let (theirs, their_sink) = collector();
        std::thread::spawn(move || {
            set_sink(Some(their_sink));
            reset();
            warn_once("mine");
            set_sink(None);
            reset();
        })
        .join()
        .unwrap();
        assert_eq!(
            *theirs.lock().unwrap(),
            ["mine"],
            "the other run has its own set"
        );

        // Still shown once here, and still delivered here.
        warn_once("mine");
        warn_once("later");
        assert_eq!(*got.lock().unwrap(), ["mine", "later"]);
        set_sink(None);
    }

    #[test]
    fn a_thread_given_the_context_warns_as_part_of_the_same_run() {
        let (got, sink) = collector();
        set_sink(Some(sink));
        reset();
        warn_once("before");
        let context = capture();
        std::thread::spawn(move || {
            context.install();
            warn_once("before");
            warn_once("from the worker");
        })
        .join()
        .unwrap();
        warn_once("from the worker");
        assert_eq!(*got.lock().unwrap(), ["before", "from the worker"]);
        set_sink(None);
    }
}
