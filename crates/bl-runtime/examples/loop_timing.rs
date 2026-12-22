//! Interpreter loop timing: runs small loops in one process and prints the
//! time per iteration, without process startup.
//!
//!     cargo run --release -p bl-runtime --example loop_timing
//!
//! With a case name (`bench`, `call`, ...), it runs only that case, `ROUNDS`
//! times over (default 5), which is what a profiler wants.

use std::time::Instant;

const N: usize = 1_000_000;

fn run(source: &str, rounds: usize) -> f64 {
    let tokens = bl_lexer::Lexer::new(source).tokenize().expect("tokens");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parse");
    let mut best = f64::MAX;
    for _ in 0..rounds {
        let mut interpreter = bl_runtime::Interpreter::new();
        // As `bl run` does.
        interpreter.set_current_file(Some("loop.bl".into()));
        let started = Instant::now();
        interpreter.run(&parsed.program).expect("run");
        best = best.min(started.elapsed().as_secs_f64());
    }
    best * 1e9 / N as f64
}

fn main() {
    let cases = [
        (
            "inc",
            format!("let i = 0\nwhile i < {N} {{\n i = i + 1\n}}\n"),
        ),
        (
            "lit",
            format!("let i = 0\nwhile i < {N} {{\n 1\n i = i + 1\n}}\n"),
        ),
        (
            "read",
            format!("let i = 0\nlet t = 0\nwhile i < {N} {{\n t\n i = i + 1\n}}\n"),
        ),
        (
            "assign",
            format!("let i = 0\nlet t = 0\nwhile i < {N} {{\n t = i\n i = i + 1\n}}\n"),
        ),
        (
            "bench",
            format!("let i = 0\nlet t = 0\nwhile i < {N} {{\n t = t + i % 7\n i = i + 1\n}}\n"),
        ),
        (
            "for",
            format!("let t = 0\nfor i in range(0, {N}) {{\n t = t + i % 7\n}}\n"),
        ),
        (
            "call",
            format!("fn f(x) {{ x + 1 }}\nlet i = 0\nwhile i < {N} {{\n i = f(i)\n}}\n"),
        ),
    ];
    let only = std::env::args().nth(1);
    let rounds = std::env::var("ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    for (name, source) in &cases {
        if only.as_deref().is_some_and(|only| only != *name) {
            continue;
        }
        println!("{name:>7} {:7.1} ns/iteration", run(source, rounds));
    }
}
