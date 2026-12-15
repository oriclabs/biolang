//! Table-based, ordered statistical layers. No dataset-specific fields or geometry.
use super::*;
use bl_core::value::RecordMap;
use std::collections::BTreeSet;
use std::fmt::Write;

type Options = RecordMap;
fn err(message: impl Into<String>) -> BioLangError {
    BioLangError::runtime(
        ErrorKind::TypeError,
        format!("layered_plot(): {}", message.into()),
        None,
    )
}
fn rec(items: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Record(
        items
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect::<Options>()
            .into(),
    )
}
fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::List(items.into_iter().collect::<Vec<_>>().into())
}
fn s(value: impl Into<String>) -> Value {
    Value::Str(value.into())
}
fn num(value: f64) -> Value {
    Value::Float(value)
}
fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
}
fn number(o: &Options, k: &str, default: f64) -> Result<f64> {
    match o.get(k) {
        None => Ok(default),
        Some(v) => v
            .as_float()
            .filter(|v| v.is_finite())
            .ok_or_else(|| err(format!("'{k}' must be a finite number"))),
    }
}
fn boolean(o: &Options, k: &str, default: bool) -> Result<bool> {
    match o.get(k) {
        None => Ok(default),
        Some(Value::Bool(v)) => Ok(*v),
        _ => Err(err(format!("'{k}' must be Bool"))),
    }
}
fn string<'a>(o: &'a Options, k: &str, default: &'a str) -> Result<&'a str> {
    match o.get(k) {
        None => Ok(default),
        Some(Value::Str(v)) => Ok(v),
        _ => Err(err(format!("'{k}' must be Str"))),
    }
}
fn strings(o: &Options, k: &str) -> Result<Option<Vec<String>>> {
    match o.get(k) {
        None => Ok(None),
        Some(Value::List(v)) => v
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| err(format!("'{k}' needs a list of strings")))
            })
            .collect::<Result<Vec<_>>>()
            .map(Some),
        _ => Err(err(format!("'{k}' needs a list of strings"))),
    }
}
fn numbers(o: &Options, k: &str) -> Result<Option<Vec<f64>>> {
    match o.get(k) {
        None => Ok(None),
        Some(Value::List(v)) => v
            .iter()
            .map(|v| {
                v.as_float()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| err(format!("'{k}' needs finite numbers")))
            })
            .collect::<Result<Vec<_>>>()
            .map(Some),
        _ => Err(err(format!("'{k}' needs a list of numbers"))),
    }
}
fn column(t: &Table, name: &str) -> Result<usize> {
    t.col_index(name)
        .ok_or_else(|| err(format!("column '{name}' not found")))
}
fn optional_column(t: &Table, o: &Options, k: &str) -> Result<Option<usize>> {
    if o.contains_key(k) {
        column(t, string(o, k, "")?).map(Some)
    } else {
        Ok(None)
    }
}
fn label(v: &Value, missing: &str) -> String {
    match v {
        Value::Nil => missing.into(),
        Value::Str(v) => v.clone(),
        _ => v.to_string(),
    }
}
fn finite(v: &Value) -> Option<f64> {
    v.as_float().filter(|n| n.is_finite())
}
fn levels(t: &Table, col: usize, o: &Options, key: &str, missing: &str) -> Result<Vec<String>> {
    let observed: BTreeSet<_> = t.rows.iter().map(|r| label(&r[col], missing)).collect();
    if let Some(given) = strings(o, key)? {
        let set: BTreeSet<_> = given.iter().cloned().collect();
        if set.len() != given.len() || !observed.is_subset(&set) || given.is_empty() {
            return Err(err(format!("'{key}' must contain every observed category exactly once (extra empty categories are allowed)")));
        }
        Ok(given)
    } else {
        Ok(observed.into_iter().collect())
    }
}
fn paint(v: &str) -> Result<String> {
    // Restrict paint to names, hex and numeric rgb(a)/hsl(a), never SVG URL references.
    if v.is_empty()
        || v.len() > 100
        || !v
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "#(),.% -".contains(c))
        || v.to_ascii_lowercase().contains("url")
    {
        return Err(err("colours must be CSS colour names, hex, rgb(a), or hsl(a); URL paints are not supported"));
    }
    Ok(v.into())
}

#[derive(Clone)]
struct Mapping {
    column: usize,
    name: String,
    levels: Vec<String>,
    numeric: bool,
    domain: (f64, f64),
}
impl Mapping {
    fn new(t: &Table, o: &Options, key: &str, missing: &str, shape: bool) -> Result<Option<Self>> {
        let Some(c) = optional_column(t, o, key)? else {
            return Ok(None);
        };
        let numeric = !shape
            && t.rows
                .iter()
                .filter(|r| !matches!(r[c], Value::Nil))
                .all(|r| finite(&r[c]).is_some())
            && string(o, "color_type", "auto")? != "categorical";
        let vals: Vec<_> = t.rows.iter().filter_map(|r| finite(&r[c])).collect();
        Ok(Some(Self {
            column: c,
            name: t.columns[c].clone(),
            levels: levels(
                t,
                c,
                o,
                if shape {
                    "shape_levels"
                } else {
                    "color_levels"
                },
                missing,
            )?,
            numeric,
            domain: col_range(&vals),
        }))
    }
    fn index(&self, v: &Value, missing: &str) -> usize {
        self.levels
            .iter()
            .position(|x| x == &label(v, missing))
            .unwrap_or(0)
    }
}
struct Layer {
    geom: String,
    color: String,
    fill: String,
    color_by: Option<Mapping>,
    fill_by: Option<Mapping>,
    shape_by: Option<Mapping>,
    shape: String,
    alpha: f64,
    size: f64,
    width: f64,
    outliers: bool,
    jitter_x: f64,
    jitter_y: f64,
    seed: f64,
    id: Option<usize>,
    steps: usize,
    bandwidth: Option<f64>,
    trim: bool,
    density_scale: String,
    intercept: f64,
    slope: f64,
    line_width: f64,
}
impl Layer {
    fn new(t: &Table, global: &Options, local: &Options, missing: &str) -> Result<Self> {
        let mut o = global.clone();
        o.extend(local.clone());
        for (fixed, mapped) in [
            ("color", "color_by"),
            ("fill", "fill_by"),
            ("shape", "shape_by"),
        ] {
            if local.contains_key(fixed) && !local.contains_key(mapped) {
                o.shift_remove(mapped);
            }
        }
        let geom = string(local, "geom", "point")?.to_string();
        if !["point", "jitter", "boxplot", "violin", "abline"].contains(&geom.as_str()) {
            return Err(err(format!("unsupported geom '{geom}'")));
        }
        // A straight line y = intercept + slope * x on the scales as drawn,
        // so on log axes, as ggplot's geom_abline: one fixed colour, no data.
        if geom == "abline"
            && ["color_by", "fill_by", "shape_by"]
                .iter()
                .any(|k| local.contains_key(*k))
        {
            return Err(err(
                "an abline layer takes a fixed color, not color_by, fill_by or shape_by",
            ));
        }
        let alpha = number(&o, "alpha", 1.)?;
        let size = number(&o, "size", 2.7)?;
        let width = number(&o, "width", if geom == "violin" { 0.9 } else { 0.75 })?;
        // Canvas width is global; geometry width is deliberately layer-local.
        let width = if local.contains_key("width") {
            width
        } else if geom == "violin" {
            0.9
        } else {
            0.75
        };
        let jx = number(&o, "jitter_width", 0.4)?;
        let jy = number(&o, "jitter_height", 0.)?;
        let steps = number(&o, "density_points", 512.)?;
        let bandwidth = if o.contains_key("bandwidth") {
            Some(number(&o, "bandwidth", 1.)?)
        } else {
            None
        };
        if !(0. ..=1.).contains(&alpha)
            || size <= 0.
            || width <= 0.
            || jx < 0.
            || jy < 0.
            || !(2. ..=4096.).contains(&steps)
            || steps.fract() != 0.
            || bandwidth.is_some_and(|v| v <= 0.)
        {
            return Err(err(
                "invalid alpha, size, layer width, jitter, density_points (2..4096), or bandwidth",
            ));
        }
        let shape = string(&o, "shape", "circle")?.to_owned();
        if !["circle", "triangle", "square"].contains(&shape.as_str()) {
            return Err(err("shape must be circle, triangle, or square"));
        }
        let density_scale = string(&o, "density_scale", "area")?.to_owned();
        if !["area", "width"].contains(&density_scale.as_str()) {
            return Err(err("density_scale must be area or width"));
        }
        let dark = string(&o, "theme", "grey")? == "dark";
        let (intercept, slope) = (number(local, "intercept", 0.)?, number(local, "slope", 1.)?);
        if !intercept.is_finite() || !slope.is_finite() {
            return Err(err("intercept and slope must be finite"));
        }
        let line_width = number(local, "linewidth", 1.)?;
        if !(line_width > 0.) {
            return Err(err("linewidth must be positive"));
        }
        let abline = geom == "abline";
        Ok(Self {
            intercept,
            slope,
            line_width,
            color_by: if abline {
                None
            } else {
                Mapping::new(t, &o, "color_by", missing, false)?
            },
            fill_by: if abline {
                None
            } else {
                Mapping::new(t, &o, "fill_by", missing, false)?
            },
            shape_by: if abline {
                None
            } else {
                Mapping::new(t, &o, "shape_by", missing, true)?
            },
            geom,
            color: paint(string(&o, "color", if dark { "#e6e8eb" } else { "black" })?)?,
            fill: paint(string(&o, "fill", if dark { "#262a32" } else { "white" })?)?,
            shape,
            alpha,
            size,
            width,
            outliers: boolean(&o, "outliers", true)?,
            jitter_x: jx,
            jitter_y: jy,
            seed: number(&o, "seed", 0.)?,
            id: optional_column(t, &o, "jitter_id")?,
            steps: steps as usize,
            bandwidth,
            trim: boolean(&o, "trim", true)?,
            density_scale,
        })
    }
}
struct Point {
    row: usize,
    x: f64,
    y: f64,
}
struct Group {
    name: String,
    x: f64,
    row: usize,
    b: BoxGeometry,
    bandwidth: f64,
    density: Vec<(f64, f64)>,
}
struct Geometry {
    points: Vec<Point>,
    groups: Vec<Group>,
    dropped: usize,
}
struct Panel {
    name: String,
    layers: Vec<Geometry>,
}
struct Chart<'a> {
    table: &'a Table,
    o: Options,
    layers: Vec<Layer>,
    panels: Vec<Panel>,
    categories: Vec<String>,
    x_name: String,
    y_name: String,
    x_log: bool,
    y_log: bool,
    xd: (f64, f64),
    yd: (f64, f64),
    missing: String,
    palette: Vec<String>,
    shapes: Vec<String>,
    facet: bool,
    columns: usize,
    /// The name of each row of the table, when the marks are few enough.
    names: Option<Vec<MarkName>>,
}

fn domain(t: &Table, col: usize, o: &Options, key: &str, log: bool) -> Result<(f64, f64)> {
    let transform = |v: f64| if log { v.log10() } else { v };
    let mut d = if let Some(v) = numbers(o, key)? {
        if v.len() != 2 || v[0] >= v[1] || (log && v[0] <= 0.) {
            return Err(err(format!(
                "'{key}' requires two increasing {}limits",
                if log { "positive " } else { "" }
            )));
        }
        let (lo, hi) = (transform(v[0]), transform(v[1]));
        // Given limits are kept exact, unless expand is given: then they
        // widen as ggplot widens a scale with limits.
        if o.contains_key("expand") {
            let expansion = number(o, "expand", 0.05)?;
            if expansion < 0. {
                return Err(err("expand must be nonnegative"));
            }
            let pad = (hi - lo) * expansion;
            (lo - pad, hi + pad)
        } else {
            (lo, hi)
        }
    } else {
        let vals: Vec<_> = t
            .rows
            .iter()
            .filter_map(|r| finite(&r[col]))
            .filter(|v| !log || *v > 0.)
            .map(transform)
            .collect();
        let (mut lo, mut hi) = col_range(&vals);
        if lo == hi {
            let pad = lo.abs().max(1.) * 0.5;
            lo -= pad;
            hi += pad;
        }
        let expansion = number(o, "expand", 0.05)?;
        if expansion < 0. {
            return Err(err("expand must be nonnegative"));
        }
        let pad = (hi - lo) * expansion;
        (lo - pad, hi + pad)
    };
    if !d.0.is_finite() || !d.1.is_finite() || !(d.1 - d.0).is_finite() {
        return Err(err("axis range is too large"));
    }
    if d.0 == d.1 {
        d.1 += 1.;
    }
    Ok(d)
}
fn jitter(id: f64, salt: f64, amount: f64) -> f64 {
    let v = (id * 12.9898 + salt * 78.233).sin() * 43758.5453;
    (v - v.floor()) * 2. * amount - amount
}
impl<'a> Chart<'a> {
    fn new(t: &'a Table, o: Options) -> Result<Self> {
        let missing = string(&o, "missing_label", "NA")?.to_owned();
        let x_name = string(&o, "x", "")?.to_owned();
        let y_name = string(&o, "y", "")?.to_owned();
        let axes = !x_name.is_empty() || !y_name.is_empty();
        if axes && (x_name.is_empty() || y_name.is_empty()) {
            return Err(err("supply both x and y mappings"));
        }
        let xc = if axes { column(t, &x_name)? } else { 0 };
        let yc = if axes { column(t, &y_name)? } else { 0 };
        let x_type = string(&o, "x_type", "auto")?;
        if !["auto", "categorical", "continuous"].contains(&x_type) {
            return Err(err("x_type must be auto, categorical, or continuous"));
        }
        let categorical = axes
            && (x_type == "categorical"
                || (x_type == "auto"
                    && t.rows
                        .iter()
                        .any(|r| !matches!(r[xc], Value::Nil) && finite(&r[xc]).is_none())));
        let categories = if categorical {
            levels(t, xc, &o, "x_levels", &missing)?
        } else {
            vec![]
        };
        let x_scale = string(&o, "x_scale", "linear")?;
        if !["linear", "log10"].contains(&x_scale) || (categorical && x_scale != "linear") {
            return Err(err("x_scale must be linear, or log10 with numeric x"));
        }
        let x_log = x_scale == "log10";
        let xd = if categorical {
            (-0.6, categories.len() as f64 - 0.4)
        } else if axes {
            domain(t, xc, &o, "x_limits", x_log)?
        } else {
            (0., 1.)
        };
        let y_scale = string(&o, "y_scale", "linear")?;
        if !["linear", "log10"].contains(&y_scale) {
            return Err(err("y_scale must be linear or log10"));
        }
        let y_log = y_scale == "log10";
        let yd = if axes {
            domain(t, yc, &o, "y_limits", y_log)?
        } else {
            (0., 1.)
        };
        // Values beyond the limits are cut off, or with "squish" drawn at the
        // edge, as ggplot's scales::squish and DESeq2's plotMA do.
        let squish = match string(&o, "oob", "clip")? {
            "clip" => false,
            "squish" => true,
            _ => return Err(err("oob must be clip or squish")),
        };
        let local = match o.get("layers") {
            Some(Value::List(l)) => l
                .iter()
                .map(|v| match v {
                    Value::Record(m) => Ok(m.as_ref().clone()),
                    _ => Err(err("each layer must be a Record")),
                })
                .collect::<Result<Vec<_>>>()?,
            None => {
                if axes {
                    vec![Options::new()]
                } else {
                    vec![]
                }
            }
            _ => return Err(err("layers must be a List")),
        };
        if !axes && !local.is_empty() {
            return Err(err("layers require x and y mappings"));
        }
        let layers = local
            .iter()
            .map(|l| Layer::new(t, &o, l, &missing))
            .collect::<Result<Vec<_>>>()?;
        if y_log
            && layers
                .iter()
                .any(|l| ["boxplot", "violin"].contains(&l.geom.as_str()))
        {
            return Err(err("y_scale log10 draws point and jitter layers only"));
        }
        if !categorical
            && layers
                .iter()
                .any(|l| ["boxplot", "violin"].contains(&l.geom.as_str()))
        {
            return Err(err("boxplot and violin layers require categorical x (set x_type for numeric group codes)"));
        }
        let fc = optional_column(t, &o, "facet_by")?;
        let facet_levels = if let Some(c) = fc {
            levels(t, c, &o, "facet_levels", &missing)?
        } else {
            vec!["all".into()]
        };
        let columns = number(&o, "facet_columns", 1.)?;
        if columns < 1. || columns > 100. || columns.fract() != 0. {
            return Err(err("facet_columns must be an integer from 1 to 100"));
        }
        let columns = (columns as usize).min(facet_levels.len().max(1));
        let mut panels = vec![];
        for name in facet_levels {
            let rows: Vec<_> = t
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| fc.is_none_or(|c| label(&r[c], &missing) == name))
                .collect();
            let mut geometries = vec![];
            for layer in &layers {
                let mut g = Geometry {
                    points: vec![],
                    groups: vec![],
                    dropped: 0,
                };
                let mut groups: Vec<Vec<(usize, f64)>> = vec![vec![]; categories.len()];
                for &(i, r) in rows.iter().filter(|_| layer.geom != "abline") {
                    let x = if categorical {
                        categories
                            .iter()
                            .position(|v| v == &label(&r[xc], &missing))
                            .map(|v| v as f64)
                    } else {
                        finite(&r[xc]).filter(|v| !x_log || *v > 0.).map(|v| {
                            if x_log {
                                v.log10()
                            } else {
                                v
                            }
                        })
                    };
                    let y = finite(&r[yc]).filter(|v| !y_log || *v > 0.).map(|v| {
                        if y_log {
                            v.log10()
                        } else {
                            v
                        }
                    });
                    if let (Some(mut x), Some(mut y)) = (x, y) {
                        if ["boxplot", "violin"].contains(&layer.geom.as_str()) {
                            groups[x as usize].push((i, y));
                        } else {
                            if squish {
                                y = y.clamp(yd.0, yd.1);
                                if !categorical {
                                    x = x.clamp(xd.0, xd.1);
                                }
                            }
                            if layer.geom == "jitter" {
                                let id = if let Some(c) = layer.id {
                                    finite(&r[c]).ok_or_else(|| {
                                        err("jitter_id must be finite for every drawn observation")
                                    })?
                                } else {
                                    i as f64 + 1.
                                };
                                x += jitter(id, 17. + layer.seed, layer.jitter_x);
                                y += jitter(id, 53. + layer.seed, layer.jitter_y);
                            }
                            g.points.push(Point { row: i, x, y });
                        }
                    } else {
                        g.dropped += 1;
                    }
                }
                for (i, values) in groups.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
                    let row = values[0].0;
                    // A summary cannot honestly have several mapped colours within one x/facet group.
                    for mapping in [&layer.color_by, &layer.fill_by].into_iter().flatten() {
                        if values.iter().any(|(j, _)| {
                            label(&t.rows[*j][mapping.column], &missing)
                                != label(&t.rows[row][mapping.column], &missing)
                        }) {
                            return Err(err(format!("{} mapping '{}' varies within group '{}'; use x or facet_by to define those groups",layer.geom,mapping.name,categories[i])));
                        }
                    }
                    let ys: Vec<_> = values.iter().map(|(_, v)| *v).collect();
                    let b = box_geometry(&categories[i], &ys, "type7", 1.5);
                    let bandwidth = if layer.geom == "violin" {
                        layer.bandwidth.unwrap_or_else(|| silverman_bandwidth(&ys))
                    } else {
                        0.
                    };
                    let density = if layer.geom == "violin" {
                        let (lo, hi) = col_range(&ys);
                        let pad = if layer.trim { 0. } else { 3. * bandwidth };
                        gaussian_kde_between(&ys, bandwidth, layer.steps, lo - pad, hi + pad)
                    } else {
                        vec![]
                    };
                    g.groups.push(Group {
                        name: categories[i].clone(),
                        x: i as f64,
                        row,
                        b,
                        bandwidth,
                        density,
                    });
                }
                geometries.push(g);
            }
            panels.push(Panel {
                name,
                layers: geometries,
            });
        }
        let n = layers
            .iter()
            .flat_map(|l| [&l.color_by, &l.fill_by])
            .flatten()
            .filter(|m| !m.numeric)
            .map(|m| m.levels.len())
            .max()
            .unwrap_or(1);
        let named = match o.get("palette") {
            Some(Value::Str(name)) => Some(NamedPalette::from_name(name).ok_or_else(|| {
                err(format!(
                    "unknown palette \"{name}\"; give a List of colours, or one of {}",
                    NamedPalette::NAMES.join(", ")
                ))
            })?),
            _ => None,
        };
        let palette = if let Some(named) = named {
            PlotTheme {
                palette: Some(named),
                ..PlotTheme::from_name(string(&o, "theme", "grey")?)
            }
            .group_colours(n)
        } else if let Some(v) = strings(&o, "palette")? {
            if v.is_empty() {
                return Err(err("palette cannot be empty"));
            }
            v.into_iter()
                .map(|v| paint(&v))
                .collect::<Result<Vec<_>>>()?
        } else {
            hue_palette(n)
        };
        if palette.len() < n {
            return Err(err(format!("palette needs at least {n} colours")));
        }
        let shapes = strings(&o, "shapes")?
            .unwrap_or_else(|| vec!["circle".into(), "triangle".into(), "square".into()]);
        if shapes.is_empty()
            || shapes
                .iter()
                .any(|v| !["circle", "triangle", "square"].contains(&v.as_str()))
        {
            return Err(err("shapes must contain circle, triangle, or square"));
        }
        if layers
            .iter()
            .filter_map(|l| l.shape_by.as_ref())
            .any(|m| m.levels.len() > shapes.len())
        {
            return Err(err(
                "shape mapping has more categories than supplied shapes",
            ));
        }
        let marks = panels
            .iter()
            .flat_map(|panel| panel.layers.iter().zip(&layers))
            .map(|(geometry, layer)| {
                let outliers = if layer.outliers {
                    geometry.groups.iter().map(|g| g.b.outliers.len()).sum()
                } else {
                    0
                };
                geometry.points.len() + outliers
            })
            .sum();
        // Nothing ranks the points, so past the limit none is named.
        let named = mark_names(
            &o,
            "layered_plot",
            marks,
            |_| f64::NAN,
            |_| MarkName::default(),
        )?;
        let names = if axes && named.iter().any(Option::is_some) {
            let labels = row_names(&Value::Table(t.clone()), &o, "layered_plot")?;
            let shown = |v: &Value| finite(v).map_or_else(|| label(v, &missing), mark_number);
            let mut shown_columns = vec![xc, yc];
            for mapping in layers
                .iter()
                .flat_map(|l| [&l.color_by, &l.fill_by, &l.shape_by])
                .flatten()
            {
                if !shown_columns.contains(&mapping.column) {
                    shown_columns.push(mapping.column);
                }
            }
            let name = |row: usize| MarkName {
                label: labels
                    .as_ref()
                    .map(|names| names[row].clone())
                    .unwrap_or_default(),
                value: shown_columns
                    .iter()
                    .map(|&c| format!("{} {}", t.columns[c], shown(&t.rows[row][c])))
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            Some((0..t.rows.len()).map(name).collect())
        } else {
            None
        };
        Ok(Self {
            names,
            table: t,
            o,
            layers,
            panels,
            categories,
            x_name,
            y_name,
            x_log,
            y_log,
            xd,
            yd,
            missing,
            palette,
            shapes,
            facet: fc.is_some(),
            columns,
        })
    }
    fn color(&self, m: &Option<Mapping>, fixed: &str, row: usize) -> String {
        if let Some(m) = m {
            let v = &self.table.rows[row][m.column];
            if m.numeric {
                if let Some(v) = finite(v) {
                    return blue(if m.domain.0 == m.domain.1 {
                        0.5
                    } else {
                        (v - m.domain.0) / (m.domain.1 - m.domain.0)
                    });
                }
                return "#7F7F7F".into();
            }
            return self.palette[m.index(v, &self.missing) % self.palette.len()].clone();
        }
        fixed.into()
    }
    /// Name the mark written to `out` from `start` on, after its row.
    fn name_mark(&self, out: &mut String, start: usize, row: usize) {
        if let Some(names) = &self.names {
            let mark = out.split_off(start);
            out.push_str(&named_element(&mark, &names[row]));
        }
    }
    fn shape<'b>(&'b self, l: &'b Layer, row: usize) -> &'b str {
        if let Some(m) = &l.shape_by {
            &self.shapes
                [m.index(&self.table.rows[row][m.column], &self.missing) % self.shapes.len()]
        } else {
            &l.shape
        }
    }
    fn data(&self) -> Value {
        rec([
            (
                "panels",
                list(self.panels.iter().map(|p| {
                    rec([
                        ("name", s(&p.name)),
                        (
                            "layers",
                            list(p.layers.iter().zip(&self.layers).map(|(g, l)| {
                                rec([
                                    ("geom", s(&l.geom)),
                                    ("dropped", Value::Int(g.dropped as i64)),
                                    (
                                        "points",
                                        list(g.points.iter().map(|p| {
                                            rec([
                                                ("source_row", Value::Int(p.row as i64)),
                                                ("x", num(p.x)),
                                                ("y", num(p.y)),
                                            ])
                                        })),
                                    ),
                                    (
                                        "groups",
                                        list(g.groups.iter().map(|g| {
                                            rec([
                                                ("name", s(&g.name)),
                                                ("n", Value::Int(g.b.n as i64)),
                                                ("q1", num(g.b.q1)),
                                                ("median", num(g.b.median)),
                                                ("q3", num(g.b.q3)),
                                                ("whisker_low", num(g.b.whisker_low)),
                                                ("whisker_high", num(g.b.whisker_high)),
                                                ("bandwidth", num(g.bandwidth)),
                                                (
                                                    "data",
                                                    Value::Table(Table::new(
                                                        vec!["x".into(), "density".into()],
                                                        g.density
                                                            .iter()
                                                            .map(|(x, y)| vec![num(*x), num(*y)])
                                                            .collect(),
                                                    )),
                                                ),
                                            ])
                                        })),
                                    ),
                                ])
                            })),
                        ),
                    ])
                })),
            ),
            ("x_domain", list([num(self.xd.0), num(self.xd.1)])),
            ("y_domain", list([num(self.yd.0), num(self.yd.1)])),
        ])
    }
}

// ggplot's default continuous blue endpoints, interpolated in CIELAB (D65).
fn blue(t: f64) -> String {
    let a = [16.85077989331409, -0.297163310111731, -17.890013410791372];
    let b = [69.56512588101096, -5.90958115993967, -42.782465724783215];
    let lab: Vec<_> = (0..3)
        .map(|i| a[i] + t.clamp(0., 1.) * (b[i] - a[i]))
        .collect();
    let fy = (lab[0] + 16.) / 116.;
    let f = [fy + lab[1] / 500., fy, fy - lab[2] / 200.];
    let xyz: Vec<_> = f
        .iter()
        .map(|&v| {
            if v > 6. / 29. {
                v * v * v
            } else {
                3. * (6. / 29.) * (6. / 29.) * (v - 4. / 29.)
            }
        })
        .collect();
    let (x, y, z) = (xyz[0] * 0.95047, xyz[1], xyz[2] * 1.08883);
    let rgb = [
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.969266 * x + 1.8760108 * y + 0.041556 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    ];
    let rgb: Vec<_> = rgb
        .iter()
        .map(|&v| {
            (255.
                * if v <= 0.0031308 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                })
            .round()
            .clamp(0., 255.) as u8
        })
        .collect();
    format!("rgb({},{},{})", rgb[0], rgb[1], rgb[2])
}
fn text(out: &mut String, x: f64, y: f64, label: &str, size: f64, anchor: &str, bold: bool) {
    let _=write!(out,"<text x='{x}' y='{y}' text-anchor='{anchor}' font-size='{size}' font-weight='{}'>{}</text>",if bold {"bold"} else {"normal"},xml(label));
}
fn line(out: &mut String, x: f64, y: f64, x2: f64, y2: f64, color: &str, width: f64) {
    let _ = write!(
        out,
        "<line x1='{x}' y1='{y}' x2='{x2}' y2='{y2}' stroke='{}' stroke-width='{width}'/>",
        xml(color)
    );
}
fn rect(out: &mut String, x: f64, y: f64, w: f64, h: f64, fill: &str, stroke: &str) {
    let _ = write!(
        out,
        "<rect x='{x}' y='{y}' width='{w}' height='{h}' fill='{}' stroke='{}'/>",
        xml(fill),
        xml(stroke)
    );
}
fn point(out: &mut String, x: f64, y: f64, color: &str, alpha: f64, shape: &str, size: f64) {
    let color = xml(color);
    match shape {
        "square" => {
            let _ = write!(
                out,
                "<rect x='{}' y='{}' width='{}' height='{}' fill='{color}' opacity='{alpha}'/>",
                x - size,
                y - size,
                size * 2.,
                size * 2.
            );
        }
        "triangle" => {
            let a = size * 3.2 / 2.7;
            let b = size * 5.5 / 2.7;
            let _ = write!(
                out,
                "<path d='M {x} {} l {a} {b} h {} z' fill='{color}' opacity='{alpha}'/>",
                y - a,
                -a * 2.
            );
        }
        _ => {
            let _ = write!(
                out,
                "<circle cx='{x}' cy='{y}' r='{size}' fill='{color}' opacity='{alpha}'/>"
            );
        }
    }
}
fn ticks(o: &Options, key: &str, d: (f64, f64), log: bool) -> Result<Vec<f64>> {
    if let Some(v) = numbers(o, key)? {
        if log && v.iter().any(|v| *v <= 0.) {
            return Err(err("logarithmic breaks must be positive"));
        }
        return Ok(v);
    }
    let nice = Scale {
        domain: d,
        range: (0., 1.),
    }
    .nice_ticks(5);
    if !log {
        return Ok(nice);
    }
    // On a log axis, whole powers of ten where the axis spans two or more:
    // every one, or every second or third when there are many, keeping 1.
    let powers: Vec<i32> = (d.0.ceil() as i32..=d.1.floor() as i32).collect();
    let exponents: Vec<f64> = if powers.len() >= 2 {
        let step = powers.len().div_ceil(6).max(1) as i32;
        powers
            .into_iter()
            .filter(|e| e.rem_euclid(step) == 0)
            .map(f64::from)
            .collect()
    } else {
        nice
    };
    // A whole power of ten parsed from its text is exact, as 10^-2 by powf is not.
    let power = |v: f64| {
        if v.fract() == 0. {
            format!("1e{}", v as i32)
                .parse()
                .unwrap_or_else(|_| 10f64.powf(v))
        } else {
            10f64.powf(v)
        }
    };
    Ok(exponents.into_iter().map(power).collect())
}

/// Whether the ticks of a log axis are written as powers, 1e-8: when any is
/// very small or large, all are, so that 0.01 and 1e-8 do not stand together.
fn powers_form(ticks: &[f64], log: bool) -> bool {
    log && ticks
        .iter()
        .any(|v| *v != 0. && !(1e-3..1e6).contains(&v.abs()))
}

/// A tick's text; with `powers`, a power of ten other than 1 is written as 1e-8.
fn tick_label(v: f64, powers: bool) -> String {
    if powers && v != 1. && v > 0. {
        let exponent = v.log10();
        if (exponent - exponent.round()).abs() < 1e-9 {
            return format!("1e{}", exponent.round() as i32);
        }
        return format!("{v:e}");
    }
    v.to_string()
}
fn wrap(value: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![value.into()];
    }
    let mut lines = vec![];
    let mut current = String::new();
    for word in value.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > width {
            lines.push(current);
            current = String::new();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    lines.push(current);
    lines
}
impl Chart<'_> {
    fn svg(&self) -> Result<String> {
        let o = &self.o;
        let w = number(o, "width", 700.)?;
        let h = number(o, "height", 700.)?;
        let axis_size = number(o, "axis_size", 15.)?;
        let title_size = number(o, "title_size", 18.3333)?;
        let title = string(o, "title", "")?;
        let subtitle = string(o, "subtitle", "")?;
        let wrap_width = number(o, "label_wrap", 0.)?;
        let gap = number(o, "facet_gap", 31.)?;
        let strip = number(o, "strip_height", 24.)?;
        if w < 100.
            || h < 100.
            || w > 16384.
            || h > 16384.
            || axis_size <= 0.
            || title_size <= 0.
            || wrap_width < 0.
            || gap < 0.
            || strip < 0.
        {
            return Err(err("invalid canvas, font, wrapping, or facet dimensions"));
        }
        let theme = string(o, "theme", "grey")?;
        let (page, ink, bg, grid, edge, strip_fill) = match theme {
            "grey" => (
                "white", "#222222", "#EBEBEB", "#FFFFFF", "#333333", "#D9D9D9",
            ),
            "bw" => ("white", "#222222", "white", "#EBEBEB", "#333333", "#D9D9D9"),
            "dark" => (
                "#1b1e24", "#e6e8eb", "#262a32", "#3a3f49", "#b4b9c2", "#3a3f49",
            ),
            _ => return Err(err("theme must be grey, bw, or dark")),
        };
        let mut legends: Vec<(&Mapping, &str)> = vec![];
        for l in &self.layers {
            for (m, kind) in [
                (&l.color_by, "color"),
                (&l.fill_by, "fill"),
                (&l.shape_by, "shape"),
            ] {
                if let Some(m) = m {
                    if !legends.iter().any(|(other, k)| {
                        other.name == m.name && (*k == kind || (*k != "shape" && kind != "shape"))
                    }) {
                        legends.push((m, kind));
                    }
                }
            }
        }
        if !boolean(o, "legend", true)? {
            legends.clear();
        }
        let legend_width = number(
            o,
            "legend_width",
            if legends.is_empty() {
                0.
            } else {
                legends
                    .iter()
                    .map(|(m, _)| {
                        m.levels.iter().map(|v| v.len()).max().unwrap_or(5).min(30) as f64 * 6.5
                            + 55.
                    })
                    .fold(90., f64::max)
            },
        )?;
        let margin = match o.get("margin") {
            None => Options::new(),
            Some(Value::Record(v)) => v.as_ref().clone(),
            _ => return Err(err("margin must be {left, right, top, bottom}")),
        };
        let left = number(&margin, "left", if axis_size > 15. { 51.3333 } else { 47. })?;
        let right = w - number(&margin, "right", 7. + legend_width)?;
        let top = number(
            &margin,
            "top",
            if title.is_empty() {
                7.
            } else if subtitle.is_empty() {
                32.
            } else {
                68.
            },
        )? + if self.facet { strip } else { 0. };
        let bottom = h - number(
            &margin,
            "bottom",
            if wrap_width > 0. {
                83.
            } else if axis_size > 15. {
                50.
            } else {
                45.
            },
        )?;
        let rows = self.panels.len().div_ceil(self.columns).max(1);
        let pw = (right - left - gap * (self.columns - 1) as f64) / self.columns as f64;
        let ph = (bottom - top - gap * (rows - 1) as f64) / rows as f64;
        if left < 0. || top < 0. || right > w || bottom > h || pw <= 0. || ph <= 0. {
            return Err(err("margins/facet gaps leave no plotting area"));
        }
        let mut out=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" role='img' aria-label='{}'><g font-family='Arial, sans-serif' fill='{ink}'>",xml(if title.is_empty() {"Layered statistical plot"} else {title}));
        rect(&mut out, 0., 0., w, h, page, "none");
        if self.x_name.is_empty() {
            rect(&mut out, 7., 7., w - 14., h - 14., bg, "none");
            out.push_str("</g></svg>");
            return Ok(out);
        }
        let yt = ticks(o, "y_breaks", self.yd, self.y_log)?;
        let y_powers = powers_form(&yt, self.y_log);
        let xt = if self.categories.is_empty() {
            ticks(o, "x_breaks", self.xd, self.x_log)?
        } else {
            vec![]
        };
        let x_powers = powers_form(&xt, self.x_log);
        let ym = numbers(o, "y_minor_breaks")?.unwrap_or_default();
        let xm = numbers(o, "x_minor_breaks")?.unwrap_or_default();
        if (self.x_log && xm.iter().any(|v| *v <= 0.))
            || (self.y_log && ym.iter().any(|v| *v <= 0.))
        {
            return Err(err("logarithmic minor breaks must be positive"));
        }
        let vertical = boolean(o, "vertical_grid", true)?;
        let horizontal = boolean(o, "horizontal_grid", true)?;
        for (pi, panel) in self.panels.iter().enumerate() {
            let pl = left + (pi % self.columns) as f64 * (pw + gap);
            let pt = top + (pi / self.columns) as f64 * (ph + gap);
            let pb = pt + ph;
            let pr = pl + pw;
            let sx = |x: f64| pl + (x - self.xd.0) / (self.xd.1 - self.xd.0) * pw;
            let sy = |y: f64| pb - (y - self.yd.0) / (self.yd.1 - self.yd.0) * ph;
            rect(&mut out, pl, pt, pw, ph, bg, "none");
            for y in &yt {
                let v = if self.y_log { y.log10() } else { *y };
                if v < self.yd.0 || v > self.yd.1 {
                    continue;
                }
                if horizontal {
                    line(&mut out, pl, sy(v), pr, sy(v), grid, 1.);
                }
                text(
                    &mut out,
                    pl - 7.,
                    sy(v) + 4.,
                    &tick_label(*y, y_powers),
                    12.,
                    "end",
                    false,
                );
                line(&mut out, pl - 4., sy(v), pl, sy(v), edge, 1.);
            }
            if horizontal {
                for y in &ym {
                    let v = if self.y_log { y.log10() } else { *y };
                    if v >= self.yd.0 && v <= self.yd.1 {
                        line(&mut out, pl, sy(v), pr, sy(v), grid, 0.5);
                    }
                }
            }
            let bottom_panel = pi + self.columns >= self.panels.len();
            for x in &xt {
                let v = if self.x_log { x.log10() } else { *x };
                if v < self.xd.0 || v > self.xd.1 {
                    continue;
                }
                if vertical {
                    line(&mut out, sx(v), pt, sx(v), pb, grid, 1.);
                }
                if bottom_panel {
                    text(
                        &mut out,
                        sx(v),
                        pb + 16.,
                        &tick_label(*x, x_powers),
                        12.,
                        "middle",
                        false,
                    );
                    line(&mut out, sx(v), pb, sx(v), pb + 4., edge, 1.);
                }
            }
            if vertical {
                for x in &xm {
                    let v = if self.x_log { x.log10() } else { *x };
                    if v >= self.xd.0 && v <= self.xd.1 {
                        line(&mut out, sx(v), pt, sx(v), pb, grid, 0.5);
                    }
                }
            }
            for (i, label) in self.categories.iter().enumerate() {
                if vertical {
                    line(&mut out, sx(i as f64), pt, sx(i as f64), pb, grid, 1.);
                }
                if bottom_panel {
                    line(&mut out, sx(i as f64), pb, sx(i as f64), pb + 4., edge, 1.);
                    for (j, label) in wrap(label, wrap_width as usize).iter().enumerate() {
                        text(
                            &mut out,
                            sx(i as f64),
                            pb + 16. + j as f64 * 14.,
                            label,
                            12.,
                            "middle",
                            false,
                        );
                    }
                }
            }
            // Nested SVG clips geometry to the panel without document-global clip IDs.
            let _=write!(out,"<svg x='{pl}' y='{pt}' width='{pw}' height='{ph}' viewBox='{pl} {pt} {pw} {ph}' overflow='hidden'>");
            for (geometry, layer) in panel.layers.iter().zip(&self.layers) {
                let _ = write!(
                    out,
                    "<g data-layer='{}' data-panel='{}'>",
                    if ["point", "jitter"].contains(&layer.geom.as_str()) {
                        "observations"
                    } else {
                        "summary"
                    },
                    xml(&panel.name)
                );
                if layer.geom == "abline" {
                    let (x0, x1) = self.xd;
                    line(
                        &mut out,
                        sx(x0),
                        sy(layer.intercept + layer.slope * x0),
                        sx(x1),
                        sy(layer.intercept + layer.slope * x1),
                        &layer.color,
                        layer.line_width,
                    );
                }
                for p in &geometry.points {
                    let start = out.len();
                    point(
                        &mut out,
                        sx(p.x),
                        sy(p.y),
                        &self.color(&layer.color_by, &layer.color, p.row),
                        layer.alpha,
                        self.shape(layer, p.row),
                        layer.size,
                    );
                    self.name_mark(&mut out, start, p.row);
                }
                let peak = geometry
                    .groups
                    .iter()
                    .flat_map(|g| g.density.iter().map(|(_, d)| *d))
                    .fold(0., f64::max)
                    .max(f64::MIN_POSITIVE);
                for g in &geometry.groups {
                    let color = self.color(&layer.color_by, &layer.color, g.row);
                    let fill = self.color(&layer.fill_by, &layer.fill, g.row);
                    let half = pw / (self.xd.1 - self.xd.0) * layer.width / 2.;
                    let cx = sx(g.x);
                    let b = &g.b;
                    if layer.geom == "violin" {
                        let norm = if layer.density_scale == "width" {
                            g.density
                                .iter()
                                .map(|(_, d)| *d)
                                .fold(0., f64::max)
                                .max(f64::MIN_POSITIVE)
                        } else {
                            peak
                        };
                        out.push_str("<polygon points='");
                        for (y, d) in &g.density {
                            let _ = write!(out, "{},{} ", cx - half * d / norm, sy(*y));
                        }
                        for (y, d) in g.density.iter().rev() {
                            let _ = write!(out, "{},{} ", cx + half * d / norm, sy(*y));
                        }
                        let _ = write!(
                            out,
                            "' fill='{}' stroke='{}' opacity='{}'/>",
                            xml(&fill),
                            xml(&color),
                            layer.alpha
                        );
                    } else {
                        let _ = write!(out, "<g opacity='{}'>", layer.alpha);
                        line(&mut out, cx, sy(b.whisker_low), cx, sy(b.q1), &color, 1.4);
                        line(&mut out, cx, sy(b.q3), cx, sy(b.whisker_high), &color, 1.4);
                        rect(
                            &mut out,
                            cx - half,
                            sy(b.q3),
                            half * 2.,
                            sy(b.q1) - sy(b.q3),
                            &fill,
                            &color,
                        );
                        line(
                            &mut out,
                            cx - half,
                            sy(b.median),
                            cx + half,
                            sy(b.median),
                            &color,
                            2.8,
                        );
                        if layer.outliers {
                            for (row, v) in &b.outliers {
                                let start = out.len();
                                point(&mut out, cx, sy(*v), &color, 1., "circle", layer.size);
                                self.name_mark(&mut out, start, *row);
                            }
                        }
                        out.push_str("</g>");
                    }
                }
                out.push_str("</g>");
            }
            out.push_str("</svg>");
            if theme == "bw" {
                rect(&mut out, pl, pt, pw, ph, "none", edge);
            }
            if self.facet {
                rect(&mut out, pl, pt - strip, pw, strip, strip_fill, edge);
                text(
                    &mut out,
                    (pl + pr) / 2.,
                    pt - 8.,
                    &panel.name,
                    12.,
                    "middle",
                    false,
                );
            }
        }
        text(
            &mut out,
            (left + right) / 2.,
            h - 9.,
            string(o, "xlabel", &self.x_name)?,
            axis_size,
            "middle",
            false,
        );
        let _=write!(out,"<text transform='translate(17,{}) rotate(-90)' text-anchor='middle' font-size='{axis_size}'>{}</text>",(top+bottom)/2.,xml(string(o,"ylabel",&self.y_name)?));
        if !title.is_empty() {
            text(
                &mut out,
                left,
                if title_size > 20. { 29. } else { 21. },
                title,
                title_size,
                "start",
                boolean(o, "title_bold", false)?,
            );
            text(&mut out, left, 50., subtitle, 15., "start", false);
        }
        let mut legend_y = number(o, "legend_y", (h - 154.) / 2.)?;
        // plot_grid() can take one legend of colours from its panels.
        let shareable = match legends.as_slice() {
            [(mapping, kind)] if !mapping.numeric && *kind != "shape" => Some(*mapping),
            _ => None,
        };
        if let Some(mapping) = shareable {
            out.push_str(&legend_group_open(
                &mapping.name,
                mapping
                    .levels
                    .iter()
                    .enumerate()
                    .map(|(i, key)| (key.as_str(), self.palette[i % self.palette.len()].as_str())),
                Some(right + 10.),
            ));
        }
        for (mapping, kind) in legends {
            let lx = right + 23.;
            text(&mut out, lx, legend_y, &mapping.name, 15., "start", false);
            if mapping.numeric && kind != "shape" {
                for i in 0..100 {
                    rect(
                        &mut out,
                        lx,
                        legend_y + 12. + i as f64,
                        18.,
                        1.2,
                        &blue(1. - i as f64 / 100.),
                        "none",
                    );
                }
                let breaks = ticks(o, "color_breaks", mapping.domain, false)?;
                let span = (mapping.domain.1 - mapping.domain.0).max(f64::MIN_POSITIVE);
                for v in breaks {
                    if v >= mapping.domain.0 && v <= mapping.domain.1 {
                        text(
                            &mut out,
                            lx + 25.,
                            legend_y + 16. + (mapping.domain.1 - v) / span * 100.,
                            &v.to_string(),
                            12.,
                            "start",
                            false,
                        );
                    }
                }
                legend_y += 150.;
            } else {
                for (i, key) in mapping.levels.iter().enumerate() {
                    let ly = legend_y + 9. + i as f64 * 24.;
                    rect(&mut out, lx, ly, 22., 24., bg, "none");
                    for l in &self.layers {
                        let cm = l.color_by.as_ref().is_some_and(|m| m.name == mapping.name);
                        let fm = l.fill_by.as_ref().is_some_and(|m| m.name == mapping.name);
                        let sm = l.shape_by.as_ref().is_some_and(|m| m.name == mapping.name);
                        if !(cm || fm || sm) {
                            continue;
                        }
                        let color = if cm {
                            self.palette[i % self.palette.len()].as_str()
                        } else {
                            &l.color
                        };
                        let fill = if fm {
                            self.palette[i % self.palette.len()].as_str()
                        } else {
                            &l.fill
                        };
                        if ["point", "jitter"].contains(&l.geom.as_str()) {
                            point(
                                &mut out,
                                lx + 11.,
                                ly + 12.,
                                color,
                                l.alpha,
                                if sm {
                                    &self.shapes[i % self.shapes.len()]
                                } else {
                                    &l.shape
                                },
                                l.size,
                            );
                        } else if l.geom == "violin" {
                            rect(&mut out, lx, ly, 22., 24., fill, color);
                        } else {
                            line(&mut out, lx + 11., ly + 2., lx + 11., ly + 22., color, 1.);
                            rect(&mut out, lx + 3., ly + 7., 16., 10., fill, color);
                            line(&mut out, lx + 3., ly + 12., lx + 19., ly + 12., color, 2.);
                        }
                    }
                    text(&mut out, lx + 31., ly + 16., key, 12., "start", false);
                }
                legend_y += mapping.levels.len() as f64 * 24. + 40.;
            }
        }
        if shareable.is_some() {
            out.push_str("</g>");
        }
        out.push_str("</g></svg>");
        Ok(out)
    }
}

pub(super) fn builtin(args: Vec<Value>) -> Result<Value> {
    let t = require_table(
        args.first().ok_or_else(|| err("requires a table"))?,
        "layered_plot",
    )?;
    if args.get(1).is_some_and(|v| !matches!(v, Value::Record(_))) {
        return Err(err("options must be a Record"));
    }
    let o = parse_options(&args);
    let chart = Chart::new(t, o.clone())?;
    match string(&o, "format", "svg")? {
        "data" => Ok(chart.data()),
        "spec" => {
            chart.svg()?;
            Ok(rec([
                ("schema", s(PLOT_SPEC_SCHEMA)),
                ("kind", s("layered")),
                ("data", args[0].clone()),
                ("options", Value::Record(o.into())),
            ]))
        }
        "svg" => Ok(s(chart.svg()?)),
        "html" | "canvas" => Ok(s(standalone_plot_html(
            &chart.svg()?,
            string(&o, "title", "")?,
        ))),
        _ => Err(err("format must be svg, spec, data, html, or canvas")),
    }
}
pub(super) fn render_spec(spec: &Options, overrides: &Options) -> Result<Value> {
    let data = spec
        .get("data")
        .ok_or_else(|| err("specification is missing data"))?;
    let mut o = match spec.get("options") {
        Some(Value::Record(o)) => o.as_ref().clone(),
        _ => return Err(err("specification is missing options")),
    };
    o.insert("format".into(), s("svg"));
    o.extend(overrides.clone());
    builtin(vec![data.clone(), Value::Record(o.into())])
}
