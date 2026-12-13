//! Copy number variation (CNV) builtins.
//!
//! Functions: log2_ratios, cbs_segment, cn_call, allele_specific_cn, cnv_summary.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};

// ── Registry ─────────────────────────────────────────────────────────

pub fn cnv_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("log2_ratios", Arity::Range(2, 3)),
        ("cbs_segment", Arity::Exact(1)),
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

fn to_f64(v: &Value) -> f64 {
    match v {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        _ => 0.0,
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

/// Welch t-test p-value for two samples.
fn welch_t_pvalue(a: &[f64], b: &[f64]) -> f64 {
    if a.len() < 2 || b.len() < 2 {
        return 1.0;
    }
    let n1 = a.len() as f64;
    let n2 = b.len() as f64;
    let mean1 = a.iter().sum::<f64>() / n1;
    let mean2 = b.iter().sum::<f64>() / n2;
    let var1 = a.iter().map(|&x| (x - mean1).powi(2)).sum::<f64>() / (n1 - 1.0);
    let var2 = b.iter().map(|&x| (x - mean2).powi(2)).sum::<f64>() / (n2 - 1.0);
    let se = (var1 / n1 + var2 / n2).sqrt();
    if se == 0.0 {
        // Neither side varies. Two different constants are as different as
        // data can be; two equal ones are not different at all.
        return if mean1 == mean2 { 1.0 } else { 0.0 };
    }
    let t = (mean1 - mean2).abs() / se;
    // Welch-Satterthwaite df
    let df_num = (var1 / n1 + var2 / n2).powi(2);
    let df_den = (var1 / n1).powi(2) / (n1 - 1.0) + (var2 / n2).powi(2) / (n2 - 1.0);
    let df = if df_den == 0.0 { 1.0 } else { df_num / df_den };
    (2.0 * bl_core::bio_core::stats_ops::students_t_sf(t, df)).min(1.0)
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.iter().sum::<f64>() / v.len() as f64
}

// ── CBS segmentation ─────────────────────────────────────────────────

struct Segment {
    start: usize,
    end: usize, // exclusive
}

fn cbs_recursive(ratios: &[f64], offset: usize, segments: &mut Vec<Segment>) {
    let n = ratios.len();
    if n < 5 {
        segments.push(Segment {
            start: offset,
            end: offset + n,
        });
        return;
    }

    // Find split point minimising within-segment variance
    let mut best_split = None;
    let mut best_score = f64::INFINITY;

    for split in 2..(n - 2) {
        let left = &ratios[..split];
        let right = &ratios[split..];
        let n_l = left.len() as f64;
        let n_r = right.len() as f64;
        let var_l: f64 = {
            let m = mean(left);
            left.iter().map(|&x| (x - m).powi(2)).sum::<f64>() / n_l
        };
        let var_r: f64 = {
            let m = mean(right);
            right.iter().map(|&x| (x - m).powi(2)).sum::<f64>() / n_r
        };
        let score = var_l * n_l + var_r * n_r;
        if score < best_score {
            best_score = score;
            best_split = Some(split);
        }
    }

    if let Some(split) = best_split {
        let left = &ratios[..split];
        let right = &ratios[split..];
        let p = welch_t_pvalue(left, right);
        if p < 0.05 {
            cbs_recursive(left, offset, segments);
            cbs_recursive(right, offset + split, segments);
            return;
        }
    }

    segments.push(Segment {
        start: offset,
        end: offset + n,
    });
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

fn builtin_cbs_segment(args: Vec<Value>) -> Result<Value> {
    let ratios = require_f64_list(&args[0], "cbs_segment")?;

    let mut raw_segments: Vec<Segment> = Vec::new();
    cbs_recursive(&ratios, 0, &mut raw_segments);
    raw_segments.sort_by_key(|s| s.start);

    // Merge adjacent segments whose means differ by < 0.1
    let mut merged: Vec<(usize, usize, f64)> = Vec::new(); // (start, end, mean)
    for seg in &raw_segments {
        let seg_mean = mean(&ratios[seg.start..seg.end]);
        if let Some(last) = merged.last_mut() {
            if (last.2 - seg_mean).abs() < 0.1 {
                last.1 = seg.end;
                let slice = &ratios[last.0..last.1];
                last.2 = mean(slice);
                continue;
            }
        }
        merged.push((seg.start, seg.end, seg_mean));
    }

    let col_names = vec![
        "start".to_string(),
        "end".to_string(),
        "mean_ratio".to_string(),
        "n_bins".to_string(),
    ];
    let rows: Vec<Vec<Value>> = merged
        .into_iter()
        .map(|(s, e, m)| {
            vec![
                Value::Int(s as i64),
                Value::Int(e as i64),
                Value::Float(m),
                Value::Int((e - s) as i64),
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
            let minor_cn =
                ((total_cn as f64 * minor_allele_frac).round() as i64).clamp(0, total_cn);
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
        let start = to_f64(&row[start_col]) as i64;
        let end = to_f64(&row[end_col]) as i64;
        let ratio = to_f64(&row[ratio_col]);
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
