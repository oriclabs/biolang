//! Statistics that a general text covers and BioLang did not have.
//!
//! Every expected value is R's, from the call named beside it. A wider
//! sweep of the same functions (563 values) lives in
//! `packages/statistics/validation/builtins/extended_reference.R`.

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
    match run(code).unwrap_or_else(|e| panic!("{code}: {e}")) {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("{code}: expected a number, got {other:?}"),
    }
}

fn text(code: &str) -> String {
    match run(code).unwrap_or_else(|e| panic!("{code}: {e}")) {
        Value::Str(value) => value,
        other => panic!("{code}: expected text, got {other:?}"),
    }
}

/// Agreement to a relative tolerance (absolute near zero).
fn check(code: &str, want: f64, tolerance: f64) {
    let got = number(code);
    let scale = want.abs().max(1.0);
    assert!(
        (got - want).abs() <= tolerance * scale,
        "{code}: got {got}, R gives {want}"
    );
}

#[test]
fn continuous_distributions_match_r() {
    let cases: &[(&str, f64)] = &[
        ("dt(1.3, 7)", 0.162092955089521),
        ("dchisq(3.2, 4)", 0.161517214395724),
        ("pchisq(3.2, 4)", 0.475069053213896),
        ("pchisq(2.5, 2.5)", 0.618528771996926),
        ("qchisq(0.95, 4)", 9.48772903678115),
        ("df(1.7, 3, 12)", 0.201339792668115),
        ("pf(1.7, 3, 12)", 0.780098276727853),
        ("qf(0.95, 3, 12)", 3.4902948194976),
        ("dgamma(2.2, 3, 1.5)", 0.301243269749628),
        ("pgamma(2.2, 3, 1.5)", 0.640573533674916),
        ("pgamma(2.2, 3)", 0.377286250003684),
        ("qgamma(0.9, 3, 1.5)", 3.54821355855614),
        ("dbeta(0.3, 2, 5)", 2.1609),
        ("pbeta(0.3, 2, 5)", 0.579825),
        ("qbeta(0.975, 2, 5)", 0.641234578997675),
        ("qbeta(0.025, 0.5, 0.5)", 0.00154133313343601),
        ("dlnorm(1.8, 0.2, 0.7)", 0.271580223548301),
        ("plnorm(1.8, 0.2, 0.7)", 0.710204058379141),
        ("plnorm(1.8)", 0.721662252065085),
        ("qlnorm(0.8, 0.2, 0.7)", 2.20149101192649),
        ("dweibull(1.4, 2, 3)", 0.250227959664845),
        ("pweibull(1.4, 2, 3)", 0.195695843934428),
        ("qweibull(0.6, 2, 3)", 2.87169228624297),
        ("qexp(0.7, 2)", 0.601986402162968),
        ("qunif(0.3, 2, 6)", 3.2),
    ];
    for (code, want) in cases {
        check(code, *want, 1e-9);
    }
}

#[test]
fn discrete_distributions_match_r() {
    let cases: &[(&str, f64)] = &[
        ("dgeom(3, 0.2)", 0.1024),
        ("pgeom(3, 0.2)", 0.5904),
        ("dnbinom(4, 3, 0.4)", 0.124416),
        ("dnbinom(4, 2.5, 0.4)", 0.118338754598821),
        ("pnbinom(4, 3, 0.4)", 0.580096),
        ("dhyper(2, 7, 13, 5)", 0.387383900928793),
        ("phyper(2, 7, 13, 5)", 0.793214654282766),
        ("qbinom(0.4, 20, 0.3)", 5.0),
        ("qpois(0.9, 4.2)", 7.0),
    ];
    for (code, want) in cases {
        check(code, *want, 1e-10);
    }
}

#[test]
fn a_quantile_undoes_its_probability() {
    for code in [
        "pchisq(qchisq(0.37, 6.5), 6.5)",
        "pf(qf(0.37, 4, 9), 4, 9)",
        "pgamma(qgamma(0.37, 0.6, 2), 0.6, 2)",
        "pbeta(qbeta(0.37, 3, 0.8), 3, 0.8)",
    ] {
        check(code, 0.37, 1e-10);
    }
    assert_eq!(number("qchisq(0, 3)"), 0.0);
    assert!(number("qgamma(1, 2, 1)").is_infinite());
    assert_eq!(number("qbeta(1, 2, 3)"), 1.0);
}

#[test]
fn a_distribution_refuses_parameters_it_is_not_defined_for() {
    for code in [
        "pchisq(1, 0)",
        "pgamma(1, -1, 1)",
        "dbeta(0.5, 0, 1)",
        "qchisq(1.2, 3)",
        "dgeom(1, 1.5)",
        "pf(1, 0, 3)",
        "dweibull(1, 2, 0)",
    ] {
        assert!(run(code).is_err(), "{code} should be an error");
    }
}

const X: &str = "let x = [2.1, 3.4, 1.9, 8.7, 4.4, 3.8, 2.9, 5.1, 40.0, 3.3]\n";

#[test]
fn robust_summaries_match_r() {
    check(&format!("{X}mad(x)"), 1.70499, 1e-10); // mad(x)
    check(&format!("{X}mad(x, 1)"), 1.15, 1e-12); // mad(x, constant = 1)
    check(&format!("{X}iqr(x)"), 1.925, 1e-12); // IQR(x)
    check(&format!("{X}trimmed_mean(x, 0.1)"), 4.2125, 1e-12); // mean(x, trim = 0.1)
    check(
        &format!("{X}trimmed_mean(x, 0.25)"),
        3.81666666666667,
        1e-12,
    );
    check(&format!("{X}geometric_mean(x)"), 4.55590798763455, 1e-12);
    check(&format!("{X}harmonic_mean(x)"), 3.60889224456316, 1e-12);
    check(&format!("{X}cv(x)"), 1.52919054067043, 1e-12); // sd(x) / mean(x)
                                                          // The lowest and highest value are each replaced by its neighbour.
    assert_eq!(number(&format!("{X}max(winsorize(x, 0.1))")), 8.7);
    assert_eq!(number(&format!("{X}min(winsorize(x, 0.1))")), 2.1);
    assert_eq!(number(&format!("{X}len(winsorize(x, 0.1))")), 10.0);
    assert_eq!(number(&format!("{X}winsorize(x, 0.1)[8]")), 8.7);
    assert!(run("geometric_mean([1.0, -2.0])").is_err());
    assert!(run("trimmed_mean([1.0, 2.0], 0.6)").is_err());
    assert!(run("mad([])").is_err());
}

#[test]
fn mcnemar_matches_r() {
    // mcnemar.test(matrix(c(794, 86, 150, 570), 2, byrow = TRUE))
    let t = "let t = mcnemar_test([[794, 86], [150, 570]])\n";
    check(&format!("{t}t.statistic"), 16.8177966101695, 1e-10);
    check(&format!("{t}t.p_value"), 4.11456228134594e-05, 1e-9);
    let u = "let t = mcnemar_test([[794, 86], [150, 570]], false)\n";
    check(&format!("{u}t.statistic"), 17.3559322033898, 1e-10);
    check(&format!("{u}t.p_value"), 3.09929344104522e-05, 1e-9);
    assert!(run("mcnemar_test([[1, 2, 3], [4, 5, 6]])").is_err());
}

const G: &str = "let g = [[4.1, 5.2, 6.3, 5.8, 4.9], [7.2, 9.9, 3.1, 12.4, 6.6], [5.5, 5.9, 6.1, 5.7, 6.4, 5.2]]\n";

#[test]
fn tests_of_equal_variance_match_r() {
    // bartlett.test(g)
    check(
        &format!("{G}bartlett_test(g).statistic"),
        16.381486911692253,
        1e-10,
    );
    check(&format!("{G}bartlett_test(g).df"), 2.0, 0.0);
    check(
        &format!("{G}bartlett_test(g).p_value"),
        0.00027720771591461,
        1e-9,
    );
    // car::leveneTest(..., center = median), the Brown-Forsythe form
    check(
        &format!("{G}levene_test(g).statistic"),
        4.579633600114561,
        1e-10,
    );
    check(&format!("{G}levene_test(g).df1"), 2.0, 0.0);
    check(&format!("{G}levene_test(g).df2"), 13.0, 0.0);
    check(
        &format!("{G}levene_test(g).p_value"),
        0.0312263862206693,
        1e-9,
    );
    // center = mean, Levene's original
    check(
        &format!("{G}levene_test(g, \"mean\").statistic"),
        6.945592111148576,
        1e-10,
    );
    check(
        &format!("{G}levene_test(g, \"mean\").p_value"),
        0.00887497745588123,
        1e-9,
    );
    assert!(run(&format!("{G}levene_test(g, \"mode\")")).is_err());
    assert!(run("bartlett_test([[1.0], [2.0, 3.0]])").is_err());
}

#[test]
fn friedman_matches_r() {
    // The RoundingTimes data of ?friedman.test: 22 players, 3 methods.
    let m = "let m = [[5.40, 5.50, 5.55], [5.85, 5.70, 5.75], [5.20, 5.60, 5.50], [5.55, 5.50, 5.40], [5.90, 5.85, 5.70], [5.45, 5.55, 5.60], [5.40, 5.40, 5.35], [5.45, 5.50, 5.35], [5.25, 5.15, 5.00], [5.85, 5.80, 5.70], [5.25, 5.20, 5.10], [5.65, 5.55, 5.45], [5.60, 5.35, 5.45], [5.05, 5.00, 4.95], [5.50, 5.50, 5.40], [5.45, 5.55, 5.50], [5.55, 5.55, 5.35], [5.45, 5.50, 5.55], [5.50, 5.45, 5.25], [5.65, 5.60, 5.40], [5.70, 5.65, 5.55], [6.30, 6.30, 6.25]]\n";
    check(
        &format!("{m}friedman_test(m).statistic"),
        11.142857142857142,
        1e-10,
    );
    check(&format!("{m}friedman_test(m).df"), 2.0, 0.0);
    check(
        &format!("{m}friedman_test(m).p_value"),
        0.00380504077551136,
        1e-9,
    );
    assert!(run("friedman_test([[1.0, 2.0], [3.0]])").is_err());
}

#[test]
fn shapiro_wilk_matches_r() {
    // shapiro.test(x)
    check(
        &format!("{X}shapiro_wilk(x).statistic"),
        0.50525346927406,
        1e-7,
    );
    check(
        &format!("{X}shapiro_wilk(x).p_value"),
        4.19114691172359e-06,
        1e-8,
    );
    let y = "let y = [148, 154, 158, 160, 161, 162, 166, 170, 182, 195, 236]\n";
    check(
        &format!("{y}shapiro_wilk(y).statistic"),
        0.78881469483538735,
        1e-7,
    );
    check(
        &format!("{y}shapiro_wilk(y).p_value"),
        0.00670381405650293,
        1e-6,
    );
    // n = 3 has an exact p-value.
    check(
        "shapiro_wilk([1.2, 2.5, 3.1]).statistic",
        0.956713780918728,
        1e-7,
    );
    check(
        "shapiro_wilk([1.2, 2.5, 3.1]).p_value",
        0.599723296189289,
        1e-6,
    );
    assert!(run("shapiro_wilk([1.0, 2.0])").is_err());
    assert!(run("shapiro_wilk([3.0, 3.0, 3.0, 3.0])").is_err());
}

#[test]
fn confusion_matrix_counts_and_scores() {
    let c = "let c = confusion_matrix([\"a\",\"a\",\"a\",\"b\",\"b\",\"b\",\"b\",\"c\",\"c\",\"c\",\"a\",\"b\"], [\"a\",\"a\",\"b\",\"b\",\"b\",\"c\",\"b\",\"c\",\"c\",\"a\",\"a\",\"b\"])\n";
    assert_eq!(text(&format!("{c}join(c.labels, \",\")")), "a,b,c");
    // Rows are the actual class, columns the predicted one.
    assert_eq!(
        text(&format!("{c}join(colnames(c.matrix), \",\")")),
        "actual,a,b,c"
    );
    assert_eq!(number(&format!("{c}c.matrix[0].b")), 1.0);
    assert_eq!(number(&format!("{c}c.matrix[2].a")), 1.0);
    assert_eq!(number(&format!("{c}c.matrix[1].b")), 4.0);
    check(&format!("{c}c.accuracy"), 0.75, 1e-12);
    check(&format!("{c}c.kappa"), 0.617021276595745, 1e-12);
    assert_eq!(
        text(&format!("{c}join(colnames(c.per_class), \",\")")),
        "label,precision,recall,f1,support"
    );
    check(&format!("{c}c.per_class[1].precision"), 0.8, 1e-12);
    check(
        &format!("{c}c.per_class[2].recall"),
        0.666666666666667,
        1e-12,
    );
    check(&format!("{c}c.per_class[0].f1"), 0.75, 1e-12);
    assert_eq!(number(&format!("{c}c.per_class[1].support")), 5.0);
    assert!(run("confusion_matrix([\"a\"], [\"a\", \"b\"])").is_err());
    // A class that is never predicted has no precision to report.
    assert!(matches!(
        run("confusion_matrix([\"a\", \"b\"], [\"a\", \"a\"]).per_class[1].precision").unwrap(),
        Value::Nil
    ));
}

const AB: &str = "let a = [[2.0, 3.1], [2.5, 3.9], [3.2, 4.8], [4.1, 5.0], [3.7, 4.2], [5.5, 6.9], [4.9, 6.1]]\nlet b = [[6.1, 5.2], [7.3, 6.8], [6.6, 5.9], [8.0, 7.7], [7.1, 6.0], [6.9, 7.4]]\n";

#[test]
fn mahalanobis_matches_r() {
    // mahalanobis(A, colMeans(A), cov(A)): squared distances
    let want = [
        1.869502167274275,
        1.336791002212221,
        1.589125525312448,
        0.582682965438953,
        3.171199951635063,
        2.517500073581528,
        0.933198314545514,
    ];
    for (i, w) in want.iter().enumerate() {
        check(&format!("{AB}mahalanobis(a)[{i}]"), *w, 1e-9);
    }
    // With the centre and covariance given.
    check(
        &format!("{AB}mahalanobis([[1.0, 1.0]], [0.0, 0.0], [[1.0, 0.0], [0.0, 4.0]])[0]"),
        1.25,
        1e-12,
    );
    assert!(run("mahalanobis([[1.0, 2.0], [2.0, 4.0], [3.0, 6.0]])").is_err());
}

#[test]
fn hotelling_t2_matches_r() {
    let h = format!("{AB}let h = hotelling_t2(a, b)\n");
    check(&format!("{h}h.t2"), 80.9105245583383, 1e-9);
    check(&format!("{h}h.f"), 36.777511162881, 1e-9);
    check(&format!("{h}h.df1"), 2.0, 0.0);
    check(&format!("{h}h.df2"), 10.0, 0.0);
    check(&format!("{h}h.p_value"), 2.45548452837236e-05, 1e-9);
}

#[test]
fn classical_mds_matches_r() {
    // cmdscale(dist(...), k = 2, eig = TRUE)
    let d = "let pts = [[2.0, 3.1], [2.5, 3.9], [3.2, 4.8], [4.1, 5.0], [3.7, 4.2], [6.1, 5.2], [7.3, 6.8]]\nlet d = map(pts, |p| map(pts, |q| sqrt(pow(p[0] - q[0], 2) + pow(p[1] - q[1], 2))))\nlet m = cmdscale(d, 2)\n";
    check(&format!("{d}m.eigenvalues[0]"), 29.4809332828578, 1e-9);
    check(&format!("{d}m.eigenvalues[1]"), 0.901923859999301, 1e-9);
    // Axes are defined up to sign.
    let want = [
        2.652658335501905,
        0.316446597342767,
        1.816777550515885,
        0.120935744883287,
        0.757783733010373,
        0.543466328965797,
    ];
    for (i, w) in want.iter().enumerate() {
        check(&format!("{d}abs(m.points[{}][{}])", i / 2, i % 2), *w, 1e-8);
    }
    // The map reproduces the distances it was built from.
    check(&format!("{d}sqrt(pow(m.points[0][0] - m.points[6][0], 2) + pow(m.points[0][1] - m.points[6][1], 2))"), 6.463745044477, 1e-8);
    assert!(run("cmdscale([[0.0, 1.0], [2.0, 0.0]], 1)").is_err());
}

#[test]
fn skewness_and_kurtosis_match_the_three_estimators() {
    // e1071::skewness(x, type = 1 | 2 | 3), by formula
    check(&format!("{X}skewness(x)"), 3.00647014896829, 1e-12);
    check(&format!("{X}skewness(x, 1)"), 2.53527823681214, 1e-12);
    check(&format!("{X}skewness(x, 3)"), 2.16465850725717, 1e-12);
    check(&format!("{X}kurtosis(x)"), 9.23337429946969, 1e-12);
    check(&format!("{X}kurtosis(x, 1)"), 4.67746425020508, 1e-12);
    check(&format!("{X}kurtosis(x, 3)"), 3.21874604266611, 1e-12);
    assert!(run("skewness([1.0, 1.0, 1.0])").is_err());
    assert!(run("kurtosis([1.0, 2.0, 4.0])").is_err());
    assert!(run("skewness([1.0, 2.0, 4.0], 4)").is_err());
}

#[test]
fn information_criteria() {
    check("aic(-12.5, 3)", 31.0, 1e-12);
    check("bic(-12.5, 3, 40)", 36.0666383623418, 1e-12);
    assert!(run("aic(-12.5, 0)").is_err());
}

const Y: &str = "let y = [0.3, 0.4, 0.4, 0.6, 0.7, 0.9, 1.0, 1.1, 1.3, 1.6, 1.8, 2.1, 2.5, 2.9, 3.4, 4.2, 5.1, 6.6, 8.4, 11.9]\n";

#[test]
fn fit_distribution_matches_mass_fitdistr() {
    // MASS::fitdistr(y, "<name>"): estimates, logLik, AIC, BIC. fitdistr finds
    // the gamma and Weibull estimates by numerical search, so those two
    // agree to its tolerance and not to the last digit.
    let cases: &[(&str, &[(&str, f64)], f64, f64, f64, f64)] = &[
        (
            "normal",
            &[("mean", 2.86), ("sd", 2.98486180584629)],
            -50.2498396555728,
            104.4996793111456,
            106.49114385825358,
            1e-10,
        ),
        (
            "lognormal",
            &[("meanlog", 0.545446422610984), ("sdlog", 1.029099121355172)],
            -39.86137471751865,
            83.7227494350373,
            85.71421398214528,
            1e-10,
        ),
        (
            "exponential",
            &[("rate", 0.34965034965035)],
            -41.01643249663523,
            84.03286499327045,
            85.02859726682445,
            1e-10,
        ),
        (
            "gamma",
            &[("shape", 1.126709923558834), ("rate", 0.393963620195253)],
            -40.92927230887217,
            85.85854461774434,
            87.85000916485232,
            2e-3,
        ),
        (
            "weibull",
            &[("shape", 1.02717338905361), ("scale", 2.89501112536335)],
            -41.00390302507267,
            86.00780605014533,
            87.99927059725331,
            2e-3,
        ),
    ];
    for (name, parameters, loglik, aic, bic, tolerance) in cases {
        let fit = format!("{Y}let f = fit_distribution(y, \"{name}\")\n");
        for (key, want) in parameters.iter() {
            check(&format!("{fit}f.parameters.{key}"), *want, *tolerance);
        }
        check(&format!("{fit}f.log_likelihood"), *loglik, 1e-7);
        check(&format!("{fit}f.aic"), *aic, 1e-7);
        check(&format!("{fit}f.bic"), *bic, 1e-7);
    }
    let counts = "let f = fit_distribution([0, 2, 1, 4, 3, 0, 1, 2, 5, 2, 1, 3], \"poisson\")\n";
    check(&format!("{counts}f.parameters.lambda"), 2.0, 1e-12);
    check(
        &format!("{counts}f.log_likelihood"),
        -20.9929737198273,
        1e-9,
    );
    check(&format!("{counts}f.aic"), 43.9859474396545, 1e-9);
    assert!(run("fit_distribution([1.0, -2.0, 3.0], \"gamma\")").is_err());
    assert!(run("fit_distribution([1.0, 2.5], \"poisson\")").is_err());
    assert!(run("fit_distribution([1.0, 2.0], \"cauchy\")")
        .unwrap_err()
        .contains("cauchy"));
}

#[test]
fn the_maximum_likelihood_fit_beats_its_neighbours() {
    // The gamma and Weibull fits are solved exactly here, so they must do at
    // least as well as fitdistr's numerical answer.
    let ll = |name: &str| {
        number(&format!(
            "{Y}fit_distribution(y, \"{name}\").log_likelihood"
        ))
    };
    assert!(ll("gamma") >= -40.929272308872171 - 1e-9);
    assert!(ll("weibull") >= -41.00390302507267 - 1e-9);
}

const ABC: &str = "let pts = [[2.0, 3.1], [2.5, 3.9], [3.2, 4.8], [4.1, 5.0], [3.7, 4.2], [5.5, 6.9], [4.9, 6.1], [6.1, 5.2], [7.3, 6.8], [6.6, 5.9], [8.0, 7.7], [7.1, 6.0], [6.9, 7.4], [3.0, 8.1], [4.2, 9.0], [3.6, 7.4], [5.1, 9.9], [4.4, 8.8]]\nlet cls = [\"a\", \"a\", \"a\", \"a\", \"a\", \"a\", \"a\", \"b\", \"b\", \"b\", \"b\", \"b\", \"b\", \"c\", \"c\", \"c\", \"c\", \"c\"]\nlet m = lda(pts, cls)\n";

#[test]
fn lda_matches_mass_lda() {
    // MASS::lda(X, g) and predict()
    assert_eq!(text(&format!("{ABC}join(m.classes, \",\")")), "a,b,c");
    check(&format!("{ABC}m.priors[0]"), 0.388888888888889, 1e-12);
    check(&format!("{ABC}m.means[0][1]"), 4.85714285714286, 1e-12);
    check(&format!("{ABC}m.means[2][0]"), 4.06, 1e-12);
    assert_eq!(
        text(&format!("{ABC}join(m.predicted, \"\")")),
        "aaaaaaabbbbbbccccc"
    );
    check(&format!("{ABC}m.accuracy"), 1.0, 0.0);
    check(
        &format!("{ABC}m.posterior[0][1]"),
        6.94926205253695e-09,
        1e-15,
    );
    check(
        &format!("{ABC}m.posterior[12][0]"),
        1.25427689810971e-02,
        1e-9,
    );
    check(
        &format!("{ABC}m.posterior[12][1]"),
        9.87457231018903e-01,
        1e-9,
    );
    check(
        &format!("{ABC}m.posterior[4][1]"),
        4.47125656012970e-04,
        1e-10,
    );
}

#[test]
fn lda_predict_classifies_new_rows() {
    let new = format!("{ABC}let q = lda_predict(m, [[5.0, 6.0], [4.0, 8.5], [9.0, 2.0]])\n");
    assert_eq!(text(&format!("{new}join(q.predicted, \"\")")), "acb");
    check(
        &format!("{new}q.posterior[0][0]"),
        9.98752455904768e-01,
        1e-9,
    );
    check(
        &format!("{new}q.posterior[0][1]"),
        1.24754409480731e-03,
        1e-9,
    );
    check(
        &format!("{new}q.posterior[1][2]"),
        9.99999999966804e-01,
        1e-9,
    );
    // lda(X, g, prior = c(0.6, 0.3, 0.1))
    let prior =
        "let m2 = lda(pts, cls, [0.6, 0.3, 0.1])\nlda_predict(m2, [[5.0, 6.0]]).posterior[0][1]";
    check(&format!("{}{prior}", ABC), 7.28112535510347e-04, 1e-10);
    assert!(run(&format!("{ABC}lda_predict(m, [[1.0, 2.0, 3.0]])")).is_err());
    assert!(run(&format!("{ABC}lda(pts, cls, [0.5, 0.2, 0.2])")).is_err());
    assert!(run(
        "lda([[1.0, 2.0], [2.0, 4.0], [3.0, 6.0], [4.0, 8.0]], [\"a\", \"a\", \"b\", \"b\"])"
    )
    .is_err());
}

#[test]
fn kfold_holds_each_row_out_once() {
    let k = "let f = kfold(10, 3)\n";
    assert_eq!(number(&format!("{k}len(f)")), 3.0);
    assert_eq!(
        text(&format!("{k}join(map(f[0].test, |i| str(i)), \",\")")),
        "0,3,6,9"
    );
    assert_eq!(
        text(&format!("{k}join(map(f[1].test, |i| str(i)), \",\")")),
        "1,4,7"
    );
    assert_eq!(number(&format!("{k}len(f[2].train)")), 7.0);
    assert_eq!(number(&format!("{k}sum(map(f, |r| len(r.test)))")), 10.0);
    assert!(run("kfold(5, 6)").is_err());
    assert!(run("kfold(5, 1)").is_err());
}

#[test]
fn random_draws_have_the_moments_of_their_distribution() {
    // (call, mean, variance) for 40,000 draws from a fixed seed.
    let cases: &[(&str, f64, f64)] = &[
        ("runif(40000, 2, 6)", 4.0, 16.0 / 12.0),
        ("rexp(40000, 2)", 0.5, 0.25),
        ("rgamma(40000, 3, 1.5)", 2.0, 3.0 / 2.25),
        ("rgamma(40000, 0.4)", 0.4, 0.4),
        ("rbeta(40000, 2, 5)", 2.0 / 7.0, 10.0 / (49.0 * 8.0)),
        ("rchisq(40000, 5)", 5.0, 10.0),
        (
            "rlnorm(40000, 0.2, 0.5)",
            (0.2f64 + 0.125).exp(),
            (0.25f64.exp() - 1.0) * (0.4f64 + 0.25).exp(),
        ),
        (
            "rweibull(40000, 2, 3)",
            3.0 * 0.886226925452758,
            9.0 * (1.0 - std::f64::consts::FRAC_PI_4),
        ),
    ];
    for (call, mean, variance) in cases {
        let draws = format!("set_seed(11)\nlet d = {call}\n");
        let got_mean = number(&format!("{draws}mean(d)"));
        let got_variance = number(&format!("{draws}variance(d)"));
        // Five standard errors of the mean; 6% on the variance.
        assert!(
            (got_mean - mean).abs() < 5.0 * (variance / 40000.0).sqrt(),
            "{call}: mean {got_mean} vs {mean}"
        );
        assert!(
            (got_variance - variance).abs() < 0.06 * variance,
            "{call}: variance {got_variance} vs {variance}"
        );
    }
    assert_eq!(number("len(runif(0))"), 0.0);
    assert_eq!(number("set_seed(3)\nlet a = rgamma(5, 2)\nset_seed(3)\nlet b = rgamma(5, 2)\nif a == b { 1 } else { 0 }"), 1.0);
    assert!(run("rbeta(5, 0, 1)").is_err());
    assert!(run("runif(-1)").is_err());
}
