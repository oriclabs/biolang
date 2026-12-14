//! A decorator belongs to the function it stands above, and not to every
//! function of that name.

use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;
use std::time::{Duration, Instant};

fn run(code: &str) -> Result<String, String> {
    let tokens = Lexer::new(code).tokenize().map_err(|e| e.to_string())?;
    let parsed = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    if let Some(error) = parsed.errors.first() {
        return Err(error.to_string());
    }
    Interpreter::new()
        .run(&parsed.program)
        .map(|value| value.to_string())
        .map_err(|e| e.to_string())
}

fn ok(code: &str) -> String {
    run(code).unwrap_or_else(|e| panic!("{code}\n{e}"))
}

/// The inner `f` was given the outer one's kept results: 10, not 15.
#[test]
fn a_function_inside_another_is_not_memoized_by_one_outside() {
    for decorator in ["memoize", "once"] {
        let code = format!(
            "@{decorator}\nfn f(x) {{ x * 2 }}\n\
             fn outer() {{\n  fn f(x) {{ x * 3 }}\n  f(5)\n}}\n\
             [f(5), outer(), f(5)]"
        );
        assert_eq!(ok(&code), "[10, 15, 10]", "{decorator}");
    }
}

#[test]
fn nor_is_it_checked_mapped_timed_or_run_side_by_side() {
    assert_eq!(
        ok("@validate\nfn f(x: Int) { x }\nfn outer() {\n  fn f(x: Int) { \"ran\" }\n  f(\"a\")\n}\nouter()"),
        "ran"
    );
    assert_eq!(
        ok("@vectorize\nfn f(x) { x }\nfn outer() {\n  fn f(x) { len(x) }\n  f([1, 2, 3])\n}\nouter()"),
        "3"
    );
    // Side by side, what it assigns outside itself would be lost.
    assert_eq!(
        ok("@parallel(workers: 4)\nfn f(x) { x }\nfn outer() {\n  let seen = 0\n  fn f(x) {\n    seen = seen + 1\n    x\n  }\n  [1, 2, 3, 4] |> map(f)\n  seen\n}\nouter()"),
        "4"
    );
    assert_eq!(
        ok("fn f(x) -> (a: Int, b: Int) { [x, x] }\nfn outer() {\n  fn f(x) { [x, x] }\n  f(1)\n}\nouter()"),
        "[1, 1]"
    );
}

/// As when a cell of a notebook is changed and run again.
#[test]
fn a_function_written_again_without_its_decorator_has_none() {
    assert_eq!(
        ok("@memoize\nfn f(x) { x * 2 }\nlet a = f(5)\nfn f(x) { x * 3 }\n[a, f(5)]"),
        "[10, 15]"
    );
    assert_eq!(
        ok("@memoize\nfn f(x) { x * 2 }\nlet a = f(5)\n@memoize\nfn f(x) { x * 3 }\n[a, f(5)]"),
        "[10, 15]"
    );
}

#[test]
fn a_function_returned_by_another_keeps_its_decorators() {
    let started = Instant::now();
    let code = "fn make() {\n  @parallel(workers: 4)\n  fn slow(x) {\n    sleep(250)\n    x\n  }\n  slow\n}\n\
                let g = make()\nstr([1, 2, 3, 4] |> map(g))";
    assert_eq!(ok(code), "[1, 2, 3, 4]");
    let took = started.elapsed();
    assert!(took < Duration::from_millis(800), "{took:?}");

    // Each with results of its own.
    let code = "let calls = 0\nfn times(k) {\n  @memoize\n  fn f(x) {\n    calls = calls + 1\n    x * k\n  }\n  f\n}\n\
                let two = times(2)\nlet three = times(3)\n[two(5), three(5), two(5), three(5), calls]";
    assert_eq!(ok(code), "[10, 15, 10, 15, 2]");
}

#[test]
fn decorators_work_together() {
    let body = "fn f(x) {\n  calls = calls + 1\n  x\n}\n[f(1), f(1), calls]";
    // The clock was the only one that did anything.
    for above in [
        "@time_it\n@memoize",
        "@memoize\n@time_it",
        "@memoize\n@validate",
    ] {
        assert_eq!(
            ok(&format!("let calls = 0\n{above}\n{body}")),
            "[1, 1, 1]",
            "{above}"
        );
    }
    // Kept with the names of what it returns.
    assert_eq!(
        ok("@memoize\nfn f(x) -> (a: Int, b: Int) { [x, x + 1] }\n[f(1).b, f(1).b]"),
        "[2, 2]"
    );
    assert_eq!(
        ok("fn plus(f) { |x| f(x) + 1 }\n@plus\n@memoize\nfn f(x) { x }\n[f(1), f(1)]"),
        "[2, 2]"
    );
    // A where clause took the decorator away.
    assert_eq!(
        ok("fn plus(f) { |x| f(x) + 1 }\n@plus\nfn f(x) where x > 0 { x }\nf(1)"),
        "2"
    );
}

/// One calls the other by its name, and finds it decorated.
#[test]
fn a_recursive_function_keeps_its_smaller_cases() {
    let code = "let calls = 0\n@memoize\nfn fib(n) {\n  calls = calls + 1\n  if n < 2 then n else fib(n - 1) + fib(n - 2)\n}\n[fib(20), calls]";
    // A test's own thread is too small for this without optimization.
    let deep = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || ok(code));
    assert_eq!(deep.unwrap().join().unwrap(), "[6765, 21]");
}

#[test]
fn memoize_of_a_function_leaves_the_function_itself_alone() {
    assert_eq!(
        ok("let calls = 0\nfn f(x) {\n  calls = calls + 1\n  x\n}\nlet m = memoize(f)\nm(1)\nm(1)\nf(1)\nf(1)\ncalls"),
        "3"
    );
}
