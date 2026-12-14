//! `@parallel` above a function: `map`, `filter`, `flat_map` and `each` call it
//! on several threads, and the result is the one they give without it.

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

/// Every way to hand the function over gives what it gives without `@parallel`.
#[test]
fn the_result_is_that_of_the_same_function_without_it() {
    let declared = "fn f(x) { x * x }\nfn odd(x) { x % 2 == 1 }\nfn twice(x) { [x, x] }\n\
                    fn gc(row) { row.n + 1 }\nfn big(row) { row.n > 1 }\n\
                    let t = table({name: [\"a\", \"b\", \"c\"], n: [1, 2, 3]})\n";
    let parallel = declared.replace("fn ", "@parallel\nfn ");
    let four = declared.replace("fn ", "@parallel(workers: 4)\nfn ");
    for call in [
        "range(0, 100) |> map(f)",
        "map(range(0, 100), f)",
        "(0..100) |> map(f)",
        "[] |> map(f)",
        "range(0, 100) |> filter(odd)",
        "filter(range(0, 100), odd)",
        "range(0, 100) |> flat_map(twice)",
        "flat_map(range(0, 100), twice)",
        "range(0, 100) |> each(f)",
        "t |> map(gc)",
        "map(t, gc)",
        "t |> filter(big)",
        "filter(t, big)",
        "t.filter(big)",
        "f(5)",
        "read_back() |> map(f) |> collect()",
    ] {
        let stream = "fn* read_back() { yield 1  yield 2 }\n";
        let expected = ok(&format!("{declared}{stream}str({call})"));
        for declared in [&parallel, &four] {
            let code = format!("{declared}{stream}str({call})");
            assert_eq!(ok(&code), expected, "{call}");
        }
    }
}

/// Four calls of a fifth of a second each do not take four fifths.
#[test]
fn the_calls_really_run_side_by_side() {
    for call in ["range(0, 4) |> map(slow)", "map(range(0, 4), slow)"] {
        let started = Instant::now();
        let code = format!("@parallel(workers: 4)\nfn slow(x) {{ sleep(250)  x }}\nstr({call})");
        assert_eq!(ok(&code), "[0, 1, 2, 3]");
        let took = started.elapsed();
        assert!(took < Duration::from_millis(800), "{call}: {took:?}");
    }
}

/// `workers` is the number of threads, not a hint.
#[test]
fn one_worker_is_one_after_another() {
    let started = Instant::now();
    ok("@parallel(workers: 1)\nfn slow(x) { sleep(60)  x }\nrange(0, 5) |> map(slow)");
    assert!(started.elapsed() >= Duration::from_millis(300));
}

#[test]
fn the_number_of_workers_does_not_change_random_numbers() {
    let with = |workers: u32| {
        ok(&format!(
            "@parallel(workers: {workers})\nfn draw(x) {{ random() }}\n\
             set_seed(5)\nstr(range(0, 50) |> map(draw))"
        ))
    };
    assert_eq!(with(1), with(7));
    assert_eq!(with(1), with(50));
}

/// The first one that fails in the list, whichever thread was faster.
#[test]
fn the_first_error_is_the_one_reported() {
    for _ in 0..10 {
        let error = run(
            "@parallel(workers: 8)\nfn check(x) { if x == 3 { sleep(20) }\n\
             if x >= 3 { error(f\"sample {x} is bad\") }\nx }\nrange(0, 64) |> map(check)",
        )
        .unwrap_err();
        assert!(error.contains("sample 3 is bad"), "{error}");
    }
}

/// Parallel work inside parallel work shares the processors.
#[test]
fn parallel_work_inside_parallel_work() {
    let code = "@parallel\nfn inner(x) { x + 1 }\n\
                @parallel\nfn outer(x) { range(0, 200) |> map(inner) |> sum() }\n\
                str(range(0, 200) |> map(outer) |> unique())";
    assert_eq!(ok(code), "[20100]");
}

/// What the function assigns outside itself stays in its own thread, also
/// when there is only one.
#[test]
fn variables_outside_the_function_keep_their_value() {
    for workers in [1, 4] {
        let code = format!(
            "let seen = 0\n@parallel(workers: {workers})\nfn count(x) {{ seen = seen + 1  x }}\n\
             range(0, 10) |> map(count)\nseen"
        );
        assert_eq!(ok(&code), "0", "{workers}");
    }
}

#[test]
fn other_decorators_still_work_beside_it() {
    let code = "@memoize\n@parallel\nfn f(x) { x * 2 }\nstr([1, 2, 1] |> map(f))";
    assert_eq!(ok(code), "[2, 4, 2]");
    let code = "@parallel\nfn f(x: Int) -> Int { x * 2 }\n## parallel for is as it was\n\
                let n = 0\nparallel for x in [1, 2] { n = n + f(x) }\nn";
    assert_eq!(ok(code), "6");
}

#[test]
fn an_option_it_does_not_have_is_an_error() {
    for (code, says) in [
        ("@parallel(threads: 2)\nfn f(x) { x }", "workers"),
        ("@parallel(2)\nfn f(x) { x }", "workers: 4"),
        ("@parallel(workers: 0)\nfn f(x) { x }", "1 to 512"),
        ("@parallel(workers: 1.5)\nfn f(x) { x }", "1 to 512"),
        ("@parallel(workers: \"many\")\nfn f(x) { x }", "1 to 512"),
        ("@memoize(ttl: 5)\nfn f(x) { x }", "no options"),
    ] {
        let error = run(code).unwrap_err();
        assert!(error.contains(says), "{code}: {error}");
    }
    let code = "let n = 2\n@parallel(workers = n)\nfn f(x) { x }\nstr([1, 2] |> map(f))";
    assert_eq!(ok(code), "[1, 2]");
}

/// A module's function stays parallel when it is imported by name.
#[test]
fn an_imported_function_keeps_it() {
    let folder = tempfile::tempdir().unwrap();
    let module = folder.path().join("work.bl");
    std::fs::write(
        &module,
        "@parallel(workers: 4)\nfn slow(x) { sleep(250)  x }\n",
    )
    .unwrap();
    let module = module.to_string_lossy().replace('\\', "/");
    let started = Instant::now();
    let code = format!("from \"{module}\" import slow\nstr([1, 2, 3, 4] |> map(slow))");
    assert_eq!(ok(&code), "[1, 2, 3, 4]");
    assert!(started.elapsed() < Duration::from_millis(800));
}
