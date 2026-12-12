//! The running sum of a gene set: gsea_plot.

use super::*;
use crate::text_files::{options_arg, type_error};

/// The three panels of Subramanian et al. (2005), figure 1: the running sum
/// with its furthest point, where the genes of the set are, and the scores.
pub(super) fn builtin_gsea_plot(args: Vec<Value>) -> Result<Value> {
    let func = "gsea_plot";
    let options = options_arg(
        &args,
        2,
        func,
        &[
            "gene_col",
            "score_col",
            "weight",
            "ties",
            "title",
            "subtitle",
            "caption",
            "width",
            "height",
            "theme",
            "palette",
            "format",
            "names",
        ],
    )?;
    let format = get_opt_str(&options, "format", "svg").to_ascii_lowercase();
    crate::options::one_of(func, "format", &format, &["svg", "html", "ascii"])?;
    let walk = crate::gsea::walk(&args, &options, func)?;
    let n = walk.ranked.genes.len();
    let title = get_opt_str(&options, "title", "Gene set enrichment").to_string();
    if format == "ascii" {
        let xs = (0.0, n as f64);
        let (low, high) = span(walk.curve.iter().map(|p| p.1));
        let mut chart = AsciiChart::new(70, 18);
        chart.hline(0.0, (low, high), '.');
        for &(at, sum) in &walk.curve {
            chart.put(at as f64, sum, xs, (low, high), '*');
        }
        return Ok(Value::Str(format!(
            "{}  ES {:.3}, {} genes of the set, {n} ranked\n",
            chart.render(&title),
            walk.score,
            walk.hits.len()
        )));
    }

    let width = get_opt_f64(&options, "width", 640.0);
    let height = get_opt_f64(&options, "height", 460.0);
    if !(width >= 200.0 && height >= 200.0) {
        return Err(type_error(func, "width and height are at least 200"));
    }
    let mut c = themed_canvas(width, height, &options);
    c.margin.left = c.margin.left.max(64.0);
    if !get_opt_str(&options, "subtitle", "").is_empty() {
        c.margin.top = c.margin.top.max(58.0);
    }
    c.margin.bottom = c.margin.bottom.max(46.0);
    let (top, bottom) = (c.margin.top, c.margin.bottom);
    let whole = c.plot_height();
    let left = c.margin.left;
    let right = left + c.plot_width();
    let x = Scale {
        domain: (0.0, n as f64),
        range: (left, right),
    };
    let colour = c.theme.category(0, 2, PALETTE[0]).to_string();
    let accent = c.theme.category(1, 2, PALETTE[2]).to_string();

    // Running sum.
    let sum_height = whole * 0.56;
    c.margin.bottom = height - top - sum_height;
    let (low, high) = span(walk.curve.iter().map(|p| p.1));
    let pad = (high - low) * 0.05;
    let domain = (low - pad, high + pad);
    let y = Scale {
        domain,
        range: (top + sum_height, top),
    };
    let zero = y.map(0.0);
    let axis = c.theme.axis_colour;
    c.add_line(left, zero, right, zero, axis, 0.75);
    let peak = x.map(walk.at as f64);
    c.add_dashed_line(peak, top, peak, top + sum_height, &accent, 1.0, 4.0);
    let points: Vec<(f64, f64)> = walk
        .curve
        .iter()
        .map(|&(at, sum)| (x.map(at as f64), y.map(sum)))
        .collect();
    c.add_polyline(&points, &colour, 1.75);
    c.draw_y_axis(&y, "Running sum");
    let size = c.theme.tick_size;
    let on_left = peak > (left + right) / 2.0;
    c.add_text(
        if on_left { peak - 6.0 } else { peak + 6.0 },
        if walk.score >= 0.0 {
            zero - 7.0
        } else {
            zero + size + 5.0
        },
        &format!("ES {:.3}", walk.score),
        if on_left { "end" } else { "start" },
        size,
    );

    // The genes of the set.
    let strip = top + sum_height + whole * 0.03;
    let strip_height = whole * 0.09;
    let names = mark_names(
        &options,
        func,
        walk.hits.len(),
        |i| walk.ranked.scores[walk.hits[i] as usize].abs(),
        |i| {
            let h = walk.hits[i] as usize;
            MarkName {
                label: walk.ranked.genes[h].clone(),
                value: format!(
                    "rank {}, score {}",
                    h + 1,
                    mark_number(walk.ranked.scores[h])
                ),
            }
        },
    )?;
    let text_colour = c.theme.text_colour;
    for (i, &h) in walk.hits.iter().enumerate() {
        let at = x.map(h as f64 + 0.5);
        c.add_line(at, strip, at, strip + strip_height, text_colour, 0.8);
        if let Some(name) = &names[i] {
            c.name_last(name);
        }
    }

    // The scores, as an outline from zero with at most one point a pixel.
    let panel = strip + strip_height + whole * 0.03;
    c.margin.top = panel;
    c.margin.bottom = bottom;
    let (low, high) = span(walk.ranked.scores.iter().copied());
    let y = Scale {
        domain: (low, high),
        range: (height - bottom, panel),
    };
    let step = (n as f64 / (right - left)).max(1.0);
    let mut area = vec![(left, y.map(0.0))];
    let mut at = 0.0;
    while (at as usize) < n {
        let i = at as usize;
        area.push((x.map(i as f64), y.map(walk.ranked.scores[i])));
        at += step;
    }
    area.push((right, y.map(walk.ranked.scores[n - 1])));
    area.push((right, y.map(0.0)));
    c.add_polygon_with_opacity(&area, "#9aa0a6", 0.8);
    c.draw_y_axis_with_ticks(
        &y,
        &score_ticks(low, high),
        get_opt_str(&options, "score_col", "Score"),
    );
    c.draw_x_axis(&x, &format!("Rank among {n} genes"));
    c.margin.top = top;
    finish_themed_canvas(&mut c, &options, &title);
    c.set_accessible_description(format!(
        "Running enrichment sum of {} genes over {n} ranked genes. The enrichment score is {:.3}, reached after {} genes.",
        walk.hits.len(),
        walk.score,
        walk.at
    ));
    let svg = c.render();
    Ok(Value::Str(if format == "html" {
        crate::plot::standalone_plot_html(&svg, &title)
    } else {
        svg
    }))
}

/// From the lowest to the highest value, with zero in it.
fn span(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let (low, high) = values.fold((0.0f64, 0.0f64), |(l, h), v| (l.min(v), h.max(v)));
    if low == high {
        (low, high + 1.0)
    } else {
        (low, high)
    }
}

/// The small panel has room for three labels.
fn score_ticks(low: f64, high: f64) -> Vec<(f64, String)> {
    let ticks = Scale {
        domain: (low, high),
        range: (low, high),
    }
    .nice_ticks(2);
    let decimals = crate::plot::tick_decimals(&ticks);
    ticks
        .into_iter()
        .filter(|t| (low..=high).contains(t))
        .map(|t| (t, format!("{t:.decimals$}")))
        .collect()
}
