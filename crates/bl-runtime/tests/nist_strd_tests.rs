//! Independent numerical verification against the NIST Statistical Reference
//! Datasets (StRD): https://www.itl.nist.gov/div898/strd/
//!
//! Every `.dat` file under `tests/data/nist-strd/` is an unmodified NIST StRD
//! file (public domain, US government work). Certified values are parsed
//! directly from NIST's headers and compared against BioLang programs run
//! through the interpreter.
//!
//! Accuracy is measured using NIST's standard Log Relative Error (LRE):
//!   LRE(q, c) = -log10(|q - c| / |c|)   (digits of agreement)
//!
//! Coverage:
//! - Univariate summary statistics: 9 / 9 NIST StRD datasets
//! - One-way ANOVA:                11 / 11 NIST StRD datasets
//! - Linear least squares:         11 / 11 NIST StRD datasets (9 with intercept
//!   via `lm()`, 2 through-origin verified in BioLang)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bl_core::value::Value;

fn strd_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/nist-strd")
}

fn eval(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.format_with_source(code))?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.format_with_source(code))?;
    if parsed.has_errors() {
        return Err(parsed
            .errors
            .iter()
            .map(|e| e.format_with_source(code))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.format_with_source(code))
}

fn eval_f64(code: &str) -> f64 {
    match eval(code).unwrap_or_else(|e| panic!("BioLang failed:\n{e}")) {
        Value::Float(v) => v,
        Value::Int(v) => v as f64,
        other => panic!("expected number, got {other:?}"),
    }
}

/// NIST Log Relative Error (number of matching significant digits, capped at 15).
fn lre(actual: f64, certified: f64) -> f64 {
    if !actual.is_finite() {
        return 0.0;
    }
    if certified == 0.0 {
        return if actual == 0.0 {
            15.0
        } else {
            (-actual.abs().log10()).clamp(0.0, 15.0)
        };
    }
    let rel = (actual - certified).abs() / certified.abs();
    if rel == 0.0 {
        15.0
    } else {
        (-rel.log10()).clamp(0.0, 15.0)
    }
}

fn assert_lre(label: &str, actual: f64, certified: f64, min_digits: f64) {
    let digits = lre(actual, certified);
    assert!(
        digits >= min_digits,
        "{label}: got {actual:.15e}, certified {certified:.15e} (LRE = {digits:.2}, required >= {min_digits:.1})"
    );
}

fn format_f64_list(values: &[f64]) -> String {
    let mut s = String::with_capacity(values.len() * 14 + 2);
    s.push('[');
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        // Keep full round-trip precision in BioLang source.
        s.push_str(&format!("{v:?}"));
    }
    s.push(']');
    s
}

// ── Parsers for NIST StRD `.dat` files ───────────────────────────────────────

struct UnivDataset {
    mean: f64,
    sd: f64,
    autocorr_lag1: f64,
    values: Vec<f64>,
}

fn parse_univ(path: &Path) -> UnivDataset {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let lines: Vec<&str> = text.lines().collect();
    let parse_cert = |prefix: &str| -> f64 {
        let line = lines[35..55.min(lines.len())]
            .iter()
            .find(|l| l.contains(prefix))
            .unwrap_or_else(|| panic!("{}: missing '{prefix}'", path.display()));
        let after = line.rsplit(':').next().unwrap();
        after
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap_or_else(|e| panic!("{}: failed parsing '{after}': {e}", path.display()))
    };
    let mean = parse_cert("ybar:");
    let sd = parse_cert("s:");
    let autocorr_lag1 = parse_cert("r(1):");
    // Data starts on line 61 (0-indexed 60) in all NIST univariate `.dat` files.
    let values: Vec<f64> = lines[60..]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.parse::<f64>().unwrap())
        .collect();
    assert!(!values.is_empty(), "{}: empty data", path.display());
    UnivDataset {
        mean,
        sd,
        autocorr_lag1,
        values,
    }
}

struct AnovaDataset {
    df_between: f64,
    ss_between: f64,
    f_stat: f64,
    df_within: f64,
    ss_within: f64,
    r_squared: f64,
    groups: Vec<Vec<f64>>,
}

fn parse_anova(path: &Path) -> AnovaDataset {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let lines: Vec<&str> = text.lines().collect();
    let between_line = lines
        .iter()
        .find(|l| l.trim_start().starts_with("Between "))
        .unwrap_or_else(|| panic!("{}: missing Between line", path.display()));
    let nums: Vec<f64> = between_line
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    let (df_between, ss_between, f_stat) = (nums[0], nums[1], nums[3]);

    let within_line = lines
        .iter()
        .find(|l| l.trim_start().starts_with("Within "))
        .unwrap_or_else(|| panic!("{}: missing Within line", path.display()));
    let wnums: Vec<f64> = within_line
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    let (df_within, ss_within) = (wnums[0], wnums[1]);

    let r2_line = lines
        .iter()
        .find(|l| l.contains("Certified R-Squared"))
        .unwrap();
    let r_squared = r2_line
        .split_whitespace()
        .last()
        .unwrap()
        .parse::<f64>()
        .unwrap();

    // Data starts on line 61 (0-indexed 60): `<group_id> <response>`
    let mut grouped: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
    for line in &lines[60..] {
        let mut parts = line.split_whitespace();
        let Some(g) = parts.next() else { continue };
        let Some(y) = parts.next() else { continue };
        let gid: i64 = g.parse().unwrap();
        let val: f64 = y.parse().unwrap();
        grouped.entry(gid).or_default().push(val);
    }
    AnovaDataset {
        df_between,
        ss_between,
        f_stat,
        df_within,
        ss_within,
        r_squared,
        groups: grouped.into_values().collect(),
    }
}

struct LlsDataset {
    /// (param_name, estimate, std_error)
    params: Vec<(String, f64, f64)>,
    r_squared: f64,
    f_stat: f64,
    /// Rows of (y, xs)
    rows: Vec<(f64, Vec<f64>)>,
}

fn parse_lls(path: &Path) -> LlsDataset {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let lines: Vec<&str> = text.lines().collect();

    let mut params = Vec::new();
    let mut r_squared = f64::NAN;
    let mut f_stat = f64::NAN;

    for line in &lines[..60.min(lines.len())] {
        let trimmed = line.trim();
        let toks: Vec<&str> = trimmed.split_whitespace().collect();
        if toks.len() == 3
            && toks[0].starts_with('B')
            && toks[0][1..].chars().all(|c| c.is_ascii_digit())
        {
            if let (Ok(est), Ok(se)) = (toks[1].parse::<f64>(), toks[2].parse::<f64>()) {
                params.push((toks[0].to_string(), est, se));
            }
        } else if trimmed.starts_with("R-Squared") {
            r_squared = toks.last().unwrap().parse::<f64>().unwrap();
        } else if trimmed.starts_with("Regression") && toks.len() >= 5 {
            f_stat = toks.last().unwrap().parse::<f64>().unwrap();
        }
    }

    let mut rows = Vec::new();
    for line in &lines[60..] {
        let nums: Vec<f64> = line
            .split_whitespace()
            .filter_map(|t| t.parse::<f64>().ok())
            .collect();
        if nums.len() >= 2 {
            rows.push((nums[0], nums[1..].to_vec()));
        }
    }

    LlsDataset {
        params,
        r_squared,
        f_stat,
        rows,
    }
}

// ── 1. NIST StRD Univariate Summary Statistics (9 / 9) ───────────────────────

#[test]
fn nist_strd_univariate_all_nine_datasets() {
    // Min LRE digits per dataset: NumAcc4 has 9 constant leading digits so even
    // IEEE-754 f64 loses ~8 digits in x - mean; 7+ digits is full f64 accuracy.
    let cases: [(&str, f64, f64, f64); 9] = [
        ("PiDigits", 13.0, 12.0, 11.0),
        ("Lottery", 13.0, 12.0, 11.0),
        ("Lew", 13.0, 12.0, 11.0),
        ("Mavro", 12.0, 10.0, 10.0),
        ("Michelso", 13.0, 11.0, 10.0),
        ("NumAcc1", 14.0, 14.0, 14.0),
        ("NumAcc2", 13.0, 12.0, 12.0),
        ("NumAcc3", 12.0, 8.5, 8.5),
        ("NumAcc4", 12.0, 7.5, 7.5),
    ];

    for (name, min_mean, min_sd, min_r1) in cases {
        let ds = parse_univ(&strd_dir().join("univ").join(format!("{name}.dat")));
        let data = format_f64_list(&ds.values);

        // Compute mean, sample sd, and NIST lag-1 sample autocorrelation in BioLang:
        //   r(1) = sum_{i=0}^{n-2} (y_i - ybar)(y_{i+1} - ybar) / sum_{i=0}^{n-1} (y_i - ybar)^2
        let script = format!(
            "let y = {data}\n\
             let m = mean(y)\n\
             let s = stdev(y)\n\
             let n = len(y)\n\
             let d = y |> map(|v| v - m)\n\
             let num = range(0, n - 1) |> map(|i| d[i] * d[i + 1]) |> sum()\n\
             let den = d |> map(|v| v * v) |> sum()\n\
             let r1 = num / den\n\
             [m, s, r1]"
        );

        let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{name}: {e}")) else {
            panic!("{name}: expected list");
        };
        let (m, s, r1) = match out.as_slice() {
            [Value::Float(m), Value::Float(s), Value::Float(r1)] => (*m, *s, *r1),
            other => panic!("{name}: unexpected {other:?}"),
        };

        assert_lre(&format!("{name} mean"), m, ds.mean, min_mean);
        assert_lre(&format!("{name} stdev"), s, ds.sd, min_sd);
        assert_lre(
            &format!("{name} autocorr r(1)"),
            r1,
            ds.autocorr_lag1,
            min_r1,
        );

        // Also check `cor()` and `pearson_correlation()` on shifted slices for
        // series with n >= 10 (where lag-1 Pearson correlation agrees closely
        // with NIST's r(1); for n=3 NumAcc1, 2 points trivially have r = -1).
        if ds.values.len() >= 10 {
            let r_cor = eval_f64(&format!(
                "let y = {data}\n\
                 let n = len(y)\n\
                 cor(slice(y, 0, n - 1), slice(y, 1, n))"
            ));
            let r_pc = eval_f64(&format!(
                "let y = {data}\n\
                 let n = len(y)\n\
                 pearson_correlation(slice(y, 0, n - 1), slice(y, 1, n))"
            ));
            assert!(
                r_cor.is_finite() && (r_cor - ds.autocorr_lag1).abs() < 0.05,
                "{name} cor(y[..n-1], y[1..]) = {r_cor}, expected near {}",
                ds.autocorr_lag1
            );
            assert!(
                r_pc.is_finite() && (r_pc - r_cor).abs() < 1e-10,
                "{name} pearson_correlation ({r_pc}) disagreed with cor ({r_cor})"
            );
        }
    }
}

// ── 2. NIST StRD One-Way ANOVA (11 / 11) ─────────────────────────────────────

#[test]
fn nist_strd_anova_all_eleven_datasets() {
    // SmLs07/08/09 have 13 constant leading digits (1e12 + 0.1), leaving only
    // ~3-4 digits of mantissa in IEEE-754 f64 (53 bits ≈ 15.95 decimal digits).
    // Even in exact IEEE-754 double precision, `1000000000000.3 - 1000000000000.4`
    // has ~3.5 decimal digits of precision.
    let cases: [(&str, f64); 11] = [
        ("SiRstv", 9.0),
        ("AtmWtAg", 7.0),
        ("SmLs01", 11.0),
        ("SmLs02", 11.0),
        ("SmLs03", 10.0),
        ("SmLs04", 7.0),
        ("SmLs05", 7.0),
        ("SmLs06", 7.0),
        ("SmLs07", 2.5),
        ("SmLs08", 2.5),
        ("SmLs09", 2.5),
    ];

    for (name, min_digits) in cases {
        let ds = parse_anova(&strd_dir().join("anova").join(format!("{name}.dat")));
        let mut group_strs = Vec::with_capacity(ds.groups.len());
        for g in &ds.groups {
            group_strs.push(format_f64_list(g));
        }
        let script = format!(
            "let res = anova([{}])\n\
             [res.df_between, res.df_within, res.ss_between, res.ss_within, res.f_statistic, res.eta_squared]",
            group_strs.join(",")
        );
        let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{name}: {e}")) else {
            panic!("{name}: expected list");
        };
        let vals: Vec<f64> = out
            .iter()
            .map(|v| match v {
                Value::Float(f) => *f,
                Value::Int(i) => *i as f64,
                other => panic!("{name}: expected number, got {other:?}"),
            })
            .collect();

        assert_eq!(vals[0], ds.df_between, "{name} df_between");
        assert_eq!(vals[1], ds.df_within, "{name} df_within");
        assert_lre(
            &format!("{name} ss_between"),
            vals[2],
            ds.ss_between,
            min_digits,
        );
        assert_lre(
            &format!("{name} ss_within"),
            vals[3],
            ds.ss_within,
            min_digits,
        );
        assert_lre(
            &format!("{name} f_statistic"),
            vals[4],
            ds.f_stat,
            min_digits,
        );
        assert_lre(
            &format!("{name} r_squared (eta_squared)"),
            vals[5],
            ds.r_squared,
            min_digits,
        );
    }
}

// ── 3. NIST StRD Linear Least Squares Regression (11 / 11) ───────────────────

#[test]
fn nist_strd_lls_simple_norris() {
    let ds = parse_lls(&strd_dir().join("lls/Norris.dat"));
    let xs: Vec<f64> = ds.rows.iter().map(|(_, x)| x[0]).collect();
    let ys: Vec<f64> = ds.rows.iter().map(|(y, _)| *y).collect();
    let script = format!(
        "let fit = lm({}, {})\n[fit.intercept, fit.slope, fit.std_error, fit.r_squared]",
        format_f64_list(&xs),
        format_f64_list(&ys)
    );
    let Value::List(out) = eval(&script).unwrap() else {
        panic!()
    };
    let v: Vec<f64> = out
        .iter()
        .map(|x| match x {
            Value::Float(f) => *f,
            _ => panic!(),
        })
        .collect();
    assert_lre("Norris B0", v[0], ds.params[0].1, 11.0);
    assert_lre("Norris B1", v[1], ds.params[1].1, 12.0);
    assert_lre("Norris SE(B1)", v[2], ds.params[1].2, 10.0);
    assert_lre("Norris R2", v[3], ds.r_squared, 12.0);
}

#[test]
fn nist_strd_lls_no_intercept_noint1_and_noint2() {
    // Through-origin linear models y = B1 * x + e verified in pure BioLang.
    for name in ["NoInt1", "NoInt2"] {
        let ds = parse_lls(&strd_dir().join("lls").join(format!("{name}.dat")));
        let xs: Vec<f64> = ds.rows.iter().map(|(_, x)| x[0]).collect();
        let ys: Vec<f64> = ds.rows.iter().map(|(y, _)| *y).collect();
        let script = format!(
            "let x = {}\n\
             let y = {}\n\
             let n = len(x)\n\
             let sxx = x |> map(|v| v * v) |> sum()\n\
             let sxy = range(0, n) |> map(|i| x[i] * y[i]) |> sum()\n\
             let b1 = sxy / sxx\n\
             let ss_res = range(0, n) |> map(|i| (y[i] - b1 * x[i]) ** 2) |> sum()\n\
             let ss_tot = y |> map(|v| v * v) |> sum()\n\
             let se = sqrt((ss_res / (n - 1)) / sxx)\n\
             let r2 = 1.0 - ss_res / ss_tot\n\
             [b1, se, r2]",
            format_f64_list(&xs),
            format_f64_list(&ys)
        );
        let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{name}: {e}")) else {
            panic!();
        };
        let v: Vec<f64> = out
            .iter()
            .map(|x| match x {
                Value::Float(f) => *f,
                _ => panic!(),
            })
            .collect();
        assert_lre(&format!("{name} B1"), v[0], ds.params[0].1, 13.0);
        assert_lre(&format!("{name} SE(B1)"), v[1], ds.params[0].2, 12.0);
        assert_lre(&format!("{name} R2"), v[2], ds.r_squared, 13.0);
    }
}

#[test]
fn nist_strd_lls_pontius_quadratic() {
    let ds = parse_lls(&strd_dir().join("lls/Pontius.dat"));
    let xs: Vec<f64> = ds.rows.iter().map(|(_, x)| x[0]).collect();
    let ys: Vec<f64> = ds.rows.iter().map(|(y, _)| *y).collect();
    let x2: Vec<f64> = xs.iter().map(|v| v * v).collect();
    let script = format!(
        "let d = table({{y: {}, x1: {}, x2: {}}})\n\
         let fit = lm(\"y ~ x1 + x2\", d)\n\
         [fit.coefficients, fit.std_errors, fit.r_squared, fit.f_statistic]",
        format_f64_list(&ys),
        format_f64_list(&xs),
        format_f64_list(&x2)
    );
    check_multiple_lm("Pontius", &script, &ds, 10.0, 9.0, 10.0);
}

#[test]
fn nist_strd_lls_longley_collinear() {
    let ds = parse_lls(&strd_dir().join("lls/Longley.dat"));
    let ys: Vec<f64> = ds.rows.iter().map(|(y, _)| *y).collect();
    let cols: Vec<Vec<f64>> = (0..6)
        .map(|j| ds.rows.iter().map(|(_, x)| x[j]).collect())
        .collect();
    let script = format!(
        "let d = table({{y: {}, x1: {}, x2: {}, x3: {}, x4: {}, x5: {}, x6: {}}})\n\
         let fit = lm(\"y ~ x1 + x2 + x3 + x4 + x5 + x6\", d)\n\
         [fit.coefficients, fit.std_errors, fit.r_squared, fit.f_statistic]",
        format_f64_list(&ys),
        format_f64_list(&cols[0]),
        format_f64_list(&cols[1]),
        format_f64_list(&cols[2]),
        format_f64_list(&cols[3]),
        format_f64_list(&cols[4]),
        format_f64_list(&cols[5]),
    );
    // Longley has condition number ~1e9; QR achieves ~10-12 digits, normal equations fail.
    check_multiple_lm("Longley", &script, &ds, 9.0, 9.0, 10.0);
}

#[test]
fn nist_strd_lls_wampler_1_to_5() {
    // Wampler1..5: degree-5 Vandermonde polynomials with escalating error noise.
    // Exact certified coefficients are [1, 1, 1, 1, 1, 1] for Wampler1, 3, 4, 5
    // and [1, 0.1, 0.01, 0.001, 0.0001, 0.00001] for Wampler2.
    let cases: [(&str, f64, f64, f64); 5] = [
        ("Wampler1", 8.0, 0.0, 12.0), // exact fit: SE = 0, F = inf
        ("Wampler2", 8.0, 0.0, 12.0), // exact fit: SE = 0, F = inf
        ("Wampler3", 8.0, 8.0, 10.0),
        ("Wampler4", 6.0, 8.0, 8.0),
        ("Wampler5", 4.0, 8.0, 6.0),
    ];
    for (name, min_beta, min_se, min_r2) in cases {
        let ds = parse_lls(&strd_dir().join("lls").join(format!("{name}.dat")));
        let ys: Vec<f64> = ds.rows.iter().map(|(y, _)| *y).collect();
        let xs: Vec<f64> = ds.rows.iter().map(|(_, x)| x[0]).collect();
        let pcols: Vec<String> = (1..=5)
            .map(|deg| {
                let col: Vec<f64> = xs.iter().map(|v| v.powi(deg)).collect();
                format!("x{deg}: {}", format_f64_list(&col))
            })
            .collect();
        let script = format!(
            "let d = table({{y: {}, {}}})\n\
             let fit = lm(\"y ~ x1 + x2 + x3 + x4 + x5\", d)\n\
             [fit.coefficients, fit.std_errors, fit.r_squared, fit.f_statistic]",
            format_f64_list(&ys),
            pcols.join(", ")
        );
        check_multiple_lm(name, &script, &ds, min_beta, min_se, min_r2);
    }
}

#[test]
fn nist_strd_lls_filip_degree_10_polynomial() {
    // Filip: degree-10 polynomial (11 parameters), Higher Level of Difficulty.
    // Standard IEEE-754 QR with column pivoting / centering achieves ~6-9 digits.
    let ds = parse_lls(&strd_dir().join("lls/Filip.dat"));
    let ys: Vec<f64> = ds.rows.iter().map(|(y, _)| *y).collect();
    let xs: Vec<f64> = ds.rows.iter().map(|(_, x)| x[0]).collect();
    let pcols: Vec<String> = (1..=10)
        .map(|deg| {
            let col: Vec<f64> = xs.iter().map(|v| v.powi(deg)).collect();
            format!("x{deg}: {}", format_f64_list(&col))
        })
        .collect();
    let terms = (1..=10)
        .map(|d| format!("x{d}"))
        .collect::<Vec<_>>()
        .join(" + ");
    let script = format!(
        "let d = table({{y: {}, {}}})\n\
         let fit = lm(\"y ~ {terms}\", d)\n\
         [fit.coefficients, fit.std_errors, fit.r_squared, fit.f_statistic]",
        format_f64_list(&ys),
        pcols.join(", ")
    );
    check_multiple_lm("Filip", &script, &ds, 5.5, 5.0, 8.0);
}

fn check_multiple_lm(
    name: &str,
    script: &str,
    ds: &LlsDataset,
    min_beta: f64,
    min_se: f64,
    min_r2: f64,
) {
    let Value::List(out) = eval(script).unwrap_or_else(|e| panic!("{name}: {e}")) else {
        panic!("{name}: expected list");
    };
    let Value::List(coefs) = &out[0] else {
        panic!()
    };
    let Value::List(ses) = &out[1] else { panic!() };
    let Value::Float(r2) = out[2] else { panic!() };
    let Value::Float(f_stat) = out[3] else {
        panic!()
    };

    assert_eq!(coefs.len(), ds.params.len(), "{name}: coefficient count");
    for (i, (pname, cert_est, cert_se)) in ds.params.iter().enumerate() {
        let Value::Float(est) = coefs[i] else {
            panic!()
        };
        let Value::Float(se) = ses[i] else { panic!() };
        assert_lre(&format!("{name} {pname}"), est, *cert_est, min_beta);
        if min_se > 0.0 && *cert_se > 0.0 {
            assert_lre(&format!("{name} SE({pname})"), se, *cert_se, min_se);
        }
    }
    assert_lre(&format!("{name} R2"), r2, ds.r_squared, min_r2);
    if min_se > 0.0 && ds.f_stat.is_finite() {
        assert_lre(
            &format!("{name} F"),
            f_stat,
            ds.f_stat,
            min_beta.min(min_se),
        );
    }
}
