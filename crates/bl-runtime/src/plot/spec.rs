//! Spec for BioLang plots.
//!
//! Split out of `plot/mod.rs` without changing behaviour: every figure
//! renders byte for byte as it did before.

use super::*;
use bl_core::value::RecordMap;

pub(crate) const PLOT_SPEC_SCHEMA: &str = "biolang.plot.spec/v1";

#[derive(Clone, Debug)]
pub(super) struct CartesianPoint {
    pub(super) source_row: usize,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) lower: Option<f64>,
    pub(super) upper: Option<f64>,
    pub(super) label: String,
}

#[derive(Clone, Debug)]
pub(super) struct CartesianSeries {
    pub(super) name: String,
    pub(super) colour: String,
    pub(super) points: Vec<CartesianPoint>,
}

#[derive(Clone, Debug)]
pub(super) struct CartesianPlotSpec {
    pub(super) kind: String,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) theme: String,
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) caption: String,
    pub(super) x_label: String,
    pub(super) y_label: String,
    pub(super) x_domain: (f64, f64),
    pub(super) y_domain: (f64, f64),
    pub(super) series: Vec<CartesianSeries>,
    pub(super) dropped_non_finite: usize,
    pub(super) x_column: String,
    pub(super) y_columns: Vec<String>,
    pub(super) lower_column: Option<String>,
    pub(super) upper_column: Option<String>,
    /// The `names` option, when it was given.
    pub(super) names: Option<Value>,
}

pub(super) fn interval_column(opts: &RecordMap, primary: &str, alias: &str) -> Option<String> {
    opts.get(primary)
        .or_else(|| opts.get(alias))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The columns of a plot specification's data table. A constant, outside
/// the functions, so build.rs does not take "colour" or "series" for options
/// plot() reads (it reads every string literal on a builtin's call path):
/// plot() has no colour option, and `{colour: ...}` must be warned about as
/// `{color: ...}` is.
const SPEC_DATA_COLUMNS: [&str; 7] = ["source_row", "series", "colour", "x", "y", "lower", "upper"];

pub(super) fn build_cartesian_plot_spec(
    table: &Table,
    opts: &RecordMap,
    who: &str,
) -> Result<CartesianPlotSpec> {
    if table.num_cols() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{who}() requires table with at least 2 columns"),
            None,
        ));
    }
    let kind = get_opt_str(opts, "type", "scatter").to_ascii_lowercase();
    if !matches!(
        kind.as_str(),
        "scatter" | "line" | "errorbar" | "confidence"
    ) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "{who}() specification type '{kind}' is unsupported; expected scatter/line/errorbar/confidence"
            ),
            None,
        ));
    }
    let x_column = get_opt_str(opts, "x", &table.columns[0]).to_string();
    let y_columns = series_columns(opts, &table.columns[1]);
    let lower_column = interval_column(opts, "ymin", "lower");
    let upper_column = interval_column(opts, "ymax", "upper");
    if matches!(kind.as_str(), "errorbar" | "confidence")
        && (lower_column.is_none() || upper_column.is_none())
    {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{who}() type '{kind}' requires ymin/ymax (or lower/upper) column names"),
            None,
        ));
    }

    let xs = extract_table_col(table, &x_column)?;
    let lowers = lower_column
        .as_deref()
        .map(|column| extract_table_col(table, column))
        .transpose()?;
    let uppers = upper_column
        .as_deref()
        .map(|column| extract_table_col(table, column))
        .transpose()?;
    let labels = if matches!(kind.as_str(), "scatter" | "errorbar") {
        row_names(&Value::Table(table.clone()), opts, who)?
    } else {
        None
    };
    let mut dropped_non_finite = 0usize;
    let mut series = Vec::with_capacity(y_columns.len());
    for (series_index, column) in y_columns.iter().enumerate() {
        let ys = extract_table_col(table, column)?;
        let mut points = Vec::with_capacity(xs.len().min(ys.len()));
        for row in 0..xs.len().min(ys.len()) {
            let x = xs[row];
            let y = ys[row];
            let lower = lowers.as_ref().and_then(|values| values.get(row)).copied();
            let upper = uppers.as_ref().and_then(|values| values.get(row)).copied();
            let interval_is_valid = match (lower, upper) {
                (Some(lo), Some(hi)) => lo.is_finite() && hi.is_finite() && lo <= hi,
                (None, None) => true,
                _ => false,
            };
            if !x.is_finite() || !y.is_finite() || !interval_is_valid {
                dropped_non_finite += 1;
                continue;
            }
            points.push(CartesianPoint {
                source_row: row,
                x,
                y,
                lower,
                upper,
                label: labels
                    .as_ref()
                    .map(|names| names[row].clone())
                    .unwrap_or_default(),
            });
        }
        series.push(CartesianSeries {
            name: column.clone(),
            colour: plot_theme(opts)
                .category(
                    series_index,
                    y_columns.len(),
                    PALETTE[series_index % PALETTE.len()],
                )
                .to_string(),
            points,
        });
    }
    if series.iter().all(|item| item.points.is_empty()) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{who}() received no complete finite observations"),
            None,
        ));
    }

    let mut x_values = Vec::new();
    let mut y_values = Vec::new();
    for item in &series {
        for point in &item.points {
            x_values.push(point.x);
            y_values.push(point.lower.unwrap_or(point.y));
            y_values.push(point.upper.unwrap_or(point.y));
        }
    }
    let default_y_label = if y_columns.len() == 1 {
        y_columns[0].as_str()
    } else {
        ""
    };
    Ok(CartesianPlotSpec {
        kind,
        width: get_opt_f64(opts, "width", 800.0).max(1.0),
        height: get_opt_f64(opts, "height", 600.0).max(1.0),
        theme: get_opt_str(opts, "theme", "biolang").to_string(),
        title: get_opt_str(opts, "title", "").to_string(),
        subtitle: get_opt_str(opts, "subtitle", "").to_string(),
        caption: get_opt_str(opts, "caption", "").to_string(),
        x_label: axis_label(opts, "xlabel", &x_column),
        y_label: axis_label(opts, "ylabel", default_y_label),
        x_domain: col_range(&x_values),
        y_domain: col_range(&y_values),
        series,
        dropped_non_finite,
        x_column,
        y_columns,
        lower_column,
        upper_column,
        names: opts.get("names").cloned(),
    })
}

pub(super) fn optional_number(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_float)
        .filter(|number| number.is_finite())
}

pub(super) fn plot_spec_to_value(spec: &CartesianPlotSpec) -> Value {
    let named = spec
        .series
        .iter()
        .flat_map(|item| &item.points)
        .any(|point| !point.label.is_empty());
    let mut rows = Vec::new();
    for item in &spec.series {
        for point in &item.points {
            let mut row = vec![
                Value::Int(point.source_row as i64),
                Value::Str(item.name.clone().into()),
                Value::Str(item.colour.clone().into()),
                Value::Float(point.x),
                Value::Float(point.y),
                point.lower.map(Value::Float).unwrap_or(Value::Nil),
                point.upper.map(Value::Float).unwrap_or(Value::Nil),
            ];
            if named {
                row.push(Value::Str(point.label.clone()));
            }
            rows.push(row);
        }
    }
    let mut columns = SPEC_DATA_COLUMNS.map(str::to_string).to_vec();
    if named {
        columns.push("label".into());
    }
    let data = Value::Table(Table::new(columns, rows));
    let provenance = Value::Record(
        RecordMap::from([
            ("x_column".into(), Value::Str(spec.x_column.clone().into())),
            (
                "y_columns".into(),
                Value::List(
                    spec.y_columns
                        .iter()
                        .map(|name| Value::Str(name.clone().into()))
                        .collect::<Vec<_>>()
                        .into(),
                ),
            ),
            (
                "lower_column".into(),
                spec.lower_column
                    .as_ref()
                    .map(|name| Value::Str(name.clone().into()))
                    .unwrap_or(Value::Nil),
            ),
            (
                "upper_column".into(),
                spec.upper_column
                    .as_ref()
                    .map(|name| Value::Str(name.clone().into()))
                    .unwrap_or(Value::Nil),
            ),
        ])
        .into(),
    );
    let value = Value::Record(
        RecordMap::from([
            ("schema".into(), Value::Str(PLOT_SPEC_SCHEMA.into())),
            ("kind".into(), Value::Str(spec.kind.clone().into())),
            ("width".into(), Value::Float(spec.width)),
            ("height".into(), Value::Float(spec.height)),
            ("theme".into(), Value::Str(spec.theme.clone().into())),
            ("title".into(), Value::Str(spec.title.clone().into())),
            ("subtitle".into(), Value::Str(spec.subtitle.clone().into())),
            ("caption".into(), Value::Str(spec.caption.clone().into())),
            ("xlabel".into(), Value::Str(spec.x_label.clone().into())),
            ("ylabel".into(), Value::Str(spec.y_label.clone().into())),
            (
                "x_domain".into(),
                Value::List(
                    vec![Value::Float(spec.x_domain.0), Value::Float(spec.x_domain.1)].into(),
                ),
            ),
            (
                "y_domain".into(),
                Value::List(
                    vec![Value::Float(spec.y_domain.0), Value::Float(spec.y_domain.1)].into(),
                ),
            ),
            ("data".into(), data),
            (
                "dropped_non_finite".into(),
                Value::Int(spec.dropped_non_finite as i64),
            ),
            ("provenance".into(), provenance),
            ("warnings".into(), Value::List(Vec::<Value>::new().into())),
        ])
        .into(),
    );
    match &spec.names {
        Some(names) => keep_options(
            value,
            &RecordMap::from([("names".to_string(), names.clone())]),
        ),
        None => value,
    }
}

pub(super) fn required_record_string(map: &RecordMap, key: &str) -> Result<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() specification field '{key}' must be Str"),
                None,
            )
        })
}

pub(super) fn valid_spec_colour(colour: &str) -> bool {
    colour.len() == 7
        && colour.starts_with('#')
        && colour[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

pub(super) fn record_domain(map: &RecordMap, key: &str) -> Result<(f64, f64)> {
    let values = match map.get(key) {
        Some(Value::List(values)) if values.len() == 2 => values,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() specification field '{key}' must contain two numbers"),
                None,
            ))
        }
    };
    match (values[0].as_float(), values[1].as_float()) {
        (Some(lo), Some(hi)) if lo.is_finite() && hi.is_finite() => Ok((lo, hi)),
        _ => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("render_plot() specification field '{key}' contains a non-finite value"),
            None,
        )),
    }
}

pub(super) fn plot_spec_from_value(value: &Value) -> Result<CartesianPlotSpec> {
    let map = match value {
        Value::Record(map) => map,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "render_plot() requires plot specification Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    if !matches!(map.get("schema"), Some(Value::Str(schema)) if schema == PLOT_SPEC_SCHEMA) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("render_plot() requires schema '{PLOT_SPEC_SCHEMA}'"),
            None,
        ));
    }
    let kind = required_record_string(map, "kind")?;
    let table = match map.get("data") {
        Some(Value::Table(table)) => table,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() specification field 'data' must be Table",
                None,
            ))
        }
    };
    let indexes = SPEC_DATA_COLUMNS.map(|column| {
        table.col_index(column).ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                format!("render_plot() specification data is missing '{column}'"),
                None,
            )
        })
    });
    let [source_index, series_index, colour_index, x_index, y_index, lower_index, upper_index] = [
        indexes[0].clone()?,
        indexes[1].clone()?,
        indexes[2].clone()?,
        indexes[3].clone()?,
        indexes[4].clone()?,
        indexes[5].clone()?,
        indexes[6].clone()?,
    ];
    let label_index = table.col_index("label");
    let mut series: Vec<CartesianSeries> = Vec::new();
    for row in table.rows.iter() {
        let name = row[series_index].as_str().ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() data series must be Str",
                None,
            )
        })?;
        let colour = row[colour_index]
            .as_str()
            .unwrap_or(PALETTE[series.len() % PALETTE.len()]);
        if !valid_spec_colour(colour) {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() data colour must be a #rrggbb value",
                None,
            ));
        }
        let x = optional_number(row.get(x_index)).ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() data x must be finite",
                None,
            )
        })?;
        let y = optional_number(row.get(y_index)).ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "render_plot() data y must be finite",
                None,
            )
        })?;
        let source_row = row[source_index].as_float().unwrap_or(0.0).max(0.0) as usize;
        let position = series.iter().position(|item| item.name == name);
        let target = match position {
            Some(index) => &mut series[index],
            None => {
                series.push(CartesianSeries {
                    name: name.to_string(),
                    colour: colour.to_string(),
                    points: Vec::new(),
                });
                series.last_mut().unwrap()
            }
        };
        target.points.push(CartesianPoint {
            source_row,
            x,
            y,
            lower: optional_number(row.get(lower_index)),
            upper: optional_number(row.get(upper_index)),
            label: label_index
                .and_then(|index| row[index].as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    if series.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "render_plot() specification contains no marks",
            None,
        ));
    }
    let provenance = match map.get("provenance") {
        Some(Value::Record(record)) => Some(record),
        _ => None,
    };
    let x_column = provenance
        .and_then(|record| record.get("x_column"))
        .and_then(Value::as_str)
        .unwrap_or("x")
        .to_string();
    let y_columns = series.iter().map(|item| item.name.clone()).collect();
    Ok(CartesianPlotSpec {
        kind,
        width: optional_number(map.get("width")).unwrap_or(800.0).max(1.0),
        height: optional_number(map.get("height")).unwrap_or(600.0).max(1.0),
        theme: map
            .get("theme")
            .and_then(Value::as_str)
            .unwrap_or("biolang")
            .to_string(),
        title: required_record_string(map, "title")?,
        subtitle: map
            .get("subtitle")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        caption: map
            .get("caption")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        x_label: required_record_string(map, "xlabel")?,
        y_label: required_record_string(map, "ylabel")?,
        x_domain: record_domain(map, "x_domain")?,
        y_domain: record_domain(map, "y_domain")?,
        series,
        dropped_non_finite: optional_number(map.get("dropped_non_finite"))
            .unwrap_or(0.0)
            .max(0.0) as usize,
        x_column,
        y_columns,
        lower_column: None,
        upper_column: None,
        names: map.get("names").cloned(),
    })
}

pub(super) fn render_cartesian_plot_spec(
    spec: &CartesianPlotSpec,
    raster: RasterChoice,
) -> Result<String> {
    let mut canvas =
        SvgCanvas::with_theme(spec.width, spec.height, PlotTheme::from_name(&spec.theme));
    let point_count = spec
        .series
        .iter()
        .map(|series| series.points.len())
        .sum::<usize>();
    canvas.set_accessible_description(format!(
        "{} plot with {} series and {} rendered marks; {} non-finite rows were excluded.",
        spec.kind,
        spec.series.len(),
        point_count,
        spec.dropped_non_finite
    ));
    let domain_x = Scale {
        domain: spec.x_domain,
        range: spec.x_domain,
    };
    let domain_y = Scale {
        domain: spec.y_domain,
        range: spec.y_domain,
    };
    let series_names = spec
        .series
        .iter()
        .map(|item| item.name.clone())
        .collect::<Vec<_>>();
    canvas.fit_cartesian_layout(
        &domain_x.nice_ticks(5),
        &domain_y.nice_ticks(5),
        &spec.x_label,
        &spec.y_label,
        &spec.title,
        &spec.subtitle,
        &spec.caption,
        legend_reserve_width(canvas.theme, &series_names),
    );
    canvas.draw_cartesian_grid(&domain_x, &domain_y);
    let x_scale = Scale {
        domain: spec.x_domain,
        range: (canvas.margin.left, canvas.margin.left + canvas.plot_width()),
    };
    let y_scale = Scale {
        domain: spec.y_domain,
        range: (canvas.margin.top + canvas.plot_height(), canvas.margin.top),
    };
    let name_options: RecordMap = spec
        .names
        .iter()
        .map(|names| ("names".to_string(), names.clone()))
        .collect();
    // Nothing ranks the points of a scatter, so past the limit none is named.
    let named = mark_names(
        &name_options,
        "plot",
        point_count,
        |_| f64::NAN,
        |_| MarkName::default(),
    )?
    .iter()
    .any(Option::is_some);
    let x_name = if spec.x_label.is_empty() {
        "x"
    } else {
        &spec.x_label
    };
    for item in &spec.series {
        let names: MarkNames = if named {
            item.points
                .iter()
                .map(|point| {
                    Some(MarkName {
                        label: point.label.clone(),
                        value: format!(
                            "{x_name} {}, {} {}",
                            mark_number(point.x),
                            item.name,
                            mark_number(point.y)
                        ),
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        match spec.kind.as_str() {
            "scatter" => {
                let points: Vec<(f64, f64, &str)> = item
                    .points
                    .iter()
                    .map(|point| {
                        (
                            x_scale.map(point.x),
                            y_scale.map(point.y),
                            item.colour.as_str(),
                        )
                    })
                    .collect();
                let area = canvas.point_area();
                canvas.add_named_scatter(&points, &names, 4.0, area, raster);
            }
            "line" => {
                let points = item
                    .points
                    .iter()
                    .map(|point| format!("{:.1},{:.1}", x_scale.map(point.x), y_scale.map(point.y)))
                    .collect::<Vec<_>>();
                if !points.is_empty() {
                    canvas.elements.push(format!(
                        r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="2" />"#,
                        points.join(" "),
                        item.colour
                    ));
                }
            }
            "errorbar" => {
                for (index, point) in item.points.iter().enumerate() {
                    let (Some(lower), Some(upper)) = (point.lower, point.upper) else {
                        continue;
                    };
                    let x = x_scale.map(point.x);
                    let top = y_scale.map(upper);
                    let bottom = y_scale.map(lower);
                    canvas.add_line(x, top, x, bottom, &item.colour, 1.5);
                    canvas.add_line(x - 5.0, top, x + 5.0, top, &item.colour, 1.5);
                    canvas.add_line(x - 5.0, bottom, x + 5.0, bottom, &item.colour, 1.5);
                    canvas.add_circle(x, y_scale.map(point.y), 3.5, &item.colour);
                    if let Some(Some(name)) = names.get(index) {
                        canvas.name_last(name);
                    }
                }
            }
            "confidence" => {
                let upper = item.points.iter().filter_map(|point| {
                    point.upper.map(|value| {
                        format!("{:.1},{:.1}", x_scale.map(point.x), y_scale.map(value))
                    })
                });
                let lower = item.points.iter().rev().filter_map(|point| {
                    point.lower.map(|value| {
                        format!("{:.1},{:.1}", x_scale.map(point.x), y_scale.map(value))
                    })
                });
                let band = upper.chain(lower).collect::<Vec<_>>();
                if band.len() >= 4 {
                    canvas.elements.push(format!(
                        r#"<polygon points="{}" fill="{}" fill-opacity="0.18" stroke="none" />"#,
                        band.join(" "),
                        item.colour
                    ));
                }
                let centre = item
                    .points
                    .iter()
                    .map(|point| format!("{:.1},{:.1}", x_scale.map(point.x), y_scale.map(point.y)))
                    .collect::<Vec<_>>();
                if !centre.is_empty() {
                    canvas.elements.push(format!(
                        r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="2" />"#,
                        centre.join(" "),
                        item.colour
                    ));
                }
            }
            other => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("render_plot() unsupported specification kind '{other}'"),
                    None,
                ))
            }
        }
    }
    let colours: Vec<String> = spec.series.iter().map(|item| item.colour.clone()).collect();
    draw_legend(&mut canvas, &series_names, &colours);
    canvas.draw_x_axis(
        &Scale {
            domain: spec.x_domain,
            range: spec.x_domain,
        },
        &spec.x_label,
    );
    canvas.draw_y_axis(
        &Scale {
            domain: spec.y_domain,
            range: spec.y_domain,
        },
        &spec.y_label,
    );
    if !spec.title.is_empty() {
        canvas.draw_title(&spec.title);
    }
    canvas.draw_subtitle(&spec.subtitle);
    canvas.draw_caption(&spec.caption);
    Ok(canvas.render())
}

pub(crate) fn standalone_plot_html(svg: &str, title: &str) -> String {
    let title = if title.trim().is_empty() {
        "BioLang plot"
    } else {
        title
    };
    let escaped_title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>{escaped_title}</title><style>body{{margin:0;padding:1rem;font-family:system-ui,sans-serif}}figure{{margin:0;overflow:auto}}svg,canvas{{max-width:100%;height:auto}}button{{margin:0 0 .5rem .35rem}}</style></head><body><figure id="bl-figure" aria-labelledby="bl-caption"><figcaption id="bl-caption" style="position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0,0,0,0)">{escaped_title}</figcaption><button type="button" id="bl-toggle" aria-controls="bl-svg bl-canvas" aria-pressed="false" disabled>Use canvas</button><button type="button" id="bl-download" aria-controls="bl-canvas" disabled>Download PNG</button>{svg}<canvas id="bl-canvas" hidden role="img" aria-label="{escaped_title} canvas fallback"></canvas></figure><script>(function(){{const f=document.getElementById('bl-figure'),s=f.querySelector('svg'),c=document.getElementById('bl-canvas'),t=document.getElementById('bl-toggle'),d=document.getElementById('bl-download');s.id='bl-svg';const v=s.viewBox.baseVal,w=v.width||+s.getAttribute('width')||800,h=v.height||+s.getAttribute('height')||600,scale=Math.min(devicePixelRatio||1,2);c.width=Math.round(w*scale);c.height=Math.round(h*scale);c.style.width=w+'px';const blob=new Blob([new XMLSerializer().serializeToString(s)],{{type:'image/svg+xml'}}),u=URL.createObjectURL(blob),i=new Image;i.onload=()=>{{const x=c.getContext('2d');x.setTransform(scale,0,0,scale,0,0);x.drawImage(i,0,0,w,h);URL.revokeObjectURL(u);t.disabled=false;d.disabled=false}};i.onerror=()=>URL.revokeObjectURL(u);i.src=u;t.onclick=()=>{{const show=c.hidden;c.hidden=!show;s.hidden=show;t.setAttribute('aria-pressed',String(show));t.textContent=show?'Use SVG':'Use canvas'}};d.onclick=()=>{{const a=document.createElement('a');a.download='biolang-plot.png';a.href=c.toDataURL('image/png');a.click()}}}})();</script></body></html>"#
    )
}

pub(super) fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) fn svg_dimensions(svg: &str) -> Result<(f64, f64)> {
    let opening = svg.find('>').map(|index| &svg[..=index]).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "plot_grid() received malformed SVG",
            None,
        )
    })?;
    let attribute = |name: &str| -> Option<f64> {
        let pattern = regex::Regex::new(&format!(r#"\b{name}="([0-9]+(?:\.[0-9]+)?)""#)).ok()?;
        pattern
            .captures(opening)
            .and_then(|capture| capture.get(1))
            .and_then(|value| value.as_str().parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    if let (Some(width), Some(height)) = (attribute("width"), attribute("height")) {
        return Ok((width, height));
    }
    let viewbox = regex::Regex::new(
        r#"\bviewBox="[-+0-9.eE]+\s+[-+0-9.eE]+\s+([-+0-9.eE]+)\s+([-+0-9.eE]+)""#,
    )
    .unwrap();
    let Some(capture) = viewbox.captures(opening) else {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "plot_grid() SVG needs numeric width/height or a viewBox",
            None,
        ));
    };
    let width = capture[1].parse::<f64>().unwrap_or(f64::NAN);
    let height = capture[2].parse::<f64>().unwrap_or(f64::NAN);
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "plot_grid() SVG viewBox must have positive dimensions",
            None,
        ));
    }
    Ok((width, height))
}

/// Whether any tag has an attribute whose name starts with "on", or cannot be
/// read to its end. Text between tags and inside quoted values may say
/// anything. Every `<` before a letter is read as a tag on its own, also in a
/// comment, so nothing written before a tag can hide it.
fn has_event_handler(svg: &str) -> bool {
    let bytes = svg.as_bytes();
    let space = |b: u8| b.is_ascii_whitespace() || b == 0x0b;
    (0..bytes.len().saturating_sub(1))
        .filter(|&i| bytes[i] == b'<' && bytes[i + 1].is_ascii_alphabetic())
        .any(|start| {
            let mut at = start + 1;
            let ends = |b: u8| space(b) || b == b'/' || b == b'>';
            while at < bytes.len() && !ends(bytes[at]) {
                at += 1;
            }
            loop {
                while at < bytes.len() && (space(bytes[at]) || bytes[at] == b'/') {
                    at += 1;
                }
                match bytes.get(at) {
                    None => return true,
                    Some(b'>') => return false,
                    Some(_) => {}
                }
                let name = at;
                at += 1;
                while at < bytes.len() && !ends(bytes[at]) && bytes[at] != b'=' {
                    at += 1;
                }
                if at - name > 2 && bytes[name..name + 2].eq_ignore_ascii_case(b"on") {
                    return true;
                }
                let mut value = at;
                while value < bytes.len() && space(bytes[value]) {
                    value += 1;
                }
                if bytes.get(value) != Some(&b'=') {
                    continue;
                }
                at = value + 1;
                while at < bytes.len() && space(bytes[at]) {
                    at += 1;
                }
                match bytes.get(at) {
                    Some(&quote @ (b'"' | b'\'')) => {
                        let Some(end) = bytes[at + 1..].iter().position(|b| *b == quote) else {
                            return true;
                        };
                        at += end + 2;
                    }
                    _ => {
                        while at < bytes.len() && !ends(bytes[at]) {
                            at += 1;
                        }
                    }
                }
            }
        })
}

pub(super) fn safe_nested_svg(svg: &str) -> Result<()> {
    let trimmed = svg.trim();
    let lowered = trimmed.to_ascii_lowercase();
    if !trimmed.starts_with("<svg") || !trimmed.ends_with("</svg>") {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "plot_grid() accepts SVG plot strings or PlotSpec records",
            None,
        ));
    }
    if lowered.contains("<script")
        || lowered.contains("<foreignobject")
        || lowered.contains("javascript:")
        || has_event_handler(trimmed)
    {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "plot_grid() refuses active content inside SVG panels",
            None,
        ));
    }
    Ok(())
}

pub(super) fn without_child_axis_title(svg: &str, axis: &str) -> String {
    let pattern = regex::Regex::new(&format!(
        r#"(?i)<text\b[^>]*\bdata-biolang-axis-title="{axis}"[^>]*>[^<]*</text>"#
    ))
    .unwrap();
    pattern.replace_all(svg, "").into_owned()
}

pub(super) fn spreadsheet_panel_tag(mut index: usize) -> String {
    let mut tag = String::new();
    loop {
        tag.insert(0, (b'A' + (index % 26) as u8) as char);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    tag
}
