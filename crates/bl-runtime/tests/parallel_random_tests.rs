//! Work done side by side draws random numbers of its own. Every worker thread
//! used to start from the same fixed state, whatever the seed: a bootstrap
//! with `par_map` was one resample, repeated.

use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> String {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let program = Parser::new(tokens).parse().unwrap().program;
    Interpreter::new()
        .run(&program)
        .unwrap_or_else(|e| panic!("{code}: {e}"))
        .to_string()
}

/// Ways to draw eight numbers in other threads, as a list.
const DRAWS: [&str; 4] = [
    "range(0, 8) |> par_map(|x| random())",
    "range(0, 8) |> par_map(|x| rnorm(1)[0])",
    "await_all([one(0), one(1), one(2), one(3), one(4), one(5), one(6), one(7)])",
    "many() |> collect()",
];

const DECLARED: &str = "async fn one(i) { random() }\n\
     fn* many() { for i in range(0, 8) { yield random() } }\n";

#[test]
fn every_item_draws_its_own_numbers() {
    for draw in DRAWS {
        let code = format!("{DECLARED}set_seed(1)\nlen(unique({draw}))");
        assert_eq!(run(&code), "8", "{draw}");
    }
}

#[test]
fn a_seed_repeats_the_numbers_and_another_seed_changes_them() {
    for draw in DRAWS {
        let with = |seed: u32| run(&format!("{DECLARED}set_seed({seed})\nstr({draw})"));
        assert_eq!(with(1), with(1), "{draw}");
        assert_ne!(with(1), with(2), "{draw}");
    }
}

/// A second round is not the first again.
#[test]
fn a_second_round_draws_new_numbers() {
    for draw in DRAWS {
        let code = format!("{DECLARED}set_seed(1)\nlet a = {draw}\nlet b = {draw}\na == b");
        assert_eq!(run(&code), "false", "{draw}");
    }
}

/// Parallel work leaves the numbers drawn after it as they were.
#[test]
fn the_numbers_of_the_program_itself_stay_the_same() {
    let alone = run("set_seed(7)\nstr([random(), random()])");
    let beside = run(
        "set_seed(7)\nlet a = random()\nlet x = [1, 2, 3] |> par_map(|x| random())\n\
         str([a, random()])",
    );
    assert_eq!(alone, beside);
}

/// Which item draws what follows from its place, so how many threads share the
/// work does not show in the result: the first items of a long list draw what
/// those of a short one do.
#[test]
fn the_numbers_do_not_depend_on_how_the_work_is_divided() {
    let first = |n: u32| {
        run(&format!(
            "set_seed(3)\nstr(range(0, {n}) |> par_map(|x| random()) |> take(3))"
        ))
    };
    assert_eq!(first(3), first(1000));
}

/// The case it matters for: the spread of a bootstrap.
#[test]
fn a_parallel_bootstrap_has_a_spread() {
    let code = "set_seed(1)\nlet x = [3.1, 4.7, 2.2, 5.9, 4.1, 3.3, 6.0, 2.8]\n\
         let means = range(0, 400) |> par_map(|i| \
           mean(range(0, 8) |> map(|j| x[int(random() * 8)])))\nstdev(means)";
    let spread: f64 = run(code).parse().unwrap();
    // The standard error of the mean, from the values: sd / sqrt(n) = 0.46.
    assert!((0.38..0.54).contains(&spread), "{spread}");
}

#[test]
fn par_filter_draws_for_each_item() {
    let kept: f64 = run("set_seed(1)\nlen(range(0, 2000) |> par_filter(|x| random() < 0.25))")
        .parse()
        .unwrap();
    assert!((400.0..600.0).contains(&kept), "{kept}");
}

/// A thread had 2 MB of stack, so a function that calls itself 100 times ended
/// the whole program in `par_map`, and worked in `map`.
#[test]
fn a_function_may_call_itself_as_deeply_as_anywhere_else() {
    let deep = "fn down(n) { if n == 0 { 0 } else { 1 + down(n - 1) } }\n\
                async fn later(n) { down(n) }\nfn* many() { yield down(500) }\n";
    for call in [
        "[500] |> par_map(down)",
        "await_all([later(500)])",
        "many() |> collect()",
        "many() |> map(|x| down(x)) |> collect()",
    ] {
        // One item is worked out on the caller's own thread, which in a program
        // has this much.
        let code = format!("{deep}str({call})");
        let program = std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(move || run(&code))
            .unwrap();
        assert_eq!(program.join().unwrap(), "[500]", "{call}");
    }
}
