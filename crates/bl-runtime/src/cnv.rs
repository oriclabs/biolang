//! Copy number variation (CNV) builtins.
//!
//! Functions: log2_ratios, cbs_segment, cn_call, allele_specific_cn, cnv_summary.

use bl_core::bio_core::cbs::{self, CbsOptions};
use bl_core::bio_core::parallel::Run;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};

// ── Registry ─────────────────────────────────────────────────────────

pub fn cnv_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("log2_ratios", Arity::Range(2, 3)),
        ("cbs_segment", Arity::Range(1, 2)),
        ("cn_call", Arity::Exact(2)),
        ("allele_specific_cn", Arity::Exact(2)),
        ("cnv_summary", Arity::Exact(1)),
    ]
}

pub fn is_cnv_builtin(name: &str) -> bool {
    matches!(
        name,
        "log2_ratios" | "cbs_segment" | "cn_call" | "allele_specific_cn" | "cnv_summary"
    )
}

pub fn call_cnv_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "log2_ratios" => builtin_log2_ratios(args),
        "cbs_segment" => builtin_cbs_segment(args),
        "cn_call" => builtin_cn_call(args),
        "allele_specific_cn" => builtin_allele_specific_cn(args),
        "cnv_summary" => builtin_cnv_summary(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown cnv builtin '{name}'"),
            None,
        )),
    }
}

// ── Helpers ──────────────────────────────────────────────────────────

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a Table> {
    match val {
        Value::Table(t) => Ok(t),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Table"),
            None,
        )),
    }
}

fn require_f64_list(val: &Value, func: &str) -> Result<Vec<f64>> {
    match val {
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Float(f) => Ok(*f),
                Value::Int(n) => Ok(*n as f64),
                _ => Err(BioLangError::type_error(
                    format!("{func}() list must contain Float|Int"),
                    None,
                )),
            })
            .collect(),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires List"),
            None,
        )),
    }
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.iter().sum::<f64>() / v.len() as f64
}

// ── log2_ratios ──────────────────────────────────────────────────────

fn builtin_log2_ratios(args: Vec<Value>) -> Result<Value> {
    let tumor = require_f64_list(&args[0], "log2_ratios")?;
    let normal = require_f64_list(&args[1], "log2_ratios")?;
    if tumor.len() != normal.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "log2_ratios(): tumor length {} != normal length {}",
                tumor.len(),
                normal.len()
            ),
            None,
        ));
    }
    // A pseudocount of 1 is added to both depths by default so that an empty
    // bin has a ratio; it pulls low-depth bins toward 0. Pass 0 as the third
    // argument for the plain ratio.
    let pseudocount = match args.get(2) {
        Some(Value::Int(n)) => *n as f64,
        Some(Value::Float(f)) => *f,
        Some(_) => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "log2_ratios(): the pseudocount must be a number".to_string(),
                None,
            ))
        }
        None => 1.0,
    };
    if pseudocount < 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "log2_ratios(): the pseudocount cannot be negative".to_string(),
            None,
        ));
    }
    if tumor
        .iter()
        .chain(normal.iter())
        .any(|&depth| depth + pseudocount <= 0.0)
    {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "log2_ratios(): a bin has zero depth, so its ratio is undefined without a pseudocount"
                .to_string(),
            None,
        ));
    }
    let result: Vec<Value> = tumor
        .iter()
        .zip(normal.iter())
        .map(|(&t, &n)| Value::Float(((t + pseudocount) / (n + pseudocount)).log2()))
        .collect();
    Ok(Value::List((result).into()))
}

// ── cbs_segment ──────────────────────────────────────────────────────

/// Circular binary segmentation (Olshen et al. 2004). Bins without a ratio
/// (nil or NaN) belong to the segment before them and count in neither its
/// mean nor `n_bins`.
fn builtin_cbs_segment(args: Vec<Value>) -> Result<Value> {
    let wrong = |message: String| BioLangError::type_error(message, None);
    let Value::List(items) = &args[0] else {
        return Err(wrong("cbs_segment() requires List".into()));
    };
    let mut options = CbsOptions::default();
    match args.get(1) {
        None | Some(Value::Nil) => {}
        Some(Value::Record(given) | Value::Map(given)) => {
            for (name, value) in given.iter() {
                let whole = || value.as_whole().filter(|n| *n >= 0);
                match name.as_str() {
                    "alpha" => {
                        options.alpha = value
                            .as_float()
                            .filter(|alpha| *alpha > 0.0 && *alpha < 1.0)
                            .ok_or_else(|| {
                                wrong(format!(
                                    "cbs_segment() alpha must be between 0 and 1, got {value}"
                                ))
                            })?
                    }
                    "min_width" => {
                        options.min_width =
                            whole().filter(|n| *n >= 1).ok_or_else(|| {
                                wrong(format!(
                                    "cbs_segment() min_width must be 1 or more, got {value}"
                                ))
                            })? as usize
                    }
                    "seed" => {
                        options.seed = whole().ok_or_else(|| {
                            wrong(format!(
                                "cbs_segment() seed must be a whole number, got {value}"
                            ))
                        })? as u64
                    }
                    other => {
                        return Err(wrong(format!(
                            "cbs_segment(): unknown option '{other}'; the options are alpha, min_width, seed"
                        )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(wrong(format!(
                "cbs_segment(): options must be a Record, got {}",
                other.type_of()
            )))
        }
    }
    let mut ratios = Vec::with_capacity(items.len());
    let mut bins = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        match item {
            Value::Nil => continue,
            Value::Float(ratio) if ratio.is_nan() => continue,
            Value::Float(ratio) if ratio.is_finite() => ratios.push(*ratio),
            Value::Int(ratio) => ratios.push(*ratio as f64),
            other => {
                return Err(wrong(format!(
                    "cbs_segment(): bin {} has no finite ratio: {other}",
                    i + 1
                )))
            }
        }
        bins.push(i);
    }
    let segments = if ratios.is_empty() {
        Vec::new()
    } else {
        cbs::segment(&ratios, &options, &Run::new(&crate::interrupt::stopper()))
            .map_err(|message| BioLangError::runtime(ErrorKind::TypeError, message, None))?
    };

    let col_names = vec![
        "start".to_string(),
        "end".to_string(),
        "mean_ratio".to_string(),
        "n_bins".to_string(),
    ];
    // The first bin of the profile and the last belong to a segment as well.
    let bin = |i: usize| match i {
        0 => 0,
        _ => bins.get(i).copied().unwrap_or(items.len()) as i64,
    };
    let rows: Vec<Vec<Value>> = segments
        .into_iter()
        .map(|(from, to)| {
            vec![
                Value::Int(bin(from)),
                Value::Int(bin(to)),
                Value::Float(mean(&ratios[from..to])),
                Value::Int((to - from) as i64),
            ]
        })
        .collect();

    Ok(Value::Table(Table::new(col_names, rows)))
}

// ── cn_call ──────────────────────────────────────────────────────────

fn builtin_cn_call(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "cn_call")?.clone();
    let ploidy = match &args[1] {
        Value::Int(n) => *n as f64,
        Value::Float(f) => *f,
        _ => {
            return Err(BioLangError::type_error(
                "cn_call() ploidy must be Int|Float",
                None,
            ))
        }
    };

    let mean_ratio_col = table
        .columns
        .iter()
        .position(|c| c == "mean_ratio")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                "cn_call(): column 'mean_ratio' not found".to_string(),
                None,
            )
        })?;

    let mut out_columns = table.columns.clone();
    out_columns.push("copy_number".to_string());

    let rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .map(|row| {
            // A segment without a ratio has no copy number; it got 2.
            let copies = row[mean_ratio_col]
                .as_float()
                .filter(|ratio| !ratio.is_nan())
                .map(|ratio| (ploidy * 2f64.powf(ratio)).round() as i64);
            let mut new_row = row.clone();
            new_row.push(copies.map_or(Value::Nil, |n| Value::Int(n.clamp(0, 8))));
            new_row
        })
        .collect();

    Ok(Value::Table(Table::new(out_columns, rows)))
}

// ── allele_specific_cn ───────────────────────────────────────────────

fn builtin_allele_specific_cn(args: Vec<Value>) -> Result<Value> {
    let baf = require_f64_list(&args[0], "allele_specific_cn")?;
    let ratio = require_f64_list(&args[1], "allele_specific_cn")?;
    if baf.len() != ratio.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "allele_specific_cn(): baf length {} != ratio length {}",
                baf.len(),
                ratio.len()
            ),
            None,
        ));
    }

    let col_names = vec![
        "total_cn".to_string(),
        "major_cn".to_string(),
        "minor_cn".to_string(),
        "baf".to_string(),
        "log2_ratio".to_string(),
    ];

    let rows: Vec<Vec<Value>> = baf
        .iter()
        .zip(ratio.iter())
        .map(|(&b, &r)| {
            let total_cn = ((2.0 * 2f64.powf(r)).round() as i64).clamp(0, 8);
            let minor_allele_frac = b.min(1.0 - b);
            // At most half the copies: rounding 3 x 0.5 up gave minor 2 and
            // major 1, and the major allele is by definition the larger.
            let minor_cn =
                ((total_cn as f64 * minor_allele_frac).round() as i64).clamp(0, total_cn / 2);
            let major_cn = total_cn - minor_cn;
            vec![
                Value::Int(total_cn),
                Value::Int(major_cn),
                Value::Int(minor_cn),
                Value::Float(b),
                Value::Float(r),
            ]
        })
        .collect();

    Ok(Value::Table(Table::new(col_names, rows)))
}

// ── cnv_summary ──────────────────────────────────────────────────────

fn builtin_cnv_summary(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "cnv_summary")?;

    let start_col = table
        .columns
        .iter()
        .position(|c| c == "start")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                "cnv_summary(): column 'start' not found".to_string(),
                None,
            )
        })?;
    let end_col = table
        .columns
        .iter()
        .position(|c| c == "end")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                "cnv_summary(): column 'end' not found".to_string(),
                None,
            )
        })?;
    let ratio_col = table
        .columns
        .iter()
        .position(|c| c == "mean_ratio")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                "cnv_summary(): column 'mean_ratio' not found".to_string(),
                None,
            )
        })?;

    let n_segments = table.rows.len() as i64;
    let mut total_bins = 0i64;
    let mut amplified = 0i64;
    let mut deleted = 0i64;
    let mut ratio_sum = 0.0f64;

    for row in table.rows.iter() {
        let number = |c: usize| bl_core::bio_rows::known_number(&row[c], "cnv_summary");
        let start = number(start_col)? as i64;
        let end = number(end_col)? as i64;
        let ratio = number(ratio_col)?;
        let n_bins = (end - start).max(0);
        total_bins += n_bins;
        ratio_sum += ratio * n_bins as f64;
        // The same rule cn_call uses for a diploid genome: the copy number
        // is 2 * 2^ratio rounded, and anything other than 2 is altered.
        let copies = (2.0 * 2f64.powf(ratio)).round();
        if copies > 2.0 {
            amplified += n_bins;
        }
        if copies < 2.0 {
            deleted += n_bins;
        }
    }

    let mean_ratio = if total_bins > 0 {
        ratio_sum / total_bins as f64
    } else {
        0.0
    };
    let fraction_altered = if total_bins > 0 {
        (amplified + deleted) as f64 / total_bins as f64
    } else {
        0.0
    };

    let mut fields = RecordMap::new();
    fields.insert("n_segments".to_string(), Value::Int(n_segments));
    fields.insert("n_bins_amplified".to_string(), Value::Int(amplified));
    fields.insert("n_bins_deleted".to_string(), Value::Int(deleted));
    fields.insert("mean_ratio".to_string(), Value::Float(mean_ratio));
    fields.insert(
        "fraction_altered".to_string(),
        Value::Float(fraction_altered),
    );
    Ok(Value::Record((fields).into()))
}
