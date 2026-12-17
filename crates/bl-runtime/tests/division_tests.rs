//! `/` divides as R, Python 3 and JavaScript do: `5 / 2` is 2.5, whatever
//! the operands' types. `idiv(a, b)` is the Int division `/` used to be.

use bl_core::error::BioLangError;
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    Interpreter::new().run(&parsed.program)
}

fn value(code: &str) -> Value {
    run(code).unwrap_or_else(|error| panic!("`{code}` failed: {error}"))
}

fn error(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value}, expected an error"),
        Err(error) => error.into_info().message,
    }
}

#[test]
fn dividing_two_ints_gives_a_float() {
    assert_eq!(value("5 / 2"), Value::Float(2.5));
    assert_eq!(value("-7 / 2"), Value::Float(-3.5));
    assert_eq!(value("1 / 3"), Value::Float(1.0 / 3.0));
    // Even when it divides exactly: the type does not depend on the values.
    assert_eq!(value("4 / 2"), Value::Float(2.0));
    assert_eq!(value("type(4 / 2)"), Value::Str("Float".into()));
}

/// The trap the old rule set: a proportion of two counts was 0.
#[test]
fn a_proportion_of_counts_is_not_zero() {
    assert_eq!(
        value("let hits = 3\nlet total = 4\nhits / total"),
        Value::Float(0.75)
    );
    assert_eq!(value("len([1, 2]) / len([1, 2, 3, 4])"), Value::Float(0.5));
}

#[test]
fn divide_and_assign_gives_a_float() {
    assert_eq!(value("let x = 9\nx /= 2\nx"), Value::Float(4.5));
}

#[test]
fn mixed_and_float_division_are_unchanged() {
    assert_eq!(value("7.0 / 2"), Value::Float(3.5));
    assert_eq!(value("7 / 2.0"), Value::Float(3.5));
    // Past 2^53 an Int becomes the nearest Float, as in R and Python.
    assert_eq!(
        value("9007199254740993 / 1"),
        Value::Float(9_007_199_254_740_992.0)
    );
}

#[test]
fn dividing_by_zero_is_still_an_error() {
    assert!(error("1 / 0").contains("division by zero"));
    assert!(error("1.0 / 0").contains("division by zero"));
    assert!(error("1 / 0.0").contains("division by zero"));
}

/// `idiv` rounds toward zero, exactly as `/` on two Ints did, so replacing
/// `a / b` with `idiv(a, b)` keeps an old program's results.
#[test]
fn idiv_is_the_old_int_division() {
    assert_eq!(value("idiv(7, 2)"), Value::Int(3));
    assert_eq!(value("idiv(-7, 2)"), Value::Int(-3));
    assert_eq!(value("idiv(7, -2)"), Value::Int(-3));
    assert_eq!(value("idiv(6, 3)"), Value::Int(2));
    // With %, which also rounds toward zero: idiv(a, b) * b + a % b == a.
    assert_eq!(
        value("[[7, 2], [-7, 2], [7, -2], [-7, -2]] |> map(|p| idiv(p[0], p[1]) * p[1] + p[0] % p[1] == p[0])"),
        value("[true, true, true, true]")
    );
}

#[test]
fn idiv_explains_what_it_cannot_do() {
    assert!(error("idiv(7, 0)").contains("division by zero"));
    let low = "let low = 0 - 9223372036854775807 - 1\n";
    assert!(error(&format!("{low}idiv(low, -1)")).contains("integer overflow"));
    let message = error("idiv(7.5, 2)");
    assert!(message.contains("Int"), "{message}");
    assert!(message.contains("floor(a / b)"), "{message}");
}

/// Code written for the old rule uses a quotient as an index or a count;
/// the error says what changed and what to write instead.
#[test]
fn a_float_where_an_int_is_needed_points_to_idiv() {
    for code in [
        "[10, 20, 30][3 / 2]",
        "range(0, 6 / 2)",
        "take([1, 2, 3, 4], 5 / 2)",
        "\"abcd\" |> substr(0, 3 / 2)",
    ] {
        let message = error(code);
        assert!(message.contains("idiv(a, b)"), "{code}: {message}");
    }
    // Only a Float gets the hint.
    assert!(!error("[10, 20][\"a\"]").contains("idiv"));
}

/// The error cannot know where the Float came from, so the hint offers `/`
/// as a likely cause rather than stating it: `sleep(0.5)` divides nothing.
#[test]
fn the_idiv_hint_does_not_claim_a_float_came_from_division() {
    let message = error("take([1, 2, 3], 1.5)");
    assert!(message.contains("if it came from `/`"), "{message}");
    assert!(!message.contains(". `/` gives a Float"), "{message}");
}
