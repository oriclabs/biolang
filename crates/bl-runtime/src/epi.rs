//! Epidemiology, clinical diagnostics, and public-health biostatistics builtins.
//!
//! All formulas follow standard R epidemiology packages (`epiR`, `epitools`,
//! `stats::mantelhaen.test`, `survey`) and are cross-checked against R
//! reference values in the unit test suite.
//!
//! Builtins:
//! - `odds_ratio(a, b, c, d, [conf_level])`
//! - `risk_ratio(a, b, c, d, [conf_level])`
//! - `attributable_risk(a, b, c, d, [conf_level])`
//! - `mantel_haenszel(strata, [conf_level])`
//! - `diagnostic_accuracy(tp, fp, fn_count, tn, [conf_level])`
//! - `incidence_rate(events, person_time, [multiplier, conf_level])`
//! - `prevalence(cases, total, [multiplier, conf_level])`
//! - `age_standardize(cases, pop, std_pop, [multiplier, conf_level])`
//! - `survey_mean(values, weights, [conf_level])`
//! - `survey_prop(indicators, weights, [conf_level])`
//! - `table1(table, group_col, [vars])`

use std::collections::BTreeMap;

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

pub fn epi_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("odds_ratio", Arity::Range(4, 5)),
        ("risk_ratio", Arity::Range(4, 5)),
        ("attributable_risk", Arity::Range(4, 5)),
        ("mantel_haenszel", Arity::Range(1, 2)),
        ("diagnostic_accuracy", Arity::Range(4, 5)),
        ("incidence_rate", Arity::Range(2, 4)),
        ("prevalence", Arity::Range(2, 4)),
        ("age_standardize", Arity::Range(3, 5)),
        ("survey_mean", Arity::Range(2, 3)),
        ("survey_prop", Arity::Range(2, 3)),
        ("table1", Arity::Range(2, 3)),
    ]
}

pub fn is_epi_builtin(name: &str) -> bool {
    matches!(
        name,
        "odds_ratio"
            | "risk_ratio"
            | "attributable_risk"
            | "mantel_haenszel"
            | "diagnostic_accuracy"
            | "incidence_rate"
            | "prevalence"
            | "age_standardize"
            | "survey_mean"
            | "survey_prop"
            | "table1"
    )
}

pub fn call_epi_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "odds_ratio" => builtin_odds_ratio(args),
        "risk_ratio" => builtin_risk_ratio(args),
        "attributable_risk" => builtin_attributable_risk(args),
        "mantel_haenszel" => builtin_mantel_haenszel(args),
        "diagnostic_accuracy" => builtin_diagnostic_accuracy(args),
        "incidence_rate" => builtin_incidence_rate(args),
        "prevalence" => builtin_prevalence(args),
        "age_standardize" => builtin_age_standardize(args),
        "survey_mean" => builtin_survey_mean(args),
        "survey_prop" => builtin_survey_prop(args),
        "table1" => builtin_table1(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown epi builtin '{name}'"),
            None,
        )),
    }
}

// ---------------------------------------------------------------------------
// Argument helpers
// ---------------------------------------------------------------------------

fn as_nonneg_f64(val: &Value, func: &str, label: &str) -> Result<f64> {
    let x = match val {
        Value::Int(n) => *n as f64,
        Value::Float(f) if f.is_finite() => *f,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}(): {label} must be a number, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    if x < 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}(): {label} must be non-negative, got {x}"),
            None,
        ));
    }
    Ok(x)
}

fn as_f64(val: &Value, func: &str, label: &str) -> Result<f64> {
    match val {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) if f.is_finite() => Ok(*f),
        other => Err(BioLangError::type_error(
            format!(
                "{func}(): {label} must be a number, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn as_f64_list(val: &Value, func: &str, label: &str) -> Result<Vec<f64>> {
    match val {
        Value::List(items) => items
            .iter()
            .map(|v| as_f64(v, func, label))
            .collect::<Result<Vec<_>>>(),
        other => Err(BioLangError::type_error(
            format!(
                "{func}(): {label} must be a List of numbers, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn parse_conf_level(arg: Option<&Value>, func: &str) -> Result<f64> {
    let Some(val) = arg else {
        return Ok(0.95);
    };
    let level = as_f64(val, func, "conf_level")?;
    if !(0.0 < level && level < 1.0) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}(): conf_level must be strictly between 0 and 1, got {level}"),
            None,
        ));
    }
    Ok(level)
}

fn z_critical(conf_level: f64) -> f64 {
    normal_quantile(0.5 + conf_level / 2.0)
}

fn put_f(rec: &mut RecordMap, key: &str, value: f64) {
    rec.insert(key.to_string(), Value::Float(value));
}

// ---------------------------------------------------------------------------
// 1. odds_ratio(a, b, c, d, [conf_level])
// ---------------------------------------------------------------------------

fn builtin_odds_ratio(args: Vec<Value>) -> Result<Value> {
    let a0 = as_nonneg_f64(&args[0], "odds_ratio", "a")?;
    let b0 = as_nonneg_f64(&args[1], "odds_ratio", "b")?;
    let c0 = as_nonneg_f64(&args[2], "odds_ratio", "c")?;
    let d0 = as_nonneg_f64(&args[3], "odds_ratio", "d")?;
    let conf = parse_conf_level(args.get(4), "odds_ratio")?;

    let haldane = a0 == 0.0 || b0 == 0.0 || c0 == 0.0 || d0 == 0.0;
    let (a, b, c, d) = if haldane {
        (a0 + 0.5, b0 + 0.5, c0 + 0.5, d0 + 0.5)
    } else {
        (a0, b0, c0, d0)
    };

    let or = (a * d) / (b * c);
    let log_or = or.ln();
    let se = (1.0 / a + 1.0 / b + 1.0 / c + 1.0 / d).sqrt();
    let z_crit = z_critical(conf);
    let ci_lower = (log_or - z_crit * se).exp();
    let ci_upper = (log_or + z_crit * se).exp();
    let z = log_or / se;
    let p_value = 2.0 * normal_sf(z.abs());

    // Pearson chi-squared (uncorrected) on raw counts
    let n = a0 + b0 + c0 + d0;
    let denom = (a0 + b0) * (c0 + d0) * (a0 + c0) * (b0 + d0);
    let (chi2, chi2_p) = if denom > 0.0 {
        let num = a0 * d0 - b0 * c0;
        let x2 = (n * num * num) / denom;
        (x2, chi2_sf(x2, 1.0))
    } else {
        (0.0, 1.0)
    };

    let mut rec = RecordMap::new();
    put_f(&mut rec, "odds_ratio", or);
    put_f(&mut rec, "log_or", log_or);
    put_f(&mut rec, "se_log_or", se);
    put_f(&mut rec, "ci_lower", ci_lower);
    put_f(&mut rec, "ci_upper", ci_upper);
    put_f(&mut rec, "z", z);
    put_f(&mut rec, "p_value", p_value);
    put_f(&mut rec, "chi2", chi2);
    put_f(&mut rec, "chi2_p_value", chi2_p);
    put_f(&mut rec, "conf_level", conf);
    rec.insert("haldane_correction".to_string(), Value::Bool(haldane));
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 2. risk_ratio(a, b, c, d, [conf_level])
// ---------------------------------------------------------------------------

fn builtin_risk_ratio(args: Vec<Value>) -> Result<Value> {
    let a0 = as_nonneg_f64(&args[0], "risk_ratio", "a")?;
    let b0 = as_nonneg_f64(&args[1], "risk_ratio", "b")?;
    let c0 = as_nonneg_f64(&args[2], "risk_ratio", "c")?;
    let d0 = as_nonneg_f64(&args[3], "risk_ratio", "d")?;
    let conf = parse_conf_level(args.get(4), "risk_ratio")?;

    let n1 = a0 + b0;
    let n0 = c0 + d0;
    if n1 <= 0.0 || n0 <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "risk_ratio(): both exposed (a+b) and unexposed (c+d) totals must be > 0",
            None,
        ));
    }

    let haldane = a0 == 0.0 || c0 == 0.0;
    let (a, b, c, d) = if haldane {
        (a0 + 0.5, b0 + 0.5, c0 + 0.5, d0 + 0.5)
    } else {
        (a0, b0, c0, d0)
    };
    let r1 = a / (a + b);
    let r0 = c / (c + d);
    let rr = r1 / r0;
    let log_rr = rr.ln();
    // Katz log-method variance: (1/a - 1/(a+b)) + (1/c - 1/(c+d))
    let var_log_rr = (b / (a * (a + b))) + (d / (c * (c + d)));
    let se = var_log_rr.sqrt();
    let z_crit = z_critical(conf);
    let ci_lower = (log_rr - z_crit * se).exp();
    let ci_upper = (log_rr + z_crit * se).exp();
    let z = if se > 0.0 { log_rr / se } else { 0.0 };
    let p_value = 2.0 * normal_sf(z.abs());

    let mut rec = RecordMap::new();
    put_f(&mut rec, "risk_ratio", rr);
    put_f(&mut rec, "risk_exposed", a0 / n1);
    put_f(&mut rec, "risk_unexposed", c0 / n0);
    put_f(&mut rec, "log_rr", log_rr);
    put_f(&mut rec, "se_log_rr", se);
    put_f(&mut rec, "ci_lower", ci_lower);
    put_f(&mut rec, "ci_upper", ci_upper);
    put_f(&mut rec, "z", z);
    put_f(&mut rec, "p_value", p_value);
    put_f(&mut rec, "conf_level", conf);
    rec.insert("haldane_correction".to_string(), Value::Bool(haldane));
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 3. attributable_risk(a, b, c, d, [conf_level])
// ---------------------------------------------------------------------------

fn builtin_attributable_risk(args: Vec<Value>) -> Result<Value> {
    let a = as_nonneg_f64(&args[0], "attributable_risk", "a")?;
    let b = as_nonneg_f64(&args[1], "attributable_risk", "b")?;
    let c = as_nonneg_f64(&args[2], "attributable_risk", "c")?;
    let d = as_nonneg_f64(&args[3], "attributable_risk", "d")?;
    let conf = parse_conf_level(args.get(4), "attributable_risk")?;

    let n1 = a + b;
    let n0 = c + d;
    let n = n1 + n0;
    if n1 <= 0.0 || n0 <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "attributable_risk(): both exposed (a+b) and unexposed (c+d) totals must be > 0",
            None,
        ));
    }

    let r1 = a / n1;
    let r0 = c / n0;
    let r_total = (a + c) / n;
    let rd = r1 - r0;
    let se_rd = (r1 * (1.0 - r1) / n1 + r0 * (1.0 - r0) / n0).sqrt();
    let z_crit = z_critical(conf);
    let ci_lower = rd - z_crit * se_rd;
    let ci_upper = rd + z_crit * se_rd;
    let afe = if r1 > 0.0 { (r1 - r0) / r1 } else { 0.0 };
    let par = r_total - r0;
    let paf = if r_total > 0.0 { par / r_total } else { 0.0 };
    let nnt = if rd.abs() > 0.0 {
        1.0 / rd.abs()
    } else {
        f64::INFINITY
    };

    let mut rec = RecordMap::new();
    put_f(&mut rec, "risk_diff", rd);
    put_f(&mut rec, "se_rd", se_rd);
    put_f(&mut rec, "ci_lower", ci_lower);
    put_f(&mut rec, "ci_upper", ci_upper);
    put_f(&mut rec, "afe", afe);
    put_f(&mut rec, "par", par);
    put_f(&mut rec, "paf", paf);
    put_f(&mut rec, "nnt", nnt);
    put_f(&mut rec, "risk_exposed", r1);
    put_f(&mut rec, "risk_unexposed", r0);
    put_f(&mut rec, "risk_total", r_total);
    put_f(&mut rec, "conf_level", conf);
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 4. mantel_haenszel(strata, [conf_level])
// ---------------------------------------------------------------------------

fn parse_stratum(val: &Value, index: usize) -> Result<(f64, f64, f64, f64)> {
    match val {
        Value::List(items) if items.len() == 4 => Ok((
            as_nonneg_f64(&items[0], "mantel_haenszel", "a")?,
            as_nonneg_f64(&items[1], "mantel_haenszel", "b")?,
            as_nonneg_f64(&items[2], "mantel_haenszel", "c")?,
            as_nonneg_f64(&items[3], "mantel_haenszel", "d")?,
        )),
        Value::Record(map) => {
            let get = |k: &str| {
                map.get(k)
                    .ok_or_else(|| {
                        BioLangError::runtime(
                            ErrorKind::TypeError,
                            format!("mantel_haenszel(): stratum {index} missing field '{k}'"),
                            None,
                        )
                    })
                    .and_then(|v| as_nonneg_f64(v, "mantel_haenszel", k))
            };
            Ok((get("a")?, get("b")?, get("c")?, get("d")?))
        }
        other => Err(BioLangError::type_error(
            format!(
                "mantel_haenszel(): stratum {index} must be [a, b, c, d] or {{a, b, c, d}}, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn builtin_mantel_haenszel(args: Vec<Value>) -> Result<Value> {
    let raw_strata = match &args[0] {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "mantel_haenszel(): strata must be a List of 2x2 tables, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    if raw_strata.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "mantel_haenszel(): strata list cannot be empty",
            None,
        ));
    }
    let conf = parse_conf_level(args.get(1), "mantel_haenszel")?;

    let mut strata = Vec::with_capacity(raw_strata.len());
    for (i, item) in raw_strata.iter().enumerate() {
        strata.push(parse_stratum(item, i)?);
    }

    // Mantel-Haenszel pooled OR + Robins-Breslow-Greenland (RBG) variance
    // + Cochran-Mantel-Haenszel chi2 (matches R stats::mantelhaen.test).
    let mut sum_r = 0.0;
    let mut sum_s = 0.0;
    let mut sum_pr = 0.0;
    let mut sum_ps_qr = 0.0;
    let mut sum_qs = 0.0;
    let mut cmh_num = 0.0;
    let mut cmh_var = 0.0;

    for &(a, b, c, d) in &strata {
        let n = a + b + c + d;
        if n <= 1.0 {
            continue;
        }
        let r = a * d / n;
        let s = b * c / n;
        let p = (a + d) / n;
        let q = (b + c) / n;
        sum_r += r;
        sum_s += s;
        sum_pr += p * r;
        sum_ps_qr += p * s + q * r;
        sum_qs += q * s;

        let n1 = a + b;
        let n0 = c + d;
        let m1 = a + c;
        let m0 = b + d;
        cmh_num += a - (n1 * m1) / n;
        cmh_var += (n1 * n0 * m1 * m0) / (n * n * (n - 1.0));
    }

    if sum_r <= 0.0 || sum_s <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "mantel_haenszel(): cannot compute pooled OR when numerator or denominator is zero",
            None,
        ));
    }

    let mh_or = sum_r / sum_s;
    let var_log_or = sum_pr / (2.0 * sum_r * sum_r)
        + sum_ps_qr / (2.0 * sum_r * sum_s)
        + sum_qs / (2.0 * sum_s * sum_s);
    let se_log_or = var_log_or.sqrt();
    let z_crit = z_critical(conf);
    let ci_lower = (mh_or.ln() - z_crit * se_log_or).exp();
    let ci_upper = (mh_or.ln() + z_crit * se_log_or).exp();

    let (cmh_chi2, p_value, cmh_uncorr, p_uncorr) = if cmh_var > 0.0 {
        let corr_num = (cmh_num.abs() - 0.5).max(0.0);
        let x2_corr = (corr_num * corr_num) / cmh_var;
        let x2_raw = (cmh_num * cmh_num) / cmh_var;
        (x2_corr, chi2_sf(x2_corr, 1.0), x2_raw, chi2_sf(x2_raw, 1.0))
    } else {
        (0.0, 1.0, 0.0, 1.0)
    };

    // Woolf test of homogeneity of odds ratios across strata
    let mut w_sum = 0.0;
    let mut w_log_or_sum = 0.0;
    let mut stratum_terms = Vec::new();
    for &(a0, b0, c0, d0) in &strata {
        let (a, b, c, d) = if a0 == 0.0 || b0 == 0.0 || c0 == 0.0 || d0 == 0.0 {
            (a0 + 0.5, b0 + 0.5, c0 + 0.5, d0 + 0.5)
        } else {
            (a0, b0, c0, d0)
        };
        let lor = ((a * d) / (b * c)).ln();
        let w = 1.0 / (1.0 / a + 1.0 / b + 1.0 / c + 1.0 / d);
        w_sum += w;
        w_log_or_sum += w * lor;
        stratum_terms.push((w, lor));
    }
    let woolf_df = strata.len().saturating_sub(1);
    let (woolf_chi2, woolf_p) = if woolf_df > 0 && w_sum > 0.0 {
        let mean_lor = w_log_or_sum / w_sum;
        let q: f64 = stratum_terms
            .iter()
            .map(|(w, lor)| w * (lor - mean_lor).powi(2))
            .sum();
        (q, chi2_sf(q, woolf_df as f64))
    } else {
        (0.0, 1.0)
    };

    let mut rec = RecordMap::new();
    put_f(&mut rec, "mh_or", mh_or);
    put_f(&mut rec, "ci_lower", ci_lower);
    put_f(&mut rec, "ci_upper", ci_upper);
    put_f(&mut rec, "se_log_or", se_log_or);
    put_f(&mut rec, "cmh_chi2", cmh_chi2);
    put_f(&mut rec, "p_value", p_value);
    put_f(&mut rec, "cmh_chi2_uncorrected", cmh_uncorr);
    put_f(&mut rec, "p_value_uncorrected", p_uncorr);
    put_f(&mut rec, "woolf_chi2", woolf_chi2);
    rec.insert("woolf_df".to_string(), Value::Int(woolf_df as i64));
    put_f(&mut rec, "woolf_p_value", woolf_p);
    rec.insert("strata_count".to_string(), Value::Int(strata.len() as i64));
    put_f(&mut rec, "conf_level", conf);
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 5. diagnostic_accuracy(tp, fp, fn_count, tn, [conf_level])
// ---------------------------------------------------------------------------

fn wilson_ci(k: f64, n: f64, z: f64) -> (f64, f64) {
    if n <= 0.0 {
        return (0.0, 1.0);
    }
    let p = k / n;
    let z2 = z * z;
    let denom = 1.0 + z2 / n;
    let center = (p + z2 / (2.0 * n)) / denom;
    let half = (z / denom) * ((p * (1.0 - p) / n) + z2 / (4.0 * n * n)).sqrt();
    (
        (center - half).clamp(0.0, 1.0),
        (center + half).clamp(0.0, 1.0),
    )
}

fn builtin_diagnostic_accuracy(args: Vec<Value>) -> Result<Value> {
    let tp = as_nonneg_f64(&args[0], "diagnostic_accuracy", "tp")?;
    let fp = as_nonneg_f64(&args[1], "diagnostic_accuracy", "fp")?;
    let fn_c = as_nonneg_f64(&args[2], "diagnostic_accuracy", "fn")?;
    let tn = as_nonneg_f64(&args[3], "diagnostic_accuracy", "tn")?;
    let conf = parse_conf_level(args.get(4), "diagnostic_accuracy")?;
    let z = z_critical(conf);

    let total = tp + fp + fn_c + tn;
    if total <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "diagnostic_accuracy(): total count must be > 0",
            None,
        ));
    }

    let diseased = tp + fn_c;
    let healthy = fp + tn;
    let test_pos = tp + fp;
    let test_neg = fn_c + tn;

    let sens = if diseased > 0.0 { tp / diseased } else { 0.0 };
    let spec = if healthy > 0.0 { tn / healthy } else { 0.0 };
    let ppv = if test_pos > 0.0 { tp / test_pos } else { 0.0 };
    let npv = if test_neg > 0.0 { tn / test_neg } else { 0.0 };
    let accuracy = (tp + tn) / total;
    let prevalence = diseased / total;
    let f1 = if 2.0 * tp + fp + fn_c > 0.0 {
        (2.0 * tp) / (2.0 * tp + fp + fn_c)
    } else {
        0.0
    };
    let youden_j = sens + spec - 1.0;

    let (sens_lo, sens_hi) = wilson_ci(tp, diseased, z);
    let (spec_lo, spec_hi) = wilson_ci(tn, healthy, z);
    let (ppv_lo, ppv_hi) = wilson_ci(tp, test_pos, z);
    let (npv_lo, npv_hi) = wilson_ci(tn, test_neg, z);
    let (acc_lo, acc_hi) = wilson_ci(tp + tn, total, z);

    let lr_pos = if spec < 1.0 {
        sens / (1.0 - spec)
    } else {
        f64::INFINITY
    };
    let lr_neg = if spec > 0.0 {
        (1.0 - sens) / spec
    } else {
        f64::INFINITY
    };
    let dor = if fp * fn_c > 0.0 {
        (tp * tn) / (fp * fn_c)
    } else if tp * tn > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };

    let mut rec = RecordMap::new();
    put_f(&mut rec, "sensitivity", sens);
    put_f(&mut rec, "sensitivity_ci_lower", sens_lo);
    put_f(&mut rec, "sensitivity_ci_upper", sens_hi);
    put_f(&mut rec, "specificity", spec);
    put_f(&mut rec, "specificity_ci_lower", spec_lo);
    put_f(&mut rec, "specificity_ci_upper", spec_hi);
    put_f(&mut rec, "ppv", ppv);
    put_f(&mut rec, "ppv_ci_lower", ppv_lo);
    put_f(&mut rec, "ppv_ci_upper", ppv_hi);
    put_f(&mut rec, "npv", npv);
    put_f(&mut rec, "npv_ci_lower", npv_lo);
    put_f(&mut rec, "npv_ci_upper", npv_hi);
    put_f(&mut rec, "accuracy", accuracy);
    put_f(&mut rec, "accuracy_ci_lower", acc_lo);
    put_f(&mut rec, "accuracy_ci_upper", acc_hi);
    put_f(&mut rec, "prevalence", prevalence);
    put_f(&mut rec, "f1", f1);
    put_f(&mut rec, "youden_j", youden_j);
    put_f(&mut rec, "lr_pos", lr_pos);
    put_f(&mut rec, "lr_neg", lr_neg);
    put_f(&mut rec, "dor", dor);
    put_f(&mut rec, "conf_level", conf);
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 6. incidence_rate(events, person_time, [multiplier, conf_level])
// ---------------------------------------------------------------------------

/// Exact Poisson confidence interval for count `k` via chi-squared quantiles
/// (matches R `stats::poisson.test(k, T)$conf.int` & `epiR::epi.conf`).
fn poisson_count_ci(k: f64, alpha: f64) -> (f64, f64) {
    let lower = if k <= 0.0 {
        0.0
    } else {
        0.5 * chi2_quantile(alpha / 2.0, 2.0 * k)
    };
    let upper = 0.5 * chi2_quantile(1.0 - alpha / 2.0, 2.0 * (k + 1.0));
    (lower, upper)
}

fn builtin_incidence_rate(args: Vec<Value>) -> Result<Value> {
    let events = as_nonneg_f64(&args[0], "incidence_rate", "events")?;
    let pt = as_nonneg_f64(&args[1], "incidence_rate", "person_time")?;
    if pt <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "incidence_rate(): person_time must be > 0",
            None,
        ));
    }
    let mult = match args.get(2) {
        Some(v) => as_nonneg_f64(v, "incidence_rate", "multiplier")?,
        None => 1.0,
    };
    let conf = parse_conf_level(args.get(3), "incidence_rate")?;
    let alpha = 1.0 - conf;
    let (lo_c, hi_c) = poisson_count_ci(events, alpha);

    let mut rec = RecordMap::new();
    put_f(&mut rec, "rate", (events / pt) * mult);
    put_f(&mut rec, "ci_lower", (lo_c / pt) * mult);
    put_f(&mut rec, "ci_upper", (hi_c / pt) * mult);
    put_f(&mut rec, "events", events);
    put_f(&mut rec, "person_time", pt);
    put_f(&mut rec, "multiplier", mult);
    put_f(&mut rec, "conf_level", conf);
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 7. prevalence(cases, total, [multiplier, conf_level])
// ---------------------------------------------------------------------------

fn builtin_prevalence(args: Vec<Value>) -> Result<Value> {
    let cases = as_nonneg_f64(&args[0], "prevalence", "cases")?;
    let total = as_nonneg_f64(&args[1], "prevalence", "total")?;
    if total <= 0.0 || cases > total {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "prevalence(): require 0 <= cases <= total and total > 0 (got {cases}/{total})"
            ),
            None,
        ));
    }
    let mult = match args.get(2) {
        Some(v) => as_nonneg_f64(v, "prevalence", "multiplier")?,
        None => 1.0,
    };
    let conf = parse_conf_level(args.get(3), "prevalence")?;
    let z = z_critical(conf);
    let (lo, hi) = wilson_ci(cases, total, z);

    let mut rec = RecordMap::new();
    put_f(&mut rec, "prevalence", (cases / total) * mult);
    put_f(&mut rec, "ci_lower", lo * mult);
    put_f(&mut rec, "ci_upper", hi * mult);
    put_f(&mut rec, "cases", cases);
    put_f(&mut rec, "total", total);
    put_f(&mut rec, "multiplier", mult);
    put_f(&mut rec, "conf_level", conf);
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 8. age_standardize(cases, pop, std_pop, [multiplier, conf_level])
// ---------------------------------------------------------------------------

fn builtin_age_standardize(args: Vec<Value>) -> Result<Value> {
    let cases = as_f64_list(&args[0], "age_standardize", "cases")?;
    let pop = as_f64_list(&args[1], "age_standardize", "pop")?;
    let std_pop = as_f64_list(&args[2], "age_standardize", "std_pop")?;
    if cases.is_empty() || cases.len() != pop.len() || cases.len() != std_pop.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "age_standardize(): cases, pop, and std_pop must be non-empty lists of equal length",
            None,
        ));
    }
    let mult = match args.get(3) {
        Some(v) => as_nonneg_f64(v, "age_standardize", "multiplier")?,
        None => 100_000.0,
    };
    let conf = parse_conf_level(args.get(4), "age_standardize")?;
    let alpha = 1.0 - conf;

    let std_total: f64 = std_pop.iter().sum();
    let pop_total: f64 = pop.iter().sum();
    let case_total: f64 = cases.iter().sum();
    if std_total <= 0.0 || pop_total <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "age_standardize(): total population and standard population must be > 0",
            None,
        ));
    }

    let mut dsr = 0.0;
    let mut var_dsr = 0.0;
    let mut max_w_over_n = 0.0_f64;
    for i in 0..cases.len() {
        if pop[i] <= 0.0 || cases[i] < 0.0 || std_pop[i] < 0.0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("age_standardize(): invalid stratum values at index {i}"),
                None,
            ));
        }
        let w = std_pop[i] / std_total;
        let r = cases[i] / pop[i];
        dsr += w * r;
        let w_over_n = w / pop[i];
        var_dsr += w_over_n * w_over_n * cases[i];
        max_w_over_n = max_w_over_n.max(w_over_n);
    }

    // Fay & Feuer (1997) gamma confidence interval (exact match for R epitools::ageadjust.direct)
    let (ci_lower, ci_upper) = if dsr > 0.0 && var_dsr > 0.0 {
        let df_lo = 2.0 * dsr * dsr / var_dsr;
        let lo = (var_dsr / (2.0 * dsr)) * chi2_quantile(alpha / 2.0, df_lo);
        let dsr_hi = dsr + max_w_over_n;
        let var_hi = var_dsr + max_w_over_n * max_w_over_n;
        let df_hi = 2.0 * dsr_hi * dsr_hi / var_hi;
        let hi = (var_hi / (2.0 * dsr_hi)) * chi2_quantile(1.0 - alpha / 2.0, df_hi);
        (lo, hi)
    } else {
        (0.0, 0.0)
    };

    let mut rec = RecordMap::new();
    put_f(&mut rec, "crude_rate", (case_total / pop_total) * mult);
    put_f(&mut rec, "adj_rate", dsr * mult);
    put_f(&mut rec, "se", var_dsr.sqrt() * mult);
    put_f(&mut rec, "ci_lower", ci_lower * mult);
    put_f(&mut rec, "ci_upper", ci_upper * mult);
    put_f(&mut rec, "multiplier", mult);
    put_f(&mut rec, "conf_level", conf);
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 9. survey_mean(values, weights, [conf_level]) & survey_prop(...)
// ---------------------------------------------------------------------------

fn weighted_survey_stats(
    values: &[f64],
    weights: &[f64],
    conf: f64,
    func: &str,
) -> Result<RecordMap> {
    if values.is_empty() || values.len() != weights.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}(): values and weights must be non-empty lists of equal length"),
            None,
        ));
    }
    if weights.iter().any(|&w| w < 0.0 || !w.is_finite()) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}(): all weights must be finite and non-negative"),
            None,
        ));
    }
    let w_sum: f64 = weights.iter().sum();
    if w_sum <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}(): sum of weights must be > 0"),
            None,
        ));
    }
    let n = values.len() as f64;
    let w_sq_sum: f64 = weights.iter().map(|w| w * w).sum();
    let mean = values.iter().zip(weights).map(|(x, w)| x * w).sum::<f64>() / w_sum;

    // Taylor linearization variance of Hajek ratio estimator (matches R survey::svymean with ids=~1):
    // var = (n / (n - 1)) * sum( (w_i * (x_i - mean) / sum_w)^2 )
    let var = if values.len() > 1 {
        let ss: f64 = values
            .iter()
            .zip(weights)
            .map(|(x, w)| {
                let u = w * (x - mean) / w_sum;
                u * u
            })
            .sum();
        (n / (n - 1.0)) * ss
    } else {
        0.0
    };
    let se = var.sqrt();
    let z = z_critical(conf);
    let n_eff = (w_sum * w_sum) / w_sq_sum;
    let deff = n / n_eff;

    let mut rec = RecordMap::new();
    put_f(&mut rec, "estimate", mean);
    put_f(&mut rec, "se", se);
    put_f(&mut rec, "ci_lower", mean - z * se);
    put_f(&mut rec, "ci_upper", mean + z * se);
    put_f(&mut rec, "n", n);
    put_f(&mut rec, "n_effective", n_eff);
    put_f(&mut rec, "deff", deff);
    put_f(&mut rec, "weight_sum", w_sum);
    put_f(&mut rec, "conf_level", conf);
    Ok(rec)
}

fn builtin_survey_mean(args: Vec<Value>) -> Result<Value> {
    let values = as_f64_list(&args[0], "survey_mean", "values")?;
    let weights = as_f64_list(&args[1], "survey_mean", "weights")?;
    let conf = parse_conf_level(args.get(2), "survey_mean")?;
    let mut rec = weighted_survey_stats(&values, &weights, conf, "survey_mean")?;
    if let Some(est) = rec.get("estimate").cloned() {
        rec.insert("mean".to_string(), est);
    }
    Ok(Value::Record(rec.into()))
}

fn builtin_survey_prop(args: Vec<Value>) -> Result<Value> {
    let indicators = match &args[0] {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
                Value::Int(0) => Ok(0.0),
                Value::Int(1) => Ok(1.0),
                Value::Float(f) if *f == 0.0 || *f == 1.0 => Ok(*f),
                other => Err(BioLangError::type_error(
                    format!(
                        "survey_prop(): indicators must be Bool or 0/1, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect::<Result<Vec<f64>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "survey_prop(): indicators must be a List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let weights = as_f64_list(&args[1], "survey_prop", "weights")?;
    let conf = parse_conf_level(args.get(2), "survey_prop")?;
    let mut rec = weighted_survey_stats(&indicators, &weights, conf, "survey_prop")?;
    if let Some(Value::Float(lo)) = rec.get_mut("ci_lower") {
        *lo = lo.clamp(0.0, 1.0);
    }
    if let Some(Value::Float(hi)) = rec.get_mut("ci_upper") {
        *hi = hi.clamp(0.0, 1.0);
    }
    if let Some(est) = rec.get("estimate").cloned() {
        rec.insert("proportion".to_string(), est);
    }
    Ok(Value::Record(rec.into()))
}

// ---------------------------------------------------------------------------
// 10. table1(table, group_col, [vars])
// ---------------------------------------------------------------------------

fn builtin_table1(args: Vec<Value>) -> Result<Value> {
    let tbl = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "table1(): first argument must be a Table, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let group_col = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("table1(): group_col must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let group_ix = tbl
        .columns
        .iter()
        .position(|c| c == group_col)
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                format!("table1(): column '{group_col}' not found"),
                None,
            )
        })?;

    let target_cols: Vec<(usize, String)> = if let Some(var_arg) = args.get(2) {
        match var_arg {
            Value::List(items) => {
                let mut out = Vec::new();
                for item in items.iter() {
                    let name = match item {
                        Value::Str(s) => s.as_str(),
                        other => {
                            return Err(BioLangError::type_error(
                                format!(
                                    "table1(): vars must be a List of column names, got {}",
                                    other.type_of()
                                ),
                                None,
                            ))
                        }
                    };
                    let ix = tbl.columns.iter().position(|c| c == name).ok_or_else(|| {
                        BioLangError::runtime(
                            ErrorKind::TypeError,
                            format!("table1(): column '{name}' not found"),
                            None,
                        )
                    })?;
                    out.push((ix, name.to_string()));
                }
                out
            }
            other => {
                return Err(BioLangError::type_error(
                    format!(
                        "table1(): vars must be a List of Str, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        }
    } else {
        tbl.columns
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != group_ix)
            .map(|(i, c)| (i, c.clone()))
            .collect()
    };

    // Partition row indices by group value (respecting declared missing codes & value labels)
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (row_ix, row) in tbl.rows.iter().enumerate() {
        let Some(val) = row.get(group_ix) else {
            continue;
        };
        if tbl.is_missing(group_ix, val) {
            continue;
        }
        let g = if let Some(lbl) = tbl.value_label(group_ix, val) {
            lbl.to_string()
        } else {
            match val {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            }
        };
        groups.entry(g).or_default().push(row_ix);
    }
    let group_names: Vec<String> = groups.keys().cloned().collect();
    let total_n: usize = groups.values().map(Vec::len).sum();

    let mut out_cols = vec!["Variable".to_string(), "Overall".to_string()];
    for g in &group_names {
        out_cols.push(g.clone());
    }
    out_cols.push("p_value".to_string());

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    // Row 0: sample sizes
    let mut n_row = vec![Value::Str("n".into()), Value::Str(total_n.to_string())];
    for g in &group_names {
        n_row.push(Value::Str(groups[g].len().to_string()));
    }
    n_row.push(Value::Str(String::new()));
    out_rows.push(n_row);

    for (col_ix, col_name) in target_cols {
        let cm = tbl.col_meta(&col_name);
        let display_name = cm
            .and_then(|m| m.label.as_deref())
            .unwrap_or(col_name.as_str());
        let forced_categorical = cm
            .map(|m| {
                matches!(
                    m.measure,
                    Some(
                        bl_core::value::MeasureLevel::Nominal
                            | bl_core::value::MeasureLevel::Ordinal
                    )
                ) || !m.value_labels.is_empty()
            })
            .unwrap_or(false);

        let is_numeric = !forced_categorical
            && tbl.rows.iter().any(|r| {
                r.get(col_ix)
                    .map(|v| {
                        !tbl.is_missing(col_ix, v) && matches!(v, Value::Int(_) | Value::Float(_))
                    })
                    .unwrap_or(false)
            })
            && tbl.rows.iter().all(|r| match r.get(col_ix) {
                None => true,
                Some(v) if tbl.is_missing(col_ix, v) => true,
                Some(Value::Int(_) | Value::Float(_)) => true,
                _ => false,
            });

        if is_numeric {
            let extract = |indices: &[usize]| -> Vec<f64> {
                indices
                    .iter()
                    .filter_map(|&ri| {
                        let v = tbl.rows[ri].get(col_ix)?;
                        if tbl.is_missing(col_ix, v) {
                            return None;
                        }
                        match v {
                            Value::Int(n) => Some(*n as f64),
                            Value::Float(f) if f.is_finite() => Some(*f),
                            _ => None,
                        }
                    })
                    .collect()
            };
            let all_indices: Vec<usize> = groups.values().flatten().copied().collect();
            let all_vals = extract(&all_indices);
            let group_vecs: Vec<Vec<f64>> =
                group_names.iter().map(|g| extract(&groups[g])).collect();
            let p_str = match numeric_group_pvalue(&group_vecs) {
                Some(p) => format_p(p),
                None => String::new(),
            };

            let mut row = vec![
                Value::Str(format!("{display_name} (mean ± SD)")),
                Value::Str(format_mean_sd(&all_vals)),
            ];
            for gv in &group_vecs {
                row.push(Value::Str(format_mean_sd(gv)));
            }
            row.push(Value::Str(p_str));
            out_rows.push(row);
        } else {
            let format_level = |val: &Value| -> String {
                if let Some(lbl) = tbl.value_label(col_ix, val) {
                    lbl.to_string()
                } else {
                    match val {
                        Value::Str(s) => s.clone(),
                        other => other.to_string(),
                    }
                }
            };
            let mut levels: BTreeMap<String, usize> = BTreeMap::new();
            let mut valid_total = 0usize;
            for &ri in groups.values().flatten() {
                if let Some(val) = tbl.rows[ri].get(col_ix) {
                    if !tbl.is_missing(col_ix, val) {
                        *levels.entry(format_level(val)).or_insert(0) += 1;
                        valid_total += 1;
                    }
                }
            }
            let level_names: Vec<String> = levels.keys().cloned().collect();
            // Build contingency matrix [level][group] for chi-squared p-value
            let mut matrix = vec![vec![0usize; group_names.len()]; level_names.len()];
            let mut group_valid = vec![0usize; group_names.len()];
            for (gi, g) in group_names.iter().enumerate() {
                for &ri in &groups[g] {
                    if let Some(val) = tbl.rows[ri].get(col_ix) {
                        if !tbl.is_missing(col_ix, val) {
                            let s = format_level(val);
                            if let Some(li) = level_names.iter().position(|l| l == &s) {
                                matrix[li][gi] += 1;
                                group_valid[gi] += 1;
                            }
                        }
                    }
                }
            }
            let p_str = contingency_chi2_p(&matrix)
                .map(format_p)
                .unwrap_or_default();

            for (li, level) in level_names.iter().enumerate() {
                let ov_count = levels[level];
                let ov_pct = if valid_total > 0 {
                    (ov_count as f64 / valid_total as f64) * 100.0
                } else {
                    0.0
                };
                let mut row = vec![
                    Value::Str(format!("{display_name}: {level} (%)")),
                    Value::Str(format!("{ov_count} ({ov_pct:.1}%)")),
                ];
                for gi in 0..group_names.len() {
                    let gn = group_valid[gi];
                    let c = matrix[li][gi];
                    let pct = if gn > 0 {
                        (c as f64 / gn as f64) * 100.0
                    } else {
                        0.0
                    };
                    row.push(Value::Str(format!("{c} ({pct:.1}%)")));
                }
                row.push(Value::Str(if li == 0 {
                    p_str.clone()
                } else {
                    String::new()
                }));
                out_rows.push(row);
            }
        }
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

fn format_mean_sd(vals: &[f64]) -> String {
    if vals.is_empty() {
        return "NA".to_string();
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let sd = if vals.len() > 1 {
        let var = vals.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
        var.sqrt()
    } else {
        0.0
    };
    format!("{mean:.2} ± {sd:.2}")
}

fn format_p(p: f64) -> String {
    if p < 0.0001 {
        "<0.0001".to_string()
    } else {
        format!("{p:.4}")
    }
}

fn numeric_group_pvalue(groups: &[Vec<f64>]) -> Option<f64> {
    let valid: Vec<&Vec<f64>> = groups.iter().filter(|g| g.len() >= 2).collect();
    if valid.len() < 2 {
        return None;
    }
    // One-way ANOVA F-test (matches t-test² for 2 groups with pooled variance,
    // using F-to-chi2/beta survival via exact regularized incomplete beta).
    let k = valid.len();
    let n_total: usize = valid.iter().map(|g| g.len()).sum();
    if n_total <= k {
        return None;
    }
    let grand_mean: f64 = valid.iter().flat_map(|g| g.iter()).sum::<f64>() / n_total as f64;
    let mut ss_between = 0.0;
    let mut ss_within = 0.0;
    for g in &valid {
        let gm = g.iter().sum::<f64>() / g.len() as f64;
        ss_between += g.len() as f64 * (gm - grand_mean).powi(2);
        ss_within += g.iter().map(|x| (x - gm).powi(2)).sum::<f64>();
    }
    let df1 = (k - 1) as f64;
    let df2 = (n_total - k) as f64;
    if ss_within <= 0.0 {
        return Some(if ss_between > 0.0 { 0.0 } else { 1.0 });
    }
    let f = (ss_between / df1) / (ss_within / df2);
    Some(f_sf(f, df1, df2))
}

fn contingency_chi2_p(matrix: &[Vec<usize>]) -> Option<f64> {
    let rows = matrix.len();
    let cols = matrix.first()?.len();
    if rows < 2 || cols < 2 {
        return None;
    }
    let row_sums: Vec<f64> = matrix
        .iter()
        .map(|r| r.iter().sum::<usize>() as f64)
        .collect();
    let col_sums: Vec<f64> = (0..cols)
        .map(|c| matrix.iter().map(|r| r[c]).sum::<usize>() as f64)
        .collect();
    let total: f64 = row_sums.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut chi2 = 0.0;
    for r in 0..rows {
        for c in 0..cols {
            let expected = row_sums[r] * col_sums[c] / total;
            if expected > 0.0 {
                let diff = matrix[r][c] as f64 - expected;
                chi2 += (diff * diff) / expected;
            }
        }
    }
    let df = ((rows - 1) * (cols - 1)) as f64;
    Some(chi2_sf(chi2, df))
}

// ---------------------------------------------------------------------------
// Distribution functions
// ---------------------------------------------------------------------------
//
// All of these are bio-core's, the ones every other statistical builtin uses.
// This module first carried its own copies, good to about 1e-9, and so agreed
// with R to nine figures where the functions here agree to full precision.

use bl_core::bio_core::stats_ops as dist;

fn normal_sf(z: f64) -> f64 {
    dist::normal_sf(z)
}

fn normal_quantile(p: f64) -> f64 {
    dist::normal_quantile(p)
}

/// Upper tail of chi-squared. `df` need not be whole: the gamma interval of
/// an age-standardised rate has fractional degrees of freedom.
fn chi2_sf(x: f64, df: f64) -> f64 {
    if x <= 0.0 || df <= 0.0 {
        return 1.0;
    }
    dist::regularized_gamma_q(df / 2.0, x / 2.0)
}

fn chi2_cdf(x: f64, df: f64) -> f64 {
    if x <= 0.0 || df <= 0.0 {
        return 0.0;
    }
    dist::regularized_gamma_p(df / 2.0, x / 2.0)
}

/// Chi-squared quantile by bisection on the distribution function, down to
/// neighbouring doubles.
fn chi2_quantile(p: f64, df: f64) -> f64 {
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }
    let mut lo = 0.0;
    let mut hi = df.max(1.0);
    while chi2_cdf(hi, df) < p {
        hi *= 2.0;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if chi2_cdf(mid, df) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn f_sf(f: f64, df1: f64, df2: f64) -> f64 {
    if f <= 0.0 {
        return 1.0;
    }
    let x = df2 / (df2 + df1 * f);
    dist::regularized_incomplete_beta(x, df2 / 2.0, df1 / 2.0).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// R-verified unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn rec_f(val: &Value, key: &str) -> f64 {
        match val {
            Value::Record(map) => match map.get(key) {
                Some(Value::Float(f)) => *f,
                other => panic!("expected Float for {key}, got {other:?}"),
            },
            other => panic!("expected Record, got {other:?}"),
        }
    }

    #[test]
    fn odds_ratio_and_risk_ratio_match_r_epitools() {
        // 2x2 table: exposed=(30, 70), unexposed=(10, 90)
        // R epitools::oddsratio.wald(matrix(c(90, 70, 10, 30), 2, 2))
        // OR = (30*90)/(70*10) = 3.857142857, SE(log OR) = sqrt(1/30+1/70+1/10+1/90) = 0.3984095
        // 95% CI = (1.7666028, 8.4215598)
        let res = call_epi_builtin(
            "odds_ratio",
            vec![
                Value::Int(30),
                Value::Int(70),
                Value::Int(10),
                Value::Int(90),
            ],
        )
        .unwrap();
        assert!((rec_f(&res, "odds_ratio") - 3.857142857).abs() < 1e-6);
        assert!((rec_f(&res, "ci_lower") - 1.7666028).abs() < 1e-5);
        assert!((rec_f(&res, "ci_upper") - 8.4215598).abs() < 1e-5);

        // Risk ratio: (30/100) / (10/100) = 3.0
        // Katz SE = sqrt(70/(30*100) + 90/(10*100)) = sqrt(0.1133333) = 0.3366502
        // 95% CI = (1.5508297, 5.8033451)
        let rr = call_epi_builtin(
            "risk_ratio",
            vec![
                Value::Int(30),
                Value::Int(70),
                Value::Int(10),
                Value::Int(90),
            ],
        )
        .unwrap();
        assert!((rec_f(&rr, "risk_ratio") - 3.0).abs() < 1e-9);
        assert!((rec_f(&rr, "ci_lower") - 1.5508297).abs() < 1e-5);
        assert!((rec_f(&rr, "ci_upper") - 5.8033451).abs() < 1e-5);

        // Haldane-Anscombe zero-cell correction
        let zero_or = call_epi_builtin(
            "odds_ratio",
            vec![Value::Int(0), Value::Int(20), Value::Int(5), Value::Int(15)],
        )
        .unwrap();
        assert!(rec_f(&zero_or, "odds_ratio").is_finite());
        assert!(rec_f(&zero_or, "odds_ratio") > 0.0);

        // Attributable risk: RD = 0.20, AFE = 2/3, NNT = 5.0
        let ar = call_epi_builtin(
            "attributable_risk",
            vec![
                Value::Int(30),
                Value::Int(70),
                Value::Int(10),
                Value::Int(90),
            ],
        )
        .unwrap();
        assert!((rec_f(&ar, "risk_diff") - 0.20).abs() < 1e-9);
        assert!((rec_f(&ar, "afe") - (2.0 / 3.0)).abs() < 1e-9);
        assert!((rec_f(&ar, "nnt") - 5.0).abs() < 1e-9);
    }

    #[test]
    fn mantel_haenszel_matches_r_ucb_admissions() {
        // Canonical R dataset: stats::mantelhaen.test(UCBAdmissions)
        // Strata [Male_Admit, Male_Rej, Female_Admit, Female_Rej] for Depts A..F:
        // R output:
        //   common odds ratio = 0.9046968
        //   95% CI = (0.7719074, 1.0603298)
        //   Mantel-Haenszel X-squared = 1.4269, df = 1, p-value = 0.2323
        let ucb = Value::List(
            vec![
                Value::List(
                    vec![
                        Value::Int(512),
                        Value::Int(313),
                        Value::Int(89),
                        Value::Int(19),
                    ]
                    .into(),
                ),
                Value::List(
                    vec![
                        Value::Int(353),
                        Value::Int(207),
                        Value::Int(17),
                        Value::Int(8),
                    ]
                    .into(),
                ),
                Value::List(
                    vec![
                        Value::Int(120),
                        Value::Int(205),
                        Value::Int(202),
                        Value::Int(391),
                    ]
                    .into(),
                ),
                Value::List(
                    vec![
                        Value::Int(138),
                        Value::Int(279),
                        Value::Int(131),
                        Value::Int(244),
                    ]
                    .into(),
                ),
                Value::List(
                    vec![
                        Value::Int(53),
                        Value::Int(138),
                        Value::Int(94),
                        Value::Int(299),
                    ]
                    .into(),
                ),
                Value::List(
                    vec![
                        Value::Int(22),
                        Value::Int(351),
                        Value::Int(24),
                        Value::Int(317),
                    ]
                    .into(),
                ),
            ]
            .into(),
        );
        let res = call_epi_builtin("mantel_haenszel", vec![ucb]).unwrap();
        assert!((rec_f(&res, "mh_or") - 0.9046968).abs() < 1e-5);
        assert!((rec_f(&res, "ci_lower") - 0.7719074).abs() < 1e-4);
        assert!((rec_f(&res, "ci_upper") - 1.0603298).abs() < 1e-4);
        assert!((rec_f(&res, "cmh_chi2") - 1.4269).abs() < 1e-3);
        assert!((rec_f(&res, "p_value") - 0.2323).abs() < 1e-3);
    }

    #[test]
    fn diagnostic_accuracy_and_poisson_incidence_match_r() {
        // TP=80, FP=20, FN=10, TN=90 => sens=8/9, spec=9/11, ppv=0.8, npv=0.9
        let dx = call_epi_builtin(
            "diagnostic_accuracy",
            vec![
                Value::Int(80),
                Value::Int(20),
                Value::Int(10),
                Value::Int(90),
            ],
        )
        .unwrap();
        assert!((rec_f(&dx, "sensitivity") - (80.0 / 90.0)).abs() < 1e-9);
        assert!((rec_f(&dx, "specificity") - (90.0 / 110.0)).abs() < 1e-9);
        assert!((rec_f(&dx, "ppv") - 0.80).abs() < 1e-9);
        assert!((rec_f(&dx, "npv") - 0.90).abs() < 1e-9);

        // R stats::poisson.test(15, 1000)$conf.int * 1000 = (8.39535, 24.74021)
        let ir = call_epi_builtin(
            "incidence_rate",
            vec![Value::Int(15), Value::Int(1000), Value::Int(1000)],
        )
        .unwrap();
        assert!((rec_f(&ir, "rate") - 15.0).abs() < 1e-9);
        assert!((rec_f(&ir, "ci_lower") - 8.39535).abs() < 1e-3);
        assert!((rec_f(&ir, "ci_upper") - 24.74021).abs() < 1e-3);
    }

    #[test]
    fn age_standardize_survey_and_table1_work_cleanly() {
        // Direct age standardization: 3 strata
        let dsr = call_epi_builtin(
            "age_standardize",
            vec![
                Value::List(vec![Value::Int(10), Value::Int(30), Value::Int(60)].into()),
                Value::List(
                    vec![Value::Int(10_000), Value::Int(10_000), Value::Int(10_000)].into(),
                ),
                Value::List(
                    vec![Value::Int(50_000), Value::Int(30_000), Value::Int(20_000)].into(),
                ),
                Value::Int(100_000),
            ],
        )
        .unwrap();
        // Weights: 0.5, 0.3, 0.2; rates per 100k: 100, 300, 600 => DSR = 50 + 90 + 120 = 260
        assert!((rec_f(&dsr, "adj_rate") - 260.0).abs() < 1e-6);
        assert!(rec_f(&dsr, "ci_lower") < 260.0 && rec_f(&dsr, "ci_upper") > 260.0);

        // Survey mean matching R survey::svymean(~x, svydesign(ids=~1, weights=~w))
        let sm = call_epi_builtin(
            "survey_mean",
            vec![
                Value::List(
                    vec![Value::Float(10.0), Value::Float(20.0), Value::Float(30.0)].into(),
                ),
                Value::List(vec![Value::Float(1.0), Value::Float(2.0), Value::Float(1.0)].into()),
            ],
        )
        .unwrap();
        assert!((rec_f(&sm, "mean") - 20.0).abs() < 1e-9);
        // Kish n_eff = 4^2 / (1+4+1) = 16/6 = 2.6667
        assert!((rec_f(&sm, "n_effective") - (16.0 / 6.0)).abs() < 1e-6);

        // Prevalence (Wilson score CI) matching R prop.test(25, 100, correct=FALSE)
        let prev = call_epi_builtin("prevalence", vec![Value::Int(25), Value::Int(100)]).unwrap();
        assert!((rec_f(&prev, "prevalence") - 0.25).abs() < 1e-9);
        assert!((rec_f(&prev, "ci_lower") - 0.1755265).abs() < 1e-4);
        assert!((rec_f(&prev, "ci_upper") - 0.3429807).abs() < 1e-4);

        // Survey proportion
        let sp = call_epi_builtin(
            "survey_prop",
            vec![
                Value::List(
                    vec![Value::Int(1), Value::Int(0), Value::Int(1), Value::Int(0)].into(),
                ),
                Value::List(
                    vec![
                        Value::Float(2.0),
                        Value::Float(1.0),
                        Value::Float(1.0),
                        Value::Float(2.0),
                    ]
                    .into(),
                ),
            ],
        )
        .unwrap();
        assert!((rec_f(&sp, "proportion") - 0.5).abs() < 1e-9);
        assert!(rec_f(&sp, "ci_lower") >= 0.0 && rec_f(&sp, "ci_upper") <= 1.0);

        // Table 1 stratified by arm
        let tbl = Table::new(
            vec!["arm".into(), "age".into(), "sex".into()],
            vec![
                vec![
                    Value::Str("case".into()),
                    Value::Int(50),
                    Value::Str("F".into()),
                ],
                vec![
                    Value::Str("case".into()),
                    Value::Int(60),
                    Value::Str("F".into()),
                ],
                vec![
                    Value::Str("ctrl".into()),
                    Value::Int(30),
                    Value::Str("M".into()),
                ],
                vec![
                    Value::Str("ctrl".into()),
                    Value::Int(40),
                    Value::Str("M".into()),
                ],
            ],
        );
        let t1 =
            call_epi_builtin("table1", vec![Value::Table(tbl), Value::Str("arm".into())]).unwrap();
        let Value::Table(t1) = t1 else {
            panic!("expected Table from table1()");
        };
        assert_eq!(
            t1.columns,
            vec!["Variable", "Overall", "case", "ctrl", "p_value"]
        );
        assert!(t1.rows.len() >= 4); // n, age, sex: F, sex: M
    }
}
