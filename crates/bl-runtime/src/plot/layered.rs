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
        // As R writes a logical, so a TRUE/FALSE axis reads as ggplot's.
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        _ => v.to_string(),
    }
}
fn finite(v: &Value) -> Option<f64> {
    v.as_float().filter(|n| n.is_finite())
}
fn levels(t: &Table, col: usize, o: &Options, key: &str, missing: &str) -> Result<Vec<String>> {
    let observed: BTreeSet<_> = t.rows.iter().map(|r| label(&r[col], missing)).collect();
    if let Some(mut given) = strings(o, key)? {
        // A Bool column reads TRUE and FALSE; its levels may still be given in any case.
        if t.rows
            .iter()
            .all(|r| matches!(r[col], Value::Bool(_) | Value::Nil))
        {
            for g in given.iter_mut() {
                if ["true", "false"].contains(&g.to_ascii_lowercase().as_str()) {
                    *g = g.to_ascii_uppercase();
                }
            }
        }
        let set: BTreeSet<_> = given.iter().cloned().collect();
        if set.len() != given.len() || !observed.is_subset(&set) || given.is_empty() {
            return Err(err(format!("'{key}' must contain every observed category exactly once (extra empty categories are allowed)")));
        }
        Ok(given)
    } else {
        // In R's order, so groups come as ggplot gives them (cKO before WT); numbers
        // as numbers, as factor() orders them (1, 2, 10).
        let mut levels: Vec<String> = observed.into_iter().collect();
        let numbers = t
            .rows
            .iter()
            .all(|r| matches!(r[col], Value::Int(_) | Value::Float(_) | Value::Nil));
        if numbers {
            let value = |s: &String| s.parse::<f64>().unwrap_or(f64::INFINITY);
            levels.sort_by(|a, b| value(a).total_cmp(&value(b)).then_with(|| a.cmp(b)));
        } else {
            r_text_order(&mut levels);
        }
        Ok(levels)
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
    /// The rows of the joined table that are this layer's: the plot's own, or
    /// those of the table given as its `data`.
    own: (usize, usize),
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
    /// Where an hline or vline layer crosses its axis, in data units.
    intercepts: Vec<f64>,
    /// An SVG stroke-dasharray for the line layers, empty for solid.
    dashes: String,
    /// The column a text layer writes, whether its labels move off the points
    /// and each other (as ggrepel's), and their size in pixels.
    label: Option<usize>,
    repel: bool,
    text_size: f64,
    /// A histogram's bins: how many, or how wide when binwidth is given.
    bins: usize,
    binwidth: Option<f64>,
}

/// ggplot's line types as dash patterns: the digits of R's lty strings, each a
/// length in units of the line width, as R's graphics devices draw them.
fn dash_pattern(linetype: &str, width: f64) -> Result<String> {
    let lty = match linetype {
        "solid" => return Ok(String::new()),
        "dashed" => "44",
        "dotted" => "13",
        "dotdash" => "1343",
        "longdash" => "73",
        "twodash" => "2262",
        _ => {
            return Err(err(
                "linetype must be solid, dashed, dotted, dotdash, longdash, or twodash",
            ))
        }
    };
    let unit = width.max(1.);
    Ok(lty
        .chars()
        .map(|c| format!("{}", f64::from(c.to_digit(16).unwrap_or(1)) * unit))
        .collect::<Vec<_>>()
        .join(","))
}

/// Whether a geom draws a fixed line rather than marks from the rows.
fn reference_line(geom: &str) -> bool {
    ["abline", "hline", "vline"].contains(&geom)
}
impl Layer {
    fn owns(&self, row: usize) -> bool {
        row >= self.own.0 && row < self.own.1
    }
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
        let own = match local.get("_rows") {
            Some(Value::List(v)) if v.len() == 2 => (
                finite(&v[0]).unwrap_or(0.) as usize,
                finite(&v[1]).unwrap_or(0.) as usize,
            ),
            _ => (0, usize::MAX),
        };
        if ![
            "point",
            "jitter",
            "line",
            "text",
            "histogram",
            "bar",
            "density",
            "boxplot",
            "violin",
            "col",
            "hex",
            "abline",
            "hline",
            "vline",
        ]
        .contains(&geom.as_str())
        {
            return Err(err(format!("unsupported geom '{geom}'")));
        }
        // A straight line y = intercept + slope * x on the scales as drawn,
        // so on log axes, as ggplot's geom_abline; or a line across the panel
        // at given values, as geom_hline and geom_vline: one fixed colour, no data.
        if reference_line(&geom)
            && ["color_by", "fill_by", "shape_by"]
                .iter()
                .any(|k| local.contains_key(*k))
        {
            return Err(err(format!(
                "an {geom} layer takes a fixed color, not color_by, fill_by or shape_by"
            )));
        }
        let alpha = number(&o, "alpha", 1.)?;
        // A point's size as ggplot's: size * .pt plus half the stroke makes the
        // font size, and a filled circle's radius is 0.375 of it; at 100 pixels
        // an inch, geom_point's usual 1.5 is a radius of 2.7.
        let size = if o.contains_key("size") {
            let s = number(&o, "size", 1.5)?;
            if !(s > 0.) || !s.is_finite() {
                return Err(err("a layer's size must be a positive number"));
            }
            0.375 * (s * 72.27 / 25.4 + 0.5 * 96. / 25.4 / 2.) * 100. / 72.
        } else {
            2.7
        };
        // Canvas width is global; geometry width is deliberately layer-local.
        // Bars and violins take ggplot's 0.9 of a category, boxes 0.75.
        let base = string(&o, "theme", "grey")? == "base";
        let width = if local.contains_key("width") {
            number(local, "width", 0.75)?
        } else if base && ["col", "bar"].contains(&geom.as_str()) {
            // barplot's bars are a unit wide with 0.2 of a unit between them.
            1. / 1.2
        } else if ["violin", "col", "bar"].contains(&geom.as_str()) {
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
        // ggplot's lines are 0.5 mm wide, 1.5 pixels here; abline keeps its 1.
        let line_width = number(
            local,
            "linewidth",
            if ["line", "hline", "vline", "density"].contains(&geom.as_str()) {
                1.5
            } else {
                1.
            },
        )?;
        if !(line_width > 0.) {
            return Err(err("linewidth must be positive"));
        }
        let dashes = dash_pattern(string(local, "linetype", "solid")?, line_width)?;
        let crossing = match geom.as_str() {
            "hline" => Some("yintercept"),
            "vline" => Some("xintercept"),
            _ => None,
        };
        let intercepts = if let Some(key) = crossing {
            let values = match local.get(key) {
                Some(Value::List(_)) => numbers(local, key)?.unwrap_or_default(),
                Some(_) => vec![number(local, key, 0.)?],
                None => return Err(err(format!("an {geom} layer needs {key}"))),
            };
            if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
                return Err(err(format!("{key} must be finite numbers")));
            }
            values
        } else {
            vec![]
        };
        let abline = reference_line(&geom);
        // A bar has no outline unless one is asked for, as ggplot's geom_col;
        // a density curve is a black line over no fill, as geom_density.
        let bars = ["col", "histogram", "bar"].contains(&geom.as_str());
        let base = string(&o, "theme", "grey")? == "base";
        let outline = if base {
            "black"
        } else if bars && !local.contains_key("color") {
            "none"
        } else if dark {
            "#e6e8eb"
        } else {
            "black"
        };
        let filling = if geom == "density" {
            "none"
        } else if base && bars {
            // barplot fills its bars "grey", R's #BEBEBE.
            "#BEBEBE"
        } else if bars {
            "#595959"
        } else if dark {
            "#262a32"
        } else {
            "white"
        };
        let label = if geom == "text" {
            match string(&o, "label", "")? {
                "" => return Err(err("a text layer needs label, the column it writes")),
                name => Some(column(t, name)?),
            }
        } else {
            None
        };
        let text_size = number(&o, "text_size", 15.3)?;
        let bins = number(&o, "bins", 30.)?;
        let binwidth = if o.contains_key("binwidth") {
            Some(number(&o, "binwidth", 1.)?)
        } else {
            None
        };
        if !(text_size > 0.)
            || !(1. ..=10000.).contains(&bins)
            || bins.fract() != 0.
            || binwidth.is_some_and(|v| !(v > 0.) || !v.is_finite())
        {
            return Err(err(
                "text_size must be positive, bins a whole number from 1 to 10000, binwidth positive",
            ));
        }
        Ok(Self {
            label,
            repel: boolean(&o, "repel", false)?,
            text_size,
            bins: bins as usize,
            binwidth,
            intercept,
            slope,
            line_width,
            intercepts,
            dashes,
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
            color: paint(string(&o, "color", outline)?)?,
            fill: paint(string(&o, "fill", filling)?)?,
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
            own,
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
/// One bar of a col layer, stacked: from `low` to `high` at category `x`.
#[derive(Clone)]
struct Bar {
    row: usize,
    x: f64,
    low: f64,
    high: f64,
    /// Half a histogram bin; a col bar takes its layer's width.
    half: Option<f64>,
}
/// One density curve of a group: its first row (for the colours) and the
/// estimate at each x.
#[derive(Clone)]
struct Curve {
    row: usize,
    points: Vec<(f64, f64)>,
}
/// One hexagon of a hex layer: its centre, its first row and how many rows fell in it.
#[derive(Clone)]
struct Hex {
    row: usize,
    x: f64,
    y: f64,
    count: f64,
}
/// What the hexagons of a plot share: their width and height in data units,
/// the range of their counts, and whether the count is coloured on a log scale.
struct HexScale {
    size: (f64, f64),
    counts: (f64, f64),
    log: bool,
    legend: Mapping,
}
impl HexScale {
    /// Where a count stands between the fewest and the most, on the fill's scale.
    fn share(&self, count: f64) -> f64 {
        let f = |v: f64| if self.log { v.ln() } else { v };
        let (lo, hi) = (f(self.counts.0), f(self.counts.1));
        if hi > lo {
            (f(count) - lo) / (hi - lo)
        } else {
            0.5
        }
    }
}
struct Geometry {
    hexes: Vec<Hex>,
    bars: Vec<Bar>,
    points: Vec<Point>,
    groups: Vec<Group>,
    curves: Vec<Curve>,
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
    /// Colours given by name, as scale_colour_manual(values = c(a = ...)).
    named_colours: Option<Vec<(String, String)>>,
    /// The CIELAB stops a numeric colour runs through, low to high.
    ramp: Vec<[f64; 3]>,
    /// The hexagons' shared size and count scale, when there are hex layers.
    hex: Option<HexScale>,
    shapes: Vec<String>,
    facet: bool,
    columns: usize,
    /// The name of each row of the table, when the marks are few enough.
    names: Option<Vec<MarkName>>,
}

/// How far a scale reaches past its range: a share of the range and a fixed
/// amount, as ggplot's expansion(mult, add). x_expand or y_expand, a number or
/// [mult, add], for one axis; expand, a share, for both.
fn expansion(o: &Options, axis: &str) -> Result<Option<(f64, f64)>> {
    // Literal keys, so the list of known options (build.rs) sees them.
    let key = if axis == "x" { "x_expand" } else { "y_expand" };
    let (mult, add) = match o.get(key) {
        Some(Value::List(_)) => match numbers(o, key)?.as_deref() {
            Some([mult, add]) => (*mult, *add),
            _ => return Err(err(format!("{key} must be a number or [mult, add]"))),
        },
        Some(_) => (number(o, key, 0.)?, 0.),
        None if o.contains_key("expand") => (number(o, "expand", 0.05)?, 0.),
        None => return Ok(None),
    };
    if !(mult >= 0.) || !(add >= 0.) || !mult.is_finite() || !add.is_finite() {
        return Err(err("expand must be nonnegative"));
    }
    Ok(Some((mult, add)))
}
fn domain(
    t: &Table,
    col: Option<usize>,
    o: &Options,
    key: &str,
    log: bool,
    extra: &[f64],
    trains: &[bool],
) -> Result<(f64, f64)> {
    let transform = |v: f64| if log { v.log10() } else { v };
    let expand = expansion(o, &key[..1])?;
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
        if let Some((mult, add)) = expand {
            let pad = (hi - lo) * mult + add;
            (lo - pad, hi + pad)
        } else {
            (lo, hi)
        }
    } else {
        let vals: Vec<_> = t
            .rows
            .iter()
            .zip(trains)
            .filter(|(_, trains)| **trains)
            .filter_map(|(r, _)| col.and_then(|c| finite(&r[c])))
            .filter(|v| !log || *v > 0.)
            .map(transform)
            .chain(extra.iter().copied().filter(|v| v.is_finite()))
            .collect();
        let (mut lo, mut hi) = col_range(&vals);
        if lo == hi {
            let pad = lo.abs().max(1.) * 0.5;
            lo -= pad;
            hi += pad;
        }
        let (mult, add) = expand.unwrap_or((0.05, 0.));
        let pad = (hi - lo) * mult + add;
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
/// The bars of a col layer, stacked as ggplot's position_stack: within a
/// category, positive values upward and negative ones downward from zero, the
/// last group of the fill (or colour) at the bottom so the stack reads as the
/// legend. Rows without a category or a finite value are counted as dropped.
fn stack(
    t: &Table,
    rows: &[(usize, &Vec<Value>)],
    layer: &Layer,
    categories: &[String],
    xc: usize,
    yc: usize,
    missing: &str,
) -> (Vec<Bar>, usize) {
    let group = layer.fill_by.as_ref().or(layer.color_by.as_ref());
    let mut kept = vec![];
    let mut dropped = 0;
    for &(i, r) in rows {
        let x = categories.iter().position(|v| v == &label(&r[xc], missing));
        match (x, finite(&r[yc])) {
            (Some(x), Some(y)) => {
                let level = group.map_or(0, |m| m.index(&t.rows[i][m.column], missing));
                kept.push((x, level, i, y));
            }
            _ => dropped += 1,
        }
    }
    kept.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    let mut bars = vec![];
    let (mut up, mut down, mut at) = (0., 0., usize::MAX);
    for (x, _, row, y) in kept {
        if x != at {
            (up, down, at) = (0., 0., x);
        }
        let base = if y >= 0. { &mut up } else { &mut down };
        bars.push(Bar {
            row,
            x: x as f64,
            low: *base,
            high: *base + y,
            half: None,
        });
        *base += y;
    }
    (bars, dropped)
}
/// The group of a row for a bar or density layer: the levels of its fill and
/// colour columns together, as ggplot groups by every discrete mapping. A
/// numeric (continuous) colour or fill makes no groups.
fn group_of(t: &Table, layer: &Layer, row: usize, missing: &str) -> (usize, usize) {
    let level = |m: &Option<Mapping>| {
        m.as_ref()
            .filter(|m| !m.numeric)
            .map_or(0, |m| m.index(&t.rows[row][m.column], missing))
    };
    (level(&layer.fill_by), level(&layer.color_by))
}
/// The bars of a bar layer, as ggplot's geom_bar: the number of rows of each
/// group in each category, stacked as a col layer stacks its values, the last
/// group of the fill (or colour) at the bottom.
fn count_stack(
    t: &Table,
    rows: &[(usize, &Vec<Value>)],
    layer: &Layer,
    categories: &[String],
    xc: usize,
    missing: &str,
) -> (Vec<Bar>, usize) {
    // For each category and group: its first row (for the colours) and its count.
    let mut counts: std::collections::BTreeMap<
        (usize, std::cmp::Reverse<(usize, usize)>),
        (usize, f64),
    > = Default::default();
    let mut dropped = 0;
    for &(i, r) in rows {
        let Some(x) = categories.iter().position(|v| v == &label(&r[xc], missing)) else {
            dropped += 1;
            continue;
        };
        let level = group_of(t, layer, i, missing);
        counts
            .entry((x, std::cmp::Reverse(level)))
            .or_insert((i, 0.))
            .1 += 1.;
    }
    let mut bars = vec![];
    let (mut base, mut at) = (0., usize::MAX);
    for ((x, _), (row, n)) in counts {
        if x != at {
            (base, at) = (0., x);
        }
        bars.push(Bar {
            row,
            x: x as f64,
            low: base,
            high: base + n,
            half: None,
        });
        base += n;
    }
    (bars, dropped)
}
/// The curves of a density layer, as ggplot's stat_density: for each group of
/// the fill (or colour), a Gaussian kernel density estimate with R's bw.nrd0
/// bandwidth (or the layer's), at `density_points` evenly spaced x over the
/// range of all the x values. The estimate is the exact sum over the values;
/// R's density() bins them first, which moves the curve by a hair. A group of
/// fewer than two values has no curve, as in ggplot, and counts as dropped.
fn densities(
    t: &Table,
    rows: &[(usize, &Vec<Value>)],
    layer: &Layer,
    range: (f64, f64),
    xc: usize,
    missing: &str,
) -> (Vec<Curve>, usize) {
    let mut groups: std::collections::BTreeMap<(usize, usize), (usize, Vec<f64>)> =
        Default::default();
    let mut dropped = 0;
    for &(i, r) in rows {
        let Some(x) = finite(&r[xc]) else {
            dropped += 1;
            continue;
        };
        let level = group_of(t, layer, i, missing);
        groups.entry(level).or_insert_with(|| (i, vec![])).1.push(x);
    }
    let steps = layer.steps.max(2);
    let mut curves = vec![];
    for (row, values) in groups.into_values() {
        if values.len() < 2 || !(range.1 >= range.0) {
            dropped += values.len();
            continue;
        }
        let bw = layer
            .bandwidth
            .unwrap_or_else(|| silverman_bandwidth(&values));
        let scale = 1. / (values.len() as f64 * bw * (2. * std::f64::consts::PI).sqrt());
        let points = (0..steps)
            .map(|k| {
                let x = range.0 + (range.1 - range.0) * k as f64 / (steps - 1) as f64;
                let sum: f64 = values
                    .iter()
                    .map(|v| (-0.5 * ((x - v) / bw).powi(2)).exp())
                    .sum();
                (x, sum * scale)
            })
            .collect();
        curves.push(Curve { row, points });
    }
    (curves, dropped)
}
/// Whether every layer asked for computes its y (histogram, bar, density) or
/// is a reference line: then y needs no column.
fn counted_only(o: &Options) -> bool {
    let Some(Value::List(layers)) = o.get("layers") else {
        return false;
    };
    let geom = |v: &Value| match v {
        Value::Record(m) => match m.get("geom") {
            Some(Value::Str(g)) => g.to_string(),
            _ => "point".into(),
        },
        _ => String::new(),
    };
    let counted = |g: &str| ["histogram", "bar", "density"].contains(&g);
    layers.iter().any(|v| counted(&geom(v)))
        && layers
            .iter()
            .all(|v| counted(&geom(v)) || reference_line(&geom(v)))
}
/// A histogram's bin edges over the values, as ggplot's stat_bin: with a number
/// of bins the first is centred on the smallest value and the bins are
/// (max - min) / (bins - 1) wide; with a binwidth they start from a multiple of
/// it, offset by half a bin.
/// The hexagons of stat_bin_hex, by the hexagon binning of Carr et al.
/// (JASA, 1987): bounds a whole number of bins wide around the points, two
/// lattices of centres offset by half a bin, and each point counted in the
/// nearer centre, where a step up counts three times a step across.
fn hex_cells(points: &[(usize, f64, f64)], size: (f64, f64)) -> Vec<Hex> {
    if points.is_empty() {
        return vec![];
    }
    let bounds = |v: &mut dyn Iterator<Item = f64>, w: f64| {
        let (lo, hi) = v.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(x), b.max(x))
        });
        ((lo / w).floor() * w - 1e-6, (hi / w).ceil() * w + 1e-6)
    };
    let xb = bounds(&mut points.iter().map(|p| p.1), size.0);
    let yb = bounds(&mut points.iter().map(|p| p.2), size.1);
    let xbins = (xb.1 - xb.0) / size.0;
    let ybins = (yb.1 - yb.0) / size.1;
    // Lattice units: one across is a bin's width, one up is √3 bins' height.
    let c1 = xbins / (xb.1 - xb.0);
    let c2 = ybins / ((yb.1 - yb.0) * 3f64.sqrt());
    let mut cells: std::collections::BTreeMap<(i64, i64, i64), (usize, f64)> = Default::default();
    for &(row, x, y) in points {
        let (sx, sy) = (c1 * (x - xb.0), c2 * (y - yb.0));
        let (j1, i1) = ((sx + 0.5).floor(), (sy + 0.5).floor());
        let (j2, i2) = (sx.floor(), sy.floor());
        let d1 = (sx - j1).powi(2) + 3. * (sy - i1).powi(2);
        let d2 = (sx - j2 - 0.5).powi(2) + 3. * (sy - i2 - 0.5).powi(2);
        // Rows of centres from the bottom: lattice one on even rows, two on odd.
        let key = if d1 <= d2 {
            (2 * i1 as i64, j1 as i64, 0)
        } else {
            (2 * i2 as i64 + 1, j2 as i64, 1)
        };
        let cell = cells.entry(key).or_insert((row, 0.));
        cell.1 += 1.;
    }
    cells
        .into_iter()
        .map(|((r, j, lattice), (row, count))| {
            let half = lattice as f64 * 0.5;
            Hex {
                row,
                x: xb.0 + (j as f64 + half) / c1,
                y: yb.0 + (r as f64 / 2.) / c2,
                count,
            }
        })
        .collect()
}
/// Breaks for a natural-log colour scale, as scales::breaks_log(5, base = e):
/// whole powers, as few apart as still leave three within the range.
fn log_breaks(lo: f64, hi: f64) -> Vec<f64> {
    let (a, b) = (lo.ln(), hi.ln());
    let (min, max) = (a.floor(), b.ceil());
    if min == max {
        return vec![min.exp()];
    }
    let n = 5.;
    let mut by = ((max - min) / n).floor() + 1.;
    loop {
        let breaks: Vec<f64> = (0..)
            .map(|k| min + k as f64 * by)
            .take_while(|v| *v <= max + 1e-9)
            .map(f64::exp)
            .collect();
        let inside = breaks.iter().filter(|v| **v >= lo && **v <= hi).count() as f64;
        if inside >= n - 2. || by <= 1. {
            return breaks;
        }
        by -= 1.;
    }
}
fn bin_breaks(values: &[f64], bins: usize, binwidth: Option<f64>) -> Vec<f64> {
    if values.is_empty() {
        return vec![];
    }
    let (lo, hi) = col_range(values);
    let (width, boundary) = match binwidth {
        Some(w) => (w, w / 2.),
        // All values alike: ggplot takes bins 0.1 wide on its default boundary, half a bin.
        None if lo == hi => (0.1, 0.05),
        None if bins == 1 => (hi - lo, lo),
        None => {
            let w = (hi - lo) / (bins as f64 - 1.);
            (w, lo - w / 2.)
        }
    };
    let origin = boundary + ((lo - boundary) / width).floor() * width;
    let end = hi + (1. - 1e-8) * width;
    let mut breaks = vec![];
    let mut k = 0.;
    while origin + k * width <= end + 1e-10 * width && breaks.len() <= 1_000_000 {
        breaks.push(origin + k * width);
        k += 1.;
    }
    if breaks.len() == 1 {
        breaks.push(origin + width);
    }
    breaks
}
/// A histogram layer's bars: the count of each group in each bin, closed on
/// the right as ggplot's bins, stacked with the last group at the bottom.
fn histogram(
    t: &Table,
    rows: &[(usize, &Vec<Value>)],
    layer: &Layer,
    breaks: &[f64],
    xc: usize,
    missing: &str,
) -> (Vec<Bar>, usize) {
    let group = layer.fill_by.as_ref().or(layer.color_by.as_ref());
    let bins = breaks.len().saturating_sub(1);
    let half = if bins > 0 {
        (breaks[1] - breaks[0]) / 2.
    } else {
        0.
    };
    let fuzz = 1e-8 * half * 2.;
    // For each group: its first row (for the colour) and its count per bin.
    let mut groups: std::collections::BTreeMap<usize, (usize, Vec<usize>)> = Default::default();
    let mut dropped = 0;
    for &(i, r) in rows {
        let Some(x) = finite(&r[xc]).filter(|_| bins > 0) else {
            dropped += 1;
            continue;
        };
        let bin = breaks[1..].partition_point(|b| b + fuzz < x).min(bins - 1);
        let level = group.map_or(0, |m| m.index(&t.rows[i][m.column], missing));
        groups.entry(level).or_insert_with(|| (i, vec![0; bins])).1[bin] += 1;
    }
    let mut bars = vec![];
    for bin in 0..bins {
        let mut base = 0.;
        for (row, counts) in groups.values().rev() {
            let n = counts[bin] as f64;
            if n > 0. {
                bars.push(Bar {
                    row: *row,
                    x: breaks[bin] + half,
                    low: base,
                    high: base + n,
                    half: Some(half),
                });
                base += n;
            }
        }
    }
    (bars, dropped)
}
/// Places labels near their points, clear of each other and of the points,
/// inside the panel, in the manner of ggrepel: each starts on its point and is
/// pushed out of every overlap the shortest way, until none is left. Repeatable:
/// no randomness, a small golden-angle offset decides which way a label leaves.
fn repel(
    points: &[(f64, f64)],
    sizes: &[(f64, f64)],
    panel: (f64, f64, f64, f64),
    radius: f64,
) -> Vec<(f64, f64)> {
    let n = points.len();
    let (pl, pt, pr, pb) = panel;
    let mut c: Vec<(f64, f64)> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let a = i as f64 * 2.399_963 + 1.;
            (p.0 + a.cos() * 0.5, p.1 + a.sin() * 0.5)
        })
        .collect();
    let pad = 2.;
    let away = |a: f64, b: f64, i: usize, j: usize| {
        if a < b || (a == b && i < j) {
            -1.
        } else {
            1.
        }
    };
    // Each pass compares every pair of labels and every label with every point: about 1.5 n² steps. Labels that
    // cannot all fit keep moving, so the passes are capped by work as well as by count, as ggrepel caps them by
    // time; up to about 250 labels all 3000 passes run.
    let passes = (300_000_000 / (3 * n * n / 2).max(1)).clamp(20, 3000);
    for _ in 0..passes {
        let mut push = vec![(0., 0.); n];
        for i in 0..n {
            for j in i + 1..n {
                let ox = (sizes[i].0 + sizes[j].0) / 2. + pad - (c[i].0 - c[j].0).abs();
                let oy = (sizes[i].1 + sizes[j].1) / 2. + pad - (c[i].1 - c[j].1).abs();
                if ox > 0. && oy > 0. {
                    if ox < oy {
                        let s = away(c[i].0, c[j].0, i, j) * ox / 2.;
                        push[i].0 += s;
                        push[j].0 -= s;
                    } else {
                        let s = away(c[i].1, c[j].1, i, j) * oy / 2.;
                        push[i].1 += s;
                        push[j].1 -= s;
                    }
                }
            }
            for (k, p) in points.iter().enumerate() {
                let ox = sizes[i].0 / 2. + radius + pad - (c[i].0 - p.0).abs();
                let oy = sizes[i].1 / 2. + radius + pad - (c[i].1 - p.1).abs();
                if ox > 0. && oy > 0. {
                    if ox < oy {
                        push[i].0 += away(c[i].0, p.0, 0, usize::from(k != i)) * ox;
                    } else {
                        push[i].1 += away(c[i].1, p.1, 0, usize::from(k != i)) * oy;
                    }
                }
            }
        }
        let mut most: f64 = 0.;
        for i in 0..n {
            let (w, h) = sizes[i];
            let x = (c[i].0 + push[i].0 * 0.5).clamp(pl + w / 2., (pr - w / 2.).max(pl + w / 2.));
            let y = (c[i].1 + push[i].1 * 0.5).clamp(pt + h / 2., (pb - h / 2.).max(pt + h / 2.));
            most = most.max((x - c[i].0).abs()).max((y - c[i].1).abs());
            c[i] = (x, y);
        }
        if most < 0.01 {
            break;
        }
    }
    c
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
        // A histogram or bar layer counts its x values, a density layer
        // estimates their density: y is computed, not a column.
        let counted = !x_name.is_empty() && y_name.is_empty() && counted_only(&o);
        if axes && !counted && (x_name.is_empty() || y_name.is_empty()) {
            return Err(err(
                "supply both x and y mappings (histogram, bar and density layers alone need no y)",
            ));
        }
        let xc = if axes { column(t, &x_name)? } else { 0 };
        let yc = if axes && !counted {
            column(t, &y_name)?
        } else {
            xc
        };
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
        let y_scale = string(&o, "y_scale", "linear")?;
        if !["linear", "log10"].contains(&y_scale) {
            return Err(err("y_scale must be linear or log10"));
        }
        let y_log = y_scale == "log10";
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
                .any(|l| ["boxplot", "violin", "col", "bar"].contains(&l.geom.as_str()))
        {
            return Err(err("boxplot, violin, col and bar layers require categorical x (set x_type for numeric group codes)"));
        }
        if y_log
            && layers
                .iter()
                .any(|l| ["col", "bar"].contains(&l.geom.as_str()))
        {
            return Err(err(
                "col and bar layers need a linear y scale: a bar's length starts at zero",
            ));
        }
        if categorical && layers.iter().any(|l| l.geom == "vline") {
            return Err(err("a vline layer needs a numeric x"));
        }
        for geom in ["histogram", "density"] {
            if layers.iter().any(|l| l.geom == geom) {
                if categorical || x_log || y_log {
                    return Err(err(format!(
                        "a {geom} layer needs a numeric x on linear scales"
                    )));
                }
                if !counted {
                    return Err(err(format!(
                        "a {geom} layer computes y from its x values: leave y unset"
                    )));
                }
            }
        }
        if layers.iter().any(|l| l.geom == "hex") && (categorical || x_log || y_log || counted) {
            return Err(err("a hex layer needs numeric x and y on linear scales"));
        }
        if layers.iter().any(|l| l.geom == "bar") && !counted {
            return Err(err("a bar layer counts its x values: leave y unset"));
        }
        // Bins are set once over all the rows, as ggplot sets them over the scale.
        let xs: Vec<f64> = t.rows.iter().filter_map(|r| finite(&r[xc])).collect();
        let breaks: Vec<Vec<f64>> = layers
            .iter()
            .map(|l| {
                if l.geom == "histogram" {
                    bin_breaks(&xs, l.bins, l.binwidth)
                } else {
                    vec![]
                }
            })
            .collect();
        let fc = optional_column(t, &o, "facet_by")?;
        let facet_levels = if let Some(c) = fc {
            levels(t, c, &o, "facet_levels", &missing)?
        } else {
            vec!["all".into()]
        };
        // Density is estimated over the range of all the x values, as ggplot's
        // stat_density evaluates it over the scale's range.
        let x_range = col_range(&xs);
        // Bars are stacked before the scales are set, as ggplot stacks them
        // before training its scales: the stacks and zero are part of the range.
        let mut bars = vec![];
        let mut curves = vec![];
        let mut hexes = vec![];
        // Hexagons are a bins-th of the scales' range wide and high, as
        // stat_bin_hex sizes them over every layer's x and y.
        let span = |c: usize| {
            let v: Vec<f64> = t.rows.iter().filter_map(|r| finite(&r[c])).collect();
            let (lo, hi) = col_range(&v);
            if hi > lo {
                hi - lo
            } else {
                1.
            }
        };
        let hex_bins = layers
            .iter()
            .find(|l| l.geom == "hex")
            .map(|l| l.bins as f64);
        let hex_size = hex_bins.map(|bins| (span(xc) / bins, span(yc) / bins));
        for name in &facet_levels {
            let rows: Vec<_> = t
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| fc.is_none_or(|c| &label(&r[c], &missing) == name))
                .collect();
            bars.push(
                layers
                    .iter()
                    .enumerate()
                    .map(|(li, l)| {
                        let rows: Vec<_> =
                            rows.iter().filter(|(i, _)| l.owns(*i)).copied().collect();
                        if l.geom == "col" {
                            stack(t, &rows, l, &categories, xc, yc, &missing)
                        } else if l.geom == "bar" {
                            count_stack(t, &rows, l, &categories, xc, &missing)
                        } else if l.geom == "histogram" {
                            histogram(t, &rows, l, &breaks[li], xc, &missing)
                        } else {
                            (vec![], 0)
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            hexes.push(
                layers
                    .iter()
                    .map(|l| match hex_size {
                        Some(size) if l.geom == "hex" => {
                            let points: Vec<(usize, f64, f64)> = rows
                                .iter()
                                .filter(|(i, _)| l.owns(*i))
                                .filter_map(|(i, r)| Some((*i, finite(&r[xc])?, finite(&r[yc])?)))
                                .collect();
                            hex_cells(&points, size)
                        }
                        _ => vec![],
                    })
                    .collect::<Vec<_>>(),
            );
            curves.push(
                layers
                    .iter()
                    .map(|l| {
                        if l.geom == "density" {
                            let rows: Vec<_> =
                                rows.iter().filter(|(i, _)| l.owns(*i)).copied().collect();
                            densities(t, &rows, l, x_range, xc, &missing)
                        } else {
                            (vec![], 0)
                        }
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let positive = |v: f64, axis: &str| {
            if v > 0. {
                Ok(v.log10())
            } else {
                Err(err(format!(
                    "a line on a log {axis} axis must be at a positive value"
                )))
            }
        };
        let mut x_extra = vec![];
        let mut y_extra = vec![];
        for l in &layers {
            for &v in &l.intercepts {
                match (l.geom.as_str(), x_log, y_log) {
                    ("vline", true, _) => x_extra.push(positive(v, "x")?),
                    ("vline", false, _) => x_extra.push(v),
                    ("hline", _, true) => y_extra.push(positive(v, "y")?),
                    (_, _, _) => y_extra.push(v),
                }
            }
        }
        for h in hexes.iter().flatten().flatten() {
            x_extra.push(h.x);
            y_extra.push(h.y);
        }
        for c in curves.iter().flatten().flat_map(|(c, _)| c) {
            y_extra.push(0.);
            y_extra.extend(c.points.iter().map(|p| p.1));
        }
        for b in bars.iter().flatten().flat_map(|(b, _)| b) {
            y_extra.extend([b.low, b.high]);
            if let Some(half) = b.half {
                x_extra.extend([b.x - half, b.x + half]);
            }
        }
        // The rows that train the scales: those of a layer drawn from its rows;
        // a hex layer trains them with its centres instead.
        let trains: Vec<bool> = (0..t.rows.len())
            .map(|i| layers.iter().any(|l| l.owns(i) && l.geom != "hex"))
            .collect();
        let base = string(&o, "theme", "grey")? == "base";
        // R's base graphics widen each axis by 4% of its range (xaxs = "r").
        let mut o = o;
        // Each axis keeps the expansion asked for it; the others get base's 4%.
        let asked_y = o.contains_key("expand") || o.contains_key("y_expand");
        if base && !o.contains_key("expand") {
            for key in ["x_expand", "y_expand"] {
                if !o.contains_key(key) {
                    o.insert(key.into(), Value::Float(0.04));
                }
            }
        }
        let xd = if categorical && base {
            // barplot's bars and their spaces, then 4%.
            let half = 0.5 / 1.2;
            let (lo, hi) = (-half, categories.len() as f64 - 1. + half);
            let pad = 0.04 * (hi - lo);
            (lo - pad, hi + pad)
        } else if categorical {
            (-0.6, categories.len() as f64 - 0.4)
        } else if axes {
            domain(t, Some(xc), &o, "x_limits", x_log, &x_extra, &trains)?
        } else {
            (0., 1.)
        };
        let bar_chart = categorical
            && layers
                .iter()
                .all(|l| ["col", "bar"].contains(&l.geom.as_str()) || reference_line(&l.geom));
        let yd = if axes && base && bar_chart && !o.contains_key("y_limits") && !asked_y {
            // barplot reaches from the bars' lowest end to their highest, zero
            // included, and a hundredth of that further on zero's side.
            let top = y_extra.iter().cloned().fold(0., f64::max);
            let low = y_extra.iter().cloned().fold(0., f64::min);
            let span = if top > low { top - low } else { 1. };
            if top == 0. && low < 0. {
                (low, 0.01 * span)
            } else {
                (low - 0.01 * span, low + span)
            }
        } else if axes {
            domain(
                t,
                (!counted).then_some(yc),
                &o,
                "y_limits",
                y_log,
                &y_extra,
                &trains,
            )?
        } else {
            (0., 1.)
        };
        let columns = number(&o, "facet_columns", 1.)?;
        if columns < 1. || columns > 100. || columns.fract() != 0. {
            return Err(err("facet_columns must be an integer from 1 to 100"));
        }
        // facet_layout "rows" and "columns" lay the panels out as ggplot's
        // facet_grid(group ~ .) and facet_grid(~ group); "wrap" as facet_wrap.
        let columns = match string(&o, "facet_layout", "wrap")? {
            "wrap" => (columns as usize).min(facet_levels.len().max(1)),
            "rows" => 1,
            "columns" => facet_levels.len().max(1),
            _ => return Err(err("facet_layout must be wrap, rows or columns")),
        };
        let mut panels = vec![];
        for (pi, name) in facet_levels.into_iter().enumerate() {
            let rows: Vec<_> = t
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| fc.is_none_or(|c| label(&r[c], &missing) == name))
                .collect();
            let mut geometries = vec![];
            for (li, layer) in layers.iter().enumerate() {
                let mut g = Geometry {
                    hexes: hexes[pi][li].clone(),
                    bars: bars[pi][li].0.clone(),
                    points: vec![],
                    groups: vec![],
                    curves: curves[pi][li].0.clone(),
                    dropped: bars[pi][li].1 + curves[pi][li].1,
                };
                let mut groups: Vec<Vec<(usize, f64)>> = vec![vec![]; categories.len()];
                for &(i, r) in rows.iter().filter(|(i, _)| {
                    layer.owns(*i)
                        && !reference_line(&layer.geom)
                        && !["col", "histogram", "bar", "density"].contains(&layer.geom.as_str())
                }) {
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
        // A Record names a colour for each level; levels it leaves out are grey50.
        let named_colours = match o.get("palette") {
            Some(Value::Record(r)) => Some(
                r.iter()
                    .map(|(k, v)| match v {
                        Value::Str(c) => Ok((k.to_string(), paint(c)?)),
                        _ => Err(err("a palette Record gives a colour Str for each level")),
                    })
                    .collect::<Result<Vec<_>>>()?,
            ),
            _ => None,
        };
        // ggplot's continuous colour: its default blues, or viridis or cividis
        // as scale_colour_viridis_c takes them, six colours apart in CIELAB.
        let ramp = match named {
            Some(NamedPalette::Viridis) => [0, 51, 102, 153, 204, 255]
                .iter()
                .map(|&i| hex_lab(VIRIDIS[i]))
                .collect(),
            Some(NamedPalette::Cividis) => [0, 51, 102, 153, 204, 255]
                .iter()
                .map(|&i| hex_lab(CIVIDIS[i]))
                .collect(),
            _ => vec![hex_lab("#132B43"), hex_lab("#56B1F7")],
        };
        let palette = if named_colours.is_some() {
            vec!["#7F7F7F".to_string()]
        } else if let Some(named) = named {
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
        if named_colours.is_none() && palette.len() < n {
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
                geometry.points.len() + geometry.bars.len() + outliers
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
        // The count fills each hexagon along the continuous colours, on a log
        // scale with fill_scale "log", as scale_fill_gradient(trans = "log").
        let hex_log = match string(&o, "fill_scale", "linear")? {
            "linear" => false,
            "log" => true,
            _ => return Err(err("fill_scale must be linear or log")),
        };
        let hex = hex_size.map(|size| {
            let counts = panels
                .iter()
                .flat_map(|p| &p.layers)
                .flat_map(|g| &g.hexes)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), h| {
                    (a.min(h.count), b.max(h.count))
                });
            HexScale {
                size,
                counts,
                log: hex_log,
                legend: Mapping {
                    column: usize::MAX,
                    name: "count".into(),
                    levels: vec![],
                    numeric: true,
                    domain: counts,
                },
            }
        });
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
            named_colours,
            ramp,
            hex,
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
                    return gradient(
                        &self.ramp,
                        if m.domain.0 == m.domain.1 {
                            0.5
                        } else {
                            (v - m.domain.0) / (m.domain.1 - m.domain.0)
                        },
                    );
                }
                return "#7F7F7F".into();
            }
            return self.key_colour(m, m.index(v, &self.missing));
        }
        fixed.into()
    }
    /// The colour of a mapping's `i`th level: the one named for it, or the
    /// palette's `i`th.
    fn key_colour(&self, m: &Mapping, i: usize) -> String {
        match &self.named_colours {
            Some(named) => m
                .levels
                .get(i)
                .and_then(|level| named.iter().find(|(k, _)| k == level))
                .map_or_else(|| "#7F7F7F".to_string(), |(_, c)| c.clone()),
            None => self.palette[i % self.palette.len()].clone(),
        }
    }
    /// Name the mark written to `out` from `start` on, after its row.
    fn name_mark(&self, out: &mut String, start: usize, row: usize) {
        if let Some(names) = &self.names {
            let mark = out.split_off(start);
            out.push_str(&named_element(&mark, &names[row]));
        }
    }
    /// A line layer: one line per colour group through its rows in order of
    /// x, as geom_line. Vertices within a quarter pixel of the last one drawn add
    /// nothing visible and are left out, so long series stay small. Coloured by a
    /// number, it is one line whose pieces each take the colour of their first
    /// row, as ggplot draws a continuous colour.
    fn lines(
        &self,
        out: &mut String,
        g: &Geometry,
        layer: &Layer,
        at: &dyn Fn(f64, f64) -> (f64, f64),
    ) {
        let mut groups: std::collections::BTreeMap<usize, Vec<&Point>> = Default::default();
        let numeric = layer.color_by.as_ref().is_some_and(|m| m.numeric);
        for p in &g.points {
            let level = layer
                .color_by
                .as_ref()
                .filter(|m| !m.numeric)
                .map_or(0, |m| {
                    m.index(&self.table.rows[p.row][m.column], &self.missing)
                });
            groups.entry(level).or_default().push(p);
        }
        let dash = if layer.dashes.is_empty() {
            String::new()
        } else {
            format!(" stroke-dasharray='{}'", layer.dashes)
        };
        for points in groups.values_mut() {
            points.sort_by(|a, b| a.x.total_cmp(&b.x));
            if numeric {
                for pair in points.windows(2) {
                    let (x1, y1) = at(pair[0].x, pair[0].y);
                    let (x2, y2) = at(pair[1].x, pair[1].y);
                    let r = |v: f64| (v * 100.).round() / 100.;
                    let _ = write!(
                        out,
                        "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-width='{}' opacity='{}'{dash}/>",
                        r(x1),
                        r(y1),
                        r(x2),
                        r(y2),
                        xml(&self.color(&layer.color_by, &layer.color, pair[0].row)),
                        layer.line_width,
                        layer.alpha
                    );
                }
                continue;
            }
            let mut path = String::new();
            let mut last: Option<(f64, f64)> = None;
            for (k, p) in points.iter().enumerate() {
                let (x, y) = at(p.x, p.y);
                let close = last.is_some_and(|(a, b)| (x - a).abs() < 0.25 && (y - b).abs() < 0.25);
                if close && k + 1 < points.len() {
                    continue;
                }
                let _ = write!(
                    path,
                    "{} {} ",
                    (x * 100.).round() / 100.,
                    (y * 100.).round() / 100.
                );
                last = Some((x, y));
            }
            let _ = write!(
                out,
                "<polyline points='{}' fill='none' stroke='{}' stroke-width='{}' opacity='{}'{dash}/>",
                path.trim_end(),
                xml(&self.color(&layer.color_by, &layer.color, points[0].row)),
                layer.line_width,
                layer.alpha
            );
        }
    }
    /// A text layer: each row's label at its point, or with repel moved just
    /// clear of the points and of each other, with a thin line back to its point
    /// when it had to go further than half a line.
    fn labels(
        &self,
        out: &mut String,
        g: &Geometry,
        layer: &Layer,
        at: &dyn Fn(f64, f64) -> (f64, f64),
        panel: (f64, f64, f64, f64),
    ) {
        let Some(column) = layer.label else {
            return;
        };
        let size = layer.text_size;
        let words: Vec<String> = g
            .points
            .iter()
            .map(|p| label(&self.table.rows[p.row][column], &self.missing))
            .collect();
        let homes: Vec<(f64, f64)> = g.points.iter().map(|p| at(p.x, p.y)).collect();
        let sizes: Vec<(f64, f64)> = words
            .iter()
            .map(|w| (estimate_text_width(w, size), size))
            .collect();
        let places = if layer.repel && homes.len() <= 2000 {
            repel(&homes, &sizes, panel, 4.)
        } else {
            homes.clone()
        };
        for (k, p) in g.points.iter().enumerate() {
            let color = xml(&self.color(&layer.color_by, &layer.color, p.row));
            let (x, y) = places[k];
            let (hx, hy) = homes[k];
            let (w, h) = sizes[k];
            // The nearest point of the label's box to its home.
            let (nx, ny) = (
                hx.clamp(x - w / 2., x + w / 2.),
                hy.clamp(y - h / 2., y + h / 2.),
            );
            if ((nx - hx).powi(2) + (ny - hy).powi(2)).sqrt() > size / 2. + 4. {
                let _ = write!(
                    out,
                    "<line x1='{hx}' y1='{hy}' x2='{nx}' y2='{ny}' stroke='{color}' stroke-width='0.75'/>"
                );
            }
            let _ = write!(
                out,
                "<text x='{x}' y='{}' text-anchor='middle' font-size='{size}' fill='{color}' opacity='{}'>{}</text>",
                y + size * 0.35,
                layer.alpha,
                xml(&words[k])
            );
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
                                        "bars",
                                        list(g.bars.iter().map(|b| {
                                            let mut fields = vec![
                                                ("source_row", Value::Int(b.row as i64)),
                                                ("x", num(b.x)),
                                                ("ymin", num(b.low)),
                                                ("ymax", num(b.high)),
                                            ];
                                            // A histogram bin's edges.
                                            if let Some(half) = b.half {
                                                fields.push(("xmin", num(b.x - half)));
                                                fields.push(("xmax", num(b.x + half)));
                                            }
                                            rec(fields)
                                        })),
                                    ),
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
                                        "hexes",
                                        Value::Table(Table::new(
                                            vec![
                                                "x".into(),
                                                "y".into(),
                                                "count".into(),
                                                "source_row".into(),
                                            ],
                                            g.hexes
                                                .iter()
                                                .map(|h| {
                                                    vec![
                                                        num(h.x),
                                                        num(h.y),
                                                        num(h.count),
                                                        Value::Int(h.row as i64),
                                                    ]
                                                })
                                                .collect(),
                                        )),
                                    ),
                                    (
                                        "curves",
                                        list(g.curves.iter().map(|c| {
                                            rec([
                                                ("source_row", Value::Int(c.row as i64)),
                                                (
                                                    "data",
                                                    Value::Table(Table::new(
                                                        vec!["x".into(), "density".into()],
                                                        c.points
                                                            .iter()
                                                            .map(|(x, y)| vec![num(*x), num(*y)])
                                                            .collect(),
                                                    )),
                                                ),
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

/// A colour's CIELAB coordinates (D65), from its sRGB hex, as farver gives them.
pub(crate) fn hex_lab(hex: &str) -> [f64; 3] {
    let h = hex.trim_start_matches('#');
    let c: Vec<f64> = (0..3)
        .map(|i| {
            let v = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0) as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect();
    let x = (0.4124564 * c[0] + 0.3575761 * c[1] + 0.1804375 * c[2]) / 0.95047;
    let y = 0.2126729 * c[0] + 0.7151522 * c[1] + 0.072175 * c[2];
    let z = (0.0193339 * c[0] + 0.119192 * c[1] + 0.9503041 * c[2]) / 1.08883;
    let f = |v: f64| {
        if v > (6_f64 / 29.).powi(3) {
            v.cbrt()
        } else {
            v / (3. * (6_f64 / 29.).powi(2)) + 4. / 29.
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116. * fy - 16., 500. * (fx - fy), 200. * (fy - fz)]
}

/// The colour at `t` (0 to 1) along stops spaced evenly and joined straight
/// in CIELAB, as ggplot's continuous colour scales.
pub(crate) fn gradient(stops: &[[f64; 3]], t: f64) -> String {
    let at = t.clamp(0., 1.) * (stops.len() - 1) as f64;
    let i = (at.floor() as usize).min(stops.len() - 2);
    let (a, b, t) = (stops[i], stops[i + 1], at - i as f64);
    let lab: Vec<_> = (0..3).map(|i| a[i] + t * (b[i] - a[i])).collect();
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
fn tick_text(out: &mut String, x: f64, y: f64, label: &str, anchor: &str, color: &str, size: f64) {
    let _ = write!(
        out,
        "<text x='{x}' y='{y}' text-anchor='{anchor}' font-size='{size}' fill='{}'>{}</text>",
        xml(color),
        xml(label)
    );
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
    if !log && string(o, "theme", "grey")? == "base" {
        // R's base graphics mark an axis with pretty() over the axis as drawn.
        return Ok(pretty_breaks(d.0, d.1, 5)
            .into_iter()
            .filter(|v| *v >= d.0 - 1e-10 * (d.1 - d.0) && *v <= d.1 + 1e-10 * (d.1 - d.0))
            .collect());
    }
    if !log {
        // ggplot's breaks: the extended algorithm on the axis as drawn, padding
        // included, keeping those inside it.
        return Ok(extended_breaks(d.0, d.1, 5)
            .into_iter()
            .filter(|v| *v >= d.0 - 1e-10 * (d.1 - d.0) && *v <= d.1 + 1e-10 * (d.1 - d.0))
            .collect());
    }
    let nice = Scale {
        domain: d,
        range: (0., 1.),
    }
    .nice_ticks(5);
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

/// Axis breaks as R's pretty() describes them: about `n` intervals of a unit of
/// 1, 2, 5 or 10 times a power of ten, the larger units chosen against the
/// biases high.u.bias = 1.5 and u5.bias = 0.5 + 1.5 * 1.5, covering the range.
pub(crate) fn pretty_breaks(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    if !lo.is_finite() || !hi.is_finite() || hi < lo {
        return vec![];
    }
    let n = n.max(1) as f64;
    let (h, h5) = (1.5, 0.5 + 1.5 * 1.5);
    let span = hi - lo;
    let cell = if span > 100. * f64::EPSILON * lo.abs().max(hi.abs()) {
        span / n
    } else {
        // A range of (almost) nothing: the size of the values sets the unit.
        lo.abs().max(hi.abs()).max(1e-300) * 0.75 / (n / 3.).floor().max(1.)
    };
    let base = 10f64.powf(cell.log10().floor());
    let mut unit = base;
    if 2. * base - cell < h * (cell - unit) {
        unit = 2. * base;
        if 5. * base - cell < h5 * (cell - unit) {
            unit = 5. * base;
            if 10. * base - cell < h * (cell - unit) {
                unit = 10. * base;
            }
        }
    }
    let first = (lo / unit + 1e-10).floor() as i64;
    let last = (hi / unit - 1e-10).ceil() as i64;
    (first..=last)
        .map(|k| {
            // A multiple of a power of ten parsed from its text is exact.
            let v = k as f64 * unit;
            format!("{v:.12e}").parse().unwrap_or(v)
        })
        .collect()
}
/// Axis breaks by the extended algorithm of Talbot, Lin and Hanrahan (2010),
/// "An extension of Wilkinson's algorithm for positioning tick labels on axes",
/// with its default weights and nice numbers, as ggplot uses for a continuous
/// scale: about `m` breaks, scored for simplicity, coverage of the data range,
/// and density. The searches stop once no candidate can score higher.
pub(crate) fn extended_breaks(dmin: f64, dmax: f64, m: usize) -> Vec<f64> {
    const Q: [f64; 6] = [1., 5., 2., 2.5, 4., 3.];
    const W: [f64; 4] = [0.25, 0.2, 0.5, 0.05];
    // labeling's own tolerance, 100 machine epsilons: small data still gets its breaks.
    const EPS: f64 = 100. * f64::EPSILON;
    if !dmin.is_finite() || !dmax.is_finite() {
        return vec![dmin];
    }
    if !(dmax - dmin >= EPS) {
        // As labeling does for a range too small to search: m points from dmin to dmax.
        if dmax <= dmin {
            return vec![dmin];
        }
        let m = m.max(2);
        return (0..m)
            .map(|k| dmin + (dmax - dmin) * k as f64 / (m - 1) as f64)
            .collect();
    }
    let m = m.max(2) as f64;
    let n = Q.len() as f64;
    let range = dmax - dmin;
    let coverage = |lmin: f64, lmax: f64| {
        1. - 0.5 * ((dmax - lmax).powi(2) + (dmin - lmin).powi(2)) / (0.1 * range).powi(2)
    };
    let coverage_max = |span: f64| {
        if span > range {
            let half = (span - range) / 2.;
            1. - 0.5 * (2. * half * half) / (0.1 * range).powi(2)
        } else {
            1.
        }
    };
    let density = |k: f64, lmin: f64, lmax: f64| {
        let r = (k - 1.) / (lmax - lmin);
        let rt = (m - 1.) / (lmax.max(dmax) - lmin.min(dmin));
        2. - (r / rt).max(rt / r)
    };
    let density_max = |k: f64| if k >= m { 2. - (k - 1.) / (m - 1.) } else { 1. };
    let mut best = -2.;
    let mut found: Option<(f64, f64, f64)> = None;
    'outer: for j in 1..1000u32 {
        let j = f64::from(j);
        for (i, q) in Q.iter().enumerate() {
            let simplicity_max = 1. - i as f64 / (n - 1.) - j + 1.;
            if W[0] * simplicity_max + W[1] + W[2] + W[3] < best {
                break 'outer;
            }
            for k in 2..1000u32 {
                let k = f64::from(k);
                let dm = density_max(k);
                if W[0] * simplicity_max + W[1] + W[2] * dm + W[3] < best {
                    break;
                }
                let delta = range / (k + 1.) / j / q;
                let mut z = delta.log10().ceil() as i32;
                while z < 400 {
                    let step = j * q * 10f64.powi(z);
                    if W[0] * simplicity_max
                        + W[1] * coverage_max(step * (k - 1.))
                        + W[2] * dm
                        + W[3]
                        < best
                    {
                        break;
                    }
                    let min_start = (dmax / step).floor() * j - (k - 1.) * j;
                    let max_start = (dmin / step).ceil() * j;
                    let mut start = min_start;
                    while start <= max_start {
                        let lmin = start * (step / j);
                        let lmax = lmin + step * (k - 1.);
                        let rest = lmin.rem_euclid(step);
                        let zero = (rest < EPS || step - rest < EPS) && lmin <= 0. && lmax >= 0.;
                        let simplicity = 1. - i as f64 / (n - 1.) - j + if zero { 1. } else { 0. };
                        let score = W[0] * simplicity
                            + W[1] * coverage(lmin, lmax)
                            + W[2] * density(k, lmin, lmax)
                            + W[3];
                        if score > best {
                            best = score;
                            found = Some((lmin, lmax, step));
                        }
                        start += 1.;
                    }
                    z += 1;
                }
            }
        }
    }
    let Some((lmin, lmax, step)) = found else {
        return vec![dmin, dmax];
    };
    // Rounded to the step's own decimals, so 0.76 is not 0.7600000000000001.
    let decimals = (0..16)
        .find(|d| {
            let scaled = step * 10f64.powi(*d);
            (scaled - scaled.round()).abs() < 1e-9 * scaled.abs().max(1.)
        })
        .unwrap_or(15) as usize;
    let count = ((lmax - lmin) / step).round() as usize;
    (0..=count)
        .map(|t| {
            let v = lmin + step * t as f64;
            format!("{v:.decimals$}").parse().unwrap_or(v)
        })
        .collect()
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
/// ggplot's minor breaks: halfway between major ones, and half a step beyond each end.
fn halfway(major: &[f64]) -> Vec<f64> {
    let n = major.len();
    if n < 2 {
        return vec![];
    }
    let mut minor = vec![major[0] - (major[1] - major[0]) / 2.];
    minor.extend(major.windows(2).map(|w| (w[0] + w[1]) / 2.));
    minor.push(major[n - 1] + (major[n - 1] - major[n - 2]) / 2.);
    minor
}
/// A line from `a` to `z`, dashed when `dashes` is a dash array.
fn dashed(out: &mut String, a: (f64, f64), z: (f64, f64), color: &str, width: f64, dashes: &str) {
    if dashes.is_empty() {
        line(out, a.0, a.1, z.0, z.1, color, width);
    } else {
        let _ = write!(
            out,
            "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-width='{width}' stroke-dasharray='{dashes}'/>",
            a.0,
            a.1,
            z.0,
            z.1,
            xml(color)
        );
    }
}
/// A legend's heading: the column's name, or the title given for it.
fn legend_title(o: &Options, name: &str) -> Result<String> {
    match o.get("legend_title") {
        None => Ok(name.into()),
        Some(Value::Str(v)) => Ok(v.clone()),
        Some(Value::Record(titles)) => match titles.get(name) {
            None => Ok(name.into()),
            Some(Value::Str(v)) => Ok(v.clone()),
            Some(_) => Err(err("each legend_title must be a Str")),
        },
        _ => Err(err(
            "legend_title must be a Str, or a Record of a title for each mapped column",
        )),
    }
}
/// The labels of an axis's ticks. On a linear axis all have as many decimals as
/// the one that needs most, 0.0 0.5 1.0 1.5, as R formats a vector for ggplot.
fn axis_labels(ticks: &[f64], log: bool, powers: bool) -> Vec<String> {
    if log {
        return ticks.iter().map(|v| tick_label(*v, powers)).collect();
    }
    let decimals = |v: f64| {
        (0..=15)
            .find(|d| {
                let scaled = v * 10f64.powi(*d);
                (scaled - scaled.round()).abs() < 1e-9 * scaled.abs().max(1.)
            })
            .unwrap_or(15)
    };
    let most = ticks.iter().map(|v| decimals(*v)).max().unwrap_or(0) as usize;
    if let Some(labels) = scientific_labels(ticks, most) {
        return labels;
    }
    ticks
        .iter()
        .map(|v| {
            let text = format!("{v:.most$}");
            // No "-0.0" for a zero that rounding left negative.
            if text
                .trim_start_matches('-')
                .chars()
                .all(|c| c == '0' || c == '.')
            {
                text.trim_start_matches('-').to_string()
            } else {
                text
            }
        })
        .collect()
}
/// The labels in scientific notation when R's format() would choose it: as
/// ?options says of scipen (0), fixed notation is used unless it is wider than
/// scientific. Both are written as R writes a vector: in fixed notation with
/// the decimals of the value that needs most, in scientific with as many
/// significant digits as the value that needs most (of 7) and a two-digit
/// exponent, so 0, 1e6, 2e6 read 0e+00 1e+06 2e+06.
fn scientific_labels(ticks: &[f64], decimals: usize) -> Option<Vec<String>> {
    if ticks.is_empty() || ticks.iter().any(|v| !v.is_finite()) {
        return None;
    }
    // Each value's mantissa and exponent at 7 significant digits, and the
    // fewest digits that still write it.
    let parts: Vec<(f64, i32, usize)> = ticks
        .iter()
        .map(|&v| {
            if v == 0. {
                return (0., 0, 1);
            }
            let text = format!("{:.6e}", v);
            let (m, e) = text.split_once('e').unwrap_or((&text, "0"));
            let (m, e): (f64, i32) = (m.parse().unwrap_or(v), e.parse().unwrap_or(0));
            let digits = (1..=7)
                .find(|d| {
                    let scaled = m * 10f64.powi(*d as i32 - 1);
                    (scaled - scaled.round()).abs() < 1e-6
                })
                .unwrap_or(7);
            (m, e, digits)
        })
        .collect();
    let negative = ticks.iter().any(|v| *v < 0.) as usize;
    let digits = parts.iter().map(|p| p.2).max().unwrap_or(1);
    let exponent_width = if parts.iter().any(|p| p.1.abs() >= 100) {
        3
    } else {
        2
    };
    let scientific = negative + if digits > 1 { digits + 1 } else { 1 } + 2 + exponent_width;
    // Each value's own sign counts: 100000 and -50000 are both six wide.
    let whole = ticks
        .iter()
        .map(|v| (*v < 0.) as usize + format!("{:.0}", v.abs().trunc()).len())
        .max()
        .unwrap_or(1);
    let fixed = whole + if decimals > 0 { decimals + 1 } else { 0 };
    if fixed <= scientific {
        return None;
    }
    Some(
        parts
            .iter()
            .map(|&(m, e, _)| {
                let sign = if e < 0 { '-' } else { '+' };
                format!(
                    "{m:.prec$}e{sign}{:0width$}",
                    e.abs(),
                    prec = digits - 1,
                    width = exponent_width
                )
            })
            .collect(),
    )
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
        let tick_size = number(o, "tick_size", 12.)?;
        let title_size = number(o, "title_size", 18.3333)?;
        let title = string(o, "title", "")?;
        let subtitle = string(o, "subtitle", "")?;
        let wrap_width = number(o, "label_wrap", 0.)?;
        // facet_grid sets its panels 5.5 points apart and labels only the outer axes.
        let layout = string(o, "facet_layout", "wrap")?;
        let grid_layout = self.facet && layout != "wrap";
        let strips_right = self.facet && layout == "rows";
        let gap = number(o, "facet_gap", if grid_layout { 7.33 } else { 31. })?;
        let strip = number(o, "strip_height", 24.)?;
        if w < 100.
            || h < 100.
            || w > 16384.
            || h > 16384.
            || axis_size <= 0.
            || !(tick_size > 0.)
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
            // theme_minimal: theme_bw's grid with no border, ticks or strip fill.
            "minimal" => ("white", "#222222", "white", "#EBEBEB", "#333333", "none"),
            "dark" => (
                "#1b1e24", "#e6e8eb", "#262a32", "#3a3f49", "#b4b9c2", "#3a3f49",
            ),
            // R's base graphics: black on white, no panel, no grid.
            "base" => ("white", "black", "white", "none", "black", "none"),
            _ => return Err(err("theme must be grey, bw, minimal, dark, or base")),
        };
        let base = theme == "base";
        let tick_marks = theme != "minimal";
        // theme_bw outlines its strips; theme_grey and the dark theme do not.
        let strip_edge = if theme == "bw" { edge } else { "none" };
        // A line of text in base graphics at 12 points: 14.4 pixels (par mex 1).
        let line_height = 14.4;
        // ggplot writes tick labels in grey30, a little lighter than titles.
        let tick_ink = if theme == "dark" || base {
            ink
        } else {
            "#4D4D4D"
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
        // The count of a hex layer takes a colourbar of its own.
        if let Some(h) = &self.hex {
            legends.push((&h.legend, "fill"));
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
                        // Room for the widest key label, as drawn, or the title.
                        let keys = m
                            .levels
                            .iter()
                            .map(|v| estimate_text_width(v, 12.))
                            .fold(0., f64::max)
                            .min(400.);
                        let title = legend_title(o, &m.name).unwrap_or_else(|_| m.name.clone());
                        (keys + 55.).max(estimate_text_width(&title, 15.) + 33.)
                    })
                    .fold(90., f64::max)
            },
        )?;
        // The bottom axis's tick labels turned as element_text(angle, hjust,
        // vjust) turns them; they then take the height of the turned text.
        let angle = number(o, "x_tick_angle", 0.)?;
        let hjust = number(o, "x_tick_hjust", 0.5)?;
        let vjust = number(o, "x_tick_vjust", 1.)?;
        if !angle.is_finite() || !hjust.is_finite() || !vjust.is_finite() {
            return Err(err(
                "x_tick_angle, x_tick_hjust and x_tick_vjust must be numbers",
            ));
        }
        let turned = angle.rem_euclid(360.) != 0.;
        let turned_height = if turned {
            let (sin, cos) = angle.to_radians().sin_cos();
            let labels: Vec<String> = if boolean(o, "flip", false)? {
                let yt = ticks(o, "y_breaks", self.yd, self.y_log)?;
                axis_labels(&yt, self.y_log, powers_form(&yt, self.y_log))
            } else if self.categories.is_empty() {
                let xt = ticks(o, "x_breaks", self.xd, self.x_log)?;
                axis_labels(&xt, self.x_log, powers_form(&xt, self.x_log))
            } else {
                self.categories.clone()
            };
            labels
                .iter()
                .map(|l| (estimate_text_width(l, tick_size) * sin).abs() + (tick_size * cos).abs())
                .fold(tick_size, f64::max)
        } else {
            tick_size
        };
        let margin = match o.get("margin") {
            None => Options::new(),
            Some(Value::Record(v)) => v.as_ref().clone(),
            _ => return Err(err("margin must be {left, right, top, bottom}")),
        };
        let flip = boolean(o, "flip", false)?;
        let x_title = string(o, "xlabel", &self.x_name)?;
        let y_title = string(
            o,
            "ylabel",
            if self.y_name.is_empty()
                && self.layers.iter().any(|l| l.geom == "density")
                && !self
                    .layers
                    .iter()
                    .any(|l| ["histogram", "bar"].contains(&l.geom.as_str()))
            {
                "density"
            } else if self.y_name.is_empty() {
                "count"
            } else {
                &self.y_name
            },
        )?;
        let (bottom_title, left_title) = if flip {
            (y_title, x_title)
        } else {
            (x_title, y_title)
        };
        // With flip the x labels stand on the left: room for the longest, and
        // for the title beside them.
        let left_default = if flip {
            let widest = if self.categories.is_empty() {
                let powers = powers_form(&ticks(o, "x_breaks", self.xd, self.x_log)?, self.x_log);
                ticks(o, "x_breaks", self.xd, self.x_log)?
                    .iter()
                    .map(|v| estimate_text_width(&tick_label(*v, powers), tick_size))
                    .fold(0., f64::max)
            } else {
                self.categories
                    .iter()
                    .flat_map(|c| wrap(c, wrap_width as usize))
                    .map(|l| estimate_text_width(&l, tick_size))
                    .fold(0., f64::max)
            };
            widest
                + 11.
                + if left_title.is_empty() {
                    7.
                } else {
                    axis_size + 12.
                }
        } else {
            let fixed: f64 = if axis_size > 15. { 51.3333 } else { 47. };
            // Larger tick text needs room for the widest label and the title.
            if o.contains_key("tick_size") {
                let yt = ticks(o, "y_breaks", self.yd, self.y_log)?;
                let widest = axis_labels(&yt, self.y_log, powers_form(&yt, self.y_log))
                    .iter()
                    .map(|l| estimate_text_width(l, tick_size))
                    .fold(0., f64::max);
                fixed.max(widest + 11. + axis_size + 12.)
            } else {
                // ggplot makes the axis as wide as its widest label: the plot
                // margin, the title, their gaps and the tick take 33.6 pixels
                // besides, so two digits fit the usual 47 and wider labels
                // push the panel right instead of running into the title.
                let yt = ticks(o, "y_breaks", self.yd, self.y_log)?;
                let widest = axis_labels(&yt, self.y_log, powers_form(&yt, self.y_log))
                    .iter()
                    .map(|l| estimate_text_width(l, tick_size))
                    .fold(0., f64::max);
                fixed.max(widest + fixed - 13.4)
            }
        };
        // Base graphics keep par's margins: 5.1, 4.1, 4.1 and 2.1 lines.
        let left_default = if base {
            4.1 * line_height
        } else {
            left_default
        };
        let mut left = number(&margin, "left", left_default)?;
        let mut right = w - number(
            &margin,
            "right",
            if base { 2.1 * line_height } else { 7. } + legend_width,
        )?;
        let mut top = number(
            &margin,
            "top",
            if base {
                4.1 * line_height
            } else if title.is_empty() {
                7.
            } else if subtitle.is_empty() {
                32.
            } else {
                68.
            },
        )? + if self.facet && !strips_right {
            strip
        } else {
            0.
        };
        let mut bottom = h - number(
            &margin,
            "bottom",
            (turned_height - tick_size)
                + if base {
                    5.1 * line_height
                } else if wrap_width > 0. && !flip {
                    83.
                } else if o.contains_key("tick_size") {
                    (if axis_size > 15. { 50_f64 } else { 45. }).max(tick_size + 14. + axis_size)
                } else if axis_size > 15. {
                    50.
                } else {
                    45.
                },
        )?;
        let rows = self.panels.len().div_ceil(self.columns).max(1);
        // Strips on the right take room from the panels, not from the legend.
        let panels_right = if strips_right { right - strip } else { right };
        let mut pw = (panels_right - left - gap * (self.columns - 1) as f64) / self.columns as f64;
        let mut ph = (bottom - top - gap * (rows - 1) as f64) / rows as f64;
        // coord_fixed: a unit of y is `ratio` times as long as a unit of x. The
        // panels give up the room left over, and the plot, legend and titles
        // with them, stands in the middle of the page.
        let (mut ox, mut oy) = (0., 0.);
        let ratio = match o.get("coord_fixed") {
            None | Some(Value::Bool(false)) => None,
            Some(Value::Bool(true)) => Some(1.),
            Some(_) => Some(number(o, "coord_fixed", 1.)?),
        };
        if let Some(ratio) = ratio {
            if !(ratio > 0.) || !ratio.is_finite() {
                return Err(err("coord_fixed must be true or a positive ratio"));
            }
            let (across, upward) = if flip {
                (self.yd.1 - self.yd.0, self.xd.1 - self.xd.0)
            } else {
                (self.xd.1 - self.xd.0, self.yd.1 - self.yd.0)
            };
            let tall = ratio * upward / across;
            if ph > pw * tall {
                oy = (ph - pw * tall) * rows as f64 / 2.;
                ph = pw * tall;
            } else {
                ox = (pw - ph / tall) * self.columns as f64 / 2.;
                pw = ph / tall;
            }
            left += ox;
            right -= ox;
            top += oy;
            bottom -= oy;
        }
        if left < 0. || top < 0. || right > w || bottom > h || pw <= 0. || ph <= 0. {
            return Err(err("margins/facet gaps leave no plotting area"));
        }
        // font_family names the typeface first, as ggplot's element_text(family); Arial stays as the fallback.
        let family = match string(o, "font_family", "")? {
            "" => "Arial, sans-serif".to_string(),
            f => format!("{}, Arial, sans-serif", xml(f)),
        };
        let mut out=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" role='img' aria-label='{}'><g font-family='{family}' fill='{ink}'>",xml(if title.is_empty() {"Layered statistical plot"} else {title}));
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
        let into = |v: f64, log: bool| if log { v.log10() } else { v };
        // With minor_grid, ggplot's thinner lines halfway between the major ones.
        let minor_grid = boolean(o, "minor_grid", false)?;
        let y_minor: Vec<f64> = if !ym.is_empty() || !minor_grid {
            ym.iter().map(|v| into(*v, self.y_log)).collect()
        } else {
            halfway(&yt.iter().map(|v| into(*v, self.y_log)).collect::<Vec<_>>())
        };
        let x_minor: Vec<f64> = if !xm.is_empty() || !minor_grid || !self.categories.is_empty() {
            xm.iter().map(|v| into(*v, self.x_log)).collect()
        } else {
            halfway(&xt.iter().map(|v| into(*v, self.x_log)).collect::<Vec<_>>())
        };
        let inside = |v: &f64, d: (f64, f64)| *v >= d.0 && *v <= d.1;
        let y_minor: Vec<f64> = y_minor.into_iter().filter(|v| inside(v, self.yd)).collect();
        let x_minor: Vec<f64> = x_minor.into_iter().filter(|v| inside(v, self.xd)).collect();
        // Each axis's marks: where, in data units after any log, and the lines of the label.
        let y_text = axis_labels(&yt, self.y_log, y_powers);
        let y_marks: Vec<(f64, Vec<String>)> = yt
            .iter()
            .zip(y_text)
            .map(|(y, label)| (into(*y, self.y_log), vec![label]))
            .filter(|(v, _)| inside(v, self.yd))
            .collect();
        let x_text = axis_labels(&xt, self.x_log, x_powers);
        let x_marks: Vec<(f64, Vec<String>)> = if self.categories.is_empty() {
            xt.iter()
                .zip(x_text)
                .map(|(x, label)| (into(*x, self.x_log), vec![label]))
                .filter(|(v, _)| inside(v, self.xd))
                .collect()
        } else {
            self.categories
                .iter()
                .enumerate()
                .map(|(i, c)| (i as f64, wrap(c, wrap_width as usize)))
                .collect()
        };
        // With flip, x runs up the left side and y along the bottom, as ggplot's coord_flip.
        let (bottom_marks, left_marks, bottom_minor, left_minor) = if flip {
            (&y_marks, &x_marks, &y_minor, &x_minor)
        } else {
            (&x_marks, &y_marks, &x_minor, &y_minor)
        };
        let vertical = boolean(o, "vertical_grid", !base)?;
        let horizontal = boolean(o, "horizontal_grid", !base)?;
        for (pi, panel) in self.panels.iter().enumerate() {
            let pl = left + (pi % self.columns) as f64 * (pw + gap);
            let pt = top + (pi / self.columns) as f64 * (ph + gap);
            let pb = pt + ph;
            let pr = pl + pw;
            let fx = |x: f64| (x - self.xd.0) / (self.xd.1 - self.xd.0);
            let fy = |y: f64| (y - self.yd.0) / (self.yd.1 - self.yd.0);
            // A data point's place on the page.
            let at = |x: f64, y: f64| {
                if flip {
                    (pl + fy(y) * pw, pb - fx(x) * ph)
                } else {
                    (pl + fx(x) * pw, pb - fy(y) * ph)
                }
            };
            let across = |v: f64| pl + v * pw;
            let up = |v: f64| pb - v * ph;
            let (bottom_at, left_at): (&dyn Fn(f64) -> f64, &dyn Fn(f64) -> f64) = if flip {
                (&|v| across(fy(v)), &|v| up(fx(v)))
            } else {
                (&|v| across(fx(v)), &|v| up(fy(v)))
            };
            if !base {
                rect(&mut out, pl, pt, pw, ph, bg, "none");
            }
            if horizontal {
                for v in left_minor {
                    line(&mut out, pl, left_at(*v), pr, left_at(*v), grid, 0.5);
                }
            }
            if vertical {
                for v in bottom_minor {
                    line(&mut out, bottom_at(*v), pt, bottom_at(*v), pb, grid, 0.5);
                }
            }
            let left_panel = !grid_layout || pi % self.columns == 0;
            for (v, labels) in left_marks {
                let y = left_at(*v);
                if horizontal {
                    line(&mut out, pl, y, pr, y, grid, 1.);
                }
                if !left_panel || base {
                    continue;
                }
                let middle = (labels.len() as f64 - 1.) / 2.;
                for (j, label) in labels.iter().enumerate() {
                    let shift = (j as f64 - middle) * (tick_size + 2.);
                    tick_text(
                        &mut out,
                        pl - 7.,
                        y + tick_size / 3. + shift,
                        label,
                        "end",
                        tick_ink,
                        tick_size,
                    );
                }
                if tick_marks {
                    line(&mut out, pl - 4., y, pl, y, edge, 1.);
                }
            }
            let bottom_panel = pi + self.columns >= self.panels.len();
            for (v, labels) in bottom_marks {
                let x = bottom_at(*v);
                if vertical {
                    line(&mut out, x, pt, x, pb, grid, 1.);
                }
                if bottom_panel && !base && turned {
                    // rotate_just: in each quarter turn hjust and vjust trade
                    // places; the text then hangs from the top of the axis.
                    let vn = match (angle.rem_euclid(360.) / 90.).floor() as i32 {
                        1 => hjust,
                        2 => 1. - vjust,
                        3 => 1. - hjust,
                        _ => vjust,
                    };
                    let anchor = if hjust <= 0.25 {
                        "start"
                    } else if hjust >= 0.75 {
                        "end"
                    } else {
                        "middle"
                    };
                    let y = pb + 4. + tick_size * 0.28 + (1. - vn) * turned_height;
                    let _ = write!(
                        out,
                        "<text transform='translate({x},{y}) rotate({})' text-anchor='{anchor}' dy='{}' font-size='{tick_size}' fill='{tick_ink}'>{}</text>",
                        -angle,
                        vjust * tick_size * 0.72,
                        xml(&labels.join(" "))
                    );
                    if tick_marks {
                        line(&mut out, x, pb, x, pb + 4., edge, 1.);
                    }
                } else if bottom_panel && !base {
                    for (j, label) in labels.iter().enumerate() {
                        tick_text(
                            &mut out,
                            x,
                            pb + 4. + tick_size + j as f64 * (tick_size + 2.),
                            label,
                            "middle",
                            tick_ink,
                            tick_size,
                        );
                    }
                    if tick_marks {
                        line(&mut out, x, pb, x, pb + 4., edge, 1.);
                    }
                }
            }
            if base {
                // axis(): a line from the first tick to the last, ticks half a
                // line long outward, labels a line out, parallel to the axis.
                let tick = line_height / 2.;
                if left_panel && !left_marks.is_empty() {
                    let ys: Vec<f64> = left_marks.iter().map(|(v, _)| left_at(*v)).collect();
                    let (y0, y1) = (
                        ys.iter().cloned().fold(f64::INFINITY, f64::min),
                        ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                    );
                    line(&mut out, pl, y0, pl, y1, ink, 1.);
                    for ((_, labels), y) in left_marks.iter().zip(&ys) {
                        line(&mut out, pl - tick, *y, pl, *y, ink, 1.);
                        let _ = write!(
                            out,
                            "<text transform='translate({},{}) rotate(-90)' text-anchor='middle' font-size='{tick_size}'>{}</text>",
                            pl - line_height - 2.,
                            y,
                            xml(&labels.join(" "))
                        );
                    }
                }
                if bottom_panel && !bottom_marks.is_empty() {
                    let xs: Vec<f64> = bottom_marks.iter().map(|(v, _)| bottom_at(*v)).collect();
                    // barplot writes the names under the bars with no axis line.
                    let names_only = !self.categories.is_empty() && !flip;
                    if !names_only {
                        let (x0, x1) = (
                            xs.iter().cloned().fold(f64::INFINITY, f64::min),
                            xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                        );
                        line(&mut out, x0, pb, x1, pb, ink, 1.);
                    }
                    for ((_, labels), x) in bottom_marks.iter().zip(&xs) {
                        if !names_only {
                            line(&mut out, *x, pb, *x, pb + tick, ink, 1.);
                        }
                        tick_text(
                            &mut out,
                            *x,
                            pb + line_height + tick_size * 0.75,
                            &labels.join(" "),
                            "middle",
                            ink,
                            tick_size,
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
                    if ["point", "jitter", "col"].contains(&layer.geom.as_str()) {
                        "observations"
                    } else if reference_line(&layer.geom) {
                        "reference"
                    } else {
                        "summary"
                    },
                    xml(&panel.name)
                );
                let ends = match layer.geom.as_str() {
                    "abline" => {
                        let (x0, x1) = self.xd;
                        vec![(
                            at(x0, layer.intercept + layer.slope * x0),
                            at(x1, layer.intercept + layer.slope * x1),
                        )]
                    }
                    "hline" => layer
                        .intercepts
                        .iter()
                        .map(|v| {
                            let v = into(*v, self.y_log);
                            (at(self.xd.0, v), at(self.xd.1, v))
                        })
                        .collect(),
                    "vline" => layer
                        .intercepts
                        .iter()
                        .map(|v| {
                            let v = into(*v, self.x_log);
                            (at(v, self.yd.0), at(v, self.yd.1))
                        })
                        .collect(),
                    _ => vec![],
                };
                for (a, b) in ends {
                    dashed(
                        &mut out,
                        a,
                        b,
                        &layer.color,
                        layer.line_width,
                        &layer.dashes,
                    );
                }
                let half = layer.width / 2.;
                for b in &geometry.bars {
                    let half = b.half.unwrap_or(half);
                    let start = out.len();
                    let (x0, y0) = at(b.x - half, b.low);
                    let (x1, y1) = at(b.x + half, b.high);
                    let _ = write!(
                        out,
                        "<rect x='{}' y='{}' width='{}' height='{}' fill='{}' stroke='{}' opacity='{}'/>",
                        x0.min(x1),
                        y0.min(y1),
                        (x1 - x0).abs(),
                        (y1 - y0).abs(),
                        xml(&self.color(&layer.fill_by, &layer.fill, b.row)),
                        xml(&self.color(&layer.color_by, &layer.color, b.row)),
                        layer.alpha
                    );
                    // A histogram bar stands for many rows, so it is named for none.
                    if layer.geom == "col" {
                        self.name_mark(&mut out, start, b.row);
                    }
                }
                // A density curve: its area filled, and its outline along the
                // top only, as geom_density's outline.type "upper".
                for c in &geometry.curves {
                    let fill = self.color(&layer.fill_by, &layer.fill, c.row);
                    let color = self.color(&layer.color_by, &layer.color, c.row);
                    let r = |v: f64| (v * 100.).round() / 100.;
                    let mut top = String::new();
                    for &(x, y) in &c.points {
                        let (px, py) = at(x, y);
                        let _ = write!(top, "{},{} ", r(px), r(py));
                    }
                    if fill != "none" {
                        let (x0, y0) = at(c.points[0].0, 0.);
                        let (x1, y1) = at(c.points[c.points.len() - 1].0, 0.);
                        let _ = write!(
                            out,
                            "<polygon points='{top}{},{} {},{}' fill='{}' stroke='none' opacity='{}'/>",
                            r(x1),
                            r(y1),
                            r(x0),
                            r(y0),
                            xml(&fill),
                            layer.alpha
                        );
                    }
                    let _ = write!(
                        out,
                        "<polyline points='{}' fill='none' stroke='{}' stroke-width='{}'{}/>",
                        top.trim_end(),
                        xml(&color),
                        layer.line_width,
                        if layer.dashes.is_empty() {
                            String::new()
                        } else {
                            format!(" stroke-dasharray='{}'", layer.dashes)
                        }
                    );
                }
                if layer.geom == "line" {
                    self.lines(&mut out, geometry, layer, &at);
                    out.push_str("</g>");
                    continue;
                }
                if layer.geom == "text" {
                    self.labels(&mut out, geometry, layer, &at, (pl, pt, pr, pb));
                    out.push_str("</g>");
                    continue;
                }
                if layer.geom == "hex" {
                    if let Some(scale) = &self.hex {
                        // geom_hex: a hexagon standing on a point, half a bin
                        // across each way and a bin over √3 from its centre up.
                        let (dx, dy) = (scale.size.0 / 2., scale.size.1 / 3f64.sqrt() / 2.);
                        let corners = [
                            (dx, dy),
                            (0., 2. * dy),
                            (-dx, dy),
                            (-dx, -dy),
                            (0., -2. * dy),
                            (dx, -dy),
                        ];
                        for h in &geometry.hexes {
                            let start = out.len();
                            let points: Vec<String> = corners
                                .iter()
                                .map(|(cx, cy)| {
                                    let (x, y) = at(h.x + cx, h.y + cy);
                                    format!("{x},{y}")
                                })
                                .collect();
                            let _ = write!(
                                out,
                                "<polygon points='{}' fill='{}'/>",
                                points.join(" "),
                                gradient(&self.ramp, scale.share(h.count))
                            );
                            self.name_mark(&mut out, start, h.row);
                        }
                    }
                    out.push_str("</g>");
                    continue;
                }
                for p in &geometry.points {
                    let start = out.len();
                    let (x, y) = at(p.x, p.y);
                    point(
                        &mut out,
                        x,
                        y,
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
                            let (px, py) = at(g.x - half * d / norm, *y);
                            let _ = write!(out, "{px},{py} ");
                        }
                        for (y, d) in g.density.iter().rev() {
                            let (px, py) = at(g.x + half * d / norm, *y);
                            let _ = write!(out, "{px},{py} ");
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
                        let segment = |out: &mut String, a: (f64, f64), z: (f64, f64), w: f64| {
                            line(out, a.0, a.1, z.0, z.1, &color, w)
                        };
                        segment(&mut out, at(g.x, b.whisker_low), at(g.x, b.q1), 1.4);
                        segment(&mut out, at(g.x, b.q3), at(g.x, b.whisker_high), 1.4);
                        let (x0, y0) = at(g.x - half, b.q1);
                        let (x1, y1) = at(g.x + half, b.q3);
                        rect(
                            &mut out,
                            x0.min(x1),
                            y0.min(y1),
                            (x1 - x0).abs(),
                            (y1 - y0).abs(),
                            &fill,
                            &color,
                        );
                        segment(
                            &mut out,
                            at(g.x - half, b.median),
                            at(g.x + half, b.median),
                            2.8,
                        );
                        if layer.outliers {
                            for (row, v) in &b.outliers {
                                let start = out.len();
                                let (px, py) = at(g.x, *v);
                                point(&mut out, px, py, &color, 1., "circle", layer.size);
                                self.name_mark(&mut out, start, *row);
                            }
                        }
                        out.push_str("</g>");
                    }
                }
                out.push_str("</g>");
            }
            out.push_str("</svg>");
            // plot() draws a box round its region; barplot() does not.
            let bars_only = self.layers.iter().all(|l| {
                ["col", "bar", "histogram"].contains(&l.geom.as_str()) || reference_line(&l.geom)
            });
            if theme == "bw" || (base && !bars_only) {
                rect(&mut out, pl, pt, pw, ph, "none", edge);
            }
            if strips_right {
                rect(&mut out, pr, pt, strip, ph, strip_fill, strip_edge);
                let _ = write!(
                    out,
                    "<text transform='translate({},{}) rotate(90)' text-anchor='middle' font-size='12'>{}</text>",
                    pr + 8.,
                    (pt + pb) / 2.,
                    xml(&panel.name)
                );
            } else if self.facet {
                rect(&mut out, pl, pt - strip, pw, strip, strip_fill, strip_edge);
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
        if base {
            // title(): the axis titles three lines out, the main title bold and
            // 1.2 times larger over the middle of the plot.
            let middle = (left + right) / 2.;
            text(
                &mut out,
                middle,
                bottom + 3. * line_height + tick_size * 0.75,
                bottom_title,
                tick_size,
                "middle",
                false,
            );
            let _ = write!(
                out,
                "<text transform='translate({},{}) rotate(-90)' text-anchor='middle' font-size='{tick_size}'>{}</text>",
                left - 3. * line_height + 2.,
                (top + bottom) / 2.,
                xml(left_title)
            );
            // title_align moves the title as for the other themes; centred by default, as main is.
            let (tx, anchor) = match string(o, "title_align", "center")? {
                "left" => (left, "start"),
                "center" => (middle, "middle"),
                _ => return Err(err("title_align must be left or center")),
            };
            if !title.is_empty() {
                text(
                    &mut out,
                    tx,
                    top - 1.7 * line_height,
                    title,
                    tick_size * 1.2,
                    anchor,
                    true,
                );
            }
            // title(sub = ...) writes the subtitle a line beyond the x axis title.
            let sub_y = bottom + 4. * line_height + tick_size * 0.75;
            if !subtitle.is_empty() {
                text(
                    &mut out, middle, sub_y, subtitle, tick_size, "middle", false,
                );
            }
        } else {
            text(
                &mut out,
                (left + right) / 2.,
                h - 9. - oy,
                bottom_title,
                axis_size,
                "middle",
                false,
            );
            let _=write!(out,"<text transform='translate({},{}) rotate(-90)' text-anchor='middle' font-size='{axis_size}'>{}</text>",17. + ox,(top+bottom)/2.,xml(left_title));
        }
        if !title.is_empty() && !base {
            let (tx, anchor) = match string(o, "title_align", "left")? {
                "left" => (left, "start"),
                "center" => ((left + right) / 2., "middle"),
                _ => return Err(err("title_align must be left or center")),
            };
            text(
                &mut out,
                tx,
                oy + if title_size > 20. { 29. } else { 21. },
                title,
                title_size,
                anchor,
                boolean(o, "title_bold", false)?,
            );
            text(&mut out, tx, 50. + oy, subtitle, 15., anchor, false);
        }
        let mut legend_y = number(o, "legend_y", (h - 154.) / 2.)?;
        // plot_grid() can take one legend of colours from its panels.
        let shareable = match legends.as_slice() {
            [(mapping, kind)] if !mapping.numeric && *kind != "shape" => Some(*mapping),
            _ => None,
        };
        if let Some(mapping) = shareable {
            let keys: Vec<String> = (0..mapping.levels.len())
                .map(|i| self.key_colour(mapping, i))
                .collect();
            out.push_str(&legend_group_open(
                &legend_title(o, &mapping.name)?,
                mapping
                    .levels
                    .iter()
                    .zip(&keys)
                    .map(|(key, c)| (key.as_str(), c.as_str())),
                Some(right + 10.),
            ));
        }
        for (mapping, kind) in legends {
            let lx = right + 23.;
            let heading = legend_title(o, &mapping.name)?;
            match string(o, "legend_title_align", "left")? {
                "left" => text(&mut out, lx, legend_y, &heading, 15., "start", false),
                "center" => {
                    // Over the keys and their labels, as wide as the wider of the two.
                    let keys = 31.
                        + mapping
                            .levels
                            .iter()
                            .map(|v| v.chars().count())
                            .max()
                            .unwrap_or(1) as f64
                            * 6.6;
                    let wide = (heading.chars().count() as f64 * 8.25).max(keys);
                    text(
                        &mut out,
                        lx + wide / 2.,
                        legend_y,
                        &heading,
                        15.,
                        "middle",
                        false,
                    )
                }
                _ => return Err(err("legend_title_align must be left or center")),
            }
            if mapping.numeric && kind != "shape" {
                for i in 0..100 {
                    rect(
                        &mut out,
                        lx,
                        legend_y + 12. + i as f64,
                        18.,
                        1.2,
                        &gradient(&self.ramp, 1. - i as f64 / 100.),
                        "none",
                    );
                }
                let hex = self
                    .hex
                    .as_ref()
                    .filter(|h| std::ptr::eq(&h.legend, mapping));
                let log = hex.is_some_and(|h| h.log);
                let breaks: Vec<f64> = if log {
                    log_breaks(mapping.domain.0, mapping.domain.1)
                } else {
                    ticks(o, "color_breaks", mapping.domain, false)?
                }
                .into_iter()
                .filter(|v| *v >= mapping.domain.0 && *v <= mapping.domain.1)
                .collect();
                // The labels share their decimals, 32.5 35.0 37.5, as ggplot
                // writes them; a log count is written whole, as meanSdPlot does.
                let labels = if log {
                    breaks.iter().map(|v| format!("{}", v.round())).collect()
                } else {
                    axis_labels(&breaks, false, false)
                };
                for (v, label) in breaks.iter().zip(&labels) {
                    let share = match hex {
                        Some(h) => h.share(*v),
                        None => {
                            let span = (mapping.domain.1 - mapping.domain.0).max(f64::MIN_POSITIVE);
                            (v - mapping.domain.0) / span
                        }
                    };
                    text(
                        &mut out,
                        lx + 25.,
                        legend_y + 16. + (1. - share) * 100.,
                        label,
                        12.,
                        "start",
                        false,
                    );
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
                        let key = self.key_colour(mapping, i);
                        let color = if cm { key.as_str() } else { &l.color };
                        let fill = if fm { key.as_str() } else { &l.fill };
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
                        } else if ["col", "histogram", "bar"].contains(&l.geom.as_str()) {
                            rect(&mut out, lx + 1., ly + 1., 20., 22., fill, color);
                        } else if l.geom == "density" {
                            let _ = write!(
                                out,
                                "<rect x='{}' y='{}' width='20' height='22' fill='{}' fill-opacity='{}' stroke='{}'/>",
                                lx + 1.,
                                ly + 1.,
                                xml(fill),
                                l.alpha,
                                xml(color)
                            );
                        } else if l.geom == "line" {
                            line(
                                &mut out,
                                lx + 2.,
                                ly + 12.,
                                lx + 20.,
                                ly + 12.,
                                color,
                                l.line_width,
                            );
                        } else if l.geom == "text" {
                            let _ = write!(
                                out,
                                "<text x='{}' y='{}' text-anchor='middle' font-size='13' font-weight='bold' fill='{}'>a</text>",
                                lx + 11.,
                                ly + 17.,
                                xml(color)
                            );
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

/// Layers given their own `data`, as ggplot's layer(data = ...): their rows
/// go under the plot's own in one table, with the columns of all of them, and
/// each layer is told which rows are its.
/// A layer's own data: a Table, a Record of equal-length columns or a List of
/// Records, so every SDK can pass it as plain lists and maps.
fn layer_table(v: &Value) -> Result<Table> {
    match v {
        Value::Table(t) => Ok(Table::clone(t)),
        Value::Record(r) => {
            let columns: Vec<String> = r.keys().cloned().collect();
            let lists: Vec<&[Value]> = r
                .values()
                .map(|v| match v {
                    Value::List(items) => Ok(&items[..]),
                    _ => Err(err(
                        "a layer's data as a Record must hold a List for each column",
                    )),
                })
                .collect::<Result<_>>()?;
            let n = lists.first().map_or(0, |l| l.len());
            if lists.iter().any(|l| l.len() != n) {
                return Err(err("a layer's data columns must all have the same length"));
            }
            let rows = (0..n)
                .map(|i| lists.iter().map(|l| l[i].clone()).collect())
                .collect();
            Ok(Table::new(columns, rows))
        }
        Value::List(items) => {
            let mut columns: Vec<String> = vec![];
            for item in items.iter() {
                let Value::Record(r) = item else {
                    return Err(err("a layer's data as a List must hold Records"));
                };
                for k in r.keys() {
                    if !columns.contains(k) {
                        columns.push(k.clone());
                    }
                }
            }
            let rows = items
                .iter()
                .map(|item| match item {
                    Value::Record(r) => columns
                        .iter()
                        .map(|c| r.get(c).cloned().unwrap_or(Value::Nil))
                        .collect(),
                    _ => unreachable!(),
                })
                .collect();
            Ok(Table::new(columns, rows))
        }
        other => Err(err(format!(
            "a layer's data must be a Table, a Record of columns or a List of Records, not {}",
            other.type_of()
        ))),
    }
}

fn join_layer_data(t: &Table, o: &Options) -> Result<(Option<Table>, Options)> {
    let Some(Value::List(layers)) = o.get("layers") else {
        return Ok((None, o.clone()));
    };
    if !layers
        .iter()
        .any(|l| matches!(l, Value::Record(r) if r.contains_key("data")))
    {
        return Ok((None, o.clone()));
    }
    let mut columns = t.columns.clone();
    let mut tables = vec![];
    for l in layers.iter() {
        match l {
            Value::Record(r) => match r.get("data") {
                None => tables.push(None),
                Some(v) => {
                    let own = layer_table(v)?;
                    for c in &own.columns {
                        if !columns.contains(c) {
                            columns.push(c.clone());
                        }
                    }
                    tables.push(Some(own));
                }
            },
            _ => return Err(err("each layer must be a Record")),
        }
    }
    let place = |from: &Table, row: &[Value]| -> Vec<Value> {
        columns
            .iter()
            .map(|c| {
                from.columns
                    .iter()
                    .position(|k| k == c)
                    .map_or(Value::Nil, |i| row[i].clone())
            })
            .collect()
    };
    let mut rows: Vec<Vec<Value>> = t.rows.iter().map(|r| place(t, r)).collect();
    let plot_rows = (0, rows.len());
    let mut out = vec![];
    for (l, own) in layers.iter().zip(&tables) {
        let mut l = match l {
            Value::Record(r) => r.as_ref().clone(),
            _ => unreachable!(),
        };
        let range = match own {
            None => plot_rows,
            Some(own) => {
                let start = rows.len();
                rows.extend(own.rows.iter().map(|r| place(own, r)));
                (start, rows.len())
            }
        };
        l.shift_remove("data");
        l.insert(
            "_rows".into(),
            list([num(range.0 as f64), num(range.1 as f64)]),
        );
        out.push(Value::Record(l.into()));
    }
    let mut o = o.clone();
    o.insert("layers".into(), list(out));
    Ok((Some(Table::new(columns, rows)), o))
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
    let (joined, layered) = join_layer_data(t, &o)?;
    let t = joined.as_ref().unwrap_or(t);
    let chart = Chart::new(t, layered)?;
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

#[cfg(test)]
mod tests {
    use super::{axis_labels, bin_breaks, extended_breaks, pretty_breaks};

    #[test]
    fn pretty_breaks_follow_r() {
        // pretty(c(0, 1)), pretty(c(1, 79)), and barplot's axis over 0 to 211.
        assert_eq!(pretty_breaks(0., 1., 5), [0., 0.2, 0.4, 0.6, 0.8, 1.]);
        assert_eq!(pretty_breaks(1., 79., 5), [0., 20., 40., 60., 80.]);
        assert_eq!(
            pretty_breaks(-2.11, 211., 5),
            [-50., 0., 50., 100., 150., 200., 250.]
        );
    }
    #[test]
    fn labels_turn_scientific_where_r_would() {
        let labels = |v: &[f64]| axis_labels(v, false, false);
        assert_eq!(
            labels(&[0., 1e6, 2e6, 3e6, 4e6]),
            ["0e+00", "1e+06", "2e+06", "3e+06", "4e+06"]
        );
        // As wide either way: R keeps fixed notation.
        assert_eq!(labels(&[0., 2.5e6, 5e6]), ["0", "2500000", "5000000"]);
        assert_eq!(labels(&[0., 2.5e7, 5e7]), ["0.0e+00", "2.5e+07", "5.0e+07"]);
        assert_eq!(labels(&[1e-5, 2e-5]), ["1e-05", "2e-05"]);
        assert_eq!(labels(&[0., 0.5, 1.]), ["0.0", "0.5", "1.0"]);
        assert_eq!(labels(&[0., 50., 100.]), ["0", "50", "100"]);
        // Each value's own sign: -50000 is no wider than 100000.
        assert_eq!(
            labels(&[-50000., 0., 50000., 100000.]),
            ["-50000", "0", "50000", "100000"]
        );
        assert_eq!(
            labels(&[-1e5, -5e4, 0., 5e4, 1e5]),
            ["-1e+05", "-5e+04", "0e+00", "5e+04", "1e+05"]
        );
    }
    #[test]
    fn small_ranges_still_get_breaks() {
        let b = extended_breaks(1e-11, 5e-11, 5);
        assert!(b.len() >= 3, "{b:?}");
        assert_eq!(extended_breaks(2., 2., 5), vec![2.]);
    }

    #[test]
    fn alike_values_fall_in_bins_on_ggplots_grid() {
        let b = bin_breaks(&[1.02, 1.02], 30, None);
        assert!(
            (b[0] - 0.95).abs() < 1e-12 && (b[1] - 1.05).abs() < 1e-12,
            "{b:?}"
        );
    }
}
