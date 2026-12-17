//! Spellings a JavaScript reader already knows: `null` for nil, `...` spread
//! in a list, and arrow functions (`x => x * 2`, `(a, b) => a + b`).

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

fn shown(code: &str) -> String {
    format!("{}", value(code))
}

fn error(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value}, expected an error"),
        Err(error) => error.into_info().message,
    }
}

fn parse_error(code: &str) -> String {
    let tokens = Lexer::new(code).tokenize().unwrap();
    match Parser::new(tokens).parse() {
        Ok(parsed) if !parsed.errors.is_empty() => format!("{:?}", parsed.errors),
        Ok(_) => panic!("`{code}` parsed, expected a parse error"),
        Err(error) => error.into_info().message,
    }
}

#[test]
fn null_is_nil() {
    assert_eq!(value("null"), Value::Nil);
    assert_eq!(value("null == nil"), Value::Bool(true));
    assert_eq!(shown("type(null)"), "Nil");
    assert_eq!(value("let r = {a: null}\nr.a ?? 5"), Value::Int(5));
    assert_eq!(value("let x = null\nx == nil"), Value::Bool(true));
}

#[test]
fn a_list_spreads_another_list_into_itself() {
    assert_eq!(shown("let xs = [2, 3]\n[1, ...xs, 4]"), "[1, 2, 3, 4]");
    assert_eq!(
        shown("let a = [1]\nlet b = [2, 3]\n[...a, ...b]"),
        "[1, 2, 3]"
    );
    assert_eq!(shown("let xs = []\n[...xs]"), "[]");
    assert_eq!(shown("[...[1, 2]]"), "[1, 2]");
    // An expression, not only a name.
    assert_eq!(
        shown("[0, ...[1, 2, 3] |> map(|x| x * 10)]"),
        "[0, 10, 20, 30]"
    );
    assert_eq!(shown("let xs = [1, 2]\nlen([...xs, ...xs])"), "4");
}

#[test]
fn a_range_and_a_set_spread_their_items() {
    assert_eq!(shown("[...0..3]"), "[0, 1, 2]");
    assert_eq!(shown("[...1..=3, 9]"), "[1, 2, 3, 9]");
    assert_eq!(shown("let s = #{7}\n[...s, 8]"), "[7, 8]");
}

#[test]
fn spreading_what_is_not_a_collection_is_an_error() {
    let message = error("let n = 5\n[1, ...n]");
    assert!(
        message.contains("cannot spread Int into a list"),
        "{message}"
    );
    let message = error("let s = \"ab\"\n[...s]");
    assert!(
        message.contains("cannot spread Str into a list"),
        "{message}"
    );
    assert!(message.contains("chars(s)"), "{message}");
}

#[test]
fn an_arrow_function_takes_one_parameter_without_parentheses() {
    assert_eq!(shown("[1, 2, 3] |> map(x => x * 2)"), "[2, 4, 6]");
    assert_eq!(shown("let double = x => x * 2\ndouble(21)"), "42");
    assert_eq!(shown("[1, 2, 3, 4] |> filter(n => n % 2 == 0)"), "[2, 4]");
}

#[test]
fn an_arrow_function_takes_a_parameter_list_in_parentheses() {
    assert_eq!(shown("let add = (a, b) => a + b\nadd(1, 2)"), "3");
    assert_eq!(shown("let one = () => 1\none()"), "1");
    assert_eq!(shown("[1, 2] |> map((x) => x + 1)"), "[2, 3]");
    assert_eq!(shown("let f = (a, b = 10) => a + b\nf(1)"), "11");
    assert_eq!(shown("let count = (...xs) => len(xs)\ncount(1, 2, 3)"), "3");
    assert_eq!(
        shown("[[1, 2], [3, 4]] |> map(pair => pair[0] + pair[1])"),
        "[3, 7]"
    );
}

#[test]
fn an_arrow_function_body_can_be_a_block() {
    assert_eq!(
        shown("let f = x => {\n  let y = x + 1\n  y * 2\n}\nf(4)"),
        "10"
    );
    assert_eq!(
        shown("let f = (x) => {\n  if x > 0 { return \"pos\" }\n  \"not pos\"\n}\nf(-1)"),
        "not pos"
    );
}

#[test]
fn an_arrow_function_can_return_a_record_in_parentheses() {
    assert_eq!(shown("let f = x => ({value: x})\nf(3).value"), "3");
}

#[test]
fn a_parenthesised_expression_is_still_an_expression() {
    assert_eq!(shown("(1 + 2) * 3"), "9");
    assert_eq!(shown("let a = 1\nlet b = 2\n(a)"), "1");
    assert_eq!(shown("let x = 4\n(x) * 2"), "8");
}

/// `given` and `match` already use `=>` after a condition or a guard; there a
/// name before `=>` is still the condition, not a parameter.
#[test]
fn given_and_match_keep_their_arrows() {
    assert_eq!(
        shown("let ok = true\ngiven {\n  ok => \"yes\"\n  otherwise => \"no\"\n}"),
        "yes"
    );
    assert_eq!(
        shown("let big = false\ngiven {\n  (big) => \"big\"\n  otherwise => \"small\"\n}"),
        "small"
    );
    assert_eq!(
        shown("let big = true\nmatch 5 {\n  n if big => n * 2,\n  _ => 0\n}"),
        "10"
    );
    // An arrow function nested inside a condition is still one.
    assert_eq!(
        shown("given {\n  any([1, 5], x => x > 3) => \"has big\"\n  otherwise => \"none\"\n}"),
        "has big"
    );
}

#[test]
fn an_arrow_without_a_body_is_a_parse_error() {
    let message = parse_error("let f = x =>");
    assert!(message.contains("expected expression"), "{message}");
}
