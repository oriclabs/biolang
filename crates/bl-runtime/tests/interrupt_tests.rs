//! A host can stop a running program, and the program cannot refuse.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bl_core::error::{BioLangError, ErrorKind};
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::interrupt::set_interrupt_flag;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let program = Parser::new(tokens).parse().unwrap().program;
    Interpreter::new().run(&program)
}

/// Run `code`, which never finishes on its own, and stop it from another
/// thread shortly after it starts.
fn run_and_stop(code: &str) -> (Result<Value, BioLangError>, Duration) {
    let flag = Arc::new(AtomicBool::new(false));
    set_interrupt_flag(Some(flag.clone()));
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        flag.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let result = run(code);
    let elapsed = started.elapsed();
    stopper.join().unwrap();
    set_interrupt_flag(None);
    (result, elapsed)
}

#[test]
fn an_endless_loop_stops_when_asked() {
    let (result, elapsed) = run_and_stop("let n = 0\nwhile true { n = n + 1 }");
    assert_eq!(result.unwrap_err().kind, ErrorKind::Interrupted);
    assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
}

#[test]
fn a_script_cannot_catch_its_own_interruption() {
    let (result, _) =
        run_and_stop("while true { try { let n = 0\nwhile true { n = n + 1 } } catch e { 0 } }");
    assert_eq!(result.unwrap_err().kind, ErrorKind::Interrupted);
}

#[test]
fn a_closure_with_no_statements_is_still_interruptible() {
    let (result, _) = run_and_stop("while true { [1, 2, 3] |> map(|x| x + 1) }");
    assert_eq!(result.unwrap_err().kind, ErrorKind::Interrupted);
}

#[test]
fn a_loop_with_an_empty_body_stops_when_asked() {
    // The check runs once per statement, and this body has none. If the loop
    // cannot be stopped it spins for ever, so it runs on a thread of its own
    // and the test fails after five seconds instead of hanging.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(run_and_stop("while true { }").0.map_err(|e| e.kind));
    });
    let result = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("an empty loop body did not stop when asked");
    assert_eq!(result.unwrap_err(), ErrorKind::Interrupted);
}

#[test]
fn programs_run_normally_with_no_flag_or_an_unset_one() {
    assert_eq!(format!("{}", run("1 + 2").unwrap()), "3");

    set_interrupt_flag(Some(Arc::new(AtomicBool::new(false))));
    let result = run("let total = 0\nfor i in 1..=10 { total = total + i }\ntotal");
    set_interrupt_flag(None);
    assert_eq!(format!("{}", result.unwrap()), "55");
}
