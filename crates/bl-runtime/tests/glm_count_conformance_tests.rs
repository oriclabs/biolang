//! Count regression against R: an offset, quasi-Poisson and negative binomial.
//!
//! Every expected number is from `fixtures/glm_count/reference.txt`, which
//! `fixtures/glm_count/make_reference.R` wrote with R 4.6.1 and MASS. None
//! was produced by BioLang. The data are 120 simulated patients: clinic
//! visits over a follow-up that differs from patient to patient, which is
//! what makes the offset matter.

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
        "{}/tests/fixtures/glm_count/{name}",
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

fn data() -> String {
    format!("let d = read_csv(\"{}\")\n", fixture("clinic_visits.csv"))
}

fn fit(options: &str) -> String {
    format!("{}glm(\"visits ~ age10 + exposed\", d, {options})", data())
}

const POISSON: &str = "{family: \"poisson\", exposure: \"years\"}";
const QUASI: &str = "{family: \"quasipoisson\", exposure: \"years\"}";
const NEGBIN: &str = "{family: \"negative_binomial\", exposure: \"years\"}";

// --- glm(visits ~ age10 + exposed + offset(log(years)), poisson) ---------------

#[test]
fn poisson_with_follow_up_time_matches_r() {
    let call = fit(POISSON);
    check_list(
        &format!("{call}.coefficients"),
        &[
            -1.26126514893977792,
            0.22909465229877984,
            0.78904709096081138,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.standard_errors"),
        &[
            0.154508103377849870,
            0.025704485388439519,
            0.086962472484158726,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.statistics"),
        &[-8.1631003252648284, 8.9126332948028661, 9.0734206195039580],
        1e-9,
    );
    check_list(
        &format!("{call}.p_values"),
        &[
            3.2653307351519880e-16,
            4.9834590076711747e-19,
            1.1533802862717331e-19,
        ],
        1e-6,
    );
    check_list(
        &format!("{call}.rate_ratios"),
        &[
            0.28329538882175587,
            1.25746105495666161,
            2.20129778994799841,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.rate_ratio_lower"),
        &[
            0.20927722576783095,
            1.19567967178165158,
            1.85633437463616624,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.rate_ratio_upper"),
        &[0.3834926472921853, 1.3224347139536146, 2.6103659051078454],
        1e-9,
    );
    check_to(
        &call,
        &[
            ("deviance", 411.80139149808656),
            ("aic", 741.10778736355496),
            ("log_likelihood", -367.55389368177748),
            ("df_residual", 117.0),
            ("dispersion", 1.0),
        ],
        1e-10,
    );
}

/// `offset` names a column already on the scale of the linear predictor, as
/// R's `offset()` takes it; `exposure` names the follow-up itself and takes
/// the log. They are the same model.
#[test]
fn an_offset_column_is_the_log_of_the_exposure() {
    let with_offset = format!(
        "{}let e = d |> mutate(\"log_years\", |r| log(r.years))\nglm(\"visits ~ age10 + exposed\", e, {{family: \"poisson\", offset: \"log_years\"}}).coefficients",
        data()
    );
    check_list(
        &with_offset,
        &[
            -1.26126514893977792,
            0.22909465229877984,
            0.78904709096081138,
        ],
        1e-9,
    );
}

/// Without the follow-up the model answers a different question, and the
/// two must not be confused for each other.
#[test]
fn leaving_the_exposure_out_changes_the_answer() {
    let Value::List(plain) = run(&format!("{}.coefficients", fit("{family: \"poisson\"}"))) else {
        panic!("not a list")
    };
    assert!((number_of(&plain[0], "intercept") + 1.26126514893977792).abs() > 0.5);
}

// --- quasipoisson: the same fit, standard errors scaled by the dispersion ------

#[test]
fn quasi_poisson_matches_r() {
    let call = fit(QUASI);
    check_list(
        &format!("{call}.coefficients"),
        &[
            -1.26126514893977792,
            0.22909465229877984,
            0.78904709096081138,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.standard_errors"),
        &[
            0.301142363871503171,
            0.050099051912152921,
            0.169493275494729867,
        ],
        1e-9,
    );
    check_list(
        &format!("{call}.statistics"),
        &[-4.1882687401562579, 4.5728340867705430, 4.6553297684387811],
        1e-9,
    );
    check_list(
        &format!("{call}.p_values"),
        &[
            5.4754475971149875e-05,
            1.2034622277240479e-05,
            8.6019406056074704e-06,
        ],
        1e-8,
    );
    check_list(
        &format!("{call}.rate_ratio_lower"),
        &[0.1560370468168942, 1.1386872971989483, 1.5736134581481434],
        1e-9,
    );
    check_list(
        &format!("{call}.rate_ratio_upper"),
        &[
            0.51434117066986451,
            1.38862382027298192,
            3.07935340469981966,
        ],
        1e-9,
    );
    check_to(&call, &[("dispersion", 3.7987541480271299)], 1e-9);
    // A quasi-likelihood has no likelihood, so no AIC: R prints NA.
    let Value::Record(record) = run(&call) else {
        panic!("not a record")
    };
    assert_eq!(record.get("aic"), Some(&Value::Nil));
}

// --- negative binomial: MASS::glm.nb, iterated until theta stops moving --------

#[test]
fn negative_binomial_matches_r() {
    let call = fit(NEGBIN);
    check_list(
        &format!("{call}.coefficients"),
        &[
            -1.11612854030459929,
            0.21361616282227769,
            0.73013379795249733,
        ],
        1e-8,
    );
    check_list(
        &format!("{call}.standard_errors"),
        &[
            0.283326218748633396,
            0.050155991301676833,
            0.175205108851898217,
        ],
        1e-8,
    );
    check_list(
        &format!("{call}.p_values"),
        &[
            8.1693771347492029e-05,
            2.0531058470957053e-05,
            3.0821679661958965e-05,
        ],
        1e-7,
    );
    check_list(
        &format!("{call}.rate_ratios"),
        &[0.3275454220293032, 1.2381473166014445, 2.0753582677854592],
        1e-8,
    );
    check_list(
        &format!("{call}.rate_ratio_lower"),
        &[
            0.18797661260500659,
            1.12222377061062750,
            1.47217087141683178,
        ],
        1e-8,
    );
    check_list(
        &format!("{call}.rate_ratio_upper"),
        &[
            0.57074123214356132,
            1.36604554078658702,
            2.92568751582501774,
        ],
        1e-8,
    );
    check_to(
        &call,
        &[
            ("theta", 1.7062253769629434),
            ("theta_se", 0.34139277561296411),
            ("log_likelihood", -295.39698121316286),
            ("aic", 598.79396242632572),
            ("deviance", 135.58987038148086),
        ],
        1e-8,
    );
}

/// `glm.nb` as it ships stops theta within about 1e-4 of the maximum, so this
/// is held only that closely: it shows the no-offset path is the same model.
#[test]
fn negative_binomial_without_an_offset_agrees_with_glm_nb() {
    let call = fit("{family: \"negative_binomial\"}");
    check_to(&call, &[("theta", 1.2570573175176118)], 1e-4);
    check_list(
        &format!("{call}.coefficients"),
        &[
            0.055298372119133063,
            0.211766134042076948,
            0.737712309621917139,
        ],
        1e-5,
    );
}

// --- what is refused -----------------------------------------------------------

fn error_of(code: &str) -> String {
    match run(&format!("try {{ {code} }} catch e {{ str(e) }}")) {
        Value::Str(message) => message.to_string(),
        other => panic!("{code}: expected an error, got {other}"),
    }
}

#[test]
fn a_misspelled_option_is_an_error_not_a_logistic_regression() {
    // {familly: "poisson"} was read as no family at all, and the default is
    // binomial: a count model silently became a logistic one.
    let message = error_of(&fit("{familly: \"poisson\"}"));
    assert!(
        message.contains("familly") && message.contains("family"),
        "{message}"
    );
}

#[test]
fn an_exposure_that_is_not_positive_is_an_error() {
    let code = format!(
        "{}let e = d |> mutate(\"years\", |r| r.years - 6.0)\nglm(\"visits ~ age10\", e, {POISSON})",
        data()
    );
    let message = error_of(&code);
    assert!(
        message.contains("exposure") && message.contains("positive"),
        "{message}"
    );
}

#[test]
fn counts_no_more_spread_than_poisson_are_sent_to_poisson() {
    // Theta has no maximum when the counts are not overdispersed: it runs
    // off to infinity, where the model is the Poisson one.
    let code = "let d = table({y: [2, 3, 2, 3, 2, 3, 2, 3, 2, 3], x: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]})\nglm(\"y ~ x\", d, {family: \"negative_binomial\"})";
    let message = error_of(code);
    assert!(message.contains("poisson"), "{message}");
}
