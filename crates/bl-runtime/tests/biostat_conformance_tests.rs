//! The classical biostatistics builtins against R.
//!
//! Every expected number is from `fixtures/biostat/reference.txt`, which
//! `fixtures/biostat/make_reference.R` wrote with R 4.6.1 and the packages
//! named beside each test. None was produced by BioLang.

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
        "{}/tests/fixtures/biostat/{name}",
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

fn check(call: &str, expected: &[(&str, f64)]) {
    check_to(call, expected, 1e-10);
}

/// A list of numbers the code evaluates to, compared with R's.
fn check_list(code: &str, expected: &[f64]) {
    let Value::List(items) = run(code) else {
        panic!("{code}: not a list");
    };
    assert_eq!(items.len(), expected.len(), "{code}");
    for (i, (got, want)) in items.iter().zip(expected).enumerate() {
        close(&format!("{code}[{i}]"), number_of(got, code), *want, 1e-10);
    }
}

const CTRL: &str = "[4.17, 5.58, 5.18, 6.11, 4.50, 4.61, 5.17, 4.53, 5.33, 5.14]";
const TRT1: &str = "[4.81, 4.17, 4.41, 3.59, 5.87, 3.83, 6.03, 4.89, 4.32, 4.69]";
const TRT2: &str = "[6.31, 5.12, 5.54, 5.50, 5.37, 5.29, 4.92, 6.15, 5.80, 5.26]";

fn plant_growth() -> String {
    format!("[{CTRL}, {TRT1}, {TRT2}]")
}

// --- Repeated measures --------------------------------------------------------

#[test]
fn repeated_measures_anova_matches_r_with_sphericity_corrections() {
    // anova(lm(m ~ 1), X = ~1, idata = ..., test = "Spherical");
    // summary(aov(v ~ cond + Error(subj / cond))); mauchly.test().
    //
    // F is held to nine figures, not ten: worked in exact fractions the data
    // give 6.288307915758896, which is what BioLang returns, and R's
    // multivariate route arrives at 6.28830791835.
    let call = format!("anova_rm(read_csv(\"{}\"))", fixture("rounding_times.csv"));
    check_to(
        &call,
        &[
            ("f", 6.28830791835167),
            ("p_value", 0.00408410071404835),
            ("p_value_gg", 0.00843979903189373),
            ("p_value_hf", 0.00718882157429208),
        ],
        1e-8,
    );
    check(
        &call,
        &[
            ("df1", 2.0),
            ("df2", 42.0),
            ("ss_subjects", 4.21863636363636),
            ("ss_conditions", 0.0937121212121212),
            ("ss_error", 0.312954545454546),
            ("mauchly_w", 0.707177623462839),
            ("mauchly_p_value", 0.0312813222773883),
        ],
    );
    // R prints the two epsilons to four places.
    check_to(
        &call,
        &[("epsilon_gg", 0.7735), ("epsilon_hf", 0.8234)],
        1e-4,
    );
}

// --- Two-way ANOVA -----------------------------------------------------------

fn two_way(kind: u8, column: &str) -> String {
    format!(
        "let d = read_csv(\"{}\")\ncol(anova_two_way(col(d, \"y\"), col(d, \"a\"), col(d, \"b\"), {{type: {kind}}}).table, \"{column}\")",
        fixture("twoway_unbalanced.csv")
    )
}

#[test]
fn two_way_anova_type_1_matches_anova_lm() {
    check_list(
        &two_way(1, "sum_sq"),
        &[
            189.101823232323,
            34.0299884753576,
            160.822354958986,
            21.3153333333333,
        ],
    );
    check_list(&two_way(1, "df"), &[1.0, 2.0, 2.0, 14.0]);
}

#[test]
fn two_way_anova_type_2_matches_model_comparisons() {
    check_list(
        &two_way(2, "sum_sq"),
        &[
            169.333883136252,
            34.0299884753576,
            160.822354958986,
            21.3153333333333,
        ],
    );
}

#[test]
fn two_way_anova_type_3_matches_drop1_with_sum_contrasts() {
    // The default, as in SPSS and Prism: unbalanced cells, so the three
    // types disagree about the main effects.
    let default = format!(
        "let d = read_csv(\"{}\")\nanova_two_way(col(d, \"y\"), col(d, \"a\"), col(d, \"b\")).table",
        fixture("twoway_unbalanced.csv")
    );
    check_list(
        &format!("{default} |> col(\"sum_sq\")"),
        &[
            195.86762962963,
            29.4411767337807,
            160.822354958986,
            21.3153333333333,
        ],
    );
    check_list(
        &format!("{default} |> col(\"f\") |> take(3)"),
        &[128.646677578651, 9.66854394972937, 52.814397368697],
    );
    check_list(
        &format!("{default} |> col(\"p_value\") |> take(3)"),
        &[
            1.92181708644545e-08,
            0.00230357644330837,
            3.00639582140556e-07,
        ],
    );
}

// --- Dunn's test: dunn.test(..., altp = TRUE) -------------------------------

#[test]
fn dunn_matches_dunn_test_for_each_adjustment() {
    let z = [1.11772545437879, -1.68928960718612, -2.80701506156491];
    let p = [0.263684267891386, 0.0911639440484998, 0.0050002903702577];
    let adjusted = [
        ("none", p),
        (
            "bonferroni",
            [0.791052803674158, 0.2734918321455, 0.0150008711107731],
        ),
        (
            "holm",
            [0.263684267891386, 0.182327888097, 0.0150008711107731],
        ),
        (
            "bh",
            [0.263684267891386, 0.13674591607275, 0.0150008711107731],
        ),
    ];
    for (method, expected) in adjusted {
        let call = format!("dunn_test({}, {{method: \"{method}\"}})", plant_growth());
        check_list(&format!("{call} |> col(\"z\")"), &z);
        check_list(&format!("{call} |> col(\"p_value\")"), &p);
        check_list(&format!("{call} |> col(\"p_adjusted\")"), &expected);
    }
}

// --- Agreement ---------------------------------------------------------------

const R1: &str = r#"["a","a","b","b","c","a","b","c","c","a","b","b","a","c","c","a","a","b","c","b","a","b","c","a","b"]"#;
const R2: &str = r#"["a","b","b","b","c","a","a","c","b","a","b","c","a","c","c","a","b","b","c","b","a","b","a","a","b"]"#;
const O1: &str = "[1, 2, 3, 4, 2, 3, 1, 4, 4, 2, 3, 3, 1, 2, 4, 1, 3, 2, 4, 3]";
const O2: &str = "[1, 2, 2, 4, 3, 3, 2, 4, 3, 2, 4, 3, 1, 1, 4, 2, 3, 2, 3, 3]";

#[test]
fn cohen_kappa_matches_irr_and_vcd() {
    // irr::kappa2 for the value and its test; vcd::Kappa for the interval.
    check(
        &format!("cohen_kappa({R1}, {R2})"),
        &[
            ("kappa", 0.635922330097087),
            ("z", 4.47633750923832),
            ("p_value", 7.59344114742433e-06),
            ("se", 0.129865144384908),
            ("ci_lower", 0.381391324255575),
            ("ci_upper", 0.8904533359386),
        ],
    );
}

#[test]
fn weighted_kappa_matches_irr() {
    check(
        &format!("cohen_kappa({O1}, {O2}, {{weights: \"linear\"}})"),
        &[("kappa", 0.647577092511013), ("z", 4.2009431747544)],
    );
    check(
        &format!("cohen_kappa({O1}, {O2}, {{weights: \"quadratic\"}})"),
        &[("kappa", 0.807692307692307), ("z", 3.62892448876092)],
    );
}

#[test]
fn icc_matches_irr_for_every_form() {
    const RATINGS: &str =
        "[[9, 2, 5, 8], [6, 1, 3, 2], [8, 4, 6, 8], [7, 1, 2, 6], [10, 5, 6, 9], [6, 2, 4, 7]]";
    // (model, type, unit, value, F, df1, df2, p, lower, upper)
    let forms = [
        (
            "oneway",
            "consistency",
            "single",
            0.165741768405475,
            1.79467849223947,
            5.0,
            18.0,
            0.16476880834464,
            -0.132932324874751,
            0.722560062328121,
        ),
        (
            "oneway",
            "consistency",
            "average",
            0.442797133679269,
            1.79467849223947,
            5.0,
            18.0,
            0.16476880834464,
            -0.88444215523812,
            0.912415420340775,
        ),
        (
            "twoway",
            "consistency",
            "single",
            0.714840714840715,
            11.0272479564033,
            5.0,
            15.0,
            0.000134566516484336,
            0.342464765033925,
            0.94585825995536,
        ),
        (
            "twoway",
            "consistency",
            "average",
            0.909315542377069,
            11.0272479564033,
            5.0,
            15.0,
            0.000134566516484336,
            0.675674713816305,
            0.985891678169062,
        ),
        (
            "twoway",
            "agreement",
            "single",
            0.289763779527559,
            11.0272479564033,
            5.0,
            15.0,
            0.000134566516484336,
            0.018786513374712,
            0.761084369648953,
        ),
        (
            "twoway",
            "agreement",
            "average",
            0.620050547598989,
            11.0272479564033,
            5.0,
            15.0,
            0.000134566516484336,
            0.0394401799213911,
            0.928573183377168,
        ),
    ];
    for (model, kind, unit, value, f, df1, df2, p, lower, upper) in forms {
        check_to(
            &format!("icc({RATINGS}, {{model: \"{model}\", type: \"{kind}\", unit: \"{unit}\"}})"),
            &[
                ("icc", value),
                ("f", f),
                ("df1", df1),
                ("df2", df2),
                ("p_value", p),
                ("ci_lower", lower),
                ("ci_upper", upper),
            ],
            1e-9,
        );
    }
}

#[test]
fn bland_altman_matches_blandaltmanleh() {
    // Bland & Altman's peak-flow data. The limits are mean ± 1.96 SD, as
    // they defined them; the intervals use Student's t.
    check(
        "bland_altman([494, 395, 516, 434, 476, 557, 413, 442, 650, 433, 417, 656, 267, 478, 178, 423, 427], [512, 430, 520, 428, 500, 600, 364, 380, 658, 445, 432, 626, 260, 477, 259, 350, 451])",
        &[
            ("bias", -2.11764705882353),
            ("sd", 38.7651298736074),
            ("loa_lower", -78.097301611094),
            ("loa_upper", 73.8620074934469),
            ("bias_ci_lower", -22.0488376966452),
            ("bias_ci_upper", 17.8135435789981),
            ("loa_lower_ci_lower", -112.619136451142),
            ("loa_lower_ci_upper", -43.5754667710458),
            ("loa_upper_ci_lower", 39.3401726533987),
            ("loa_upper_ci_upper", 108.383842333495),
        ],
    );
}

// --- What a wrong call says --------------------------------------------------

#[test]
fn a_misspelled_option_is_an_error_that_names_the_choices() {
    let code = format!(
        "try {{ dunn_test({}, {{methd: \"holm\"}}) }} catch e {{ str(e) }}",
        plant_growth()
    );
    let Value::Str(message) = run(&code) else {
        panic!("no error");
    };
    assert!(
        message.contains("methd") && message.contains("method"),
        "{message}"
    );
}
