use bio_core::stats_ops::*;

#[test]
fn test_mean() {
    assert_eq!(mean(&[1.0, 2.0, 3.0, 4.0, 5.0]), 3.0);
}

#[test]
fn test_variance() {
    let data = [1.0, 2.0, 3.0, 4.0, 5.0];
    let m = mean(&data);
    assert!((variance(&data, m) - 2.5).abs() < 1e-10);
}

#[test]
fn test_pearson_perfect() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let y = [2.0, 4.0, 6.0, 8.0, 10.0];
    assert!((pearson_correlation(&x, &y) - 1.0).abs() < 1e-10);
}

#[test]
fn test_spearman_monotonic() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let y = [1.0, 4.0, 9.0, 16.0, 25.0];
    assert!((spearman_correlation(&x, &y) - 1.0).abs() < 1e-10);
}

#[test]
fn test_descriptive() {
    let data = [1.0, 2.0, 3.0, 4.0, 5.0];
    let stats = descriptive_statistics(&data);
    assert_eq!(stats.count, 5);
    assert_eq!(stats.mean, 3.0);
    assert_eq!(stats.median, 3.0);
    assert_eq!(stats.min, 1.0);
    assert_eq!(stats.max, 5.0);
}

#[test]
fn noncentral_t_reduces_to_central_t_and_solves_power_target() {
    for t in [-2.5, -0.5, 0.0, 0.5, 2.5] {
        let central = students_t_cdf(t, 12.0);
        let noncentral = noncentral_students_t_cdf(t, 12.0, 0.0);
        assert!((central - noncentral).abs() < 1e-12);
    }

    let effect = 1.0 / 0.7;
    let n = two_sample_t_required_n(effect, 0.05, 0.8);
    assert!((n - 8.764693251026905).abs() < 1e-10);
    assert!((two_sample_t_power(n, effect, 0.05) - 0.8).abs() < 1e-12);
}

#[test]
fn tarone_adjusted_breslow_day_matches_published_counts_and_formula_invariants() {
    // The seven 2x2 tables are the prospective-study rows in the published
    // collaborative reanalysis of oral contraceptive use and breast cancer
    // (Lancet 1996; 347:1713-1727, Table 1). The paper publishes the counts,
    // not a 16-digit Tarone statistic. The numeric expectations below are
    // formula-derived regression values from those published inputs; they are
    // not claimed to be values printed by the paper. Accordingly, the test
    // checks sensible reporting precision rather than presenting sixteen
    // implementation-derived decimal places as an external oracle.
    let sex_strata = [[4.0, 5.0, 5.0, 103.0], [10.0, 3.0, 5.0, 43.0]];
    let sex = breslow_day_test(&sex_strata).unwrap();
    assert!((sex.common_odds_ratio - 23.0006).abs() < 5e-5);
    assert!((sex.tarone_statistic - 0.23557).abs() < 5e-5);
    assert!((sex.tarone_p_value - 0.62742).abs() < 5e-5);

    let trials = [
        [198.0, 728.0, 128.0, 576.0],
        [96.0, 437.0, 101.0, 342.0],
        [1105.0, 4243.0, 1645.0, 6703.0],
        [741.0, 2905.0, 594.0, 2418.0],
        [264.0, 1091.0, 907.0, 3671.0],
        [105.0, 408.0, 348.0, 1248.0],
        [138.0, 431.0, 436.0, 1576.0],
    ];
    let meta = breslow_day_test(&trials).unwrap();
    assert_eq!(meta.df, trials.len() - 1);
    assert!(meta.breslow_day_statistic + 1e-12 >= meta.tarone_statistic);
    assert!((meta.tarone_statistic - 8.7152).abs() < 5e-5);
    assert!((meta.tarone_p_value - 0.19024).abs() < 5e-5);
}

#[test]
fn test_t_test() {
    let a = [2.0, 3.0, 4.0, 5.0, 6.0];
    let b = [5.0, 6.0, 7.0, 8.0, 9.0];
    let result = t_test(&a, &b, "two_sided").unwrap();
    assert!((result.mean_a - 4.0).abs() < 1e-10);
    assert!((result.mean_b - 7.0).abs() < 1e-10);
    assert!(result.p_value < 0.05);
}

#[test]
fn test_anova() {
    let groups = vec![
        vec![1.0, 2.0, 3.0],
        vec![4.0, 5.0, 6.0],
        vec![7.0, 8.0, 9.0],
    ];
    let result = anova(&groups).unwrap();
    assert!((result.f_statistic - 27.0).abs() < 1.0);
    assert!(result.p_value < 0.01);
}

#[test]
fn welch_anova_matches_r_oneway_test() {
    let groups = vec![
        vec![1.2, 2.4, 3.1, 4.8, 5.5],
        vec![2.0, 3.3, 4.1, 6.2, 7.9, 9.1, 10.3],
        vec![0.5, 1.1, 1.8, 2.2],
    ];
    let result = welch_anova(&groups).unwrap();
    assert!((result.f_statistic - 8.238_003_24).abs() < 1e-8);
    assert!((result.df_within - 7.986_031_25).abs() < 1e-8);
    assert!((result.p_value - 0.011_448_51).abs() < 1e-8);
    assert!((result.eta_squared - 0.454_421_76).abs() < 1e-8);
    assert!((result.omega_squared - 0.355_564_48).abs() < 1e-8);
}

#[test]
fn tukey_hsd_matches_r_tukey_hsd_for_unequal_sizes() {
    let groups = vec![
        vec![1.2, 2.4, 3.1, 4.8, 5.5],
        vec![2.0, 3.3, 4.1, 6.2, 7.9, 9.1, 10.3],
        vec![0.5, 1.1, 1.8, 2.2],
    ];
    let result = tukey_hsd(&groups, 0.95).unwrap();
    assert_eq!(result.comparisons.len(), 3);
    let comparison = &result.comparisons[2];
    // BioLang reports group 2 - group 3; R's printed 3-2 row has the
    // opposite sign but identical p-value and mirrored interval.
    assert!((comparison.mean_difference - 4.728_571_428_571_429).abs() < 1e-12);
    assert!((comparison.p_value - 0.018_042_4).abs() < 2e-5);
    assert!((comparison.confidence_lower - 0.819_324_1).abs() < 2e-5);
    assert!((comparison.confidence_upper - 8.637_818_8).abs() < 2e-5);
}

#[test]
fn kruskal_wallis_applies_the_r_tie_correction() {
    let groups = vec![
        vec![1.0, 2.0, 2.0, 4.0],
        vec![2.0, 3.0, 3.0, 5.0],
        vec![1.0, 1.0, 4.0, 6.0],
    ];
    let result = kruskal_wallis_test(&groups).unwrap();
    assert!((result.tie_correction - 0.965_034_965_034_965).abs() < 1e-12);
    assert!((result.h_statistic - 0.906_702_898_550_724_6).abs() < 1e-12);
    assert!((result.p_value - 0.635_494_750_205_286_7).abs() < 1e-12);
}

#[test]
fn test_correlation_pearson() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let y = [2.0, 4.0, 6.0, 8.0, 10.0];
    let result = correlation(&x, &y, "pearson").unwrap();
    assert!((result.correlation - 1.0).abs() < 1e-6);
}

#[test]
fn test_chi_square() {
    let table = vec![vec![10.0, 20.0], vec![20.0, 10.0]];
    let result = chi_square_test(&table).unwrap();
    assert!(result.chi_square > 3.0);
}

#[test]
fn test_linear_regression() {
    let x: Vec<f64> = (1..=10).map(|i| i as f64).collect();
    let y: Vec<f64> = x.iter().map(|&xi| 2.0 * xi + 1.0).collect();
    let result = linear_regression(&x, &y).unwrap();
    assert!((result.slope - 2.0).abs() < 0.01);
    assert!((result.intercept - 1.0).abs() < 0.01);
    assert!((result.r_squared - 1.0).abs() < 0.01);
}

#[test]
fn test_mann_whitney() {
    let a = [1.0, 2.0, 3.0, 4.0, 5.0];
    let b = [6.0, 7.0, 8.0, 9.0, 10.0];
    let result = mann_whitney_test(&a, &b, "two_sided").unwrap();
    assert!((result.statistic - 0.0).abs() < 1.0);
    assert!(result.p_value < 0.05);
}

#[test]
fn test_wilcoxon() {
    let a = [1.0, 2.0, 3.0, 4.0, 5.0];
    let b = [2.0, 3.0, 4.0, 5.0, 6.0];
    let result = wilcoxon_signed_rank_test(&a, &b, "two_sided").unwrap();
    assert_eq!(result.n_pairs, 5);
    assert!((result.statistic - 0.0).abs() < 1.0);
}

#[test]
fn paired_wilcoxon_exact_uses_positive_rank_sum_and_paired_effect() {
    let a = [11.0, 8.0, 13.0, 6.0, 15.0, 4.0, 17.0, 2.0];
    let b = [10.0; 8];
    let result = paired_wilcoxon_signed_rank_test(&a, &b, "two_sided", true, false).unwrap();
    assert_eq!(result.statistic, 16.0);
    assert_eq!(result.w_negative, 20.0);
    assert!((result.rank_biserial + 1.0 / 9.0).abs() < 1e-12);
    assert!((0.0..=1.0).contains(&result.p_value));
}

#[test]
fn paired_wilcoxon_exact_refuses_ties_instead_of_silently_approximating() {
    let a = [2.0, 3.0, 4.0];
    let b = [1.0, 2.0, 3.0];
    let error = paired_wilcoxon_signed_rank_test(&a, &b, "two_sided", true, false)
        .expect_err("equal absolute differences are ties");
    assert!(error.contains("distinct"));
}

#[test]
fn test_kruskal_wallis() {
    let groups = vec![
        vec![1.0, 2.0, 3.0],
        vec![4.0, 5.0, 6.0],
        vec![7.0, 8.0, 9.0],
    ];
    let result = kruskal_wallis_test(&groups).unwrap();
    assert!(result.h_statistic > 5.0);
    assert!(result.p_value < 0.05);
}

#[test]
fn test_pca() {
    let matrix = vec![
        vec![1.0, 1.1],
        vec![2.0, 2.1],
        vec![3.0, 2.9],
        vec![4.0, 4.1],
        vec![5.0, 5.0],
        vec![6.0, 5.9],
        vec![7.0, 7.1],
        vec![8.0, 8.0],
        vec![9.0, 9.1],
        vec![10.0, 10.0],
    ];
    let result = principal_component_analysis(&matrix, 2).unwrap();
    assert!(result.explained_variance_ratio[0] > 0.90);
}

#[test]
fn test_arima() {
    let ts = vec![10.0, 12.0, 11.0, 14.0, 13.0, 16.0, 15.0, 18.0, 17.0, 20.0];
    let result = arima_forecast(&ts, 1, 1, 0).unwrap();
    assert!(!result.forecasts.is_empty());
    assert!(result.forecasts[0] > 15.0);
    assert!(result.aic.is_finite());
}

#[test]
fn test_benjamini_hochberg() {
    let p_values = [0.01, 0.04, 0.03, 0.20];
    let result = benjamini_hochberg_correction(&p_values, 0.05);
    assert!(!result.rejected.is_empty());
}

#[test]
fn test_bonferroni() {
    let p_values = [0.01, 0.04, 0.03, 0.20];
    let result = bonferroni_correction(&p_values);
    assert_eq!(result.adjusted_p_values.len(), 4);
    assert!((result.adjusted_p_values[0] - 0.04).abs() < 1e-10);
}

#[test]
fn test_kendall_tau() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let y = [1.0, 2.0, 3.0, 4.0, 5.0];
    let result = kendall_tau(&x, &y).unwrap();
    assert!((result.correlation - 1.0).abs() < 1e-10);
}

#[test]
fn test_ks_test() {
    let a = [1.0, 2.0, 3.0, 4.0, 5.0];
    let b = [1.1, 2.1, 3.1, 4.1, 5.1];
    let result = kolmogorov_smirnov(&a, &b).unwrap();
    assert!(result.statistic >= 0.0 && result.statistic <= 1.0);
}

#[test]
fn test_kaplan_meier() {
    let times = [1.0, 2.0, 3.0, 4.0, 5.0];
    let events = [true, false, true, false, true];
    let result = kaplan_meier(&times, &events).unwrap();
    assert!(!result.times.is_empty());
    assert!(result.survival[0] <= 1.0);
}

#[test]
fn test_multivariable_cox_matches_breslow_reference() {
    let times = [
        5.0, 8.0, 9.0, 12.0, 15.0, 18.0, 20.0, 23.0, 26.0, 30.0, 32.0, 35.0,
    ];
    let events = [
        true, true, false, true, true, false, true, false, true, true, false, true,
    ];
    let ages = [
        51.0, 62.0, 57.0, 70.0, 45.0, 66.0, 54.0, 73.0, 49.0, 61.0, 58.0, 68.0,
    ];
    let treatments = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0];
    let covariates = ages
        .iter()
        .zip(treatments)
        .map(|(age, treatment)| vec![*age, treatment])
        .collect::<Vec<_>>();
    let result = cox_ph(&times, &events, &covariates, CoxTies::Breslow).unwrap();

    // R survival::coxph(..., ties = "breslow") reference values.
    assert!((result.coefficients[0] - -0.1531305).abs() < 1e-6);
    assert!((result.coefficients[1] - -2.0958585).abs() < 1e-6);
    assert!(result.p_values.iter().all(|value| value.is_finite()));
}

#[test]
fn test_multiple_regression() {
    let y: Vec<f64> = (1..=10).map(|i| 2.0 * i as f64 + 1.0).collect();
    let x: Vec<Vec<f64>> = (1..=10).map(|i| vec![i as f64]).collect();
    let result = multiple_linear_regression(&y, &x).unwrap();
    assert!((result.coefficients[1] - 2.0).abs() < 0.01);
    assert!((result.r_squared - 1.0).abs() < 0.01);
}

// ── chi-square tail probabilities ────────────────────────────────────────────
//
// test_chi_square above asserts only that the statistic exceeds 3.0. It passed
// throughout the period when every p-value this module produced was wrong, which
// is the whole lesson: assert on the number you actually depend on.
//
// The values below are the standard published critical points. If gamma_cdf
// regresses, these fail.

#[test]
fn chi_square_cdf_matches_published_five_percent_points() {
    // Upper tail is 0.05 at each of these (df, chi2) pairs.
    let points = [
        (1usize, 3.841_f64),
        (2, 5.991),
        (3, 7.815),
        (5, 11.070),
        (10, 18.307),
        (30, 43.773),
    ];
    for (df, chi2) in points {
        let tail = 1.0 - chi_square_cdf(chi2, df);
        assert!(
            (tail - 0.05).abs() < 5e-4,
            "df={df} chi2={chi2}: upper tail {tail}, expected 0.05"
        );
    }
}

#[test]
fn chi_square_cdf_matches_published_one_percent_points() {
    let points = [(1usize, 6.635_f64), (3, 11.345), (10, 23.209), (30, 50.892)];
    for (df, chi2) in points {
        let tail = 1.0 - chi_square_cdf(chi2, df);
        assert!(
            (tail - 0.01).abs() < 5e-4,
            "df={df} chi2={chi2}: upper tail {tail}, expected 0.01"
        );
    }
}

#[test]
fn chi_square_cdf_small_statistics_are_not_significant() {
    // The old integer-shape branch returned 0.0 here, which reported a
    // completely unremarkable statistic as overwhelmingly significant.
    let tail = 1.0 - chi_square_cdf(2.0, 1);
    assert!(
        (tail - 0.157_299).abs() < 1e-5,
        "chi2=2 on 1 df: upper tail {tail}, expected 0.157299"
    );
}

#[test]
fn chi_square_cdf_large_statistics_are_significant() {
    // The old series branch returned 0.1139 here - a large statistic coming back
    // with a large p-value, inverting the conclusion.
    let tail = 1.0 - chi_square_cdf(20.0, 3);
    assert!(
        (tail - 0.000_170).abs() < 1e-5,
        "chi2=20 on 3 df: upper tail {tail}, expected 0.000170"
    );
}

#[test]
fn chi_square_cdf_is_monotonic_and_bounded() {
    for df in [1usize, 2, 3, 7, 30] {
        let mut previous = -1.0;
        let mut x = 0.0;
        while x < 80.0 {
            let p = chi_square_cdf(x, df);
            assert!(
                (0.0..=1.0).contains(&p),
                "df={df} x={x}: cdf {p} out of range"
            );
            assert!(p >= previous - 1e-12, "df={df} x={x}: cdf decreased");
            previous = p;
            x += 0.25;
        }
    }
}

#[test]
fn chi_square_test_reports_a_usable_p_value() {
    // A table with an obvious association must come back significant.
    let table = vec![vec![10.0, 20.0], vec![20.0, 10.0]];
    let result = chi_square_test(&table).unwrap();
    assert!(result.chi_square > 3.0);
    assert!(
        result.p_value < 0.05,
        "clear association reported p = {}",
        result.p_value
    );

    // ...and a table with none must not.
    let flat = vec![vec![25.0, 25.0], vec![25.0, 25.0]];
    let flat_result = chi_square_test(&flat).unwrap();
    assert!(
        flat_result.p_value > 0.9,
        "no association reported p = {}",
        flat_result.p_value
    );
}

// ── Fisher's exact test ──────────────────────────────────────────────────────
//
// The lower bound for cell `a` is max(0, row1 + col1 - n). The guard compared
// row1 against col1 instead, so a = 10, b = 5, c = 3, d = 12 took the
// subtracting branch with row1 + col1 = 28 and n = 30: 28 - 30 underflowed the
// unsigned type, aborting in debug and wrapping to ~1.8e19 in release.

#[test]
fn fishers_exact_matches_published_values() {
    // Fisher's tea-tasting table. R: fisher.test(matrix(c(3,1,1,3),2,2)) = 0.4857
    let p = fishers_exact_test(&[vec![3.0, 1.0], vec![1.0, 3.0]])
        .unwrap()
        .p_value;
    assert!(
        (p - 0.485_714).abs() < 1e-5,
        "tea-tasting p = {p}, expected 0.4857"
    );

    // R: fisher.test(matrix(c(1,11,9,3),2,2)) = 0.002759
    let p = fishers_exact_test(&[vec![1.0, 9.0], vec![11.0, 3.0]])
        .unwrap()
        .p_value;
    assert!((p - 0.002_759).abs() < 1e-5, "p = {p}, expected 0.002759");
}

#[test]
fn fishers_exact_survives_the_table_that_underflowed() {
    // row1 + col1 = 28, n = 30: the combination that used to abort.
    let result = fishers_exact_test(&[vec![10.0, 5.0], vec![3.0, 12.0]]).unwrap();
    assert!(
        (0.0..=1.0).contains(&result.p_value),
        "p out of range: {}",
        result.p_value
    );
}

#[test]
fn fishers_exact_p_values_stay_in_range() {
    // Sweep tables that straddle the row1 + col1 vs n boundary in both
    // directions, since that is where the bound was computed wrongly.
    for a in 0u64..8 {
        for b in 0u64..8 {
            for c in 0u64..8 {
                for d in 0u64..8 {
                    if a + b + c + d == 0 {
                        continue;
                    }
                    let p =
                        fishers_exact_test(&[vec![a as f64, b as f64], vec![c as f64, d as f64]])
                            .unwrap()
                            .p_value;
                    assert!(
                        (0.0..=1.0 + 1e-9).contains(&p) && !p.is_nan(),
                        "table ({a},{b},{c},{d}) gave p = {p}"
                    );
                }
            }
        }
    }
}

/// Six subjects, all with the event, one binary covariate. Of the fifteen
/// comparable pairs seven are concordant, two discordant and six share a
/// covariate value. A tied prediction is half right, as in R's
/// `survival::concordance`: (7 + 6/2) / 15. Counting ties as wrong gave 7/15,
/// which put a one-covariate model below 0.5 however it was coded.
#[test]
fn test_cox_concordance_counts_tied_predictions_as_half() {
    let times = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let events = [true; 6];
    let covariates = [1.0, 0.0, 1.0, 1.0, 0.0, 0.0]
        .iter()
        .map(|value| vec![*value])
        .collect::<Vec<_>>();
    let result = cox_ph(&times, &events, &covariates, CoxTies::Breslow).unwrap();
    assert!(result.coefficients[0] > 0.0);
    assert!((result.concordance - 10.0 / 15.0).abs() < 1e-12);
}

#[test]
fn test_cox_reports_standard_errors_that_match_its_p_values() {
    let times = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let events = [true; 6];
    let covariates = [1.0, 0.0, 1.0, 1.0, 0.0, 0.0]
        .iter()
        .map(|value| vec![*value])
        .collect::<Vec<_>>();
    let result = cox_ph(&times, &events, &covariates, CoxTies::Breslow).unwrap();
    let se = result.standard_errors[0];
    assert!(se.is_finite() && se > 0.0);
    let z = result.coefficients[0] / se;
    assert!((2.0 * normal_sf(z.abs()) - result.p_values[0]).abs() < 1e-12);
}

/// At the maximum-likelihood fit both score equations are zero. The earlier
/// fit stepped each coefficient separately and stopped when the steps were
/// small, which left it short of the maximum (0.931 against 0.935 on the
/// book's biopsy example).
#[test]
fn test_logistic_regression_reaches_the_maximum_likelihood_fit() {
    let x = [
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 3.0, 6.0, 8.0, 2.0,
    ];
    let y = [
        0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0,
    ];
    let result = logistic_regression(&x, &y).unwrap();
    let mut score = [0.0f64; 2];
    for (xi, yi) in x.iter().zip(y) {
        let p = 1.0 / (1.0 + (-(result.coefficients[0] + result.coefficients[1] * xi)).exp());
        score[0] += yi - p;
        score[1] += (yi - p) * xi;
    }
    assert!(score[0].abs() < 1e-8, "intercept score {}", score[0]);
    assert!(score[1].abs() < 1e-8, "slope score {}", score[1]);
    assert!(result
        .standard_errors
        .iter()
        .all(|se| se.is_finite() && *se > 0.0));
}
