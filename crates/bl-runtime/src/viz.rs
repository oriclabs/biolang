use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};
use std::collections::HashMap;

use crate::builtins::write_output;
use crate::plot::{
    col_range, extract_table_col, get_opt_f64, get_opt_str, parse_options, Scale, SvgCanvas,
};

// ── Registration ────────────────────────────────────────────────

pub fn viz_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("sparkline", Arity::Exact(1)),
        ("bar_chart", Arity::Range(1, 2)),
        ("boxplot", Arity::Range(1, 2)),
        ("heatmap_ascii", Arity::Range(1, 2)),
        ("dotplot", Arity::Range(2, 3)),
        ("quality_plot", Arity::Range(1, 2)),
    ]
}

pub fn is_viz_builtin(name: &str) -> bool {
    matches!(
        name,
        "sparkline"
            | "bar_chart"
            | "boxplot"
            | "heatmap_ascii"
            | "coverage"
            | "dotplot"
            | "alignment_view"
            | "quality_plot"
    )
}

pub fn call_viz_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    check_text_plot_options(name, &args)?;
    match name {
        "sparkline" => builtin_sparkline(args),
        "bar_chart" => builtin_bar_chart(args),
        "boxplot" => builtin_boxplot(args),
        "heatmap_ascii" => builtin_heatmap_ascii(args),
        "coverage" => builtin_coverage(args),
        "dotplot" => builtin_dotplot(args),
        "alignment_view" => builtin_alignment_view(args),
        "quality_plot" => builtin_quality_plot(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown viz builtin '{name}'"),
            None,
        )),
    }
}

/// Where each text plot takes its options, the options it reads, and the
/// formats it draws. Every one takes `format`, as the other plots do.
fn text_plot_options(
    name: &str,
) -> Option<(usize, &'static [&'static str], &'static [&'static str])> {
    const ASCII: &[&str] = &["ascii"];
    const BOTH: &[&str] = &["ascii", "svg"];
    Some(match name {
        "bar_chart" => (
            1,
            &["format", "width", "sort", "limit", "label", "value"],
            ASCII,
        ),
        "boxplot" => (1, &["format", "width"], ASCII),
        "heatmap_ascii" => (1, &["format", "chars", "label"], ASCII),
        "coverage" => (1, &["format", "width", "chrom"], ASCII),
        "dotplot" => (
            2,
            &["format", "window", "threshold", "width", "height"],
            BOTH,
        ),
        "alignment_view" => (
            1,
            &["format", "width", "max_lanes", "region", "height"],
            BOTH,
        ),
        "quality_plot" => (1, &["format", "width", "height"], BOTH),
        _ => return None,
    })
}

/// An option a text plot does not read is an error that lists the ones it
/// does. It was ignored, so a misspelt `widht`, or a `title` the plot never
/// draws, gave the plot as if it had not been written. A format the plot
/// does not draw, svg for an ascii-only plot included, drew ascii.
fn check_text_plot_options(name: &str, args: &[Value]) -> Result<()> {
    let Some((at, known, formats)) = text_plot_options(name) else {
        return Ok(());
    };
    let Some(Value::Record(opts)) = args.get(at) else {
        return Ok(());
    };
    if let Some(unknown) = opts.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(BioLangError::type_error(
            format!(
                "{name}() has no option '{unknown}'; its options are {}",
                known.join(", ")
            ),
            None,
        ));
    }
    match opts.get("format") {
        None => Ok(()),
        Some(Value::Str(format)) if formats.contains(&format.as_str()) => Ok(()),
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{name}() draws format {}, not {other}",
                formats
                    .iter()
                    .map(|f| format!("\"{f}\""))
                    .collect::<Vec<_>>()
                    .join(" or ")
            ),
            None,
        )),
    }
}

// ── Shared helpers ──────────────────────────────────────────────

const SPARK_CHARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

pub(crate) fn nums_from_value(val: &Value, func: &str) -> Result<Vec<f64>> {
    match val {
        Value::List(items) => {
            let mut v = Vec::with_capacity(items.len());
            for item in items.iter() {
                match item {
                    Value::Int(n) => v.push(*n as f64),
                    Value::Float(f) => v.push(*f),
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() list must contain numbers"),
                            None,
                        ))
                    }
                }
            }
            Ok(v)
        }
        _ => Err(BioLangError::type_error(
            format!("{func}() requires List of numbers"),
            None,
        )),
    }
}

pub(crate) fn spark_str(vals: &[f64]) -> String {
    if vals.is_empty() {
        return String::new();
    }
    let (lo, hi) = col_range(vals);
    let span = hi - lo;
    vals.iter()
        .map(|&v| {
            if span < f64::EPSILON {
                SPARK_CHARS[3] // middle block for all-equal
            } else {
                let idx = (((v - lo) / span) * 7.0).round() as usize;
                SPARK_CHARS[idx.min(7)]
            }
        })
        .collect()
}

pub(crate) fn get_opt_usize(opts: &RecordMap, key: &str, default: usize) -> usize {
    opts.get(key)
        .and_then(|v| match v {
            Value::Int(n) => Some(*n as usize),
            Value::Float(f) => Some(*f as usize),
            _ => None,
        })
        .unwrap_or(default)
}

pub(crate) fn get_opt_bool(opts: &RecordMap, key: &str, default: bool) -> bool {
    opts.get(key)
        .and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            _ => None,
        })
        .unwrap_or(default)
}

fn extract_seq_str(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => Ok(seq.data.clone()),
        Value::Str(s) => Ok(s.clone()),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires DNA/RNA/Protein/Str sequence"),
            None,
        )),
    }
}

// ── 1. sparkline ────────────────────────────────────────────────

fn builtin_sparkline(args: Vec<Value>) -> Result<Value> {
    let vals = nums_from_value(&args[0], "sparkline")?;
    Ok(Value::Str(spark_str(&vals)))
}

// ── 2. bar_chart ────────────────────────────────────────────────

/// A value about to be drawn. A missing one is an error: drawn as 0 it is a
/// bar or a point that says something the data does not.
fn plotted_number(value: &Value, func: &str) -> Result<f64> {
    match value.as_float() {
        Some(number) if !number.is_nan() => Ok(number),
        _ => Err(BioLangError::type_error(
            format!("{func}(): the data has a missing value; remove those entries or fill them in first (drop_null, fill_null)"),
            None,
        )),
    }
}

fn builtin_bar_chart(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let width = get_opt_usize(&opts, "width", 40);
    let sort = get_opt_bool(&opts, "sort", false);
    let limit = get_opt_usize(&opts, "limit", 20);

    let mut entries: Vec<(String, f64)> = match &args[0] {
        Value::Record(map) => map
            .iter()
            .map(|(k, v)| Ok((k.clone(), plotted_number(v, "bar_chart")?)))
            .collect::<Result<Vec<_>>>()?,
        Value::Table(table) if table.columns.is_empty() => Vec::new(),
        Value::Table(table) => {
            let label_col = get_opt_str(&opts, "label", &table.columns[0]).to_string();
            let value_col = if table.num_cols() > 1 {
                get_opt_str(&opts, "value", &table.columns[1]).to_string()
            } else {
                get_opt_str(&opts, "value", &table.columns[0]).to_string()
            };
            let li = table.col_index(&label_col).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("bar_chart(): column '{label_col}' not found"),
                    None,
                )
            })?;
            let vi = table.col_index(&value_col).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("bar_chart(): column '{value_col}' not found"),
                    None,
                )
            })?;
            table
                .rows
                .iter()
                .map(|row| {
                    let label = match &row[li] {
                        Value::Str(s) => s.clone(),
                        other => format!("{other}"),
                    };
                    Ok((label, plotted_number(&row[vi], "bar_chart")?))
                })
                .collect::<Result<Vec<_>>>()?
        }
        // A list of numbers draws a bar for each, labelled by its index. It
        // drew nothing.
        Value::List(items)
            if items
                .iter()
                .all(|item| matches!(item, Value::Int(_) | Value::Float(_) | Value::Nil)) =>
        {
            items
                .iter()
                .enumerate()
                .map(|(i, item)| Ok((i.to_string(), plotted_number(item, "bar_chart")?)))
                .collect::<Result<Vec<_>>>()?
        }
        // A list of records, such as head() of a k-mer stream.
        Value::List(items) => items
            .iter()
            .map(|item| record_bar(item, &opts))
            .collect::<Result<Vec<_>>>()?,
        Value::Stream(s) => {
            // Consume up to `limit` items from the stream
            let mut entries = Vec::new();
            for _ in 0..limit {
                match s.next_checked()? {
                    Some(item) => entries.push(record_bar(&item, &opts)?),
                    None => break,
                }
            }
            entries
        }
        _ => {
            return Err(BioLangError::type_error(
                "bar_chart() requires Record, Table, List, or Stream",
                None,
            ))
        }
    };

    if sort {
        entries.sort_by(|a, b| a.1.order_down(&b.1));
    }
    if entries.len() > limit {
        entries.truncate(limit);
    }

    let max_val = entries
        .iter()
        .map(|(_, v)| *v)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_label = entries.iter().map(|(l, _)| l.len()).max().unwrap_or(0);

    let mut out = String::new();
    for (label, val) in &entries {
        let bar_len = if max_val > 0.0 {
            ((*val / max_val) * width as f64).round() as usize
        } else {
            0
        };
        let bar: String = "█".repeat(bar_len);
        out.push_str(&format!(
            "  {:>w$} |{} {}\n",
            label,
            bar,
            format_num(*val),
            w = max_label
        ));
    }
    write_output(&out);
    Ok(Value::Nil)
}

/// The label and value of the bar a record draws. The `label` and `value`
/// options name the fields; otherwise the usual names are tried, then the
/// first text field and the first number, so `{category, count}` draws as it
/// reads. A record with nothing to draw is an error naming its fields: it was
/// skipped, which drew a chart without it, or nothing at all.
fn record_bar(item: &Value, opts: &RecordMap) -> Result<(String, f64)> {
    let Value::Record(rec) = item else {
        return Err(BioLangError::type_error(
            format!(
                "bar_chart() draws a list of records, got {}",
                item.type_of()
            ),
            None,
        ));
    };
    let fields = || {
        rec.keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let missing = |what: &str, option: &str| {
        BioLangError::type_error(
            format!(
                "bar_chart(): a record has no {what} (its fields: {}); name one with {{{option}: \"field\"}}",
                fields()
            ),
            None,
        )
    };
    let field = |option: &str, usual: &[&str], fits: fn(&Value) -> bool| match opts.get(option) {
        Some(Value::Str(name)) => rec.get(name.as_str()),
        _ => usual
            .iter()
            .find_map(|key| rec.get(*key))
            .or_else(|| rec.values().find(|value| fits(value))),
    };
    let value = field("value", &["count", "value", "score", "n"], |v| {
        matches!(v, Value::Int(_) | Value::Float(_))
    })
    .ok_or_else(|| missing("number to draw", "value"))?;
    let label = field("label", &["kmer", "name", "label", "key", "id"], |v| {
        matches!(v, Value::Str(_))
    })
    .ok_or_else(|| missing("text to label its bar", "label"))?;
    let label = match label {
        Value::Str(s) => s.clone(),
        other => format!("{other}"),
    };
    Ok((label, plotted_number(value, "bar_chart")?))
}

// ── 3. boxplot ──────────────────────────────────────────────────

fn builtin_boxplot(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let width = get_opt_usize(&opts, "width", 60);

    match &args[0] {
        Value::List(_) => {
            let vals = nums_from_value(&args[0], "boxplot")?;
            if vals.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "boxplot() empty list",
                    None,
                ));
            }
            render_boxplot("values", &vals, width);
        }
        Value::Table(table) => {
            for col in &table.columns {
                let vals = extract_table_col(table, col)?;
                let finite: Vec<f64> = vals.into_iter().filter(|v| v.is_finite()).collect();
                if finite.is_empty() {
                    continue;
                }
                render_boxplot(col, &finite, width);
            }
        }
        _ => {
            return Err(BioLangError::type_error(
                "boxplot() requires List or Table",
                None,
            ))
        }
    }

    Ok(Value::Nil)
}

fn render_boxplot(name: &str, vals: &[f64], width: usize) {
    write_output(&boxplot_text(name, vals, width));
}

/// One box-and-whisker line with its scale and summary.
///
/// The quartiles are the ones `quantile()` reports (linear interpolation), so
/// the picture and a number computed beside it describe the same data. The
/// whiskers follow Tukey's rule: they reach the furthest values within 1.5
/// IQR of the box, and anything beyond is drawn as `o`. Running the whiskers
/// to the minimum and maximum hid exactly the values a box plot is drawn to
/// show.
fn boxplot_text(name: &str, vals: &[f64], width: usize) -> String {
    let width = width.max(10);
    let mut sorted: Vec<f64> = vals.to_vec();
    sorted.sort_by(|a, b| a.order(b));
    let n = sorted.len();
    let lo = sorted[0];
    let hi = sorted[n - 1];
    let quantile = |p: f64| {
        let h = (n - 1) as f64 * p;
        let lower = h.floor() as usize;
        let upper = (lower + 1).min(n - 1);
        sorted[lower] + (h - h.floor()) * (sorted[upper] - sorted[lower])
    };
    let q1 = quantile(0.25);
    let med = quantile(0.5);
    let q3 = quantile(0.75);
    let iqr = q3 - q1;
    let (low_fence, high_fence) = (q1 - 1.5 * iqr, q3 + 1.5 * iqr);
    let whisker_lo = sorted
        .iter()
        .copied()
        .find(|v| *v >= low_fence)
        .unwrap_or(lo)
        .min(q1);
    let whisker_hi = sorted
        .iter()
        .rev()
        .copied()
        .find(|v| *v <= high_fence)
        .unwrap_or(hi)
        .max(q3);
    let outliers: Vec<f64> = sorted
        .iter()
        .copied()
        .filter(|v| *v < low_fence || *v > high_fence)
        .collect();
    let mean = vals.iter().sum::<f64>() / n as f64;
    let span = hi - lo;

    let mut out = String::new();
    out.push_str(&format!("  {name}\n"));

    if span < f64::EPSILON {
        // All values the same
        let mid = width / 2;
        let line: String = " ".repeat(mid) + "|";
        out.push_str(&format!("  {line}\n"));
    } else {
        let map = |v: f64| -> usize { ((v - lo) / span * (width - 1) as f64).round() as usize };
        let ilo = map(whisker_lo);
        let iq1 = map(q1);
        let imed = map(med);
        let iq3 = map(q3);
        let ihi = map(whisker_hi);

        let mut chars: Vec<char> = vec![' '; width];
        for value in &outliers {
            chars[map(*value)] = 'o';
        }
        for slot in chars.iter_mut().take(ihi + 1).skip(ilo) {
            *slot = '─';
        }
        chars[ilo] = '├';
        chars[ihi] = '┤';
        chars[iq1] = '[';
        chars[iq3] = ']';
        chars[imed] = '|';

        let line: String = chars.into_iter().collect();
        out.push_str(&format!("  {}\n", line.trim_end()));
    }

    out.push_str(&format!(
        "  {:.2}{:>w$}\n",
        lo,
        format!("{:.2}", hi),
        w = width - format!("{:.2}", lo).len()
    ));
    out.push_str(&format!(
        "  n={}  mean={:.2}  median={:.2}  Q1={:.2}  Q3={:.2}",
        n, mean, med, q1, q3
    ));
    if !outliers.is_empty() {
        out.push_str(&format!("  outliers={}", outliers.len()));
    }
    out.push('\n');
    out
}

// ── 4. heatmap_ascii ────────────────────────────────────────────

fn builtin_heatmap_ascii(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let heat_chars: Vec<char> = get_opt_str(&opts, "chars", " ░▒▓█").chars().collect();

    let (row_names, col_names, data) = match &args[0] {
        Value::Table(table) => heatmap_table(table, &opts)?,
        Value::Matrix(m) => {
            let row_names: Vec<String> = m
                .row_names
                .clone()
                .unwrap_or_else(|| (0..m.nrow).map(|i| format!("row{i}")).collect());
            let col_names: Vec<String> = m
                .col_names
                .clone()
                .unwrap_or_else(|| (0..m.ncol).map(|i| format!("col{i}")).collect());
            let mut data = vec![vec![0.0; m.ncol]; m.nrow];
            for r in 0..m.nrow {
                for c in 0..m.ncol {
                    data[r][c] = m.data[r * m.ncol + c];
                }
            }
            (row_names, col_names, data)
        }
        Value::List(rows) => {
            let mut data: Vec<Vec<f64>> = Vec::new();
            for (i, row_val) in rows.iter().enumerate() {
                match row_val {
                    Value::List(cols) => {
                        let row: Vec<f64> = cols
                            .iter()
                            .map(|v| match v {
                                Value::Int(n) => *n as f64,
                                Value::Float(f) => *f,
                                _ => f64::NAN,
                            })
                            .collect();
                        data.push(row);
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("heatmap_ascii() row {i} is not a list"),
                            None,
                        ))
                    }
                }
            }
            let nrows = data.len();
            let ncols = if nrows > 0 { data[0].len() } else { 0 };
            let row_names: Vec<String> = (0..nrows).map(|i| format!("row{i}")).collect();
            let col_names: Vec<String> = (0..ncols).map(|i| format!("col{i}")).collect();
            (row_names, col_names, data)
        }
        _ => {
            return Err(BioLangError::type_error(
                "heatmap_ascii() requires Table, Matrix, or nested List",
                None,
            ))
        }
    };

    // Find global range
    let mut all: Vec<f64> = Vec::new();
    for row in &data {
        for &v in row {
            if v.is_finite() {
                all.push(v);
            }
        }
    }
    let (vmin, vmax) = col_range(&all);
    let nlevels = heat_chars.len();

    // Compute max label width
    let max_row_label = row_names.iter().map(|s| s.len()).max().unwrap_or(0);

    let mut out = String::new();
    // Column header: each name in full, its column as wide as the name, and
    // each cell filling its column. Names cut to two characters ("co co")
    // could not be told apart.
    let widths: Vec<usize> = col_names
        .iter()
        .map(|name| name.chars().count().max(2))
        .collect();
    out.push_str(&format!("  {:>w$}  ", "", w = max_row_label));
    for (col, &width) in col_names.iter().zip(&widths) {
        out.push_str(&format!("{col:<width$} "));
    }
    out.push('\n');

    for (ri, row) in data.iter().enumerate() {
        out.push_str(&format!("  {:>w$}  ", row_names[ri], w = max_row_label));
        for (ci, &v) in row.iter().enumerate() {
            let width = widths.get(ci).copied().unwrap_or(2);
            let t = if (vmax - vmin).abs() < f64::EPSILON {
                0.5
            } else {
                (v - vmin) / (vmax - vmin)
            };
            let idx = (t * (nlevels - 1) as f64).round() as usize;
            let ch = heat_chars[idx.min(nlevels - 1)];
            out.push_str(&ch.to_string().repeat(width));
            out.push(' ');
        }
        out.push('\n');
    }

    write_output(&out);
    Ok(Value::Nil)
}

/// The row labels, column names and cells of a table drawn as a heatmap.
///
/// A text column labels the rows (the `label` option names one), as a gene
/// column does in an expression table. It was drawn as a column of blank
/// cells, and the rows were labelled row0, row1 and so on. A second text
/// column is an error: it has no cells to draw.
fn heatmap_table(
    table: &bl_core::value::Table,
    opts: &RecordMap,
) -> Result<(Vec<String>, Vec<String>, Vec<Vec<f64>>)> {
    let is_text = |ci: usize| {
        table
            .rows
            .iter()
            .any(|row| matches!(&row[ci], Value::Str(s) if s.trim().parse::<f64>().is_err()))
    };
    let text_columns: Vec<usize> = (0..table.num_cols()).filter(|&ci| is_text(ci)).collect();
    let label = match opts.get("label") {
        Some(Value::Str(name)) => Some(table.col_index(name).ok_or_else(|| {
            BioLangError::type_error(
                format!("heatmap_ascii(): there is no column '{name}' to label the rows"),
                None,
            )
        })?),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "heatmap_ascii(): label names a column, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
        None => text_columns.first().copied(),
    };
    if let Some(&ci) = text_columns.iter().find(|&&ci| Some(ci) != label) {
        return Err(BioLangError::type_error(
            format!(
                "heatmap_ascii(): column '{}' is text, and only one column labels the rows; select() the columns to draw",
                table.columns[ci]
            ),
            None,
        ));
    }
    let row_names: Vec<String> = match label {
        Some(ci) => table
            .rows
            .iter()
            .map(|row| match &row[ci] {
                Value::Str(s) => s.clone(),
                other => format!("{other}"),
            })
            .collect(),
        None => (0..table.num_rows()).map(|i| format!("row{i}")).collect(),
    };
    let cells: Vec<usize> = (0..table.num_cols())
        .filter(|&ci| Some(ci) != label)
        .collect();
    let col_names = cells.iter().map(|&ci| table.columns[ci].clone()).collect();
    let data = table
        .rows
        .iter()
        .map(|row| {
            cells
                .iter()
                .map(|&ci| match &row[ci] {
                    Value::Int(n) => *n as f64,
                    Value::Float(f) => *f,
                    Value::Str(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
                    _ => f64::NAN,
                })
                .collect()
        })
        .collect();
    Ok((row_names, col_names, data))
}

// ── 5. coverage ─────────────────────────────────────────────────

fn builtin_coverage(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let width = get_opt_usize(&opts, "width", 80);

    match &args[0] {
        Value::List(items) if !items.is_empty() && matches!(&items[0], Value::List(_)) => {
            // List<List<Int>> — interval pairs [start, end]
            let mut intervals: Vec<(i64, i64)> = Vec::new();
            for item in items.iter() {
                if let Value::List(pair) = item {
                    if pair.len() >= 2 {
                        let s = pair[0].as_float().unwrap_or(0.0) as i64;
                        let e = pair[1].as_float().unwrap_or(0.0) as i64;
                        intervals.push((s, e));
                    }
                }
            }

            // Determine region from args or data
            let chrom_label = if args.len() > 1 {
                if let Value::Str(s) = &args[1] {
                    s.clone()
                } else {
                    "region".to_string()
                }
            } else {
                "region".to_string()
            };
            let region_start = if args.len() > 2 {
                args[2].as_float().unwrap_or(0.0) as i64
            } else {
                intervals.iter().map(|i| i.0).min().unwrap_or(0)
            };
            let region_end = if args.len() > 3 {
                args[3].as_float().unwrap_or(0.0) as i64
            } else {
                intervals.iter().map(|i| i.1).max().unwrap_or(1)
            };

            let span = (region_end - region_start).max(1) as usize;
            let mut depth = vec![0i64; span];
            for (s, e) in &intervals {
                let lo = ((*s - region_start).max(0)) as usize;
                let hi = ((*e - region_start).min(span as i64)) as usize;
                for pos in lo..hi.min(span) {
                    depth[pos] += 1;
                }
            }

            // Bin to display width
            let bin_size = (span as f64 / width as f64).max(1.0);
            let mut binned: Vec<f64> = Vec::new();
            let mut i = 0.0;
            while (i as usize) < span {
                let lo = i as usize;
                let hi = ((i + bin_size) as usize).min(span);
                if lo < hi {
                    let sum: i64 = depth[lo..hi].iter().sum();
                    binned.push(sum as f64 / (hi - lo) as f64);
                }
                i += bin_size;
            }

            let line = spark_str(&binned);
            let max_depth = depth.iter().max().unwrap_or(&0);
            let mean_depth = if span > 0 {
                depth.iter().sum::<i64>() as f64 / span as f64
            } else {
                0.0
            };
            let mut out = String::new();
            out.push_str(&format!("  {chrom_label}:{region_start}-{region_end}\n"));
            out.push_str(&format!("  {line}\n"));
            out.push_str(&format!(
                "  max_depth={max_depth}  mean_depth={mean_depth:.1}  intervals={}\n",
                intervals.len()
            ));
            write_output(&out);
        }
        Value::List(_) => {
            let vals = nums_from_value(&args[0], "coverage")?;
            let binned = bin_values(&vals, width);
            let line = spark_str(&binned);
            write_output(&format!("  {line}\n"));
        }
        Value::Table(table) => {
            // bedGraph format: chrom, start, end, value
            let chrom_filter = get_opt_str(&opts, "chrom", "").to_string();
            let chrom_idx = table.col_index("chrom").or_else(|| table.col_index("chr"));
            let start_idx = table.col_index("start");
            let end_idx = table.col_index("end");
            let val_idx = table
                .col_index("value")
                .or_else(|| table.col_index("score"));

            if chrom_idx.is_none() || start_idx.is_none() || end_idx.is_none() || val_idx.is_none()
            {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "coverage() table needs chrom/start/end/value columns",
                    None,
                ));
            }

            let ci = chrom_idx.unwrap();
            let si = start_idx.unwrap();
            let ei = end_idx.unwrap();
            let vi = val_idx.unwrap();

            // Group by chrom
            let mut chroms: Vec<String> = Vec::new();
            let mut chrom_data: HashMap<String, Vec<(f64, f64, f64)>> = HashMap::new();

            for row in table.rows.iter() {
                let chrom = match &row[ci] {
                    Value::Str(s) => s.clone(),
                    _ => continue,
                };
                if !chrom_filter.is_empty() && chrom != chrom_filter {
                    continue;
                }
                let start = plotted_number(&row[si], "coverage")?;
                let end = plotted_number(&row[ei], "coverage")?;
                let val = plotted_number(&row[vi], "coverage")?;

                if !chrom_data.contains_key(&chrom) {
                    chroms.push(chrom.clone());
                }
                chrom_data.entry(chrom).or_default().push((start, end, val));
            }

            let max_chrom_len = chroms.iter().map(|c| c.len()).max().unwrap_or(4);

            for chrom in &chroms {
                if let Some(regions) = chrom_data.get(chrom) {
                    let global_start = regions.iter().map(|r| r.0).fold(f64::INFINITY, f64::min);
                    let global_end = regions
                        .iter()
                        .map(|r| r.1)
                        .fold(f64::NEG_INFINITY, f64::max);
                    let span = global_end - global_start;
                    if span <= 0.0 {
                        continue;
                    }

                    let mut bins = vec![0.0f64; width];
                    for &(start, end, val) in regions {
                        let b0 = ((start - global_start) / span * width as f64) as usize;
                        let b1 = ((end - global_start) / span * width as f64).ceil() as usize;
                        for b in b0..b1.min(width) {
                            bins[b] += val;
                        }
                    }

                    let line = spark_str(&bins);
                    write_output(&format!("  {:>w$}  {line}\n", chrom, w = max_chrom_len));
                }
            }
        }
        _ => {
            return Err(BioLangError::type_error(
                "coverage() requires List or bedGraph Table",
                None,
            ))
        }
    }

    Ok(Value::Nil)
}

fn bin_values(vals: &[f64], nbins: usize) -> Vec<f64> {
    if vals.is_empty() || nbins == 0 {
        return vec![0.0; nbins];
    }
    let mut bins = vec![0.0; nbins];
    let mut counts = vec![0usize; nbins];
    let chunk = vals.len() as f64 / nbins as f64;
    for (i, &v) in vals.iter().enumerate() {
        let b = (i as f64 / chunk) as usize;
        let b = b.min(nbins - 1);
        bins[b] += v;
        counts[b] += 1;
    }
    for i in 0..nbins {
        if counts[i] > 0 {
            bins[i] /= counts[i] as f64;
        }
    }
    bins
}

// ── 6. dotplot ──────────────────────────────────────────────────

fn builtin_dotplot(args: Vec<Value>) -> Result<Value> {
    let seq1 = extract_seq_str(&args[0], "dotplot")?;
    let seq2 = extract_seq_str(&args[1], "dotplot")?;
    let opts = if args.len() > 2 {
        if let Value::Record(map) = &args[2] {
            map.clone()
        } else {
            RecordMap::new().into()
        }
    } else {
        RecordMap::new().into()
    };

    let window = get_opt_usize(&opts, "window", 5);
    let threshold = get_opt_usize(&opts, "threshold", 3);
    let format = get_opt_str(&opts, "format", "ascii").to_string();

    let s1: Vec<char> = seq1.chars().collect();
    let s2: Vec<char> = seq2.chars().collect();

    if s1.len() < window || s2.len() < window {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("dotplot() sequences must be >= window size ({window})"),
            None,
        ));
    }

    // Compute k-mer match positions
    let matches = compute_dotplot_matches(&s1, &s2, window, threshold);

    if format == "svg" {
        let w = get_opt_f64(&opts, "width", 800.0);
        let h = get_opt_f64(&opts, "height", 800.0);
        return dotplot_svg(&s1, &s2, &matches, w, h);
    }

    // ASCII mode
    let grid_w = 60.min(s1.len() - window + 1);
    let grid_h = 40.min(s2.len() - window + 1);
    let step_x = (s1.len() - window + 1) as f64 / grid_w as f64;
    let step_y = (s2.len() - window + 1) as f64 / grid_h as f64;

    // Build subsampled grid
    let mut grid = vec![vec![false; grid_w]; grid_h];
    for &(x, y) in &matches {
        let gx = (x as f64 / step_x) as usize;
        let gy = (y as f64 / step_y) as usize;
        if gx < grid_w && gy < grid_h {
            grid[gy][gx] = true;
        }
    }

    let mut out = String::new();
    out.push_str("  Dotplot\n");
    out.push_str(&format!(
        "  seq1: {} bp  seq2: {} bp  window={window}\n",
        s1.len(),
        s2.len()
    ));
    for row in &grid {
        out.push_str("  ");
        for &cell in row {
            out.push(if cell { '●' } else { '·' });
        }
        out.push('\n');
    }
    write_output(&out);
    Ok(Value::Nil)
}

fn compute_dotplot_matches(
    s1: &[char],
    s2: &[char],
    window: usize,
    threshold: usize,
) -> Vec<(usize, usize)> {
    let mut matches = Vec::new();
    let n1 = s1.len().saturating_sub(window - 1);
    let n2 = s2.len().saturating_sub(window - 1);

    for i in 0..n1 {
        for j in 0..n2 {
            let mut count = 0;
            for k in 0..window {
                if s1[i + k].eq_ignore_ascii_case(&s2[j + k]) {
                    count += 1;
                }
            }
            if count >= threshold {
                matches.push((i, j));
            }
        }
    }
    matches
}

fn dotplot_svg(
    s1: &[char],
    s2: &[char],
    matches: &[(usize, usize)],
    width: f64,
    height: f64,
) -> Result<Value> {
    let mut canvas = SvgCanvas::new(width, height);
    canvas.margin.left = 60.0;
    canvas.margin.bottom = 60.0;

    let n1 = s1.len() as f64;
    let n2 = s2.len() as f64;
    let x_scale = Scale {
        domain: (0.0, n1),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: (0.0, n2),
        range: (canvas.margin.top, canvas.margin.top + canvas.plot_height()),
    };

    let r = (canvas.plot_width() / n1).max(1.0).min(3.0);
    for &(x, y) in matches {
        canvas.add_circle(x_scale.map(x as f64), y_scale.map(y as f64), r, "#4e79a7");
    }

    let d_x = Scale {
        domain: (0.0, n1),
        range: (0.0, n1),
    };
    let d_y = Scale {
        domain: (0.0, n2),
        range: (0.0, n2),
    };
    canvas.draw_x_axis(&d_x, "Sequence 1");
    canvas.draw_y_axis(&d_y, "Sequence 2");
    canvas.draw_title("Dot Plot");

    Ok(Value::Str(canvas.render()))
}

// ── 7. alignment_view ───────────────────────────────────────────

fn builtin_alignment_view(args: Vec<Value>) -> Result<Value> {
    // List<Str> → multiple sequence alignment display
    if let Value::List(items) = &args[0] {
        if !items.is_empty() && matches!(&items[0], Value::Str(_)) {
            return alignment_view_msa(items);
        }
    }
    let table = match &args[0] {
        Value::Table(t) => t,
        _ => {
            return Err(BioLangError::type_error(
                "alignment_view() requires Table (SAM data) or List<Str> (aligned sequences)",
                None,
            ))
        }
    };
    let opts = parse_options(&args);
    let display_width = get_opt_usize(&opts, "width", 80);
    let max_lanes = get_opt_usize(&opts, "max_lanes", 30);
    let format = get_opt_str(&opts, "format", "ascii").to_string();
    let region_str = get_opt_str(&opts, "region", "").to_string();

    // Parse reads from table
    let pos_idx = table.col_index("pos").ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "alignment_view() needs 'pos' column",
            None,
        )
    })?;
    let cigar_idx = table.col_index("cigar").ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "alignment_view() needs 'cigar' column",
            None,
        )
    })?;
    let flag_idx = table.col_index("flag");
    let qname_idx = table.col_index("qname");

    let mut reads: Vec<AlignRead> = Vec::new();
    for row in table.rows.iter() {
        let pos = row[pos_idx].as_float().unwrap_or(0.0) as i64;
        let cigar = match &row[cigar_idx] {
            Value::Str(s) => s.clone(),
            _ => continue,
        };
        let ref_len = reference_length(&cigar) as i64;
        let flag = flag_idx.and_then(|i| row[i].as_float()).unwrap_or(0.0) as u16;
        let name = qname_idx
            .and_then(|i| row[i].as_str().map(|s| s.to_string()))
            .unwrap_or_default();

        reads.push(AlignRead {
            _name: name,
            pos,
            end: pos + ref_len,
            flag,
            _cigar: cigar,
        });
    }

    if reads.is_empty() {
        write_output("  (no reads)\n");
        return Ok(Value::Nil);
    }

    // Filter by region if specified
    if !region_str.is_empty() {
        if let Some((_, start, end)) = parse_region(&region_str) {
            reads.retain(|r| r.end > start && r.pos < end);
        }
    }

    reads.sort_by_key(|r| r.pos);

    // Determine display range
    let view_start = reads.iter().map(|r| r.pos).min().unwrap_or(0);
    let view_end = reads.iter().map(|r| r.end).max().unwrap_or(view_start + 1);

    if format == "svg" {
        let w = get_opt_f64(&opts, "width", 1000.0);
        let h = get_opt_f64(&opts, "height", 400.0);
        return alignment_svg(&reads, view_start, view_end, w, h, max_lanes);
    }

    // ASCII alignment view
    let span = (view_end - view_start).max(1) as f64;

    // Coverage depth
    let mut depth = vec![0u32; display_width];
    for read in &reads {
        let b0 = ((read.pos - view_start) as f64 / span * display_width as f64) as usize;
        let b1 = ((read.end - view_start) as f64 / span * display_width as f64).ceil() as usize;
        for b in b0..b1.min(display_width) {
            depth[b] += 1;
        }
    }
    let depth_f: Vec<f64> = depth.iter().map(|&d| d as f64).collect();
    let cov_line = spark_str(&depth_f);

    // Greedy lane packing
    let lanes = pack_lanes(&reads, view_start, span, display_width, max_lanes);

    let mut out = String::new();
    out.push_str(&format!(
        "  Region: {}–{} ({} reads)\n",
        view_start,
        view_end,
        reads.len()
    ));
    out.push_str(&format!("  Depth: {cov_line}\n"));

    for lane in &lanes {
        let mut line = vec![' '; display_width];
        for &ri in lane {
            let read = &reads[ri];
            let b0 =
                ((read.pos - view_start) as f64 / span * display_width as f64).round() as usize;
            let b1 =
                ((read.end - view_start) as f64 / span * display_width as f64).round() as usize;
            let is_reverse = read.flag & 0x10 != 0;
            let ch = if is_reverse { '<' } else { '>' };
            for b in b0..b1.min(display_width) {
                line[b] = ch;
            }
        }
        let s: String = line.into_iter().collect();
        out.push_str(&format!("  {s}\n"));
    }

    write_output(&out);
    Ok(Value::Nil)
}

struct AlignRead {
    _name: String,
    pos: i64,
    end: i64,
    flag: u16,
    _cigar: String,
}

fn parse_cigar(cigar: &str) -> Vec<(u32, char)> {
    let mut ops = Vec::new();
    let mut num = 0u32;
    for ch in cigar.chars() {
        if ch.is_ascii_digit() {
            num = num * 10 + (ch as u32 - '0' as u32);
        } else {
            ops.push((num, ch));
            num = 0;
        }
    }
    ops
}

fn reference_length(cigar: &str) -> u32 {
    parse_cigar(cigar)
        .iter()
        .filter(|(_, op)| matches!(op, 'M' | 'D' | 'N' | 'X' | '='))
        .map(|(n, _)| n)
        .sum()
}

fn parse_region(region: &str) -> Option<(String, i64, i64)> {
    // Format: chr1:10000-20000
    let parts: Vec<&str> = region.splitn(2, ':').collect();
    if parts.len() != 2 {
        return None;
    }
    let chrom = parts[0].to_string();
    let range_parts: Vec<&str> = parts[1].split('-').collect();
    if range_parts.len() != 2 {
        return None;
    }
    let start = range_parts[0].replace(',', "").parse::<i64>().ok()?;
    let end = range_parts[1].replace(',', "").parse::<i64>().ok()?;
    Some((chrom, start, end))
}

fn pack_lanes(
    reads: &[AlignRead],
    view_start: i64,
    span: f64,
    display_width: usize,
    max_lanes: usize,
) -> Vec<Vec<usize>> {
    let mut lanes: Vec<Vec<usize>> = Vec::new();
    let mut lane_ends: Vec<usize> = Vec::new(); // rightmost occupied column per lane

    for (ri, read) in reads.iter().enumerate() {
        let b0 = ((read.pos - view_start) as f64 / span * display_width as f64).round() as usize;
        let b1 = ((read.end - view_start) as f64 / span * display_width as f64).round() as usize;
        let b1 = b1.min(display_width);

        // Find first lane where this read fits
        let mut placed = false;
        for (li, end) in lane_ends.iter_mut().enumerate() {
            if b0 > *end {
                lanes[li].push(ri);
                *end = b1;
                placed = true;
                break;
            }
        }
        if !placed && lanes.len() < max_lanes {
            lanes.push(vec![ri]);
            lane_ends.push(b1);
        }
    }
    lanes
}

/// Render a multiple sequence alignment from a list of aligned strings
fn alignment_view_msa(seqs: &[Value]) -> Result<Value> {
    let strings: Vec<&str> = seqs
        .iter()
        .filter_map(|v| {
            if let Value::Str(s) = v {
                Some(s.as_str())
            } else {
                None
            }
        })
        .collect();

    if strings.is_empty() {
        write_output("  (no sequences)\n");
        return Ok(Value::Nil);
    }

    let max_len = strings.iter().map(|s| s.len()).max().unwrap_or(0);
    let reference = strings[0]; // first sequence is the reference

    let mut out = String::new();
    let label_w = format!("seq{}", strings.len()).len().max(3);

    // Build consensus line showing mismatches and gaps
    for (i, seq) in strings.iter().enumerate() {
        out.push_str(&format!(
            "  {:>width$}  ",
            format!("seq{}", i + 1),
            width = label_w
        ));
        for (j, ch) in seq.chars().enumerate() {
            if i == 0 {
                // Reference row: show as-is
                out.push(ch);
            } else {
                let ref_ch = reference.chars().nth(j);
                match ref_ch {
                    Some(r) if r == ch => out.push('.'), // match → dot
                    _ if ch == '-' => out.push('-'),     // gap
                    _ => out.push(ch),                   // mismatch → show base
                }
            }
        }
        out.push('\n');
    }

    // Consensus line
    out.push_str(&format!("  {:>width$}  ", "", width = label_w));
    for j in 0..max_len {
        let mut bases: Vec<char> = Vec::new();
        for seq in &strings {
            if let Some(ch) = seq.chars().nth(j) {
                if ch != '-' {
                    bases.push(ch);
                }
            }
        }
        if bases.is_empty() {
            out.push(' ');
        } else {
            let all_same = bases.iter().all(|&b| b == bases[0]);
            if all_same {
                out.push('*');
            } else {
                out.push(' ');
            }
        }
    }
    out.push('\n');

    write_output(&out);
    Ok(Value::Nil)
}

fn alignment_svg(
    reads: &[AlignRead],
    view_start: i64,
    view_end: i64,
    width: f64,
    height: f64,
    max_lanes: usize,
) -> Result<Value> {
    let mut canvas = SvgCanvas::new(width, height);
    canvas.margin.top = 60.0;
    canvas.margin.bottom = 40.0;

    let span = (view_end - view_start).max(1) as f64;
    let x_scale = Scale {
        domain: (view_start as f64, view_end as f64),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };

    // Coverage depth (pixel resolution)
    let px_width = canvas.plot_width() as usize;
    let mut depth = vec![0u32; px_width];
    for read in reads {
        let b0 = ((read.pos - view_start) as f64 / span * px_width as f64) as usize;
        let b1 = ((read.end - view_start) as f64 / span * px_width as f64).ceil() as usize;
        for b in b0..b1.min(px_width) {
            depth[b] += 1;
        }
    }
    let max_depth = *depth.iter().max().unwrap_or(&1) as f64;

    // Draw coverage area (top 40px)
    let cov_top = canvas.margin.top;
    let cov_height = 35.0;
    for (i, &d) in depth.iter().enumerate() {
        let h = (d as f64 / max_depth) * cov_height;
        let x = canvas.margin.left + i as f64;
        canvas.add_rect(x, cov_top + cov_height - h, 1.0, h, "#cccccc");
    }

    // Lane packing
    let lanes = pack_lanes(reads, view_start, span, px_width, max_lanes);
    let lane_h = 8.0;
    let lane_gap = 2.0;
    let reads_top = cov_top + cov_height + 10.0;

    for (li, lane) in lanes.iter().enumerate() {
        let y = reads_top + li as f64 * (lane_h + lane_gap);
        for &ri in lane {
            let read = &reads[ri];
            let x1 = x_scale.map(read.pos as f64);
            let x2 = x_scale.map(read.end as f64);
            let is_reverse = read.flag & 0x10 != 0;
            let color = if is_reverse { "#e15759" } else { "#4e79a7" };
            canvas.add_rect(x1, y, (x2 - x1).max(1.0), lane_h, color);
        }
    }

    let d_x = Scale {
        domain: (view_start as f64, view_end as f64),
        range: (view_start as f64, view_end as f64),
    };
    canvas.draw_x_axis(&d_x, "Position");
    canvas.draw_title("Alignment View");

    Ok(Value::Str(canvas.render()))
}

// ── 8. quality_plot ─────────────────────────────────────────────

fn builtin_quality_plot(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let format = get_opt_str(&opts, "format", "ascii").to_string();

    // Convert PHRED+33 quality string to list of quality scores
    let resolved_arg = match &args[0] {
        Value::Str(s) => {
            let quals: Vec<Value> = s
                .bytes()
                .map(|b| Value::Int((b.saturating_sub(33)) as i64))
                .collect();
            Value::List((quals).into())
        }
        other => other.clone(),
    };

    match &resolved_arg {
        Value::List(items) if !items.is_empty() => {
            // Check if it's List<Int> (single read) or List<List<Int>> (multi read)
            match &items[0] {
                Value::Int(_) | Value::Float(_) => {
                    // Single read quality
                    let quals: Vec<f64> = items
                        .iter()
                        .map(|v| plotted_number(v, "quality_plot"))
                        .collect::<Result<Vec<_>>>()?;

                    if format == "svg" {
                        let w = get_opt_f64(&opts, "width", 800.0);
                        let h = get_opt_f64(&opts, "height", 400.0);
                        return quality_svg_single(&quals, w, h);
                    }

                    // ASCII: per-base sparkline with quality zones
                    let normalized: Vec<f64> = quals
                        .iter()
                        .map(|&q| (q / 42.0).clamp(0.0, 1.0) * 42.0)
                        .collect();
                    let line = spark_str(&normalized);
                    let mut out = String::new();
                    out.push_str("  Quality per base position\n");
                    out.push_str(&format!("  {line}\n"));
                    out.push_str(&format!(
                        "  n={} min={:.0} max={:.0} mean={:.1}\n",
                        quals.len(),
                        quals.iter().cloned().fold(f64::INFINITY, f64::min),
                        quals.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                        quals.iter().sum::<f64>() / quals.len() as f64
                    ));
                    write_output(&out);
                    Ok(Value::Nil)
                }
                Value::List(_) => {
                    // Multi-read: compute per-position medians
                    let read_quals: Vec<Vec<f64>> = items
                        .iter()
                        .filter_map(|v| {
                            if let Value::List(inner) = v {
                                Some(
                                    inner
                                        .iter()
                                        .map(|q| plotted_number(q, "quality_plot"))
                                        .collect::<Result<Vec<f64>>>(),
                                )
                            } else {
                                None
                            }
                        })
                        .collect::<Result<Vec<Vec<f64>>>>()?;

                    let max_len = read_quals.iter().map(|r| r.len()).max().unwrap_or(0);
                    let mut medians = Vec::with_capacity(max_len);

                    for pos in 0..max_len {
                        let mut col_vals: Vec<f64> = read_quals
                            .iter()
                            .filter_map(|r| r.get(pos).copied())
                            .collect();
                        col_vals.sort_by(|a, b| a.order(b));
                        let med = if col_vals.is_empty() {
                            0.0
                        } else {
                            col_vals[col_vals.len() / 2]
                        };
                        medians.push(med);
                    }

                    if format == "svg" {
                        let w = get_opt_f64(&opts, "width", 800.0);
                        let h = get_opt_f64(&opts, "height", 400.0);
                        return quality_svg_multi(&read_quals, &medians, w, h);
                    }

                    // ASCII: zone-based display
                    let mut out = String::new();
                    out.push_str(&format!(
                        "  Per-position median quality ({} reads, {} positions)\n",
                        read_quals.len(),
                        max_len
                    ));
                    let zone_line: String = medians
                        .iter()
                        .map(|&q| {
                            if q >= 30.0 {
                                '█'
                            } else if q >= 20.0 {
                                '▄'
                            } else {
                                '▁'
                            }
                        })
                        .collect();
                    out.push_str(&format!("  {zone_line}\n"));
                    out.push_str("  █ ≥30 (good)  ▄ 20-29 (ok)  ▁ <20 (poor)\n");
                    write_output(&out);
                    Ok(Value::Nil)
                }
                _ => Err(BioLangError::type_error(
                    "quality_plot() requires List<Int> or List<List<Int>>",
                    None,
                )),
            }
        }
        _ => Err(BioLangError::type_error(
            "quality_plot() requires non-empty List",
            None,
        )),
    }
}

fn quality_svg_single(quals: &[f64], width: f64, height: f64) -> Result<Value> {
    let mut canvas = SvgCanvas::new(width, height);

    let n = quals.len() as f64;
    let x_scale = Scale {
        domain: (0.0, n),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: (0.0, 42.0),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };

    // Background zone bands
    let green_y = y_scale.map(42.0);
    let yellow_y = y_scale.map(30.0);
    let red_y = y_scale.map(20.0);
    let bottom_y = y_scale.map(0.0);

    canvas.add_rect(
        canvas.margin.left,
        green_y,
        canvas.plot_width(),
        yellow_y - green_y,
        "#e8f5e9",
    );
    canvas.add_rect(
        canvas.margin.left,
        yellow_y,
        canvas.plot_width(),
        red_y - yellow_y,
        "#fff8e1",
    );
    canvas.add_rect(
        canvas.margin.left,
        red_y,
        canvas.plot_width(),
        bottom_y - red_y,
        "#ffebee",
    );

    // Bars per position
    let bar_w = (canvas.plot_width() / n).max(1.0);
    for (i, &q) in quals.iter().enumerate() {
        let color = if q >= 30.0 {
            "#4caf50"
        } else if q >= 20.0 {
            "#ff9800"
        } else {
            "#f44336"
        };
        let x = x_scale.map(i as f64);
        let y = y_scale.map(q);
        let h = y_scale.map(0.0) - y;
        canvas.add_rect(x, y, bar_w * 0.8, h, color);
    }

    let d_x = Scale {
        domain: (0.0, n),
        range: (0.0, n),
    };
    let d_y = Scale {
        domain: (0.0, 42.0),
        range: (0.0, 42.0),
    };
    canvas.draw_x_axis(&d_x, "Position");
    canvas.draw_y_axis(&d_y, "Phred Quality");
    canvas.draw_title("Quality Scores");

    Ok(Value::Str(canvas.render()))
}

fn quality_svg_multi(
    _read_quals: &[Vec<f64>],
    medians: &[f64],
    width: f64,
    height: f64,
) -> Result<Value> {
    let mut canvas = SvgCanvas::new(width, height);

    let n = medians.len() as f64;
    let x_scale = Scale {
        domain: (0.0, n),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: (0.0, 42.0),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };

    // Background zone bands
    let green_y = y_scale.map(42.0);
    let yellow_y = y_scale.map(30.0);
    let red_y = y_scale.map(20.0);
    let bottom_y = y_scale.map(0.0);

    canvas.add_rect(
        canvas.margin.left,
        green_y,
        canvas.plot_width(),
        yellow_y - green_y,
        "#e8f5e9",
    );
    canvas.add_rect(
        canvas.margin.left,
        yellow_y,
        canvas.plot_width(),
        red_y - yellow_y,
        "#fff8e1",
    );
    canvas.add_rect(
        canvas.margin.left,
        red_y,
        canvas.plot_width(),
        bottom_y - red_y,
        "#ffebee",
    );

    // Median bars
    let bar_w = (canvas.plot_width() / n).max(1.0);
    for (i, &q) in medians.iter().enumerate() {
        let color = if q >= 30.0 {
            "#4caf50"
        } else if q >= 20.0 {
            "#ff9800"
        } else {
            "#f44336"
        };
        let x = x_scale.map(i as f64);
        let y = y_scale.map(q);
        let h = y_scale.map(0.0) - y;
        canvas.add_rect(x, y, bar_w * 0.8, h, color);
    }

    let d_x = Scale {
        domain: (0.0, n),
        range: (0.0, n),
    };
    let d_y = Scale {
        domain: (0.0, 42.0),
        range: (0.0, 42.0),
    };
    canvas.draw_x_axis(&d_x, "Position");
    canvas.draw_y_axis(&d_y, "Phred Quality (Median)");
    canvas.draw_title("Per-Position Quality");

    Ok(Value::Str(canvas.render()))
}

// ── Helpers ─────────────────────────────────────────────────────

fn format_num(v: f64) -> String {
    if v == v.floor() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v:.2}")
    }
}

#[cfg(test)]
mod boxplot_tests {
    use super::boxplot_text;

    /// The ten values 1 to 10: `quantile` gives 3.25, 5.5 and 7.75. The plot
    /// used the nearest-rank rule and printed 3, 6 and 8 for the same data.
    #[test]
    fn summary_line_agrees_with_quantile() {
        let values: Vec<f64> = (1..=10).map(f64::from).collect();
        let text = boxplot_text("v", &values, 60);
        assert!(text.contains("median=5.50  Q1=3.25  Q3=7.75"), "{text}");
    }

    /// 100 lies beyond Q3 + 1.5 IQR, so the whisker stops at 10 and the point
    /// is drawn on its own and counted.
    #[test]
    fn whisker_stops_at_the_fence_and_outliers_are_marked() {
        let mut values: Vec<f64> = (1..=10).map(f64::from).collect();
        values.push(100.0);
        let text = boxplot_text("v", &values, 60);
        let plot_line = text.lines().nth(1).unwrap();
        assert!(plot_line.trim_end().ends_with('o'), "{plot_line}");
        assert!(text.contains("outliers=1"), "{text}");
        let whisker_end = plot_line.chars().position(|c| c == '┤').unwrap();
        assert!(whisker_end < 20, "{plot_line}");
    }
}
