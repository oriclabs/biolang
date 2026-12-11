use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

/// Returns the list of (name, arity) for all table operation builtins.
pub fn table_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        // Structure
        ("select", Arity::AtLeast(2)),
        ("drop_cols", Arity::AtLeast(2)),
        ("rename", Arity::Exact(3)),
        ("ncol", Arity::Exact(1)),
        ("nrow", Arity::Exact(1)),
        ("colnames", Arity::Exact(1)),
        ("to_records", Arity::Exact(1)),
        ("from_records", Arity::Exact(1)),
        ("from_table", Arity::Exact(1)), // alias for to_records
        // Row operations
        ("sample", Arity::Range(1, 2)),
        ("arrange", Arity::AtLeast(2)),
        ("distinct", Arity::Range(1, 2)),
        // Null handling
        ("fill_null", Arity::Exact(2)),
        ("drop_null", Arity::Range(1, 2)),
        // Aggregation
        ("group_by", Arity::Exact(2)),
        ("count_by", Arity::Exact(2)),
        ("filter_by", Arity::Exact(4)),
        ("multi_filter_by", Arity::AtLeast(4)),
        ("count_where", Arity::Exact(4)),
        ("variant_summary", Arity::Range(1, 2)),
        ("classify_variants", Arity::Exact(1)),
        ("value_counts", Arity::Exact(2)),
        ("describe", Arity::Exact(1)),
        ("glimpse", Arity::Exact(1)),
        // Combine
        ("bio_join", Arity::Range(2, 4)),
        ("concat", Arity::AtLeast(2)),
        ("bind_cols", Arity::AtLeast(2)),
        ("inner_join", Arity::Exact(3)),
        ("left_join", Arity::Exact(3)),
        ("right_join", Arity::Exact(3)),
        ("outer_join", Arity::Exact(3)),
        ("cross_join", Arity::Exact(2)),
        ("anti_join", Arity::Exact(3)),
        ("semi_join", Arity::Exact(3)),
        // Reshape
        ("explode", Arity::Exact(2)),
        ("pivot_longer", Arity::Exact(4)),
        ("pivot_wider", Arity::Exact(3)),
        // Window functions
        ("row_number", Arity::Range(1, 2)),
        ("lag", Arity::Range(2, 4)),
        ("lead", Arity::Range(2, 4)),
        ("cumsum", Arity::Range(1, 3)),
        ("cummax", Arity::Range(2, 3)),
        ("cummin", Arity::Range(2, 3)),
        ("rolling_mean", Arity::Range(3, 4)),
        ("rolling_sum", Arity::Range(3, 4)),
        // Column extraction & aggregation
        ("col_values", Arity::Exact(2)),
        ("col_mean", Arity::Exact(2)),
        ("col_sum", Arity::Exact(2)),
        ("col_stdev", Arity::Exact(2)),
        ("col_min", Arity::Exact(2)),
        ("col_max", Arity::Exact(2)),
        ("group_stats", Arity::Exact(3)),
        // Display
        ("col_width", Arity::Exact(2)),
        // I/O
        // BED interval arithmetic
        ("bed_intersect", Arity::Range(2, 3)),
        ("bed_subtract", Arity::Exact(2)),
        ("bed_merge", Arity::Range(1, 2)),
        ("bed_closest", Arity::Exact(2)),
        // Table statistics & reshaping
        ("cross_tab", Arity::Range(3, 4)),
        ("rank_col", Arity::Range(2, 3)),
        ("cumsum_col", Arity::Exact(2)),
        ("unnest", Arity::Exact(2)),
    ]
}

/// Check if a name is a known table builtin.
pub fn is_table_builtin(name: &str) -> bool {
    matches!(
        name,
        "select"
            | "drop_cols"
            | "rename"
            | "ncol"
            | "nrow"
            | "colnames"
            | "to_records"
            | "from_records"
            | "to_table"
            | "from_table"
            | "head"
            | "tail"
            | "slice"
            | "sample"
            | "arrange"
            | "distinct"
            | "fill_null"
            | "drop_null"
            | "group_by"
            | "count_by"
            | "filter_by"
            | "multi_filter_by"
            | "count_where"
            | "variant_summary"
            | "classify_variants"
            | "value_counts"
            | "describe"
            | "glimpse"
            | "bio_join"
            | "concat"
            | "bind_cols"
            | "inner_join"
            | "left_join"
            | "right_join"
            | "outer_join"
            | "cross_join"
            | "anti_join"
            | "semi_join"
            | "explode"
            | "pivot_longer"
            | "pivot_wider"
            | "row_number"
            | "rank"
            | "lag"
            | "lead"
            | "cumsum"
            | "cummax"
            | "cummin"
            | "rolling_mean"
            | "rolling_sum"
            | "col_values"
            | "col_mean"
            | "col_sum"
            | "col_stdev"
            | "col_min"
            | "col_max"
            | "group_stats"
            | "col_width"
            | "csv"
            | "tsv"
            | "write_csv"
            | "write_tsv"
            | "bed_intersect"
            | "bed_subtract"
            | "bed_merge"
            | "bed_closest"
            | "cross_tab"
            | "rank_col"
            | "cumsum_col"
            | "unnest"
    )
}

/// Execute a table builtin by name.
pub fn call_table_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "select" => builtin_select(args),
        "drop_cols" => builtin_drop_cols(args),
        "rename" => builtin_rename(args),
        "ncol" => builtin_ncol(args),
        "nrow" => builtin_nrow(args),
        "colnames" => builtin_colnames(args),
        "to_records" => builtin_to_records(args),
        "from_records" => builtin_from_records(args),
        "to_table" => builtin_from_records(args), // alias
        "from_table" => builtin_to_records(args), // alias
        "head" => builtin_head(args),
        "tail" => builtin_tail(args),
        "slice" => builtin_slice(args),
        "sample" => builtin_sample(args),
        "arrange" => builtin_arrange(args),
        "distinct" => builtin_distinct(args),
        "fill_null" => builtin_fill_null(args),
        "drop_null" => builtin_drop_null(args),
        "group_by" => builtin_group_by(args),
        "count_by" => builtin_count_by(args),
        "filter_by" => builtin_filter_by(args),
        "multi_filter_by" => builtin_multi_filter_by(args),
        "count_where" => builtin_count_where(args),
        // A parsed VCF table goes to the table implementation; a list of
        // Variant values is summarised here.
        "variant_summary" if matches!(args.first(), Some(Value::Table(_))) => {
            crate::variants::call_variants_builtin("variant_summary", args)
        }
        "variant_summary" => builtin_variant_summary(args),
        "classify_variants" => builtin_classify_variants(args),
        "value_counts" => builtin_value_counts(args),
        "describe" => builtin_describe(args),
        "glimpse" => builtin_glimpse(args),
        "bio_join" => builtin_bio_join(args),
        "concat" => builtin_concat(args),
        "bind_cols" => builtin_bind_cols(args),
        "inner_join" => builtin_inner_join(args),
        "left_join" => builtin_left_join(args),
        "right_join" => builtin_right_join(args),
        "outer_join" => builtin_outer_join(args),
        "cross_join" => builtin_cross_join(args),
        "anti_join" => builtin_anti_join(args),
        "semi_join" => builtin_semi_join(args),
        "explode" => builtin_explode(args),
        "pivot_longer" => builtin_pivot_longer(args),
        "pivot_wider" => builtin_pivot_wider(args),
        "row_number" => builtin_row_number(args),
        "rank" => builtin_rank(args),
        "lag" => builtin_lag(args),
        "lead" => builtin_lead(args),
        "cumsum" => builtin_cumsum(args),
        "cummax" => builtin_cummax(args),
        "cummin" => builtin_cummin(args),
        "rolling_mean" => builtin_rolling_mean(args),
        "rolling_sum" => builtin_rolling_sum(args),
        "col_values" => builtin_col_values(args),
        "col_mean" => builtin_col_mean(args),
        "col_sum" => builtin_col_sum(args),
        "col_stdev" => builtin_col_stdev(args),
        "col_min" => builtin_col_min(args),
        "col_max" => builtin_col_max(args),
        "group_stats" => builtin_group_stats(args),
        "col_width" => builtin_col_width(args),
        "csv" => builtin_read_delimited(args, ','),
        "tsv" => builtin_read_delimited(args, '\t'),
        "write_csv" => builtin_write_delimited(args, ','),
        "write_tsv" => builtin_write_delimited(args, '\t'),
        "bed_intersect" => builtin_bed_intersect(args),
        "bed_subtract" => builtin_bed_subtract(args),
        "bed_merge" => builtin_bed_merge(args),
        "bed_closest" => builtin_bed_closest(args),
        "cross_tab" => builtin_cross_tab(args),
        "rank_col" => builtin_rank_col(args),
        "cumsum_col" => builtin_cumsum_col(args),
        "unnest" => builtin_unnest(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown table builtin '{name}'"),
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

fn require_str(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

// ── select(table, col1, col2, ...) ──────────────────────────────────

fn builtin_select(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "select")?;
    let mut col_names = Vec::new();
    for arg in &args[1..] {
        col_names.push(require_str(arg, "select")?);
    }

    let mut indices = Vec::new();
    for name in &col_names {
        match table.col_index(name) {
            Some(i) => indices.push(i),
            None => {
                return Err(BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("select(): column '{name}' not found"),
                    None,
                ))
            }
        }
    }

    let new_rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .map(|row| indices.iter().map(|&i| row[i].clone()).collect())
        .collect();

    let meta = table.subset_meta(&col_names);
    Ok(Value::Table(
        Table::new(col_names, new_rows).with_meta(meta),
    ))
}

// ── arrange(table, col, ...) — prefix "-" for desc, or trailing "desc"/"asc" ─

fn builtin_arrange(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "arrange")?;

    // Parse sort specs: column name (optionally prefixed with "-"),
    // optionally followed by "desc" or "asc" modifier
    let mut specs: Vec<(usize, bool)> = Vec::new(); // (col_index, ascending)
    let rest = &args[1..];
    let mut i = 0;
    while i < rest.len() {
        let s = require_str(&rest[i], "arrange")?;
        let lower = s.to_ascii_lowercase();

        // Skip standalone "desc"/"asc" that already got applied (shouldn't happen, but guard)
        if (lower == "desc" || lower == "asc") && !specs.is_empty() {
            i += 1;
            continue;
        }

        let (name, asc) = if let Some(stripped) = s.strip_prefix('-') {
            (stripped, false)
        } else {
            (s.as_str(), true)
        };
        match table.col_index(name) {
            Some(ci) => {
                // Check if next arg is a "desc" or "asc" modifier
                let mut final_asc = asc;
                if i + 1 < rest.len() {
                    if let Ok(next) = require_str(&rest[i + 1], "arrange") {
                        let next_lower = next.to_ascii_lowercase();
                        if next_lower == "desc" {
                            final_asc = false;
                            i += 1; // consume the modifier
                        } else if next_lower == "asc" {
                            final_asc = true;
                            i += 1; // consume the modifier
                        }
                    }
                }
                specs.push((ci, final_asc));
            }
            None => {
                return Err(BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("arrange(): column '{name}' not found"),
                    None,
                ))
            }
        }
        i += 1;
    }

    let mut rows = table.rows.to_vec();
    rows.sort_by(|a, b| {
        for &(ci, asc) in &specs {
            let cmp = val_cmp(&a[ci], &b[ci]);
            let cmp = if asc { cmp } else { cmp.reverse() };
            if cmp != std::cmp::Ordering::Equal {
                return cmp;
            }
        }
        std::cmp::Ordering::Equal
    });

    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

fn val_cmp(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal),
        (Value::Int(a), Value::Float(b)) => (*a as f64)
            .partial_cmp(b)
            .unwrap_or(std::cmp::Ordering::Equal),
        (Value::Float(a), Value::Int(b)) => a
            .partial_cmp(&(*b as f64))
            .unwrap_or(std::cmp::Ordering::Equal),
        (Value::Str(a), Value::Str(b)) => a.cmp(b),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Nil, Value::Nil) => std::cmp::Ordering::Equal,
        (Value::Nil, _) => std::cmp::Ordering::Less,
        (_, Value::Nil) => std::cmp::Ordering::Greater,
        _ => std::cmp::Ordering::Equal,
    }
}

// ── distinct(table) or distinct(table, col) ─────────────────────────

fn builtin_distinct(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "distinct")?;

    if args.len() > 1 {
        // Distinct by specific column
        let col_name = require_str(&args[1], "distinct")?;
        let ci = table.col_index(&col_name).ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                format!("distinct(): column '{col_name}' not found"),
                None,
            )
        })?;
        let mut seen: Vec<String> = Vec::new();
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for row in table.rows.iter() {
            let key = format!("{}", row[ci]);
            if !seen.contains(&key) {
                seen.push(key);
                rows.push(row.clone());
            }
        }
        Ok(Value::Table(
            Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
        ))
    } else {
        // Distinct entire rows
        let mut seen: Vec<String> = Vec::new();
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for row in table.rows.iter() {
            let key: String = row
                .iter()
                .map(|v| format!("{v}"))
                .collect::<Vec<String>>()
                .join("\t");
            if !seen.contains(&key) {
                seen.push(key);
                rows.push(row.clone());
            }
        }
        Ok(Value::Table(
            Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
        ))
    }
}

// ── rename(table, old, new) ─────────────────────────────────────────

fn builtin_rename(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "rename")?;
    let old_name = require_str(&args[1], "rename")?;
    let new_name = require_str(&args[2], "rename")?;

    let ci = table.col_index(&old_name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("rename(): column '{old_name}' not found"),
            None,
        )
    })?;

    let mut columns = table.columns.clone();
    columns[ci] = new_name.clone();
    let meta = table.meta.as_ref().map(|m| {
        let mut next = (**m).clone();
        if let Some(cm) = next.columns.shift_remove(&old_name) {
            next.columns.insert(new_name, cm);
        }
        std::sync::Arc::new(next)
    });
    Ok(Value::Table(
        Table::shared(columns, table.rows.clone()).with_meta(meta),
    ))
}

// ── ncol(table) ─────────────────────────────────────────────────────

/// Also answers for `ncols`, its alias, so it takes what `ncols` took:
/// tables, matrices and sparse matrices (a matrix is where R users reach for
/// `ncol`).
fn builtin_ncol(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Table(t) => Ok(Value::Int(t.num_cols() as i64)),
        Value::Matrix(m) => Ok(Value::Int(m.ncol as i64)),
        Value::SparseMatrix(sm) => Ok(Value::Int(sm.ncol as i64)),
        other => Err(BioLangError::type_error(
            format!("ncol() requires Table or Matrix, got {}", other.type_of()),
            None,
        )),
    }
}

// ── nrow(table) ─────────────────────────────────────────────────────

fn builtin_nrow(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "nrow")?;
    Ok(Value::Int(table.num_rows() as i64))
}

// ── colnames(table) ─────────────────────────────────────────────────

fn builtin_colnames(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "colnames")?;
    let names: Vec<Value> = table
        .columns
        .iter()
        .map(|c| Value::Str(c.clone()))
        .collect();
    Ok(Value::List((names).into()))
}

// ── to_records(table) ───────────────────────────────────────────────

fn builtin_to_records(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "to_records")?;
    let records: Vec<Value> = (0..table.num_rows())
        .map(|i| Value::Record((table.row_to_record(i)).into()))
        .collect();
    Ok(Value::List((records).into()))
}

// ── group_by(collection, col) → Map<String, Table|List> ─────────────

/// `group_by(collection, |item| key)`: groups by what the function gives
/// for each item (for a table, each row as a record), keyed by the key as
/// text, as `group_by(collection, "column")` keys them.
pub(crate) fn group_by_with(
    collection: &Value,
    mut key_of: impl FnMut(Value) -> Result<Value>,
) -> Result<Value> {
    fn add<T>(
        groups: &mut Vec<(String, Vec<T>)>,
        index: &mut HashMap<String, usize>,
        key: Value,
        item: T,
    ) {
        let key = format!("{key}");
        match index.get(&key) {
            Some(&i) => groups[i].1.push(item),
            None => {
                index.insert(key.clone(), groups.len());
                groups.push((key, vec![item]));
            }
        }
    }
    let mut index = HashMap::new();
    let mut map = RecordMap::new();
    match collection {
        Value::Table(table) => {
            let mut groups: Vec<(String, Vec<Vec<Value>>)> = Vec::new();
            for (i, row) in table.rows.iter().enumerate() {
                let key = key_of(Value::Record(table.row_to_record(i).into()))?;
                add(&mut groups, &mut index, key, row.clone());
            }
            for (key, rows) in groups {
                let group = Table::new(table.columns.clone(), rows).with_meta(table.meta.clone());
                map.insert(key, Value::Table(group));
            }
        }
        Value::List(_) | Value::Stream(_) | Value::Set(_) => {
            let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
            let mut each = |item: Value| -> Result<()> {
                let key = key_of(item.clone())?;
                add(&mut groups, &mut index, key, item);
                Ok(())
            };
            match collection {
                Value::Stream(stream) => {
                    while let Some(item) = stream.next_checked()? {
                        each(item)?;
                    }
                }
                Value::List(items) => items.iter().cloned().try_for_each(&mut each)?,
                Value::Set(items) => items.iter().cloned().try_for_each(&mut each)?,
                _ => unreachable!(),
            }
            for (key, items) in groups {
                map.insert(key, Value::List(items.into()));
            }
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "group_by() requires a Table, List or Stream, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    }
    Ok(Value::Map(map.into()))
}

fn builtin_group_by(args: Vec<Value>) -> Result<Value> {
    let col_name = require_str(&args[1], "group_by")?;

    match &args[0] {
        Value::Table(table) => {
            let ci = table.col_index(&col_name).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("group_by(): column '{col_name}' not found"),
                    None,
                )
            })?;

            let mut groups: HashMap<String, Vec<Vec<Value>>> = HashMap::new();
            for row in table.rows.iter() {
                let key = format!("{}", row[ci]);
                groups.entry(key).or_default().push(row.clone());
            }

            let mut map = RecordMap::new();
            for (key, rows) in groups {
                map.insert(
                    key,
                    Value::Table(
                        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
                    ),
                );
            }
            Ok(Value::Map((map).into()))
        }
        Value::List(items) => {
            // Group a List of Records/Variants/Maps by field name
            let mut groups: HashMap<String, Vec<Value>> = HashMap::new();
            for item in items.iter() {
                let key = match item {
                    Value::Record(m) | Value::Map(m) => {
                        m.get(&col_name).map(|v| format!("{v}")).unwrap_or_default()
                    }
                    Value::Variant(variant_) => {
                        let bl_core::value::VariantValue {
                            chrom,
                            pos,
                            id,
                            ref_allele,
                            alt_allele,
                            quality,
                            filter,
                            info: _,
                            genotype,
                        } = &**variant_;
                        match col_name.as_str() {
                            "chrom" => chrom.clone(),
                            "pos" => pos.to_string(),
                            "id" => id.clone(),
                            "ref_allele" | "ref" => ref_allele.clone(),
                            "alt_allele" | "alt" => alt_allele.clone(),
                            "quality" | "qual" => match quality {
                                Some(q) => format!("{q}"),
                                None => String::new(),
                            },
                            "filter" => filter.clone(),
                            "genotype" | "gt" => genotype.clone(),
                            _ => String::new(),
                        }
                    }
                    _ => format!("{item}"),
                };
                groups.entry(key).or_default().push(item.clone());
            }
            let mut map = RecordMap::new();
            for (key, vals) in groups {
                map.insert(key, Value::List((vals).into()));
            }
            Ok(Value::Map((map).into()))
        }
        other => Err(BioLangError::type_error(
            format!("group_by() requires Table or List, got {}", other.type_of()),
            None,
        )),
    }
}

// ── count_by(collection, field) → List<Record{key, count}> ─────────

fn builtin_count_by(args: Vec<Value>) -> Result<Value> {
    let col_name = require_str(&args[1], "count_by")?;

    // Counted in the order each key first appears, so that keys with the
    // same count keep that order after the sort below.
    let mut counts: Vec<(String, i64)> = Vec::new();
    let mut slot: HashMap<String, usize> = HashMap::new();
    let mut tally = |key: String| match slot.get(&key) {
        Some(&i) => counts[i].1 += 1,
        None => {
            slot.insert(key.clone(), counts.len());
            counts.push((key, 1));
        }
    };

    match &args[0] {
        Value::Table(table) => {
            let ci = table.col_index(&col_name).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("count_by(): column '{col_name}' not found"),
                    None,
                )
            })?;
            for row in table.rows.iter() {
                let key = format!("{}", row[ci]);
                tally(key);
            }
        }
        Value::List(items) => {
            // Records that lack the field count under an empty key, but a
            // name no record has is a mistake, as it is for a table.
            let mut records = 0;
            let mut with_field = 0;
            for item in items.iter() {
                let key = match item {
                    Value::Record(m) | Value::Map(m) => {
                        records += 1;
                        if m.contains_key(&col_name) {
                            with_field += 1;
                        }
                        m.get(&col_name).map(|v| format!("{v}")).unwrap_or_default()
                    }
                    Value::Variant(variant_) => {
                        let bl_core::value::VariantValue { chrom, filter, .. } = &**variant_;
                        match col_name.as_str() {
                            "chrom" => chrom.clone(),
                            "filter" => filter.clone(),
                            _ => format!("{item}"),
                        }
                    }
                    _ => format!("{item}"),
                };
                tally(key);
            }
            if records > 0 && with_field == 0 {
                return Err(BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("count_by(): no record has a field '{col_name}'"),
                    None,
                ));
            }
        }
        other => {
            return Err(BioLangError::type_error(
                format!("count_by() requires Table or List, got {}", other.type_of()),
                None,
            ))
        }
    }

    // Stable: ties stay in order of first appearance.
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    let result: Vec<Value> = counts
        .into_iter()
        .map(|(key, count)| {
            let mut rec = RecordMap::new();
            rec.insert("key".to_string(), Value::Str(key));
            rec.insert("count".to_string(), Value::Int(count));
            Value::Record((rec).into())
        })
        .collect();
    Ok(Value::List((result).into()))
}

// ── filter_by(collection, field, op, value) → filtered collection ────
// Native filter that avoids interpreter dispatch per element.
// Op: "==", "!=", ">", ">=", "<", "<=", "contains", "starts_with", "ends_with"

fn builtin_filter_by(args: Vec<Value>) -> Result<Value> {
    let field = require_str(&args[1], "filter_by")?;
    let op = require_str(&args[2], "filter_by")?;
    let cmp_val = &args[3];

    // Extract field value from a Variant
    fn variant_field(v: &Value, field: &str) -> Option<Value> {
        if let Value::Variant(variant_) = v {
            let bl_core::value::VariantValue {
                chrom,
                pos,
                id,
                ref_allele,
                alt_allele,
                filter,
                info,
                genotype,
                ..
            } = &**variant_;
            Some(match field {
                "chrom" => Value::Str(chrom.clone()),
                "pos" => Value::Int(*pos),
                "id" => Value::Str(id.clone()),
                "ref_allele" | "ref" => Value::Str(ref_allele.clone()),
                "alt_allele" | "alt" => Value::Str(alt_allele.clone()),
                "quality" | "qual" => variant_.quality_value(),
                "filter" => Value::Str(filter.clone()),
                "genotype" | "gt" if genotype.is_empty() => Value::Nil,
                "genotype" | "gt" => Value::Str(genotype.clone()),
                "is_het" | "is_hom_ref" | "is_hom_alt" => {
                    use bl_core::value::Zygosity;
                    let want = match field {
                        "is_het" => Zygosity::Het,
                        "is_hom_ref" => Zygosity::HomRef,
                        _ => Zygosity::HomAlt,
                    };
                    Value::Bool(variant_.zygosity() == Some(want))
                }
                "is_snp" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    Value::Bool(ref_allele.len() == 1 && first_alt.len() == 1)
                }
                "is_indel" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    Value::Bool(ref_allele.len() != first_alt.len())
                }
                "variant_type" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    let t = if ref_allele.len() == 1 && first_alt.len() == 1 {
                        "SNP"
                    } else if ref_allele.len() != first_alt.len() {
                        "INDEL"
                    } else {
                        "MNP"
                    };
                    Value::Str(t.to_string())
                }
                _ => {
                    // Check direct info keys first
                    if let Some(v) = info.get(field) {
                        if field != "_raw" {
                            return Some(v.clone());
                        }
                    }
                    // Lazy INFO: parse _raw and look up field
                    if info.len() == 1 {
                        if let Some(Value::Str(raw)) = info.get("_raw") {
                            for part in raw.split(';') {
                                if part.is_empty() {
                                    continue;
                                }
                                if let Some((key, val)) = part.split_once('=') {
                                    if key == field {
                                        if val == "." {
                                            return Some(Value::Nil);
                                        } else if let Ok(n) = val.parse::<i64>() {
                                            return Some(Value::Int(n));
                                        } else if let Ok(f) = val.parse::<f64>() {
                                            return Some(Value::Float(f));
                                        } else {
                                            return Some(Value::Str(val.to_string()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return None;
                }
            })
        } else {
            None
        }
    }

    // Extract field from Record/Map
    fn record_field(v: &Value, field: &str) -> Option<Value> {
        match v {
            Value::Record(m) | Value::Map(m) => m.get(field).cloned(),
            _ => None,
        }
    }

    // Get field value from any supported type
    fn get_field(v: &Value, field: &str) -> Option<Value> {
        variant_field(v, field).or_else(|| record_field(v, field))
    }

    // Compare two Values with given operator
    fn compare(field_val: &Value, op: &str, cmp_val: &Value) -> bool {
        match op {
            "==" => field_val == cmp_val,
            "!=" => field_val != cmp_val,
            ">=" | ">" | "<=" | "<" => {
                let a = match field_val {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return false,
                };
                let b = match cmp_val {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return false,
                };
                match op {
                    ">=" => a >= b,
                    ">" => a > b,
                    "<=" => a <= b,
                    "<" => a < b,
                    _ => false,
                }
            }
            "contains" => {
                if let (Value::Str(a), Value::Str(b)) = (field_val, cmp_val) {
                    a.contains(b.as_str())
                } else {
                    false
                }
            }
            "starts_with" => {
                if let (Value::Str(a), Value::Str(b)) = (field_val, cmp_val) {
                    a.starts_with(b.as_str())
                } else {
                    false
                }
            }
            "ends_with" => {
                if let (Value::Str(a), Value::Str(b)) = (field_val, cmp_val) {
                    a.ends_with(b.as_str())
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    match &args[0] {
        Value::Table(table) => {
            let ci = table.col_index(&field).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("filter_by(): column '{field}' not found"),
                    None,
                )
            })?;
            let columns = table.columns.clone();
            let kept_rows: Vec<Vec<Value>> = table
                .rows
                .iter()
                .filter(|row| compare(&row[ci], &op, cmp_val))
                .cloned()
                .collect();
            Ok(Value::Table(
                bl_core::value::Table::new(columns, kept_rows).with_meta(table.meta.clone()),
            ))
        }
        Value::List(items) => {
            let result: Vec<Value> = items
                .iter()
                .filter(|item| {
                    get_field(item, &field)
                        .map(|fv| compare(&fv, &op, cmp_val))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            Ok(Value::List((result).into()))
        }
        other => Err(BioLangError::type_error(
            format!(
                "filter_by() requires Table or List, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// multi_filter_by(collection, field1, op1, val1, field2, op2, val2, ...)
/// Applies all filter conditions in a single pass — avoids cloning intermediate results.
fn builtin_multi_filter_by(args: Vec<Value>) -> Result<Value> {
    if args.len() < 4 || !(args.len() - 1).is_multiple_of(3) {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            "multi_filter_by() takes (collection, field, op, val, ...) in groups of 3",
            None,
        ));
    }

    // Parse conditions
    let mut conditions: Vec<(String, String, Value)> = Vec::new();
    let mut i = 1;
    while i + 2 < args.len() {
        let field = require_str(&args[i], "multi_filter_by")?;
        let op = require_str(&args[i + 1], "multi_filter_by")?;
        let cmp_val = args[i + 2].clone();
        conditions.push((field, op, cmp_val));
        i += 3;
    }

    // Reuse the same field/compare logic from filter_by
    fn variant_field(v: &Value, field: &str) -> Option<Value> {
        if let Value::Variant(variant_) = v {
            let bl_core::value::VariantValue {
                chrom,
                pos,
                id,
                ref_allele,
                alt_allele,
                filter,
                info,
                genotype,
                ..
            } = &**variant_;
            Some(match field {
                "chrom" => Value::Str(chrom.clone()),
                "pos" => Value::Int(*pos),
                "id" => Value::Str(id.clone()),
                "ref_allele" | "ref" => Value::Str(ref_allele.clone()),
                "alt_allele" | "alt" => Value::Str(alt_allele.clone()),
                "quality" | "qual" => variant_.quality_value(),
                "filter" => Value::Str(filter.clone()),
                "genotype" | "gt" if genotype.is_empty() => Value::Nil,
                "genotype" | "gt" => Value::Str(genotype.clone()),
                "is_het" | "is_hom_ref" | "is_hom_alt" => {
                    use bl_core::value::Zygosity;
                    let want = match field {
                        "is_het" => Zygosity::Het,
                        "is_hom_ref" => Zygosity::HomRef,
                        _ => Zygosity::HomAlt,
                    };
                    Value::Bool(variant_.zygosity() == Some(want))
                }
                "is_snp" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    Value::Bool(ref_allele.len() == 1 && first_alt.len() == 1)
                }
                "is_indel" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    Value::Bool(ref_allele.len() != first_alt.len())
                }
                "variant_type" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    let t = if ref_allele.len() == 1 && first_alt.len() == 1 {
                        "SNP"
                    } else if ref_allele.len() != first_alt.len() {
                        "INDEL"
                    } else {
                        "MNP"
                    };
                    Value::Str(t.to_string())
                }
                _ => {
                    if let Some(v) = info.get(field) {
                        if field != "_raw" {
                            return Some(v.clone());
                        }
                    }
                    if info.len() == 1 {
                        if let Some(Value::Str(raw)) = info.get("_raw") {
                            for part in raw.split(';') {
                                if part.is_empty() {
                                    continue;
                                }
                                if let Some((key, val)) = part.split_once('=') {
                                    if key == field {
                                        if val == "." {
                                            return Some(Value::Nil);
                                        } else if let Ok(n) = val.parse::<i64>() {
                                            return Some(Value::Int(n));
                                        } else if let Ok(f) = val.parse::<f64>() {
                                            return Some(Value::Float(f));
                                        } else {
                                            return Some(Value::Str(val.to_string()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return None;
                }
            })
        } else {
            None
        }
    }

    fn record_field(v: &Value, field: &str) -> Option<Value> {
        match v {
            Value::Record(m) | Value::Map(m) => m.get(field).cloned(),
            _ => None,
        }
    }

    fn get_field(v: &Value, field: &str) -> Option<Value> {
        variant_field(v, field).or_else(|| record_field(v, field))
    }

    fn compare(field_val: &Value, op: &str, cmp_val: &Value) -> bool {
        match op {
            "==" => field_val == cmp_val,
            "!=" => field_val != cmp_val,
            ">=" | ">" | "<=" | "<" => {
                let a = match field_val {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return false,
                };
                let b = match cmp_val {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return false,
                };
                match op {
                    ">=" => a >= b,
                    ">" => a > b,
                    "<=" => a <= b,
                    "<" => a < b,
                    _ => false,
                }
            }
            _ => false,
        }
    }

    match &args[0] {
        Value::List(items) => {
            let result: Vec<Value> = items
                .iter()
                .filter(|item| {
                    conditions.iter().all(|(field, op, cmp_val)| {
                        get_field(item, field)
                            .map(|fv| compare(&fv, op, cmp_val))
                            .unwrap_or(false)
                    })
                })
                .cloned()
                .collect();
            Ok(Value::List((result).into()))
        }
        Value::Table(table) => {
            // Resolve column indices upfront
            let col_specs: Vec<(usize, String, Value)> = conditions
                .iter()
                .map(|(field, op, cmp_val)| {
                    let ci = table.col_index(field).ok_or_else(|| {
                        BioLangError::runtime(
                            ErrorKind::NameError,
                            format!("multi_filter_by(): column '{field}' not found"),
                            None,
                        )
                    })?;
                    Ok((ci, op.clone(), cmp_val.clone()))
                })
                .collect::<Result<Vec<_>>>()?;

            let kept: Vec<Vec<Value>> = table
                .rows
                .iter()
                .filter(|row| {
                    col_specs
                        .iter()
                        .all(|(ci, op, cmp_val)| compare(&row[*ci], op, cmp_val))
                })
                .cloned()
                .collect();
            Ok(Value::Table(
                Table::new(table.columns.clone(), kept).with_meta(table.meta.clone()),
            ))
        }
        other => Err(BioLangError::type_error(
            format!(
                "multi_filter_by() requires Table or List, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// count_where(collection, field, op, value) → Int
/// Like filter_by but only counts matches — no cloning.
fn builtin_count_where(args: Vec<Value>) -> Result<Value> {
    let field = require_str(&args[1], "count_where")?;
    let op = require_str(&args[2], "count_where")?;
    let cmp_val = &args[3];

    // Reuse field extraction and comparison from filter_by
    fn variant_field_fast(v: &Value, field: &str) -> Option<Value> {
        if let Value::Variant(variant_) = v {
            let bl_core::value::VariantValue {
                chrom,
                pos,
                ref_allele,
                alt_allele,
                filter,
                info,
                genotype,
                ..
            } = &**variant_;
            Some(match field {
                "chrom" => Value::Str(chrom.clone()),
                "pos" => Value::Int(*pos),
                "quality" | "qual" => variant_.quality_value(),
                "filter" => Value::Str(filter.clone()),
                "genotype" | "gt" if genotype.is_empty() => Value::Nil,
                "genotype" | "gt" => Value::Str(genotype.clone()),
                "is_het" | "is_hom_ref" | "is_hom_alt" => {
                    use bl_core::value::Zygosity;
                    let want = match field {
                        "is_het" => Zygosity::Het,
                        "is_hom_ref" => Zygosity::HomRef,
                        _ => Zygosity::HomAlt,
                    };
                    Value::Bool(variant_.zygosity() == Some(want))
                }
                "is_snp" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    Value::Bool(ref_allele.len() == 1 && first_alt.len() == 1)
                }
                "is_indel" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    Value::Bool(ref_allele.len() != first_alt.len())
                }
                "variant_type" => {
                    let first_alt = alt_allele.split(',').next().unwrap_or("");
                    let t = if ref_allele.len() == 1 && first_alt.len() == 1 {
                        "SNP"
                    } else if ref_allele.len() != first_alt.len() {
                        "INDEL"
                    } else {
                        "MNP"
                    };
                    Value::Str(t.to_string())
                }
                _ => {
                    if let Some(v) = info.get(field) {
                        if field != "_raw" {
                            return Some(v.clone());
                        }
                    }
                    if info.len() == 1 {
                        if let Some(Value::Str(raw)) = info.get("_raw") {
                            for part in raw.split(';') {
                                if part.is_empty() {
                                    continue;
                                }
                                if let Some((key, val)) = part.split_once('=') {
                                    if key == field {
                                        if val == "." {
                                            return Some(Value::Nil);
                                        } else if let Ok(n) = val.parse::<i64>() {
                                            return Some(Value::Int(n));
                                        } else if let Ok(f) = val.parse::<f64>() {
                                            return Some(Value::Float(f));
                                        } else {
                                            return Some(Value::Str(val.to_string()));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return None;
                }
            })
        } else {
            None
        }
    }

    fn get_field(v: &Value, field: &str) -> Option<Value> {
        variant_field_fast(v, field).or_else(|| match v {
            Value::Record(m) | Value::Map(m) => m.get(field).cloned(),
            _ => None,
        })
    }

    fn compare(field_val: &Value, op: &str, cmp_val: &Value) -> bool {
        match op {
            "==" => field_val == cmp_val,
            "!=" => field_val != cmp_val,
            ">=" | ">" | "<=" | "<" => {
                let a = match field_val {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return false,
                };
                let b = match cmp_val {
                    Value::Float(f) => *f,
                    Value::Int(i) => *i as f64,
                    _ => return false,
                };
                match op {
                    ">=" => a >= b,
                    ">" => a > b,
                    "<=" => a <= b,
                    "<" => a < b,
                    _ => false,
                }
            }
            _ => false,
        }
    }

    let count = match &args[0] {
        Value::List(items) => items
            .iter()
            .filter(|item| {
                get_field(item, &field)
                    .map(|fv| compare(&fv, &op, cmp_val))
                    .unwrap_or(false)
            })
            .count(),
        Value::Table(table) => {
            let ci = table.col_index(&field).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("count_where(): column '{field}' not found"),
                    None,
                )
            })?;
            table
                .rows
                .iter()
                .filter(|row| compare(&row[ci], &op, cmp_val))
                .count()
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "count_where() requires Table or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    Ok(Value::Int(count as i64))
}

/// variant_summary(variants) or variant_summary(variants, group_field)
/// Single-pass summary: groups variants by field (default "chrom") and counts SNPs/indels.
/// Returns Table with columns: group, total, snps, indels, mean_qual.
/// Entirely native — no interpreter dispatch, no cloning.
fn builtin_variant_summary(args: Vec<Value>) -> Result<Value> {
    let items = match &args[0] {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "variant_summary() requires List of Variants, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let group_field = if args.len() > 1 {
        require_str(&args[1], "variant_summary")?
    } else {
        "chrom".to_string()
    };

    // Single pass: accumulate stats per group
    struct GroupStats {
        total: i64,
        snps: i64,
        indels: i64,
        qual_sum: f64,
        // Variants with a QUAL; a missing QUAL (`.`) is left out of the mean.
        qual_count: i64,
    }
    // Groups in the order first seen, so that groups with equal totals keep
    // it: sorted out of a HashMap, they came in a different order each run.
    let mut groups: Vec<(String, GroupStats)> = Vec::new();
    let mut group_of: HashMap<String, usize> = HashMap::new();

    for item in items.iter() {
        if let Value::Variant(variant_) = item {
            let bl_core::value::VariantValue {
                chrom,
                ref_allele,
                alt_allele,
                quality,
                ..
            } = &**variant_;
            let key = match group_field.as_str() {
                "chrom" => chrom.clone(),
                _ => chrom.clone(), // Default to chrom for now
            };
            let at = *group_of.entry(key.clone()).or_insert_with(|| {
                groups.push((
                    key,
                    GroupStats {
                        total: 0,
                        snps: 0,
                        indels: 0,
                        qual_sum: 0.0,
                        qual_count: 0,
                    },
                ));
                groups.len() - 1
            });
            let stats = &mut groups[at].1;
            stats.total += 1;
            if let Some(q) = quality {
                stats.qual_sum += q;
                stats.qual_count += 1;
            }
            let first_alt = alt_allele.split(',').next().unwrap_or("");
            if ref_allele.len() == 1 && first_alt.len() == 1 {
                stats.snps += 1;
            } else {
                stats.indels += 1;
            }
        }
    }

    // Build result Table sorted by total descending
    let columns = vec![
        "group".to_string(),
        "total".to_string(),
        "snps".to_string(),
        "indels".to_string(),
        "mean_qual".to_string(),
    ];
    let mut rows: Vec<Vec<Value>> = groups
        .into_iter()
        .map(|(key, stats)| {
            vec![
                Value::Str(key),
                Value::Int(stats.total),
                Value::Int(stats.snps),
                Value::Int(stats.indels),
                if stats.qual_count > 0 {
                    Value::Float(stats.qual_sum / stats.qual_count as f64)
                } else {
                    Value::Nil
                },
            ]
        })
        .collect();
    rows.sort_by(|a, b| {
        let ta = if let Value::Int(n) = &a[1] { *n } else { 0 };
        let tb = if let Value::Int(n) = &b[1] { *n } else { 0 };
        tb.cmp(&ta)
    });

    Ok(Value::Table(Table::new(columns, rows)))
}

// ── classify_variants(variants) → List<Record{chrom, variant_type}> ──
// Native variant classification avoiding interpreter dispatch per element.

fn builtin_classify_variants(args: Vec<Value>) -> Result<Value> {
    let items = match &args[0] {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "classify_variants() requires List of Variants, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let mut result = Vec::with_capacity(items.len());
    for item in items.iter() {
        if let Value::Variant(variant_) = item {
            let bl_core::value::VariantValue {
                chrom,
                ref_allele,
                alt_allele,
                ..
            } = &**variant_;
            let first_alt = alt_allele.split(',').next().unwrap_or("");
            let vtype = if ref_allele.len() == 1 && first_alt.len() == 1 {
                "SNP"
            } else {
                "INDEL"
            };
            let mut rec = RecordMap::with_capacity(2);
            rec.insert("chrom".to_string(), Value::Str(chrom.clone()));
            rec.insert("variant_type".to_string(), Value::Str(vtype.to_string()));
            result.push(Value::Record((rec).into()));
        }
    }
    Ok(Value::List((result).into()))
}

// ── drop_cols(table, col1, col2, ...) ────────────────────────────────

fn builtin_drop_cols(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "drop_cols")?;
    let mut drop_names = Vec::new();
    for arg in &args[1..] {
        drop_names.push(require_str(arg, "drop_cols")?);
    }
    let keep_indices: Vec<usize> = table
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| !drop_names.contains(c))
        .map(|(i, _)| i)
        .collect();
    let new_cols: Vec<String> = keep_indices
        .iter()
        .map(|&i| table.columns[i].clone())
        .collect();
    let new_rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .map(|row| keep_indices.iter().map(|&i| row[i].clone()).collect())
        .collect();
    let meta = table.subset_meta(&new_cols);
    Ok(Value::Table(Table::new(new_cols, new_rows).with_meta(meta)))
}

// ── from_records(list_of_records) → Table ───────────────────────────

fn builtin_from_records(args: Vec<Value>) -> Result<Value> {
    let list = match &args[0] {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!("from_records() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };
    if list.is_empty() {
        return Ok(Value::Table(Table::new(vec![], vec![])));
    }
    // Collect column names from first record
    let first = match &list[0] {
        Value::Record(m) | Value::Map(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "from_records() items must be Records, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let columns: Vec<String> = first.keys().cloned().collect();
    let mut rows = Vec::new();
    for item in list.iter() {
        let map = match item {
            Value::Record(m) | Value::Map(m) => m,
            _ => continue,
        };
        let row: Vec<Value> = columns
            .iter()
            .map(|c| map.get(c).cloned().unwrap_or(Value::Nil))
            .collect();
        rows.push(row);
    }
    Ok(Value::Table(Table::new(columns, rows)))
}

// ── table({col1: [...], col2: [...]}) → Table ──────────────────────

// ── head(table, n?) / tail(table, n?) ───────────────────────────────

fn builtin_head(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "head")?;
    let n = if args.len() > 1 {
        match &args[1] {
            Value::Int(n) => *n as usize,
            _ => 5,
        }
    } else {
        5
    };
    let rows = table.rows.iter().take(n).cloned().collect();
    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

fn builtin_tail(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "tail")?;
    let n = if args.len() > 1 {
        match &args[1] {
            Value::Int(n) => *n as usize,
            _ => 5,
        }
    } else {
        5
    };
    let skip = table.num_rows().saturating_sub(n);
    let rows = table.rows.iter().skip(skip).cloned().collect();
    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

// ── slice(table, start, end) ────────────────────────────────────────

fn builtin_slice(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "slice")?;
    let nrows = table.num_rows();
    let start = match &args[1] {
        Value::Int(n) => (*n as usize).min(nrows),
        _ => 0,
    };
    let end = match &args[2] {
        Value::Int(n) => (*n as usize).min(nrows),
        _ => nrows,
    };
    // Clamp so start never exceeds end (handles reversed or out-of-range arguments).
    let end = end.max(start);
    let rows = table.rows[start..end].to_vec();
    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

// ── sample(table, n?) ───────────────────────────────────────────────

fn builtin_sample(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "sample")?;
    let n = match args.get(1) {
        None | Some(Value::Nil) => 5,
        Some(Value::Int(n)) if *n >= 0 => *n as usize,
        Some(Value::Int(n)) => {
            return Err(BioLangError::type_error(
                format!("sample() n must not be negative, got {n}"),
                None,
            ))
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("sample() n must be an Int, got {}", other.type_of()),
                None,
            ))
        }
    };
    // A random draw of rows without replacement, from the generator set_seed
    // controls; at most every row.
    let rows = crate::stats::sample_indices(table.num_rows(), n)
        .into_iter()
        .map(|i| table.rows[i].clone())
        .collect();
    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

// ── fill_null(table, value) ─────────────────────────────────────────

fn builtin_fill_null(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "fill_null")?;
    let fill = &args[1];
    let rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(ci, v)| {
                    if table.is_missing(ci, v) {
                        fill.clone()
                    } else {
                        v.clone()
                    }
                })
                .collect()
        })
        .collect();
    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

// ── drop_null(table, col?) ──────────────────────────────────────────

fn builtin_drop_null(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "drop_null")?;
    let col_idx = if args.len() > 1 {
        let name = require_str(&args[1], "drop_null")?;
        Some(table.col_index(&name).ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                format!("drop_null(): column '{name}' not found"),
                None,
            )
        })?)
    } else {
        None
    };
    let rows: Vec<Vec<Value>> = table
        .rows
        .iter()
        .filter(|row| {
            if let Some(ci) = col_idx {
                !table.is_missing(ci, &row[ci])
            } else {
                !row.iter()
                    .enumerate()
                    .any(|(ci, v)| table.is_missing(ci, v))
            }
        })
        .cloned()
        .collect();
    Ok(Value::Table(
        Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
    ))
}

// ── value_counts(table, col) → Table {value, count} ────────────────

fn builtin_value_counts(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "value_counts")?;
    let col_name = require_str(&args[1], "value_counts")?;
    let ci = table.col_index(&col_name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("value_counts(): column '{col_name}' not found"),
            None,
        )
    })?;
    let mut keys: Vec<String> = Vec::new();
    let mut counts: Vec<i64> = Vec::new();
    let mut values: Vec<Value> = Vec::new();
    for row in table.rows.iter() {
        let key = format!("{}", row[ci]);
        if let Some(pos) = keys.iter().position(|k| k == &key) {
            counts[pos] += 1;
        } else {
            keys.push(key);
            values.push(row[ci].clone());
            counts.push(1);
        }
    }
    // Sort by count descending
    let mut pairs: Vec<(Value, i64)> = values.into_iter().zip(counts).collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1));
    let rows: Vec<Vec<Value>> = pairs
        .into_iter()
        .map(|(v, c)| vec![v, Value::Int(c)])
        .collect();
    Ok(Value::Table(Table::new(
        vec!["value".into(), "count".into()],
        rows,
    )))
}

// ── describe(table) → summary stats per column ──────────────────────

fn builtin_describe(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "describe")?;
    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for (ci, col) in table.columns.iter().enumerate() {
        let vals: Vec<&Value> = table.rows.iter().map(|r| &r[ci]).collect();
        let n = vals.len() as i64;
        let null_count = vals.iter().filter(|v| table.is_missing(ci, v)).count() as i64;
        // Collect valid (non-missing) numeric values
        let nums: Vec<f64> = vals
            .iter()
            .filter(|v| !table.is_missing(ci, v))
            .filter_map(|v| match v {
                Value::Int(i) => Some(*i as f64),
                Value::Float(f) => Some(*f),
                _ => None,
            })
            .collect();
        let (mean, min, max, std_val) = if nums.is_empty() {
            (Value::Nil, Value::Nil, Value::Nil, Value::Nil)
        } else {
            let sum: f64 = nums.iter().sum();
            let mean = sum / nums.len() as f64;
            let min = nums.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            // The sample standard deviation, as stdev() and col_stdev() give
            // it; one value has no spread to estimate.
            let std = if nums.len() < 2 {
                Value::Nil
            } else {
                let sum_sq = nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
                Value::Float((sum_sq / (nums.len() - 1) as f64).sqrt())
            };
            (
                Value::Float(mean),
                Value::Float(min),
                Value::Float(max),
                std,
            )
        };
        // Determine dtype
        let dtype = if nums.len() == (n - null_count) as usize && !nums.is_empty() {
            if vals.iter().all(|v| matches!(v, Value::Int(_) | Value::Nil)) {
                "int"
            } else {
                "float"
            }
        } else if vals.iter().all(|v| matches!(v, Value::Str(_) | Value::Nil)) {
            "str"
        } else if vals
            .iter()
            .all(|v| matches!(v, Value::Bool(_) | Value::Nil))
        {
            "bool"
        } else {
            "mixed"
        };
        out_rows.push(vec![
            Value::Str(col.clone()),
            Value::Str(dtype.into()),
            Value::Int(n),
            Value::Int(null_count),
            mean,
            std_val,
            min,
            max,
        ]);
    }
    Ok(Value::Table(Table::new(
        vec![
            "column".into(),
            "dtype".into(),
            "count".into(),
            "null_count".into(),
            "mean".into(),
            "std".into(),
            "min".into(),
            "max".into(),
        ],
        out_rows,
    )))
}

// ── concat(table1, table2, ...) — vertical stack ────────────────────

fn builtin_concat(args: Vec<Value>) -> Result<Value> {
    let first = require_table(&args[0], "concat")?;
    let mut all_rows = first.rows.to_vec();
    for arg in &args[1..] {
        let t = require_table(arg, "concat")?;
        if t.columns != first.columns {
            return Err(BioLangError::type_error(
                "concat(): all tables must have the same columns",
                None,
            ));
        }
        all_rows.extend(t.rows.iter().cloned());
    }
    Ok(Value::Table(Table::new(first.columns.clone(), all_rows)))
}

// ── bind_cols(table1, table2, ...) — horizontal stack ───────────────

fn builtin_bind_cols(args: Vec<Value>) -> Result<Value> {
    let first = require_table(&args[0], "bind_cols")?;
    let n = first.num_rows();
    let mut all_cols = first.columns.clone();
    let mut col_data: Vec<Vec<Vec<Value>>> = vec![first.rows.to_vec()];
    for arg in &args[1..] {
        let t = require_table(arg, "bind_cols")?;
        if t.num_rows() != n {
            return Err(BioLangError::type_error(
                format!(
                    "bind_cols(): row count mismatch ({} vs {})",
                    n,
                    t.num_rows()
                ),
                None,
            ));
        }
        all_cols.extend(t.columns.clone());
        col_data.push(t.rows.to_vec());
    }
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        let mut row = Vec::new();
        for data in &col_data {
            row.extend(data[i].clone());
        }
        rows.push(row);
    }
    Ok(Value::Table(Table::new(all_cols, rows)))
}

// ── Additional joins ────────────────────────────────────────────────

fn builtin_right_join(args: Vec<Value>) -> Result<Value> {
    key_join(args, "right_join", JoinKind::Right)
}

fn builtin_outer_join(args: Vec<Value>) -> Result<Value> {
    key_join(args, "outer_join", JoinKind::Outer)
}

fn builtin_cross_join(args: Vec<Value>) -> Result<Value> {
    let left = require_table(&args[0], "cross_join")?;
    let right = require_table(&args[1], "cross_join")?;
    let product = (left.num_rows() as u64).saturating_mul(right.num_rows() as u64);
    if product > 10_000_000 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "cross_join() would produce {} rows ({} × {}). Limit: 10,000,000. \
                 Filter tables before joining.",
                product,
                left.num_rows(),
                right.num_rows()
            ),
            None,
        ));
    }
    let (out_cols, _) = joined_columns(&left.columns, &right.columns, None);
    let mut out_rows = Vec::with_capacity(product as usize);
    for lrow in left.rows.iter() {
        for rrow in right.rows.iter() {
            let mut row = lrow.clone();
            row.extend(rrow.clone());
            out_rows.push(row);
        }
    }
    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

fn builtin_anti_join(args: Vec<Value>) -> Result<Value> {
    let left = require_table(&args[0], "anti_join")?;
    let right = require_table(&args[1], "anti_join")?;
    let key_col = require_str(&args[2], "anti_join")?;
    let left_ki = left.col_index(&key_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("anti_join(): key '{key_col}' not in left"),
            None,
        )
    })?;
    let right_ki = right.col_index(&key_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("anti_join(): key '{key_col}' not in right"),
            None,
        )
    })?;
    let right_keys: std::collections::HashSet<String> = right
        .rows
        .iter()
        .filter_map(|r| join_key(&r[right_ki]))
        .collect();
    let rows: Vec<Vec<Value>> = left
        .rows
        .iter()
        .filter(|r| !join_key(&r[left_ki]).is_some_and(|k| right_keys.contains(&k)))
        .cloned()
        .collect();
    Ok(Value::Table(Table::new(left.columns.clone(), rows)))
}

fn builtin_semi_join(args: Vec<Value>) -> Result<Value> {
    let left = require_table(&args[0], "semi_join")?;
    let right = require_table(&args[1], "semi_join")?;
    let key_col = require_str(&args[2], "semi_join")?;
    let left_ki = left.col_index(&key_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("semi_join(): key '{key_col}' not in left"),
            None,
        )
    })?;
    let right_ki = right.col_index(&key_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("semi_join(): key '{key_col}' not in right"),
            None,
        )
    })?;
    let right_keys: std::collections::HashSet<String> = right
        .rows
        .iter()
        .filter_map(|r| join_key(&r[right_ki]))
        .collect();
    let rows: Vec<Vec<Value>> = left
        .rows
        .iter()
        .filter(|r| join_key(&r[left_ki]).is_some_and(|k| right_keys.contains(&k)))
        .cloned()
        .collect();
    Ok(Value::Table(Table::new(left.columns.clone(), rows)))
}

// ── explode(table, col) — unnest list column ────────────────────────

fn builtin_explode(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "explode")?;
    let col_name = require_str(&args[1], "explode")?;
    let ci = table.col_index(&col_name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("explode(): column '{col_name}' not found"),
            None,
        )
    })?;
    let mut out_rows = Vec::new();
    for row in table.rows.iter() {
        match &row[ci] {
            Value::List(items) => {
                for item in items.iter() {
                    let mut new_row = row.clone();
                    new_row[ci] = item.clone();
                    out_rows.push(new_row);
                }
            }
            _ => out_rows.push(row.clone()),
        }
    }
    Ok(Value::Table(Table::new(table.columns.clone(), out_rows)))
}

// ── Window functions ────────────────────────────────────────────────

// ── Window functions ────────────────────────────────────────────────
//
// Each takes an optional last argument `{by: "col"}` or `{by: ["a", "b"]}`
// and then works within each group, in row order, the way dplyr's
// `group_by() |> mutate()` does. Rows keep their order either way.
//
// Missing values follow R: a cumulative result is missing from the first
// missing value on, a rolling window that holds one is missing, and rank
// leaves a missing value unranked (dplyr's `min_rank`).

/// Rows of each group, in order of first appearance. One group of every row
/// when there is no `by`.
fn window_groups(table: &Table, by: &[String], func: &str) -> Result<Vec<Vec<usize>>> {
    if by.is_empty() {
        return Ok(vec![(0..table.num_rows()).collect()]);
    }
    let mut key_cols = Vec::with_capacity(by.len());
    for name in by {
        key_cols.push(table.col_index(name).ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                format!(
                    "{func}(): the group column '{name}' is not in the table; its columns are {}",
                    table.columns.join(", ")
                ),
                None,
            )
        })?);
    }
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (r, row) in table.rows.iter().enumerate() {
        // Value's text with its type, so 1 and "1" stay apart.
        let key = key_cols
            .iter()
            .map(|&c| format!("{}\u{1f}{}", row[c].type_of(), row[c]))
            .collect::<Vec<_>>()
            .join("\u{1e}");
        let next = groups.len();
        let g = *index.entry(key).or_insert(next);
        if g == next {
            groups.push(Vec::new());
        }
        groups[g].push(r);
    }
    Ok(groups)
}

/// Split the arguments after the table into positional ones and the `by`
/// option, which may only come last.
fn window_args(args: &[Value], func: &str) -> Result<(Vec<Value>, Vec<String>)> {
    let mut rest: Vec<Value> = args[1..].to_vec();
    let mut by = Vec::new();
    if let Some(Value::Record(map) | Value::Map(map)) = rest.last() {
        for (key, value) in map.iter() {
            match (key.as_str(), value) {
                ("by", Value::Str(name)) => by.push(name.to_string()),
                ("by", Value::List(names)) => {
                    for name in names.iter() {
                        match name {
                            Value::Str(name) => by.push(name.to_string()),
                            other => {
                                return Err(BioLangError::type_error(
                                    format!(
                                        "{func}(): by must name columns, got {}",
                                        other.type_of()
                                    ),
                                    None,
                                ))
                            }
                        }
                    }
                }
                ("by", other) => {
                    return Err(BioLangError::type_error(
                        format!(
                            "{func}(): by must be a column name or a list of them, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
                (other, _) => {
                    return Err(BioLangError::type_error(
                        format!("{func}(): unknown option '{other}'; the option is by"),
                        None,
                    ))
                }
            }
        }
        rest.pop();
    }
    Ok((rest, by))
}

fn window_column(table: &Table, value: Option<&Value>, func: &str) -> Result<usize> {
    let Some(value) = value else {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            format!("{func}() needs a column name"),
            None,
        ));
    };
    let name = require_str(value, func)?;
    table.col_index(&name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("{func}(): column '{name}' not found"),
            None,
        )
    })
}

fn window_count(value: Option<&Value>, default: usize, func: &str, what: &str) -> Result<usize> {
    match value {
        None => Ok(default),
        Some(Value::Int(n)) if *n >= 0 => Ok(*n as usize),
        Some(other) => Err(BioLangError::type_error(
            format!("{func}(): {what} must be a whole number of rows, got {other}"),
            None,
        )),
    }
}

/// The table with one more column, filled group by group by `fill`, which
/// gets each group's row indices and returns that many values.
fn with_window_column(
    table: &Table,
    by: &[String],
    func: &str,
    column: String,
    mut fill: impl FnMut(&[usize]) -> Vec<Value>,
) -> Result<Value> {
    let mut values = vec![Value::Nil; table.num_rows()];
    for group in window_groups(table, by, func)? {
        for (&r, value) in group.iter().zip(fill(&group)) {
            values[r] = value;
        }
    }
    let mut cols = table.columns.clone();
    cols.push(column);
    let mut rows = table.rows.to_vec();
    for (row, value) in rows.iter_mut().zip(values) {
        row.push(value);
    }
    Ok(Value::Table(Table::new(cols, rows)))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn col_to_floats(table: &Table, ci: usize) -> Vec<Option<f64>> {
    table.rows.iter().map(|r| number(&r[ci])).collect()
}

fn builtin_row_number(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "row_number")?;
    let (_, by) = window_args(&args, "row_number")?;
    with_window_column(table, &by, "row_number", "row_number".into(), |group| {
        (1..=group.len() as i64).map(Value::Int).collect()
    })
}

fn builtin_rank(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "rank")?;
    let (rest, by) = window_args(&args, "rank")?;
    let ci = window_column(table, rest.first(), "rank")?;
    with_window_column(table, &by, "rank", "rank".into(), |group| {
        // Missing values are left out of the ranking and stay missing.
        let mut present: Vec<usize> = (0..group.len())
            .filter(|&i| !matches!(table.rows[group[i]][ci], Value::Nil))
            .collect();
        present.sort_by(|&a, &b| val_cmp(&table.rows[group[a]][ci], &table.rows[group[b]][ci]));
        let mut ranks = vec![Value::Nil; group.len()];
        let mut current = 1i64;
        for (pos, &i) in present.iter().enumerate() {
            if pos > 0
                && val_cmp(
                    &table.rows[group[present[pos - 1]]][ci],
                    &table.rows[group[i]][ci],
                ) != std::cmp::Ordering::Equal
            {
                current = pos as i64 + 1;
            }
            ranks[i] = Value::Int(current);
        }
        ranks
    })
}

fn builtin_lag(args: Vec<Value>) -> Result<Value> {
    shift(args, "lag")
}

fn builtin_lead(args: Vec<Value>) -> Result<Value> {
    shift(args, "lead")
}

fn shift(args: Vec<Value>, func: &str) -> Result<Value> {
    let table = require_table(&args[0], func)?;
    let (rest, by) = window_args(&args, func)?;
    let ci = window_column(table, rest.first(), func)?;
    let offset = window_count(rest.get(1), 1, func, "the offset")?;
    let name = require_str(&rest[0], func)?;
    let lag = func == "lag";
    with_window_column(
        table,
        &by,
        func,
        format!("{name}_{func}{offset}"),
        |group| {
            (0..group.len())
                .map(|i| {
                    let from = if lag {
                        i.checked_sub(offset)
                    } else {
                        Some(i + offset).filter(|&j| j < group.len())
                    };
                    match from {
                        Some(j) => table.rows[group[j]][ci].clone(),
                        None => Value::Nil,
                    }
                })
                .collect()
        },
    )
}

fn builtin_cumsum(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "cumsum")?;
    let (rest, by) = window_args(&args, "cumsum")?;
    let ci = window_column(table, rest.first(), "cumsum")?;
    let name = require_str(&rest[0], "cumsum")?;
    // Whole numbers stay whole, as R's cumsum keeps an integer vector integer.
    let whole = table
        .rows
        .iter()
        .all(|row| matches!(row[ci], Value::Int(_) | Value::Nil));
    with_window_column(table, &by, "cumsum", format!("{name}_cumsum"), |group| {
        let mut int_total = 0i64;
        let mut total = 0.0;
        let mut missing = false;
        group
            .iter()
            .map(|&r| {
                if missing {
                    return Value::Nil;
                }
                match &table.rows[r][ci] {
                    Value::Int(n) if whole => {
                        int_total += n;
                        Value::Int(int_total)
                    }
                    value => match number(value) {
                        Some(x) => {
                            total += x;
                            Value::Float(total)
                        }
                        None => {
                            missing = true;
                            Value::Nil
                        }
                    },
                }
            })
            .collect()
    })
}

fn builtin_cummax(args: Vec<Value>) -> Result<Value> {
    running_extreme(args, "cummax", |a, b| a > b)
}

fn builtin_cummin(args: Vec<Value>) -> Result<Value> {
    running_extreme(args, "cummin", |a, b| a < b)
}

fn running_extreme(args: Vec<Value>, func: &str, better: fn(f64, f64) -> bool) -> Result<Value> {
    let table = require_table(&args[0], func)?;
    let (rest, by) = window_args(&args, func)?;
    let ci = window_column(table, rest.first(), func)?;
    let name = require_str(&rest[0], func)?;
    let whole = table
        .rows
        .iter()
        .all(|row| matches!(row[ci], Value::Int(_) | Value::Nil));
    with_window_column(table, &by, func, format!("{name}_{func}"), |group| {
        let mut best: Option<f64> = None;
        let mut missing = false;
        group
            .iter()
            .map(|&r| {
                if missing {
                    return Value::Nil;
                }
                match number(&table.rows[r][ci]) {
                    Some(x) => {
                        if best.is_none_or(|b| better(x, b)) {
                            best = Some(x);
                        }
                        let b = best.unwrap_or(x);
                        if whole {
                            Value::Int(b as i64)
                        } else {
                            Value::Float(b)
                        }
                    }
                    None => {
                        missing = true;
                        Value::Nil
                    }
                }
            })
            .collect()
    })
}

fn builtin_rolling_mean(args: Vec<Value>) -> Result<Value> {
    rolling(args, "rolling_mean", "rmean", true)
}

fn builtin_rolling_sum(args: Vec<Value>) -> Result<Value> {
    rolling(args, "rolling_sum", "rsum", false)
}

fn rolling(args: Vec<Value>, func: &str, suffix: &str, mean: bool) -> Result<Value> {
    let table = require_table(&args[0], func)?;
    let (rest, by) = window_args(&args, func)?;
    let ci = window_column(table, rest.first(), func)?;
    let name = require_str(&rest[0], func)?;
    let window = match rest.get(1) {
        Some(Value::Int(n)) if *n >= 1 => *n as usize,
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}(): the window must be a whole number of rows, at least 1, got {other}"
                ),
                None,
            ))
        }
        None => {
            return Err(BioLangError::runtime(
                ErrorKind::ArityError,
                format!("{func}() needs a window size"),
                None,
            ))
        }
    };
    with_window_column(
        table,
        &by,
        func,
        format!("{name}_{suffix}{window}"),
        |group| {
            let values: Vec<Option<f64>> =
                group.iter().map(|&r| number(&table.rows[r][ci])).collect();
            (0..values.len())
                .map(|i| {
                    if i + 1 < window {
                        return Value::Nil;
                    }
                    let slice = &values[i + 1 - window..=i];
                    if slice.iter().any(Option::is_none) {
                        return Value::Nil;
                    }
                    let sum: f64 = slice.iter().flatten().sum();
                    Value::Float(if mean { sum / window as f64 } else { sum })
                })
                .collect()
        },
    )
}

// ── Display ─────────────────────────────────────────────────────────

fn builtin_col_width(args: Vec<Value>) -> Result<Value> {
    let t = require_table(&args[0], "col_width")?;
    let width = match &args[1] {
        Value::Int(n) => *n as usize,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "col_width() requires Int for width, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let mut table = Table::shared(t.columns.clone(), t.rows.clone());
    table.max_col_width = Some(width);
    Ok(Value::Table(table))
}

// ── Column extraction & aggregation (native, no interpreter dispatch) ────

/// Helper: extract numeric values from a column in a Table or List of Records.
fn extract_col_floats(val: &Value, col: &str, func: &str) -> Result<Vec<f64>> {
    match val {
        Value::Table(t) => {
            let ci = t.col_index(col).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("{func}(): column '{col}' not found"),
                    None,
                )
            })?;
            Ok(t.rows
                .iter()
                .filter_map(|row| {
                    let v = &row[ci];
                    if t.is_missing(ci, v) {
                        return None;
                    }
                    match v {
                        Value::Float(f) => Some(*f),
                        Value::Int(i) => Some(*i as f64),
                        _ => None,
                    }
                })
                .collect())
        }
        Value::List(items) => Ok(items
            .iter()
            .filter_map(|item| match item {
                Value::Record(m) | Value::Map(m) => m.get(col).and_then(|v| match v {
                    Value::Float(f) => Some(*f),
                    Value::Int(i) => Some(*i as f64),
                    _ => None,
                }),
                _ => None,
            })
            .collect()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Table or List, got {}", other.type_of()),
            None,
        )),
    }
}

/// Helper: extract all values from a column.
fn extract_col_values(val: &Value, col: &str, func: &str) -> Result<Vec<Value>> {
    match val {
        Value::Table(t) => {
            let ci = t.col_index(col).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("{func}(): column '{col}' not found"),
                    None,
                )
            })?;
            Ok(t.rows.iter().map(|row| row[ci].clone()).collect())
        }
        Value::List(items) => Ok(items
            .iter()
            .filter_map(|item| match item {
                Value::Record(m) | Value::Map(m) => m.get(col).cloned(),
                _ => None,
            })
            .collect()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Table or List, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_col_values(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "col_values")?;
    Ok(Value::List(
        (extract_col_values(&args[0], &col, "col_values")?).into(),
    ))
}

fn builtin_col_mean(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "col_mean")?;
    let vals = extract_col_floats(&args[0], &col, "col_mean")?;
    if vals.is_empty() {
        return Ok(Value::Float(f64::NAN));
    }
    let sum: f64 = vals.iter().sum();
    Ok(Value::Float(sum / vals.len() as f64))
}

fn builtin_col_sum(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "col_sum")?;
    let vals = extract_col_floats(&args[0], &col, "col_sum")?;
    let sum: f64 = vals.iter().sum();
    // Always return Float: promoting a float sum (e.g. 1.5+2.5=4.0) to Int loses type info.
    Ok(Value::Float(sum))
}

fn builtin_col_stdev(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "col_stdev")?;
    let vals = extract_col_floats(&args[0], &col, "col_stdev")?;
    if vals.len() < 2 {
        return Ok(Value::Float(f64::NAN));
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let variance = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
    Ok(Value::Float(variance.sqrt()))
}

fn builtin_col_min(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "col_min")?;
    let vals = extract_col_floats(&args[0], &col, "col_min")?;
    if vals.is_empty() {
        return Ok(Value::Nil);
    }
    Ok(Value::Float(
        vals.iter().copied().fold(f64::INFINITY, f64::min),
    ))
}

fn builtin_col_max(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "col_max")?;
    let vals = extract_col_floats(&args[0], &col, "col_max")?;
    if vals.is_empty() {
        return Ok(Value::Nil);
    }
    Ok(Value::Float(
        vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ))
}

/// group_stats(grouped_map, col, "mean"|"sum"|"count"|"stdev"|"min"|"max")
/// Returns List<Record{key, value}> — native aggregation per group, no interpreter dispatch.
fn builtin_group_stats(args: Vec<Value>) -> Result<Value> {
    let col = require_str(&args[1], "group_stats")?;
    let agg = require_str(&args[2], "group_stats")?;

    let groups = match &args[0] {
        Value::Map(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "group_stats() requires Map (from group_by), got {}",
                    other.type_of()
                ),
                None,
            ));
        }
    };

    let mut results = Vec::with_capacity(groups.len());
    for (key, subtable) in groups.iter() {
        let vals = extract_col_floats(subtable, &col, "group_stats")?;
        let n = vals.len();
        let value = match agg.as_str() {
            "count" => Value::Int(n as i64),
            "sum" => {
                let s: f64 = vals.iter().sum();
                if s == s.floor() && s.abs() < i64::MAX as f64 {
                    Value::Int(s as i64)
                } else {
                    Value::Float(s)
                }
            }
            "mean" => {
                if n == 0 {
                    Value::Float(f64::NAN)
                } else {
                    Value::Float(vals.iter().sum::<f64>() / n as f64)
                }
            }
            "stdev" => {
                if n < 2 {
                    Value::Float(f64::NAN)
                } else {
                    let mean = vals.iter().sum::<f64>() / n as f64;
                    let var =
                        vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n as f64 - 1.0);
                    Value::Float(var.sqrt())
                }
            }
            "min" => Value::Float(vals.iter().copied().fold(f64::INFINITY, f64::min)),
            "max" => Value::Float(vals.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            other => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("group_stats(): unknown aggregation '{other}', expected mean/sum/count/stdev/min/max"),
                    None,
                ));
            }
        };
        let mut rec = RecordMap::new();
        rec.insert("key".to_string(), Value::Str(key.clone()));
        rec.insert("value".to_string(), value);
        results.push(Value::Record((rec).into()));
    }
    Ok(Value::List((results).into()))
}

// ── CSV/TSV I/O ─────────────────────────────────────────────────────

fn builtin_read_delimited(args: Vec<Value>, delim: char) -> Result<Value> {
    let path = require_str(&args[0], if delim == ',' { "csv" } else { "tsv" })?;
    let content = std::fs::read_to_string(&path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("cannot read file '{path}': {e}"),
            None,
        )
    })?;

    let mut lines = content.lines();

    // Parse header
    let header_line = lines
        .next()
        .ok_or_else(|| BioLangError::runtime(ErrorKind::TypeError, "empty file", None))?;
    let columns: Vec<String> = parse_delimited_line(header_line, delim)
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    // Parse rows with type inference
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let fields = parse_delimited_line(line, delim);
        let row: Vec<Value> = fields.into_iter().map(infer_value).collect();
        rows.push(row);
    }

    Ok(Value::Table(Table::new(columns, rows)))
}

/// Parse a delimited line, handling quoted fields.
fn parse_delimited_line(line: &str, delim: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    // Escaped quote
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == delim {
            fields.push(current.clone());
            current.clear();
        } else {
            current.push(c);
        }
    }
    fields.push(current);
    fields
}

/// Infer a Value type from a string field: Int > Float > Bool > Str.
fn infer_value(s: String) -> Value {
    if s.is_empty() || s == "NA" || s == "na" || s == "." {
        return Value::Nil;
    }
    if let Ok(n) = s.parse::<i64>() {
        return Value::Int(n);
    }
    if let Ok(f) = s.parse::<f64>() {
        return Value::Float(f);
    }
    match s.as_str() {
        "true" | "TRUE" | "True" => Value::Bool(true),
        "false" | "FALSE" | "False" => Value::Bool(false),
        _ => Value::Str(s),
    }
}

fn builtin_write_delimited(args: Vec<Value>, delim: char) -> Result<Value> {
    let table = require_table(
        &args[0],
        if delim == ',' {
            "write_csv"
        } else {
            "write_tsv"
        },
    )?;
    let path = require_str(
        &args[1],
        if delim == ',' {
            "write_csv"
        } else {
            "write_tsv"
        },
    )?;
    let d = if delim == ',' { "," } else { "\t" };

    let mut output = String::new();
    // Header
    output.push_str(&table.columns.join(d));
    output.push('\n');
    // Rows
    for row in table.rows.iter() {
        let fields: Vec<String> = row.iter().map(|v| format_csv_value(v, delim)).collect();
        output.push_str(&fields.join(d));
        output.push('\n');
    }

    std::fs::write(&path, &output).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("cannot write file '{path}': {e}"),
            None,
        )
    })?;

    Ok(Value::Nil)
}

fn format_csv_value(val: &Value, delim: char) -> String {
    match val {
        Value::Nil => String::new(),
        Value::Str(s) => {
            if s.contains(delim) || s.contains('"') || s.contains('\n') {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.clone()
            }
        }
        other => format!("{other}"),
    }
}

// ── Join operations ─────────────────────────────────────────────────

fn builtin_inner_join(args: Vec<Value>) -> Result<Value> {
    key_join(args, "inner_join", JoinKind::Inner)
}

fn builtin_left_join(args: Vec<Value>) -> Result<Value> {
    key_join(args, "left_join", JoinKind::Left)
}

#[derive(Clone, Copy, PartialEq)]
enum JoinKind {
    Inner,
    Left,
    Right,
    Outer,
}

/// A join key by value. Equal numbers match (1 and 1.0), other values match
/// by their text, and a missing value matches nothing, not even another
/// missing value or the text "nil".
fn join_key(v: &Value) -> Option<String> {
    match v {
        Value::Nil => None,
        Value::Int(i) => Some(i.to_string()),
        Value::Float(f) if f.is_nan() => None,
        Value::Float(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Some((*f as i64).to_string()),
        other => Some(format!("{other}")),
    }
}

/// The columns of `left` joined with those of `right` other than `skip`, and
/// which columns of `right` they are. A right column whose name is already
/// taken gets `_right`, as bio_join does, so both copies can be read.
fn joined_columns(
    left: &[String],
    right: &[String],
    skip: Option<usize>,
) -> (Vec<String>, Vec<usize>) {
    let mut out = left.to_vec();
    let mut picked = Vec::new();
    for (i, col) in right.iter().enumerate() {
        if Some(i) == skip {
            continue;
        }
        let mut name = col.clone();
        let mut n = 1;
        while out.contains(&name) {
            name = if n == 1 {
                format!("{col}_right")
            } else {
                format!("{col}_right{n}")
            };
            n += 1;
        }
        out.push(name);
        picked.push(i);
    }
    (out, picked)
}

/// The position of the key column `key` in `table`, which is the `side` input.
fn join_key_index(table: &Table, key: &str, func: &str, side: &str) -> Result<usize> {
    table.col_index(key).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("{func}(): key column '{key}' not found in {side} table"),
            None,
        )
    })
}

/// The rows of `table` by join key, leaving out rows with no key.
fn rows_by_key(table: &Table, ki: usize) -> std::collections::HashMap<String, Vec<usize>> {
    let mut index: std::collections::HashMap<String, Vec<usize>> =
        std::collections::HashMap::with_capacity(table.rows.len());
    for (i, row) in table.rows.iter().enumerate() {
        if let Some(k) = join_key(&row[ki]) {
            index.entry(k).or_default().push(i);
        }
    }
    index
}

/// `inner_join`, `left_join`, `right_join` and `outer_join` of
/// `args = [left, right, key]`. The result has the left table's columns, then
/// the right table's other columns. Rows follow the left table, except in a
/// right join, which follows the right table.
fn key_join(args: Vec<Value>, func: &str, kind: JoinKind) -> Result<Value> {
    let left = require_table(&args[0], func)?;
    let right = require_table(&args[1], func)?;
    let key_col = require_str(&args[2], func)?;
    let left_ki = join_key_index(&left, &key_col, func, "left")?;
    let right_ki = join_key_index(&right, &key_col, func, "right")?;
    let (out_cols, right_cols) = joined_columns(&left.columns, &right.columns, Some(right_ki));

    let joined = |lrow: &[Value], rrow: &[Value]| -> Vec<Value> {
        let mut row = lrow.to_vec();
        row.extend(right_cols.iter().map(|&i| rrow[i].clone()));
        row
    };
    // A row of one table with no match in the other: the key goes in the
    // left key column, and every other missing value is nil.
    let left_only = |lrow: &[Value]| -> Vec<Value> {
        let mut row = lrow.to_vec();
        row.extend(right_cols.iter().map(|_| Value::Nil));
        row
    };
    let right_only = |rrow: &[Value]| -> Vec<Value> {
        let mut row = vec![Value::Nil; left.num_cols()];
        row[left_ki] = rrow[right_ki].clone();
        row.extend(right_cols.iter().map(|&i| rrow[i].clone()));
        row
    };

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    if kind == JoinKind::Right {
        let left_index = rows_by_key(&left, left_ki);
        for rrow in right.rows.iter() {
            match join_key(&rrow[right_ki]).and_then(|k| left_index.get(&k)) {
                Some(matches) => {
                    for &li in matches {
                        out_rows.push(joined(&left.rows[li], rrow));
                    }
                }
                None => out_rows.push(right_only(rrow)),
            }
        }
    } else {
        let right_index = rows_by_key(&right, right_ki);
        let mut right_matched = vec![false; right.num_rows()];
        for lrow in left.rows.iter() {
            match join_key(&lrow[left_ki]).and_then(|k| right_index.get(&k)) {
                Some(matches) => {
                    for &ri in matches {
                        out_rows.push(joined(lrow, &right.rows[ri]));
                        right_matched[ri] = true;
                    }
                }
                None if kind != JoinKind::Inner => out_rows.push(left_only(lrow)),
                None => {}
            }
        }
        if kind == JoinKind::Outer {
            for (ri, rrow) in right.rows.iter().enumerate() {
                if !right_matched[ri] {
                    out_rows.push(right_only(rrow));
                }
            }
        }
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

// ── Pivot operations ────────────────────────────────────────────────

fn builtin_pivot_longer(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "pivot_longer")?;
    let cols_to_pivot = match &args[1] {
        Value::List(items) => {
            let mut names = Vec::new();
            for item in items.iter() {
                names.push(require_str(item, "pivot_longer")?);
            }
            names
        }
        other => {
            return Err(BioLangError::type_error(
                format!("pivot_longer() cols must be List, got {}", other.type_of()),
                None,
            ))
        }
    };
    let name_col = require_str(&args[2], "pivot_longer")?;
    let value_col = require_str(&args[3], "pivot_longer")?;

    // ID columns = columns NOT in cols_to_pivot
    let id_indices: Vec<usize> = table
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| !cols_to_pivot.contains(c))
        .map(|(i, _)| i)
        .collect();
    let pivot_indices: Vec<(usize, String)> = cols_to_pivot
        .iter()
        .filter_map(|c| table.col_index(c).map(|i| (i, c.clone())))
        .collect();

    let mut out_cols: Vec<String> = id_indices
        .iter()
        .map(|&i| table.columns[i].clone())
        .collect();
    out_cols.push(name_col);
    out_cols.push(value_col);

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for row in table.rows.iter() {
        for (pi, pname) in &pivot_indices {
            let mut new_row: Vec<Value> = id_indices.iter().map(|&i| row[i].clone()).collect();
            new_row.push(Value::Str(pname.clone()));
            new_row.push(row[*pi].clone());
            out_rows.push(new_row);
        }
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

fn builtin_pivot_wider(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "pivot_wider")?;
    let name_col = require_str(&args[1], "pivot_wider")?;
    let value_col = require_str(&args[2], "pivot_wider")?;

    let name_ci = table.col_index(&name_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("pivot_wider(): column '{name_col}' not found"),
            None,
        )
    })?;
    let value_ci = table.col_index(&value_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("pivot_wider(): column '{value_col}' not found"),
            None,
        )
    })?;

    // ID columns: everything except name_col and value_col
    let id_indices: Vec<usize> = (0..table.num_cols())
        .filter(|&i| i != name_ci && i != value_ci)
        .collect();

    // Collect unique values from name column (these become new columns)
    let mut new_col_names: Vec<String> = Vec::new();
    for row in table.rows.iter() {
        let name = format!("{}", row[name_ci]);
        if !new_col_names.contains(&name) {
            new_col_names.push(name);
        }
    }

    let mut out_cols: Vec<String> = id_indices
        .iter()
        .map(|&i| table.columns[i].clone())
        .collect();
    out_cols.extend(new_col_names.clone());

    // Group rows by ID columns
    let mut groups: Vec<(Vec<Value>, RecordMap)> = Vec::new();
    for row in table.rows.iter() {
        let id_vals: Vec<Value> = id_indices.iter().map(|&i| row[i].clone()).collect();
        let name = format!("{}", row[name_ci]);
        let value = row[value_ci].clone();

        if let Some(entry) = groups.iter_mut().find(|(ids, _)| *ids == id_vals) {
            entry.1.insert(name, value);
        } else {
            let mut map = RecordMap::new();
            map.insert(name, value);
            groups.push((id_vals, map));
        }
    }

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for (id_vals, name_vals) in &groups {
        let mut row = id_vals.clone();
        for col_name in &new_col_names {
            row.push(name_vals.get(col_name).cloned().unwrap_or(Value::Nil));
        }
        out_rows.push(row);
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

// ── bio_join(left, right, [on], [join_type]) ─────────────────────────
// Biologically-aware join for multi-omics data. Auto-detects join key
// from common bio columns, supports case-insensitive gene symbol matching
// and Ensembl ID version stripping.

/// Priority list of biologically significant column names for auto-detection.
const BIO_JOIN_KEYS: &[&str] = &[
    "gene",
    "gene_id",
    "gene_name",
    "symbol",
    "ensembl_id",
    "uniprot_id",
    "accession",
    "id",
    "name",
];

/// Normalize a biological identifier for matching:
/// - lowercase for case-insensitive gene symbol matching
/// - strip Ensembl version suffixes (ENSG00000012048.16 -> ensg00000012048)
fn bio_normalize_key(val: &Value) -> String {
    let s = format!("{}", val);
    let lower = s.to_lowercase();
    // Strip version suffix for Ensembl-style IDs (ENS + species code + digits + .version)
    if lower.starts_with("ens") {
        if let Some(dot_pos) = lower.rfind('.') {
            let after_dot = &lower[dot_pos + 1..];
            if !after_dot.is_empty() && after_dot.chars().all(|c| c.is_ascii_digit()) {
                return lower[..dot_pos].to_string();
            }
        }
    }
    lower
}

/// Convert a Value (Table or List of Records) into a Table.
fn coerce_to_table(val: &Value, func: &str) -> Result<Table> {
    match val {
        Value::Table(t) => Ok(t.clone()),
        Value::List(items) => {
            if items.is_empty() {
                return Ok(Table::new(vec![], vec![]));
            }
            let first = match &items[0] {
                Value::Record(m) | Value::Map(m) => m,
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "{func}() requires Table or List of Records, got List of {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let columns: Vec<String> = first.keys().cloned().collect();
            let mut rows = Vec::new();
            for item in items.iter() {
                let map = match item {
                    Value::Record(m) | Value::Map(m) => m,
                    _ => continue,
                };
                let row: Vec<Value> = columns
                    .iter()
                    .map(|c| map.get(c).cloned().unwrap_or(Value::Nil))
                    .collect();
                rows.push(row);
            }
            Ok(Table::new(columns, rows))
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Table or List of Records, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn builtin_bio_join(args: Vec<Value>) -> Result<Value> {
    let left = coerce_to_table(&args[0], "bio_join")?;
    let right = coerce_to_table(&args[1], "bio_join")?;

    // Determine join key
    let key_col = if args.len() >= 3 {
        require_str(&args[2], "bio_join")?
    } else {
        // Auto-detect: find first column name from priority list present in both tables
        let left_cols: std::collections::HashSet<String> =
            left.columns.iter().map(|c| c.to_lowercase()).collect();
        let right_cols: std::collections::HashSet<String> =
            right.columns.iter().map(|c| c.to_lowercase()).collect();

        let mut detected: Option<String> = None;
        for &candidate in BIO_JOIN_KEYS {
            if left_cols.contains(candidate) && right_cols.contains(candidate) {
                // Return the original-case column name from the left table
                detected = left
                    .columns
                    .iter()
                    .find(|c| c.to_lowercase() == candidate)
                    .cloned();
                break;
            }
        }
        detected.ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "bio_join(): no common biological key column found; specify one explicitly"
                    .to_string(),
                None,
            )
        })?
    };

    // Determine join type
    let join_type = if args.len() >= 4 {
        let jt = require_str(&args[3], "bio_join")?;
        match jt.to_lowercase().as_str() {
            "inner" | "left" | "right" | "outer" => jt.to_lowercase(),
            other => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("bio_join(): unknown join type '{other}'; expected inner, left, right, or outer"),
                    None,
                ))
            }
        }
    } else {
        "inner".to_string()
    };

    // Find key column indices (case-insensitive search)
    let key_lower = key_col.to_lowercase();
    let left_ki = left
        .columns
        .iter()
        .position(|c| c.to_lowercase() == key_lower)
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                format!("bio_join(): key column '{key_col}' not found in left input"),
                None,
            )
        })?;
    let right_ki = right
        .columns
        .iter()
        .position(|c| c.to_lowercase() == key_lower)
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::NameError,
                format!("bio_join(): key column '{key_col}' not found in right input"),
                None,
            )
        })?;

    // Build output columns: left columns + right columns (excluding key)
    let mut out_cols = left.columns.clone();
    let right_col_indices: Vec<usize> = (0..right.num_cols()).filter(|&i| i != right_ki).collect();
    for &i in &right_col_indices {
        let col = &right.columns[i];
        // Avoid duplicate column names by suffixing with _right
        if out_cols.iter().any(|c| c == col) {
            out_cols.push(format!("{col}_right"));
        } else {
            out_cols.push(col.clone());
        }
    }

    // Build hash index on right table using bio-normalized keys
    let mut right_index: HashMap<String, Vec<usize>> = HashMap::with_capacity(right.rows.len());
    for (i, rrow) in right.rows.iter().enumerate() {
        let rkey = bio_normalize_key(&rrow[right_ki]);
        right_index.entry(rkey).or_default().push(i);
    }

    let right_fill_count = right_col_indices.len();
    let left_fill_count = left.num_cols();
    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    let mut right_matched: Vec<bool> = if join_type == "outer" || join_type == "right" {
        vec![false; right.rows.len()]
    } else {
        vec![]
    };

    for lrow in left.rows.iter() {
        let lkey = bio_normalize_key(&lrow[left_ki]);
        if let Some(indices) = right_index.get(&lkey) {
            for &ri in indices {
                if !right_matched.is_empty() {
                    right_matched[ri] = true;
                }
                let rrow = &right.rows[ri];
                let mut new_row = lrow.clone();
                for &i in &right_col_indices {
                    new_row.push(rrow[i].clone());
                }
                out_rows.push(new_row);
            }
        } else if join_type == "left" || join_type == "outer" {
            let mut new_row = lrow.clone();
            for _ in 0..right_fill_count {
                new_row.push(Value::Nil);
            }
            out_rows.push(new_row);
        }
        // inner/right: skip unmatched left rows
    }

    // For right/outer joins, add unmatched right rows
    if join_type == "right" || join_type == "outer" {
        for (ri, matched) in right_matched.iter().enumerate() {
            if !matched {
                let rrow = &right.rows[ri];
                let mut new_row: Vec<Value> = (0..left_fill_count)
                    .map(|i| {
                        if i == left_ki {
                            rrow[right_ki].clone()
                        } else {
                            Value::Nil
                        }
                    })
                    .collect();
                for &i in &right_col_indices {
                    new_row.push(rrow[i].clone());
                }
                out_rows.push(new_row);
            }
        }
    }

    // Return as List of Records for easy field access in pipes
    let records: Vec<Value> = out_rows
        .iter()
        .map(|row| {
            let mut map = RecordMap::new();
            for (i, col) in out_cols.iter().enumerate() {
                map.insert(col.clone(), row.get(i).cloned().unwrap_or(Value::Nil));
            }
            Value::Record((map).into())
        })
        .collect();

    Ok(Value::List((records).into()))
}

// ── BED interval arithmetic ──────────────────────────────────────────

/// Extract BED intervals from a Table.
/// Looks for a chromosome column named "chrom" or "chr",
/// and "start" and "end" columns (must be Int-valued).
/// Returns Vec of (chrom, start, end, row_index) or None if required columns are missing.
fn extract_bed_intervals(table: &Table) -> Option<Vec<(String, i64, i64, usize)>> {
    let chrom_ci = table
        .col_index("chrom")
        .or_else(|| table.col_index("chr"))?;
    let start_ci = table.col_index("start")?;
    let end_ci = table.col_index("end")?;

    let intervals = table
        .rows
        .iter()
        .enumerate()
        .filter_map(|(ri, row)| {
            let chrom = match &row[chrom_ci] {
                Value::Str(s) => s.clone(),
                other => format!("{other}"),
            };
            let start = match &row[start_ci] {
                Value::Int(n) => *n,
                Value::Float(f) => *f as i64,
                _ => return None,
            };
            let end = match &row[end_ci] {
                Value::Int(n) => *n,
                Value::Float(f) => *f as i64,
                _ => return None,
            };
            Some((chrom, start, end, ri))
        })
        .collect();

    Some(intervals)
}

fn chromosome_names(table: &Table) -> std::collections::BTreeSet<&str> {
    let Some(column) = table
        .columns
        .iter()
        .position(|c| c == "chrom" || c == "chr")
    else {
        return Default::default();
    };
    table
        .rows
        .iter()
        .filter_map(|row| match &row[column] {
            Value::Str(name) => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// `chr1` on one side and `1` on the other overlap nothing, and say nothing.
/// Called once both tables are known to be interval tables, so a table that
/// is about to be refused is not warned about first.
fn warn_chromosome_names(func: &str, a: &Table, b: &Table) {
    if let Some(warning) = bl_core::bio_core::chrom_names::name_mismatch(
        func,
        &chromosome_names(a),
        &chromosome_names(b),
    ) {
        bl_core::warnings::warn_once(&warning);
    }
}

/// bed_intersect(a, b) → Table
/// For each row in A, find all rows in B on the same chrom where intervals overlap
/// (A.end > B.start AND B.end > A.start). Emits one row per overlap with all A columns
/// plus "overlap_start", "overlap_end", "overlap_length".
fn builtin_bed_intersect(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "bed_intersect")?;
    let b = require_table(&args[1], "bed_intersect")?;

    let a_ivs = extract_bed_intervals(a).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_intersect(): table A must have chrom/chr, start, end columns",
            None,
        )
    })?;
    let b_ivs = extract_bed_intervals(b).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_intersect(): table B must have chrom/chr, start, end columns",
            None,
        )
    })?;
    warn_chromosome_names("bed_intersect", a, b);

    // Group B intervals by chrom for O(n+m) chromosome filtering
    let mut b_by_chrom: HashMap<String, Vec<(i64, i64, usize)>> = HashMap::new();
    for (chrom, start, end, ri) in &b_ivs {
        b_by_chrom
            .entry(chrom.clone())
            .or_default()
            .push((*start, *end, *ri));
    }

    // `{keep_b: true}` adds B's columns, prefixed `b_`, to each overlap, as
    // bedtools intersect -wa -wb does.
    let keep_b = match args.get(2) {
        None | Some(Value::Nil) => false,
        Some(Value::Record(options)) => match options.get("keep_b") {
            None => false,
            Some(Value::Bool(keep)) => *keep,
            Some(other) => {
                return Err(BioLangError::type_error(
                    format!(
                        "bed_intersect() keep_b must be a Bool, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "bed_intersect() options must be a Record such as {{keep_b: true}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let mut out_cols = a.columns.clone();
    if keep_b {
        out_cols.extend(b.columns.iter().map(|c| format!("b_{c}")));
    }
    out_cols.push("overlap_start".to_string());
    out_cols.push("overlap_end".to_string());
    out_cols.push("overlap_length".to_string());

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for (a_chrom, a_start, a_end, a_ri) in &a_ivs {
        if let Some(b_entries) = b_by_chrom.get(a_chrom) {
            for &(b_start, b_end, b_ri) in b_entries {
                // Overlap condition: a_end > b_start AND b_end > a_start
                if *a_end > b_start && b_end > *a_start {
                    let ov_start = (*a_start).max(b_start);
                    let ov_end = (*a_end).min(b_end);
                    let ov_len = ov_end - ov_start;
                    let mut row = a.rows[*a_ri].clone();
                    if keep_b {
                        row.extend(b.rows[b_ri].iter().cloned());
                    }
                    row.push(Value::Int(ov_start));
                    row.push(Value::Int(ov_end));
                    row.push(Value::Int(ov_len));
                    out_rows.push(row);
                }
            }
        }
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

/// bed_subtract(a, b) → Table
/// For each row in A, remove sub-intervals covered by any B row on the same chrom.
/// The remaining pieces (possibly split) are emitted with the same columns as A,
/// but with start/end values reflecting the uncovered portions.
fn builtin_bed_subtract(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "bed_subtract")?;
    let b = require_table(&args[1], "bed_subtract")?;

    let a_ivs = extract_bed_intervals(a).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_subtract(): table A must have chrom/chr, start, end columns",
            None,
        )
    })?;
    let b_ivs = extract_bed_intervals(b).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_subtract(): table B must have chrom/chr, start, end columns",
            None,
        )
    })?;
    warn_chromosome_names("bed_subtract", a, b);

    // Locate start/end column indices in A for writing modified values
    let start_ci = a.col_index("start").unwrap(); // safe: extract_bed_intervals succeeded
    let end_ci = a.col_index("end").unwrap();

    // Group B intervals by chrom
    let mut b_by_chrom: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
    for (chrom, start, end, _) in &b_ivs {
        b_by_chrom
            .entry(chrom.clone())
            .or_default()
            .push((*start, *end));
    }

    let out_cols = a.columns.clone();
    let mut out_rows: Vec<Vec<Value>> = Vec::new();

    for (a_chrom, a_start, a_end, a_ri) in &a_ivs {
        let base_row = &a.rows[*a_ri];

        // Collect all B intervals on this chrom that overlap A
        let mut masks: Vec<(i64, i64)> = if let Some(entries) = b_by_chrom.get(a_chrom) {
            entries
                .iter()
                .filter(|&&(bs, be)| be > *a_start && bs < *a_end)
                .map(|&(bs, be)| (bs.max(*a_start), be.min(*a_end)))
                .collect()
        } else {
            vec![]
        };

        if masks.is_empty() {
            // Nothing to subtract — keep the row as-is
            out_rows.push(base_row.clone());
            continue;
        }

        // Sort masks and merge overlapping ones
        masks.sort_by_key(|&(s, _)| s);
        let mut merged_masks: Vec<(i64, i64)> = Vec::new();
        for (ms, me) in masks {
            if let Some(last) = merged_masks.last_mut() {
                if ms <= last.1 {
                    last.1 = last.1.max(me);
                    continue;
                }
            }
            merged_masks.push((ms, me));
        }

        // Walk the gaps between masks — each gap becomes an output row
        let mut cursor = *a_start;
        for (ms, me) in &merged_masks {
            if cursor < *ms {
                // There is a gap [cursor, ms) — emit it
                let mut row = base_row.clone();
                row[start_ci] = Value::Int(cursor);
                row[end_ci] = Value::Int(*ms);
                out_rows.push(row);
            }
            cursor = cursor.max(*me);
        }
        // Trailing piece after last mask
        if cursor < *a_end {
            let mut row = base_row.clone();
            row[start_ci] = Value::Int(cursor);
            row[end_ci] = Value::Int(*a_end);
            out_rows.push(row);
        }
        // If cursor >= a_end the interval was fully covered — emit nothing
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

/// bed_merge(a, gap?) → Table
/// Sort by (chrom, start), then merge adjacent/overlapping intervals.
/// Two intervals are merged when end(i) + gap >= start(i+1) on the same chrom.
/// Returns the same columns as A; non-coordinate fields come from the first row of each group.
fn builtin_bed_merge(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "bed_merge")?;

    let gap: i64 = if args.len() > 1 {
        match &args[1] {
            Value::Int(n) => *n,
            Value::Float(f) => *f as i64,
            other => {
                return Err(BioLangError::type_error(
                    format!("bed_merge() gap must be Int, got {}", other.type_of()),
                    None,
                ))
            }
        }
    } else {
        0
    };

    let a_ivs = extract_bed_intervals(a).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_merge(): table must have chrom/chr, start, end columns",
            None,
        )
    })?;

    let start_ci = a.col_index("start").unwrap();
    let end_ci = a.col_index("end").unwrap();

    // Sort intervals by (chrom, start)
    let mut sorted = a_ivs;
    sorted.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.cmp(&y.1)));

    let out_cols = a.columns.clone();
    let mut out_rows: Vec<Vec<Value>> = Vec::new();

    let mut i = 0;
    while i < sorted.len() {
        let (ref chrom, cur_start, mut cur_end, first_ri) = sorted[i].clone();
        // Merge all subsequent intervals on the same chrom within gap
        let mut j = i + 1;
        while j < sorted.len() {
            let (ref next_chrom, next_start, next_end, _) = sorted[j];
            if next_chrom != chrom {
                break;
            }
            if cur_end + gap >= next_start {
                // Merge: extend current interval
                cur_end = cur_end.max(next_end);
                j += 1;
            } else {
                break;
            }
        }
        // Emit one merged row (take non-coord fields from the first row in the group)
        let mut row = a.rows[first_ri].clone();
        row[start_ci] = Value::Int(cur_start);
        row[end_ci] = Value::Int(cur_end);
        out_rows.push(row);
        i = j;
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

// ── New table functions ────────────────────────────────────────────────────

fn apply_cross_tab_order(
    observed: Vec<String>,
    option: Option<&Value>,
    option_name: &str,
) -> Result<Vec<String>> {
    let Some(option) = option else {
        return Ok(observed);
    };
    let Value::List(items) = option else {
        return Err(BioLangError::type_error(
            format!("cross_tab() option '{option_name}' must be List"),
            None,
        ));
    };
    let mut ordered = Vec::with_capacity(observed.len());
    for item in items.iter() {
        let Value::Str(label) = item else {
            return Err(BioLangError::type_error(
                format!("cross_tab() option '{option_name}' must contain only Str labels"),
                None,
            ));
        };
        if ordered.contains(&label.to_string()) {
            return Err(BioLangError::type_error(
                format!("cross_tab() option '{option_name}' repeats '{label}'"),
                None,
            ));
        }
        if !observed.iter().any(|category| category == label) {
            return Err(BioLangError::type_error(
                format!("cross_tab() option '{option_name}' names unknown category '{label}'"),
                None,
            ));
        }
        ordered.push(label.to_string());
    }
    for category in observed {
        if !ordered.contains(&category) {
            ordered.push(category);
        }
    }
    Ok(ordered)
}

/// cross_tab(table, row_col, col_col, options?) → Table (contingency table / cross-tabulation)
fn builtin_cross_tab(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "cross_tab")?;
    let row_col = require_str(&args[1], "cross_tab")?;
    let col_col = require_str(&args[2], "cross_tab")?;
    let opts = match args.get(3) {
        Some(Value::Record(opts)) => Some(opts.as_ref()),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "cross_tab() options must be Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
        None => None,
    };

    let row_ci = table.col_index(&row_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("cross_tab(): column '{row_col}' not found"),
            None,
        )
    })?;
    let col_ci = table.col_index(&col_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("cross_tab(): column '{col_col}' not found"),
            None,
        )
    })?;

    // Collect unique row-category and col-category values (preserving first-seen order)
    let mut row_cats: Vec<String> = Vec::new();
    let mut col_cats: Vec<String> = Vec::new();
    for row in table.rows.iter() {
        let rk = format!("{}", row[row_ci]);
        let ck = format!("{}", row[col_ci]);
        if !row_cats.contains(&rk) {
            row_cats.push(rk);
        }
        if !col_cats.contains(&ck) {
            col_cats.push(ck);
        }
    }
    row_cats = apply_cross_tab_order(
        row_cats,
        opts.and_then(|options| options.get("row_order")),
        "row_order",
    )?;
    col_cats = apply_cross_tab_order(
        col_cats,
        opts.and_then(|options| options.get("col_order")),
        "col_order",
    )?;

    // Count occurrences
    let mut counts: HashMap<(String, String), i64> = HashMap::new();
    for row in table.rows.iter() {
        let rk = format!("{}", row[row_ci]);
        let ck = format!("{}", row[col_ci]);
        *counts.entry((rk, ck)).or_insert(0) += 1;
    }

    // Build output table: first column = row_col categories, remaining = col_col categories
    let mut out_cols: Vec<String> = vec![row_col.clone()];
    out_cols.extend(col_cats.iter().cloned());

    let out_rows: Vec<Vec<Value>> = row_cats
        .iter()
        .map(|rk| {
            let mut row_vals: Vec<Value> = vec![Value::Str(rk.clone())];
            for ck in &col_cats {
                let cnt = counts.get(&(rk.clone(), ck.clone())).copied().unwrap_or(0);
                row_vals.push(Value::Int(cnt));
            }
            row_vals
        })
        .collect();

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

/// rank_col(table, col, method?) → Table with "{col}_rank" appended
fn builtin_rank_col(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "rank_col")?;
    let col_name = require_str(&args[1], "rank_col")?;
    let method = if args.len() > 2 {
        require_str(&args[2], "rank_col")?
    } else {
        "average".to_string()
    };

    let ci = table.col_index(&col_name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("rank_col(): column '{col_name}' not found"),
            None,
        )
    })?;

    let n = table.num_rows();
    // Build sorted index
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| val_cmp(&table.rows[a][ci], &table.rows[b][ci]));

    let mut ranks = vec![0.0f64; n];
    let mut i = 0;
    while i < n {
        // Find run of equal values
        let mut j = i + 1;
        while j < n
            && val_cmp(&table.rows[order[i]][ci], &table.rows[order[j]][ci])
                == std::cmp::Ordering::Equal
        {
            j += 1;
        }
        // Assign ranks based on method (1-based)
        for k in i..j {
            ranks[order[k]] = match method.as_str() {
                "average" => (i + j) as f64 / 2.0 + 0.5, // average of 1-based positions i+1..j
                "min" => (i + 1) as f64,
                "max" => j as f64,
                "first" => (i + 1 + (k - i)) as f64, // sequential assignment
                _ => (i + j) as f64 / 2.0 + 0.5,
            };
        }
        i = j;
    }

    let mut cols = table.columns.clone();
    cols.push(format!("{col_name}_rank"));
    let mut rows = table.rows.to_vec();
    for (i, row) in rows.iter_mut().enumerate() {
        row.push(Value::Float(ranks[i]));
    }
    Ok(Value::Table(Table::new(cols, rows)))
}

/// cumsum_col(table, col) → Table with "{col}_cumsum" appended
fn builtin_cumsum_col(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "cumsum_col")?;
    let col_name = require_str(&args[1], "cumsum_col")?;

    let ci = table.col_index(&col_name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("cumsum_col(): column '{col_name}' not found"),
            None,
        )
    })?;

    let vals = col_to_floats(table, ci);
    let mut cum = 0.0f64;
    let cum_vals: Vec<Value> = vals
        .iter()
        .map(|v| match v {
            Some(f) => {
                cum += f;
                Value::Float(cum)
            }
            None => Value::Nil,
        })
        .collect();

    let mut cols = table.columns.clone();
    cols.push(format!("{col_name}_cumsum"));
    let mut rows = table.rows.to_vec();
    for (i, row) in rows.iter_mut().enumerate() {
        row.push(cum_vals[i].clone());
    }
    Ok(Value::Table(Table::new(cols, rows)))
}

/// unnest(table, list_col) → Table with list-valued column exploded to separate rows
fn builtin_unnest(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "unnest")?;
    let col_name = require_str(&args[1], "unnest")?;

    let ci = table.col_index(&col_name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("unnest(): column '{col_name}' not found"),
            None,
        )
    })?;

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    for row in table.rows.iter() {
        match &row[ci] {
            Value::List(items) => {
                if items.is_empty() {
                    // Keep row with Nil for the list column
                    let mut new_row = row.clone();
                    new_row[ci] = Value::Nil;
                    out_rows.push(new_row);
                } else {
                    for item in items.iter() {
                        let mut new_row = row.clone();
                        new_row[ci] = item.clone();
                        out_rows.push(new_row);
                    }
                }
            }
            // Non-list values: keep as-is (treat as single element)
            _ => out_rows.push(row.clone()),
        }
    }

    Ok(Value::Table(Table::new(table.columns.clone(), out_rows)))
}

/// bed_closest(a, b) → Table
/// For each row in A, find the single nearest row in B on the same chrom.
/// Nearest is measured by midpoint distance. If intervals overlap, distance = 0;
/// otherwise distance = gap between them.
/// Returns A columns + all B columns prefixed with "b_" + "distance".
fn builtin_bed_closest(args: Vec<Value>) -> Result<Value> {
    let a = require_table(&args[0], "bed_closest")?;
    let b = require_table(&args[1], "bed_closest")?;

    let a_ivs = extract_bed_intervals(a).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_closest(): table A must have chrom/chr, start, end columns",
            None,
        )
    })?;
    let b_ivs = extract_bed_intervals(b).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            "bed_closest(): table B must have chrom/chr, start, end columns",
            None,
        )
    })?;
    warn_chromosome_names("bed_closest", a, b);

    // Build output columns: A columns + b_<col> for each B column + "distance"
    let mut out_cols = a.columns.clone();
    for bc in &b.columns {
        out_cols.push(format!("b_{bc}"));
    }
    out_cols.push("distance".to_string());

    // Group B intervals by chrom
    let mut b_by_chrom: HashMap<String, Vec<(i64, i64, usize)>> = HashMap::new();
    for (chrom, start, end, ri) in &b_ivs {
        b_by_chrom
            .entry(chrom.clone())
            .or_default()
            .push((*start, *end, *ri));
    }

    let mut out_rows: Vec<Vec<Value>> = Vec::new();
    let b_col_count = b.columns.len();

    for (a_chrom, a_start, a_end, a_ri) in &a_ivs {
        let a_row = &a.rows[*a_ri];

        let best = b_by_chrom.get(a_chrom).and_then(|entries| {
            let a_mid = (*a_start + *a_end) as f64 / 2.0;
            entries
                .iter()
                .map(|&(b_start, b_end, b_ri)| {
                    // Distance: 0 if overlapping, else gap
                    let dist = if *a_end > b_start && b_end > *a_start {
                        0i64
                    } else if *a_end <= b_start {
                        b_start - *a_end
                    } else {
                        *a_start - b_end
                    };
                    // Use midpoint distance as tiebreaker
                    let b_mid = (b_start + b_end) as f64 / 2.0;
                    let mid_dist = (a_mid - b_mid).abs() as i64;
                    (dist, mid_dist, b_ri)
                })
                .min_by_key(|&(dist, mid_dist, _)| (dist, mid_dist))
        });

        let mut row = a_row.clone();
        if let Some((dist, _, b_ri)) = best {
            for val in &b.rows[b_ri] {
                row.push(val.clone());
            }
            row.push(Value::Int(dist));
        } else {
            // No B row on same chrom — fill with Nil
            for _ in 0..b_col_count {
                row.push(Value::Nil);
            }
            row.push(Value::Nil);
        }
        out_rows.push(row);
    }

    Ok(Value::Table(Table::new(out_cols, out_rows)))
}

/// `glimpse(table)` — one line per column with its type and leading values.
///
/// This is `dplyr::glimpse` and `DataFrame.info`, the first thing an R or
/// Python user types when a table appears. BioLang's `str()` converts a value
/// to a string and `describe()` gives statistics; neither answers "what is in
/// this thing", which is what glimpse is for.
fn builtin_glimpse(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "glimpse")?;
    let types = table.column_types();
    let width = table
        .columns
        .iter()
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0);
    // dplyr aligns the values past the widest type label; ragged columns defeat
    // the point of a one-line-per-column view.
    let type_width = types
        .iter()
        .map(|name| name.chars().count() + 2)
        .max()
        .unwrap_or(0);

    let mut lines = vec![
        format!("Rows: {}", table.rows.len()),
        format!("Columns: {}", table.columns.len()),
    ];
    for (index, name) in table.columns.iter().enumerate() {
        // Enough values to recognise the column, not so many that the line wraps.
        let preview: Vec<String> = table
            .rows
            .iter()
            .take(8)
            .map(|row| format!("{}", row[index]))
            .collect();
        let mut joined = preview.join(", ");
        if table.rows.len() > preview.len() {
            joined.push_str(", ...");
        }
        let label = format!("<{}>", types[index]);
        lines.push(format!(
            "$ {name:<width$} {label:<type_width$} {joined}",
            width = width,
            type_width = type_width
        ));
    }
    Ok(Value::Str(lines.join("\n")))
}
