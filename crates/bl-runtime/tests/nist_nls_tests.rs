//! `nls()` against the 27 nonlinear regression datasets of the NIST
//! Statistical Reference Datasets: https://www.itl.nist.gov/div898/strd/
//!
//! The `.dat` files under `tests/data/nist-strd/nls/` are NIST's own,
//! unmodified. Each model is written in BioLang and fitted with `nls()` from
//! both of NIST's starting points; the certified parameters, standard errors
//! and residual sum of squares are read from the file's header.
//!
//! Agreement is NIST's log relative error, the number of matching digits:
//!   LRE(q, c) = -log10(|q - c| / |c|)

use std::path::{Path, PathBuf};

use bl_core::value::Value;

struct Dataset {
    name: &'static str,
    model: &'static str,
    starts: [Vec<f64>; 2],
    certified: Vec<f64>,
    std_errors: Vec<f64>,
    rss: f64,
    /// One row per observation: y, then the predictors.
    rows: Vec<Vec<f64>>,
}

const RATIONAL_CUBIC: &str =
    "(b[0] + b[1]*x + b[2]*x**2 + b[3]*x**3) / (1 + b[4]*x + b[5]*x**2 + b[6]*x**3)";
const TWO_GAUSSIANS: &str =
    "b[0]*exp(-b[1]*x) + b[2]*exp(-(x - b[3])**2 / b[4]**2) + b[5]*exp(-(x - b[6])**2 / b[7]**2)";
const THREE_EXPONENTIALS: &str = "b[0]*exp(-b[1]*x) + b[2]*exp(-b[3]*x) + b[4]*exp(-b[5]*x)";
const SATURATION: &str = "b[0] * (1 - exp(-b[1]*x))";
const CHWIRUT: &str = "exp(-b[0]*x) / (b[1] + b[2]*x)";

/// The model of each dataset, as NIST states it, in BioLang.
const MODELS: [(&str, &str); 27] = [
    ("Misra1a", SATURATION),
    ("Chwirut2", CHWIRUT),
    ("Chwirut1", CHWIRUT),
    ("Lanczos3", THREE_EXPONENTIALS),
    ("Gauss1", TWO_GAUSSIANS),
    ("Gauss2", TWO_GAUSSIANS),
    ("DanWood", "b[0] * x**b[1]"),
    ("Misra1b", "b[0] * (1 - (1 + b[1]*x/2)**(-2))"),
    (
        "Kirby2",
        "(b[0] + b[1]*x + b[2]*x**2) / (1 + b[3]*x + b[4]*x**2)",
    ),
    ("Hahn1", RATIONAL_CUBIC),
    ("Nelson", "b[0] - b[1]*x[0] * exp(-b[2]*x[1])"),
    ("MGH17", "b[0] + b[1]*exp(-x*b[3]) + b[2]*exp(-x*b[4])"),
    ("Lanczos1", THREE_EXPONENTIALS),
    ("Lanczos2", THREE_EXPONENTIALS),
    ("Gauss3", TWO_GAUSSIANS),
    ("Misra1c", "b[0] * (1 - (1 + 2*b[1]*x)**(-0.5))"),
    ("Misra1d", "b[0]*b[1]*x * ((1 + b[1]*x)**(-1))"),
    (
        "Roszman1",
        "b[0] - b[1]*x - atan(b[2] / (x - b[3])) / 3.141592653589793",
    ),
    (
        "ENSO",
        "b[0] + b[1]*cos(2*3.141592653589793*x/12) + b[2]*sin(2*3.141592653589793*x/12) \
         + b[4]*cos(2*3.141592653589793*x/b[3]) + b[5]*sin(2*3.141592653589793*x/b[3]) \
         + b[7]*cos(2*3.141592653589793*x/b[6]) + b[8]*sin(2*3.141592653589793*x/b[6])",
    ),
    ("MGH09", "b[0] * (x**2 + x*b[1]) / (x**2 + x*b[2] + b[3])"),
    ("Thurber", RATIONAL_CUBIC),
    ("BoxBOD", SATURATION),
    ("Rat42", "b[0] / (1 + exp(b[1] - b[2]*x))"),
    ("MGH10", "b[0] * exp(b[1] / (x + b[2]))"),
    ("Eckerle4", "(b[0]/b[1]) * exp(-0.5 * ((x - b[2])/b[1])**2)"),
    ("Rat43", "b[0] / ((1 + exp(b[1] - b[2]*x))**(1/b[3]))"),
    ("Bennett5", "b[0] * (b[1] + x)**(-1/b[2])"),
];

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/nist-strd/nls")
}

fn numbers(line: &str) -> Vec<f64> {
    line.split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect()
}

fn load(name: &'static str, model: &'static str) -> Dataset {
    let text = std::fs::read_to_string(dir().join(format!("{name}.dat"))).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let mut starts = [Vec::new(), Vec::new()];
    let mut certified = Vec::new();
    let mut std_errors = Vec::new();
    let mut rss = f64::NAN;
    for line in &lines {
        let trimmed = line.trim_start();
        let is_parameter = trimmed.starts_with('b')
            && trimmed[1..].split('=').next().is_some_and(|n| {
                !n.trim().is_empty() && n.trim().chars().all(|c| c.is_ascii_digit())
            })
            && trimmed.contains('=');
        if is_parameter {
            let values = numbers(trimmed.split('=').nth(1).unwrap());
            assert_eq!(values.len(), 4, "{name}: {line}");
            starts[0].push(values[0]);
            starts[1].push(values[1]);
            certified.push(values[2]);
            std_errors.push(values[3]);
        } else if trimmed.starts_with("Residual Sum of Squares:") {
            rss = numbers(trimmed.split(':').nth(1).unwrap())[0];
        }
    }
    let data_at = lines.iter().rposition(|l| l.starts_with("Data:")).unwrap();
    let mut rows: Vec<Vec<f64>> = lines[data_at + 1..]
        .iter()
        .map(|l| numbers(l))
        .filter(|r| r.len() >= 2)
        .collect();
    if name == "Nelson" {
        // NIST fits log[y].
        for row in &mut rows {
            row[0] = row[0].ln();
        }
    }
    assert!(
        !certified.is_empty() && rss.is_finite() && rows.len() > certified.len(),
        "{name}"
    );
    Dataset {
        name,
        model,
        starts,
        certified,
        std_errors,
        rss,
        rows,
    }
}

fn list(values: &[f64]) -> String {
    let items: Vec<String> = values.iter().map(|v| format!("{v:e}")).collect();
    format!("[{}]", items.join(", "))
}

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.to_string())?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.to_string())?;
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.to_string())
}

struct Fit {
    params: Vec<f64>,
    std_errors: Vec<f64>,
    rss: f64,
    iterations: i64,
}

fn fit(data: &Dataset, start: usize) -> Result<Fit, String> {
    let y: Vec<f64> = data.rows.iter().map(|r| r[0]).collect();
    let x = if data.rows[0].len() == 2 {
        list(&data.rows.iter().map(|r| r[1]).collect::<Vec<_>>())
    } else {
        let rows: Vec<String> = data.rows.iter().map(|r| list(&r[1..])).collect();
        format!("[{}]", rows.join(", "))
    };
    let code = format!(
        "nls({x}, {}, |x, b| {}, {})",
        list(&y),
        data.model,
        list(&data.starts[start])
    );
    let Value::Record(record) = run(&code)? else {
        panic!("nls() did not return a record")
    };
    let floats = |key: &str| -> Vec<f64> {
        match record.get(key) {
            Some(Value::List(items)) => items
                .iter()
                .map(|v| {
                    if let Value::Float(f) = v {
                        *f
                    } else {
                        f64::NAN
                    }
                })
                .collect(),
            other => panic!("{key}: {other:?}"),
        }
    };
    let Some(Value::Float(rss)) = record.get("rss") else {
        panic!("rss")
    };
    let Some(Value::Int(iterations)) = record.get("iterations") else {
        panic!("iterations")
    };
    Ok(Fit {
        params: floats("params"),
        std_errors: floats("std_errors"),
        rss: *rss,
        iterations: *iterations,
    })
}

/// Matching digits, capped at the 11 NIST certifies.
fn lre(got: f64, certified: f64) -> f64 {
    if got == certified {
        return 11.0;
    }
    let digits = if certified == 0.0 {
        -got.abs().log10()
    } else {
        -((got - certified).abs() / certified.abs()).log10()
    };
    if digits.is_nan() {
        0.0
    } else {
        digits.clamp(0.0, 11.0)
    }
}

fn worst(got: &[f64], certified: &[f64]) -> f64 {
    got.iter()
        .zip(certified)
        .map(|(g, c)| lre(*g, *c))
        .fold(11.0, f64::min)
}

/// The fewest matching digits accepted. Measured agreement is 6.6 to 11 for
/// parameters, 7.0 to 10.6 for standard errors and 9.9 to 11 for the residual
/// sum of squares; the floors sit just under the worst case so that a real
/// loss of accuracy fails and a last-digit difference between platforms
/// does not.
const PARAMETER_DIGITS: f64 = 6.0;
const STD_ERROR_DIGITS: f64 = 6.0;
const RSS_DIGITS: f64 = 9.0;

fn check(data: &Dataset, start: usize) {
    let fitted =
        fit(data, start).unwrap_or_else(|e| panic!("{} start {}: {e}", data.name, start + 1));
    let label = format!("{} start {}", data.name, start + 1);
    let params = worst(&fitted.params, &data.certified);
    assert!(
        params >= PARAMETER_DIGITS,
        "{label}: parameters agree to {params:.1} digits: {:?}",
        fitted.params
    );
    // Lanczos1 is generated data that the model fits exactly: its certified
    // residual sum of squares is 1.4e-25, which is rounding in the fourteenth
    // digit of the data, not a quantity anything can reproduce. The
    // parameters are the test there; the residual has only to be as small.
    if data.name == "Lanczos1" {
        assert!(fitted.rss < 1e-22, "{label}: rss {:e}", fitted.rss);
        return;
    }
    let errors = worst(&fitted.std_errors, &data.std_errors);
    assert!(
        errors >= STD_ERROR_DIGITS,
        "{label}: standard errors agree to {errors:.1} digits"
    );
    let rss = lre(fitted.rss, data.rss);
    assert!(rss >= RSS_DIGITS, "{label}: rss agrees to {rss:.1} digits");
}

#[test]
fn all_27_datasets_are_fitted_from_the_nearer_start() {
    for (name, model) in MODELS {
        check(&load(name, model), 1);
    }
}

#[test]
fn the_farther_start_is_fitted_too_or_refused_never_wrong() {
    for (name, model) in MODELS {
        let data = load(name, model);
        match name {
            // From (1, 1) the rate parameter runs away until the curve is a
            // flat line through the mean: a stationary point, and the place
            // most solvers stop and report success.
            "BoxBOD" => {
                let error = fit(&data, 0)
                    .err()
                    .expect("BoxBOD start 1 is a flat region, not a fit");
                assert!(error.contains("flat region"), "{error}");
            }
            // 25,000-fold from the answer in a valley too narrow to follow in
            // any reasonable number of steps.
            "MGH10" => {
                let error = fit(&data, 0)
                    .err()
                    .expect("MGH10 start 1 does not converge");
                assert!(error.contains("no minimum found"), "{error}");
            }
            _ => check(&data, 0),
        }
    }
}

fn shown(code: &str) -> String {
    match run(code) {
        Ok(value) => format!("{value}"),
        Err(error) => panic!("{code}\n{error}"),
    }
}

const KINETICS: &str = "let s = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0]\n\
                        let v = s |> map(|c| 12.5 * c / (3.2 + c))\n";

#[test]
fn parameters_are_named_by_the_starting_record() {
    let code = format!(
        "{KINETICS}let fit = nls(s, v, |c, p| p.vmax * c / (p.km + c), {{vmax: 5.0, km: 1.0}})\n\
         [round(fit.params.vmax, 6), round(fit.params.km, 6), fit.converged, fit.df, fit.n, len(fit.fitted), len(fit.residuals)]"
    );
    assert_eq!(shown(&code), "[12.5, 3.2, true, 5, 7, 7, 7]");
    let errors = format!(
        "{KINETICS}let fit = nls(s, v, |c, p| p.vmax * c / (p.km + c), {{vmax: 5.0, km: 1.0}})\n\
         fit.std_errors.vmax < 1e-6 && fit.std_errors.km < 1e-6 && fit.rss < 1e-18"
    );
    assert_eq!(shown(&errors), "true");
}

#[test]
fn it_reads_a_table_and_works_in_a_pipe() {
    let code = "let t = table({dose: [1.0, 2.0, 4.0, 8.0, 16.0], hours: [1.0, 1.0, 2.0, 2.0, 3.0]})\n\
                let y = [3.0, 5.0, 10.0, 18.0, 35.0]\n\
                let fit = t |> nls(y, |row, p| p.a + p.b * row.dose + p.c * row.hours, {a: 0.0, b: 1.0, c: 0.0})\n\
                [abs(round(fit.params.a, 6)), round(fit.params.b, 6), round(fit.params.c, 6)]";
    // The responses are exactly 2 * dose + hours.
    assert_eq!(shown(code), "[0.0, 2.0, 1.0]");
}

#[test]
fn a_mistake_in_the_model_is_reported_as_itself() {
    let typo =
        format!("{KINETICS}nls(s, v, |c, p| p.vmaxx * c / (p.km + c), {{vmax: 5.0, km: 1.0}})");
    let error = run(&typo).unwrap_err();
    assert!(error.contains("vmaxx"), "{error}");
    let lengths = run("nls([1, 2, 3], [1, 2], |x, p| p.a * x, {a: 1})").unwrap_err();
    assert!(lengths.contains("x has 3 values and y has 2"), "{lengths}");
    let option =
        run("nls([1, 2, 3], [1, 2, 3], |x, p| p.a * x, {a: 1}, {maxiter: 5})").unwrap_err();
    assert!(option.contains("max_iter"), "{option}");
    let few = run("nls([1, 2], [1, 2], |x, p| p.a * x + p.b, {a: 1, b: 0})").unwrap_err();
    assert!(few.contains("more observations"), "{few}");
    let not_a_function = run("nls([1, 2, 3], [1, 2, 3], 5, {a: 1})").unwrap_err();
    assert!(
        not_a_function.contains("must be a function"),
        "{not_a_function}"
    );
}

#[test]
#[ignore = "prints the agreement table; run with --ignored --nocapture"]
fn report() {
    for (name, model) in MODELS {
        let data = load(name, model);
        for start in 0..2 {
            match fit(&data, start) {
                Ok(f) => println!(
                    "{name:9} start {} params {:5.1} se {:5.1} rss {:5.1} iterations {}",
                    start + 1,
                    worst(&f.params, &data.certified),
                    worst(&f.std_errors, &data.std_errors),
                    lre(f.rss, data.rss),
                    f.iterations
                ),
                Err(e) => println!(
                    "{name:9} start {} FAILED {}",
                    start + 1,
                    e.lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(110)
                        .collect::<String>()
                ),
            }
        }
    }
}

#[test]
fn a_mistake_on_one_branch_of_the_model_is_an_error_not_a_fit() {
    // The branch is only reached once the search moves past a = 1.5.
    let code = "nls([1.0, 2.0, 3.0, 4.0], [2.0, 4.0, 6.0, 8.0], \
                |x, p| if p.a > 1.5 { no_such_function(x) } else { p.a * x }, {a: 1.0})";
    let error = run(code).unwrap_err();
    assert!(error.contains("no_such_function"), "{error}");
}

#[test]
fn options_and_data_that_are_not_finite_are_refused() {
    let fit = |extra: &str, y: &str| {
        run(&format!(
            "nls([1.0, 2.0, 3.0, 4.0], {y}, |x, p| p.a * x, {{a: 1.0}}{extra})"
        ))
    };
    let y = "[2.0, 4.0, 6.0, 8.0]";
    assert!(fit("", y).is_ok());
    let tol = fit(", {tol: exp(1000.0)}", y).unwrap_err();
    assert!(tol.contains("tol must be"), "{tol}");
    let zero = fit(", {tol: 0}", y).unwrap_err();
    assert!(zero.contains("tol must be"), "{zero}");
    let iterations = fit(", {max_iter: exp(1000.0)}", y).unwrap_err();
    assert!(iterations.contains("max_iter must be"), "{iterations}");
    let data = fit("", "[2.0, exp(1000.0), 6.0, 8.0]").unwrap_err();
    assert!(
        data.contains("y must be finite") && data.contains("y[1]"),
        "{data}"
    );
}

#[test]
fn max_iter_is_a_whole_number_of_a_sensible_size() {
    let fit = |options: &str| {
        run(&format!("nls([1.0, 2.0, 3.0, 4.0], [2.0, 4.0, 6.0, 8.0], |x, p| p.a * x, {{a: 1.0}}, {options})"))
    };
    assert!(fit("{max_iter: 50}").is_ok());
    assert!(fit("{max_iter: 50.0}").is_ok());
    for bad in ["1.5", "1e30", "0", "-3"] {
        let error = fit(&format!("{{max_iter: {bad}}}")).unwrap_err();
        assert!(
            error.contains("max_iter must be a whole number"),
            "{bad}: {error}"
        );
    }
}
