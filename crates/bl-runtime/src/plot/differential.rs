//! Differential for BioLang plots.
//!
//! Split out of `plot/mod.rs` without changing behaviour: every figure
//! renders byte for byte as it did before.

use super::*;
use bl_core::value::RecordMap;

/// -log10 of each p-value, for the y axis of a volcano plot, and how many
/// were exactly 0.
///
/// A p-value of 0 has underflowed: it is smaller than a double can hold, so
/// it is the most significant result in the table. It is drawn at the top of
/// the axis (the largest -log10(p) of the others, and above the threshold
/// line), never at the bottom, where it used to land and be called not
/// significant. A negative or NaN "p-value" is not one, and is not drawn.
pub(crate) fn neg_log10_pvalues(pvals: &[f64], p_threshold: f64) -> (Vec<f64>, usize) {
    let transformed: Vec<f64> = pvals
        .iter()
        .map(|&p| if p > 0.0 { -(p.log10()) } else { f64::NAN })
        .collect();
    let zeros = pvals.iter().filter(|&&p| p == 0.0).count();
    if zeros == 0 {
        return (transformed, 0);
    }
    let highest = transformed
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    let above_threshold = if p_threshold > 0.0 {
        -(p_threshold.log10()) + 1.0
    } else {
        1.0
    };
    let top = highest.max(above_threshold);
    let transformed = pvals
        .iter()
        .zip(transformed)
        .map(|(&p, value)| if p == 0.0 { top } else { value })
        .collect();
    (transformed, zeros)
}

fn zero_p_note(zeros: usize) -> String {
    if zeros == 1 {
        "1 row has a p-value of 0 (below what a double holds); it is drawn at the top of the axis"
            .into()
    } else {
        format!("{zeros} rows have a p-value of 0 (below what a double holds); they are drawn at the top of the axis")
    }
}

pub(super) fn render_volcano_svg(
    fcs: &[f64],
    pvals: &[f64],
    labels: &[String],
    fc_thresh: f64,
    p_thresh: f64,
    opts: &RecordMap,
) -> Result<String> {
    let width = get_opt_f64(opts, "width", 800.0);
    let height = get_opt_f64(opts, "height", 600.0);
    let fc_col = get_opt_str(opts, "fc", "log2fc");
    let p_col = get_opt_str(opts, "p", "pvalue");
    let (neg_log_p, zeros) = neg_log10_pvalues(pvals, p_thresh);
    let (x_min, x_max) = col_range(fcs);
    let x_abs = x_min.abs().max(x_max.abs());
    let finite_y: Vec<f64> = neg_log_p
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .collect();
    let (_, y_max) = col_range(&finite_y);
    // Room for the whole of the outermost points.
    let (x_abs, y_max) = (x_abs * 1.04, y_max * 1.03);
    let mut canvas = SvgCanvas::for_options(width, height, opts);
    let x_scale = Scale {
        domain: (-x_abs, x_abs),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: (0.0, y_max),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };
    let neg_log_p_thresh = -(p_thresh.log10());
    canvas.add_line(
        x_scale.map(-fc_thresh),
        canvas.margin.top,
        x_scale.map(-fc_thresh),
        canvas.margin.top + canvas.plot_height(),
        "#ccc",
        1.0,
    );
    canvas.add_line(
        x_scale.map(fc_thresh),
        canvas.margin.top,
        x_scale.map(fc_thresh),
        canvas.margin.top + canvas.plot_height(),
        "#ccc",
        1.0,
    );
    canvas.add_line(
        canvas.margin.left,
        y_scale.map(neg_log_p_thresh),
        canvas.margin.left + canvas.plot_width(),
        y_scale.map(neg_log_p_thresh),
        "#ccc",
        1.0,
    );
    let renderable = (0..fcs.len().min(neg_log_p.len()))
        .filter(|&index| fcs[index].is_finite() && neg_log_p[index].is_finite())
        .collect::<Vec<_>>();
    let raster = raster_choice(opts, "volcano", renderable.len())?;
    let points: Vec<(f64, f64, &str)> = renderable
        .iter()
        .map(|&index| {
            let colour = if neg_log_p[index] > neg_log_p_thresh && fcs[index].abs() > fc_thresh {
                if fcs[index] > 0.0 {
                    "#e15759"
                } else {
                    "#4e79a7"
                }
            } else {
                "#999"
            };
            (
                x_scale.map(fcs[index]),
                y_scale.map(neg_log_p[index]),
                colour,
            )
        })
        .collect();
    let area = canvas.point_area();
    let names = mark_names(
        opts,
        "volcano",
        renderable.len(),
        |point| neg_log_p[renderable[point]],
        |point| {
            let row = renderable[point];
            MarkName {
                label: labels.get(row).cloned().unwrap_or_default(),
                value: format!(
                    "{fc_col} {}, {p_col} {}",
                    mark_number(fcs[row]),
                    mark_number(pvals[row])
                ),
            }
        },
    )?;
    canvas.add_named_scatter(&points, &names, 3.0, area, raster);
    canvas.draw_x_axis(
        &Scale {
            domain: (-x_abs, x_abs),
            range: (-x_abs, x_abs),
        },
        &axis_label(opts, "xlabel", &format!("log2(FC) [{fc_col}]")),
    );
    canvas.draw_y_axis(
        &Scale {
            domain: (0.0, y_max),
            range: (0.0, y_max),
        },
        &axis_label(opts, "ylabel", &format!("-log10(p) [{p_col}]")),
    );
    canvas.draw_title(get_opt_str(opts, "title", "Volcano Plot"));
    let mut description = format!(
        "Volcano plot with {} rendered of {} rows; fold-change threshold {fc_thresh} and p-value threshold {p_thresh}.",
        renderable.len(),
        fcs.len().min(pvals.len())
    );
    if zeros > 0 {
        description.push_str(&format!(" {}.", zero_p_note(zeros)));
    }
    canvas.set_accessible_description(description);
    Ok(canvas.render())
}

pub(super) fn render_ma_svg(
    a_vals: &[f64],
    m_vals: &[f64],
    labels: &[String],
    m_threshold: f64,
    marked: Option<&[bool]>,
    opts: &RecordMap,
) -> Result<String> {
    let width = get_opt_f64(opts, "width", 800.0);
    let height = get_opt_f64(opts, "height", 600.0);
    let a_col = get_opt_str(opts, "a", "baseMean");
    let m_col = get_opt_str(opts, "m", "log2fc");
    // The mean on a log2 axis in log2 units, or with x_scale "log10" in counts
    // marked at powers of ten, as plotMA draws it; a mean of 0 is left out there.
    let log10 = match get_opt_str(opts, "x_scale", "log2") {
        "log2" => false,
        "log10" => true,
        other => {
            return Err(BioLangError::type_error(
                format!("ma_plot(): x_scale must be \"log2\" or \"log10\", got \"{other}\""),
                None,
            ))
        }
    };
    let a_log: Vec<f64> = a_vals
        .iter()
        .map(|&value| match (value > 0.0, log10) {
            (true, true) => value.log10(),
            (true, false) => value.log2(),
            (false, true) => f64::NAN,
            (false, false) => 0.0,
        })
        .collect();
    let limits = match opts.get("y_limits") {
        None => None,
        Some(Value::List(items)) if items.len() == 2 => {
            match (items[0].as_float(), items[1].as_float()) {
                (Some(lo), Some(hi)) if lo < hi => Some((lo, hi)),
                _ => None,
            }
            .map(Some)
            .ok_or_else(|| {
                BioLangError::type_error(
                    "ma_plot(): y_limits must be [low, high] with low below high",
                    None,
                )
            })?
        }
        Some(_) => {
            return Err(BioLangError::type_error(
                "ma_plot(): y_limits must be [low, high] with low below high",
                None,
            ))
        }
    };
    let finite_x = a_log
        .iter()
        .copied()
        .filter(|x| x.is_finite())
        .collect::<Vec<_>>();
    let (x_min, x_max) = col_range(&finite_x);
    let (y_min, y_max) = col_range(m_vals);
    // Room for the whole of the outermost points.
    let (y_low, y_high) = match limits {
        Some((lo, hi)) => {
            let room = (hi - lo) * 0.04;
            (lo - room, hi + room)
        }
        None => {
            let y_abs = y_min.abs().max(y_max.abs()) * 1.04;
            (-y_abs, y_abs)
        }
    };
    let x_room = (x_max - x_min) * 0.02;
    let (x_min, x_max) = (x_min - x_room, x_max + x_room);
    let mut canvas = SvgCanvas::for_options(width, height, opts);
    let x_scale = Scale {
        domain: (x_min, x_max),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: (y_low, y_high),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };
    let renderable = (0..a_log.len().min(m_vals.len()))
        .filter(|&index| a_log[index].is_finite() && m_vals[index].is_finite())
        .collect::<Vec<_>>();
    let raster = raster_choice(opts, "ma_plot", renderable.len())?;
    // plotMA's colours: blue for the genes marked, gray60 for the rest.
    let colour_of = |index: usize| match marked {
        Some(marked) if marked.get(index).copied().unwrap_or(false) => "#0000ff",
        Some(_) => "#999999",
        None if m_vals[index].abs() > m_threshold => "#e15759",
        None => "#999",
    };
    // Values beyond the limits are drawn at the edge as open triangles,
    // pointing the way they go, as plotMA draws them.
    let beyond = |index: usize| match limits {
        Some((lo, _)) if m_vals[index] < lo => Some(lo),
        Some((_, hi)) if m_vals[index] > hi => Some(hi),
        _ => None,
    };
    let (inside, outside): (Vec<usize>, Vec<usize>) = renderable
        .iter()
        .partition(|&&index| beyond(index).is_none());
    let points: Vec<(f64, f64, &str)> = inside
        .iter()
        .map(|&index| {
            (
                x_scale.map(a_log[index]),
                y_scale.map(m_vals[index]),
                colour_of(index),
            )
        })
        .collect();
    let area = canvas.point_area();
    let names = mark_names(
        opts,
        "ma_plot",
        inside.len(),
        |point| m_vals[inside[point]].abs(),
        |point| {
            let row = inside[point];
            MarkName {
                label: labels.get(row).cloned().unwrap_or_default(),
                value: format!(
                    "{a_col} {}, {m_col} {}",
                    mark_number(a_vals[row]),
                    mark_number(m_vals[row])
                ),
            }
        },
    )?;
    let radius = if marked.is_some() { 2.0 } else { 3.0 };
    canvas.add_named_scatter(&points, &names, radius, area, raster);
    for &index in &outside {
        let edge = beyond(index).unwrap_or(0.0);
        let (x, y) = (x_scale.map(a_log[index]), y_scale.map(edge));
        let r = 3.5;
        let tip = if m_vals[index] > 0.0 { -r } else { r };
        canvas.elements.push(format!(
            r#"<polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="{}" stroke-width="0.8"><title>{}: {m_col} {}</title></polygon>"#,
            x,
            y + tip,
            x - r,
            y - tip * 0.6,
            x + r,
            y - tip * 0.6,
            colour_of(index),
            crate::plot::marks::escape_mark(labels.get(index).map(String::as_str).unwrap_or("")),
            mark_number(m_vals[index])
        ));
    }
    // plotMA's line at 0, drawn over the points.
    let (line_colour, line_width) = if marked.is_some() {
        ("#666666", 2.0)
    } else {
        ("#ccc", 1.0)
    };
    canvas.add_line(
        canvas.margin.left,
        y_scale.map(0.0),
        canvas.margin.left + canvas.plot_width(),
        y_scale.map(0.0),
        line_colour,
        line_width,
    );
    let x_title = axis_label(
        opts,
        "xlabel",
        &if log10 {
            a_col.to_string()
        } else {
            format!("A (log2 {a_col})")
        },
    );
    if log10 {
        let ticks = (x_min.ceil() as i32..=x_max.floor() as i32)
            .map(|power| (power as f64, power_label(power)))
            .collect::<Vec<_>>();
        canvas.draw_x_axis_with_ticks(
            &Scale {
                domain: (x_min, x_max),
                range: (x_min, x_max),
            },
            &ticks,
            &x_title,
        );
    } else {
        canvas.draw_x_axis(
            &Scale {
                domain: (x_min, x_max),
                range: (x_min, x_max),
            },
            &x_title,
        );
    }
    canvas.draw_y_axis(
        &Scale {
            domain: (y_low, y_high),
            range: (y_low, y_high),
        },
        &axis_label(opts, "ylabel", &format!("M ({m_col})")),
    );
    canvas.draw_title(get_opt_str(opts, "title", "MA Plot"));
    canvas.set_accessible_description(match marked {
        Some(marked) => format!(
            "MA plot with {} rendered of {} rows; {} marked by their adjusted p-value.",
            renderable.len(),
            a_vals.len().min(m_vals.len()),
            renderable.iter().filter(|&&index| marked.get(index).copied().unwrap_or(false)).count()
        ),
        None => format!(
            "MA plot with {} rendered of {} rows; absolute log2 fold-change threshold {m_threshold}.",
            renderable.len(),
            a_vals.len().min(m_vals.len())
        ),
    });
    Ok(canvas.render())
}

pub(super) fn differential_plot_spec_value(
    plot_kind: &str,
    raw_x: &[f64],
    raw_y: &[f64],
    labels: &[String],
    x_column: &str,
    y_column: &str,
    fc_threshold: f64,
    p_threshold: Option<f64>,
    opts: &RecordMap,
) -> Result<Value> {
    let point_count = raw_x.len().min(raw_y.len());
    let (transformed_y, zero_p_values) = if plot_kind == "volcano" {
        neg_log10_pvalues(raw_y, p_threshold.unwrap_or(0.05))
    } else {
        (raw_y.to_vec(), 0)
    };
    let transformed_x = if plot_kind == "ma" {
        raw_x
            .iter()
            .map(|&value| if value > 0.0 { value.log2() } else { 0.0 })
            .collect::<Vec<_>>()
    } else {
        raw_x.to_vec()
    };
    let rendered_points = (0..point_count)
        .filter(|&index| transformed_x[index].is_finite() && transformed_y[index].is_finite())
        .count();
    let raster = raster_choice(
        opts,
        if plot_kind == "volcano" {
            "volcano"
        } else {
            "ma_plot"
        },
        rendered_points,
    )?;
    let neg_log_p_threshold = p_threshold.map(|value| -(value.log10()));
    let rows = (0..point_count)
        .map(|index| {
            let status = if !transformed_x[index].is_finite() || !transformed_y[index].is_finite() {
                "not_rendered"
            } else if plot_kind == "volcano" {
                if transformed_y[index] > neg_log_p_threshold.unwrap_or(f64::INFINITY)
                    && raw_x[index].abs() > fc_threshold
                {
                    if raw_x[index] > 0.0 {
                        "up"
                    } else {
                        "down"
                    }
                } else {
                    "not_significant"
                }
            } else if raw_y[index].abs() > fc_threshold {
                "changed"
            } else {
                "not_changed"
            };
            vec![
                Value::Int(index as i64),
                Value::Float(raw_x[index]),
                Value::Float(raw_y[index]),
                Value::Float(transformed_x[index]),
                Value::Float(transformed_y[index]),
                labels
                    .get(index)
                    .filter(|value| !value.is_empty())
                    .map(|value| Value::Str(value.clone()))
                    .unwrap_or(Value::Nil),
                Value::Str(status.into()),
            ]
        })
        .collect::<Vec<_>>();
    let title = get_opt_str(
        opts,
        "title",
        if plot_kind == "volcano" {
            "Volcano Plot"
        } else {
            "MA Plot"
        },
    );
    let mut spec_options = RecordMap::from([
        ("plot".into(), Value::Str(plot_kind.into())),
        (
            "width".into(),
            Value::Float(get_opt_f64(opts, "width", 800.0)),
        ),
        (
            "height".into(),
            Value::Float(get_opt_f64(opts, "height", 600.0)),
        ),
        ("x_column".into(), Value::Str(x_column.into())),
        ("y_column".into(), Value::Str(y_column.into())),
        ("fold_change_threshold".into(), Value::Float(fc_threshold)),
        ("raster".into(), Value::Bool(raster.enabled)),
        ("raster_scale".into(), Value::Float(raster.scale)),
    ]);
    if let Some(value) = p_threshold {
        spec_options.insert("p_value_threshold".into(), Value::Float(value));
    }
    let default_x_label = if plot_kind == "volcano" {
        format!("log2(FC) [{x_column}]")
    } else if get_opt_str(opts, "x_scale", "log2") == "log10" {
        x_column.to_string()
    } else {
        format!("A (log2 {x_column})")
    };
    let default_y_label = if plot_kind == "volcano" {
        format!("-log10(p) [{y_column}]")
    } else {
        format!("M ({y_column})")
    };
    spec_options.insert(
        "xlabel".into(),
        Value::Str(axis_label(opts, "xlabel", &default_x_label)),
    );
    spec_options.insert(
        "ylabel".into(),
        Value::Str(axis_label(opts, "ylabel", &default_y_label)),
    );
    spec_options.insert(
        if plot_kind == "volcano" { "fc" } else { "a" }.into(),
        Value::Str(x_column.into()),
    );
    spec_options.insert(
        if plot_kind == "volcano" { "p" } else { "m" }.into(),
        Value::Str(y_column.into()),
    );
    // The MA plot's way of drawing, as plotMA does, goes with it.
    if plot_kind == "ma" {
        for key in ["alpha", "x_scale", "y_limits"] {
            if let Some(value) = opts.get(key) {
                spec_options.insert(key.into(), value.clone());
            }
        }
    }
    let non_finite_coordinates = point_count - rendered_points;
    let mut warnings = if non_finite_coordinates == 0 {
        Vec::new()
    } else {
        vec![Value::Str(format!(
            "{non_finite_coordinates} rows have non-finite plot coordinates"
        ))]
    };
    if zero_p_values > 0 {
        warnings.push(Value::Str(zero_p_note(zero_p_values)));
    }
    Ok(Value::Record(
        RecordMap::from([
            ("schema".into(), Value::Str(PLOT_SPEC_SCHEMA.into())),
            ("kind".into(), Value::Str("differential_expression".into())),
            ("plot".into(), Value::Str(plot_kind.into())),
            ("title".into(), Value::Str(title.into())),
            (
                "data".into(),
                Value::Table(Table::new(
                    ["source_row", "raw_x", "raw_y", "x", "y", "label", "status"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                    rows,
                )),
            ),
            ("options".into(), Value::Record(spec_options.into())),
            (
                "provenance".into(),
                Value::Record(
                    RecordMap::from([
                        (
                            "builtin".into(),
                            Value::Str(if plot_kind == "volcano" {
                                "volcano".into()
                            } else {
                                "ma_plot".into()
                            }),
                        ),
                        ("input_rows".into(), Value::Int(point_count as i64)),
                        ("rendered_points".into(), Value::Int(rendered_points as i64)),
                        (
                            "non_finite_coordinates".into(),
                            Value::Int(non_finite_coordinates as i64),
                        ),
                    ])
                    .into(),
                ),
            ),
            ("warnings".into(), Value::List(warnings.into())),
        ])
        .into(),
    ))
}

pub(super) fn is_differential_plot_spec(value: &Value) -> bool {
    matches!(
        value,
        Value::Record(map)
            if matches!(map.get("schema"), Some(Value::Str(schema)) if schema == PLOT_SPEC_SCHEMA)
                && matches!(map.get("kind"), Some(Value::Str(kind)) if kind == "differential_expression")
    )
}

pub(super) fn render_differential_plot_spec_value(
    value: &Value,
    render_options: &RecordMap,
) -> Result<Value> {
    let map = match value {
        Value::Record(map) if is_differential_plot_spec(value) => map,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() requires a biolang.plot.spec/v1 differential-expression Record",
                None,
            ))
        }
    };
    let table = match map.get("data") {
        Some(Value::Table(table)) => table,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() differential-expression field 'data' must be Table",
                None,
            ))
        }
    };
    for required in ["source_row", "raw_x", "raw_y", "x", "y", "label", "status"] {
        if table.col_index(required).is_none() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() differential-expression data is missing '{required}'"),
                None,
            ));
        }
    }
    let mut options = match map.get("options") {
        Some(Value::Record(options)) => options.as_ref().clone(),
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() differential-expression field 'options' must be Record",
                None,
            ))
        }
    };
    let format = get_opt_str(render_options, "format", "svg").to_ascii_lowercase();
    if matches!(format.as_str(), "spec" | "data") {
        return Ok(value.clone());
    }
    for key in [
        "raster",
        "raster_threshold",
        "raster_scale",
        "width",
        "height",
        "names",
    ] {
        if let Some(override_value) = render_options.get(key) {
            options.insert(key.into(), override_value.clone());
        }
    }
    let raw_x = extract_table_col(table, "raw_x")?;
    let raw_y = extract_table_col(table, "raw_y")?;
    let labels = row_names(
        &Value::Table(table.clone()),
        &RecordMap::from([("name_col".to_string(), Value::Str("label".into()))]),
        "render_plot",
    )?
    .unwrap_or_default();
    let plot_kind = map.get("plot").and_then(Value::as_str).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() differential-expression specification is missing 'plot'",
            None,
        )
    })?;
    let threshold = options
        .get("fold_change_threshold")
        .and_then(Value::as_float)
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() differential-expression options are missing numeric 'fold_change_threshold'",
                None,
            )
        })?;
    let svg = match plot_kind {
        "volcano" => {
            let p_threshold = options
                .get("p_value_threshold")
                .and_then(Value::as_float)
                .ok_or_else(|| {
                    BioLangError::runtime(
                        ErrorKind::TypeError,
                        "render_plot() volcano options are missing numeric 'p_value_threshold'",
                        None,
                    )
                })?;
            render_volcano_svg(&raw_x, &raw_y, &labels, threshold, p_threshold, &options)?
        }
        "ma" => {
            let marked = options.contains_key("alpha").then(|| {
                table
                    .rows
                    .iter()
                    .map(|row| {
                        row[table.col_index("status").unwrap_or(0)].as_str() == Some("changed")
                    })
                    .collect::<Vec<_>>()
            });
            render_ma_svg(
                &raw_x,
                &raw_y,
                &labels,
                threshold,
                marked.as_deref(),
                &options,
            )?
        }
        other => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() unknown differential-expression plot '{other}'"),
                None,
            ))
        }
    };
    let title = map.get("title").and_then(Value::as_str).unwrap_or("Plot");
    match format.as_str() {
        "svg" | "raw" => Ok(Value::Str(svg)),
        "html" | "canvas" => Ok(Value::Str(standalone_plot_html(&svg, title))),
        #[cfg(feature = "native")]
        "ascii" => render_svg_terminal(&svg, 80, 24, TerminalPlotStyle::Ascii)
            .map(Value::Str)
            .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None)),
        #[cfg(feature = "native")]
        "unicode" | "braille" => render_svg_terminal(&svg, 80, 24, TerminalPlotStyle::Braille)
            .map(Value::Str)
            .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None)),
        #[cfg(not(feature = "native"))]
        "ascii" | "unicode" | "braille" => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() terminal differential-expression output needs the native build",
            None,
        )),
        _ => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "render_plot() unknown differential-expression format '{format}', expected svg/ascii/unicode/html/spec"
            ),
            None,
        )),
    }
}

pub(super) fn builtin_volcano(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "volcano")?;
    let opts = parse_options(&args);
    let fc_col = get_opt_str(&opts, "fc", "log2fc").to_string();
    let p_col = get_opt_str(&opts, "p", "pvalue").to_string();
    let fc_thresh = get_opt_f64(&opts, "fc_threshold", 1.0);
    let p_thresh = get_opt_f64(&opts, "p_threshold", 0.05);
    let fcs = extract_table_col(table, &fc_col)?;
    let pvals = extract_table_col(table, &p_col)?;
    let labels = row_names(&args[0], &opts, "volcano")?.unwrap_or_default();
    let format = get_opt_str(&opts, "format", "svg").to_ascii_lowercase();
    if matches!(format.as_str(), "spec" | "data" | "html" | "canvas") {
        let spec = differential_plot_spec_value(
            "volcano",
            &fcs,
            &pvals,
            &labels,
            &fc_col,
            &p_col,
            fc_thresh,
            Some(p_thresh),
            &opts,
        )?;
        let spec = keep_options(spec, &opts);
        if matches!(format.as_str(), "spec" | "data") {
            return Ok(spec);
        }
        return render_differential_plot_spec_value(&spec, &opts);
    }
    render_volcano_svg(&fcs, &pvals, &labels, fc_thresh, p_thresh, &opts).map(Value::Str)
}

pub(super) fn builtin_ma_plot(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "ma_plot")?;
    let mut opts = parse_options(&args);
    // nb_test calls the column base_mean; baseMean is DESeq2's name for it.
    let has = |name: &str| table.col_index(name).is_some();
    if !opts.contains_key("a") && !has("baseMean") && has("base_mean") {
        opts.insert("a".into(), Value::Str("base_mean".into()));
    }
    let a_col = get_opt_str(&opts, "a", "baseMean").to_string();
    let m_col = get_opt_str(&opts, "m", "log2fc").to_string();

    let a_vals = extract_table_col(table, &a_col)?;
    let m_vals = extract_table_col(table, &m_col)?;

    // Preserve the legacy MA classification boundary exactly.
    const M_THRESHOLD: f64 = 1.0;
    // With alpha, the genes marked are those whose adjusted p-value is below
    // it, as DESeq2's plotMA marks them; a gene without one is not marked.
    let marked = match opts.get("alpha") {
        None => None,
        Some(value) => {
            let alpha = value
                .as_float()
                .filter(|a| *a > 0.0 && *a <= 1.0)
                .ok_or_else(|| {
                    BioLangError::type_error(
                        "ma_plot(): alpha must be a number above 0 and at most 1",
                        None,
                    )
                })?;
            let p_col = get_opt_str(&opts, "p", "padj").to_string();
            let at = table.col_index(&p_col).ok_or_else(|| {
                BioLangError::type_error(
                    format!("ma_plot(): alpha marks genes by their adjusted p-value, and the table has no '{p_col}' column; name it with p"),
                    None,
                )
            })?;
            Some(
                table
                    .rows
                    .iter()
                    .map(|row| row[at].as_float().is_some_and(|p| p < alpha))
                    .collect::<Vec<_>>(),
            )
        }
    };
    let labels = row_names(&args[0], &opts, "ma_plot")?.unwrap_or_default();
    let format = get_opt_str(&opts, "format", "svg").to_ascii_lowercase();
    if matches!(format.as_str(), "spec" | "data" | "html" | "canvas") {
        let mut spec = differential_plot_spec_value(
            "ma",
            &a_vals,
            &m_vals,
            &labels,
            &a_col,
            &m_col,
            M_THRESHOLD,
            None,
            &opts,
        )?;
        if let Some(marked) = &marked {
            mark_status(&mut spec, marked);
        }
        let spec = keep_options(spec, &opts);
        if matches!(format.as_str(), "spec" | "data") {
            return Ok(spec);
        }
        return render_differential_plot_spec_value(&spec, &opts);
    }
    render_ma_svg(
        &a_vals,
        &m_vals,
        &labels,
        M_THRESHOLD,
        marked.as_deref(),
        &opts,
    )
    .map(Value::Str)
}

/// The status of each row of an MA plot's specification, from the genes marked.
fn mark_status(spec: &mut Value, marked: &[bool]) {
    let Value::Record(map) = spec else { return };
    let map = std::sync::Arc::make_mut(map);
    let Some(Value::Table(table)) = map.get_mut("data") else {
        return;
    };
    let Some(status) = table.col_index("status") else {
        return;
    };
    let Some(source) = table.col_index("source_row") else {
        return;
    };
    for row in std::sync::Arc::make_mut(&mut table.rows).iter_mut() {
        let at = row[source].as_int().unwrap_or(-1);
        if row[status].as_str() == Some("not_rendered") {
            continue;
        }
        let changed = usize::try_from(at)
            .ok()
            .and_then(|at| marked.get(at))
            .copied()
            .unwrap_or(false);
        row[status] = Value::Str(if changed { "changed" } else { "not_changed" }.into());
    }
}

/// dispersion_plot(fit, {title, xlabel, ylabel, width, height}?): how much each
/// gene varies against its mean level, as DESeq2's plotDispEsts draws it. Each
/// gene's own estimate in black, the curve in red and the final value in blue,
/// those that kept their own value circled; both axes are logarithmic. `fit` is
/// what nb_fit returns, or its genes table.
pub(super) fn builtin_dispersion_plot(args: Vec<Value>) -> Result<Value> {
    let fail =
        |message: String| BioLangError::type_error(format!("dispersion_plot(): {message}"), None);
    let genes = match &args[0] {
        Value::Record(fit) => match fit.get("genes") {
            Some(Value::Table(table)) => table.clone(),
            _ => return Err(fail("give what nb_fit returns, or its genes table".into())),
        },
        Value::Table(table) => table.clone(),
        other => {
            return Err(fail(format!(
                "give what nb_fit returns, or its genes table, not a {}",
                other.type_of()
            )))
        }
    };
    let opts = parse_options(&args);
    let column = |name: &str| -> Result<Vec<f64>> {
        let at = genes
            .col_index(name)
            .ok_or_else(|| fail(format!("the genes table has no '{name}' column")))?;
        Ok(genes
            .rows
            .iter()
            .map(|row| row[at].as_float().unwrap_or(f64::NAN))
            .collect())
    };
    let mean = column("base_mean")?;
    let own = column("gene_dispersion")?;
    let curve = column("trend_dispersion")?;
    let last = column("dispersion")?;
    let kept = match genes.col_index("dispersion_outlier") {
        Some(at) => genes
            .rows
            .iter()
            .map(|row| matches!(row[at], Value::Bool(true)))
            .collect(),
        None => vec![false; genes.rows.len()],
    };
    // Genes without reads have no estimates and are left out, as DESeq2 leaves them.
    let shown = (0..mean.len())
        .filter(|&g| {
            mean[g] > 0.0
                && [own[g], curve[g], last[g]]
                    .iter()
                    .all(|v| v.is_finite() && *v > 0.0)
        })
        .collect::<Vec<_>>();
    if shown.is_empty() {
        return Err(fail("no gene has reads and dispersions to draw".into()));
    }
    let log = |v: f64| v.log10();
    let range = |values: &mut dyn Iterator<Item = f64>| {
        values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        })
    };
    let (x_lo, x_hi) = range(&mut shown.iter().map(|&g| log(mean[g])));
    let (y_lo, y_hi) = range(
        &mut shown
            .iter()
            .flat_map(|&g| [log(own[g]), log(curve[g]), log(last[g])]),
    );
    // Room around the points, 4% each side, as R's axes leave.
    let pad = |(lo, hi): (f64, f64)| {
        let room = ((hi - lo) * 0.04).max(0.05);
        (lo - room, hi + room)
    };
    let (x_lo, x_hi) = pad((x_lo, x_hi));
    let (y_lo, y_hi) = pad((y_lo, y_hi));
    let width = get_opt_f64(&opts, "width", 800.0);
    let height = get_opt_f64(&opts, "height", 600.0);
    let mut canvas = SvgCanvas::for_options(width, height, &opts);
    let title = get_opt_str(&opts, "title", "").to_string();
    let x_scale = Scale {
        domain: (x_lo, x_hi),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: (y_lo, y_hi),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };
    let area = canvas.point_area();
    let raster = raster_choice(&opts, "dispersion_plot", shown.len() * 3)?;
    let layer = |values: &[f64], colour: &'static str| {
        shown
            .iter()
            .map(|&g| {
                (
                    x_scale.map(log(mean[g])),
                    y_scale.map(log(values[g])),
                    colour,
                )
            })
            .collect::<Vec<_>>()
    };
    const BLACK: &str = "#000000";
    const RED: &str = "#ff0000";
    const BLUE: &str = "#1e90ff";
    canvas.add_scatter(&layer(&own, BLACK), 1.2, area, raster);
    canvas.add_scatter(&layer(&last, BLUE), 1.2, area, raster);
    canvas.add_scatter(&layer(&curve, RED), 1.2, area, raster);
    let circled = shown.iter().filter(|&&g| kept[g]).count();
    for &g in shown.iter().filter(|&&g| kept[g]) {
        canvas.elements.push(format!(
            r#"<circle cx="{:.1}" cy="{:.1}" r="3.6" fill="none" stroke="{BLUE}" stroke-width="1.5" />"#,
            x_scale.map(log(mean[g])),
            y_scale.map(log(last[g]))
        ));
    }
    let x_ticks = power_ticks(x_lo, x_hi);
    let y_ticks = power_ticks(y_lo, y_hi);
    canvas.draw_x_axis_with_ticks(
        &Scale {
            domain: (x_lo, x_hi),
            range: (x_lo, x_hi),
        },
        &x_ticks,
        &axis_label(&opts, "xlabel", "mean of normalized counts"),
    );
    canvas.draw_y_axis_with_ticks(
        &Scale {
            domain: (y_lo, y_hi),
            range: (y_lo, y_hi),
        },
        &y_ticks,
        &axis_label(&opts, "ylabel", "dispersion"),
    );
    // plotDispEsts's legend, in its order, in the lower right corner.
    let right = canvas.margin.left + canvas.plot_width();
    let bottom = canvas.margin.top + canvas.plot_height();
    for (row, (name, colour)) in [("gene-est", BLACK), ("fitted", RED), ("final", BLUE)]
        .into_iter()
        .enumerate()
    {
        let y = bottom - 54.0 + 17.0 * row as f64;
        canvas.add_circle(right - 78.0, y - 4.0, 3.5, colour);
        canvas.add_text(right - 70.0, y, name, "start", canvas.theme.legend_size);
    }
    if !title.is_empty() {
        canvas.draw_title(&title);
    }
    canvas.set_accessible_description(format!(
        "Dispersion plot of {} genes with reads: each gene's own estimate, the fitted curve and the final value against the mean of normalized counts, on logarithmic axes; {circled} kept their own value.",
        shown.len()
    ));
    Ok(Value::Str(canvas.render()))
}

/// Marks at the whole powers of ten from `lo` to `hi` (logarithms), every one
/// up to eight of them, else every second or third; written 0.1, 1, 10, 100,
/// 1000, 1e4 and 1e-4, as BioLang's other log axes.
fn power_ticks(lo: f64, hi: f64) -> Vec<(f64, String)> {
    let powers = (lo.ceil() as i32..=hi.floor() as i32).collect::<Vec<_>>();
    let step = powers.len().div_ceil(8).max(1) as i32;
    powers
        .into_iter()
        .filter(|p| p.rem_euclid(step) == 0)
        .map(|p| (p as f64, power_label(p)))
        .collect()
}

fn power_label(power: i32) -> String {
    match power {
        0..=3 => format!("{}", 10i64.pow(power as u32)),
        -3..=-1 => format!("{}", 10f64.powi(power)),
        _ => format!("1e{power}"),
    }
}
