//! Faults found by running every statistical builtin beside R 4.6.1.
//!
//! The comparison covered 360 values over about sixty calls. Most agreed to
//! one part in a million. These are the ones that did not and were wrong
//! rather than a different, documented convention. Expected numbers are R
//! output; the R call is named at each assertion.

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
    assert_r(
        "two predictors",
        &format!("{COUNTS}glm(\"k ~ wt + hp\", d, \"poisson\").aic"),
        50.9316333531,
    );
    assert_r(
        "one predictor",
        &format!("{COUNTS}glm(\"k ~ hp\", d, \"poisson\").aic"),
        50.4834029908,
    );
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
    assert!(
        (p - 0.49278095135).abs() < 1e-6,
        "p-value: BioLang {p}, R 0.49278095135"
    );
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
            assert_r(
                &format!("{method} {i}"),
                &format!("p_adjust({p}, \"{method}\")[{i}]"),
                *value,
            );
        }
    }
    let second = [0.1, 0.105, 0.9, 0.12, 0.9, 0.16, 0.18, 0.75];
    for (i, value) in second.iter().enumerate() {
        assert_r(
            &format!("hommel second {i}"),
            &format!("p_adjust([0.02, 0.021, 0.5, 0.03, 0.9, 0.04, 0.045, 0.3], \"hommel\")[{i}]"),
            *value,
        );
    }
}

/// summary(coxph(...))$concordance with tied times. A subject censored at the
/// moment another has the event did outlive them, so that pair counts.
#[test]
fn cox_concordance_counts_a_subject_censored_at_an_event_time() {
    let code = "cox_ph([5, 5, 8, 8, 8, 12, 15, 15, 20, 22], [1, 1, 1, 0, 1, 1, 1, 1, 0, 1], [[51], [62], [57], [70], [45], [66], [54], [73], [49], [58]]).concordance";
    assert_r("concordance", code, 0.583333333333);
}

/// coxph(Surv(t, e) ~ x, ties = ...) of the leukaemia trial of Freireich et al.
/// (1963), in which many patients relapsed in the same week.
#[test]
fn cox_ph_treats_ties_as_r_does() {
    let trial =
        "let a = [6, 6, 6, 6, 7, 9, 10, 10, 11, 13, 16, 17, 19, 20, 22, 23, 25, 32, 32, 34, 35]\n\
                 let b = [1, 1, 2, 2, 3, 4, 4, 5, 5, 8, 8, 8, 8, 11, 11, 12, 12, 15, 17, 22, 23]\n\
                 let e = [1, 1, 1, 0, 1, 0, 1, 0, 0, 1, 1, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0]\n\
                 let x = range(0, 42) |> map(|i| if i < 21 { 1 } else { 0 }) |> collect()\n";
    for (options, coefficient, error) in [
        (", {ties: \"efron\"}", -1.57212514883, 0.412396717709),
        (", {ties: \"breslow\"}", -1.50919141259, 0.409564406367),
        ("", -1.50919141259, 0.409564406367),
    ] {
        let fit = format!("{trial}cox_ph(concat(a, b), concat(e, map(b, |t| 1)), x{options})");
        assert_r(
            "coefficient",
            &format!("{fit}.coefficients[0]"),
            coefficient,
        );
        assert_r("error", &format!("{fit}.standard_errors[0]"), error);
    }
}

/// summary(survfit(Surv(t, e) ~ 1, conf.type = "plain")). The interval used
/// 1.96 where the 97.5% normal quantile is 1.959964.
#[test]
fn kaplan_meier_interval_uses_the_exact_normal_quantile() {
    let code = "let k = kaplan_meier([5, 8, 12, 15, 20, 22, 30, 31, 40, 44, 51, 60], [1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1])\n";
    for (i, value) in [0.760289779248, 0.622474781353, 0.486959559373]
        .iter()
        .enumerate()
    {
        assert_r(
            &format!("lower {i}"),
            &format!("{code}k.ci_lower[{i}]"),
            *value,
        );
    }
    for (i, value) in [
        (2, 0.994521922109),
        (3, 0.927661153939),
        (4, 0.842797005921),
    ] {
        assert_r(
            &format!("upper {i}"),
            &format!("{code}k.ci_upper[{i}]"),
            value,
        );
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
    assert_r(
        "ties",
        "ks_test([1, 2, 2, 3, 5, 6, 8], [2, 4, 6, 6, 7, 9, 10, 11]).p_value",
        0.252836052836,
    );
}

/// The statistic itself with repeated values: ks.test gives 13/28.
#[test]
fn ks_statistic_is_measured_between_runs_of_equal_values() {
    assert_r(
        "statistic",
        "ks_test([1, 2, 2, 3, 5, 6, 8], [2, 4, 6, 6, 7, 9, 10, 11]).statistic",
        0.464285714286,
    );
}

const CARS: &str = "let x = table({wt: [2.62, 2.32, 3.215, 3.44, 3.46, 3.57, 3.19, 3.15, 3.44, 3.44, 4.07, 1.615, 1.835, 2.465, 3.52], hp: [110, 93, 110, 175, 105, 245, 62, 95, 123, 123, 180, 52, 65, 97, 150]})\nlet y = [21.0, 22.8, 21.4, 18.7, 18.1, 14.3, 24.4, 22.8, 19.2, 17.8, 16.4, 30.4, 33.9, 21.5, 45.5]\nlet m = stats_multiple_linear_diagnostics(x, y, {include_values: true})\n";

/// confint(lm(y ~ hp + wt)) and predict(..., interval = ). The intervals
/// used a normal multiplier beside t-based p-values, which made them too
/// narrow in a small sample: 16.6 to 54.2 for the intercept where R gives
/// 14.5 to 56.3 with 12 residual degrees of freedom.
#[test]
fn multiple_regression_intervals_use_the_t_distribution() {
    assert_r(
        "intercept lower",
        &format!("{CARS}m.coefficients[0].confidence_lower"),
        14.545133944,
    );
    assert_r(
        "intercept upper",
        &format!("{CARS}m.coefficients[0].confidence_upper"),
        56.275676437,
    );
    assert_r(
        "wt lower",
        &format!("{CARS}m.coefficients[2].confidence_lower"),
        -12.0117191596,
    );
    assert_r(
        "fitted",
        &format!("{CARS}m.fitted_intervals[0].fitted"),
        24.6301694113,
    );
    assert_r(
        "mean lower",
        &format!("{CARS}m.fitted_intervals[0].mean_lower"),
        19.2638726723,
    );
    assert_r(
        "mean upper",
        &format!("{CARS}m.fitted_intervals[0].mean_upper"),
        29.9964661502,
    );
    assert_r(
        "prediction lower",
        &format!("{CARS}m.fitted_intervals[0].prediction_lower"),
        6.64877007378,
    );
    assert_r(
        "prediction upper",
        &format!("{CARS}m.fitted_intervals[0].prediction_upper"),
        42.6115687487,
    );
}

/// qnorm(0.975) / sqrt(n), not 1.96 / sqrt(n).
#[test]
fn autocorrelation_threshold_uses_the_exact_normal_quantile() {
    let code = "stats_time_series_diagnostics([1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3]).approximate_acf_review_threshold";
    assert_r("threshold", code, 0.565792867038);
}

/// Resampling methods have no value to match digit for digit, but they do
/// have known answers. Of the 252 ways to split these ten values five and
/// five, 48 give a mean difference at least as large as the one observed.
#[test]
fn permutation_test_approaches_the_exact_p_value() {
    let p = number(
        "permutation_test([1, 4, 6, 9, 5], [3, 7, 8, 12, 10.5], \"mean_diff\", 40000).p_value",
    );
    let exact = 48.0 / 252.0;
    assert!(
        (p - exact).abs() < 0.012,
        "permutation p {p}, exact {exact}"
    );
}

/// The bootstrap standard error of a mean is sqrt(sum((x - mean)^2)) / n.
#[test]
fn bootstrap_standard_error_of_a_mean_approaches_theory() {
    let se = number("bootstrap([1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3], \"mean\", 40000).se");
    let theory = 0.925872336412;
    assert!(
        (se - theory).abs() < 0.03 * theory,
        "bootstrap se {se}, theory {theory}"
    );
}

const SURVIVAL: &str = "let t = [5, 8, 12, 15, 20, 22, 30, 31, 40, 44, 51, 60]\nlet e = [1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1]\n";

/// survfit(..., conf.type = "log") is R's default interval, and "log-log" the
/// other common one. Both are now available beside the plain interval.
#[test]
fn kaplan_meier_offers_the_log_and_log_log_intervals() {
    let log = format!("{SURVIVAL}let k = kaplan_meier(t, e, {{interval: \"log\"}})\n");
    assert_r("log lower 0", &format!("{log}k.ci_lower[0]"), 0.77290097369);
    assert_r(
        "log lower 6",
        &format!("{log}k.ci_lower[6]"),
        0.130582665609,
    );
    assert_r(
        "log upper 3",
        &format!("{log}k.ci_upper[3]"),
        0.997615499879,
    );
    assert_r("log upper capped", &format!("{log}k.ci_upper[1]"), 1.0);
    let loglog = format!("{SURVIVAL}let k = kaplan_meier(t, e, {{interval: \"log-log\"}})\n");
    assert_r(
        "log-log lower 0",
        &format!("{loglog}k.ci_lower[0]"),
        0.538977180571,
    );
    assert_r(
        "log-log upper 0",
        &format!("{loglog}k.ci_upper[0]"),
        0.9878255654,
    );
    assert_r(
        "log-log lower 7",
        &format!("{loglog}k.ci_lower[7]"),
        0.0108410698312,
    );
    assert_r(
        "log-log upper 7",
        &format!("{loglog}k.ci_upper[7]"),
        0.480916827773,
    );
    // The default is unchanged.
    assert_r(
        "plain",
        &format!("{SURVIVAL}kaplan_meier(t, e).ci_lower[0]"),
        0.760289779248,
    );
    assert!(run(&format!(
        "{SURVIVAL}kaplan_meier(t, e, {{interval: \"wide\"}})"
    ))
    .is_err());
}

const X30: &str = "[-0.961933, -0.292526, 0.258788, -1.152132, 0.195783, 0.030124, 0.085418, 1.116610, -1.218857, 1.267369, -0.744782, -1.131219, -0.716358, 0.252652, 0.152046, -0.307656, -0.953017, -0.648243, 1.224314, 0.199812, -0.578484, -0.942301, -0.203728, -1.666475, -0.484455, -0.741073, 1.160616, 1.012067, -0.072078, -1.136782]";
const Y30: &str = "[0.612045, 0.764013, 0.805352, 0.390863, -0.293395, 0.714553, 1.325983, 0.373235, -1.344941, 1.173972, 0.563072, -0.649829, 1.483977, -0.718798, 0.394051, -2.357698, -0.448110, 0.936392, -0.088252, -0.839223, 0.553294, -1.092131, 0.205967, -2.237206, -1.556762, -0.675873, -0.687307, 1.665763, 0.895833, -1.126177]";

/// cor.test(x, y, method = , exact = TRUE). The large-sample p-value stays
/// the default; `{exact: true}` gives what R reports for small samples.
#[test]
fn rank_correlations_offer_the_exact_p_value() {
    let u = "[1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3]";
    let w = "[2.1, 2.9, 4.0, 4.4, 6.5, 6.1, 9.2, 8.3, 10.9, 9.9, 13.2, 5.0]";
    let a = "[3.1, 1.2, 5.5, 4.0, 2.2, 6.9, 0.4]";
    let b = "[2.0, 3.3, 1.1, 2.9, 4.8, 0.2, 5.1]";
    let x9 = "[1, 2, 3, 4, 5, 6, 7, 8, 9]";
    let y9 = "[2, 1, 4, 3, 7, 5, 6, 9, 8]";
    let x10 = "[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]";
    let y10 = "[2, 1, 4, 3, 7, 5, 6, 10, 8, 9]";
    let cases = [
        ("kendall", u, w, 0.000974481087328),
        ("spearman", u, w, 0.000443302209472),
        ("kendall", a, b, 0.0107142857143),
        ("spearman", a, b, 0.00674603174603),
        ("kendall", x9, y9, 0.00588624338624),
        ("spearman", x9, y9, 0.00202821869489),
        ("kendall", x10, y10, 0.00221285273369),
        ("spearman", x10, y10, 0.000880224994754),
        ("kendall", X30, Y30, 0.0803121241534),
        ("spearman", X30, Y30, 0.0722339782749),
    ];
    for (function, x, y, expected) in cases {
        assert_r(
            &format!("{function} n={}", x.split(',').count()),
            &format!("{function}({x}, {y}, {{exact: true}}).p_value"),
            expected,
        );
    }
    // The default is unchanged, and ties are refused, not approximated.
    let default = number(&format!("spearman({u}, {w}).p_value"));
    assert!((default - 0.000259811849861).abs() < 1e-9, "{default}");
    assert!(run("kendall([1, 2, 2, 4], [3, 1, 4, 2], {exact: true})")
        .unwrap_err()
        .contains("ties"));
}

// R: t.test(a, b) is Welch's test; var.equal = TRUE asks for the pooled one.
// `ttest` follows the same default, as `pairwise_ttest` already did.
#[test]
fn ttest_defaults_to_welch_as_r_does() {
    let data = "let a = [5.1, 4.8, 6.0, 5.5, 5.2]\nlet b = [7.9, 3.1, 9.4, 6.6, 2.0, 8.8, 10.1]\n";
    let value = |expr: &str| match run_ttest_default(&format!("{data}{expr}")) {
        bl_core::value::Value::Float(v) => v,
        bl_core::value::Value::Int(v) => v as f64,
        other => panic!("{other:?}"),
    };
    assert!((value("ttest(a, b).statistic") - -1.25995632989).abs() < 1e-9);
    assert!((value("ttest(a, b).df") - 6.34699853742).abs() < 1e-8);
    assert!((value("ttest(a, b).p_value") - 0.252030993859).abs() < 1e-9);
    assert!((value("ttest(a, b, {variance: \"pooled\"}).p_value") - 0.315010434631).abs() < 1e-9);
    assert!((value("ttest(a, b, {variance: \"pooled\"}).df") - 10.0).abs() < 1e-12);
}

fn run_ttest_default(code: &str) -> bl_core::value::Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
    let parsed = bl_parser::Parser::new(tokens).parse().unwrap();
    bl_runtime::Interpreter::new().run(&parsed.program).unwrap()
}
