//! Clinical for BioLang plots.
//!
//! Split out of `plot/mod.rs` without changing behaviour: every figure
//! renders byte for byte as it did before.

use super::*;
use bl_core::value::RecordMap;

#[derive(Clone, Debug)]
pub(super) struct SurvivalStep {
    time: f64,
    n_risk: usize,
    n_event: usize,
    n_censor: usize,
    survival: f64,
    std_error: f64,
}

#[derive(Clone, Debug)]
pub(super) struct SurvivalGroup {
    name: String,
    sample_count: usize,
    event_count: usize,
    censor_count: usize,
    median_survival: Option<f64>,
    steps: Vec<SurvivalStep>,
}

pub(super) fn kaplan_meier_groups(table: &Table, opts: &RecordMap) -> Result<Vec<SurvivalGroup>> {
    let times = extract_table_col(table, get_opt_str(opts, "time", "time"))?;
    let event_col = get_opt_str(opts, "event", "event");
    let event_col = table.col_index(event_col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("column '{event_col}' not found"),
            None,
        )
    })?;
    let events = table
        .rows
        .iter()
        .map(|row| match &row[event_col] {
            // A column of text, as every column of some files is.
            Value::Str(text) if matches!(&**text, "0" | "1") => Ok(&**text == "1"),
            event => crate::stats::survival_event(event, "kaplan_meier"),
        })
        .collect::<Result<Vec<bool>>>()?;
    if times.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "kaplan_meier() requires at least one observation",
            None,
        ));
    }
    let labels = if let Some(Value::Str(column)) = opts.get("group") {
        extract_str_col(table, column)?
    } else {
        vec!["All".into(); times.len()]
    };
    let mut group_names = Vec::<String>::new();
    let mut grouped = Vec::<Vec<(f64, bool)>>::new();
    let mut lookup = HashMap::<String, usize>::new();
    for ((&time, &event), label) in times.iter().zip(&events).zip(labels) {
        if !time.is_finite() || time < 0.0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "kaplan_meier() times must be finite and non-negative",
                None,
            ));
        }
        let next = group_names.len();
        let index = *lookup.entry(label.clone()).or_insert_with(|| {
            group_names.push(label);
            grouped.push(Vec::new());
            next
        });
        grouped[index].push((time, event));
    }
    let mut result = Vec::with_capacity(grouped.len());
    for (name, mut observations) in group_names.into_iter().zip(grouped) {
        observations.sort_by(|left, right| left.0.total_cmp(&right.0));
        let sample_count = observations.len();
        let mut at_risk = sample_count;
        let mut survival = 1.0;
        let mut greenwood_sum = 0.0;
        let mut steps = vec![SurvivalStep {
            time: 0.0,
            n_risk: sample_count,
            n_event: 0,
            n_censor: 0,
            survival,
            std_error: 0.0,
        }];
        let mut event_count = 0usize;
        let mut censor_count = 0usize;
        let mut median_survival = None;
        let mut index = 0usize;
        while index < observations.len() {
            let time = observations[index].0;
            let mut events_at_time = 0usize;
            let mut censored_at_time = 0usize;
            while index < observations.len() && observations[index].0 == time {
                if observations[index].1 {
                    events_at_time += 1;
                } else {
                    censored_at_time += 1;
                }
                index += 1;
            }
            if events_at_time > 0 {
                survival *= 1.0 - events_at_time as f64 / at_risk as f64;
                if at_risk > events_at_time {
                    greenwood_sum += events_at_time as f64
                        / (at_risk as f64 * (at_risk - events_at_time) as f64);
                }
                if median_survival.is_none() && survival <= 0.5 {
                    median_survival = Some(time);
                }
            }
            event_count += events_at_time;
            censor_count += censored_at_time;
            steps.push(SurvivalStep {
                time,
                n_risk: at_risk,
                n_event: events_at_time,
                n_censor: censored_at_time,
                survival,
                std_error: if survival > 0.0 {
                    survival * greenwood_sum.sqrt()
                } else {
                    0.0
                },
            });
            at_risk -= events_at_time + censored_at_time;
        }
        result.push(SurvivalGroup {
            name,
            sample_count,
            event_count,
            censor_count,
            median_survival,
            steps,
        });
    }
    // R orders numeric strata by their numeric level before ggplot2 assigns
    // colours. Preserve first-observed order for ordinary categorical labels,
    // but make a numeric ggplot grouping deterministic and R-compatible.
    if get_opt_str(opts, "theme", "").eq_ignore_ascii_case("ggplot")
        && result.iter().all(|group| group.name.parse::<f64>().is_ok())
    {
        result.sort_by(|left, right| {
            left.name
                .parse::<f64>()
                .expect("numeric group checked above")
                .total_cmp(
                    &right
                        .name
                        .parse::<f64>()
                        .expect("numeric group checked above"),
                )
        });
    }
    Ok(result)
}

// ── 9. forest_plot ──────────────────────────────────────────────

pub(super) fn survival_plot_spec_value(groups: &[SurvivalGroup], opts: &RecordMap) -> Value {
    let mut rows = Vec::new();
    let mut summaries = Vec::new();
    for (group_index, group) in groups.iter().enumerate() {
        for (step_index, step) in group.steps.iter().enumerate() {
            let (confidence_lower, confidence_upper) = survival_log_interval(step);
            rows.push(vec![
                Value::Int(group_index as i64),
                Value::Str(group.name.clone()),
                Value::Int(step_index as i64),
                Value::Float(step.time),
                Value::Int(step.n_risk as i64),
                Value::Int(step.n_event as i64),
                Value::Int(step.n_censor as i64),
                Value::Float(step.survival),
                Value::Float(step.std_error),
                Value::Float(confidence_lower),
                Value::Float(confidence_upper),
            ]);
        }
        summaries.push(vec![
            Value::Int(group_index as i64),
            Value::Str(group.name.clone()),
            Value::Int(group.sample_count as i64),
            Value::Int(group.event_count as i64),
            Value::Int(group.censor_count as i64),
            group
                .median_survival
                .map(Value::Float)
                .unwrap_or(Value::Nil),
        ]);
    }
    let title = get_opt_str(opts, "title", "Kaplan-Meier");
    let mut options = RecordMap::from([
        ("title".into(), Value::Str(title.into())),
        (
            "subtitle".into(),
            Value::Str(get_opt_str(opts, "subtitle", "").into()),
        ),
        (
            "caption".into(),
            Value::Str(get_opt_str(opts, "caption", "").into()),
        ),
        (
            "theme".into(),
            Value::Str(get_opt_str(opts, "theme", "").into()),
        ),
        (
            "xlabel".into(),
            Value::Str(get_opt_str(opts, "xlabel", "Time").into()),
        ),
        (
            "ylabel".into(),
            Value::Str(get_opt_str(opts, "ylabel", "Survival probability").into()),
        ),
        (
            "censor_marks".into(),
            Value::Bool(
                opts.get("censor_marks")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            ),
        ),
        (
            "width".into(),
            Value::Float(get_opt_f64(opts, "width", 640.0)),
        ),
        (
            "height".into(),
            Value::Float(get_opt_f64(opts, "height", 440.0)),
        ),
    ]);
    for key in [
        "confidence",
        "risk_table",
        "risk_times",
        "p_value",
        "p_label",
        "legend_title",
        "legend",
        "palette",
        "colors",
        "legend_position",
        "line_width",
        "censor_size",
        "censor_width",
        "confidence_alpha",
        "scale_expansion",
        "scale_expansion_fraction",
        "panel_border",
        "x_ticks",
        "y_ticks",
        "x_tick_decimals",
        "y_tick_decimals",
        "y_tick_rotation",
        "x_title_y",
        "y_title_x",
        "p_x",
        "p_y",
        "text_scale",
        "margin_left",
        "margin_right",
        "margin_top",
        "margin_bottom",
        "title_align",
        "risk_table_title",
        "risk_table_xlabel",
        "risk_table_ylabel",
        "risk_table_colored_labels",
        "risk_table_top_offset",
        "risk_table_title_gap",
        "risk_table_row_spacing",
        "risk_table_axis_gap",
        "risk_table_tick_offset",
        "risk_table_xlabel_offset",
        "risk_table_ylabel_x",
    ] {
        if let Some(value) = opts.get(key) {
            options.insert(key.into(), value.clone());
        }
    }
    Value::Record(
        RecordMap::from([
            (
                "schema".into(),
                Value::Str(crate::plot::PLOT_SPEC_SCHEMA.into()),
            ),
            ("kind".into(), Value::Str("survival".into())),
            ("plot".into(), Value::Str("kaplan_meier".into())),
            ("title".into(), Value::Str(title.into())),
            (
                "data".into(),
                Value::Table(Table::new(
                    [
                        "group_index",
                        "group",
                        "step_index",
                        "time",
                        "n_risk",
                        "n_event",
                        "n_censor",
                        "survival",
                        "std_error",
                        "confidence_lower",
                        "confidence_upper",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    rows,
                )),
            ),
            (
                "groups".into(),
                Value::Table(Table::new(
                    [
                        "group_index",
                        "group",
                        "sample_count",
                        "event_count",
                        "censor_count",
                        "median_survival",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    summaries,
                )),
            ),
            ("options".into(), Value::Record(options.into())),
            (
                "provenance".into(),
                Value::Record(
                    RecordMap::from([
                        ("builtin".into(), Value::Str("kaplan_meier".into())),
                        ("estimator".into(), Value::Str("product-limit".into())),
                        (
                            "tie_policy".into(),
                            Value::Str("events-and-censors-at-each-distinct-time".into()),
                        ),
                        ("standard_error".into(), Value::Str("Greenwood".into())),
                        (
                            "samples".into(),
                            Value::Int(
                                groups.iter().map(|group| group.sample_count).sum::<usize>() as i64,
                            ),
                        ),
                        ("groups".into(), Value::Int(groups.len() as i64)),
                    ])
                    .into(),
                ),
            ),
            ("warnings".into(), Value::List(Vec::<Value>::new().into())),
        ])
        .into(),
    )
}

pub(super) fn render_survival_svg(groups: &[SurvivalGroup], opts: &RecordMap) -> Result<String> {
    if groups.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() survival specification has no groups",
            None,
        ));
    }
    let width = get_opt_f64(opts, "width", 640.0);
    let height = get_opt_f64(opts, "height", 440.0);
    let mut theme = plot_theme(opts);
    let text_scale = get_opt_f64(opts, "text_scale", 1.0).clamp(0.5, 4.0);
    theme.title_size *= text_scale;
    theme.subtitle_size *= text_scale;
    theme.axis_title_size *= text_scale;
    theme.tick_size *= text_scale;
    theme.legend_size *= text_scale;
    theme.caption_size *= text_scale;
    let mut canvas = SvgCanvas::with_theme(width, height, theme);
    let subtitle = get_opt_str(opts, "subtitle", "");
    let caption = get_opt_str(opts, "caption", "");
    let legend_position = get_opt_str(opts, "legend_position", "right");
    if !matches!(legend_position, "right" | "top") {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "kaplan_meier() option 'legend_position' must be right or top",
            None,
        ));
    }
    let show_legend = opts.get("legend").and_then(Value::as_bool).unwrap_or(true);
    let top_legend = groups.len() > 1 && show_legend && legend_position == "top";
    let default_left = 62.0_f64.min(width * 0.23);
    let default_right = if groups.len() > 1 && show_legend && !top_legend {
        130.0_f64.min(width * 0.30)
    } else {
        20.0
    };
    let default_top =
        if subtitle.is_empty() { 52.0 } else { 70.0 } + if top_legend { 42.0 } else { 0.0 };
    let risk_table = opts
        .get("risk_table")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let default_bottom = if risk_table {
        82.0 + groups.len() as f64 * 20.0 + if caption.is_empty() { 0.0 } else { 18.0 }
    } else if caption.is_empty() {
        52.0
    } else {
        70.0
    };
    canvas.margin.left = get_opt_f64(opts, "margin_left", default_left);
    canvas.margin.right = get_opt_f64(opts, "margin_right", default_right);
    canvas.margin.top = get_opt_f64(opts, "margin_top", default_top);
    canvas.margin.bottom = get_opt_f64(opts, "margin_bottom", default_bottom);
    let tmax = groups
        .iter()
        .flat_map(|group| group.steps.iter().map(|step| step.time))
        .fold(0.0, f64::max)
        .max(f64::EPSILON);
    // ggplot2's continuous scales leave five percent of the data span around
    // the geometry. Keep the scientific tick domain at 0..tmax and 0..1, but
    // do not pin the first survival step and its confidence band directly to
    // the axes.
    let ggplot_expansion = opts
        .get("scale_expansion")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| get_opt_str(opts, "theme", "").eq_ignore_ascii_case("ggplot"));
    let expansion_fraction = get_opt_f64(opts, "scale_expansion_fraction", 0.05).clamp(0.0, 0.5);
    let x_padding = if ggplot_expansion {
        tmax * expansion_fraction
    } else {
        0.0
    };
    let y_padding = if ggplot_expansion {
        expansion_fraction
    } else {
        0.0
    };
    let xs = Scale {
        domain: (-x_padding, tmax + x_padding),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let ys = Scale {
        domain: (-y_padding, 1.0 + y_padding),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };
    let censor_marks = opts
        .get("censor_marks")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let confidence = opts
        .get("confidence")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let confidence_alpha = get_opt_f64(opts, "confidence_alpha", 0.14).clamp(0.0, 1.0);
    let line_width = get_opt_f64(opts, "line_width", 2.0).clamp(0.25, 12.0);
    let censor_size = get_opt_f64(opts, "censor_size", 4.0).clamp(1.0, 20.0);
    let censor_width = get_opt_f64(opts, "censor_width", 1.5).clamp(0.25, 12.0);
    let colours = survival_colours(opts, groups.len())?;
    for (group_index, group) in groups.iter().enumerate() {
        let colour = colours[group_index].as_str();
        // A stratum is observed only through its own final follow-up time. Extending
        // every curve to the plot-wide maximum implies survival information that
        // the group does not have and differs from survival::survfit/ggsurvplot.
        let group_tmax = group.steps.last().map(|step| step.time).unwrap_or(0.0);
        if confidence {
            let mut upper = Vec::<(f64, f64)>::new();
            let mut lower = Vec::<(f64, f64)>::new();
            for (index, step) in group.steps.iter().enumerate() {
                let next_time = group
                    .steps
                    .get(index + 1)
                    .map(|next| next.time)
                    .unwrap_or(group_tmax);
                let (low, high) = survival_log_interval(step);
                upper.push((step.time, high));
                upper.push((next_time, high));
                lower.push((step.time, low));
                lower.push((next_time, low));
            }
            let points = upper
                .iter()
                .chain(lower.iter().rev())
                .map(|(time, survival)| format!("{:.2},{:.2}", xs.map(*time), ys.map(*survival)))
                .collect::<Vec<_>>()
                .join(" ");
            canvas.elements.push(format!(
                r#"<polygon points="{points}" fill="{colour}" fill-opacity="{confidence_alpha:.2}" stroke="none" />"#
            ));
        }
        let mut previous_survival = 1.0;
        let mut path = format!("M {:.2} {:.2}", xs.map(0.0), ys.map(previous_survival));
        let mut censor_path = String::new();
        for step in group.steps.iter().skip(1) {
            path.push_str(&format!(" H {:.2}", xs.map(step.time)));
            if step.survival != previous_survival {
                path.push_str(&format!(" V {:.2}", ys.map(step.survival)));
            }
            if censor_marks && step.n_censor > 0 {
                let x = xs.map(step.time);
                let y = ys.map(step.survival);
                censor_path.push_str(&format!(
                    " M {:.2} {:.2} H {:.2} M {:.2} {:.2} V {:.2}",
                    x - censor_size,
                    y,
                    x + censor_size,
                    x,
                    y - censor_size,
                    y + censor_size
                ));
            }
            previous_survival = step.survival;
        }
        path.push_str(&format!(" H {:.2}", xs.map(group_tmax)));
        canvas.elements.push(format!(
            r#"<path d="{path}" fill="none" stroke="{colour}" stroke-width="{line_width}" />"#
        ));
        if !censor_path.is_empty() {
            canvas.elements.push(format!(
                r#"<path d="{censor_path}" fill="none" stroke="{colour}" stroke-width="{censor_width}" />"#
            ));
        }
    }
    // A curve is one path, so each of its steps has an unseen strip of its own,
    // from that time to the next.
    let steps: Vec<(&SurvivalGroup, usize)> = groups
        .iter()
        .flat_map(|group| (0..group.steps.len()).map(move |index| (group, index)))
        .collect();
    let names = mark_names(
        opts,
        "kaplan_meier",
        steps.len(),
        |index| steps[index].0.steps[steps[index].1].n_event as f64,
        |index| {
            let (group, step) = steps[index];
            let step = &group.steps[step];
            let mut value = format!(
                "time {}, survival {}, at risk {}",
                mark_number(step.time),
                mark_number(step.survival),
                step.n_risk
            );
            for (count, what) in [(step.n_event, "events"), (step.n_censor, "censored")] {
                if count > 0 {
                    value.push_str(&format!(", {what} {count}"));
                }
            }
            MarkName {
                label: group.name.clone(),
                value,
            }
        },
    )?;
    for (&(group, index), name) in steps.iter().zip(&names) {
        let Some(name) = name else { continue };
        let step = &group.steps[index];
        let left = xs.map(step.time);
        let right = group
            .steps
            .get(index + 1)
            .map_or(left, |next| xs.map(next.time));
        canvas.elements.push(named_element(
            &format!(
                r#"<rect x="{left:.1}" y="{:.1}" width="{:.1}" height="10" fill="none" pointer-events="all" />"#,
                ys.map(step.survival) - 5.0,
                (right - left).max(3.0)
            ),
            name,
        ));
    }
    if groups.len() > 1 && show_legend {
        let legend_title = get_opt_str(opts, "legend_title", "");
        let start = canvas.elements.len();
        if top_legend {
            let swatch = 18.0 * text_scale;
            let gap = 14.0 * text_scale;
            let title_width = if legend_title.is_empty() {
                0.0
            } else {
                estimate_text_width(legend_title, theme.legend_size) + gap
            };
            let entries_width = groups
                .iter()
                .map(|group| {
                    swatch
                        + 8.0 * text_scale
                        + estimate_text_width(&group.name, theme.legend_size)
                        + gap
                })
                .sum::<f64>();
            let mut x = canvas.margin.left
                + ((canvas.plot_width() - title_width - entries_width) / 2.0).max(0.0);
            let y = canvas.margin.top - 38.0 * text_scale.min(2.0);
            if !legend_title.is_empty() {
                canvas.add_text(
                    x,
                    y + theme.legend_size * 0.35,
                    legend_title,
                    "start",
                    theme.legend_size,
                );
                x += title_width;
            }
            for (index, group) in groups.iter().enumerate() {
                let colour = colours[index].as_str();
                if confidence {
                    canvas.elements.push(format!(
                        r#"<rect x="{x:.1}" y="{:.1}" width="{swatch:.1}" height="{:.1}" fill="{colour}" fill-opacity="{confidence_alpha:.2}" stroke="none" />"#,
                        y - 8.0 * text_scale,
                        16.0 * text_scale,
                    ));
                }
                canvas.add_line(x, y, x + swatch, y, colour, line_width);
                if censor_marks {
                    let middle = x + swatch / 2.0;
                    canvas.add_line(
                        middle,
                        y - censor_size,
                        middle,
                        y + censor_size,
                        colour,
                        censor_width,
                    );
                }
                x += swatch + 8.0 * text_scale;
                canvas.add_text(
                    x,
                    y + theme.legend_size * 0.35,
                    &group.name,
                    "start",
                    theme.legend_size,
                );
                x += estimate_text_width(&group.name, theme.legend_size) + gap;
            }
        } else {
            let legend_x = canvas.margin.left + canvas.plot_width() + 12.0;
            if !legend_title.is_empty() {
                canvas.add_text(
                    legend_x,
                    canvas.margin.top + 4.0,
                    legend_title,
                    "start",
                    theme.legend_size,
                );
            }
            for (group_index, group) in groups.iter().enumerate() {
                let legend_y = canvas.margin.top
                    + if legend_title.is_empty() { 16.0 } else { 26.0 }
                    + group_index as f64 * 20.0 * text_scale;
                canvas.add_line(
                    legend_x,
                    legend_y,
                    legend_x + 18.0 * text_scale,
                    legend_y,
                    &colours[group_index],
                    line_width,
                );
                canvas.add_text(
                    legend_x + 24.0 * text_scale,
                    legend_y + theme.legend_size * 0.35,
                    &group.name,
                    "start",
                    theme.legend_size,
                );
            }
        }
        let left = canvas.margin.left + canvas.plot_width() + 6.0;
        canvas.legend_group(
            start,
            legend_title,
            groups
                .iter()
                .map(|group| group.name.as_str())
                .zip(colours.iter().map(String::as_str)),
            (!top_legend).then_some(left),
        );
    }
    if let Some(label) = survival_p_label(opts) {
        let label_x = opts
            .get("p_x")
            .and_then(Value::as_float)
            .map(|value| xs.map(value))
            .unwrap_or(canvas.margin.left + 8.0);
        let label_y = opts
            .get("p_y")
            .and_then(Value::as_float)
            .map(|value| ys.map(value))
            .unwrap_or(canvas.margin.top + 18.0);
        canvas.add_text(label_x, label_y, &label, "start", theme.legend_size);
    }
    let xlabel = get_opt_str(opts, "xlabel", "Time");
    let axis_xlabel = if opts.contains_key("x_title_y") {
        ""
    } else {
        xlabel
    };
    if let Some(ticks) = survival_axis_ticks(opts, "x_ticks", "x_tick_decimals")? {
        canvas.draw_x_axis_with_ticks(&xs, &ticks, axis_xlabel);
    } else {
        canvas.draw_x_axis_with_tick_domain(&xs, (0.0, tmax), axis_xlabel);
    }
    if let Some(y) = opts.get("x_title_y").and_then(Value::as_float) {
        canvas.add_text(
            canvas.margin.left + canvas.plot_width() / 2.0,
            y,
            xlabel,
            "middle",
            theme.axis_title_size,
        );
    }
    let ylabel = get_opt_str(opts, "ylabel", "Survival probability");
    let axis_ylabel = if opts.contains_key("y_title_x") {
        ""
    } else {
        ylabel
    };
    if let Some(ticks) = survival_axis_ticks(opts, "y_ticks", "y_tick_decimals")? {
        canvas.draw_y_axis_with_ticks_rotated(
            &ys,
            &ticks,
            axis_ylabel,
            get_opt_f64(opts, "y_tick_rotation", 0.0).clamp(-90.0, 90.0),
        );
    } else {
        canvas.draw_y_axis_with_tick_domain(&ys, (0.0, 1.0), axis_ylabel);
    }
    if let Some(x) = opts.get("y_title_x").and_then(Value::as_float) {
        canvas.add_text_rotated(
            x,
            canvas.margin.top + canvas.plot_height() / 2.0,
            ylabel,
            -90.0,
            "middle",
            theme.axis_title_size,
        );
    }
    if opts
        .get("panel_border")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        canvas.draw_panel_border();
    }
    if risk_table {
        let risk_times = survival_risk_times(opts, tmax)?;
        let plot_bottom = canvas.margin.top + canvas.plot_height();
        let title_y = plot_bottom + get_opt_f64(opts, "risk_table_top_offset", 30.0);
        let title_gap = get_opt_f64(opts, "risk_table_title_gap", 16.0);
        let row_spacing = get_opt_f64(opts, "risk_table_row_spacing", 20.0);
        let first_row_y = title_y + title_gap;
        canvas.add_text(
            canvas.margin.left,
            title_y,
            get_opt_str(opts, "risk_table_title", "Number at risk"),
            "start",
            theme.axis_title_size,
        );
        let coloured_labels = opts
            .get("risk_table_colored_labels")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        for (group_index, group) in groups.iter().enumerate() {
            let y = first_row_y + group_index as f64 * row_spacing;
            if coloured_labels {
                canvas.add_text_styled(
                    canvas.margin.left - 18.0,
                    y + theme.legend_size * 0.35,
                    &group.name,
                    "end",
                    theme.legend_size,
                    "normal",
                    &colours[group_index],
                );
            } else {
                canvas.add_text(
                    canvas.margin.left - 18.0,
                    y + theme.legend_size * 0.35,
                    &group.name,
                    "end",
                    theme.legend_size,
                );
            }
            for time in &risk_times {
                canvas.add_text(
                    xs.map(*time),
                    y + theme.tick_size * 0.35,
                    &survival_at_risk(group, *time).to_string(),
                    "middle",
                    theme.tick_size,
                );
            }
        }
        let risk_xlabel = get_opt_str(opts, "risk_table_xlabel", "");
        let risk_ylabel = get_opt_str(opts, "risk_table_ylabel", "");
        if !risk_xlabel.is_empty() || !risk_ylabel.is_empty() {
            let axis_y = first_row_y
                + (groups.len().saturating_sub(1) as f64) * row_spacing
                + get_opt_f64(opts, "risk_table_axis_gap", 24.0 * text_scale);
            canvas.add_line(
                canvas.margin.left,
                axis_y,
                canvas.margin.left + canvas.plot_width(),
                axis_y,
                theme.axis_colour,
                theme.axis_width,
            );
            for time in &risk_times {
                let x = xs.map(*time);
                canvas.add_line(
                    x,
                    axis_y,
                    x,
                    axis_y + 5.0,
                    theme.axis_colour,
                    theme.axis_width,
                );
                canvas.add_text(
                    x,
                    axis_y + get_opt_f64(opts, "risk_table_tick_offset", 18.0 * text_scale),
                    &format!("{time:.0}"),
                    "middle",
                    theme.tick_size,
                );
            }
            if !risk_xlabel.is_empty() {
                canvas.add_text(
                    canvas.margin.left + canvas.plot_width() / 2.0,
                    axis_y + get_opt_f64(opts, "risk_table_xlabel_offset", 42.0 * text_scale),
                    risk_xlabel,
                    "middle",
                    theme.axis_title_size,
                );
            }
            if !risk_ylabel.is_empty() {
                canvas.add_text_rotated(
                    get_opt_f64(opts, "risk_table_ylabel_x", 18.0 * text_scale),
                    first_row_y + (groups.len().saturating_sub(1) as f64) * row_spacing / 2.0,
                    risk_ylabel,
                    -90.0,
                    "middle",
                    theme.axis_title_size,
                );
            }
        }
    }
    let title = get_opt_str(opts, "title", "Kaplan-Meier");
    if get_opt_str(opts, "title_align", "center") == "left" {
        canvas.add_text_styled(
            canvas.margin.left,
            25.0 * text_scale.min(2.0),
            title,
            "start",
            theme.title_size,
            "normal",
            theme.text_colour,
        );
    } else {
        canvas.draw_title(title);
    }
    canvas.draw_subtitle(subtitle);
    canvas.draw_caption(caption);
    canvas.set_accessible_description(format!(
        "Kaplan-Meier product-limit curves for {} group(s), including censor marks.",
        groups.len()
    ));
    Ok(canvas.render())
}

fn survival_axis_ticks(
    opts: &RecordMap,
    key: &str,
    decimals_key: &str,
) -> Result<Option<Vec<(f64, String)>>> {
    let Some(value) = opts.get(key) else {
        return Ok(None);
    };
    let Value::List(values) = value else {
        return Err(BioLangError::type_error(
            format!("kaplan_meier() option '{key}' must be a numeric List"),
            None,
        ));
    };
    let decimals = opts
        .get(decimals_key)
        .and_then(Value::as_int)
        .unwrap_or(0)
        .clamp(0, 8) as usize;
    let mut ticks = Vec::with_capacity(values.len());
    for value in values.iter() {
        let Some(number) = value.as_float().filter(|number| number.is_finite()) else {
            return Err(BioLangError::type_error(
                format!("kaplan_meier() option '{key}' must contain finite numbers"),
                None,
            ));
        };
        ticks.push((number, format!("{number:.decimals$}")));
    }
    if ticks.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("kaplan_meier() option '{key}' cannot be empty"),
            None,
        ));
    }
    Ok(Some(ticks))
}

fn survival_log_interval(step: &SurvivalStep) -> (f64, f64) {
    if step.std_error <= 0.0 || step.survival <= 0.0 {
        return (step.survival, step.survival);
    }
    let relative_error = step.std_error / step.survival;
    let lower = step.survival * (-1.959_963_984_540_054 * relative_error).exp();
    let upper = step.survival * (1.959_963_984_540_054 * relative_error).exp();
    (lower.clamp(0.0, 1.0), upper.clamp(0.0, 1.0))
}

fn survival_colours(opts: &RecordMap, groups: usize) -> Result<Vec<String>> {
    let Some(value) = opts.get("colors") else {
        if get_opt_str(opts, "theme", "").eq_ignore_ascii_case("ggplot")
            || get_opt_str(opts, "palette", "").eq_ignore_ascii_case("ggplot")
        {
            return Ok(hue_palette(groups));
        }
        let theme = plot_theme(opts);
        return Ok((0..groups)
            .map(|index| {
                theme
                    .category(index, groups, PALETTE[index % PALETTE.len()])
                    .to_string()
            })
            .collect());
    };
    let Value::List(values) = value else {
        return Err(BioLangError::type_error(
            "kaplan_meier() option 'colors' must be a List of #RRGGBB strings",
            None,
        ));
    };
    if values.len() < groups {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "kaplan_meier() colors has {} value(s) for {groups} groups",
                values.len()
            ),
            None,
        ));
    }
    values
        .iter()
        .take(groups)
        .map(|value| match value {
            Value::Str(value)
                if value.len() == 7
                    && value.starts_with('#')
                    && value[1..]
                        .chars()
                        .all(|character| character.is_ascii_hexdigit()) =>
            {
                Ok(value.clone())
            }
            _ => Err(BioLangError::type_error(
                "kaplan_meier() colors must contain safe #RRGGBB strings",
                None,
            )),
        })
        .collect()
}

fn survival_p_label(opts: &RecordMap) -> Option<String> {
    if let Some(Value::Str(label)) = opts.get("p_label") {
        return Some(label.clone());
    }
    let p_value = opts.get("p_value")?.as_float()?;
    if !p_value.is_finite() || !(0.0..=1.0).contains(&p_value) {
        return None;
    }
    Some(if p_value < 0.001 {
        format!("Log-rank p = {p_value:.2e}")
    } else {
        format!("Log-rank p = {p_value:.3}")
    })
}

fn survival_risk_times(opts: &RecordMap, tmax: f64) -> Result<Vec<f64>> {
    let Some(value) = opts.get("risk_times") else {
        return Ok((0..=4).map(|index| tmax * index as f64 / 4.0).collect());
    };
    let Value::List(values) = value else {
        return Err(BioLangError::type_error(
            "kaplan_meier() option 'risk_times' must be a numeric List",
            None,
        ));
    };
    let times = values
        .iter()
        .map(|value| {
            value.as_float().ok_or_else(|| {
                BioLangError::type_error("kaplan_meier() risk_times must contain numbers", None)
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if times.is_empty()
        || times
            .iter()
            .any(|time| !time.is_finite() || *time < 0.0 || *time > tmax)
        || times.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "kaplan_meier() risk_times must be increasing values within the plotted time range",
            None,
        ));
    }
    Ok(times)
}

fn survival_at_risk(group: &SurvivalGroup, time: f64) -> usize {
    group
        .steps
        .iter()
        .find(|step| step.time + 1e-12 >= time)
        .map(|step| step.n_risk)
        .unwrap_or(0)
}

pub(crate) fn is_survival_plot_spec(value: &Value) -> bool {
    matches!(
        value,
        Value::Record(map)
            if matches!(map.get("schema"), Some(Value::Str(schema)) if schema == crate::plot::PLOT_SPEC_SCHEMA)
                && matches!(map.get("kind"), Some(Value::Str(kind)) if kind == "survival")
    )
}

pub(crate) fn render_survival_plot_spec_value(
    value: &Value,
    render_options: &RecordMap,
) -> Result<Value> {
    let map = match value {
        Value::Record(map) if is_survival_plot_spec(value) => map,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() requires a biolang.plot.spec/v1 survival Record",
                None,
            ))
        }
    };
    let data = match map.get("data") {
        Some(Value::Table(table)) => table,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() survival specification field 'data' must be Table",
                None,
            ))
        }
    };
    for required in [
        "group_index",
        "group",
        "step_index",
        "time",
        "n_risk",
        "n_event",
        "n_censor",
        "survival",
        "std_error",
    ] {
        if data.col_index(required).is_none() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() survival data is missing '{required}'"),
                None,
            ));
        }
    }
    let column = |name: &str| data.col_index(name).unwrap();
    let mut groups = Vec::<SurvivalGroup>::new();
    for row in data.rows.iter() {
        let number = |name: &str| -> Result<f64> {
            row[column(name)].as_float().ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("render_plot() survival field '{name}' must be numeric"),
                    None,
                )
            })
        };
        let group_index =
            frozen_nonnegative_integer(&row[column("group_index")], "survival", "group_index")?;
        if group_index > groups.len() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() survival group_index values must be contiguous",
                None,
            ));
        }
        if group_index == groups.len() {
            groups.push(SurvivalGroup {
                name: format!("{}", row[column("group")]),
                sample_count: 0,
                event_count: 0,
                censor_count: 0,
                median_survival: None,
                steps: Vec::new(),
            });
        }
        let group = &mut groups[group_index];
        if frozen_nonnegative_integer(&row[column("step_index")], "survival", "step_index")?
            != group.steps.len()
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() survival step_index values must be contiguous within each group",
                None,
            ));
        }
        let step = SurvivalStep {
            time: number("time")?,
            n_risk: frozen_nonnegative_integer(&row[column("n_risk")], "survival", "n_risk")?,
            n_event: frozen_nonnegative_integer(&row[column("n_event")], "survival", "n_event")?,
            n_censor: frozen_nonnegative_integer(&row[column("n_censor")], "survival", "n_censor")?,
            survival: number("survival")?,
            std_error: number("std_error")?,
        };
        if !step.time.is_finite()
            || step.time < 0.0
            || !step.survival.is_finite()
            || !(0.0..=1.0).contains(&step.survival)
            || !step.std_error.is_finite()
            || step.std_error < 0.0
            || group.steps.last().is_some_and(|previous| {
                step.time < previous.time || step.survival > previous.survival
            })
            || step.n_event + step.n_censor > step.n_risk
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() survival steps must have finite non-decreasing times and non-increasing probabilities in [0, 1]",
                None,
            ));
        }
        if let Some(previous) = group.steps.last() {
            let expected_risk = previous
                .n_risk
                .saturating_sub(previous.n_event + previous.n_censor);
            if step.n_risk != expected_risk {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "render_plot() survival risk sets do not follow the preceding event/censor counts",
                    None,
                ));
            }
            let expected_survival = if step.n_risk == 0 {
                previous.survival
            } else {
                previous.survival * (1.0 - step.n_event as f64 / step.n_risk as f64)
            };
            if (step.survival - expected_survival).abs() > 1e-10 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "render_plot() survival probability does not match its frozen risk/event counts",
                    None,
                ));
            }
        } else if step.time != 0.0
            || step.n_event != 0
            || step.n_censor != 0
            || step.survival != 1.0
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() survival curves must begin at time 0 with probability 1",
                None,
            ));
        }
        group.sample_count = group.sample_count.max(step.n_risk);
        group.event_count += step.n_event;
        group.censor_count += step.n_censor;
        if group.median_survival.is_none() && step.survival <= 0.5 {
            group.median_survival = Some(step.time);
        }
        group.steps.push(step);
    }
    if groups.is_empty() || groups.iter().any(|group| group.steps.is_empty()) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() survival specification has no complete curve",
            None,
        ));
    }
    let options = frozen_spec_options(map, render_options, "survival")?;
    let format = get_opt_str(render_options, "format", "svg").to_ascii_lowercase();
    if matches!(format.as_str(), "spec" | "data") {
        return Ok(value.clone());
    }
    let svg = render_survival_svg(&groups, &options)?;
    let title = map
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Kaplan-Meier");
    finish_frozen_bio_plot(value, render_options, title, "survival", svg)
}

pub(super) fn builtin_kaplan_meier(args: Vec<Value>) -> Result<Value> {
    let table = require_table_bp(&args[0], "kaplan_meier")?;
    let opts = parse_options(&args);
    let groups = kaplan_meier_groups(table, &opts)?;
    let specification = keep_options(survival_plot_spec_value(&groups, &opts), &opts);
    render_survival_plot_spec_value(&specification, &opts)
}

// ── 10. roc_curve ───────────────────────────────────────────────

#[derive(Clone, Debug)]
pub(super) struct ForestInterval {
    source_row: usize,
    label: String,
    estimate: f64,
    lower: f64,
    upper: f64,
    weight: f64,
}

pub(super) fn forest_intervals(table: &Table, opts: &RecordMap) -> Result<Vec<ForestInterval>> {
    let labels = extract_str_col(table, get_opt_str(opts, "label", "label"))?;
    let estimates = extract_table_col(table, get_opt_str(opts, "estimate", "estimate"))?;
    let lowers = extract_table_col(table, get_opt_str(opts, "lower", "lower"))?;
    let uppers = extract_table_col(table, get_opt_str(opts, "upper", "upper"))?;
    let weights = if let Some(Value::Str(column)) = opts.get("weight") {
        extract_table_col(table, column)?
    } else {
        vec![1.0; labels.len()]
    };
    if labels.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "forest_plot() requires at least one interval",
            None,
        ));
    }
    let log_scale = get_opt_str(opts, "scale", "linear").eq_ignore_ascii_case("log");
    if !log_scale && !get_opt_str(opts, "scale", "linear").eq_ignore_ascii_case("linear") {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "forest_plot() scale must be linear or log",
            None,
        ));
    }
    labels
        .into_iter()
        .zip(estimates)
        .zip(lowers)
        .zip(uppers)
        .zip(weights)
        .enumerate()
        .map(|(source_row, ((((label, estimate), lower), upper), weight))| {
            if !estimate.is_finite()
                || !lower.is_finite()
                || !upper.is_finite()
                || !weight.is_finite()
                || weight <= 0.0
            {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "forest_plot() estimates, interval bounds and weights must be finite; weights must be positive",
                    None,
                ));
            }
            if lower > estimate || estimate > upper {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "forest_plot() row {source_row} must satisfy lower <= estimate <= upper"
                    ),
                    None,
                ));
            }
            if log_scale && lower <= 0.0 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "forest_plot() log scale requires positive estimates and interval bounds",
                    None,
                ));
            }
            Ok(ForestInterval {
                source_row,
                label,
                estimate,
                lower,
                upper,
                weight,
            })
        })
        .collect()
}

pub(super) fn forest_domain(
    intervals: &[ForestInterval],
    reference: f64,
    log_scale: bool,
) -> ((f64, f64), (f64, f64)) {
    let transform = |value: f64| if log_scale { value.ln() } else { value };
    let raw_min = intervals
        .iter()
        .map(|interval| interval.lower)
        .fold(reference, f64::min);
    let raw_max = intervals
        .iter()
        .map(|interval| interval.upper)
        .fold(reference, f64::max);
    let transformed_min = transform(raw_min);
    let transformed_max = transform(raw_max);
    let padding = ((transformed_max - transformed_min).abs() * 0.06).max(0.1);
    (
        (raw_min, raw_max),
        (transformed_min - padding, transformed_max + padding),
    )
}

pub(super) fn forest_plot_spec_value(intervals: &[ForestInterval], opts: &RecordMap) -> Value {
    let scale = get_opt_str(opts, "scale", "linear").to_ascii_lowercase();
    let reference_default = if scale == "log" { 1.0 } else { 0.0 };
    let reference = get_opt_f64(opts, "reference", reference_default);
    let (raw_domain, display_domain) = forest_domain(intervals, reference, scale.as_str() == "log");
    let title = get_opt_str(opts, "title", "Forest Plot");
    let rows = intervals
        .iter()
        .enumerate()
        .map(|(display_row, interval)| {
            vec![
                Value::Int(display_row as i64),
                Value::Int(interval.source_row as i64),
                Value::Str(interval.label.clone()),
                Value::Float(interval.estimate),
                Value::Float(interval.lower),
                Value::Float(interval.upper),
                Value::Float(interval.weight),
            ]
        })
        .collect();
    let height_default = (intervals.len() as f64 * 32.0 + 110.0).clamp(220.0, 1200.0);
    Value::Record(
        RecordMap::from([
            (
                "schema".into(),
                Value::Str(crate::plot::PLOT_SPEC_SCHEMA.into()),
            ),
            ("kind".into(), Value::Str("forest".into())),
            ("plot".into(), Value::Str("forest_plot".into())),
            ("title".into(), Value::Str(title.into())),
            (
                "data".into(),
                Value::Table(Table::new(
                    [
                        "display_row",
                        "source_row",
                        "label",
                        "estimate",
                        "lower",
                        "upper",
                        "weight",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    rows,
                )),
            ),
            (
                "options".into(),
                Value::Record(
                    RecordMap::from([
                        ("title".into(), Value::Str(title.into())),
                        (
                            "subtitle".into(),
                            Value::Str(get_opt_str(opts, "subtitle", "").into()),
                        ),
                        (
                            "caption".into(),
                            Value::Str(get_opt_str(opts, "caption", "").into()),
                        ),
                        (
                            "theme".into(),
                            Value::Str(get_opt_str(opts, "theme", "").into()),
                        ),
                        (
                            "xlabel".into(),
                            Value::Str(get_opt_str(opts, "xlabel", "Effect size").into()),
                        ),
                        ("scale".into(), Value::Str(scale)),
                        ("reference".into(), Value::Float(reference)),
                        ("raw_min".into(), Value::Float(raw_domain.0)),
                        ("raw_max".into(), Value::Float(raw_domain.1)),
                        ("display_min".into(), Value::Float(display_domain.0)),
                        ("display_max".into(), Value::Float(display_domain.1)),
                        (
                            "width".into(),
                            Value::Float(get_opt_f64(opts, "width", 680.0)),
                        ),
                        (
                            "height".into(),
                            Value::Float(get_opt_f64(opts, "height", height_default)),
                        ),
                    ])
                    .into(),
                ),
            ),
            (
                "provenance".into(),
                Value::Record(
                    RecordMap::from([
                        ("builtin".into(), Value::Str("forest_plot".into())),
                        ("intervals".into(), Value::Int(intervals.len() as i64)),
                        (
                            "marker_area".into(),
                            Value::Str("proportional-to-weight".into()),
                        ),
                    ])
                    .into(),
                ),
            ),
            ("warnings".into(), Value::List(Vec::<Value>::new().into())),
        ])
        .into(),
    )
}

pub(super) fn render_forest_svg(intervals: &[ForestInterval], opts: &RecordMap) -> Result<String> {
    if intervals.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() forest specification has no intervals",
            None,
        ));
    }
    let width = get_opt_f64(opts, "width", 680.0);
    let height_default = (intervals.len() as f64 * 32.0 + 110.0).clamp(220.0, 1200.0);
    let height = get_opt_f64(opts, "height", height_default);
    let scale = get_opt_str(opts, "scale", "linear");
    let log_scale = scale == "log";
    let reference = get_opt_f64(opts, "reference", if log_scale { 1.0 } else { 0.0 });
    if !reference.is_finite() || (log_scale && reference <= 0.0) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() forest reference must be finite and positive on a log scale",
            None,
        ));
    }
    let transform = |value: f64| if log_scale { value.ln() } else { value };
    let display_domain = (
        get_opt_f64(opts, "display_min", f64::NAN),
        get_opt_f64(opts, "display_max", f64::NAN),
    );
    if !display_domain.0.is_finite()
        || !display_domain.1.is_finite()
        || display_domain.0 >= display_domain.1
    {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() forest display domain must be finite and increasing",
            None,
        ));
    }
    let theme = plot_theme(opts);
    let mut canvas = SvgCanvas::with_theme(width, height, theme);
    let subtitle = get_opt_str(opts, "subtitle", "");
    let caption = get_opt_str(opts, "caption", "");
    let widest_label = intervals
        .iter()
        .map(|interval| estimate_text_width(&interval.label, theme.tick_size))
        .fold(0.0, f64::max);
    canvas.margin.left = (widest_label + 18.0).clamp(82.0, width * 0.38);
    canvas.margin.right = 20.0;
    canvas.margin.top = if subtitle.is_empty() { 54.0 } else { 72.0 };
    canvas.margin.bottom = if caption.is_empty() { 54.0 } else { 72.0 };
    let xs = Scale {
        domain: display_domain,
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let row_height = canvas.plot_height() / intervals.len() as f64;
    canvas.add_line(
        xs.map(transform(reference)),
        canvas.margin.top,
        xs.map(transform(reference)),
        canvas.margin.top + canvas.plot_height(),
        theme.grid_colour,
        1.2,
    );
    let max_weight = intervals
        .iter()
        .map(|interval| interval.weight)
        .fold(0.0, f64::max)
        .max(f64::EPSILON);
    let names = mark_names(
        opts,
        "forest_plot",
        intervals.len(),
        |row| intervals[row].weight,
        |row| {
            let interval = &intervals[row];
            MarkName {
                label: interval.label.clone(),
                value: format!(
                    "{} ({} to {})",
                    mark_number(interval.estimate),
                    mark_number(interval.lower),
                    mark_number(interval.upper)
                ),
            }
        },
    )?;
    for (row, interval) in intervals.iter().enumerate() {
        let y = canvas.margin.top + (row as f64 + 0.5) * row_height;
        canvas.add_line(
            xs.map(transform(interval.lower)),
            y,
            xs.map(transform(interval.upper)),
            y,
            PALETTE[0],
            2.0,
        );
        if let Some(name) = &names[row] {
            canvas.name_last(name);
        }
        canvas.add_line(
            xs.map(transform(interval.lower)),
            y - 4.0,
            xs.map(transform(interval.lower)),
            y + 4.0,
            PALETTE[0],
            1.2,
        );
        canvas.add_line(
            xs.map(transform(interval.upper)),
            y - 4.0,
            xs.map(transform(interval.upper)),
            y + 4.0,
            PALETTE[0],
            1.2,
        );
        let radius = 3.5 + 4.5 * (interval.weight / max_weight).sqrt();
        canvas.add_circle(xs.map(transform(interval.estimate)), y, radius, PALETTE[0]);
        if let Some(name) = &names[row] {
            canvas.name_last(name);
        }
        canvas.add_text(
            canvas.margin.left - 8.0,
            y + theme.tick_size * 0.35,
            &interval.label,
            "end",
            theme.tick_size,
        );
    }
    if log_scale {
        let y = canvas.margin.top + canvas.plot_height();
        canvas.add_line(
            canvas.margin.left,
            y,
            canvas.margin.left + canvas.plot_width(),
            y,
            theme.axis_colour,
            1.0,
        );
        let divisions = if width < 400.0 { 2 } else { 4 };
        let mut ticks = (0..=divisions)
            .map(|index| {
                display_domain.0
                    + (display_domain.1 - display_domain.0) * index as f64 / divisions as f64
            })
            .collect::<Vec<_>>();
        ticks.push(transform(reference));
        ticks.sort_by(f64::total_cmp);
        ticks.dedup_by(|left, right| (*left - *right).abs() < 1e-8);
        if width < 400.0 {
            let reference_tick = transform(reference);
            let reference_x = xs.map(reference_tick);
            ticks.retain(|tick| {
                (*tick - reference_tick).abs() < 1e-8 || (xs.map(*tick) - reference_x).abs() >= 42.0
            });
        }
        for tick in ticks {
            let x = xs.map(tick);
            canvas.add_line(x, y, x, y + 5.0, theme.axis_colour, 1.0);
            canvas.add_text(
                x,
                y + 18.0,
                &format!("{:.2}", tick.exp()),
                "middle",
                theme.tick_size,
            );
        }
        canvas.add_text(
            canvas.margin.left + canvas.plot_width() / 2.0,
            height - 12.0,
            get_opt_str(opts, "xlabel", "Effect size"),
            "middle",
            theme.axis_title_size,
        );
    } else {
        canvas.draw_x_axis(
            &Scale {
                domain: display_domain,
                range: display_domain,
            },
            get_opt_str(opts, "xlabel", "Effect size"),
        );
    }
    canvas.draw_title(get_opt_str(opts, "title", "Forest Plot"));
    canvas.draw_subtitle(subtitle);
    canvas.draw_caption(caption);
    canvas.set_accessible_description(format!(
        "Forest plot of {} estimates and confidence intervals; marker area is proportional to weight and the reference is {reference}.",
        intervals.len()
    ));
    Ok(canvas.render())
}

pub(crate) fn is_forest_plot_spec(value: &Value) -> bool {
    matches!(
        value,
        Value::Record(map)
            if matches!(map.get("schema"), Some(Value::Str(schema)) if schema == crate::plot::PLOT_SPEC_SCHEMA)
                && matches!(map.get("kind"), Some(Value::Str(kind)) if kind == "forest")
    )
}

pub(crate) fn render_forest_plot_spec_value(
    value: &Value,
    render_options: &RecordMap,
) -> Result<Value> {
    let map = match value {
        Value::Record(map) if is_forest_plot_spec(value) => map,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() requires a biolang.plot.spec/v1 forest Record",
                None,
            ))
        }
    };
    let data = match map.get("data") {
        Some(Value::Table(table)) => table,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() forest specification field 'data' must be Table",
                None,
            ))
        }
    };
    for required in [
        "display_row",
        "source_row",
        "label",
        "estimate",
        "lower",
        "upper",
        "weight",
    ] {
        if data.col_index(required).is_none() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() forest data is missing '{required}'"),
                None,
            ));
        }
    }
    let column = |name: &str| data.col_index(name).unwrap();
    let options = frozen_spec_options(map, render_options, "forest")?;
    let log_scale = get_opt_str(&options, "scale", "linear") == "log";
    let mut intervals = Vec::with_capacity(data.num_rows());
    for (expected_row, row) in data.rows.iter().enumerate() {
        let number = |name: &str| -> Result<f64> {
            row[column(name)].as_float().ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("render_plot() forest field '{name}' must be numeric"),
                    None,
                )
            })
        };
        if frozen_nonnegative_integer(&row[column("display_row")], "forest", "display_row")?
            != expected_row
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() forest display_row values must be contiguous and ordered",
                None,
            ));
        }
        let interval = ForestInterval {
            source_row: frozen_nonnegative_integer(
                &row[column("source_row")],
                "forest",
                "source_row",
            )?,
            label: format!("{}", row[column("label")]),
            estimate: number("estimate")?,
            lower: number("lower")?,
            upper: number("upper")?,
            weight: number("weight")?,
        };
        if !interval.estimate.is_finite()
            || !interval.lower.is_finite()
            || !interval.upper.is_finite()
            || !interval.weight.is_finite()
            || interval.weight <= 0.0
            || interval.lower > interval.estimate
            || interval.estimate > interval.upper
            || (log_scale && interval.lower <= 0.0)
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() forest intervals must be finite, ordered, positive-weight, and positive on a log scale",
                None,
            ));
        }
        intervals.push(interval);
    }
    let format = get_opt_str(render_options, "format", "svg").to_ascii_lowercase();
    if matches!(format.as_str(), "spec" | "data") {
        return Ok(value.clone());
    }
    let svg = render_forest_svg(&intervals, &options)?;
    let title = map
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Forest Plot");
    finish_frozen_bio_plot(value, render_options, title, "forest", svg)
}

pub(super) fn builtin_forest_plot(args: Vec<Value>) -> Result<Value> {
    let table = require_table_bp(&args[0], "forest_plot")?;
    let opts = parse_options(&args);
    let intervals = forest_intervals(table, &opts)?;
    let scale = get_opt_str(&opts, "scale", "linear");
    let reference = get_opt_f64(&opts, "reference", if scale == "log" { 1.0 } else { 0.0 });
    if !reference.is_finite() || (scale == "log" && reference <= 0.0) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "forest_plot() reference must be finite and positive on a log scale",
            None,
        ));
    }
    let specification = keep_options(forest_plot_spec_value(&intervals, &opts), &opts);
    render_forest_plot_spec_value(&specification, &opts)
}

// ── 11. clustered_heatmap ───────────────────────────────────────

#[derive(Clone, Debug)]
pub(super) struct RocPoint {
    threshold: Option<f64>,
    fpr: f64,
    tpr: f64,
    tp: Option<usize>,
    fp: Option<usize>,
    tn: Option<usize>,
    fn_count: Option<usize>,
}

pub(super) fn roc_geometry(
    table: &Table,
    opts: &RecordMap,
) -> Result<(Vec<RocPoint>, f64, String, usize)> {
    let precomputed = table.col_index("fpr").is_some() && table.col_index("tpr").is_some();
    let (points, observations) = if precomputed {
        let fprs = extract_table_col(table, "fpr")?;
        let tprs = extract_table_col(table, "tpr")?;
        if fprs.is_empty() || fprs.len() != tprs.len() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "roc_curve() precomputed fpr and tpr columns must be non-empty and equal length",
                None,
            ));
        }
        let mut points = Vec::with_capacity(fprs.len());
        for (index, (&fpr, &tpr)) in fprs.iter().zip(&tprs).enumerate() {
            if !fpr.is_finite()
                || !tpr.is_finite()
                || !(0.0..=1.0).contains(&fpr)
                || !(0.0..=1.0).contains(&tpr)
                || points
                    .last()
                    .is_some_and(|previous: &RocPoint| fpr < previous.fpr || tpr < previous.tpr)
            {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "roc_curve() precomputed point {index} must be finite, within [0, 1], and monotone in fpr/tpr"
                    ),
                    None,
                ));
            }
            points.push(RocPoint {
                threshold: None,
                fpr,
                tpr,
                tp: None,
                fp: None,
                tn: None,
                fn_count: None,
            });
        }
        (points, fprs.len())
    } else {
        let scores = extract_table_col(table, get_opt_str(opts, "score", "score"))?;
        let labels = extract_table_col(table, get_opt_str(opts, "label", "label"))?;
        if scores.is_empty() || scores.len() != labels.len() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "roc_curve() score and label columns must be non-empty and equal length",
                None,
            ));
        }
        if scores.iter().any(|value| !value.is_finite())
            || labels.iter().any(|value| !value.is_finite())
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "roc_curve() scores and labels must be finite",
                None,
            ));
        }
        let positives = labels.iter().filter(|&&label| label >= 1.0).count();
        let negatives = labels.len() - positives;
        if positives == 0 || negatives == 0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "roc_curve() requires at least one positive and one negative observation",
                None,
            ));
        }
        let mut order = (0..scores.len()).collect::<Vec<_>>();
        order.sort_by(|&left, &right| scores[right].total_cmp(&scores[left]));
        let mut tp = 0usize;
        let mut fp = 0usize;
        let mut points = vec![RocPoint {
            threshold: None,
            fpr: 0.0,
            tpr: 0.0,
            tp: Some(0),
            fp: Some(0),
            tn: Some(negatives),
            fn_count: Some(positives),
        }];
        let mut index = 0usize;
        while index < order.len() {
            let threshold = scores[order[index]];
            while index < order.len() && scores[order[index]] == threshold {
                if labels[order[index]] >= 1.0 {
                    tp += 1;
                } else {
                    fp += 1;
                }
                index += 1;
            }
            points.push(RocPoint {
                threshold: Some(threshold),
                fpr: fp as f64 / negatives as f64,
                tpr: tp as f64 / positives as f64,
                tp: Some(tp),
                fp: Some(fp),
                tn: Some(negatives - fp),
                fn_count: Some(positives - tp),
            });
        }
        (points, scores.len())
    };
    let fprs = points.iter().map(|point| point.fpr).collect::<Vec<_>>();
    let tprs = points.iter().map(|point| point.tpr).collect::<Vec<_>>();
    let auc_override = opts.get("auc").and_then(Value::as_float);
    let auc = auc_override.unwrap_or_else(|| trapz_auc(&fprs, &tprs));
    if !auc.is_finite() || !(0.0..=1.0).contains(&auc) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "roc_curve() auc must be finite and within [0, 1]",
            None,
        ));
    }
    Ok((
        points,
        auc,
        if auc_override.is_some() {
            "option".into()
        } else {
            "trapezoidal".into()
        },
        observations,
    ))
}

pub(super) fn roc_plot_spec_value(
    points: &[RocPoint],
    auc: f64,
    auc_source: &str,
    observations: usize,
    opts: &RecordMap,
) -> Value {
    let rows = points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            vec![
                Value::Int(index as i64),
                point.threshold.map(Value::Float).unwrap_or(Value::Nil),
                Value::Float(point.fpr),
                Value::Float(point.tpr),
                point
                    .tp
                    .map(|value| Value::Int(value as i64))
                    .unwrap_or(Value::Nil),
                point
                    .fp
                    .map(|value| Value::Int(value as i64))
                    .unwrap_or(Value::Nil),
                point
                    .tn
                    .map(|value| Value::Int(value as i64))
                    .unwrap_or(Value::Nil),
                point
                    .fn_count
                    .map(|value| Value::Int(value as i64))
                    .unwrap_or(Value::Nil),
            ]
        })
        .collect();
    let title = get_opt_str(opts, "title", "ROC Curve");
    Value::Record(
        RecordMap::from([
            (
                "schema".into(),
                Value::Str(crate::plot::PLOT_SPEC_SCHEMA.into()),
            ),
            ("kind".into(), Value::Str("roc".into())),
            ("plot".into(), Value::Str("roc_curve".into())),
            ("title".into(), Value::Str(title.into())),
            (
                "data".into(),
                Value::Table(Table::new(
                    [
                        "point_index",
                        "threshold",
                        "fpr",
                        "tpr",
                        "tp",
                        "fp",
                        "tn",
                        "fn",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    rows,
                )),
            ),
            (
                "options".into(),
                Value::Record(
                    RecordMap::from([
                        ("title".into(), Value::Str(title.into())),
                        (
                            "subtitle".into(),
                            Value::Str(get_opt_str(opts, "subtitle", "").into()),
                        ),
                        (
                            "caption".into(),
                            Value::Str(get_opt_str(opts, "caption", "").into()),
                        ),
                        (
                            "theme".into(),
                            Value::Str(get_opt_str(opts, "theme", "").into()),
                        ),
                        (
                            "xlabel".into(),
                            Value::Str(get_opt_str(opts, "xlabel", "False positive rate").into()),
                        ),
                        (
                            "ylabel".into(),
                            Value::Str(get_opt_str(opts, "ylabel", "True positive rate").into()),
                        ),
                        ("auc".into(), Value::Float(auc)),
                        ("auc_source".into(), Value::Str(auc_source.into())),
                        (
                            "show_auc".into(),
                            Value::Bool(
                                opts.get("show_auc")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(true),
                            ),
                        ),
                        (
                            "width".into(),
                            Value::Float(get_opt_f64(opts, "width", 560.0)),
                        ),
                        (
                            "height".into(),
                            Value::Float(get_opt_f64(opts, "height", 520.0)),
                        ),
                    ])
                    .into(),
                ),
            ),
            (
                "provenance".into(),
                Value::Record(
                    RecordMap::from([
                        ("builtin".into(), Value::Str("roc_curve".into())),
                        (
                            "input".into(),
                            Value::Str(
                                if points.iter().all(|point| point.tp.is_none()) {
                                    "precomputed"
                                } else {
                                    "raw-scores"
                                }
                                .into(),
                            ),
                        ),
                        ("observations".into(), Value::Int(observations as i64)),
                        (
                            "tie_policy".into(),
                            Value::Str("simultaneous-at-distinct-score-threshold".into()),
                        ),
                        ("auc_method".into(), Value::Str(auc_source.into())),
                    ])
                    .into(),
                ),
            ),
            ("warnings".into(), Value::List(Vec::<Value>::new().into())),
        ])
        .into(),
    )
}

pub(super) fn render_roc_svg(points: &[RocPoint], opts: &RecordMap) -> Result<String> {
    if points.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() ROC specification needs at least two points",
            None,
        ));
    }
    let width = get_opt_f64(opts, "width", 560.0);
    let height = get_opt_f64(opts, "height", 520.0);
    let theme = plot_theme(opts);
    let mut canvas = SvgCanvas::with_theme(width, height, theme);
    let subtitle = get_opt_str(opts, "subtitle", "");
    let caption = get_opt_str(opts, "caption", "");
    canvas.margin.left = 62.0_f64.min(width * 0.22);
    canvas.margin.right = 22.0;
    canvas.margin.top = if subtitle.is_empty() { 58.0 } else { 76.0 };
    canvas.margin.bottom = if caption.is_empty() { 56.0 } else { 72.0 };
    let xs = Scale {
        domain: (0.0, 1.0),
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let ys = Scale {
        domain: (0.0, 1.0),
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };
    canvas.add_line(
        xs.map(0.0),
        ys.map(0.0),
        xs.map(1.0),
        ys.map(1.0),
        theme.grid_colour,
        1.2,
    );
    let mut area = vec![format!("{:.2},{:.2}", xs.map(points[0].fpr), ys.map(0.0))];
    area.extend(
        points
            .iter()
            .map(|point| format!("{:.2},{:.2}", xs.map(point.fpr), ys.map(point.tpr))),
    );
    area.push(format!(
        "{:.2},{:.2}",
        xs.map(points.last().unwrap().fpr),
        ys.map(0.0)
    ));
    canvas.elements.push(format!(
        r#"<polygon points="{}" fill="{}" opacity="0.16" />"#,
        area.join(" "),
        PALETTE[0]
    ));
    let line = points
        .iter()
        .map(|point| format!("{:.2},{:.2}", xs.map(point.fpr), ys.map(point.tpr)))
        .collect::<Vec<_>>()
        .join(" ");
    canvas.elements.push(format!(
        r#"<polyline points="{line}" fill="none" stroke="{}" stroke-width="2.2" />"#,
        PALETTE[0]
    ));
    let axis = Scale {
        domain: (0.0, 1.0),
        range: (0.0, 1.0),
    };
    canvas.draw_x_axis(&axis, get_opt_str(opts, "xlabel", "False positive rate"));
    canvas.draw_y_axis(&axis, get_opt_str(opts, "ylabel", "True positive rate"));
    let auc = get_opt_f64(opts, "auc", f64::NAN);
    if !auc.is_finite() || !(0.0..=1.0).contains(&auc) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() ROC auc must be finite and within [0, 1]",
            None,
        ));
    }
    if opts
        .get("show_auc")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        canvas.add_text(
            canvas.margin.left + canvas.plot_width() - 6.0,
            canvas.margin.top + 18.0,
            &format!("AUC = {auc:.3}"),
            "end",
            theme.axis_title_size,
        );
    }
    canvas.draw_title(get_opt_str(opts, "title", "ROC Curve"));
    canvas.draw_subtitle(subtitle);
    canvas.draw_caption(caption);
    canvas.set_accessible_description(format!(
        "Receiver operating characteristic curve with {} frozen threshold points and trapezoidal area {auc:.4}.",
        points.len()
    ));
    Ok(canvas.render())
}

pub(crate) fn is_roc_plot_spec(value: &Value) -> bool {
    matches!(
        value,
        Value::Record(map)
            if matches!(map.get("schema"), Some(Value::Str(schema)) if schema == crate::plot::PLOT_SPEC_SCHEMA)
                && matches!(map.get("kind"), Some(Value::Str(kind)) if kind == "roc")
    )
}

pub(crate) fn render_roc_plot_spec_value(
    value: &Value,
    render_options: &RecordMap,
) -> Result<Value> {
    let map = match value {
        Value::Record(map) if is_roc_plot_spec(value) => map,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() requires a biolang.plot.spec/v1 ROC Record",
                None,
            ))
        }
    };
    let data = match map.get("data") {
        Some(Value::Table(table)) => table,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() ROC specification field 'data' must be Table",
                None,
            ))
        }
    };
    for required in [
        "point_index",
        "threshold",
        "fpr",
        "tpr",
        "tp",
        "fp",
        "tn",
        "fn",
    ] {
        if data.col_index(required).is_none() {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() ROC data is missing '{required}'"),
                None,
            ));
        }
    }
    let column = |name: &str| data.col_index(name).unwrap();
    let optional_count = |row: &[Value], name: &str| -> Result<Option<usize>> {
        match &row[column(name)] {
            Value::Nil => Ok(None),
            value => frozen_nonnegative_integer(value, "ROC", name).map(Some),
        }
    };
    let mut points = Vec::with_capacity(data.num_rows());
    for (expected, row) in data.rows.iter().enumerate() {
        let number = |name: &str| -> Result<f64> {
            row[column(name)].as_float().ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("render_plot() ROC field '{name}' must be numeric"),
                    None,
                )
            })
        };
        if frozen_nonnegative_integer(&row[column("point_index")], "ROC", "point_index")?
            != expected
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() ROC point_index values must be contiguous and ordered",
                None,
            ));
        }
        let threshold = match &row[column("threshold")] {
            Value::Nil => None,
            value => Some(value.as_float().ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    "render_plot() ROC threshold must be numeric or Nil",
                    None,
                )
            })?),
        };
        let point = RocPoint {
            threshold,
            fpr: number("fpr")?,
            tpr: number("tpr")?,
            tp: optional_count(row, "tp")?,
            fp: optional_count(row, "fp")?,
            tn: optional_count(row, "tn")?,
            fn_count: optional_count(row, "fn")?,
        };
        if !point.fpr.is_finite()
            || !point.tpr.is_finite()
            || !(0.0..=1.0).contains(&point.fpr)
            || !(0.0..=1.0).contains(&point.tpr)
            || point
                .threshold
                .is_some_and(|threshold| !threshold.is_finite())
            || points.last().is_some_and(|previous: &RocPoint| {
                point.fpr < previous.fpr || point.tpr < previous.tpr
            })
        {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() ROC points must be finite, monotone, and within [0, 1]",
                None,
            ));
        }
        points.push(point);
    }
    let raw_counts = points.iter().any(|point| point.tp.is_some());
    if raw_counts {
        if points.iter().any(|point| {
            point.tp.is_none()
                || point.fp.is_none()
                || point.tn.is_none()
                || point.fn_count.is_none()
        }) {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() ROC confusion counts must be present for every raw-score point",
                None,
            ));
        }
        let positives = points[0].tp.unwrap() + points[0].fn_count.unwrap();
        let negatives = points[0].fp.unwrap() + points[0].tn.unwrap();
        if positives == 0 || negatives == 0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() ROC confusion counts require both classes",
                None,
            ));
        }
        for point in &points {
            let tp = point.tp.unwrap();
            let fp = point.fp.unwrap();
            if tp + point.fn_count.unwrap() != positives
                || fp + point.tn.unwrap() != negatives
                || (point.tpr - tp as f64 / positives as f64).abs() > 1e-10
                || (point.fpr - fp as f64 / negatives as f64).abs() > 1e-10
            {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "render_plot() ROC rates do not match their frozen confusion counts",
                    None,
                ));
            }
        }
    }
    let options = frozen_spec_options(map, render_options, "ROC")?;
    let auc = get_opt_f64(&options, "auc", f64::NAN);
    if get_opt_str(&options, "auc_source", "trapezoidal") == "trapezoidal" {
        let fprs = points.iter().map(|point| point.fpr).collect::<Vec<_>>();
        let tprs = points.iter().map(|point| point.tpr).collect::<Vec<_>>();
        if !auc.is_finite() || (auc - trapz_auc(&fprs, &tprs)).abs() > 1e-10 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() ROC auc does not match its frozen trapezoidal curve",
                None,
            ));
        }
    }
    let format = get_opt_str(render_options, "format", "svg").to_ascii_lowercase();
    if matches!(format.as_str(), "spec" | "data") {
        return Ok(value.clone());
    }
    let svg = render_roc_svg(&points, &options)?;
    let title = map
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("ROC Curve");
    finish_frozen_bio_plot(value, render_options, title, "ROC", svg)
}

pub(super) fn builtin_roc_curve(args: Vec<Value>) -> Result<Value> {
    let table = require_table_bp(&args[0], "roc_curve")?;
    let opts = parse_options(&args);
    let (points, auc, auc_source, observations) = roc_geometry(table, &opts)?;
    let specification = roc_plot_spec_value(&points, auc, &auc_source, observations, &opts);
    render_roc_plot_spec_value(&specification, &opts)
}
