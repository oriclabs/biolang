//! Interpreter loop timing: runs small loops in one process and prints the
//! time per iteration, without process startup.
//!
//!     cargo run --release -p bl-runtime --example loop_timing

use std::time::Instant;

const N: usize = 1_000_000;

fn run(source: &str) -> f64 {
    let tokens = bl_lexer::Lexer::new(source).tokenize().expect("tokens");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parse");
    let mut best = f64::MAX;
    for _ in 0..5 {
        let mut interpreter = bl_runtime::Interpreter::new();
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
    for (name, source) in &cases {
        println!("{name:>7} {:7.1} ns/iteration", run(source));
    }
}
