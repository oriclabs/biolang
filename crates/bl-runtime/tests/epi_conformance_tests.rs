//! The epidemiology builtins against R.
//!
//! Every expected number below was printed by R 4.6.1 (`options(digits = 15)`)
//! with the function named beside it: base `stats`, `epitools` 0.5-10.1 and
//! `survey` 4.5. None was produced by BioLang. They are held to eleven
//! significant figures, which the 1e-9 normal approximation this module first
//! carried could not meet.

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

/// `call` evaluated once, and each named field compared with R's value.
fn check(call: &str, expected: &[(&str, f64)]) {
    let Value::Record(record) = run(call) else {
        panic!("{call}: not a record");
    };
    for (field, want) in expected {
        let got = match record.get(*field) {
            Some(Value::Float(f)) => *f,
            Some(Value::Int(i)) => *i as f64,
            other => panic!("{call}.{field}: {other:?}"),
        };
        let scale = want.abs().max(f64::MIN_POSITIVE);
        assert!(
            (got - want).abs() <= 1e-11 * scale,
            "{call}.{field}: BioLang {got:e}, R {want:e}"
        );
    }
}

#[test]
fn odds_ratio_matches_epitools_wald() {
    // epitools::oddsratio.wald(matrix(c(90, 80, 10, 20), 2));
    // chisq.test(matrix(c(20, 10, 80, 90), 2), correct = FALSE)
    check(
        "odds_ratio(20, 80, 10, 90)",
        &[
            ("odds_ratio", 2.25),
            ("ci_lower", 0.994294892281507),
            ("ci_upper", 5.091547828817265),
            ("p_value", 0.0516268153472681),
            ("chi2", 3.9215686274509807),
            ("chi2_p_value", 0.0476703806561615),
        ],
    );
    check(
        "odds_ratio(20, 80, 10, 90, 0.99)",
        &[
            ("ci_lower", 0.7692555933788372),
            ("ci_upper", 6.5810376207519603),
        ],
    );
}

#[test]
fn a_very_small_p_value_keeps_its_digits() {
    // 2 * pnorm(-abs(log(25) / sqrt(1/500 + 1/100 + 1/100 + 1/500)))
    check(
        "odds_ratio(500, 100, 100, 500)",
        &[
            ("ci_lower", 18.4532316073125),
            ("ci_upper", 33.8694063619907),
            ("p_value", 6.88027597029204e-96),
            ("chi2_p_value", 5.31824495389736e-118),
        ],
    );
}

#[test]
fn risk_ratio_matches_epitools_wald() {
    // epitools::riskratio.wald(matrix(c(90, 80, 10, 20), 2))
    check(
        "risk_ratio(20, 80, 10, 90)",
        &[
            ("risk_ratio", 2.0),
            ("ci_lower", 0.986563206731782),
            ("ci_upper", 4.054479198804627),
        ],
    );
}

#[test]
fn risk_difference_matches_prop_test() {
    // prop.test(c(20, 10), c(100, 100), correct = FALSE)$conf.int
    check(
        "attributable_risk(20, 80, 10, 90)",
        &[
            ("risk_diff", 0.1),
            ("ci_lower", 0.00200180077299732),
            ("ci_upper", 0.19799819922700268),
        ],
    );
}

#[test]
fn mantel_haenszel_matches_mantelhaen_test() {
    // mantelhaen.test(array(c(10,15,20,40, 8,20,12,30, 25,10,30,35), c(2,2,3)))
    // and the same with correct = FALSE.
    check(
        "mantel_haenszel([[10, 20, 15, 40], [8, 12, 20, 30], [25, 30, 10, 35]])",
        &[
            ("mh_or", 1.695569620253164),
            ("ci_lower", 0.986010772488902),
            ("ci_upper", 2.915745362363998),
            ("cmh_chi2", 3.118389639151935),
            ("p_value", 0.077413252972613),
            ("cmh_chi2_uncorrected", 3.6225077155931298),
            ("p_value_uncorrected", 0.0570028899970594),
        ],
    );
    // A stratum with an empty cell.
    check(
        "mantel_haenszel([[0, 5, 3, 9], [8, 12, 20, 30], [25, 30, 10, 35]])",
        &[
            ("mh_or", 1.665804597701150),
            ("ci_lower", 0.881654607582836),
            ("ci_upper", 3.147383265346992),
            ("cmh_chi2", 1.964457273104902),
            ("p_value", 0.161037422282950),
        ],
    );
}

#[test]
fn diagnostic_accuracy_intervals_are_wilson() {
    // prop.test(k, n, correct = FALSE)$conf.int for 90/100, 170/200, 90/120,
    // 170/180 and 260/300.
    check(
        "diagnostic_accuracy(90, 30, 10, 170)",
        &[
            ("sensitivity", 0.9),
            ("sensitivity_ci_lower", 0.825634338495087),
            ("sensitivity_ci_upper", 0.944770862939325),
            ("specificity", 0.85),
            ("specificity_ci_lower", 0.793944207158333),
            ("specificity_ci_upper", 0.892864064377580),
            ("ppv_ci_lower", 0.665588633358744),
            ("ppv_ci_upper", 0.818901783431904),
            ("npv_ci_lower", 0.900768386582544),
            ("npv_ci_upper", 0.969546726376022),
            ("accuracy_ci_lower", 0.823528237936112),
            ("accuracy_ci_upper", 0.900533583165888),
        ],
    );
}

#[test]
fn incidence_rate_interval_is_exact_poisson() {
    // poisson.test(12, 3500)$conf.int * 1000; poisson.test(0, 3500)
    check(
        "incidence_rate(12, 3500, 1000)",
        &[
            ("rate", 3.4285714285714284),
            ("ci_lower", 1.77159288820635),
            ("ci_upper", 5.98902429947913),
        ],
    );
    check(
        "incidence_rate(0, 3500, 1000)",
        &[("ci_lower", 0.0), ("ci_upper", 1.05396555831827)],
    );
}

#[test]
fn prevalence_interval_is_wilson() {
    // prop.test(37, 500, correct = FALSE)$conf.int; prop.test(0, 50, ...)
    check(
        "prevalence(37, 500)",
        &[
            ("prevalence", 0.074),
            ("ci_lower", 0.054161184751012),
            ("ci_upper", 0.100334753322231),
        ],
    );
    check(
        "prevalence(0, 50)",
        &[("ci_lower", 0.0), ("ci_upper", 0.0713475991333587)],
    );
}

#[test]
fn age_standardised_rate_matches_epitools() {
    // epitools::ageadjust.direct(count, pop, stdpop = c(30000, 28000, 22000, 10000)) * 1e5
    check(
        "age_standardize([5, 20, 60, 120], [20000, 18000, 12000, 6000], [30000, 28000, 22000, 10000])",
        &[
            ("crude_rate", 366.071428571429),
            ("adj_rate", 387.345679012346),
            ("ci_lower", 336.058057662654),
            ("ci_upper", 444.409940246319),
        ],
    );
    // Sparse strata, two of them empty.
    check(
        "age_standardize([0, 2, 0, 7], [2000, 1800, 1200, 600], [30000, 28000, 22000, 10000])",
        &[
            ("crude_rate", 160.7142857142857),
            ("adj_rate", 164.1975308641975),
            ("ci_lower", 75.0537612025821),
            ("ci_upper", 315.4685017807939),
        ],
    );
}

#[test]
fn weighted_estimates_match_the_survey_package() {
    // svymean over svydesign(ids = ~1, weights = ~w, data = d), with confint().
    const W: &str = "[100, 250, 80, 400, 150, 90, 300, 60]";
    check(
        &format!("survey_mean([12.0, 15.5, 9.0, 20.0, 17.5, 11.0, 14.0, 8.5], {W})"),
        &[
            ("estimate", 15.46853146853147),
            ("se", 1.54970622547045),
            ("ci_lower", 12.43116307999187),
            ("ci_upper", 18.50589985707107),
        ],
    );
    // R's upper limit is 1.0447; a proportion is reported no higher than 1.
    check(
        &format!("survey_prop([1, 0, 0, 1, 1, 0, 1, 0], {W})"),
        &[
            ("estimate", 0.664335664335664),
            ("se", 0.194086348283081),
            ("ci_lower", 0.283933411809929),
            ("ci_upper", 1.0),
        ],
    );
}

#[test]
fn table1_matches_r_on_a_three_arm_cohort() {
    // fixtures/epi/table1_cohort.csv: 60 people, 3 arms, two ages missing.
    // R: aggregate(age ~ arm, d, mean/sd); summary(aov(age ~ arm, d));
    //    chisq.test(table(d$sex, d$arm), correct = FALSE), and for smoker.
    let path = format!(
        "{}/tests/fixtures/epi/table1_cohort.csv",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    );
    let Value::Table(table) = run(&format!("table1(read_csv(\"{path}\"), \"arm\")")) else {
        panic!("not a table");
    };
    let rows: Vec<Vec<String>> = table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Value::Str(s) => s.to_string(),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect();
    assert_eq!(
        table.columns,
        ["Variable", "Overall", "A", "B", "C", "p_value"]
    );
    assert_eq!(rows[0], ["n", "60", "20", "20", "20", ""]);
    assert_eq!(
        rows[1],
        [
            "age (mean ± SD)",
            "54.85 ± 9.99",
            "51.46 ± 10.79",
            "52.82 ± 9.12",
            "59.99 ± 8.18",
            "0.0135"
        ]
    );
    assert_eq!(
        rows[2],
        [
            "sex: F (%)",
            "31 (51.7%)",
            "10 (50.0%)",
            "13 (65.0%)",
            "8 (40.0%)",
            "0.2814"
        ]
    );
    assert_eq!(rows[4][0], "smoker: current (%)");
    assert_eq!(rows[4][5], "0.4232");
}
