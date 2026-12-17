use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn eval(code: &str) -> Value {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let result = Parser::new(tokens).parse().unwrap();
    assert!(
        result.errors.is_empty(),
        "parse errors: {:?}",
        result.errors
    );
    let mut interp = Interpreter::new();
    interp.run(&result.program).unwrap()
}

// ── Feature 1.3: Default Function Arguments ─────────────────────────

#[test]
fn test_default_arg_basic() {
    assert_eq!(
        eval("fn greet(name = \"world\") { name }\ngreet()"),
        Value::Str("world".into())
    );
}

#[test]
fn test_default_arg_override_positional() {
    assert_eq!(
        eval("fn greet(name = \"world\") { name }\ngreet(\"Alice\")"),
        Value::Str("Alice".into())
    );
}

#[test]
fn test_default_arg_override_named() {
    assert_eq!(
        eval("fn greet(name = \"world\") { name }\ngreet(name: \"Bob\")"),
        Value::Str("Bob".into())
    );
}

#[test]
fn test_default_arg_mixed() {
    assert_eq!(eval("fn add(a, b = 10) { a + b }\nadd(5)"), Value::Int(15));
}

#[test]
fn test_default_arg_mixed_both_provided() {
    assert_eq!(
        eval("fn add(a, b = 10) { a + b }\nadd(5, 20)"),
        Value::Int(25)
    );
}

#[test]
fn test_default_arg_expression() {
    // Default expression can reference earlier params (bound sequentially)
    assert_eq!(eval("fn f(x, y = x * 2) { y }\nf(3)"), Value::Int(6));
}

#[test]
fn test_default_arg_multiple_defaults() {
    assert_eq!(
        eval("fn f(a = 1, b = 2, c = 3) { a + b + c }\nf()"),
        Value::Int(6)
    );
}

#[test]
fn test_default_arg_partial_override() {
    assert_eq!(
        eval("fn f(a = 1, b = 2, c = 3) { a + b + c }\nf(10)"),
        Value::Int(15)
    );
}

#[test]
fn test_missing_required_arg_errors() {
    let tokens = Lexer::new("fn f(a, b) { a + b }\nf(1)").tokenize().unwrap();
    let result = Parser::new(tokens).parse().unwrap();
    assert!(result.errors.is_empty());
    let mut interp = Interpreter::new();
    let err = interp.run(&result.program);
    assert!(err.is_err(), "should error on missing required arg");
}

// ── Feature 1.5: Multiline Lambda ───────────────────────────────────

#[test]
fn test_multiline_lambda_basic() {
    assert_eq!(
        eval("let f = |x| {\n  let y = x * 2\n  y + 1\n}\nf(5)"),
        Value::Int(11)
    );
}

#[test]
fn test_multiline_lambda_multiple_stmts() {
    assert_eq!(
        eval("let f = |a, b| {\n  let sum = a + b\n  let doubled = sum * 2\n  doubled\n}\nf(3, 4)"),
        Value::Int(14)
    );
}

#[test]
fn test_multiline_lambda_in_map() {
    let result = eval("[1, 2, 3] |> map(|x| {\n  let doubled = x * 2\n  doubled + 1\n})");
    match result {
        Value::List(items) => {
            assert_eq!(items.len(), 3);
            assert_eq!(items[0], Value::Int(3));
            assert_eq!(items[1], Value::Int(5));
            assert_eq!(items[2], Value::Int(7));
        }
        other => panic!("expected list, got {:?}", other),
    }
}

#[test]
fn test_single_expr_lambda() {
    assert_eq!(eval("let double = |x| x * 2\ndouble(7)"), Value::Int(14));
}

#[test]
fn test_lambda_in_filter() {
    let result = eval("[1, 2, 3, 4, 5] |> filter(|x| x > 3)");
    match result {
        Value::List(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0], Value::Int(4));
            assert_eq!(items[1], Value::Int(5));
        }
        other => panic!("expected list, got {:?}", other),
    }
}

#[test]
fn test_multiline_lambda_in_filter() {
    let result = eval("[1, 2, 3, 4, 5] |> filter(|x| {\n  let threshold = 3\n  x > threshold\n})");
    match result {
        Value::List(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0], Value::Int(4));
            assert_eq!(items[1], Value::Int(5));
        }
        other => panic!("expected list, got {:?}", other),
    }
}

#[test]
fn test_lambda_no_defaults() {
    // Lambdas don't support default params — passing fewer args than params should error
    let tokens = Lexer::new("let f = |a, b| a + b\nf(1)").tokenize().unwrap();
    let result = Parser::new(tokens).parse().unwrap();
    assert!(result.errors.is_empty());
    let mut interp = Interpreter::new();
    let err = interp.run(&result.program);
    assert!(
        err.is_err(),
        "lambda should error on missing arg (no defaults)"
    );
}

#[test]
fn a_default_that_fails_leaves_the_call() {
    // Each failed call left its frame on the stack, so past the depth limit
    // every call was refused as too deep a recursion.
    assert_eq!(
        eval(
            "fn bad(y = 1 / 0) { y }\n\
             for i in range(0, 700) { try { bad() } catch e { nil } }\n\
             fn ok() { 1 }\n\
             ok()"
        ),
        Value::Int(1)
    );
}

// ── One scope for every turn of a `for` ─────────────────────────────

#[test]
fn a_for_body_starts_each_turn_without_the_last_ones_variables() {
    // `seen` is the outer one until the body declares its own.
    assert_eq!(
        eval(
            "let seen = 0\nlet total = 0\n\
             for i in range(0, 4) { total = total + seen\n let seen = 10 }\n\
             total"
        ),
        Value::Int(0)
    );
}

#[test]
fn closures_made_in_a_for_keep_their_own_turn() {
    assert_eq!(
        eval(
            "let fs = []\n\
             for i in range(0, 5) { if i % 2 == 0 { fs = push(fs, |x| x + i) } }\n\
             fs |> map(|f| f(100))"
        ),
        Value::List(vec![Value::Int(100), Value::Int(102), Value::Int(104)].into())
    );
}

#[test]
fn a_for_leaves_no_scope_however_it_ends() {
    for code in [
        "for i in range(0, 9) { let a = i }",
        "for i in range(0, 9) { if i == 3 { break } }",
        "for i in range(0, 9) when i % 2 == 0 { if i == 4 { continue }\n let b = i }",
        "fn f() { for i in range(0, 9) { if i == 3 { return i } } }\nf()",
        "try { for i in range(0, 9) { 1 / (i - 3) } } catch e { nil }",
        "try { for i in range(0, 9) when 1 / (i - 3) > 0 { i } } catch e { nil }",
        "for i in [] { i }",
    ] {
        let tokens = Lexer::new(code).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap().program;
        let mut interp = Interpreter::new();
        interp.run(&program).unwrap();
        let before = interp.env().scope_count();
        interp.run(&program).unwrap();
        assert_eq!(interp.env().scope_count(), before, "{code}");
        assert!(!interp.env().has("i"), "{code}");
    }
}
