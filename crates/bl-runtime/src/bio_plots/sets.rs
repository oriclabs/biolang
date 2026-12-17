//! Sets for BioLang plots.
//!
//! Split out of `plot/mod.rs` without changing behaviour: every figure
//! renders byte for byte as it did before.

use super::*;
use bl_core::bio_core::number_order::NumberOrder;
use bl_core::value::RecordMap;

pub(super) fn builtin_oncoprint(args: Vec<Value>) -> Result<Value> {
    let table = require_table_bp(&args[0], "oncoprint")?;
    let opts = parse_options(&args);
    let fmt = get_opt_str(&opts, "format", "svg").to_string();

    let samples = extract_str_col(table, get_opt_str(&opts, "sample", "sample"))?;
    let genes = extract_str_col(table, get_opt_str(&opts, "gene", "gene"))?;
    let mut_types =
        extract_str_col(table, "type").unwrap_or_else(|_| vec!["mutation".into(); samples.len()]);

    let sample_order: Vec<String> = {
        let mut s = Vec::new();
        for x in &samples {
            if !s.contains(x) {
                s.push(x.clone());
            }
        }
        s
    };
    let gene_order: Vec<String> = {
        let mut g = Vec::new();
        for x in &genes {
            if !g.contains(x) {
                g.push(x.clone());
            }
        }
        g
    };
    let mut grid: HashMap<(usize, usize), String> = HashMap::new();
    for j in 0..samples.len() {
        let si = sample_order.iter().position(|s| s == &samples[j]).unwrap();
        let gi = gene_order.iter().position(|g| g == &genes[j]).unwrap();
        grid.insert((gi, si), mut_types[j].clone());
    }

    let type_colors: HashMap<&str, &str> = [
        ("missense", "#e15759"),
        ("nonsense", "#333"),
        ("frameshift", "#4e79a7"),
        ("splice", "#76b7b2"),
        ("mutation", "#e15759"),
    ]
    .into();

    if fmt == "svg" {
        // The mutation types in the order first seen, each with its colour:
        // the usual one for a known type, otherwise the next palette colour.
        // A named palette colours every type.
        let theme = plot_theme(&opts);
        let mut type_order: Vec<String> = Vec::new();
        for mt in &mut_types {
            if !type_order.contains(mt) {
                type_order.push(mt.clone());
            }
        }
        let mut type_fill: HashMap<String, String> = HashMap::new();
        if theme.palette.is_some() {
            for (index, mt) in type_order.iter().enumerate() {
                let colour = theme.category(index, type_order.len(), PALETTE[0]);
                type_fill.insert(mt.clone(), colour.to_string());
            }
        } else {
            for mt in &type_order {
                if let Some(colour) = type_colors.get(mt.as_str()) {
                    type_fill.insert(mt.clone(), (*colour).to_string());
                }
            }
            // The other types take palette colours no type already has.
            let mut spare = PALETTE
                .iter()
                .filter(|colour| !type_colors.values().any(|used| used == *colour));
            for mt in &type_order {
                if !type_fill.contains_key(mt) {
                    let colour = spare.next().copied().unwrap_or("#999999");
                    type_fill.insert(mt.clone(), colour.to_string());
                }
            }
        }
        let cell = 12.0;
        let label_size = 9.0;
        let widest_sample = sample_order
            .iter()
            .map(|name| estimate_text_width(name, label_size))
            .fold(0.0, f64::max);
        let widest_type = type_order
            .iter()
            .map(|name| estimate_text_width(name, theme.legend_size))
            .fold(0.0, f64::max);
        // Sample names run down at 45 degrees below the grid; the key of
        // mutation types stands to its right.
        let bottom = (widest_sample * 0.72 + 18.0).clamp(40.0, 160.0);
        let right = (widest_type + 40.0).clamp(80.0, 220.0);
        let w = get_opt_f64(
            &opts,
            "width",
            (sample_order.len() as f64 * cell + 100.0 + right).max(400.0),
        );
        let h = get_opt_f64(
            &opts,
            "height",
            (gene_order.len() as f64 * cell + 40.0 + bottom)
                .max(200.0)
                .max(type_order.len() as f64 * 16.0 + 60.0 + bottom),
        );
        let mut c = themed_canvas(w, h, &opts);
        c.margin.left = 100.0;
        c.margin.right = right.min(w * 0.45);
        c.margin.bottom = bottom.min(h * 0.5);
        let cw = c.plot_width() / sample_order.len().max(1) as f64;
        let ch = c.plot_height() / gene_order.len().max(1) as f64;
        for gi in 0..gene_order.len() {
            let y = c.margin.top + gi as f64 * ch;
            c.add_text(
                c.margin.left - 3.0,
                y + ch / 2.0 + 4.0,
                &gene_order[gi],
                "end",
                10.0,
            );
            for si in 0..sample_order.len() {
                let x = c.margin.left + si as f64 * cw;
                c.add_rect(x, y, cw - 1.0, ch - 1.0, "#f0f0f0");
                if let Some(mt) = grid.get(&(gi, si)) {
                    c.add_rect(
                        x,
                        y + ch * 0.15,
                        cw - 1.0,
                        ch * 0.7,
                        type_fill.get(mt).map_or("#e15759", String::as_str),
                    );
                }
            }
        }
        let label_y = c.margin.top + c.plot_height() + 8.0;
        let step = (8.0 / cw.max(1.0)).ceil().max(1.0) as usize;
        for (si, sample) in sample_order.iter().enumerate().step_by(step) {
            let x = c.margin.left + (si as f64 + 0.5) * cw;
            c.add_text_rotated(x, label_y, sample, 45.0, "start", label_size);
        }
        let legend_x = c.margin.left + c.plot_width() + 14.0;
        let legend_size = theme.legend_size;
        c.elements
            .push(r#"<g data-biolang-legend="mutation type">"#.to_string());
        for (index, mt) in type_order.iter().enumerate() {
            let y = c.margin.top + 10.0 + 16.0 * index as f64;
            c.add_rect(legend_x, y - 8.0, 10.0, 10.0, &type_fill[mt]);
            c.add_text(legend_x + 15.0, y + 1.0, mt, "start", legend_size);
        }
        c.elements.push("</g>".to_string());
        finish_themed_canvas(&mut c, &opts, "OncoPrint");
        return Ok(Value::Str(c.render()));
    }

    let max_gl = gene_order.iter().map(|g| g.len()).max().unwrap_or(4);
    let mut out = String::from("  OncoPrint\n");
    for gi in 0..gene_order.len() {
        out.push_str(&format!("  {:>w$}  ", gene_order[gi], w = max_gl));
        for si in 0..sample_order.len() {
            out.push(if grid.contains_key(&(gi, si)) {
                '█'
            } else {
                '·'
            });
        }
        out.push('\n');
    }
    write_output(&out);
    Ok(Value::Nil)
}

// ── 14. venn ────────────────────────────────────────────────────

/// The named sets of a record, each field a List or a Set. Any other field
/// was read as an empty set, so a record of Sets drew every count as 0.
/// The sets of a Venn diagram or UpSet plot as the number of items in each
/// region, indexed by the sets the region is in (bit i for set i).
pub(super) struct SetRegions {
    pub(super) names: Vec<String>,
    pub(super) counts: Vec<usize>,
}

impl SetRegions {
    /// How many items a set holds, in every region it is part of.
    pub(super) fn size(&self, set: usize) -> usize {
        self.counts
            .iter()
            .enumerate()
            .filter(|(mask, _)| mask & (1 << set) != 0)
            .fold(0usize, |sum, (_, count)| sum.saturating_add(*count))
    }
}

/// Sets given as a Record of Lists or Sets of items, or as the count of each
/// region by the names of its sets joined with &, as UpSetR's fromExpression
/// takes them: {a: 15927, "a&b": 17083, ...}. The `sets` option, a List of the
/// names, orders them; otherwise they come as first named.
pub(super) fn set_regions(value: &Value, opts: &RecordMap, func: &str) -> Result<SetRegions> {
    let fail = |message: String| BioLangError::type_error(format!("{func}(): {message}"), None);
    // A table of membership, one true/false (or 1/0) column per set and a row per
    // item, as UpSetR's binary data frames and interval_membership give.
    if let Value::Table(t) = value {
        let flag = |v: &Value| match v {
            Value::Bool(b) => Some(*b),
            Value::Int(0) => Some(false),
            Value::Int(1) => Some(true),
            _ => None,
        };
        let names: Vec<String> = match opts.get("sets") {
            Some(Value::List(given)) => given
                .iter()
                .map(|v| match v {
                    Value::Str(s) => Ok(s.to_string()),
                    other => Err(fail(format!(
                        "sets must name columns, got {}",
                        other.type_of()
                    ))),
                })
                .collect::<Result<_>>()?,
            _ => t
                .columns
                .iter()
                .enumerate()
                // interval_membership's counts are 1 in every row when no peaks overlap: they are not sets.
                .filter(|(c, name)| {
                    !matches!(name.as_str(), "n_sets" | "n_intervals")
                        && !t.rows.is_empty()
                        && t.rows.iter().all(|r| flag(&r[*c]).is_some())
                })
                .map(|(_, name)| name.clone())
                .collect(),
        };
        if names.len() > 20 {
            return Err(fail("at most 20 sets can be drawn".into()));
        }
        let columns: Vec<usize> = names
            .iter()
            .map(|n| {
                t.columns
                    .iter()
                    .position(|c| c == n)
                    .ok_or_else(|| fail(format!("there is no column '{n}'")))
            })
            .collect::<Result<_>>()?;
        let mut counts = vec![0usize; 1 << names.len()];
        for row in t.rows.iter() {
            let mut mask = 0;
            for (k, &c) in columns.iter().enumerate() {
                match flag(&row[c]) {
                    Some(true) => mask |= 1 << k,
                    Some(false) => {}
                    None => {
                        return Err(fail(format!(
                            "column '{}' must hold true/false or 1/0, not {}",
                            names[k], row[c]
                        )))
                    }
                }
            }
            counts[mask] += 1;
        }
        return Ok(SetRegions { names, counts });
    }
    let Value::Record(map) = value else {
        return Err(fail(format!(
            "takes a Record of Lists or Sets, a Record of counts such as {{a: 10, \"a&b\": 4}}, or a Table of true/false columns; got {}",
            value.type_of()
        )));
    };
    let count = |v: &Value| match v {
        Value::Int(n) if *n >= 0 => Some(*n as usize),
        Value::Float(f) if *f >= 0.0 && f.fract() == 0.0 && f.is_finite() => Some(*f as usize),
        _ => None,
    };
    let counted = !map.is_empty()
        && map
            .values()
            .all(|v| matches!(v, Value::Int(_) | Value::Float(_)));
    let mut names: Vec<String> = Vec::new();
    let mut regions: Vec<(usize, usize)> = Vec::new();
    if counted {
        for (key, v) in map.iter() {
            let n = count(v).ok_or_else(|| {
                fail(format!(
                    "the count of '{key}' must be a whole number, 0 or more"
                ))
            })?;
            let mut mask = 0usize;
            for part in key.split('&').map(str::trim) {
                if part.is_empty() {
                    return Err(fail(format!("'{key}' has an empty set name")));
                }
                let at = names.iter().position(|v| v == part).unwrap_or_else(|| {
                    names.push(part.to_string());
                    names.len() - 1
                });
                if at >= 20 {
                    return Err(fail("at most 20 sets can be drawn".into()));
                }
                if mask & (1 << at) != 0 {
                    return Err(fail(format!("'{key}' names '{part}' twice")));
                }
                mask |= 1 << at;
            }
            regions.push((mask, n));
        }
    } else {
        if map.len() > 20 {
            return Err(fail("at most 20 sets can be drawn".into()));
        }
        let mut where_: HashMap<String, usize> = HashMap::new();
        for (k, (name, field)) in map.iter().enumerate() {
            names.push(name.clone());
            let items: &[Value] = match field {
                Value::List(items) => items,
                Value::Set(items) => items,
                other => {
                    return Err(fail(format!(
                        "field '{name}' is {}, not a List or Set of items or a count",
                        other.type_of()
                    )))
                }
            };
            for item in items {
                *where_.entry(format!("{item}")).or_default() |= 1 << k;
            }
        }
        regions.extend(where_.into_values().map(|mask| (mask, 1)));
    }
    // An order of the user's: each set's new place.
    let place: Vec<usize> = match opts.get("sets") {
        None | Some(Value::Nil) => (0..names.len()).collect(),
        Some(Value::List(given)) => {
            let given: Vec<String> = given
                .iter()
                .map(|v| match v {
                    Value::Str(s) => Ok(s.to_string()),
                    other => Err(fail(format!(
                        "sets must name the sets, got {}",
                        other.type_of()
                    ))),
                })
                .collect::<Result<_>>()?;
            let mut sorted = given.clone();
            sorted.sort();
            let mut known = names.clone();
            known.sort();
            if sorted != known {
                return Err(fail(format!(
                    "sets must name each of {} once",
                    names.join(", ")
                )));
            }
            let place = names
                .iter()
                .map(|n| given.iter().position(|g| g == n).unwrap())
                .collect();
            names = given;
            place
        }
        Some(other) => {
            return Err(fail(format!(
                "sets must be a List of names, got {}",
                other.type_of()
            )))
        }
    };
    let mut counts = vec![0usize; 1 << names.len()];
    for (mask, n) in regions {
        let moved: usize = (0..place.len())
            .filter(|k| mask & (1 << k) != 0)
            .map(|k| 1 << place[k])
            .sum();
        counts[moved] = counts[moved].saturating_add(n);
    }
    Ok(SetRegions { names, counts })
}

/// A value made safe for an SVG attribute.
fn attr_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// A colour per set: one colour for all, or a List with one for each.
fn set_colours(opts: &RecordMap, key: &str, n: usize, func: &str) -> Result<Option<Vec<String>>> {
    let fail = || {
        BioLangError::type_error(
            format!("{func}(): {key} must be a colour, or a List of at least {n} colours"),
            None,
        )
    };
    match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Str(c)) => Ok(Some(vec![c.to_string(); n])),
        Some(Value::List(items)) if items.len() >= n => items
            .iter()
            .map(|v| match v {
                Value::Str(c) => Ok(c.to_string()),
                _ => Err(fail()),
            })
            .collect::<Result<Vec<_>>>()
            .map(Some),
        Some(_) => Err(fail()),
    }
}

/// A circle or ellipse of a Venn diagram, in units of a circle's radius: its
/// centre, its semi-axes, and its tilt in degrees as SVG turns it.
struct VennShape {
    x: f64,
    y: f64,
    rx: f64,
    ry: f64,
    tilt: f64,
}

impl VennShape {
    /// How far out a point is, in the shape's own axes: 1 on the edge.
    fn reach(&self, px: f64, py: f64) -> f64 {
        let (sin, cos) = self.tilt.to_radians().sin_cos();
        let (dx, dy) = (px - self.x, py - self.y);
        let u = dx * cos + dy * sin;
        let v = -dx * sin + dy * cos;
        ((u / self.rx).powi(2) + (v / self.ry).powi(2)).sqrt()
    }

    fn contains(&self, px: f64, py: f64) -> bool {
        self.reach(px, py) < 1.0
    }

    /// About how far a point is from the edge.
    fn depth(&self, px: f64, py: f64) -> f64 {
        (self.reach(px, py) - 1.0).abs() * self.rx.min(self.ry)
    }

    /// Half the width and half the height of the box around the shape.
    fn half_extent(&self) -> (f64, f64) {
        let (sin, cos) = self.tilt.to_radians().sin_cos();
        (
            (self.rx * cos).hypot(self.ry * sin),
            (self.rx * sin).hypot(self.ry * cos),
        )
    }
}

/// The shapes for two, three or four sets, placed so that every region of
/// the diagram exists. Four circles cannot do that, so four sets are drawn
/// as four tilted ellipses.
fn venn_layout(n: usize) -> Vec<VennShape> {
    let circle = |x: f64, y: f64| VennShape {
        x,
        y,
        rx: 1.0,
        ry: 1.0,
        tilt: 0.0,
    };
    match n {
        2 => vec![circle(-0.55, 0.0), circle(0.55, 0.0)],
        3 => vec![circle(-0.52, -0.3), circle(0.52, -0.3), circle(0.0, 0.6)],
        _ => [
            (-0.6, 0.12, -135.0),
            (0.0, -0.28, -135.0),
            (0.0, -0.28, -45.0),
            (0.6, 0.12, -45.0),
        ]
        .into_iter()
        .map(|(x, y, tilt)| VennShape {
            x,
            y,
            rx: 1.44,
            ry: 0.9,
            tilt,
        })
        .collect(),
    }
}

/// Where a set's name goes: outside its shape, away from the others.
fn venn_name_point(shape: &VennShape, n: usize) -> (f64, f64) {
    match n {
        2 => (shape.x + shape.x.signum() * 0.5, shape.y - 1.12),
        3 => {
            let length = shape.x.hypot(shape.y);
            let (ux, uy) = (shape.x / length, shape.y / length);
            let below = if uy > 0.0 { 0.15 } else { 0.0 };
            (shape.x + ux * 1.15, shape.y + uy * 1.15 + below)
        }
        // Past the upper end of the ellipse's long axis.
        _ => {
            let (sin, cos) = shape.tilt.to_radians().sin_cos();
            let (dx, dy) = if sin > 0.0 { (-cos, -sin) } else { (cos, sin) };
            let reach = shape.rx + 0.12;
            (shape.x + dx * reach, shape.y + dy * reach)
        }
    }
}

/// Where to write each region's count, indexed by which sets the region is
/// in (bit i for set i): the point of the region furthest from any edge,
/// found on a grid. The A∩B count was written at the centre whatever the
/// number of sets, and no other region had one.
fn venn_label_points(shapes: &[VennShape]) -> Vec<Option<(f64, f64)>> {
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for shape in shapes {
        let (ex, ey) = shape.half_extent();
        x0 = x0.min(shape.x - ex);
        x1 = x1.max(shape.x + ex);
        y0 = y0.min(shape.y - ey);
        y1 = y1.max(shape.y + ey);
    }
    let steps = 240;
    let mut best: Vec<Option<(f64, f64, f64)>> = vec![None; 1 << shapes.len()];
    for i in 0..=steps {
        for j in 0..=steps {
            let x = x0 + (x1 - x0) * i as f64 / steps as f64;
            let y = y0 + (y1 - y0) * j as f64 / steps as f64;
            let mask: usize = shapes
                .iter()
                .enumerate()
                .filter(|(_, shape)| shape.contains(x, y))
                .map(|(k, _)| 1 << k)
                .sum();
            if mask == 0 {
                continue;
            }
            let depth = shapes
                .iter()
                .map(|shape| shape.depth(x, y))
                .fold(f64::INFINITY, f64::min);
            if best[mask].is_none_or(|(deepest, _, _)| depth > deepest) {
                best[mask] = Some((depth, x, y));
            }
        }
    }
    best.into_iter()
        .map(|point| point.map(|(_, x, y)| (x, y)))
        .collect()
}

pub(super) fn builtin_venn(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let fmt = get_opt_str(&opts, "format", "svg").to_string();

    let regions = set_regions(&args[0], &opts, "venn")?;
    let n = regions.names.len();
    if !(2..=4).contains(&n) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "venn() needs 2-4 sets",
            None,
        ));
    }
    let names: Vec<&str> = regions.names.iter().map(String::as_str).collect();

    if fmt == "svg" {
        let w = get_opt_f64(&opts, "width", 500.0);
        let h = get_opt_f64(&opts, "height", 400.0);
        let mut c = themed_canvas(w, h, &opts);
        // Each set's fill, outline and name colour, as VennDiagram's fill, col and
        // cat.col; the outline follows the fill unless given.
        let fills = set_colours(&opts, "fill", n, "venn")?.unwrap_or_else(|| {
            ["#4e79a7", "#e15759", "#59a14f", "#edc948"][..n]
                .iter()
                .map(|v| v.to_string())
                .collect()
        });
        let borders = set_colours(&opts, "border", n, "venn")?.unwrap_or_else(|| fills.clone());
        let name_colours = set_colours(&opts, "name_colors", n, "venn")?;
        let opacity = get_opt_f64(&opts, "opacity", 0.25);
        let line_width = get_opt_f64(&opts, "line_width", 2.0);
        let name_size = get_opt_f64(&opts, "name_size", 12.0);
        let count_size = get_opt_f64(&opts, "count_size", 14.0);
        if !(0.0..=1.0).contains(&opacity)
            || !(line_width >= 0.0)
            || !(name_size > 0.0)
            || !(count_size > 0.0)
        {
            return Err(BioLangError::type_error(
                "venn(): opacity must be from 0 to 1, line_width 0 or more, name_size and count_size above 0",
                None,
            ));
        }
        // Without a title the diagram takes the whole page, as VennDiagram's does.
        if get_opt_str(&opts, "title", "x").is_empty() {
            c.margin.top = 10.0;
            c.margin.bottom = 10.0;
            c.margin.left = 10.0;
            c.margin.right = 10.0;
        }
        let shapes = venn_layout(n);
        let name_points: Vec<(f64, f64)> = shapes
            .iter()
            .map(|shape| venn_name_point(shape, n))
            .collect();

        // Fit the shapes and their names to the plot area.
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for shape in &shapes {
            let (ex, ey) = shape.half_extent();
            x0 = x0.min(shape.x - ex);
            x1 = x1.max(shape.x + ex);
            y0 = y0.min(shape.y - ey);
            y1 = y1.max(shape.y + ey);
        }
        for &(x, y) in &name_points {
            x0 = x0.min(x - 0.3);
            x1 = x1.max(x + 0.3);
            y0 = y0.min(y - 0.2);
            y1 = y1.max(y + 0.05);
        }
        let scale = (c.plot_width() / (x1 - x0)).min(c.plot_height() / (y1 - y0));
        let left = c.margin.left + (c.plot_width() - (x1 - x0) * scale) / 2.0;
        let top = c.margin.top + (c.plot_height() - (y1 - y0) * scale) / 2.0;
        let at = |x: f64, y: f64| (left + (x - x0) * scale, top + (y - y0) * scale);

        for (j, shape) in shapes.iter().enumerate() {
            let (cx, cy) = at(shape.x, shape.y);
            // The fill alone is see-through, so the outline stays solid.
            let style = format!(
                r#"fill="{}" fill-opacity="{opacity}" stroke="{}" stroke-width="{line_width}""#,
                attr_text(&fills[j]),
                attr_text(&borders[j])
            );
            c.elements.push(if shape.tilt == 0.0 && shape.rx == shape.ry {
                format!(
                    r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{:.1}" {style} />"#,
                    shape.rx * scale
                )
            } else {
                format!(
                    r#"<ellipse cx="{cx:.1}" cy="{cy:.1}" rx="{:.1}" ry="{:.1}" transform="rotate({:.1} {cx:.1} {cy:.1})" {style} />"#,
                    shape.rx * scale,
                    shape.ry * scale,
                    shape.tilt
                )
            });
            let (nx, ny) = at(name_points[j].0, name_points[j].1);
            match &name_colours {
                Some(colours) => c.add_text_styled(
                    nx,
                    ny,
                    names[j],
                    "middle",
                    name_size,
                    "normal",
                    &attr_text(&colours[j]),
                ),
                None => c.add_text(nx, ny, names[j], "middle", name_size),
            }
        }

        // The count of each region: the items in exactly those sets.
        let region_counts = &regions.counts;
        for (mask, point) in venn_label_points(&shapes).into_iter().enumerate() {
            if let Some((x, y)) = point {
                let (x, y) = at(x, y);
                c.add_text(
                    x,
                    y + count_size * 0.3,
                    &region_counts[mask].to_string(),
                    "middle",
                    count_size,
                );
            }
        }
        finish_themed_canvas(&mut c, &opts, "Venn Diagram");
        return Ok(Value::Str(c.render()));
    }

    let mut out = String::from("  Venn Diagram\n");
    for (i, name) in names.iter().enumerate() {
        out.push_str(&format!("  {name}: {} items\n", regions.size(i)));
    }
    out.push('\n');
    let within = |bits: usize| -> usize {
        regions
            .counts
            .iter()
            .enumerate()
            .filter(|(mask, _)| mask & bits == bits)
            .fold(0usize, |sum, (_, c)| sum.saturating_add(*c))
    };
    for i in 0..n {
        for j in (i + 1)..n {
            out.push_str(&format!(
                "  {} ∩ {} = {}\n",
                names[i],
                names[j],
                within((1 << i) | (1 << j))
            ));
        }
    }
    out.push_str(&format!("  All: {} shared\n", within((1 << n) - 1)));
    write_output(&out);
    Ok(Value::Nil)
}

// ── 15. upset ───────────────────────────────────────────────────

pub(super) fn builtin_upset(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let fmt = get_opt_str(&opts, "format", "svg").to_string();

    let regions = set_regions(&args[0], &opts, "upset")?;
    let n = regions.names.len();
    if n < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "upset() needs >= 2 sets",
            None,
        ));
    }
    let sets: Vec<(String, ())> = regions.names.iter().map(|v| (v.clone(), ())).collect();
    let mut combos: Vec<(Vec<bool>, usize)> = regions
        .counts
        .iter()
        .enumerate()
        .filter(|(mask, count)| *mask > 0 && **count > 0)
        .map(|(mask, count)| ((0..n).map(|i| mask & (1 << i) != 0).collect(), *count))
        .collect();
    combos.sort_by(|a, b| b.1.cmp(&a.1));

    if fmt == "svg" {
        let w = get_opt_f64(&opts, "width", 600.0);
        let h = get_opt_f64(&opts, "height", 400.0);
        let mut c = themed_canvas(w, h, &opts);
        c.margin.left = 100.0;
        c.margin.bottom = 80.0;
        let nc = combos.len().min(20);
        let bar_area_h = c.plot_height() * 0.6;
        let dot_area_h = c.plot_height() * 0.4;
        let bar_w = c.plot_width() / nc as f64;
        let max_count = combos.iter().map(|(_, c)| *c).max().unwrap_or(1) as f64;
        for (ci, (membership, count)) in combos.iter().take(nc).enumerate() {
            let x = c.margin.left + ci as f64 * bar_w + bar_w * 0.15;
            let bw = bar_w * 0.7;
            let bh = (*count as f64 / max_count) * bar_area_h;
            c.add_rect(x, c.margin.top + bar_area_h - bh, bw, bh, PALETTE[0]);
            c.add_text(
                x + bw / 2.0,
                c.margin.top + bar_area_h - bh - 5.0,
                &count.to_string(),
                "middle",
                9.0,
            );
            // Dot matrix
            let dot_top = c.margin.top + bar_area_h + 10.0;
            for (si, &active) in membership.iter().enumerate() {
                let dy = dot_top + si as f64 * (dot_area_h / n as f64);
                let dx = x + bw / 2.0;
                c.add_circle(dx, dy + 5.0, 4.0, if active { "#333" } else { "#ddd" });
            }
        }
        // Set labels
        let dot_top = c.margin.top + bar_area_h + 10.0;
        for (si, (name, _)) in sets.iter().enumerate() {
            let y = dot_top + si as f64 * (dot_area_h / n as f64) + 9.0;
            c.add_text(c.margin.left - 5.0, y, name, "end", 10.0);
        }
        finish_themed_canvas(&mut c, &opts, "UpSet Plot");
        return Ok(Value::Str(c.render()));
    }

    let max_name = sets.iter().map(|(n, _)| n.len()).max().unwrap_or(4);
    let nc = combos.len().min(15);
    let max_count = combos.iter().map(|(_, c)| *c).max().unwrap_or(1);
    let mut out = String::from("  UpSet Plot\n");
    // Bar row
    out.push_str(&format!("  {:>w$}  ", "count", w = max_name));
    for (_, count) in combos.iter().take(nc) {
        let _bar_len = (*count as f64 / max_count as f64 * 5.0).ceil() as usize;
        out.push_str(&format!("{:>3} ", count));
    }
    out.push('\n');
    // Dot matrix
    for (si, (name, _)) in sets.iter().enumerate() {
        out.push_str(&format!("  {:>w$}  ", name, w = max_name));
        for (membership, _) in combos.iter().take(nc) {
            out.push_str(if membership[si] { " ●  " } else { " ·  " });
        }
        out.push('\n');
    }
    write_output(&out);
    Ok(Value::Nil)
}

// ── 16. sequence_logo ───────────────────────────────────────────

pub(super) fn builtin_sequence_logo(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let fmt = get_opt_str(&opts, "format", "svg").to_string();

    let seqs: Vec<String> = match &args[0] {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Str(s) => s.clone(),
                Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => seq.data.clone(),
                _ => String::new(),
            })
            .filter(|s| !s.is_empty())
            .collect(),
        _ => {
            return Err(BioLangError::type_error(
                "sequence_logo() requires List of sequences",
                None,
            ))
        }
    };
    if seqs.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "sequence_logo() empty input",
            None,
        ));
    }
    let seq_len = seqs[0].len();
    let n = seqs.len() as f64;
    let is_dna = seqs[0].chars().all(|c| "ACGTUacgtu".contains(c));
    let alphabet_size: f64 = if is_dna { 4.0 } else { 20.0 };
    let max_bits = alphabet_size.log2();

    // Compute per-position information content
    let mut positions: Vec<Vec<(char, f64)>> = Vec::new(); // (char, height) per position
    for pos in 0..seq_len {
        let mut counts: std::collections::BTreeMap<char, f64> = std::collections::BTreeMap::new();
        for seq in &seqs {
            if let Some(ch) = seq.chars().nth(pos) {
                *counts.entry(ch.to_ascii_uppercase()).or_insert(0.0) += 1.0;
            }
        }
        let entropy: f64 = counts
            .values()
            .map(|&c| {
                let p = c / n;
                if p > 0.0 {
                    -p * p.log2()
                } else {
                    0.0
                }
            })
            .sum();
        let ic = max_bits - entropy;
        let mut chars: Vec<(char, f64)> =
            counts.iter().map(|(&ch, &c)| (ch, (c / n) * ic)).collect();
        chars.sort_by(|a, b| a.1.order(&b.1));
        positions.push(chars);
    }

    if fmt == "svg" {
        let w = get_opt_f64(&opts, "width", (seq_len as f64 * 30.0 + 80.0).min(1200.0));
        let h = get_opt_f64(&opts, "height", 200.0);
        let mut c = themed_canvas(w, h, &opts);
        let col_w = c.plot_width() / seq_len as f64;
        let y_scale = Scale {
            domain: (0.0, max_bits),
            range: (c.margin.top + c.plot_height(), c.margin.top),
        };
        let char_colors: HashMap<char, &str> = [
            ('A', "#4caf50"),
            ('T', "#f44336"),
            ('U', "#f44336"),
            ('G', "#ff9800"),
            ('C', "#2196f3"),
        ]
        .into();
        for (pos, chars) in positions.iter().enumerate() {
            let x = c.margin.left + pos as f64 * col_w;
            let mut y_bottom = y_scale.map(0.0);
            for &(ch, height) in chars {
                let _y_top = y_scale.map(height);
                let letter_h = y_bottom - y_scale.map(height);
                if letter_h > 1.0 {
                    let color = char_colors.get(&ch).copied().unwrap_or("#333");
                    let font_size = (letter_h * 0.9).min(col_w * 0.9);
                    let escaped = format!("{ch}");
                    c.elements.push(format!(
                        r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="{font_size:.0}" font-family="monospace" font-weight="bold" fill="{color}">{escaped}</text>"#,
                        x + col_w / 2.0, y_bottom
                    ));
                }
                y_bottom -= letter_h;
            }
        }
        let dy = Scale {
            domain: (0.0, max_bits),
            range: (0.0, max_bits),
        };
        c.draw_y_axis(&dy, "bits");
        finish_themed_canvas(&mut c, &opts, "Sequence Logo");
        return Ok(Value::Str(c.render()));
    }

    // ASCII logo: show top char per position with height indicator
    let mut out = String::from("  Sequence Logo\n  ");
    for chars in positions.iter() {
        if let Some(&(ch, _)) = chars.last() {
            out.push(ch);
        } else {
            out.push(' ');
        }
    }
    out.push_str("\n  ");
    for chars in positions.iter() {
        let total_ic: f64 = chars.iter().map(|(_, h)| h).sum();
        let bar = if total_ic > max_bits * 0.75 {
            '█'
        } else if total_ic > max_bits * 0.5 {
            '▄'
        } else if total_ic > max_bits * 0.25 {
            '▂'
        } else {
            '▁'
        };
        out.push(bar);
    }
    out.push_str(&format!("\n  (n={}, len={})\n", seqs.len(), seq_len));
    write_output(&out);
    Ok(Value::Nil)
}

// ── 17. phylo_tree ──────────────────────────────────────────────

#[derive(Clone)]
pub(super) struct TreeNode {
    id: usize,
    name: String,
    branch_len: f64,
    children: Vec<TreeNode>,
}

pub(super) fn parse_newick(s: &str) -> Result<TreeNode> {
    let text = without_newick_comments(s);
    let text = text.trim().trim_end_matches(';');
    let (node, end) = parse_newick_node(text.as_bytes(), 0)?;
    let rest = String::from_utf8_lossy(&text.as_bytes()[end..]);
    if !rest.trim().is_empty() {
        return Err(BioLangError::type_error(
            format!(
                "phylo_tree(): the tree ends before '{}'",
                rest.chars().take(20).collect::<String>()
            ),
            None,
        ));
    }
    Ok(node)
}

/// Newick text without its comments, such as `[&&NHX:S=human]`. A bracket in a
/// quoted name is part of the name.
fn without_newick_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut quoted, mut comment) = (false, false);
    for letter in text.chars() {
        if comment {
            comment = letter != ']';
        } else if letter == '[' && !quoted {
            comment = true;
        } else {
            if letter == '\'' && (quoted || out.trim_end().ends_with(['(', ',', ')'])) {
                quoted = !quoted;
            }
            out.push(letter);
        }
    }
    out
}

pub(super) fn parse_newick_node(data: &[u8], mut pos: usize) -> Result<(TreeNode, usize)> {
    let mut children = Vec::new();
    while pos < data.len() && data[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos < data.len() && data[pos] == b'(' {
        pos += 1; // skip '('
        loop {
            let (child, new_pos) = parse_newick_node(data, pos)?;
            children.push(child);
            pos = new_pos;
            if pos >= data.len() || data[pos] != b',' {
                break;
            }
            pos += 1; // skip ','
        }
        if pos < data.len() && data[pos] == b')' {
            pos += 1;
        }
    }
    // Parse name
    let mut name = Vec::new();
    let mut quote = false;
    while pos < data.len() && (quote || !b",):;".contains(&data[pos])) {
        if data[pos] == b'\'' {
            // Two quotes inside a quoted name stand for one.
            if quote && data.get(pos + 1) == Some(&b'\'') {
                name.push(b'\'');
                pos += 1;
            } else if quote {
                quote = false;
            } else if name.iter().all(u8::is_ascii_whitespace) {
                // Only at the start of a name; that of O'Brien is a letter.
                quote = true;
            } else {
                name.push(b'\'');
            }
        } else {
            name.push(data[pos]);
        }
        pos += 1;
    }
    if quote {
        return Err(BioLangError::type_error(
            "phylo_tree(): a quoted name does not end",
            None,
        ));
    }
    let name = String::from_utf8_lossy(&name);
    // Parse branch length
    let mut bl = 0.0;
    if pos < data.len() && data[pos] == b':' {
        pos += 1;
        let start = pos;
        while pos < data.len() && !b",();".contains(&data[pos]) {
            pos += 1;
        }
        let length = String::from_utf8_lossy(&data[start..pos]);
        let length = length.trim();
        if !length.is_empty() {
            bl = length
                .parse()
                .ok()
                .filter(|v: &f64| v.is_finite())
                .ok_or_else(|| {
                    BioLangError::type_error(
                        format!("phylo_tree(): the branch length '{length}' is not a number"),
                        None,
                    )
                })?;
        }
    }
    Ok((
        TreeNode {
            id: 0,
            name: name.trim().to_string(),
            branch_len: bl,
            children,
        },
        pos,
    ))
}

/// The table of nw_parse() and the functions that change trees, as Newick.
#[cfg(feature = "builtins-genetics")]
fn tables_as_newick(value: &mut Value) -> Result<()> {
    let newick = |v: &Value| -> Result<Value> {
        let tree = crate::tree_ops::read_tree(v, "phylo_tree")?;
        Ok(Value::Str(tree.newick()))
    };
    match value {
        Value::Table(_) => *value = newick(value)?,
        Value::List(items) if items.iter().any(|v| matches!(v, Value::Table(_))) => {
            let all = items
                .iter()
                .map(|v| match v {
                    Value::Table(_) => newick(v),
                    other => Ok(other.clone()),
                })
                .collect::<Result<Vec<_>>>()?;
            *value = Value::List(all.into());
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn builtin_phylo_tree(mut args: Vec<Value>) -> Result<Value> {
    #[cfg(feature = "builtins-genetics")]
    tables_as_newick(&mut args[0])?;
    let opts = parse_options(&args);
    let fmt = get_opt_str(&opts, "format", "svg").to_string();

    if fmt == "svg" {
        let w = get_opt_f64(&opts, "width", 600.0);
        let h = get_opt_f64(&opts, "height", 400.0);
        let mut c = themed_canvas(w, h, &opts);
        // A list of records is the tree neighbor_joining() returns; a list of
        // strings is several Newick trees to draw side by side.
        let is_node_list = matches!(&args[0], Value::List(values) if matches!(values.first(), Some(Value::Record(_))));
        if is_node_list {
            let newick = crate::bio_ops::nodes_to_newick(&args[0])?;
            let root = parse_numbered_newick(&newick)?;
            render_phylo_single(&mut c, &root, &opts)?;
        } else if let Value::List(values) = &args[0] {
            render_phylo_facets(&mut c, values, &opts)?;
        } else {
            let newick = args[0].as_str().ok_or_else(|| {
                BioLangError::type_error(
                    "phylo_tree() requires a Newick Str, a List of Newick strings, or the tree neighbor_joining() returns",
                    None,
                )
            })?;
            let root = parse_numbered_newick(newick)?;
            render_phylo_single(&mut c, &root, &opts)?;
        }
        let title = get_opt_str(&opts, "title", "Phylogenetic Tree");
        if !title.is_empty() {
            c.draw_title(title);
        }
        c.draw_subtitle(get_opt_str(&opts, "subtitle", ""));
        c.draw_caption(get_opt_str(&opts, "caption", ""));
        return Ok(Value::Str(c.render()));
    }

    let from_nodes;
    let newick = if matches!(&args[0], Value::List(values) if matches!(values.first(), Some(Value::Record(_))))
    {
        from_nodes = crate::bio_ops::nodes_to_newick(&args[0])?;
        from_nodes.as_str()
    } else {
        args[0].as_str().ok_or_else(|| {
            BioLangError::type_error("phylo_tree() ASCII output requires a Newick Str", None)
        })?
    };
    let root = parse_newick(newick)?;

    let mut out = String::from("  Phylogenetic Tree\n");
    render_tree_ascii(&root, &mut out, "", true);
    write_output(&out);
    Ok(Value::Nil)
}

#[derive(Clone, Debug)]
struct PhyloPoint {
    id: usize,
    name: String,
    x: f64,
    y: f64,
    leaf: bool,
    min_y: f64,
    max_y: f64,
}

#[derive(Clone, Debug)]
struct PhyloLayout {
    // In order of id, so that the same tree gives the same file every time.
    points: BTreeMap<usize, PhyloPoint>,
    edges: Vec<(usize, usize)>,
    max_x: f64,
    leaf_count: usize,
}

fn parse_numbered_newick(newick: &str) -> Result<TreeNode> {
    let mut root = parse_newick(newick)?;
    let leaves = count_leaves(&root);
    let mut tip_id = 1usize;
    let mut internal_id = leaves + 1;
    assign_tree_ids(&mut root, &mut tip_id, &mut internal_id);
    Ok(root)
}

fn assign_tree_ids(node: &mut TreeNode, tip_id: &mut usize, internal_id: &mut usize) {
    if node.children.is_empty() {
        node.id = *tip_id;
        *tip_id += 1;
        return;
    }
    node.id = *internal_id;
    *internal_id += 1;
    for child in &mut node.children {
        assign_tree_ids(child, tip_id, internal_id);
    }
}

fn tree_height_edges(node: &TreeNode) -> usize {
    if node.children.is_empty() {
        0
    } else {
        1 + node
            .children
            .iter()
            .map(tree_height_edges)
            .max()
            .unwrap_or(0)
    }
}

fn has_branch_lengths(node: &TreeNode) -> bool {
    node.branch_len != 0.0 || node.children.iter().any(has_branch_lengths)
}

fn collect_tip_names(node: &TreeNode, names: &mut Vec<String>) {
    if node.children.is_empty() {
        names.push(node.name.clone());
    } else {
        for child in &node.children {
            collect_tip_names(child, names);
        }
    }
}

fn requested_tip_order(root: &TreeNode, opts: &RecordMap) -> Result<HashMap<String, usize>> {
    let mut leaves = Vec::new();
    collect_tip_names(root, &mut leaves);
    let order = match opts.get("tip_order") {
        Some(Value::List(items)) => items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_string).ok_or_else(|| {
                    BioLangError::type_error("phylo_tree() tip_order must contain strings", None)
                })
            })
            .collect::<Result<Vec<_>>>()?,
        Some(_) => {
            return Err(BioLangError::type_error(
                "phylo_tree() tip_order must be a List",
                None,
            ))
        }
        None => leaves.clone(),
    };
    let mut expected = leaves;
    expected.sort();
    let mut observed = order.clone();
    observed.sort();
    if observed != expected {
        return Err(BioLangError::type_error(
            "phylo_tree() tip_order must name every leaf exactly once",
            None,
        ));
    }
    Ok(order
        .into_iter()
        .enumerate()
        .map(|(index, label)| (label, index))
        .collect())
}

fn build_phylo_layout(root: &TreeNode, opts: &RecordMap) -> Result<PhyloLayout> {
    let tip_order = requested_tip_order(root, opts)?;
    // A tree without lengths would be one vertical line.
    let use_lengths =
        get_opt_str(opts, "branch_length", "scaled") != "none" && has_branch_lengths(root);
    let max_height = tree_height_edges(root) as f64;
    let mut points = BTreeMap::new();
    let mut edges = Vec::new();

    fn walk(
        node: &TreeNode,
        parent_x: f64,
        use_lengths: bool,
        max_height: f64,
        tip_order: &HashMap<String, usize>,
        points: &mut BTreeMap<usize, PhyloPoint>,
        edges: &mut Vec<(usize, usize)>,
    ) -> Result<(f64, f64, f64)> {
        let x = if use_lengths {
            parent_x + node.branch_len
        } else {
            max_height - tree_height_edges(node) as f64
        };
        if node.children.is_empty() {
            let y = *tip_order.get(&node.name).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!(
                        "phylo_tree() leaf '{}' is missing from tip_order",
                        node.name
                    ),
                    None,
                )
            })? as f64
                + 0.5;
            points.insert(
                node.id,
                PhyloPoint {
                    id: node.id,
                    name: node.name.clone(),
                    x,
                    y,
                    leaf: true,
                    min_y: y,
                    max_y: y,
                },
            );
            return Ok((y, y, y));
        }
        let mut child_ys = Vec::new();
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for child in &node.children {
            edges.push((node.id, child.id));
            let (child_y, child_min, child_max) =
                walk(child, x, use_lengths, max_height, tip_order, points, edges)?;
            child_ys.push(child_y);
            min_y = min_y.min(child_min);
            max_y = max_y.max(child_max);
        }
        let y = child_ys.iter().sum::<f64>() / child_ys.len().max(1) as f64;
        points.insert(
            node.id,
            PhyloPoint {
                id: node.id,
                name: node.name.clone(),
                x,
                y,
                leaf: false,
                min_y,
                max_y,
            },
        );
        Ok((y, min_y, max_y))
    }

    walk(
        root,
        0.0,
        use_lengths,
        max_height,
        &tip_order,
        &mut points,
        &mut edges,
    )?;
    let max_x = points.values().map(|point| point.x).fold(0.0f64, f64::max);
    // The longest branch reaches the edge, however short: a tree of close
    // relatives has lengths of a few hundredths.
    let max_x = if max_x > 0.0 { max_x } else { 1.0 };
    Ok(PhyloLayout {
        points,
        edges,
        max_x,
        leaf_count: tip_order.len(),
    })
}

fn phylo_bool(opts: &RecordMap, key: &str, default: bool) -> bool {
    opts.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn svg_dash_line(
    canvas: &mut SvgCanvas,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    colour: &str,
    width: f64,
    line_type: &str,
) {
    match line_type {
        "dashed" | "2" => canvas.add_dashed_line(x1, y1, x2, y2, colour, width, 6.0),
        "dotted" | "3" => {
            canvas.add_patterned_line(x1, y1, x2, y2, colour, width, width, width * 3.0)
        }
        _ => canvas.add_line(x1, y1, x2, y2, colour, width),
    }
}

fn render_phylo_single(canvas: &mut SvgCanvas, root: &TreeNode, opts: &RecordMap) -> Result<()> {
    let show_tip_labels = phylo_bool(opts, "show_tip_labels", true);
    let show_tip_points = phylo_bool(opts, "show_tip_points", true);
    let show_node_points = phylo_bool(opts, "show_node_points", false);
    let show_node_labels = phylo_bool(opts, "show_node_labels", false);
    let show_scale = phylo_bool(opts, "scale_axis", false);
    let layout_name = get_opt_str(opts, "layout", "rectangular").to_ascii_lowercase();
    let line_colour = get_opt_str(opts, "line_color", "#111111");
    let line_width = get_opt_f64(opts, "line_width", 1.2).clamp(0.3, 8.0);
    let line_type = opts
        .get("line_type")
        .map(|value| match value {
            Value::Int(number) => number.to_string(),
            _ => value.as_str().unwrap_or("solid").to_string(),
        })
        .unwrap_or_else(|| "solid".to_string());
    let layout = build_phylo_layout(root, opts)?;

    canvas.margin.left = get_opt_f64(opts, "left_padding", 30.0);
    canvas.margin.right = get_opt_f64(
        opts,
        "right_padding",
        if show_tip_labels {
            // Room for the longest name at the end of the longest branch.
            let letters = layout
                .points
                .values()
                .filter(|point| point.leaf)
                .map(|point| point.name.chars().count())
                .max()
                .unwrap_or(0) as f64;
            let size = get_opt_f64(opts, "tip_label_size", 11.0);
            (letters * size * 0.6 + 16.0).clamp(70.0, (canvas.width * 0.5).max(70.0))
        } else {
            30.0
        },
    );
    canvas.margin.top = get_opt_f64(
        opts,
        "top_padding",
        if get_opt_str(opts, "title", "").is_empty() {
            22.0
        } else {
            50.0
        },
    );
    canvas.margin.bottom =
        get_opt_f64(opts, "bottom_padding", if show_scale { 45.0 } else { 22.0 });
    let left = canvas.margin.left;
    let top = canvas.margin.top;
    let width = canvas.plot_width();
    let height = canvas.plot_height();
    let domain_max = get_opt_f64(opts, "x_max", layout.max_x).max(layout.max_x);
    let x_expand = if layout_name == "circular" {
        0.0
    } else {
        get_opt_f64(opts, "x_expand", 0.0).clamp(0.0, 0.5)
    };
    let expanded_x = domain_max * x_expand;
    let x_scale = Scale {
        domain: (-expanded_x, domain_max + expanded_x),
        range: (left, left + width),
    };
    let y_scale = Scale {
        domain: (0.0, layout.leaf_count as f64),
        range: (top, top + height),
    };
    let position = |point: &PhyloPoint| -> (f64, f64) {
        if layout_name == "circular" {
            let radius = x_scale.map(point.x) - left;
            let max_radius = width.min(height) * 0.47;
            let scaled_radius = radius / width.max(1.0) * max_radius;
            let angle = -std::f64::consts::FRAC_PI_2
                + 2.0 * std::f64::consts::PI * point.y / layout.leaf_count.max(1) as f64;
            (
                left + width / 2.0 + scaled_radius * angle.cos(),
                top + height / 2.0 + scaled_radius * angle.sin(),
            )
        } else {
            (x_scale.map(point.x), y_scale.map(point.y))
        }
    };

    if layout_name != "circular" {
        if let Some(Value::List(highlights)) = opts.get("clade_highlights") {
            for highlight in highlights.iter() {
                let Value::Record(record) = highlight else {
                    continue;
                };
                let Some(node) = record.get("node").and_then(Value::as_int) else {
                    continue;
                };
                let Some(point) = layout.points.get(&(node as usize)) else {
                    continue;
                };
                let fill = record
                    .get("fill")
                    .and_then(Value::as_str)
                    .unwrap_or("#FFD700");
                let opacity = record
                    .get("opacity")
                    .and_then(Value::as_float)
                    .unwrap_or(0.45)
                    .clamp(0.0, 1.0);
                let x = x_scale.map(point.x) - 2.0;
                let descendant_max_x = layout
                    .points
                    .values()
                    .filter(|candidate| {
                        candidate.leaf && candidate.y >= point.min_y && candidate.y <= point.max_y
                    })
                    .map(|candidate| candidate.x)
                    .fold(point.x, f64::max);
                let highlight_right = x_scale.map(descendant_max_x) + 2.0;
                let y = y_scale.map((point.min_y - 0.48).max(0.0));
                let y2 = y_scale.map((point.max_y + 0.48).min(layout.leaf_count as f64));
                canvas.elements.push(format!(
                    r#"<rect x="{x:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{fill}" fill-opacity="{opacity:.3}" stroke="none" data-clade-node="{}"/>"#,
                    y.min(y2),
                    highlight_right - x,
                    (y2 - y).abs(),
                    point.id
                ));
            }
        }
    }

    if layout_name == "rectangular" {
        for point in layout.points.values().filter(|point| !point.leaf) {
            let x = x_scale.map(point.x);
            // A rectangular phylogram's vertical connector joins the positions
            // of this node's immediate children.  Descendant extrema are kept
            // separately for clade highlights; using them here stretches every
            // connector across the entire clade and does not match ape/ggtree.
            let mut child_ys = layout.edges.iter().filter_map(|(parent_id, child_id)| {
                (*parent_id == point.id).then(|| layout.points[child_id].y)
            });
            let Some(first_child_y) = child_ys.next() else {
                continue;
            };
            let (min_child_y, max_child_y) = child_ys.fold(
                (first_child_y, first_child_y),
                |(minimum, maximum), child_y| (minimum.min(child_y), maximum.max(child_y)),
            );
            let y1 = y_scale.map(min_child_y);
            let y2 = y_scale.map(max_child_y);
            svg_dash_line(canvas, x, y1, x, y2, line_colour, line_width, &line_type);
        }
    }
    for &(parent_id, child_id) in &layout.edges {
        let parent = &layout.points[&parent_id];
        let child = &layout.points[&child_id];
        let (px, py) = position(parent);
        let (cx, cy) = position(child);
        if layout_name == "rectangular" {
            svg_dash_line(canvas, px, cy, cx, cy, line_colour, line_width, &line_type);
        } else {
            svg_dash_line(canvas, px, py, cx, cy, line_colour, line_width, &line_type);
        }
    }

    if layout_name != "circular" {
        if let Some(Value::List(links)) = opts.get("taxa_links") {
            let labels = layout
                .points
                .values()
                .filter(|point| point.leaf)
                .map(|point| (point.name.as_str(), point))
                .collect::<HashMap<_, _>>();
            for link in links.iter() {
                let Value::Record(record) = link else {
                    continue;
                };
                let Some(from) = record.get("from").and_then(Value::as_str) else {
                    continue;
                };
                let Some(to) = record.get("to").and_then(Value::as_str) else {
                    continue;
                };
                let (Some(start), Some(end)) = (labels.get(from), labels.get(to)) else {
                    continue;
                };
                let (x1, y1) = position(start);
                let (x2, y2) = position(end);
                let colour = record
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("#555555");
                let curvature = record
                    .get("curvature")
                    .and_then(Value::as_float)
                    .unwrap_or(0.35);
                let dashed = record
                    .get("dashed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let bend = width * curvature * 0.22;
                canvas.elements.push(format!(
                    r#"<path d="M {x1:.2} {y1:.2} C {:.2} {:.2}, {:.2} {:.2}, {x2:.2} {y2:.2}" fill="none" stroke="{colour}" stroke-width="1.3"{} data-taxa-link="{from},{to}"/>"#,
                    x1 + bend,
                    y1,
                    x2 + bend,
                    y2,
                    if dashed { " stroke-dasharray=\"5,5\"" } else { "" }
                ));
            }
        }
    }

    let tip_colour = get_opt_str(opts, "tip_color", PALETTE[0]);
    let tip_label_colour = get_opt_str(opts, "tip_label_color", canvas.theme.text_colour);
    let node_colour = get_opt_str(opts, "node_color", "#DAA520");
    let node_opacity = get_opt_f64(opts, "node_opacity", 0.5).clamp(0.0, 1.0);
    let tip_radius = get_opt_f64(opts, "tip_radius", 3.0).clamp(1.0, 10.0);
    let node_radius = get_opt_f64(opts, "node_radius", 6.0).clamp(1.0, 14.0);
    let tip_shape = get_opt_str(opts, "tip_shape", "circle");
    for point in layout.points.values() {
        let (x, y) = position(point);
        if point.leaf && show_tip_points {
            if tip_shape == "diamond" {
                canvas.add_polygon_with_opacity(
                    &[
                        (x, y - tip_radius),
                        (x + tip_radius, y),
                        (x, y + tip_radius),
                        (x - tip_radius, y),
                    ],
                    tip_colour,
                    1.0,
                );
            } else {
                canvas.add_circle_with_opacity(x, y, tip_radius, tip_colour, 1.0);
            }
        } else if !point.leaf && show_node_points {
            canvas.add_circle_with_opacity(x, y, node_radius, node_colour, node_opacity);
        }
        if point.leaf && show_tip_labels && layout_name == "circular" {
            // Out from the tip along its spoke, reading away from the centre.
            let angle = -std::f64::consts::FRAC_PI_2
                + 2.0 * std::f64::consts::PI * point.y / layout.leaf_count.max(1) as f64;
            let (dx, dy) = (angle.cos(), angle.sin());
            canvas.add_text_styled(
                x + 7.0 * dx,
                y + 7.0 * dy + 4.0,
                &point.name,
                if dx > 0.3 {
                    "start"
                } else if dx < -0.3 {
                    "end"
                } else {
                    "middle"
                },
                get_opt_f64(opts, "tip_label_size", 11.0),
                "normal",
                tip_label_colour,
            );
        } else if point.leaf && show_tip_labels {
            canvas.add_text_styled(
                x + 6.0,
                y + 4.0,
                &point.name,
                "start",
                get_opt_f64(opts, "tip_label_size", 11.0),
                "normal",
                tip_label_colour,
            );
        }
        if show_node_labels && layout_name != "circular" {
            canvas.add_text(x + 5.0, y + 4.0, &point.id.to_string(), "start", 10.0);
        }
    }

    if layout_name != "circular" {
        if let Some(Value::List(labels)) = opts.get("clade_labels") {
            for label in labels.iter() {
                let Value::Record(record) = label else {
                    continue;
                };
                let Some(node) = record.get("node").and_then(Value::as_int) else {
                    continue;
                };
                let Some(point) = layout.points.get(&(node as usize)) else {
                    continue;
                };
                let text = record.get("label").and_then(Value::as_str).unwrap_or("");
                let colour = record
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("#CC2222");
                let offset = record
                    .get("offset")
                    .and_then(Value::as_float)
                    .unwrap_or(0.8);
                let align = record
                    .get("align")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let descendant_max_x = layout
                    .points
                    .values()
                    .filter(|candidate| {
                        candidate.leaf && candidate.y >= point.min_y && candidate.y <= point.max_y
                    })
                    .map(|candidate| candidate.x)
                    .fold(point.x, f64::max);
                let bar_x = if align {
                    x_scale.map(layout.max_x + offset)
                } else {
                    x_scale.map(descendant_max_x + offset)
                };
                let y1 = y_scale.map(point.min_y);
                let y2 = y_scale.map(point.max_y);
                canvas.add_line(bar_x, y1, bar_x, y2, colour, 1.2);
                canvas.add_text_styled(
                    bar_x + 6.0,
                    (y1 + y2) / 2.0 + 4.0,
                    text,
                    "start",
                    11.0,
                    "normal",
                    colour,
                );
            }
        }
    }

    if show_scale && layout_name != "circular" {
        canvas.draw_x_axis_with_tick_domain(
            &x_scale,
            (0.0, domain_max),
            get_opt_str(opts, "x_label", ""),
        );
    }
    canvas.set_accessible_description(format!(
        "Phylogenetic tree with {} tips in {} layout; branch lengths {}.",
        layout.leaf_count,
        layout_name,
        if get_opt_str(opts, "branch_length", "scaled") == "none" {
            "suppressed"
        } else {
            "shown"
        }
    ));
    Ok(())
}

fn render_phylo_facets(canvas: &mut SvgCanvas, values: &[Value], opts: &RecordMap) -> Result<()> {
    if values.is_empty() {
        return Err(BioLangError::type_error(
            "phylo_tree() requires at least one Newick tree",
            None,
        ));
    }
    let columns = get_opt_usize(opts, "columns", 4).clamp(1, 8);
    let show_tip_labels = phylo_bool(opts, "show_tip_labels", false);
    let rows = values.len().div_ceil(columns);
    // Match ggplot2's facet_wrap geometry rather than treating each facet as
    // a touching cell.  The explicit gutters are especially important for
    // dense 50- and 100-tip trees: without them the strip labels and branches
    // visually run into the neighbouring panel.
    canvas.margin.left = 11.0;
    canvas.margin.right = 8.0;
    canvas.margin.top = if get_opt_str(opts, "title", "").is_empty() {
        8.0
    } else {
        31.0
    };
    canvas.margin.bottom = 8.0;
    let column_gap = get_opt_f64(opts, "facet_column_gap", 12.0).clamp(0.0, 40.0);
    let row_gap = get_opt_f64(opts, "facet_row_gap", 8.0).clamp(0.0, 40.0);
    let panel_width =
        (canvas.plot_width() - column_gap * columns.saturating_sub(1) as f64) / columns as f64;
    let panel_height =
        (canvas.plot_height() - row_gap * rows.saturating_sub(1) as f64) / rows as f64;
    for (index, value) in values.iter().enumerate() {
        let newick = value.as_str().ok_or_else(|| {
            BioLangError::type_error("phylo_tree() tree List must contain strings", None)
        })?;
        let root = parse_numbered_newick(newick)?;
        let layout = build_phylo_layout(&root, &RecordMap::new())?;
        let column = index % columns;
        let row = index / columns;
        let x0 = canvas.margin.left + column as f64 * (panel_width + column_gap);
        let y0 = canvas.margin.top + row as f64 * (panel_height + row_gap);
        let strip_h = 22.0;
        canvas.add_stroked_rect(x0, y0, panel_width, strip_h, "#D9D9D9", "#333333", 0.5);
        canvas.add_text(
            x0 + panel_width / 2.0,
            y0 + 16.0,
            &format!("Tree #{}", index + 1),
            "middle",
            12.0,
        );
        let left = x0 + 9.5;
        let top = y0 + strip_h + 2.5;
        // Facets follow ggtree's multiPhylo view, which names no tips; asked
        // for, the names stand at the tips and the branches make room.
        let tip_label_size = get_opt_f64(opts, "tip_label_size", 9.0);
        let label_room = if show_tip_labels {
            let letters = layout
                .points
                .values()
                .filter(|point| point.leaf)
                .map(|point| point.name.chars().count())
                .max()
                .unwrap_or(0) as f64;
            (letters * tip_label_size * 0.6 + 8.0).min(panel_width * 0.5)
        } else {
            0.0
        };
        let width = (panel_width - 18.75 - label_room).max(1.0);
        let height = (panel_height - strip_h - 8.0).max(1.0);
        let x_scale = Scale {
            domain: (0.0, layout.max_x),
            range: (left, left + width),
        };
        let y_scale = Scale {
            domain: (0.0, layout.leaf_count as f64),
            // ggtree numbers tips from the bottom of a panel upward.  A
            // faceted multiPhylo plot therefore displays the traversal order
            // bottom-to-top, unlike BioLang's labelled single-tree view.
            range: (top + height, top),
        };
        for point in layout.points.values().filter(|point| !point.leaf) {
            let x = x_scale.map(point.x);
            let mut child_ys = layout.edges.iter().filter_map(|(parent_id, child_id)| {
                (*parent_id == point.id).then(|| layout.points[child_id].y)
            });
            let Some(first_child_y) = child_ys.next() else {
                continue;
            };
            let (min_child_y, max_child_y) = child_ys.fold(
                (first_child_y, first_child_y),
                |(minimum, maximum), child_y| (minimum.min(child_y), maximum.max(child_y)),
            );
            canvas.add_line(
                x,
                y_scale.map(min_child_y),
                x,
                y_scale.map(max_child_y),
                "#111111",
                0.9,
            );
        }
        for (parent_id, child_id) in layout.edges {
            let parent = &layout.points[&parent_id];
            let child = &layout.points[&child_id];
            canvas.add_line(
                x_scale.map(parent.x),
                y_scale.map(child.y),
                x_scale.map(child.x),
                y_scale.map(child.y),
                "#111111",
                0.9,
            );
        }
        if show_tip_labels {
            for point in layout.points.values().filter(|point| point.leaf) {
                canvas.add_text(
                    x_scale.map(point.x) + 4.0,
                    y_scale.map(point.y) + tip_label_size * 0.35,
                    &point.name,
                    "start",
                    tip_label_size,
                );
            }
        }
    }
    canvas.set_accessible_description(format!(
        "Faceted comparison of {} phylogenetic trees in {} columns.",
        values.len(),
        columns
    ));
    Ok(())
}

pub(super) fn count_leaves(node: &TreeNode) -> usize {
    if node.children.is_empty() {
        1
    } else {
        node.children.iter().map(count_leaves).sum()
    }
}

pub(super) fn render_tree_ascii(node: &TreeNode, out: &mut String, prefix: &str, is_last: bool) {
    let connector = if prefix.is_empty() {
        ""
    } else if is_last {
        "└── "
    } else {
        "├── "
    };
    let label = if node.name.is_empty() {
        String::new()
    } else {
        format!(" {}", node.name)
    };
    let bl = if node.branch_len > 0.0 {
        format!(":{:.4}", node.branch_len)
    } else {
        String::new()
    };
    out.push_str(&format!("  {prefix}{connector}{label}{bl}\n"));
    let child_prefix = if prefix.is_empty() {
        String::new()
    } else if is_last {
        format!("{prefix}    ")
    } else {
        format!("{prefix}│   ")
    };
    for (i, child) in node.children.iter().enumerate() {
        render_tree_ascii(child, out, &child_prefix, i == node.children.len() - 1);
    }
}

// ── 18. lollipop ────────────────────────────────────────────────

pub(super) fn builtin_upset_plot(args: Vec<Value>) -> Result<Value> {
    let opts = parse_options(&args);
    let fmt = get_opt_str(&opts, "format", "svg").to_string();
    let title = get_opt_str(&opts, "title", "").to_string();
    let min_size = get_opt_f64(&opts, "min_size", 1.0).max(1.0) as usize;
    let order_by = get_opt_str(&opts, "order_by", "freq").to_string();
    if !["freq", "degree"].contains(&order_by.as_str()) {
        return Err(BioLangError::type_error(
            "upset_plot(): order_by must be freq or degree",
            None,
        ));
    }
    let scale = get_opt_f64(&opts, "text_scale", 1.0);
    if !(scale > 0.0) {
        return Err(BioLangError::type_error(
            "upset_plot(): text_scale must be above 0",
            None,
        ));
    }
    let regions = set_regions(&args[0], &opts, "upset_plot")?;
    let n = regions.names.len();
    if n < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "upset_plot() needs >= 2 sets",
            None,
        ));
    }
    // Each region with items: which sets, how many. As UpSetR's order.by:
    // freq, the largest first; degree, the fewest sets first, then the largest.
    let mut combos: Vec<(usize, usize)> = regions
        .counts
        .iter()
        .enumerate()
        .filter(|(mask, count)| *mask > 0 && **count >= min_size)
        .map(|(mask, count)| (mask, *count))
        .collect();
    combos.sort_by(|a, b| {
        let by_size = b.1.cmp(&a.1);
        if order_by == "degree" {
            a.0.count_ones().cmp(&b.0.count_ones()).then(by_size)
        } else {
            by_size.then(a.0.count_ones().cmp(&b.0.count_ones()))
        }
    });
    let limit = get_opt_f64(&opts, "max_intersections", 40.0).max(1.0) as usize;
    combos.truncate(limit);
    let set_sizes: Vec<usize> = (0..n).map(|i| regions.size(i)).collect();
    // The sets from top to bottom, the largest at the bottom, as UpSetR draws them.
    let mut rows: Vec<usize> = (0..n).collect();
    rows.sort_by(|&a, &b| set_sizes[a].cmp(&set_sizes[b]).then(b.cmp(&a)));

    if fmt == "svg" {
        let w = get_opt_f64(&opts, "width", 700.0);
        let h = get_opt_f64(&opts, "height", 500.0);
        let mut c = SvgCanvas::for_options(w, h, &opts);
        let ink = "#3B3B3B";
        let empty = "#D4D4D4";
        let stripe = "#F0F0F0";
        let text = c.theme.text_colour;
        let tick = 9.6 * scale;
        let label = 11.0 * scale;
        let top = if title.is_empty() { 15.0 } else { 40.0 };
        let bottom = 18.0 + tick + label;
        // About 70% of the height for the bars, 30% for the matrix, as mb.ratio.
        let body = h - top - bottom;
        let bars_h = body * 0.7;
        let row_h = body * 0.3 / n as f64;
        let widest_name = regions
            .names
            .iter()
            .map(|v| crate::plot::estimate_text_width(v, label))
            .fold(0.0, f64::max);
        let sets_w = (w * 0.25).max(80.0);
        let names_w = widest_name + 12.0;
        let matrix_left = sets_w + names_w;
        let axis_room =
            crate::plot::estimate_text_width(&combos.first().map_or(0, |v| v.1).to_string(), tick)
                + 8.0
                + label
                + 6.0;
        let matrix_left = matrix_left.max(axis_room + 10.0);
        let col_w = (w - matrix_left - 10.0) / combos.len().max(1) as f64;
        let bars_bottom = top + bars_h;
        let matrix_top = bars_bottom + 4.0;
        let row_y = |row: usize| matrix_top + (row as f64 + 0.5) * row_h;
        let radius = (row_h.min(col_w) * 0.14).clamp(1.5, 5.0);

        // Intersection sizes, with their scale on the left.
        let largest = combos.iter().map(|v| v.1).max().unwrap_or(1) as f64;
        let breaks = whole_breaks(largest * 1.1, 4);
        let top_of = breaks.last().copied().unwrap_or(largest).max(largest * 1.1);
        let y_of = |v: f64| bars_bottom - v / top_of * (bars_h - 10.0);
        c.add_line(matrix_left, y_of(0.0), matrix_left, y_of(top_of), text, 0.8);
        c.add_line(matrix_left, bars_bottom, w - 10.0, bars_bottom, text, 0.8);
        for b in &breaks {
            let y = y_of(*b);
            c.add_line(matrix_left - 4.0, y, matrix_left, y, text, 0.8);
            c.add_text(
                matrix_left - 6.0,
                y + tick / 3.0,
                &format_count(*b),
                "end",
                tick,
            );
        }
        c.add_text_rotated(
            matrix_left - axis_room + label * 0.8,
            top + bars_h / 2.0,
            "Intersection Size",
            -90.0,
            "middle",
            label,
        );
        // The matrix: every other row shaded, then each region's dots.
        for (r, _) in rows.iter().enumerate() {
            if r % 2 == 0 {
                c.add_rect(
                    matrix_left,
                    matrix_top + r as f64 * row_h,
                    w - 10.0 - matrix_left,
                    row_h,
                    stripe,
                );
            }
        }
        for (k, &(mask, count)) in combos.iter().enumerate() {
            let x = matrix_left + (k as f64 + 0.5) * col_w;
            let bar = col_w * 0.6;
            c.add_rect(
                x - bar / 2.0,
                y_of(count as f64),
                bar,
                bars_bottom - y_of(count as f64),
                ink,
            );
            c.add_text(
                x,
                y_of(count as f64) - 4.0,
                &count.to_string(),
                "middle",
                tick * 0.9,
            );
            let active: Vec<f64> = rows
                .iter()
                .enumerate()
                .filter(|(_, &set)| mask & (1 << set) != 0)
                .map(|(r, _)| row_y(r))
                .collect();
            if active.len() > 1 {
                let (lo, hi) = (active[0], active[active.len() - 1]);
                c.add_line(x, lo, x, hi, ink, 1.5);
            }
            for (r, &set) in rows.iter().enumerate() {
                let on = mask & (1 << set) != 0;
                c.elements.push(format!(
                    r#"<circle cx="{x:.1}" cy="{:.1}" r="{radius:.1}" fill="{}" />"#,
                    row_y(r),
                    if on { ink } else { empty }
                ));
            }
        }
        // Set sizes: bars growing leftwards, the names beside the matrix.
        let biggest = set_sizes.iter().copied().max().unwrap_or(1) as f64;
        let size_breaks = whole_breaks(biggest, 4);
        let reach = size_breaks.last().copied().unwrap_or(biggest).max(biggest);
        let sets_right = sets_w - 6.0;
        let sets_left = 10.0;
        let x_of = |v: f64| sets_right - v / reach * (sets_right - sets_left);
        for (r, &set) in rows.iter().enumerate() {
            let y = row_y(r);
            let thick = row_h * 0.45;
            c.add_rect(
                x_of(set_sizes[set] as f64),
                y - thick / 2.0,
                sets_right - x_of(set_sizes[set] as f64),
                thick,
                ink,
            );
            c.add_text(
                matrix_left - 6.0,
                y + label / 3.0,
                &regions.names[set],
                "end",
                label,
            );
        }
        let axis_y = matrix_top + n as f64 * row_h + 2.0;
        c.add_line(sets_left, axis_y, sets_right, axis_y, text, 0.8);
        for b in &size_breaks {
            let x = x_of(*b);
            c.add_line(x, axis_y, x, axis_y + 4.0, text, 0.8);
            c.add_text(x, axis_y + 6.0 + tick, &format_count(*b), "middle", tick);
        }
        c.add_text(
            (sets_left + sets_right) / 2.0,
            axis_y + 10.0 + tick + label,
            "Set Size",
            "middle",
            label,
        );
        if !title.is_empty() {
            c.draw_title(&title);
        }
        return Ok(Value::Str(c.render()));
    }

    // ASCII fallback
    let max_name = regions.names.iter().map(|v| v.len()).max().unwrap_or(4);
    let nc = combos.len().min(15);
    let mut out = format!(
        "  {}\n",
        if title.is_empty() {
            "UpSet Plot"
        } else {
            &title
        }
    );
    out.push_str(&format!("  {:>w$}  ", "count", w = max_name));
    for (_, count) in combos.iter().take(nc) {
        out.push_str(&format!("{:>3} ", count));
    }
    out.push('\n');
    for &set in &rows {
        out.push_str(&format!("  {:>w$}  ", regions.names[set], w = max_name));
        for (mask, _) in combos.iter().take(nc) {
            out.push_str(if mask & (1 << set) != 0 {
                " ●  "
            } else {
                " ·  "
            });
        }
        out.push_str(&format!("  ({})\n", set_sizes[set]));
    }
    write_output(&out);
    Ok(Value::Nil)
}

/// Breaks for an axis of counts, from 0: ggplot's choice, whole numbers only.
fn whole_breaks(top: f64, m: usize) -> Vec<f64> {
    let breaks: Vec<f64> = crate::plot::extended_breaks(0.0, top.max(1.0), m)
        .into_iter()
        .filter(|v| v.fract() == 0.0 && *v >= 0.0)
        .collect();
    if breaks.len() >= 2 {
        breaks
    } else {
        (0..=top.max(1.0).ceil() as i64).map(|v| v as f64).collect()
    }
}

/// An axis number as R writes it: whole numbers plainly, no exponent.
fn format_count(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

// ── 24. alignment_view (MSA) ────────────────────────────────────
