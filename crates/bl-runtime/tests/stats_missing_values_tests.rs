//! A missing value is not a zero.
//!
//! `lm`, `glm` and `cox_ph` read a missing or non-numeric predictor as 0.0 and
//! fitted the model anyway, so one blank cell in a column of ages became a
//! newborn and moved every coefficient, with no warning. A fit now uses the
//! complete rows, says how many it dropped, and refuses values that are
//! neither numbers nor missing. Matrix methods that have no sensible
//! complete-row rule (PCA, k-means) refuse missing values outright.

use bl_core::value::Value;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.into_info().message)?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.into_info().message)?;
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

fn number(code: &str) -> f64 {
    match run(code).unwrap() {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * (1.0 + b.abs())
}

// Row 3 has a missing x2. `FULL` is the same data without that row.
const HOLED: &str = "let d = table({y: [3.1, 4.9, 7.2, 8.8, 11.1, 13.0, 15.2, 16.8], x1: [1, 2, 3, 4, 5, 6, 7, 8], x2: [2.0, 1.0, nil, 3.0, 2.5, 4.0, 3.5, 5.0]})\n";
const FULL: &str = "let d = table({y: [3.1, 4.9, 8.8, 11.1, 13.0, 15.2, 16.8], x1: [1, 2, 4, 5, 6, 7, 8], x2: [2.0, 1.0, 3.0, 2.5, 4.0, 3.5, 5.0]})\n";

#[test]
fn lm_drops_the_incomplete_row_instead_of_reading_it_as_zero() {
    for i in 0..3 {
        let holed = number(&format!("{HOLED}lm(\"y ~ x1 + x2\", d).coefficients[{i}]"));
        let full = number(&format!("{FULL}lm(\"y ~ x1 + x2\", d).coefficients[{i}]"));
        assert!(close(holed, full), "coefficient {i}: {holed} vs {full}");
    }
    assert_eq!(
        number(&format!("{HOLED}lm(\"y ~ x1 + x2\", d).rows_dropped")),
        1.0
    );
    assert_eq!(
        number(&format!("{HOLED}lm(\"y ~ x1 + x2\", d).rows_used")),
        7.0
    );
    assert_eq!(
        number(&format!("{FULL}lm(\"y ~ x1 + x2\", d).rows_dropped")),
        0.0
    );
}

/// `~y ~ x1 + x2` stopped reading at the first `+` and then looked for a
/// variable called x2, so the formula literal only worked with one predictor.
#[test]
fn a_formula_literal_takes_more_than_one_predictor() {
    for i in 0..3 {
        let literal = number(&format!("{FULL}lm(~y ~ x1 + x2, d).coefficients[{i}]"));
        let text = number(&format!("{FULL}lm(\"y ~ x1 + x2\", d).coefficients[{i}]"));
        assert!(close(literal, text), "coefficient {i}: {literal} vs {text}");
    }
    let fit = format!("{BIN_FULL}glm(~y ~ a + b, d, \"poisson\").coefficients[2]");
    assert!(number(&fit).is_finite());
}

#[test]
fn lm_with_one_predictor_treats_missing_the_same_way() {
    let holed = number(&format!("{HOLED}lm(~y ~ x2, d).slope"));
    let full = number(&format!("{FULL}lm(~y ~ x2, d).slope"));
    assert!(close(holed, full), "{holed} vs {full}");
    assert_eq!(number(&format!("{HOLED}lm(~y ~ x2, d).rows_dropped")), 1.0);
}

#[test]
fn lm_drops_a_row_whose_response_is_missing() {
    let code = "let d = table({y: [1.0, nil, 3.1, 3.9, 5.2], x: [1, 2, 3, 4, 5]})\nlm(~y ~ x, d).rows_dropped";
    assert_eq!(number(code), 1.0);
}

#[test]
fn lm_refuses_text_in_a_numeric_column_and_names_it() {
    let error = run(
        "lm(\"y ~ x1 + x2\", table({y: [1, 2, 3, 4], x1: [1, 2, 3, 5], x2: [1, \"high\", 2, 4]}))",
    )
    .unwrap_err();
    assert!(error.contains("x2"), "{error}");
    assert!(error.contains("row 2"), "{error}");
}

const BIN_HOLED: &str = "let d = table({y: [0, 0, 1, 0, 1, 0, 1, 1, 0, 1, 1, 0, 1], a: [1, 2, 3, 4, 5, 6, 7, 8, 2, 9, 4, 6, 3], b: [0.5, 1.5, 0.2, 2.5, 1.0, 3.0, 2.0, 0.7, nil, 1.1, 2.2, 0.9, 3.0]})\n";
const BIN_FULL: &str = "let d = table({y: [0, 0, 1, 0, 1, 0, 1, 1, 1, 1, 0, 1], a: [1, 2, 3, 4, 5, 6, 7, 8, 9, 4, 6, 3], b: [0.5, 1.5, 0.2, 2.5, 1.0, 3.0, 2.0, 0.7, 1.1, 2.2, 0.9, 3.0]})\n";

#[test]
fn glm_drops_the_incomplete_row_in_every_family() {
    for family in ["binomial", "poisson"] {
        for i in 0..3 {
            let holed = number(&format!(
                "{BIN_HOLED}glm(\"y ~ a + b\", d, \"{family}\").coefficients[{i}]"
            ));
            let full = number(&format!(
                "{BIN_FULL}glm(\"y ~ a + b\", d, \"{family}\").coefficients[{i}]"
            ));
            assert!(
                close(holed, full),
                "{family} coefficient {i}: {holed} vs {full}"
            );
        }
        assert_eq!(
            number(&format!(
                "{BIN_HOLED}glm(\"y ~ a + b\", d, \"{family}\").rows_dropped"
            )),
            1.0
        );
    }
    let holed = number(&format!(
        "{BIN_HOLED}glm(~y ~ b, d, \"binomial\").coefficients[1]"
    ));
    let full = number(&format!(
        "{BIN_FULL}glm(~y ~ b, d, \"binomial\").coefficients[1]"
    ));
    assert!(close(holed, full), "one predictor: {holed} vs {full}");
}

/// Every family reports standard errors, and they are the ones its p-values
/// were computed from.
#[test]
fn glm_reports_standard_errors_in_every_family() {
    for family in ["binomial", "poisson"] {
        for i in 0..3 {
            let fit = format!("{BIN_FULL}let f = glm(\"y ~ a + b\", d, \"{family}\")\n");
            let from_se = number(&format!(
                "{fit}2.0 * (1.0 - pnorm(abs(f.coefficients[{i}] / f.standard_errors[{i}])))"
            ));
            let reported = number(&format!("{fit}f.p_values[{i}]"));
            assert!(
                (from_se - reported).abs() < 1e-6,
                "{family} {i}: {from_se} vs {reported}"
            );
        }
    }
}

#[test]
fn cox_ph_drops_the_incomplete_row() {
    let holed = "let f = cox_ph([5, 8, 12, 15, 20, 22, 30, 31, 40], [1, 1, 0, 1, 1, 0, 1, 1, 1], [[51, 0], [62, 0], [57, 1], [70, nil], [45, 1], [66, 1], [54, 0], [73, 1], [49, 0]])\n";
    let full = "let f = cox_ph([5, 8, 12, 20, 22, 30, 31, 40], [1, 1, 0, 1, 0, 1, 1, 1], [[51, 0], [62, 0], [57, 1], [45, 1], [66, 1], [54, 0], [73, 1], [49, 0]])\n";
    for i in 0..2 {
        let a = number(&format!("{holed}f.coefficients[{i}]"));
        let b = number(&format!("{full}f.coefficients[{i}]"));
        assert!(close(a, b), "coefficient {i}: {a} vs {b}");
    }
    assert_eq!(number(&format!("{holed}f.rows_dropped")), 1.0);
    assert_eq!(number(&format!("{holed}f.rows_used")), 8.0);
}

#[test]
fn pca_and_kmeans_refuse_missing_values() {
    for call in [
        "pca([[1, 2], [3, nil], [5, 6]])",
        "kmeans([[1, 2], [3, nil], [5, 6]], 2)",
    ] {
        let error = run(call).unwrap_err();
        assert!(error.contains("missing"), "{call}: {error}");
    }
}

/// The same rule outside the model fitters: these compute one number from a
/// list of measurements, and a missing measurement was counted as 0.
#[test]
fn single_cell_and_tumour_functions_refuse_missing_values() {
    let calls = [
        "spatial_moransi([1.0, nil, 3.0], table({cell: [0, 1], neighbor: [1, 2]}))",
        "spatial_neighbors(table({x: [0.0, 1.0, nil], y: [0.0, 1.0, 2.0]}))",
        "spatial_neighbors(table({x: [0.0, 1.0, 2.0], y: [0.0, nil, 2.0]}))",
        "cnv_segment([0.1, nil, 0.3, 0.2])",
        "tumor_purity([0.4, nil, 0.5])",
        "mutational_signature([1, 2, nil])",
        "log1p_transform(table({a: [1.0, nil], b: [2.0, 3.0]}))",
        "normalize_total(table({a: [1.0, nil], b: [2.0, 3.0]}))",
    ];
    for call in calls {
        match run(call) {
            Err(error) => assert!(error.contains("missing"), "{call}: {error}"),
            Ok(value) => panic!("{call} accepted a missing value and returned {value:?}"),
        }
    }
}

/// Plots and structure readers follow the same rule: a missing number is
/// not drawn as a zero bar or placed at the origin.
#[test]
fn plots_and_structure_readers_refuse_missing_values() {
    let calls = [
        "bar_chart(table({label: [\"a\", \"b\"], value: [3, nil]}), {format: \"ascii\"})",
        "bar_chart({a: 3, b: nil}, {format: \"ascii\"})",
        "quality_plot([30, nil, 35], {format: \"ascii\"})",
        "quality_plot([[30, 31], [nil, 35]], {format: \"ascii\"})",
        "secondary_structure(table({atom: [\"CA\", \"CA\", \"CA\", \"CA\"], x: [0.0, 1.0, nil, 3.0], y: [0.0, 1.0, 0.0, 1.0], z: [0.0, 0.0, 1.0, 1.0]}))",
    ];
    for call in calls {
        match run(call) {
            Err(error) => assert!(error.contains("missing"), "{call}: {error}"),
            Ok(value) => panic!("{call} accepted a missing value and returned {value:?}"),
        }
    }
}

#[test]
fn pdb_parse_names_an_atom_line_whose_coordinates_cannot_be_read() {
    let line = "ATOM      1  N   ALA A   1      11.104  xx.yyy   9.000  1.00 20.00           N";
    let error = run(&format!("pdb_parse(\"{line}\")")).unwrap_err();
    assert!(
        error.contains("line 1") && error.contains("coordinate"),
        "{error}"
    );
}
