//! A comparison with NaN is false.
//!
//! `<=` and `>=` treated a comparison that has no answer as "equal", so
//! `NaN <= 0.5` was true while `NaN < 0.5` and `NaN == 0.5` were false. A
//! filter such as `x <= cutoff` then kept every undefined value.

use bl_core::value::Value;

fn truth(code: &str) -> bool {
    let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
    let parsed = bl_parser::Parser::new(tokens).parse().unwrap();
    match bl_runtime::Interpreter::new().run(&parsed.program).unwrap() {
        Value::Bool(value) => value,
        other => panic!("expected a Bool, got {other:?}"),
    }
}

#[test]
fn every_ordered_comparison_with_nan_is_false() {
    for operator in ["<", "<=", ">", ">="] {
        assert!(
            !truth(&format!("float(\"nan\") {operator} 0.5")),
            "NaN {operator} 0.5"
        );
        assert!(
            !truth(&format!("0.5 {operator} float(\"nan\")")),
            "0.5 {operator} NaN"
        );
        assert!(
            !truth(&format!("float(\"nan\") {operator} 1")),
            "NaN {operator} 1"
        );
        assert!(
            !truth(&format!("float(\"nan\") {operator} float(\"nan\")")),
            "NaN {operator} NaN"
        );
    }
}

#[test]
fn a_filter_on_a_threshold_drops_undefined_values() {
    assert!(truth(
        "len(filter([0.2, float(\"nan\"), 0.9], |x| x <= 0.5)) == 1"
    ));
    assert!(truth(
        "len(filter([0.2, float(\"nan\"), 0.9], |x| x >= 0.5)) == 1"
    ));
}

#[test]
fn ordinary_comparisons_are_unchanged() {
    assert!(truth("0.5 <= 0.5") && truth("0.5 >= 0.5") && truth("1 <= 1.0") && truth("2 >= 1.5"));
    assert!(!truth("0.6 <= 0.5") && !truth("0.4 >= 0.5"));
}
