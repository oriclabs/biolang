//! Formulas of lm() and glm(): the text form and the literal accept and
//! refuse the same things, and no term is left out of the model.

use bl_core::value::Value;

const DATA: &str = r#"let t = table({
    y: [1.1, 2.3, 2.9, 4.2, 4.8, 6.1, 7.3, 7.9],
    x: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
    c: [0, 1, 1, 0, 1, 0, 0, 1],
    b: [0, 1, 0, 1, 1, 0, 1, 1]
})
"#;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.into_info().message)?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.into_info().message)?;
    if let Some(error) = parsed.errors.first() {
        return Err(error.message.clone());
    }
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

/// The results of a formula as text and as a literal, by lm and by glm.
fn both(formula: &str) -> Vec<(String, Result<Value, String>)> {
    let mut out = Vec::new();
    for written in [format!("\"{formula}\""), format!("~{formula}")] {
        out.push((
            format!("lm({written})"),
            run(&format!("{DATA}lm({written}, t)")),
        ));
        out.push((
            format!("glm({written})"),
            run(&format!("{DATA}glm({written}, t, \"gaussian\")")),
        ));
        out.push((
            format!("poisson glm({written})"),
            run(&format!("{DATA}glm({written}, t, \"poisson\")")),
        ));
    }
    out
}

#[test]
fn a_term_that_cannot_be_fitted_is_an_error_that_names_it() {
    for (formula, said) in [
        ("y ~ log(x)", "log(x)"),
        ("y ~ C(c)", "factor(column)"),
        ("y ~ x * log(c)", "log(c)"),
        ("y ~ x + log(x) + c", "log(x)"),
        ("y ~ x - c", "- c"),
        ("y ~ x + 2", "2"),
        ("y ~ 1", "no predictor"),
        ("log(y) ~ x", "log(y)"),
        ("y ~ x + y", "outcome"),
        ("y ~ x + nowhere", "nowhere"),
        ("nowhere ~ x", "nowhere"),
    ] {
        for (call, result) in both(formula) {
            match result {
                Err(message) => assert!(message.contains(said), "{call}: {message}"),
                Ok(value) => panic!("{call} fitted something: {value:?}"),
            }
        }
    }
    // Forms only one of the two can write.
    for (code, said) in [
        ("lm(~(y - x), t)", "no '~'"),
        ("lm(~(y * x), t)", "no '~'"),
        ("lm(~y ~ x ** 2, t)", "x ** 2"),
        ("lm(~y ~ \"x\", t)", "without quotes"),
        ("lm(~y ~ t.x, t)", "only column names"),
        ("lm(\"y + c ~ x\", t)", "y + c"),
        ("lm(\"y ~\", t)", "at least one predictor"),
        ("lm(\"y ~ x ~ c\", t)", "more than one '~'"),
        ("lm(\"y ~ x c\", t)", "could not be read to the end"),
        ("lm(\"y ~ x +\", t)", "ends where a column name belongs"),
        ("lm(\"y ~ x^2\", t)", "'^'"),
    ] {
        let message = run(&format!("{DATA}{code}")).expect_err(code);
        assert!(message.contains(said), "{code}: {message}");
    }
}

#[test]
fn the_two_forms_fit_the_same_model() {
    let want = run(&format!("{DATA}lm(\"y ~ x + c\", t)")).unwrap();
    let names = |value: &Value| match value {
        Value::Record(map) => match map.get("coefficients") {
            Some(Value::List(items)) => items.len(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    assert_eq!(names(&want), 3);
    // glm's gaussian family has the record of its other families, not lm's.
    let want_glm = run(&format!("{DATA}glm(\"y ~ x + c\", t, \"gaussian\")")).unwrap();
    assert_eq!(names(&want_glm), 3);
    for formula in [
        "y ~ x + c",
        "y ~ x + c + 1",
        "y ~ (x + c)",
        // A term named twice is one term, as in R.
        "y ~ x + c + x",
        "y ~ x + c + b - b",
    ] {
        for (call, result) in both(formula) {
            if call.starts_with("lm") {
                assert_eq!(result.as_ref(), Ok(&want), "{call}");
            } else if call.starts_with("glm") {
                assert_eq!(result.as_ref(), Ok(&want_glm), "{call}");
            }
        }
    }
    // The outcome alone, or `.`, means every other column.
    let all = run(&format!("{DATA}lm(\"y ~ x + c + b\", t)")).unwrap();
    for code in ["lm(~y, t)", "lm(\"y\", t)", "lm(\"y ~ .\", t)"] {
        assert_eq!(run(&format!("{DATA}{code}")).as_ref(), Ok(&all), "{code}");
    }
    let less = run(&format!("{DATA}lm(\"y ~ . - b\", t)")).unwrap();
    assert_eq!(less, want);
}

#[test]
fn column_names_with_spaces_and_signs_can_still_be_written() {
    let data = "let t = [{y: 1.0, \"body mass\": 2.0, \"log2-fc\": 1.0}, {y: 2.1, \"body mass\": 3.0, \"log2-fc\": 4.0}, {y: 2.9, \"body mass\": 4.0, \"log2-fc\": 2.0}, {y: 4.2, \"body mass\": 5.0, \"log2-fc\": 3.5}] |> to_table()\n";
    let plain = run(&format!("{data}lm(\"y ~ body mass + log2-fc\", t)")).unwrap();
    let quoted = run(&format!("{data}lm(\"y ~ `body mass` + `log2-fc`\", t)")).unwrap();
    assert_eq!(plain, quoted);
}

#[test]
fn columns_named_in_options_must_exist() {
    for code in [
        "stats_associations(t, {exclude_columns: [\"bb\"]})",
        "stats_associations(t, {categorical_columns: [\"bb\"]})",
        "stats_scan(t, {subject_column: \"bb\"})",
    ] {
        let message = run(&format!("{DATA}{code}")).expect_err(code);
        assert!(message.contains("'bb'"), "{code}: {message}");
    }
    assert!(run(&format!(
        "{DATA}stats_associations(t, {{exclude_columns: [\"b\"]}})"
    ))
    .is_ok());
}
