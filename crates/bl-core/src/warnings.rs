//! Warnings a builtin raises about its inputs: shown once per run, and sent
//! where the front end wants them.
//!
//! A warning repeated for every iteration of a loop buries the output, so each
//! distinct message is shown once. "Once" is per run, not per process: a REPL,
//! a notebook server or any host that runs several scripts calls [`reset`]
//! between them, or the first script to trip a warning silences it for good.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

/// Where a front end wants warnings delivered instead of stderr.
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
struct State {
    seen: HashSet<String>,
    sink: Option<Sink>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}

/// Deliver warnings to `sink` instead of stderr, or back to stderr with `None`.
/// The sink receives the message alone: no prefix and no colour.
pub fn set_sink(sink: Option<Sink>) {
    if let Ok(mut state) = state().lock() {
        state.sink = sink;
    }
}

/// Start a new run: every warning may be shown again.
pub fn reset() {
    if let Ok(mut state) = state().lock() {
        state.seen.clear();
    }
}

/// Show `message` unless this run has already shown it.
pub fn warn_once(message: &str) {
    let sink = {
        let Ok(mut state) = state().lock() else {
            return;
        };
        if !state.seen.insert(message.to_string()) {
            return;
        }
        state.sink.clone()
    };
    match sink {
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

    #[test]
    fn a_warning_is_shown_once_per_run_and_again_after_a_reset() {
        // Messages unique to this test: the state is shared by the process.
        let got: Arc<Mutex<Vec<String>>> = Arc::default();
        let into = got.clone();
        set_sink(Some(Arc::new(move |m| {
            if m.starts_with("warnings-test") {
                into.lock().unwrap().push(m.to_string());
            }
        })));
        warn_once("warnings-test a");
        warn_once("warnings-test a");
        warn_once("warnings-test b");
        assert_eq!(*got.lock().unwrap(), ["warnings-test a", "warnings-test b"]);
        reset();
        warn_once("warnings-test a");
        assert_eq!(got.lock().unwrap().len(), 3);
        set_sink(None);
    }
}
