//! lmer() and glmer() against lme4 and lmerTest.
//!
//! Every expected number is from `fixtures/mixed/expected.json`, which
//! `fixtures/mixed/make_fixtures.R` wrote with R, lme4 and lmerTest (versions
//! recorded in the file). None was produced by BioLang. The data are lme4's
//! own example datasets and simulated trials written to CSV by the same
//! script.
//!
//! lme4 and BioLang minimise the same criterion with different optimisers
//! (BOBYQA and Nelder–Mead), so the optima agree to the optimisers'
//! tolerance rather than to machine precision; the tolerances below are set
//! from that, and are far tighter than any reported digit.

use bl_core::value::Value;
use serde_json::Value as Json;

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/mixed/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => value,
        Err(error) => panic!("{code}\n{error}"),
    }
}

fn run_error(code: &str) -> String {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => panic!("{code}\nexpected an error, got {value}"),
        Err(error) => error.to_string(),
    }
}

fn expected() -> serde_json::Map<String, Json> {
    let text = std::fs::read_to_string(fixture("expected.json")).expect("expected.json");
    serde_json::from_str::<Json>(&text)
        .expect("valid JSON")
        .as_object()
        .expect("an object")
        .clone()
}

/// A JSON number or list of numbers (R's jsonlite writes a length-one vector
/// as a bare number).
fn numbers(json: &Json) -> Vec<f64> {
    match json {
        Json::Array(items) => items
            .iter()
            .map(|v| v.as_f64().unwrap_or(f64::NAN))
            .collect(),
        Json::Number(n) => vec![n.as_f64().unwrap()],
        other => panic!("not numbers: {other}"),
    }
}

fn texts(json: &Json) -> Vec<String> {
    match json {
        Json::Array(items) => items
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect(),
        Json::String(s) => vec![s.clone()],
        other => panic!("not text: {other}"),
    }
}

fn field<'a>(record: &'a Value, name: &str) -> &'a Value {
    match record {
        Value::Record(map) => map.get(name).unwrap_or_else(|| panic!("no field {name}")),
        other => panic!("not a record: {other}"),
    }
}

fn float(value: &Value) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        Value::Nil => f64::NAN,
        other => panic!("not a number: {other}"),
    }
}

fn floats(value: &Value) -> Vec<f64> {
    match value {
        Value::List(items) => items.iter().map(float).collect(),
        other => panic!("not a list: {other}"),
    }
}

fn table(value: &Value) -> &bl_core::value::Table {
    match value {
        Value::Table(t) => t,
        other => panic!("not a table: {other}"),
    }
}

fn cell_text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().to_string(),
        other => other.to_string(),
    }
}

/// The call that fits a fixture's model.
fn call_for(name: &str, model: &Json) -> String {
    let file = fixture(model["file"].as_str().unwrap());
    let mut code = format!("let t = read_csv(\"{file}\")\n");
    for factor in texts(&model["factors"])
        .iter()
        .filter(|_| model["factors"] != Json::Array(vec![]))
    {
        code.push_str(&format!(
            "let t = set_measure(t, \"{factor}\", \"nominal\")\n"
        ));
    }
    let formula = model["formula"].as_str().unwrap();
    match model.get("family").and_then(Json::as_str) {
        Some(family) => code.push_str(&format!("glmer(\"{formula}\", t, \"{family}\")")),
        None => {
            let reml = model["options"]
                .get("reml")
                .and_then(Json::as_bool)
                .unwrap_or(true);
            code.push_str(&format!("lmer(\"{formula}\", t, {{reml: {reml}}})"));
        }
    }
    let _ = name;
    code
}

/// Each compared quantity's largest scaled difference from R.
struct Report {
    model: String,
    worst: Vec<(String, f64, f64)>,
}

impl Report {
    fn compare(&mut self, what: &str, got: f64, want: f64, scale: f64, tolerance: f64) {
        let difference = if got.is_nan() && want.is_nan() {
            0.0
        } else {
            (got - want).abs() / scale.abs().max(f64::MIN_POSITIVE)
        };
        let difference = if difference.is_nan() {
            f64::INFINITY
        } else {
            difference
        };
        match self.worst.iter_mut().find(|(name, _, _)| name == what) {
            Some(entry) => {
                if difference > entry.1 {
                    entry.1 = difference;
                }
            }
            None => self.worst.push((what.to_string(), difference, tolerance)),
        }
    }

    fn failures(&self) -> Vec<String> {
        self.worst
            .iter()
            .filter(|(_, d, t)| d > t)
            .map(|(what, d, t)| {
                format!(
                    "{}: {what} differs from R by {d:.2e} (allowed {t:.0e})",
                    self.model
                )
            })
            .collect()
    }
}

/// Every model in the fixtures, compared with lme4/lmerTest. The tolerances
/// are relative: to the value itself for criteria, to the standard error for
/// estimates, and to each random effect's standard deviation for its
/// conditional modes.
#[test]
fn every_model_matches_lme4_and_lmertest() {
    let all = expected();
    let mut failures = Vec::new();
    let mut summary = String::new();
    for (name, model) in &all {
        if name == "versions" {
            continue;
        }
        let fit = run(&call_for(name, model));
        let mut report = Report {
            model: name.clone(),
            worst: Vec::new(),
        };
        let is_lmer = model.get("family").is_none();

        let terms: Vec<String> = match field(&fit, "terms") {
            Value::List(items) => items.iter().map(cell_text).collect(),
            other => panic!("terms: {other}"),
        };
        assert_eq!(terms, texts(&model["terms"]), "{name}: fixed-effect names");

        // Tolerances: lmer's criterion is exact for each θ, so everything
        // agrees as closely as the two optimisers converge; glmer's estimates
        // sit inside a second iteration (penalised IRLS), a little less so.
        let tol = |lmer: f64, glmer: f64| if is_lmer { lmer } else { glmer };
        let se_r = numbers(&model["std_error"]);
        let estimate = floats(field(&fit, "coefficients"));
        let se = floats(field(&fit, "standard_errors"));
        let statistic = floats(field(&fit, "statistics"));
        let p_value = floats(field(&fit, "p_values"));
        for (j, want) in numbers(&model["estimate"]).iter().enumerate() {
            report.compare("estimate", estimate[j], *want, se_r[j], tol(1e-6, 1e-4));
        }
        if is_lmer {
            for (j, want) in se_r.iter().enumerate() {
                report.compare("std_error", se[j], *want, *want, 1e-5);
            }
        } else {
            // Against the exact Hessian (numDeriv's), and against what lme4
            // prints, which its finite differences make good to ~1e-4.
            for (j, want) in numbers(&model["std_error_richardson"]).iter().enumerate() {
                report.compare("std_error", se[j], *want, *want, 1e-5);
            }
            for (j, want) in se_r.iter().enumerate() {
                report.compare("std_error_lme4", se[j], *want, *want, 1e-4);
            }
        }
        let statistic_r = numbers(&model["statistic"]);
        for (j, want) in statistic_r.iter().enumerate() {
            report.compare(
                "statistic",
                statistic[j],
                *want,
                want.abs().max(1.0),
                tol(1e-5, 1e-4),
            );
        }
        // A p-value's relative error grows with the square of the statistic.
        for (j, want) in numbers(&model["p_value"]).iter().enumerate() {
            let t2 = statistic_r[j].powi(2).max(1.0);
            report.compare("p_value", p_value[j], *want, want * t2, tol(1e-4, 1e-3));
        }
        if is_lmer {
            let df = floats(field(&fit, "df"));
            for (j, want) in numbers(&model["df"]).iter().enumerate() {
                report.compare("df", df[j], *want, *want, 1e-5);
            }
            let sigma = model["sigma"].as_f64().unwrap();
            report.compare("sigma", float(field(&fit, "sigma")), sigma, sigma, 1e-6);
            let reml = model["reml"].as_bool().unwrap();
            let key = if reml { "reml_criterion" } else { "deviance" };
            let want = model[key].as_f64().unwrap();
            report.compare("criterion", float(field(&fit, key)), want, want, 1e-10);
        } else {
            let want = model["deviance"].as_f64().unwrap();
            report.compare("deviance", float(field(&fit, "deviance")), want, want, 1e-6);
        }
        for (key, r_key) in [
            ("log_likelihood", "log_lik"),
            ("aic", "aic"),
            ("bic", "bic"),
        ] {
            let want = model[r_key].as_f64().unwrap();
            report.compare(key, float(field(&fit, key)), want, want, 1e-10);
        }
        assert_eq!(
            float(field(&fit, "df_model")),
            model["df_log_lik"].as_f64().unwrap(),
            "{name}: df"
        );
        assert_eq!(
            float(field(&fit, "n_obs")),
            model["nobs"].as_f64().unwrap(),
            "{name}: n"
        );
        assert_eq!(
            field(&fit, "singular"),
            &Value::Bool(model["singular"].as_bool().unwrap()),
            "{name}: singular"
        );
        let theta = floats(field(&fit, "theta"));
        for (j, want) in numbers(&model["theta"]).iter().enumerate() {
            report.compare(
                "theta",
                theta[j],
                *want,
                want.abs().max(0.05),
                tol(1e-4, 1e-4),
            );
        }

        // Variance components, matched by group and effect. lme4 names the
        // second half of a `||` term "Subject.1".
        let components = table(field(&fit, "variance_components"));
        let correlations = table(field(&fit, "correlations"));
        let vc = &model["varcorr"];
        let (grp, var1, var2, vcov, sdcor) = (
            texts(&vc["grp"]),
            texts(&vc["var1"]),
            texts(&vc["var2"]),
            numbers(&vc["vcov"]),
            numbers(&vc["sdcor"]),
        );
        for i in 0..grp.len() {
            let group = match grp[i].rsplit_once('.') {
                Some((base, digits)) if digits.chars().all(|c| c.is_ascii_digit()) => {
                    base.to_string()
                }
                _ => grp[i].clone(),
            };
            if var2[i].is_empty() {
                let row = components
                    .rows
                    .iter()
                    .find(|r| cell_text(&r[0]) == group && cell_text(&r[1]) == var1[i])
                    .unwrap_or_else(|| panic!("{name}: no variance for {group} {}", var1[i]));
                report.compare(
                    "variance",
                    float(&row[2]),
                    vcov[i],
                    vcov[i].max(1e-3 * vcov.iter().cloned().fold(0.0, f64::max)),
                    tol(1e-5, 1e-4),
                );
                report.compare(
                    "sd",
                    float(&row[3]),
                    sdcor[i],
                    sdcor[i].max(0.03 * sdcor.iter().cloned().fold(0.0, f64::max)),
                    tol(1e-5, 1e-4),
                );
            } else {
                let row = correlations
                    .rows
                    .iter()
                    .find(|r| {
                        cell_text(&r[0]) == group
                            && cell_text(&r[1]) == var1[i]
                            && cell_text(&r[2]) == var2[i]
                    })
                    .unwrap_or_else(|| panic!("{name}: no correlation for {group}"));
                report.compare(
                    "correlation",
                    float(&row[4]),
                    sdcor[i],
                    1.0,
                    tol(1e-5, 1e-4),
                );
            }
        }

        // Conditional modes, level by level.
        let ranef = field(&fit, "random_effects");
        let counts = field(&fit, "n_groups");
        for (group, wanted) in model["ranef"].as_object().unwrap() {
            let got = table(field(ranef, group));
            assert_eq!(
                float(field(counts, group)),
                model["ngrps"][group].as_f64().unwrap(),
                "{name}: levels of {group}"
            );
            let levels = texts(&wanted["levels"]);
            let columns = texts(&wanted["columns"]);
            for (c, column) in columns.iter().enumerate() {
                let values = numbers(&wanted["values"][c]);
                let spread = (values.iter().map(|v| v * v).sum::<f64>() / values.len() as f64)
                    .sqrt()
                    .max(1e-8);
                let at = got
                    .col_index(column)
                    .unwrap_or_else(|| panic!("{name}: ranef {group} has no {column}"));
                for (level, want) in levels.iter().zip(&values) {
                    let row = got
                        .rows
                        .iter()
                        .find(|r| cell_text(&r[0]) == *level)
                        .unwrap_or_else(|| panic!("{name}: ranef {group} has no level {level}"));
                    report.compare("ranef", float(&row[at]), *want, spread, tol(1e-5, 1e-4));
                }
            }
        }
        let fitted = floats(field(&fit, "fitted"));
        for (i, want) in numbers(&model["fitted_head"]).iter().enumerate() {
            report.compare(
                "fitted",
                fitted[i],
                *want,
                want.abs().max(1e-3),
                tol(1e-6, 1e-5),
            );
        }
        summary.push_str(&format!(
            "{name}: {}\n",
            report
                .worst
                .iter()
                .map(|(w, d, _)| format!("{w} {d:.1e}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        failures.extend(report.failures());
    }
    println!("{summary}");
    assert!(failures.is_empty(), "{}\n\n{summary}", failures.join("\n"));
}

fn coefficients_of(fit: &Value) -> Vec<(String, f64, f64)> {
    let terms: Vec<String> = match field(fit, "terms") {
        Value::List(items) => items.iter().map(cell_text).collect(),
        other => panic!("terms: {other}"),
    };
    let estimates = floats(field(fit, "coefficients"));
    let errors = floats(field(fit, "standard_errors"));
    terms
        .into_iter()
        .zip(estimates)
        .zip(errors)
        .map(|((t, e), s)| (t, e, s))
        .collect()
}

#[test]
fn a_reference_category_reverses_the_comparison() {
    let trial = fixture("trial.csv");
    let default = run(&format!(
        "lmer(\"score ~ arm * visit + (visit | subject)\", read_csv(\"{trial}\"))"
    ));
    let placebo = run(&format!(
        "lmer(\"score ~ arm * visit + (visit | subject)\", read_csv(\"{trial}\"), {{reference: {{arm: \"placebo\"}}}})"
    ));
    let a = coefficients_of(&default);
    let b = coefficients_of(&placebo);
    let names: Vec<&str> = b.iter().map(|(t, _, _)| t.as_str()).collect();
    assert_eq!(names, ["(Intercept)", "armdrug", "visit", "armdrug:visit"]);
    // The same model: the comparisons change sign, their errors do not.
    for (j, k) in [(1, 1), (3, 3)] {
        assert!(
            (a[j].1 + b[k].1).abs() < 1e-6 * a[j].2,
            "{:?} {:?}",
            a[j],
            b[k]
        );
        assert!(
            (a[j].2 - b[k].2).abs() < 1e-5 * a[j].2,
            "{:?} {:?}",
            a[j],
            b[k]
        );
    }
    let ll = |fit: &Value| float(field(fit, "log_likelihood"));
    assert!((ll(&default) - ll(&placebo)).abs() < 1e-8 * ll(&default).abs());
}

#[test]
fn rows_with_a_missing_value_are_left_out() {
    let trial = fixture("trial.csv");
    let fit = run(&format!(
        "lmer(\"score ~ arm * visit + (visit | subject)\", read_csv(\"{trial}\"))"
    ));
    let used = float(field(&fit, "rows_used"));
    assert_eq!(float(field(&fit, "rows_dropped")), 5.0);
    assert_eq!(used, float(field(&fit, "n_obs")));
    assert_eq!(floats(field(&fit, "fitted")).len() as f64, used);
    assert_eq!(floats(field(&fit, "residuals")).len() as f64, used);
}

/// Categories are coded as R's model.matrix codes them: without an intercept
/// the first category term gets a column per category.
#[test]
fn terms_are_coded_as_r_codes_them() {
    let cake = fixture("cake.csv");
    let fit = run(&format!(
        "lmer(\"angle ~ 0 + recipe + temp + (1 | replicate)\", read_csv(\"{cake}\"))"
    ));
    let names: Vec<String> = coefficients_of(&fit)
        .into_iter()
        .map(|(t, _, _)| t)
        .collect();
    assert_eq!(names, ["recipeA", "recipeB", "recipeC", "temp"]);

    let fit = run(&format!(
        "lmer(\"angle ~ temp + (0 + recipe | replicate)\", read_csv(\"{cake}\"))"
    ));
    let components = table(field(&fit, "variance_components"));
    let effects: Vec<String> = components.rows.iter().map(|r| cell_text(&r[1])).collect();
    assert_eq!(effects, ["recipeA", "recipeB", "recipeC", ""]);
    assert_eq!(table(field(&fit, "correlations")).rows.len(), 3);
    let modes = table(field(field(&fit, "random_effects"), "replicate"));
    assert_eq!(modes.columns, ["level", "recipeA", "recipeB", "recipeC"]);

    // `- 1` removes the intercept as `0 +` does.
    let fit = run(&format!(
        "lmer(\"angle ~ recipe + temp - 1 + (1 | replicate)\", read_csv(\"{cake}\"))"
    ));
    assert_eq!(coefficients_of(&fit)[0].0, "recipeA");
}

#[test]
fn the_same_fit_twice_gives_the_same_numbers() {
    let sleep = fixture("sleepstudy.csv");
    let code = format!("lmer(\"Reaction ~ Days + (Days | Subject)\", read_csv(\"{sleep}\"))");
    let (a, b) = (run(&code), run(&code));
    for key in ["coefficients", "standard_errors", "df", "theta"] {
        assert_eq!(floats(field(&a, key)), floats(field(&b, key)), "{key}");
    }
}

#[test]
fn mistakes_are_explained() {
    let sleep = fixture("sleepstudy.csv");
    let cbpp = fixture("cbpp.csv");
    let cases: [(String, &str); 13] = [
        (format!("lmer(\"Reaction ~ Days\", read_csv(\"{sleep}\"))"), "use lm()"),
        (format!("glmer(\"y ~ x\", read_csv(\"{cbpp}\"))"), "use glm()"),
        (format!("lmer(\"Reaction ~ Dayz + (1 | Subject)\", read_csv(\"{sleep}\"))"), "column 'Dayz' not found"),
        (format!("lmer(~Reaction ~ Days, read_csv(\"{sleep}\"))"), "write the formula as text"),
        (format!("lmer(\"Reaction ~ Days + (1 | Subject)\", read_csv(\"{sleep}\"), {{REML: false}})"), "no option 'REML'"),
        (format!("glmer(\"Reaction ~ Days + (1 | Subject)\", read_csv(\"{sleep}\"), \"gaussian\")"), "use lmer()"),
        (format!("glmer(\"Reaction ~ Days + (1 | Subject)\", read_csv(\"{sleep}\"))"), "must be 0 or 1"),
        (format!("lmer(\"cbind(incidence, healthy) ~ period + (1 | herd)\", read_csv(\"{cbpp}\"))"), "binomial outcome"),
        (format!("lmer(\"Reaction ~ Days + 1 | Subject\", read_csv(\"{sleep}\"))"), "in parentheses"),
        (format!("lmer(\"Reaction ~ Days + Days2 + (1 | Subject)\", mutate(read_csv(\"{sleep}\"), \"Days2\", |r| r.Days * 2))"), "collinear"),
        (format!("lmer(\"Reaction ~ Days + (1 | Subject)\", filter(read_csv(\"{sleep}\"), |r| r.Subject == 308))"), "only one level"),
        (format!("lmer(\"Reaction ~ log(Days) + (1 | Subject)\", read_csv(\"{sleep}\"))"), "add the transformed values as a column"),
        (format!("glmer(\"incidence ~ period + (1 | herd)\", read_csv(\"{cbpp}\"), \"negbin\")"), "unknown family"),
    ];
    for (code, wanted) in cases {
        let message = run_error(&code);
        assert!(
            message.contains(wanted),
            "{code}\n  said: {message}\n  wanted: {wanted}"
        );
    }
}

/// R's `cbind(successes, trials - successes)`: the failures as a difference.
#[test]
fn failures_can_be_written_as_trials_minus_successes() {
    let cbpp = fixture("cbpp.csv");
    let fit = |outcome: &str| {
        run(&format!(
            "glmer(\"{outcome} ~ period + (1 | herd)\", set_measure(read_csv(\"{cbpp}\"), \"period\", \"nominal\"))"
        ))
    };
    let named = fit("cbind(incidence, healthy)");
    let difference = fit("cbind(incidence, size - incidence)");
    assert_eq!(
        floats(field(&named, "coefficients")),
        floats(field(&difference, "coefficients"))
    );
    assert_eq!(
        float(field(&named, "log_likelihood")),
        float(field(&difference, "log_likelihood"))
    );
}
