//! Engine fixes for 1.10, statistics: answers checked against R 4.5.2 (base
//! and stats; ggplot2 4.0.3 for the histogram bins). Each test names the R
//! call that gives its numbers.

use bl_core::error::BioLangError;
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    Interpreter::new().run(&parsed.program)
}

fn value(code: &str) -> Value {
    run(code).unwrap_or_else(|error| panic!("`{code}` failed: {error}"))
}

fn error(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value} where an error was expected"),
        Err(error) => error.into_info().message,
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn float(code: &str) -> f64 {
    number(&value(code))
}

fn floats(code: &str) -> Vec<f64> {
    match value(code) {
        Value::List(items) => items.iter().map(number).collect(),
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn rows(code: &str) -> Vec<Vec<f64>> {
    match value(code) {
        Value::List(items) => items
            .iter()
            .map(|row| match row {
                Value::List(cells) => cells.iter().map(number).collect(),
                other => panic!("expected a row, got {other:?}"),
            })
            .collect(),
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn keys(code: &str) -> Vec<String> {
    match value(code) {
        Value::Record(fields) | Value::Map(fields) => {
            let mut keys: Vec<String> = fields.keys().cloned().collect();
            keys.sort();
            keys
        }
        other => panic!("`{code}` gave {other:?}"),
    }
}

/// Relative closeness for numbers of any size.
fn near(found: f64, expected: f64, relative: f64) {
    assert!(
        ((found - expected) / expected).abs() < relative,
        "found {found:e}, expected {expected:e}"
    );
}

fn all_near(found: &[f64], expected: &[f64], relative: f64) {
    assert_eq!(found.len(), expected.len(), "{found:?} vs {expected:?}");
    for (f, e) in found.iter().zip(expected) {
        if *e == 0.0 {
            assert!(f.abs() < 1e-12, "found {f}, expected 0");
        } else {
            near(*f, *e, relative);
        }
    }
}

// ── 1. genomic_inflation ─────────────────────────────────────────────

#[test]
fn genomic_inflation_uses_the_two_sided_chi_square() {
    // R: median(qchisq(1 - p, 1)) / qchisq(0.5, 1)
    near(float("genomic_inflation([0.5])"), 1.0, 1e-12);
    near(
        float("genomic_inflation([0.01, 0.2, 0.5, 0.7, 0.9])"),
        1.0,
        1e-12,
    );
    near(
        float("genomic_inflation([0.01, 0.2, 0.5, 0.7, 0.9])"),
        float("lambda_gc([0.01, 0.2, 0.5, 0.7, 0.9])"),
        1e-15,
    );
}

// ── 2-4. normalize_counts and quantile_norm ──────────────────────────

#[test]
fn rpkm_divides_by_length_and_library_size() {
    // R: t(apply(m, 1, function(r) r / (len / 1e3) / (sum(r) / 1e6)))
    let found =
        rows("normalize_counts([[1, 2, 3], [4, 5, 6]], \"rpkm\", {lengths: [1000, 2000, 500]})");
    all_near(
        &found[0],
        &[166666.66666666666, 166666.66666666666, 1e6],
        1e-12,
    );
    all_near(
        &found[1],
        &[266666.66666666669, 166666.66666666666, 8e5],
        1e-12,
    );
    let message = error("normalize_counts([[1, 2, 3]], \"rpkm\")");
    assert!(message.contains("lengths"), "{message}");
}

#[test]
fn zscore_works_on_a_matrix_one_sample_row_at_a_time() {
    // R: t(scale(t(m))): each row (sample) to mean 0 and SD 1.
    let found = rows("normalize_counts(matrix([[1, 2, 3], [4, 6, 8]]), \"zscore\")");
    all_near(&found[0], &[-1.0, 0.0, 1.0], 1e-12);
    all_near(&found[1], &[-1.0, 0.0, 1.0], 1e-12);
    assert_eq!(
        rows("normalize_counts(matrix([[1, 2, 3], [4, 6, 8]]), \"cpm\")"),
        rows("normalize_counts([[1, 2, 3], [4, 6, 8]], \"cpm\")")
    );
}

#[test]
fn quantile_norm_gives_each_sample_column_the_mean_distribution() {
    // Genes in rows, samples in columns. R, by hand:
    //   target <- rowMeans(apply(x, 2, sort))
    //   apply(x, 2, function(col) sapply(col, function(v) mean(target[sort(col) == v])))
    let expected = [
        [5.666666666666667, 5.166666666666667, 2.0],
        [2.0, 2.0, 3.0],
        [3.0, 5.166666666666667, 4.666666666666667],
        [4.666666666666667, 3.0, 5.666666666666667],
    ];
    let data = "[[5, 4, 3], [2, 1, 4], [3, 4, 6], [4, 2, 8]]";
    for code in [
        format!("quantile_norm({data})"),
        format!("quantile_norm(matrix({data}))"),
    ] {
        let found = rows(&code);
        for (row, want) in found.iter().zip(&expected) {
            all_near(row, want, 1e-12);
        }
    }
    // normalize_counts has a sample in each row, so the same data turned
    // round gives the same answer turned round.
    let turned = rows("normalize_counts([[5, 2, 3, 4], [4, 1, 4, 2], [3, 4, 6, 8]], \"quantile\")");
    for (sample, row) in turned.iter().enumerate() {
        let want: Vec<f64> = expected.iter().map(|gene| gene[sample]).collect();
        all_near(row, &want, 1e-12);
    }
}

// ── 5. normalize_sparse(..., "scale") ────────────────────────────────

#[test]
fn sparse_scale_is_a_z_score_with_the_sample_sd() {
    // R: scale(c(4, 8, 0, 0)): mean 3, sample SD sqrt(44 / 3).
    let found = floats(
        "let sm = normalize_sparse(sparse_matrix([[4, 8, 0, 0]]), \"scale\")\n[0, 1, 2, 3] |> map(|j| sparse_get(sm, 0, j))",
    );
    let sd = (44.0f64 / 3.0).sqrt();
    all_near(&found, &[1.0 / sd, 5.0 / sd, -3.0 / sd, -3.0 / sd], 1e-12);
}

// ── 6. tukey_hsd in the tail ─────────────────────────────────────────

#[test]
fn tukey_hsd_p_values_keep_their_digits_in_the_tail() {
    // R: TukeyHSD(aov(y ~ g)) for these three groups gives p adj
    // 2.6670e-07, 0.022258 and 8.4501e-06. R's ptukey returns one minus its
    // lower tail, so its small values are good to about 2e-4; the numbers
    // below are R integrate() of the defining integral (see bio-core's
    // studentized_range_tests), which agree with ptukey where it is exact.
    let code = "tukey_hsd([[1, 2, 3, 2, 1.5], [6, 7, 6.5, 7.5, 6], [3, 4, 3.5, 2.5, 3]])";
    let p = floats(&format!("{code}.comparisons |> map(|c| c.p_value)"));
    near(p[0], 2.6665404346498427e-07, 1e-6);
    near(p[1], 0.022257769184473815, 1e-6);
    near(p[2], 8.4500624833142621e-06, 1e-6);
    // The interval: diff -/+ qtukey(0.95, 3, 12) * se, as R's lwr and upr.
    let lower = floats(&format!(
        "{code}.comparisons |> map(|c| c.confidence_lower)"
    ));
    let upper = floats(&format!(
        "{code}.comparisons |> map(|c| c.confidence_upper)"
    ));
    near(lower[0], -5.8107202111712564, 1e-7);
    near(upper[0], -3.58927978882874221, 1e-7);
    near(upper[1], -0.18927978882874319, 1e-6);
    // A comparison past the old p = 0 floor.
    let tiny = float(
        "tukey_hsd([[1, 1.1, 0.9, 1.05, 0.95], [9, 9.1, 8.9, 9.05, 8.95], [5, 5.1, 4.9, 5.05, 4.95]]).comparisons[0].p_value",
    );
    assert!(tiny > 0.0 && tiny < 1e-12, "{tiny}");
}

// ── 7. kruskal_wallis effect size ────────────────────────────────────

#[test]
fn kruskal_epsilon_squared_is_h_over_n_minus_one() {
    // R: kruskal.test(list(c(1,4), c(2,5), c(3,6)))$statistic is 1.142857;
    // epsilon^2 = H / (n - 1) = 0.228571 (Tomczak & Tomczak 2014). The old
    // (H - k + 1) / (n - k) is -0.285714, kept as eta_squared_h.
    let code = "kruskal_wallis([[1, 4], [2, 5], [3, 6]])";
    near(
        float(&format!("{code}.epsilon_squared")),
        0.22857142857142848,
        1e-12,
    );
    near(
        float(&format!("{code}.effect_size")),
        0.22857142857142848,
        1e-12,
    );
    near(
        float(&format!("{code}.eta_squared_h")),
        -0.28571428571428586,
        1e-12,
    );
}

// ── 8. spearman and kendall p-values ─────────────────────────────────

#[test]
fn spearman_is_exact_for_small_samples_without_ties() {
    // R: cor.test(1:5, 1:5, method = "spearman")$p.value = 2 / 120.
    let code = "spearman([1, 2, 3, 4, 5], [1, 2, 3, 4, 5])";
    near(
        float(&format!("{code}.p_value")),
        0.016666666666666666,
        1e-12,
    );
    assert_eq!(
        format!("{}", value(&format!("{code}.p_value_method"))),
        "exact"
    );
    // cor.test(x, y, method = "spearman", alternative = ...)
    let x = "[1, 2, 3, 4, 5, 6, 7]";
    let y = "[2, 1, 4, 3, 7, 5, 6]";
    near(
        float(&format!("spearman({x}, {y}).p_value")),
        0.034126984126984124,
        1e-12,
    );
    near(
        float(&format!(
            "spearman({x}, {y}, {{alternative: \"greater\"}}).p_value"
        )),
        0.017063492063492062,
        1e-12,
    );
    near(
        float(&format!(
            "spearman({x}, {y}, {{alternative: \"less\"}}).p_value"
        )),
        0.98809523809523814,
        1e-12,
    );
    near(
        float("spearman([1, 2, 3, 4, 5], [5, 4, 3, 2, 1], {alternative: \"less\"}).p_value"),
        0.0083333333333333332,
        1e-12,
    );
    // {exact: false} keeps the t approximation; with ties it is used anyway.
    assert_eq!(
        format!(
            "{}",
            value(&format!(
                "spearman({x}, {y}, {{exact: false}}).p_value_method"
            ))
        ),
        "large_sample"
    );
    assert_eq!(
        format!(
            "{}",
            value("spearman([1, 2, 2, 4, 5], [1, 2, 3, 4, 5]).p_value_method")
        ),
        "large_sample"
    );
}

#[test]
fn spearman_beyond_nine_pairs_keeps_the_t_approximation_both_sides() {
    // R: cor.test(u, w, method = "spearman", exact = FALSE, alternative = ...)
    let u = "[1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3]";
    let w = "[2.1, 2.9, 4.0, 4.4, 6.5, 6.1, 9.2, 8.3, 10.9, 9.9, 13.2, 5.0]";
    near(
        float(&format!("spearman({u}, {w}).p_value")),
        0.00025981184986148103,
        1e-9,
    );
    near(
        float(&format!(
            "spearman({u}, {w}, {{alternative: \"greater\"}}).p_value"
        )),
        0.00012990592493074052,
        1e-9,
    );
    near(
        float(&format!(
            "spearman({u}, {w}, {{alternative: \"less\"}}).p_value"
        )),
        0.99987009407506933,
        1e-12,
    );
}

#[test]
fn cor_test_rank_methods_take_an_alternative() {
    // R: cor.test(x, y, method = "kendall", exact = ..., alternative = ...)
    let x = "[1, 2, 3, 4, 5, 6, 7]";
    let y = "[2, 1, 4, 3, 7, 5, 6]";
    let p = |options: &str| float(&format!("cor_test({x}, {y}, {options}).p_value"));
    near(
        p("{method: \"kendall\", alternative: \"greater\"}"),
        0.025442870608195653,
        1e-12,
    );
    near(
        p("{method: \"kendall\", alternative: \"less\"}"),
        0.97455712939180439,
        1e-12,
    );
    near(
        p("{method: \"kendall\", exact: true, alternative: \"greater\"}"),
        0.034523809523809512,
        1e-12,
    );
    near(
        p("{method: \"kendall\", exact: true, alternative: \"less\"}"),
        0.98492063492063497,
        1e-12,
    );
    near(
        p("{method: \"spearman\", alternative: \"greater\"}"),
        0.017063492063492062,
        1e-12,
    );
    assert_eq!(
        format!(
            "{}",
            value(&format!(
                "cor_test({x}, {y}, {{method: \"kendall\", alternative: \"less\"}}).alternative"
            ))
        ),
        "less"
    );
}

// ── 9. histogram bins as ggplot2 makes them ──────────────────────────

#[test]
fn ggplot_bins_centre_the_first_bin_on_the_minimum() {
    // min 0, max 10, 5 bins: width 2.5 and the first bin centred on 0.
    // ggplot2 4.0.3: ggplot_build(ggplot(data.frame(x = v), aes(x)) +
    //   geom_histogram(bins = 5))$data[[1]][, c("xmin", "xmax", "count")]
    let edges = |code: &str| floats(&format!("{code}.bins |> col(\"left\")"));
    let counts = |code: &str| floats(&format!("{code}.bins |> col(\"count\")"));
    let first = "histogram_data([0, 1, 2, 5, 7, 10], {bins: 5})";
    all_near(&edges(first), &[-1.25, 1.25, 3.75, 6.25, 8.75], 1e-12);
    all_near(&counts(first), &[2.0, 1.0, 1.0, 1.0, 1.0], 1e-12);
    // A minimum that is not a multiple of the width: ggplot2 gives xmin
    // -0.54375, 1.14375, ... and counts 2, 1, 2, 0, 1; the old boundary
    // shifted every edge by 0.3.
    let second = "histogram_data([0.3, 1.1, 2.2, 3.9, 4.4, 7.05], {bins: 5})";
    all_near(
        &edges(second),
        &[-0.54375, 1.14375, 2.83125, 4.51875, 6.20625],
        1e-12,
    );
    all_near(&counts(second), &[2.0, 1.0, 2.0, 0.0, 1.0], 1e-12);
    let third = "histogram_data([12.88, 20.1, 33.4, 47.9, 81.25], {bins: 5})";
    all_near(
        &edges(third),
        &[4.33375, 21.42625, 38.51875, 55.61125, 72.70375],
        1e-12,
    );
    all_near(&counts(third), &[2.0, 1.0, 1.0, 0.0, 1.0], 1e-12);
}

// ── 10. power_cluster ────────────────────────────────────────────────

#[test]
fn power_cluster_below_thirty_clusters_is_the_t_refinement() {
    // Normal formula: 2 sd^2 DE (z_a + z_b)^2 / (m delta^2) = 6.1218 per arm;
    // n4means then iterates with t quantiles on 2(n - 1) df while n < 30,
    // giving 7.1651 (stats_tests pins it against CRTSize).
    let code = "power_cluster(5, 10, 20, 0.05, {power: 0.8})";
    near(float(&format!("{code}.clusters_raw")), 7.1651220223, 1e-9);
    let normal =
        2.0 * 100.0 * 1.95 / (20.0 * 25.0) * (1.959963984540054f64 + 0.8416212335729143).powi(2);
    near(normal, 6.1218, 1e-4);
}

// ── 11. glm gaussian ─────────────────────────────────────────────────

const GLM_DATA: &str = "let d = table({x: [1, 2, 3, 4, 5, 6], y: [1.1, 2.3, 2.9, 4.2, 5.1, 5.8], z: [0.5, 0.1, 0.9, 0.3, 0.7, 0.2], c: [0, 1, 2, 1, 3, 4]})\n";

#[test]
fn glm_gaussian_returns_the_record_of_the_other_families() {
    // R: summary(glm(y ~ x + z, data = d, family = gaussian))
    let fit = |field: &str| {
        floats(&format!(
            "{GLM_DATA}glm(\"y ~ x + z\", d, \"gaussian\").{field}"
        ))
    };
    let one = |field: &str| {
        float(&format!(
            "{GLM_DATA}glm(\"y ~ x + z\", d, \"gaussian\").{field}"
        ))
    };
    all_near(
        &fit("coefficients"),
        &[
            0.35581021310816374,
            0.94662243667068735,
            -0.22738238841978289,
        ],
        1e-10,
    );
    all_near(
        &fit("standard_errors"),
        &[
            0.21506663621089486,
            0.044257608261489396,
            0.26863349345581355,
        ],
        1e-10,
    );
    all_near(
        &fit("statistics"),
        &[1.6544184601430014, 21.388919868369559, -0.84644094634157785],
        1e-10,
    );
    all_near(
        &fit("p_values"),
        &[
            0.19661598601956728,
            0.00022361307891546097,
            0.45948216811242154,
        ],
        1e-8,
    );
    // coef -/+ qt(0.975, 3) * se
    all_near(
        &fit("conf_lower"),
        &[
            -0.32862780869099384,
            0.80577497477821669,
            -1.0822940571436919,
        ],
        1e-9,
    );
    near(one("deviance"), 0.10255528749497426, 1e-10);
    near(one("null_deviance"), 15.873333333333331, 1e-12);
    near(one("aic"), 0.61258616932331034, 1e-9);
    near(one("log_likelihood"), 3.6937069153383448, 1e-10);
    near(one("dispersion"), 0.034185095831658088, 1e-10);
    // One predictor: the same record, no longer lm's {slope, intercept}.
    // R: glm(y ~ x, family = gaussian): coef 0.246667, 0.948571; AIC -0.102454
    let single = format!("{GLM_DATA}glm(\"y ~ x\", d, \"gaussian\")");
    all_near(
        &floats(&format!("{single}.coefficients")),
        &[0.24666666666666764, 0.94857142857142829],
        1e-10,
    );
    near(float(&format!("{single}.aic")), -0.10245427493253434, 1e-8);
    let gaussian = keys(&single);
    let poisson = keys(&format!("{GLM_DATA}glm(\"c ~ x\", d, \"poisson\")"));
    for shared in [
        "terms",
        "coefficients",
        "standard_errors",
        "statistics",
        "p_values",
        "conf_level",
        "deviance",
        "null_deviance",
        "log_likelihood",
        "aic",
        "dispersion",
        "df_residual",
        "converged",
        "iterations",
        "warnings",
        "family",
        "references",
        "rows_used",
        "rows_dropped",
    ] {
        assert!(
            gaussian.contains(&shared.to_string()),
            "gaussian lacks {shared}"
        );
        assert!(
            poisson.contains(&shared.to_string()),
            "poisson lacks {shared}"
        );
    }
    assert!(!gaussian.contains(&"slope".to_string()));
    assert_eq!(
        keys(&single),
        keys(&format!("{GLM_DATA}glm(\"y ~ x + z\", d, \"gaussian\")"))
    );
}

// ── 12. nrow, ncol and rows of a Matrix ──────────────────────────────

#[test]
fn a_matrix_has_rows_and_columns_and_a_row_by_index() {
    let m = "let m = matrix([[1, 2, 3], [4, 5, 6]])\n";
    assert_eq!(float(&format!("{m}nrow(m)")), 2.0);
    assert_eq!(float(&format!("{m}ncol(m)")), 3.0);
    // Counted from 0, as a list is and as mat_col() counts columns.
    assert_eq!(floats(&format!("{m}m[1]")), vec![4.0, 5.0, 6.0]);
    assert_eq!(floats(&format!("{m}m[0]")), vec![1.0, 2.0, 3.0]);
    assert_eq!(floats(&format!("{m}m[-1]")), vec![4.0, 5.0, 6.0]);
    assert_eq!(floats(&format!("{m}mat_col(m, 0)")), vec![1.0, 4.0]);
    let message = error(&format!("{m}m[2]"));
    assert!(message.contains("2"), "{message}");
}

// ── 13. pca gives one record shape ───────────────────────────────────

#[test]
fn pca_of_a_matrix_and_of_a_table_share_their_fields() {
    let data = "[[1.0, 2.0, 0.5], [3.0, 1.0, 2.5], [5.0, 7.0, 1.0], [2.0, 4.0, 4.0]]";
    let from_matrix = keys(&format!("pca(matrix({data}), 2)"));
    let from_rows = keys(&format!("pca({data}, 2)"));
    for field in &from_rows {
        assert!(from_matrix.contains(field), "matrix pca lacks {field}");
    }
    for field in ["scores", "loadings", "mean", "explained_variance"] {
        assert!(from_rows.contains(&field.to_string()), "pca lacks {field}");
    }
}

// ── 14. summary's example ────────────────────────────────────────────

#[test]
fn summary_has_the_fields_its_example_shows() {
    assert_eq!(
        keys("[1, 2, 3, 4, 5] |> summary()"),
        ["count", "max", "mean", "median", "min", "sd"]
    );
    near(
        float("let s = summary([1, 2, 3, 4, 5])\ns.sd"),
        1.5811388300841898,
        1e-12,
    );
}
