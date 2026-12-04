//! Faults found by running every statistical builtin beside R 4.6.1.
//!
//! The comparison covered 360 values over about sixty calls. Most agreed to
//! one part in a million. These are the ones that did not and were wrong
//! rather than a different, documented convention. Expected numbers are R
//! output; the R call is named at each assertion.

use bl_core::value::Value;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code).tokenize().map_err(|e| e.message)?;
    let parsed = bl_parser::Parser::new(tokens).parse().map_err(|e| e.message)?;
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.message)
}

fn number(code: &str) -> f64 {
    match run(code).unwrap() {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn assert_r(label: &str, code: &str, expected: f64) {
    let actual = number(code);
    assert!(
        (actual - expected).abs() <= 1e-8 * (1.0 + expected.abs()),
        "{label}: BioLang {actual}, R {expected}"
    );
}

const COUNTS: &str = "let d = table({k: [3, 1, 2, 6, 2, 9, 0, 1, 4, 3, 7, 0, 1, 2, 5], wt: [2.62, 2.32, 3.215, 3.44, 3.46, 3.57, 3.19, 3.15, 3.44, 3.44, 4.07, 1.615, 1.835, 2.465, 3.52], hp: [110, 93, 110, 175, 105, 245, 62, 95, 123, 123, 180, 52, 65, 97, 150]})\n";

/// AIC(glm(k ~ wt + hp, poisson)). The log likelihood left out log(k!), so
/// the AIC was negative and could not be compared with any other model's.
#[test]
fn poisson_glm_aic_includes_the_factorial_term() {
    assert_r("two predictors", &format!("{COUNTS}glm(\"k ~ wt + hp\", d, \"poisson\").aic"), 50.9316333531);
    assert_r("one predictor", &format!("{COUNTS}glm(\"k ~ hp\", d, \"poisson\").aic"), 50.4834029908);
}

/// ks.test(a, b). Small samples without ties get the exact p-value; the
/// approximation in use before gave 0.0069 where the exact value is 0.0123.
#[test]
fn ks_test_is_exact_for_small_samples() {
    let small = "ks_test([5.1, 4.9, 6.2, 5.8, 6.0, 5.5, 5.3, 6.7, 4.4, 5.9], [7.0, 6.1, 7.9, 6.4, 7.2, 8.1, 6.8, 7.7, 6.0, 7.3]).p_value";
    assert_r("equal sizes", small, 0.0123406005759);
    let unequal = "ks_test([1.1, 2.3, 3.8, 4.0, 5.2, 6.9, 7.4], [3.3, 5.5, 6.1, 8.2, 9.7, 10.4, 11.0, 12.6, 13.1]).p_value";
    assert_r("unequal sizes", unequal, 0.0340909090909);
}

/// ks.test on 120 and 110 values, where R also uses the limiting distribution.
#[test]
fn ks_test_matches_r_for_large_samples() {
    let code = "let a = range(0, 120) |> map(|i| 0.05 + i * (12.0 - 0.05) / 119.0)\nlet b = range(0, 110) |> map(|i| 0.61 + i * (13.3 - 0.61) / 109.0)\nks_test(a, b)";
    assert_r("statistic", &format!("{code}.statistic"), 0.109848484848);
    let p = number(&format!("{code}.p_value"));
    assert!((p - 0.49278095135).abs() < 1e-6, "p-value: BioLang {p}, R 0.49278095135");
}

/// p.adjust(p, method) for the three methods p_adjust() did not have.
#[test]
fn p_adjust_has_hochberg_hommel_and_by() {
    let p = "[0.01, 0.04, 0.03, 0.2, 0.001, 0.5, 0.04]";
    let cases: [(&str, [f64; 7]); 3] = [
        ("hochberg", [0.06, 0.12, 0.12, 0.4, 0.007, 0.5, 0.12]),
        ("BY", [0.09075, 0.1452, 0.1452, 0.605, 0.01815, 1.0, 0.1452]),
        ("hommel", [0.06, 0.12, 0.09, 0.4, 0.007, 0.5, 0.12]),
    ];
    for (method, expected) in cases {
        for (i, value) in expected.iter().enumerate() {
            assert_r(&format!("{method} {i}"), &format!("p_adjust({p}, \"{method}\")[{i}]"), *value);
        }
    }
    let second = [0.1, 0.105, 0.9, 0.12, 0.9, 0.16, 0.18, 0.75];
    for (i, value) in second.iter().enumerate() {
        assert_r(&format!("hommel second {i}"), &format!("p_adjust([0.02, 0.021, 0.5, 0.03, 0.9, 0.04, 0.045, 0.3], \"hommel\")[{i}]"), *value);
    }
}

/// summary(coxph(...))$concordance with tied times. A subject censored at the
/// moment another has the event did outlive them, so that pair counts.
#[test]
fn cox_concordance_counts_a_subject_censored_at_an_event_time() {
    let code = "cox_ph([5, 5, 8, 8, 8, 12, 15, 15, 20, 22], [1, 1, 1, 0, 1, 1, 1, 1, 0, 1], [[51], [62], [57], [70], [45], [66], [54], [73], [49], [58]]).concordance";
    assert_r("concordance", code, 0.583333333333);
}

/// summary(survfit(Surv(t, e) ~ 1, conf.type = "plain")). The interval used
/// 1.96 where the 97.5% normal quantile is 1.959964.
#[test]
fn kaplan_meier_interval_uses_the_exact_normal_quantile() {
    let code = "let k = kaplan_meier([5, 8, 12, 15, 20, 22, 30, 31, 40, 44, 51, 60], [1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1])\n";
    for (i, value) in [0.760289779248, 0.622474781353, 0.486959559373].iter().enumerate() {
        assert_r(&format!("lower {i}"), &format!("{code}k.ci_lower[{i}]"), *value);
    }
    for (i, value) in [(2, 0.994521922109), (3, 0.927661153939), (4, 0.842797005921)] {
        assert_r(&format!("upper {i}"), &format!("{code}k.ci_upper[{i}]"), value);
    }
}

/// power.t.test(). power_analysis() used a normal approximation that asks
/// for one subject per group too few at the usual settings.
#[test]
fn power_analysis_agrees_with_power_t_test() {
    assert_r("n at 0.5", "power_analysis(0.5, 0.05, 0.8).n", 64.0);
    assert_r("n at 0.8", "power_analysis(0.8, 0.01, 0.9).n", 49.0);
    let power = number("power_analysis(0.5, 0.05, nil, 20).power");
    assert!((power - 0.337939028925).abs() < 1e-6, "power: {power}");
}

/// ks.test with repeated values, which R also computes exactly.
#[test]
fn ks_test_is_exact_when_values_repeat() {
    assert_r("ties", "ks_test([1, 2, 2, 3, 5, 6, 8], [2, 4, 6, 6, 7, 9, 10, 11]).p_value", 0.252836052836);
}

/// The statistic itself with repeated values: ks.test gives 13/28.
#[test]
fn ks_statistic_is_measured_between_runs_of_equal_values() {
    assert_r("statistic", "ks_test([1, 2, 2, 3, 5, 6, 8], [2, 4, 6, 6, 7, 9, 10, 11]).statistic", 0.464285714286);
}
