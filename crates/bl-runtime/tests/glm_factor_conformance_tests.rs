//! Logistic regression with categorical predictors, against R.
//!
//! Every expected number is from `fixtures/glm_factor/reference.txt`, which
//! `fixtures/glm_factor/make_reference.R` wrote with R 4.6.1. None was
//! produced by BioLang. The data are 400 simulated people in an outbreak:
//! sex and region as text, education coded 1 to 3 with value labels as an
//! SPSS file has it, a few blanks, and two ages of 999 meaning not recorded.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => value,
        Err(error) => panic!("{code}\n{error}"),
    }
}

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/glm_factor/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn close(what: &str, got: f64, want: f64, tolerance: f64) {
    let scale = want.abs().max(f64::MIN_POSITIVE);
    assert!(
        (got - want).abs() <= tolerance * scale,
        "{what}: BioLang {got:e}, R {want:e}"
    );
}

fn number_of(value: &Value, what: &str) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        other => panic!("{what}: not a number: {other}"),
    }
}

/// `call` evaluated once, and each named field compared with R's value.
fn check_to(call: &str, expected: &[(&str, f64)], tolerance: f64) {
    let Value::Record(record) = run(call) else {
        panic!("{call}: not a record");
    };
    for (field, want) in expected {
        let got = record
            .get(*field)
            .unwrap_or_else(|| panic!("{call}: no field {field}"));
        close(
            &format!("{call}.{field}"),
            number_of(got, field),
            *want,
            tolerance,
        );
    }
}

/// A list of numbers the code evaluates to, compared with R's.
fn check_list(code: &str, expected: &[f64], tolerance: f64) {
    let Value::List(items) = run(code) else {
        panic!("{code}: not a list");
    };
    assert_eq!(items.len(), expected.len(), "{code}");
    for (i, (got, want)) in items.iter().zip(expected).enumerate() {
        close(
            &format!("{code}[{i}]"),
            number_of(got, code),
            *want,
            tolerance,
        );
    }
}

/// The data as an analyst would prepare it: 999 declared missing, and the
/// education codes declared categories with their labels.
fn data() -> String {
    format!(
        "let d = read_csv(\"{}\")\n\
         let d = set_missing(d, \"age\", [999])\n\
         let d = set_measure(d, \"edu\", \"nominal\")\n\
         let d = set_value_labels(d, \"edu\", {{\"1\": \"primary\", \"2\": \"secondary\", \"3\": \"tertiary\"}})\n",
        fixture("outbreak.csv")
    )
}

fn logit(options: &str) -> String {
    format!(
        "{}glm(\"ill ~ age + sex + region + edu\", d, {options})",
        data()
    )
}

fn strings(code: &str) -> Vec<String> {
    let Value::List(items) = run(code) else {
        panic!("{code}: not a list")
    };
    items.iter().map(|item| item.to_string()).collect()
}

fn error_of(code: &str) -> String {
    match run(&format!("try {{ {code} }} catch e {{ str(e) }}")) {
        Value::Str(message) => message.to_string(),
        other => panic!("{code}: expected an error, got {other}"),
    }
}

const TERMS: [&str; 7] = [
    "(Intercept)",
    "age",
    "sexmale",
    "regionsouth",
    "regionwest",
    "edusecondary",
    "edutertiary",
];

// --- glm(ill ~ age + sex + region + edu, binomial) ----------------------------

#[test]
fn logistic_regression_with_categories_matches_r() {
    let call = logit("\"binomial\"");
    assert_eq!(strings(&format!("{call}.terms")), TERMS);
    check_list(
        &format!("{call}.coefficients"),
        &[
            -2.172885336178444149,
            0.032770286332542933,
            0.662391614047708410,
            0.337367085769099073,
            -0.683790307181645796,
            -0.315756269733462935,
            -0.593745919782415865,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.standard_errors"),
        &[
            0.4296587935969127803,
            0.0065220105235713642,
            0.2260130416510557905,
            0.2475015011222316541,
            0.3110006514111873233,
            0.2656869777472478655,
            0.2765424505624721752,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.statistics"),
        &[
            -5.0572346442348177,
            5.0245681472158026,
            2.9307672212578892,
            1.3630910691021878,
            -2.1986780544635494,
            -1.1884521868958393,
            -2.1470335515389021,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.p_values"),
        &[
            4.2537972024346591e-07,
            5.0456661595422468e-07,
            3.3812604432923495e-03,
            1.7285381108416720e-01,
            2.7900822476466997e-02,
            2.3465530641675489e-01,
            3.1790610620920041e-02,
        ],
        1e-8,
    );
    check_list(
        &format!("{call}.odds_ratios"),
        &[
            0.11384865091895868,
            1.03331314582373435,
            1.93942514867199267,
            1.40125334950277236,
            0.50470039288602531,
            0.72923716567817909,
            0.55225470347777539,
        ],
        1e-9,
    );
    // Wald intervals: R's confint.default, and what SPSS prints for Exp(B).
    check_list(
        &format!("{call}.odds_ratio_lower"),
        &[
            0.049045781670555622,
            1.020188465778741005,
            1.245346983104315353,
            0.862666640337546364,
            0.274352807262625786,
            0.433227113353153503,
            0.321178202125302070,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.odds_ratio_upper"),
        &[
            0.26427380448598881,
            1.04660667430415066,
            3.02033887609804585,
            2.27609467861705106,
            0.92844862467717959,
            1.22750129762272686,
            0.94958267869729529,
        ],
        1e-9,
    );
    check_to(
        &call,
        &[
            ("deviance", 472.58438142993305),
            ("null_deviance", 525.39366777899829),
            ("aic", 486.58438142993305),
            ("log_likelihood", -236.29219071496652),
            ("df_residual", 386.0),
            // Three blank ages, two of 999 and two blank regions.
            ("rows_used", 393.0),
            ("rows_dropped", 7.0),
        ],
        1e-10,
    );
}

#[test]
fn the_reference_category_can_be_chosen() {
    let call = logit("{family: \"binomial\", reference: {region: \"west\"}}");
    assert_eq!(
        strings(&format!("{call}.terms")),
        [
            "(Intercept)",
            "age",
            "sexmale",
            "regionnorth",
            "regionsouth",
            "edusecondary",
            "edutertiary"
        ]
    );
    check_list(
        &format!("{call}.coefficients"),
        &[
            -2.856675643360090611,
            0.032770286332542954,
            0.662391614047708632,
            0.683790307181644352,
            1.021157392950742704,
            -0.315756269733463102,
            -0.593745919782416087,
        ],
        1e-9,
    );
}

#[test]
fn the_interval_follows_conf_level() {
    check_list(
        &format!(
            "{}.odds_ratio_lower",
            logit("{family: \"binomial\", conf_level: 0.9}")
        ),
        &[
            0.056156594453407351,
            1.022287265172699522,
            1.337274039050537988,
            0.932639392531811273,
            0.302600793112090927,
            0.471058749727924053,
            0.350421777098930631,
        ],
        1e-9,
    );
}

#[test]
fn categories_work_in_count_models_too() {
    let call = format!(
        "{}glm(\"visits ~ sex + region\", d, {{family: \"poisson\", exposure: \"years\"}})",
        data()
    );
    assert_eq!(
        strings(&format!("{call}.terms")),
        ["(Intercept)", "sexmale", "regionsouth", "regionwest"]
    );
    check_list(
        &format!("{call}.coefficients"),
        &[
            -0.71622470984475861,
            0.58095233309591576,
            0.40315224832321717,
            -0.21335270558183844,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.standard_errors"),
        &[
            0.082373963587811641,
            0.080602693173528139,
            0.083718190091024963,
            0.116006191219974339,
        ],
        1e-9,
    );
    check_to(
        &call,
        &[("null_deviance", 522.39751350759889), ("rows_used", 398.0)],
        1e-10,
    );
}

/// One numeric predictor took a separate route before, through bio-core's
/// two-parameter fit; it now goes through the same fit as the rest.
#[test]
fn one_numeric_predictor_matches_r() {
    let call = format!("{}glm(\"ill ~ age\", d, \"binomial\")", data());
    check_list(
        &format!("{call}.coefficients"),
        &[-2.088221756459873735, 0.032692644446867633],
        1e-9,
    );
    check_list(
        &format!("{call}.standard_errors"),
        &[0.3381840096178677091, 0.0062629517277919718],
        1e-9,
    );
    check_to(&call, &[("aic", 502.99281050225727)], 1e-10);
}

/// An age of 999 declared missing was fitted as a 999-year-old in lm and
/// the other numeric models, which read only nil as missing.
#[test]
fn declared_missing_codes_are_left_out_of_linear_models() {
    let call = format!("{}lm(\"ill ~ age\", d)", data());
    check_to(&call, &[("rows_used", 395.0), ("rows_dropped", 5.0)], 0.0);
}

// --- what is refused or flagged ------------------------------------------------

#[test]
fn a_reference_that_is_not_a_category_lists_the_categories() {
    let message = error_of(&logit(
        "{family: \"binomial\", reference: {region: \"east\"}}",
    ));
    assert!(
        message.contains("east") && message.contains("north, south, west"),
        "{message}"
    );
}

#[test]
fn a_numeric_predictor_has_no_reference() {
    let message = error_of(&logit("{family: \"binomial\", reference: {age: 40}}"));
    assert!(
        message.contains("age") && message.contains("set_measure"),
        "{message}"
    );
}

#[test]
fn a_text_outcome_asks_for_codes() {
    let message = error_of(&format!("{}glm(\"sex ~ age\", d, \"binomial\")", data()));
    assert!(
        message.contains("outcome") && message.contains("0 and 1"),
        "{message}"
    );
}

#[test]
fn an_outcome_that_is_not_yes_or_no_is_refused() {
    let message = error_of(&format!("{}glm(\"visits ~ age\", d, \"binomial\")", data()));
    assert!(message.contains("0 (no) and 1 (yes)"), "{message}");
}

#[test]
fn a_category_with_no_comparison_is_refused() {
    let message = error_of(
        "glm(\"y ~ g\", table({y: [0, 1, 0, 1], g: [\"a\", \"a\", \"a\", \"a\"]}), \"binomial\")",
    );
    assert!(message.contains("only one category"), "{message}");
}

#[test]
fn complete_separation_is_flagged() {
    // x above 3 always means y = 1: the odds ratio is infinite, and the
    // finite number a fit stops at is meaningless.
    let code = "glm(\"y ~ x\", table({y: [0, 0, 0, 1, 1, 1], x: [1, 2, 3, 4, 5, 6]}), \"binomial\").warnings";
    let warnings = strings(code);
    assert!(
        warnings.iter().any(|w| w.contains("separates")),
        "{warnings:?}"
    );
}

#[test]
fn an_ordinary_fit_has_no_warnings() {
    assert!(strings(&format!("{}.warnings", logit("\"binomial\""))).is_empty());
}
