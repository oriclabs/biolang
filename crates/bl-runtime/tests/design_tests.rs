//! lm(), glm() and model_matrix() with categories, interactions and no
//! intercept, against R. Every expected number is in
//! `fixtures/designs/expected.json`, which `fixtures/designs/make.R` wrote.

use bl_core::value::Value;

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

fn folder() -> String {
    format!(
        "{}/tests/fixtures/designs",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn table(name: &str) -> String {
    format!("let t = read_csv(\"{}/{name}.csv\")\n", folder())
}

fn numbers(value: &Value) -> Vec<f64> {
    match value {
        Value::List(items) => items.iter().flat_map(numbers).collect(),
        Value::Float(f) => vec![*f],
        Value::Int(n) => vec![*n as f64],
        other => panic!("not numbers: {other:?}"),
    }
}

fn words(value: &Value) -> Vec<String> {
    match value {
        Value::List(items) => items.iter().map(|item| item.to_string()).collect(),
        other => panic!("not a list: {other:?}"),
    }
}

fn expected() -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(format!("{}/expected.json", folder())).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn close(what: &str, got: &[f64], want: &serde_json::Value, tolerance: f64) -> usize {
    let want: Vec<f64> = want
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(got.len(), want.len(), "{what}");
    for (got, want) in got.iter().zip(&want) {
        assert!(
            (got - want).abs() <= tolerance * want.abs().max(1e-300),
            "{what}: BioLang {got:e}, R {want:e}"
        );
    }
    got.len()
}

#[test]
fn models_with_categories_and_interactions_agree_with_r() {
    let mut compared = 0;
    let mut models = 0;
    for case in expected() {
        let Some(family) = case["family"].as_str() else {
            continue;
        };
        models += 1;
        let data = table(case["data"][0].as_str().unwrap());
        let formula = case["formula"].as_str().unwrap();
        let reference: Vec<String> = case["reference"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(column, level)| format!("{column}: {level}"))
            .collect();
        let reference = format!("reference: {{{}}}", reference.join(", "));
        for written in [format!("\"{formula}\""), format!("~{formula}")] {
            let code = match family {
                "lm" => format!("{data}lm({written}, t, {{{reference}}})"),
                _ => format!("{data}glm({written}, t, {{family: \"{family}\", {reference}}})"),
            };
            let got = match run(&code) {
                Ok(Value::Record(got)) => got,
                other => panic!("{code}\n{other:?}"),
            };
            let names: Vec<String> = case["terms"]
                .as_array()
                .unwrap()
                .iter()
                .map(|name| name.as_str().unwrap().to_string())
                .collect();
            assert_eq!(words(&got["terms"]), names, "{code}");
            let fields: &[(&str, &str, f64)] = match family {
                "lm" => &[
                    ("coefficients", "coefficients", 1e-11),
                    ("std_errors", "std_errors", 1e-11),
                    ("t_values", "statistics", 1e-11),
                    ("p_values", "p_values", 1e-9),
                    ("r_squared", "r_squared", 1e-11),
                    ("adj_r_squared", "adj_r_squared", 1e-11),
                    ("f_statistic", "f_statistic", 1e-11),
                ],
                _ => &[
                    ("coefficients", "coefficients", 1e-9),
                    ("standard_errors", "std_errors", 1e-7),
                    ("statistics", "statistics", 1e-7),
                    ("p_values", "p_values", 1e-6),
                    ("deviance", "deviance", 1e-9),
                    ("null_deviance", "null_deviance", 1e-9),
                    ("aic", "aic", 1e-9),
                ],
            };
            for (ours, theirs, tolerance) in fields {
                compared += close(
                    &format!("{family} {written} {ours}"),
                    &numbers(&got[*ours]),
                    &case[*theirs],
                    *tolerance,
                );
            }
        }
    }
    assert_eq!(models, 24);
    println!("{compared} values compared");
}

#[test]
fn design_matrices_are_those_of_r() {
    let mut seen = 0;
    for case in expected() {
        if case.get("matrix").is_none() {
            continue;
        }
        seen += 1;
        let data = table(case["data"][0].as_str().unwrap());
        let formula = case["formula"].as_str().unwrap();
        let Ok(Value::Matrix(got)) = run(&format!("{data}model_matrix(t, \"{formula}\")")) else {
            panic!("{formula}");
        };
        close(formula, &got.data, &case["matrix"], 0.0);
        let names: Vec<&str> = case["terms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert_eq!(got.col_names.as_ref().unwrap(), &names, "{formula}");
    }
    assert_eq!(seen, 7);
}

#[test]
fn the_result_names_the_reference_categories() {
    let data = table("warpbreaks");
    let text = |code: &str| run(&format!("{data}{code}")).unwrap().to_string();
    assert_eq!(
        text(
            "lm(\"breaks ~ wool * tension\", t, {reference: {tension: \"M\"}}).references.tension"
        ),
        "M"
    );
    assert_eq!(
        text("glm(\"breaks ~ wool * tension\", t, \"poisson\").references.tension"),
        "H"
    );
}

#[test]
fn a_design_that_cannot_be_made_says_why() {
    let t = "let t = [{y: 1.0, g: \"a\", x: 1}, {y: 2.0, g: \"b\", x: \"high\"}, {y: 4.0, g: nil, x: 3}] |> to_table()\n";
    for (code, said) in [
        ("model_matrix(t, \"g\")", "must start with '~'"),
        ("model_matrix(t, \"y ~ g\")", "must start with '~'"),
        ("model_matrix(t, \"~ y ~ g\")", "only predictors"),
        ("model_matrix(t, \"~ g\")", "missing value"),
        ("model_matrix(t, \"~ x\")", "factor(x)"),
        ("model_matrix(t, \"~ nope\")", "nope"),
        ("model_matrix(t, \"~ y\", {reference: {y: 1}})", "factor(y)"),
        ("model_matrix(t, \"~ y\", {rows: \"nope\"})", "rows"),
        ("model_matrix(t, \"~ factor(y, x)\")", "one column name"),
        ("model_matrix(t, \"~ as.factor(y)\")", "factor(column)"),
        ("lm(\"y ~ x\", t)", "\"high\""),
        ("lm(\"y ~ y2\", t, {references: 1})", "unknown option"),
        (
            "lm([1, 2, 3], [1, 2, 4], {reference: {a: 1}})",
            "lm(formula, table)",
        ),
    ] {
        let message = run(&format!("{t}{code}")).expect_err(code);
        assert!(message.contains(said), "{code}: {message}");
    }
}
