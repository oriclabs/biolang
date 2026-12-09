//! `query_nearest` with a query before every interval on the chromosome.
//!
//! Found by checking the intervals guide beside GenomicRanges: the left scan
//! started at row 0 instead of before it, so with k >= 2 the first interval
//! came back twice.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lex");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parse");
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .unwrap_or_else(|e| panic!("{code}: {}", e.message))
}

fn int(code: &str) -> i64 {
    match run(code) {
        Value::Int(n) => n,
        other => panic!("{code}: expected Int, got {other:?}"),
    }
}

#[test]
fn a_query_before_every_interval_returns_each_interval_once() {
    let one = r#"let t = table({chrom: ["chr1"], start: [1000], end: [2000]}) |> interval_tree()
nrow(query_nearest(t, "chr1", 10, 2))"#;
    assert_eq!(int(one), 1);
    let two = r#"let t = table({chrom: ["chr1", "chr1"], start: [1000, 5000], end: [2000, 6000]}) |> interval_tree()
nrow(query_nearest(t, "chr1", 10, 5))"#;
    assert_eq!(int(two), 2);
}

#[test]
fn a_query_between_intervals_is_unchanged() {
    let code = r#"let t = table({chrom: ["chr1", "chr1", "chr1"], start: [100, 1000, 5000], end: [200, 2000, 6000]}) |> interval_tree()
nrow(query_nearest(t, "chr1", 3000, 2))"#;
    assert_eq!(int(code), 2);
}
