//! Variable dictionary & SPSS/Stata-style table metadata builtins.
//!
//! Attaches variable labels, value labels, declared user-missing codes/ranges,
//! and measurement levels (`nominal`, `ordinal`, `scale`) directly to [`Table`]
//! values via [`bl_core::value::TableMeta`]. All operations are pure,
//! copy-on-write, and WASM-safe.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, MeasureLevel, MissingSpec, RecordMap, Table, Value};

pub fn table_meta_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("set_dataset_label", Arity::Exact(2)),
        ("set_var_label", Arity::Range(2, 3)),
        ("set_value_labels", Arity::Exact(3)),
        ("set_missing", Arity::Exact(3)),
        ("set_measure", Arity::Exact(3)),
        ("apply_missing", Arity::Exact(1)),
        ("decode_labels", Arity::Range(1, 2)),
        ("codebook", Arity::Exact(1)),
        ("col_meta", Arity::Exact(2)),
    ]
}

pub fn is_table_meta_builtin(name: &str) -> bool {
    matches!(
        name,
        "set_dataset_label"
            | "set_var_label"
            | "set_value_labels"
            | "set_missing"
            | "set_measure"
            | "apply_missing"
            | "decode_labels"
            | "codebook"
            | "col_meta"
    )
}

pub fn call_table_meta_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "set_dataset_label" => builtin_set_dataset_label(args),
        "set_var_label" => builtin_set_var_label(args),
        "set_value_labels" => builtin_set_value_labels(args),
        "set_missing" => builtin_set_missing(args),
        "set_measure" => builtin_set_measure(args),
        "apply_missing" => builtin_apply_missing(args),
        "decode_labels" => builtin_decode_labels(args),
        "codebook" => builtin_codebook(args),
        "col_meta" => builtin_col_meta(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown table metadata builtin '{name}'"),
            None,
        )),
    }
}

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a Table> {
    match val {
        Value::Table(t) => Ok(t),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Table, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_str<'a>(val: &'a Value, func: &str, param: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}(): {param} must be Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_column_exists(table: &Table, col: &str, func: &str) -> Result<()> {
    if table.col_index(col).is_some() {
        Ok(())
    } else {
        Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("{func}(): column '{col}' not found"),
            None,
        ))
    }
}

fn builtin_set_dataset_label(args: Vec<Value>) -> Result<Value> {
    let mut table = require_table(&args[0], "set_dataset_label")?.clone();
    let label = require_str(&args[1], "set_dataset_label", "label")?;
    let meta = table.meta_mut();
    meta.dataset_label = if label.is_empty() {
        None
    } else {
        Some(label.to_string())
    };
    Ok(Value::Table(table))
}

fn builtin_set_var_label(args: Vec<Value>) -> Result<Value> {
    let mut table = require_table(&args[0], "set_var_label")?.clone();
    if args.len() == 2 {
        let map = match &args[1] {
            Value::Record(m) | Value::Map(m) => m,
            other => {
                return Err(BioLangError::type_error(
                    format!(
                        "set_var_label(table, map): second argument must be Record/Map, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        };
        for (col, val) in map.iter() {
            require_column_exists(&table, col, "set_var_label")?;
            let label = require_str(val, "set_var_label", col)?;
            let entry = table.meta_mut().columns.entry(col.clone()).or_default();
            entry.label = if label.is_empty() {
                None
            } else {
                Some(label.to_string())
            };
        }
        return Ok(Value::Table(table));
    }

    let col = require_str(&args[1], "set_var_label", "col")?.to_string();
    let label = require_str(&args[2], "set_var_label", "label")?;
    require_column_exists(&table, &col, "set_var_label")?;
    let entry = table.meta_mut().columns.entry(col).or_default();
    entry.label = if label.is_empty() {
        None
    } else {
        Some(label.to_string())
    };
    Ok(Value::Table(table))
}

fn builtin_set_value_labels(args: Vec<Value>) -> Result<Value> {
    let mut table = require_table(&args[0], "set_value_labels")?.clone();
    let col = require_str(&args[1], "set_value_labels", "col")?.to_string();
    require_column_exists(&table, &col, "set_value_labels")?;

    let map = match &args[2] {
        Value::Record(m) | Value::Map(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "set_value_labels(): labels must be a Record or Map, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let mut parsed = bl_core::value::ValueLabelMap::new();
    for (k, v) in map.iter() {
        let label = match v {
            Value::Str(s) => s.clone(),
            other => other.to_string(),
        };
        parsed.insert(k.clone(), label);
    }
    let entry = table.meta_mut().columns.entry(col).or_default();
    entry.value_labels = parsed;
    Ok(Value::Table(table))
}

fn parse_missing_item(val: &Value, func: &str) -> Result<MissingSpec> {
    match val {
        Value::Int(_) | Value::Float(_) | Value::Str(_) | Value::Bool(_) => {
            Ok(MissingSpec::Value(val.clone()))
        }
        Value::Range {
            start,
            end,
            inclusive,
        } => {
            let hi = if *inclusive {
                *end
            } else {
                end.saturating_sub(1)
            };
            let (low, high) = if *start <= hi {
                (*start as f64, hi as f64)
            } else {
                (hi as f64, *start as f64)
            };
            Ok(MissingSpec::Range { low, high })
        }
        Value::Record(m) | Value::Map(m) => {
            let low = match m.get("low").or_else(|| m.get("min")) {
                Some(Value::Int(i)) => *i as f64,
                Some(Value::Float(f)) if f.is_finite() => *f,
                _ => {
                    return Err(BioLangError::type_error(
                        format!("{func}(): range record requires numeric 'low' and 'high'"),
                        None,
                    ))
                }
            };
            let high = match m.get("high").or_else(|| m.get("max")) {
                Some(Value::Int(i)) => *i as f64,
                Some(Value::Float(f)) if f.is_finite() => *f,
                _ => {
                    return Err(BioLangError::type_error(
                        format!("{func}(): range record requires numeric 'low' and 'high'"),
                        None,
                    ))
                }
            };
            let (low, high) = if low <= high {
                (low, high)
            } else {
                (high, low)
            };
            Ok(MissingSpec::Range { low, high })
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}(): missing code must be Int, Float, Str, Bool, Range, or List, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn builtin_set_missing(args: Vec<Value>) -> Result<Value> {
    let mut table = require_table(&args[0], "set_missing")?.clone();
    let col = require_str(&args[1], "set_missing", "col")?.to_string();
    require_column_exists(&table, &col, "set_missing")?;

    let specs = match &args[2] {
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(parse_missing_item(item, "set_missing")?);
            }
            out
        }
        Value::Nil => Vec::new(),
        single => vec![parse_missing_item(single, "set_missing")?],
    };

    let entry = table.meta_mut().columns.entry(col).or_default();
    entry.missing_values = specs;
    Ok(Value::Table(table))
}

fn builtin_set_measure(args: Vec<Value>) -> Result<Value> {
    let mut table = require_table(&args[0], "set_measure")?.clone();
    let col = require_str(&args[1], "set_measure", "col")?.to_string();
    let level_str = require_str(&args[2], "set_measure", "measure")?;
    require_column_exists(&table, &col, "set_measure")?;

    let measure = MeasureLevel::parse(level_str).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "set_measure(): invalid measurement level '{level_str}', expected 'nominal', 'ordinal', or 'scale'"
            ),
            None,
        )
    })?;

    let entry = table.meta_mut().columns.entry(col).or_default();
    entry.measure = Some(measure);
    Ok(Value::Table(table))
}

fn builtin_apply_missing(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "apply_missing")?;
    Ok(Value::Table(table.apply_missing()))
}

fn builtin_decode_labels(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "decode_labels")?;
    let target_cols: Option<Vec<String>> = match args.get(1) {
        None | Some(Value::Nil) => None,
        Some(Value::Str(s)) => {
            require_column_exists(table, s, "decode_labels")?;
            Some(vec![s.clone()])
        }
        Some(Value::List(items)) => {
            let mut cols = Vec::with_capacity(items.len());
            for item in items.iter() {
                let name = require_str(item, "decode_labels", "cols")?;
                require_column_exists(table, name, "decode_labels")?;
                cols.push(name.to_string());
            }
            Some(cols)
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "decode_labels(): cols must be Str or List[Str], got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    Ok(Value::Table(table.decode_labels(target_cols.as_deref())))
}

/// `codebook(table)` -> SPSS Variable View / dataset dictionary Table.
fn builtin_codebook(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "codebook")?;
    let dtypes = table.column_types();
    let mut rows = Vec::with_capacity(table.columns.len());

    for (ci, col) in table.columns.iter().enumerate() {
        let cm = table.col_meta(col);
        let label = cm.and_then(|m| m.label.clone()).unwrap_or_default();
        let measure = cm
            .and_then(|m| m.measure.map(|lv| lv.as_str()))
            .unwrap_or_else(|| match dtypes[ci] {
                "int" | "dbl" => {
                    if cm.map(|m| !m.value_labels.is_empty()).unwrap_or(false) {
                        "nominal"
                    } else {
                        "scale"
                    }
                }
                _ => "nominal",
            });

        let mut n_valid: i64 = 0;
        let mut n_missing: i64 = 0;
        for row in table.rows.iter() {
            match row.get(ci) {
                Some(v) if !table.is_missing(ci, v) => n_valid += 1,
                _ => n_missing += 1,
            }
        }

        let missing_codes = cm
            .map(|m| {
                m.missing_values
                    .iter()
                    .map(|spec| spec.display_short())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();

        let value_labels = cm
            .map(|m| {
                let total = m.value_labels.len();
                let preview: Vec<String> = m
                    .value_labels
                    .iter()
                    .take(6)
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                if total > 6 {
                    format!("{} (+{} more)", preview.join("; "), total - 6)
                } else {
                    preview.join("; ")
                }
            })
            .unwrap_or_default();

        rows.push(vec![
            Value::Str(col.clone()),
            Value::Str(dtypes[ci].to_string()),
            Value::Str(measure.to_string()),
            Value::Str(label),
            Value::Int(n_valid),
            Value::Int(n_missing),
            Value::Str(missing_codes),
            Value::Str(value_labels),
        ]);
    }

    Ok(Value::Table(
        Table::new(
            vec![
                "column".into(),
                "dtype".into(),
                "measure".into(),
                "label".into(),
                "n_valid".into(),
                "n_missing".into(),
                "missing_codes".into(),
                "value_labels".into(),
            ],
            rows,
        )
        // The codebook carries the dataset label, so printing it shows the label.
        .with_meta(dataset_label_only(table)),
    ))
}

/// A variable dictionary holding only `table`'s dataset label, if it has one.
fn dataset_label_only(table: &Table) -> Option<std::sync::Arc<bl_core::value::TableMeta>> {
    let label = table.meta.as_ref()?.dataset_label.clone()?;
    Some(std::sync::Arc::new(bl_core::value::TableMeta {
        dataset_label: Some(label),
        columns: Default::default(),
    }))
}

/// `col_meta(table, col)` -> Record with variable dictionary details for one column.
fn builtin_col_meta(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "col_meta")?;
    let col = require_str(&args[1], "col_meta", "col")?;
    require_column_exists(table, col, "col_meta")?;

    let cm = table.col_meta(col);
    let mut rec = RecordMap::new();
    rec.insert("column".into(), Value::Str(col.to_string()));
    rec.insert(
        "label".into(),
        cm.and_then(|m| m.label.clone())
            .map(Value::Str)
            .unwrap_or(Value::Nil),
    );
    rec.insert(
        "measure".into(),
        cm.and_then(|m| m.measure.map(|lv| Value::Str(lv.as_str().to_string())))
            .unwrap_or(Value::Nil),
    );

    let mut vl_map = RecordMap::new();
    if let Some(m) = cm {
        for (k, v) in &m.value_labels {
            vl_map.insert(k.clone(), Value::Str(v.clone()));
        }
    }
    rec.insert("value_labels".into(), Value::Map(vl_map.into()));

    let mv_list: Vec<Value> = cm
        .map(|m| {
            m.missing_values
                .iter()
                .map(|spec| match spec {
                    MissingSpec::Value(v) => v.clone(),
                    MissingSpec::Range { low, high } => {
                        let mut r = RecordMap::new();
                        r.insert("low".into(), Value::Float(*low));
                        r.insert("high".into(), Value::Float(*high));
                        Value::Record(r.into())
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    rec.insert("missing_values".into(), Value::List(mv_list.into()));

    Ok(Value::Record(rec.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::epi::call_epi_builtin;
    use crate::table_ops::call_table_builtin;

    fn sample_survey_table() -> Value {
        // Public-health survey with coded sex (1=Male, 2=Female, 9=Refused)
        // and systolic BP with 999=Refused.
        let t = Table::new(
            vec!["arm".into(), "sex".into(), "sbp".into()],
            vec![
                vec![Value::Int(1), Value::Int(1), Value::Int(120)],
                vec![Value::Int(1), Value::Int(2), Value::Int(140)],
                vec![Value::Int(1), Value::Int(9), Value::Int(999)], // refused!
                vec![Value::Int(2), Value::Int(1), Value::Int(110)],
                vec![Value::Int(2), Value::Int(2), Value::Int(130)],
            ],
        );
        let t = call_table_meta_builtin(
            "set_var_label",
            vec![
                Value::Table(t),
                Value::Str("sbp".into()),
                Value::Str("Systolic BP (mmHg)".into()),
            ],
        )
        .unwrap();
        let mut arm_lbls = RecordMap::new();
        arm_lbls.insert("1".into(), Value::Str("Treatment".into()));
        arm_lbls.insert("2".into(), Value::Str("Control".into()));
        let t = call_table_meta_builtin(
            "set_value_labels",
            vec![t, Value::Str("arm".into()), Value::Map(arm_lbls.into())],
        )
        .unwrap();
        let mut sex_lbls = RecordMap::new();
        sex_lbls.insert("1".into(), Value::Str("Male".into()));
        sex_lbls.insert("2".into(), Value::Str("Female".into()));
        sex_lbls.insert("9".into(), Value::Str("Refused".into()));
        let t = call_table_meta_builtin(
            "set_value_labels",
            vec![t, Value::Str("sex".into()), Value::Map(sex_lbls.into())],
        )
        .unwrap();
        let t = call_table_meta_builtin(
            "set_missing",
            vec![t, Value::Str("sex".into()), Value::Int(9)],
        )
        .unwrap();
        let t = call_table_meta_builtin(
            "set_missing",
            vec![
                t,
                Value::Str("sbp".into()),
                Value::List(vec![Value::Int(998), Value::Int(999)].into()),
            ],
        )
        .unwrap();
        call_table_meta_builtin(
            "set_measure",
            vec![t, Value::Str("sbp".into()), Value::Str("scale".into())],
        )
        .unwrap()
    }

    #[test]
    fn declared_missing_codes_are_excluded_from_means_describe_and_table1() {
        let t = sample_survey_table();

        // Without missing-code awareness, mean(120, 140, 999, 110, 130) would be 299.8!
        // With 999 declared missing, mean(120, 140, 110, 130) MUST be 125.0.
        let mean =
            call_table_builtin("col_mean", vec![t.clone(), Value::Str("sbp".into())]).unwrap();
        match mean {
            Value::Float(v) => assert!((v - 125.0).abs() < 1e-9, "got {v}"),
            other => panic!("expected Float, got {other:?}"),
        }

        // describe() must report null_count = 1 and mean = 125.0 for sbp
        let desc = call_table_builtin("describe", vec![t.clone()]).unwrap();
        let Value::Table(dt) = desc else {
            panic!("expected Table from describe()");
        };
        let sbp_row = dt
            .rows
            .iter()
            .find(|r| r[0] == Value::Str("sbp".into()))
            .unwrap();
        assert_eq!(sbp_row[3], Value::Int(1)); // null_count includes declared missing 999
        match sbp_row[4] {
            Value::Float(m) => assert!((m - 125.0).abs() < 1e-9),
            _ => panic!("expected float mean"),
        }

        // codebook() summarizes variable dictionary
        let cb = call_table_meta_builtin("codebook", vec![t.clone()]).unwrap();
        let Value::Table(cbt) = cb else {
            panic!("expected Table from codebook()");
        };
        assert_eq!(cbt.num_rows(), 3);
        let sbp_cb = cbt
            .rows
            .iter()
            .find(|r| r[0] == Value::Str("sbp".into()))
            .unwrap();
        assert_eq!(sbp_cb[2], Value::Str("scale".into()));
        assert_eq!(sbp_cb[3], Value::Str("Systolic BP (mmHg)".into()));
        assert_eq!(sbp_cb[4], Value::Int(4)); // n_valid
        assert_eq!(sbp_cb[5], Value::Int(1)); // n_missing

        // table1() decodes arm & sex value labels, treats coded sex as categorical,
        // excludes 9 (Refused) and 999 (Refused), and uses the variable label for sbp.
        let t1 = call_epi_builtin("table1", vec![t.clone(), Value::Str("arm".into())]).unwrap();
        let Value::Table(t1) = t1 else {
            panic!("expected Table from table1()");
        };
        assert_eq!(
            t1.columns,
            vec!["Variable", "Overall", "Control", "Treatment", "p_value"]
        );
        let var_names: Vec<String> = t1
            .rows
            .iter()
            .map(|r| match &r[0] {
                Value::Str(s) => s.clone(),
                other => other.to_string(),
            })
            .collect();
        assert!(var_names.iter().any(|s| s.contains("Systolic BP (mmHg)")));
        assert!(var_names.iter().any(|s| s.starts_with("sex: Male")));
        assert!(var_names.iter().any(|s| s.starts_with("sex: Female")));
        assert!(!var_names.iter().any(|s| s.contains("Refused")));
        // Overall sbp mean must be 125.0, not 299.8
        let sbp_t1 = t1
            .rows
            .iter()
            .find(|r| format!("{}", r[0]).contains("Systolic BP"))
            .unwrap();
        assert!(format!("{}", sbp_t1[1]).starts_with("125.00"));

        // decode_labels() replaces coded integers with labels and missing codes with Nil
        let decoded = call_table_meta_builtin("decode_labels", vec![t]).unwrap();
        let Value::Table(dec) = decoded else {
            panic!("expected Table from decode_labels()");
        };
        assert_eq!(dec.rows[0][1], Value::Str("Male".into()));
        assert_eq!(dec.rows[1][1], Value::Str("Female".into()));
        assert_eq!(dec.rows[2][1], Value::Nil);
    }

    #[test]
    fn metadata_survives_select_and_rename() {
        let t = sample_survey_table();
        let selected = call_table_builtin(
            "select",
            vec![t, Value::Str("sbp".into()), Value::Str("sex".into())],
        )
        .unwrap();
        let renamed = call_table_builtin(
            "rename",
            vec![
                selected,
                Value::Str("sbp".into()),
                Value::Str("bp_sys".into()),
            ],
        )
        .unwrap();
        let mean =
            call_table_builtin("col_mean", vec![renamed, Value::Str("bp_sys".into())]).unwrap();
        match mean {
            Value::Float(v) => assert!((v - 125.0).abs() < 1e-9),
            other => panic!("expected Float, got {other:?}"),
        }
    }
}
