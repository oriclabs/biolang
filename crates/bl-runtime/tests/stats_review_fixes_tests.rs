//! Faults and gaps found while revising the statistics book.
//!
//! Each was something a reader following the book would hit: a concordance
//! below one half for a sensible model, a model function that refused the
//! formula the reader typed, and intervals that had to use 1.96 because the
//! language had no t quantile.

use bl_core::value::Value;

fn eval(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
    let result = bl_parser::Parser::new(tokens).parse().unwrap();
    bl_runtime::Interpreter::new().run(&result.program).unwrap()
}

fn number(code: &str) -> f64 {
    match eval(code) {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("expected a number, got {other:?}"),
    }
}

const COX: &str =
    "let fit = cox_ph([1, 2, 3, 4, 5, 6], [1, 1, 1, 1, 1, 1], [[1], [0], [1], [1], [0], [0]])\n";

#[test]
fn cox_ph_concordance_treats_tied_predictions_as_half() {
    let c = number(&format!("{COX}fit.concordance"));
    assert!((c - 10.0 / 15.0).abs() < 1e-12, "{c}");
}

#[test]
fn cox_ph_reports_standard_errors_and_hazard_ratio_intervals() {
    let se = number(&format!("{COX}fit.standard_errors[0]"));
    let beta = number(&format!("{COX}fit.coefficients[0]"));
    let lower = number(&format!("{COX}fit.hazard_ratio_lower[0]"));
    let upper = number(&format!("{COX}fit.hazard_ratio_upper[0]"));
    let z = 1.959963984540054;
    assert!((lower - (beta - z * se).exp()).abs() < 1e-6 * lower);
    assert!((upper - (beta + z * se).exp()).abs() < 1e-6 * upper);
}

const GLM_DATA: &str = "let d = table({x: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 3, 6, 8, 2], y: [0, 0, 0, 1, 0, 1, 1, 1, 1, 1, 1, 0, 1, 0]})\n";

#[test]
fn glm_accepts_a_formula_written_as_text() {
    let from_text = number(&format!(
        "{GLM_DATA}glm(\"y ~ x\", d, \"binomial\").coefficients[1]"
    ));
    let from_formula = number(&format!(
        "{GLM_DATA}glm(~y ~ x, d, \"binomial\").coefficients[1]"
    ));
    assert!((from_text - from_formula).abs() < 1e-12);
}

#[test]
fn glm_text_formula_names_a_missing_column() {
    let tokens =
        bl_lexer::Lexer::new("glm(\"y ~ z\", table({x: [1, 2], y: [0, 1]}), \"binomial\")")
            .tokenize()
            .unwrap();
    let program = bl_parser::Parser::new(tokens).parse().unwrap().program;
    let error = bl_runtime::Interpreter::new().run(&program).unwrap_err();
    assert!(error.message.contains("'z'"), "{}", error.message);
}

#[test]
fn glm_single_predictor_logistic_fit_is_at_the_maximum() {
    let b0 = number(&format!(
        "{GLM_DATA}glm(~y ~ x, d, \"binomial\").coefficients[0]"
    ));
    let b1 = number(&format!(
        "{GLM_DATA}glm(~y ~ x, d, \"binomial\").coefficients[1]"
    ));
    let x = [
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 3.0, 6.0, 8.0, 2.0,
    ];
    let y = [
        0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0,
    ];
    let score: f64 = x
        .iter()
        .zip(y)
        .map(|(xi, yi)| (yi - 1.0 / (1.0 + (-(b0 + b1 * xi)).exp())) * xi)
        .sum();
    assert!(score.abs() < 1e-8, "slope score {score}");
}

/// R: qt(0.975, 9) = 2.262157, pt(2.262157, 9) = 0.975, qt(0.975, 271) = 1.968756.
#[test]
fn t_quantile_and_probability_match_r() {
    assert!((number("qt(0.975, 9)") - 2.262157).abs() < 1e-6);
    assert!((number("qt(0.975, 271)") - 1.968756).abs() < 1e-6);
    assert!((number("pt(2.262157, 9)") - 0.975).abs() < 1e-6);
    assert!((number("pt(0, 5)") - 0.5).abs() < 1e-12);
    assert!((number("qt(0.025, 9)") + 2.262157).abs() < 1e-6);
}

#[test]
fn lm_accepts_a_formula_written_as_text() {
    let data = "let d = table({x: [1, 2, 3, 4, 5], y: [2.1, 3.9, 6.2, 7.8, 10.1]})\n";
    let from_text = number(&format!("{data}lm(\"y ~ x\", d).slope"));
    let from_formula = number(&format!("{data}lm(~y ~ x, d).slope"));
    assert!((from_text - from_formula).abs() < 1e-12);
}

fn eval_error(code: &str) -> String {
    let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
    let program = bl_parser::Parser::new(tokens).parse().unwrap().program;
    format!(
        "{:?}",
        bl_runtime::Interpreter::new().run(&program).unwrap_err()
    )
}

// Every row with x = 1 is a case, so x separates the outcomes. R fits it
// anyway, with a very large estimate and a warning that the fitted
// probabilities reached 0 or 1. glm stopped instead, calling the predictors
// collinear, when neither is a combination of the other.
const SEPARATED: &str =
    "let d = table({y: [1, 1, 1, 0, 1, 0, 1, 0], x: [1, 1, 1, 0, 0, 0, 0, 0]})\nlet fit = glm(~y ~ x, d, {family: \"binomial\"})\n";

#[test]
fn glm_fits_separated_outcomes_with_a_warning_as_r_does() {
    let warnings = eval(&format!("{SEPARATED}fit.warnings |> join(\" \")"));
    let Value::Str(warnings) = warnings else {
        panic!("{warnings:?}")
    };
    assert!(warnings.contains("separates the outcomes"), "{warnings}");
    // The intercept is the log odds among x = 0, two cases in five.
    let intercept = number(&format!("{SEPARATED}fit.coefficients[0]"));
    assert!(
        (intercept - (2.0f64 / 3.0).ln()).abs() < 1e-6,
        "{intercept}"
    );
    assert!(number(&format!("{SEPARATED}fit.coefficients[1]")) > 15.0);
}

#[test]
fn glm_still_refuses_predictors_that_are_collinear() {
    let error = eval_error(
        "let d = table({y: [1, 0, 1, 0, 1, 0], x: [1, 2, 3, 4, 5, 7], z: [2, 4, 6, 8, 10, 14]})\nglm(~y ~ x + z, d, {family: \"binomial\"})",
    );
    assert!(error.contains("collinear"), "{error}");
}
