//! Regressions for language problems found by an audit before the first
//! release with SDKs: `defer`, arguments through a pipe, `from ... import`,
//! traits, struct defaults, negative indices and misplaced control flow.

use bl_core::error::{BioLangError, ErrorKind};
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run_in(interp: &mut Interpreter, code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(
        !parsed.has_errors(),
        "unexpected parse errors: {:?}",
        parsed.errors
    );
    interp.run(&parsed.program)
}

fn run(code: &str) -> Result<Value, BioLangError> {
    run_in(&mut Interpreter::new(), code)
}

fn eval(code: &str) -> Value {
    run(code).unwrap_or_else(|error| panic!("{error}"))
}

fn eval_str(code: &str) -> String {
    match eval(code) {
        Value::Str(s) => s,
        other => panic!("expected a string, got {other:?}"),
    }
}

fn strs(items: &[&str]) -> Value {
    Value::List(
        items
            .iter()
            .map(|s| Value::Str(s.to_string()))
            .collect::<Vec<_>>()
            .into(),
    )
}

// ── defer ───────────────────────────────────────────────────────────────

#[test]
fn deferred_expressions_run_at_scope_exit_in_reverse_order() {
    let code = r#"
let log = []
fn work() {
    defer { log = push(log, "first") }
    defer { log = push(log, "second") }
    log = push(log, "body")
}
work()
log
"#;
    assert_eq!(eval(code), strs(&["body", "second", "first"]));
}

#[test]
fn a_deferred_expression_runs_on_return_and_after_the_value_is_computed() {
    let code = r#"
let log = []
fn work(n) {
    defer { log = push(log, "cleanup") }
    if n > 0 {
        return f"early {n}"
    }
    log = push(log, "not reached")
    "late"
}
let result = work(3)
[result, ...log]
"#;
    assert_eq!(eval(code), strs(&["early 3", "cleanup"]));
}

#[test]
fn a_deferred_expression_runs_on_error_and_the_error_still_propagates() {
    let code = r#"
let log = []
fn work() {
    defer { log = push(log, "cleanup") }
    error("boom")
    log = push(log, "not reached")
}
let caught = try { work() } catch e { e }
[caught, ...log]
"#;
    assert_eq!(eval(code), strs(&["boom", "cleanup"]));
}

#[test]
fn a_failing_deferred_expression_does_not_hide_the_original_error() {
    let code = r#"
fn work() {
    defer error("cleanup failed")
    error("the real problem")
}
work()
"#;
    let error = run(code).unwrap_err();
    assert!(error.message.contains("the real problem"), "{error}");
    assert!(
        error
            .suggestions
            .iter()
            .any(|hint| hint.contains("cleanup failed")),
        "{error}"
    );
}

#[test]
fn a_failing_deferred_expression_is_reported_when_the_block_succeeded() {
    let code = r#"
let log = []
fn work() {
    defer { log = push(log, "outer ran") }
    defer error("cleanup failed")
    1
}
let caught = try { work() } catch e { e }
[caught, ...log]
"#;
    assert_eq!(eval(code), strs(&["cleanup failed", "outer ran"]));
}

#[test]
fn defer_in_a_pipeline_runs_when_the_pipeline_finishes() {
    let code = r#"
let log = []
pipeline steps {
    defer { log = push(log, "cleanup") }
    stage a -> 2
    log = push(log, "stage done")
    a * 10
}
[str(steps), ...log]
"#;
    assert_eq!(eval(code), strs(&["20", "stage done", "cleanup"]));
}

#[test]
fn defer_belongs_to_the_innermost_block_and_function() {
    let code = r#"
let log = []
fn inner() {
    defer { log = push(log, "inner") }
    log = push(log, "inner body")
}
fn outer() {
    defer { log = push(log, "outer") }
    inner()
    for i in [1, 2] {
        defer { log = push(log, f"loop {i}") }
    }
    log = push(log, "outer body")
}
outer()
log
"#;
    assert_eq!(
        eval(code),
        strs(&[
            "inner body",
            "inner",
            "loop 1",
            "loop 2",
            "outer body",
            "outer"
        ])
    );
}

#[test]
fn a_top_level_defer_runs_when_the_script_ends() {
    let mut interp = Interpreter::new();
    run_in(
        &mut interp,
        "let log = []\ndefer { log = push(log, \"end\") }\nlog = push(log, \"body\")\n",
    )
    .unwrap();
    assert_eq!(run_in(&mut interp, "log").unwrap(), strs(&["body", "end"]));
}

#[test]
fn a_deferred_expression_sees_the_scope_as_it_is_at_exit() {
    let code = r#"
let seen = nil
fn work() {
    let x = 1
    defer { seen = x }
    x = 2
}
work()
seen
"#;
    assert_eq!(eval(code), Value::Int(2));
}

// ── Pipes pass arguments exactly as a direct call does ──────────────────

#[test]
fn a_named_argument_after_a_pipe_goes_to_the_named_parameter() {
    let code = r#"
fn f(a, b = 10, c = 100) { f"a={a} b={b} c={c}" }
[1 |> f(c: 5), f(1, c: 5)]
"#;
    assert_eq!(eval(code), strs(&["a=1 b=10 c=5", "a=1 b=10 c=5"]));
}

#[test]
fn a_spread_argument_after_a_pipe_is_spread() {
    let code = r#"
fn f(a, b, c) { [a, b, c] }
1 |> f(...[2, 3])
"#;
    assert_eq!(
        eval(code),
        Value::List(vec![Value::Int(1), Value::Int(2), Value::Int(3)].into())
    );
}

#[test]
fn a_named_argument_to_a_builtin_is_refused_through_a_pipe_too() {
    let direct = run("round(1.234, digits: 2)").unwrap_err();
    let piped = run("1.234 |> round(digits: 2)").unwrap_err();
    assert!(
        direct.message.contains("positional arguments only"),
        "{direct}"
    );
    assert_eq!(direct.message, piped.message);
}

#[test]
fn a_method_call_takes_named_arguments() {
    let code = r#"
fn describe(x, unit = "bp", label = "len") { f"{label}={x}{unit}" }
let n = 42
n.describe(label: "size")
"#;
    assert_eq!(eval_str(code), "size=42bp");
}

#[test]
fn memoize_and_named_returns_apply_to_direct_calls() {
    let code = r#"
let calls = 0
@memoize
fn square(n) {
    calls = calls + 1
    n * n
}
square(4)
square(4)
4 |> square()
fn pair() -> (lo: Int, hi: Int) { [1, 2] }
[calls, pair().hi]
"#;
    assert_eq!(
        eval(code),
        Value::List(vec![Value::Int(1), Value::Int(2)].into())
    );
}

#[test]
fn memoize_keeps_the_cases_a_recursive_function_filled_in() {
    // Recursion takes more stack in a debug build than a test thread has.
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(memoized_fibonacci)
        .unwrap()
        .join()
        .unwrap();
}

fn memoized_fibonacci() {
    let code = r#"
let calls = 0
@memoize
fn fib(n) {
    calls = calls + 1
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}
[fib(25), calls]
"#;
    assert_eq!(
        eval(code),
        Value::List(vec![Value::Int(75025), Value::Int(26)].into())
    );
}

#[test]
fn a_builtin_hof_runs_its_arguments_once() {
    let code = r#"
let calls = 0
fn items() {
    calls = calls + 1
    [1, 2, 3]
}
map(items(), |x| x * 2)
calls
"#;
    assert_eq!(eval(code), Value::Int(1));
}

#[test]
fn where_is_filter_as_a_method() {
    // `where` is registered as filter's alias, and `xs.where(...)` reached
    // the value-taking HOF dispatch with no arm for it: an interpreter panic.
    let code = r#"
let xs = [1, 2, 3, 4]
let t = table({a: [1, 2, 3]})
[len(xs.where(|x| x > 2)), nrow(t.where(|row| row.a > 1))]
"#;
    assert_eq!(
        eval(code),
        Value::List(vec![Value::Int(2), Value::Int(2)].into())
    );
}

// ── from ... import binds only the names listed ─────────────────────────

const QC_MODULE: &str = r#"
let threshold = 30
fn check_quality(q) { q >= threshold }
fn helper() { "helper" }
struct Read { id, q = 0 }
impl Read {
    fn good(self) { check_quality(self.q) }
}
fn make_read(id) { Read(id, 40) }
"#;

fn with_qc_module() -> Interpreter {
    let mut interp = Interpreter::new();
    interp.register_virtual_module("lib/qc.bl", QC_MODULE);
    interp
}

#[test]
fn from_import_binds_only_the_listed_names() {
    let mut interp = with_qc_module();
    let value = run_in(
        &mut interp,
        "from \"lib/qc.bl\" import check_quality\ncheck_quality(35)",
    )
    .unwrap();
    assert_eq!(value, Value::Bool(true));
    for hidden in ["helper()", "threshold", "make_read(\"r\")"] {
        let error = run_in(&mut interp, hidden).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NameError, "{hidden}: {error}");
    }
}

#[test]
fn from_import_reports_a_name_the_module_does_not_define() {
    let mut interp = with_qc_module();
    let error = run_in(&mut interp, "from \"lib/qc.bl\" import nope").unwrap_err();
    assert_eq!(error.kind, ErrorKind::ImportError);
    assert!(
        error
            .message
            .contains("name 'nope' not found in module 'lib/qc.bl'"),
        "{error}"
    );
}

#[test]
fn an_imported_struct_keeps_its_constructor_and_methods() {
    let mut interp = with_qc_module();
    let value = run_in(
        &mut interp,
        "from \"lib/qc.bl\" import Read, make_read\n[Read(\"a\").q, make_read(\"b\").good()]",
    )
    .unwrap();
    assert_eq!(
        value,
        Value::List(vec![Value::Int(0), Value::Bool(true)].into())
    );
}

#[test]
fn a_module_imported_twice_by_name_runs_once() {
    let printed = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    bl_runtime::builtins::set_output_buffer(Some(printed.clone()));
    let mut interp = Interpreter::new();
    interp.register_virtual_module(
        "lib/count.bl",
        "println(\"loading\")\nfn one() { 1 }\nfn two() { 2 }\n",
    );
    let value = run_in(
        &mut interp,
        "from \"lib/count.bl\" import one\nfrom \"lib/count.bl\" import two\none() + two()",
    );
    bl_runtime::builtins::set_output_buffer(None);
    assert_eq!(value.unwrap(), Value::Int(3));
    assert_eq!(printed.lock().unwrap().matches("loading").count(), 1);
}

// ── Traits ──────────────────────────────────────────────────────────────

#[test]
fn impl_trait_for_type_uses_the_default_methods_it_does_not_override() {
    let code = r#"
trait Greet {
    fn name(self) -> Str
    fn hi(self) -> Str { "hi " + self.name() }
    fn bye(self) { "bye " + self.name() }
}
struct Person { n }
impl Greet for Person {
    fn name(self) -> Str { self.n }
    fn bye(self) { "see you, " + self.n }
}
let p = Person { n: "ann" }
[p.hi(), p.bye()]
"#;
    assert_eq!(eval(code), strs(&["hi ann", "see you, ann"]));
}

#[test]
fn impl_trait_without_a_required_method_is_an_error() {
    let code = r#"
trait Shape { fn area(self) -> Float }
struct Square { side }
impl Shape for Square { }
"#;
    let error = run(code).unwrap_err();
    assert!(
        error.message.contains("missing required method 'area'"),
        "{error}"
    );
}

#[test]
fn impl_of_an_undeclared_trait_is_an_error() {
    let error = run("struct S { x }\nimpl Missing for S { fn f(self) { 1 } }").unwrap_err();
    assert!(
        error.message.contains("no trait named 'Missing'"),
        "{error}"
    );
}

// ── Structs ─────────────────────────────────────────────────────────────

#[test]
fn a_struct_literal_fills_in_field_defaults() {
    assert_eq!(eval_str("struct Q { a, b = \"x\" }\nQ { a: 1 }.b"), "x");
}

#[test]
fn a_struct_constructor_call_takes_values_by_position_and_name() {
    let code = r#"
struct Q { a, b = "x" }
[Q(1).b, Q(a: 1).b, Q(1, "y").b, Q(b: "z", a: 2).a]
"#;
    assert_eq!(
        eval(code),
        Value::List(
            vec![
                Value::Str("x".into()),
                Value::Str("x".into()),
                Value::Str("y".into()),
                Value::Int(2)
            ]
            .into()
        )
    );
}

#[test]
fn a_struct_reports_missing_unknown_and_extra_fields() {
    let missing = run("struct Q { a, b = 1 }\nQ(b: 2)").unwrap_err();
    assert!(missing.message.contains("missing field 'a'"), "{missing}");
    let unknown = run("struct Q { a }\nQ { a: 1, c: 2 }").unwrap_err();
    assert!(unknown.message.contains("no field 'c'"), "{unknown}");
    let extra = run("struct Q { a }\nQ(1, 2)").unwrap_err();
    assert!(extra.message.contains("but got 2 values"), "{extra}");
}

// ── Negative indices ────────────────────────────────────────────────────

#[test]
fn a_negative_index_out_of_range_is_reported_as_written() {
    for (code, len) in [
        ("let items = [1, 2]\nitems[-5]", 2),
        ("\"ab\"[-3]", 2),
        ("table({a: [1, 2, 3]})[-4]", 3),
    ] {
        let error = run(code).unwrap_err();
        assert_eq!(error.kind, ErrorKind::IndexOutOfBounds, "{code}");
        assert!(
            error.message.contains("index -") && error.message.contains(&format!("(len {len})")),
            "{code}: {error}"
        );
        assert!(!error.message.contains("18446744"), "{code}: {error}");
    }
}

#[test]
fn negative_indices_count_from_the_end() {
    let code = r#"
let xs = [1, 2, 3, 4, 5]
xs[-1] = 50
[xs[-1], xs[-5], "héllo"[-1], len(xs[-3..5]), len(xs[-2..-1])]
"#;
    assert_eq!(
        eval(code),
        Value::List(
            vec![
                Value::Int(50),
                Value::Int(1),
                Value::Str("o".into()),
                Value::Int(3),
                Value::Int(1)
            ]
            .into()
        )
    );
}

#[test]
fn assigning_past_either_end_is_reported_as_written() {
    let error = run("let xs = [1, 2]\nxs[-3] = 0").unwrap_err();
    assert!(error.message.contains("index -3"), "{error}");
}

// ── Control flow outside its construct ──────────────────────────────────

#[test]
fn a_top_level_break_says_it_is_outside_a_loop() {
    let error = run("break").unwrap_err();
    assert_eq!(error.kind, ErrorKind::ControlFlow);
    assert_eq!(
        error.to_string().lines().next().unwrap(),
        "SyntaxError: 'break' outside a loop"
    );
}

#[test]
fn a_top_level_return_says_it_is_outside_a_function() {
    let error = run("return 5").unwrap_err();
    assert_eq!(error.kind, ErrorKind::ControlFlow);
    assert!(
        error.message.contains("'return' outside a function"),
        "{error}"
    );
}

#[test]
fn break_cannot_leave_a_function_for_the_callers_loop() {
    let code = r#"
fn stop() { break }
let seen = []
for x in [1, 2, 3] {
    seen = push(seen, x)
    stop()
}
"#;
    let error = run(code).unwrap_err();
    assert!(error.message.contains("'break' outside a loop"), "{error}");
}

#[test]
fn a_misplaced_break_can_be_caught() {
    let code = r#"
fn stop() { break }
try { stop() } catch e { e }
"#;
    assert_eq!(eval_str(code), "'break' outside a loop");
}
