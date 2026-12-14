//! What gsea() reports beyond the enrichment score.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
    let parsed = bl_parser::Parser::new(tokens).parse().unwrap();
    bl_runtime::Interpreter::new().run(&parsed.program).unwrap()
}

const SETUP: &str = "let genes = map(range(0, 40), |i| \"g\" + str(i))\nlet ranked = table({gene: genes, score: map(range(0, 40), |i| 40.0 - i)})\n";

fn text(expression: &str) -> String {
    match run(&format!("{SETUP}{expression}")) {
        Value::Str(value) => value,
        other => panic!("expected text, got {other:?}"),
    }
}

fn number(expression: &str) -> f64 {
    match run(&format!("{SETUP}{expression}")) {
        Value::Float(value) => value,
        other => panic!("expected a number, got {other:?}"),
    }
}

/// With 1000 permutations, of which those of the score's sign count, the
/// smallest p-value that can be claimed is 1/1001 (Phipson and Smyth 2010).
/// Zero says "impossible", which a permutation test cannot show.
#[test]
fn a_permutation_p_value_is_never_zero() {
    let p = number("gsea(ranked, [{name: \"top\", genes: slice(genes, 0, 12)}])[0].p_value");
    assert!((1.0 / 1001.0..1.0 / 300.0).contains(&p), "got {p}");
}

/// The leading edge is the set's genes up to the peak of the running sum,
/// not its first ten genes.
#[test]
fn the_leading_edge_stops_at_the_peak() {
    // Six genes at the very top, six far down: the score peaks after the
    // first six, so they alone are the leading edge.
    let split = text("gsea(ranked, [{name: \"s\", genes: concat(slice(genes, 0, 6), slice(genes, 30, 36))}])[0].leading_edge");
    assert_eq!(split, "g0,g1,g2,g3,g4,g5");
    // Twelve genes at the top: all twelve, not ten.
    let top = text("gsea(ranked, [{name: \"s\", genes: slice(genes, 0, 12)}])[0].leading_edge");
    assert_eq!(top.split(',').count(), 12);
}

#[test]
fn a_depleted_set_has_its_leading_edge_at_the_bottom() {
    let setup = "let genes = map(range(0, 40), |i| \"g\" + str(i))\nlet ranked = table({gene: genes, score: map(range(0, 40), |i| 20.0 - i)})\n";
    let code = format!("{setup}gsea(ranked, [{{name: \"s\", genes: concat(slice(genes, 18, 20), slice(genes, 34, 40))}}])[0]");
    let Value::Record(row) = run(&code) else {
        panic!("expected a record")
    };
    let Some(Value::Float(es)) = row.get("es") else {
        panic!("no es")
    };
    assert!(*es < 0.0, "expected a negative score, got {es}");
    let Some(Value::Str(edge)) = row.get("leading_edge") else {
        panic!("no leading edge")
    };
    assert_eq!(edge, "g34,g35,g36,g37,g38,g39");
}
