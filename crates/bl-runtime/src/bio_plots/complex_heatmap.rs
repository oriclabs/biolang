//! The layout of ComplexHeatmap's Heatmap(), for clustered_heatmap with
//! `style: "complexheatmap"`: dendrograms of 10 mm on the left and top, row
//! names on the right and column names under the body, simple annotations
//! 5 mm high with their names on the right, and the legends to the right in
//! two columns, the heatmap's colour bar and then the annotations'. Sizes are
//! ComplexHeatmap's defaults (ht_opt) at 100 pixels an inch.

use super::*;
use crate::plot::{gradient, hex_lab, pretty_breaks, CSS_COLOURS};

const MM: f64 = 100. / 25.4;
const PT: f64 = 100. / 72.;

/// A colour's CIELAB coordinates, from a CSS name or a hex code.
fn colour_lab(colour: &str) -> Option<[f64; 3]> {
    let c = colour.trim();
    if let Some(hex) = c.strip_prefix('#') {
        let hex = match hex.len() {
            3 => hex.chars().flat_map(|ch| [ch, ch]).collect::<String>(),
            6 | 8 => hex[..6].to_string(),
            _ => return None,
        };
        u32::from_str_radix(&hex, 16).ok()?;
        return Some(hex_lab(&format!("#{hex}")));
    }
    let lower = c.to_ascii_lowercase();
    CSS_COLOURS
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, rgb)| hex_lab(&format!("#{rgb:06x}")))
}

/// The colours of the body: stops spread evenly from the smallest value to
/// the largest and joined in CIELAB, as colorRamp2(seq(min, max, length.out =
/// n), col) maps a vector of colours given as col.
pub(super) struct ColourScale {
    stops: Vec<[f64; 3]>,
    pub(super) low: f64,
    pub(super) high: f64,
}

impl ColourScale {
    pub(super) fn new(colours: &[String], low: f64, high: f64) -> Result<Self> {
        let stops = colours
            .iter()
            .map(|c| {
                colour_lab(c).ok_or_else(|| {
                    BioLangError::type_error(
                        format!("clustered_heatmap() cannot read the colour '{c}'"),
                        None,
                    )
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if stops.len() < 2 {
            return Err(BioLangError::type_error(
                "clustered_heatmap() needs at least two colours for its scale",
                None,
            ));
        }
        Ok(Self { stops, low, high })
    }
    pub(super) fn colour(&self, value: f64) -> String {
        if !value.is_finite() {
            return "#BEBEBE".into();
        }
        let t = if self.high > self.low {
            (value - self.low) / (self.high - self.low)
        } else {
            0.5
        };
        gradient(&self.stops, t)
    }
}

pub(super) struct ComplexLayout<'a> {
    pub(super) data: &'a [Vec<f64>],
    pub(super) row_names: &'a [String],
    pub(super) col_names: &'a [String],
    pub(super) row_order: &'a [usize],
    pub(super) col_order: &'a [usize],
    pub(super) row_tree: Option<&'a HeatmapTree>,
    pub(super) column_tree: Option<&'a HeatmapTree>,
    pub(super) annotations: &'a [HeatmapColumnAnnotation],
    pub(super) annotations_below: bool,
    pub(super) scale: ColourScale,
    pub(super) legend_title: &'a str,
    pub(super) width: f64,
    pub(super) height: f64,
}

fn text(out: &mut Vec<String>, x: f64, y: f64, label: &str, size: f64, anchor: &str, bold: bool) {
    let label = label
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    out.push(format!(
        r#"<text x="{x:.2}" y="{y:.2}" text-anchor="{anchor}" font-size="{size:.2}" font-weight="{}">{label}</text>"#,
        if bold { "bold" } else { "normal" }
    ));
}

impl ComplexLayout<'_> {
    pub(super) fn svg(&self, theme: PlotTheme) -> String {
        let (w, h) = (self.width, self.height);
        let names = 12. * PT;
        let legend_text = 10. * PT;
        let padding = 2. * MM;
        let dend = 10. * MM;
        let dend_pad = 0.5 * MM;
        let dimname_pad = 1. * MM;
        let anno_pad = 1. * MM;
        let anno_size = 5. * MM;
        let anno_gap = 1. * PT;
        let legend_pad = 2. * MM;
        let legend_gap = 4. * MM;
        let grid = 4. * MM;
        let row_tree = self.row_tree.filter(|_| self.row_order.len() > 1);
        let column_tree = self.column_tree.filter(|_| self.col_order.len() > 1);

        // The legends: the body's colour bar, then each annotation's keys.
        let title_lines: Vec<&str> = self.legend_title.split('\n').collect();
        // ColorMapping's levels: pretty(range(breaks), n = 3); the bar
        // reaches the outer breaks, the colours past the data held.
        let breaks: Vec<f64> = pretty_breaks(self.scale.low, self.scale.high, 3);
        let bar_low = breaks
            .first()
            .copied()
            .unwrap_or(self.scale.low)
            .min(self.scale.low);
        let bar_high = breaks
            .last()
            .copied()
            .unwrap_or(self.scale.high)
            .max(self.scale.high);
        let break_label = |v: f64| {
            let s = format!("{v:.6}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        let bar_height = 5. * grid;
        let first_width = title_lines
            .iter()
            .map(|l| estimate_text_width(l, legend_text) * 1.08)
            .fold(0., f64::max)
            .max(
                grid + MM
                    + breaks
                        .iter()
                        .map(|v| estimate_text_width(&break_label(*v), legend_text))
                        .fold(0., f64::max),
            );
        let second_width = self
            .annotations
            .iter()
            .map(|a| {
                (estimate_text_width(&a.name, legend_text) * 1.08).max(
                    grid + MM
                        + a.levels
                            .iter()
                            .map(|l| estimate_text_width(l, legend_text))
                            .fold(0., f64::max),
                )
            })
            .fold(0., f64::max);
        let legends_width = first_width
            + if self.annotations.is_empty() {
                0.
            } else {
                legend_gap + second_width
            };

        // The body and what stands around it.
        let row_label_width = self
            .row_order
            .iter()
            .map(|&r| estimate_text_width(&self.row_names[r], names))
            .fold(0., f64::max);
        let col_label_height = self
            .col_order
            .iter()
            .map(|&c| estimate_text_width(&self.col_names[c], names))
            .fold(0., f64::max);
        let anno_height = if self.annotations.is_empty() {
            0.
        } else {
            self.annotations.len() as f64 * anno_size
                + (self.annotations.len() - 1) as f64 * anno_gap
                + anno_pad
        };
        let anno_name_width = self
            .annotations
            .iter()
            .map(|a| estimate_text_width(&a.name, names) + MM)
            .fold(0., f64::max);
        let left = padding
            + if row_tree.is_some() {
                dend + 2. * dend_pad
            } else {
                0.
            };
        let right = w
            - padding
            - legends_width
            - legend_pad
            - (dimname_pad + row_label_width).max(anno_name_width);
        let mut top = padding
            + if column_tree.is_some() {
                dend + 2. * dend_pad
            } else {
                0.
            };
        let mut bottom = h - padding - dimname_pad - col_label_height;
        if self.annotations_below {
            bottom -= anno_height;
        } else {
            top += anno_height;
        }
        let nrows = self.row_order.len();
        let ncols = self.col_order.len();
        let cw = (right - left).max(1.) / ncols as f64;
        let ch = (bottom - top).max(1.) / nrows as f64;

        let mut c = SvgCanvas::with_theme(w, h, theme);
        c.theme.axis_colour = "#000000";
        for (ri, &r) in self.row_order.iter().enumerate() {
            for (ci, &col) in self.col_order.iter().enumerate() {
                c.add_rect(
                    left + ci as f64 * cw,
                    top + ri as f64 * ch,
                    cw + 0.05,
                    ch + 0.05,
                    &self.scale.colour(self.data[r][col]),
                );
            }
        }
        if let Some(tree) = row_tree {
            draw_row_dendrogram(&mut c, tree, left - dend_pad, top, ch, dend);
        }
        if let Some(tree) = column_tree {
            let above = if self.annotations_below {
                0.
            } else {
                anno_height
            };
            draw_column_dendrogram(&mut c, tree, left, top - above - dend_pad, cw, dend);
        }
        let mut out = vec![];
        // Annotations: below the body after a 1 mm gap, or above it.
        let anno_top = if self.annotations_below {
            bottom + anno_pad
        } else {
            top - anno_height
        };
        for (i, a) in self.annotations.iter().enumerate() {
            let y = anno_top + i as f64 * (anno_size + anno_gap);
            for (ci, &col) in self.col_order.iter().enumerate() {
                let level = a
                    .levels
                    .iter()
                    .position(|l| *l == a.values[col])
                    .unwrap_or(0);
                c.add_rect(
                    left + ci as f64 * cw,
                    y,
                    cw + 0.05,
                    anno_size,
                    &a.colours[level],
                );
            }
            text(
                &mut out,
                right + MM,
                y + anno_size / 2. + names * 0.35,
                &a.name,
                names,
                "start",
                false,
            );
        }
        // Row names on the right, column names under everything, turned.
        for (ri, &r) in self.row_order.iter().enumerate() {
            text(
                &mut out,
                right + dimname_pad,
                top + (ri as f64 + 0.5) * ch + names * 0.35,
                &self.row_names[r],
                names,
                "start",
                false,
            );
        }
        let names_top = if self.annotations_below {
            bottom + anno_height + dimname_pad
        } else {
            bottom + dimname_pad
        };
        for (ci, &col) in self.col_order.iter().enumerate() {
            let x = left + (ci as f64 + 0.5) * cw + names * 0.35;
            let label = self.col_names[col]
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            out.push(format!(
                r#"<text transform="translate({x:.2},{names_top:.2}) rotate(-90)" text-anchor="end" font-size="{names:.2}">{label}</text>"#
            ));
        }
        // The legends stand in the middle of the page, side by side.
        let line = legend_text * 1.2;
        let first_height = title_lines.len() as f64 * line + MM + bar_height;
        let second_height: f64 = self
            .annotations
            .iter()
            .map(|a| line + MM + a.levels.len() as f64 * grid + legend_gap)
            .sum::<f64>()
            - if self.annotations.is_empty() {
                0.
            } else {
                legend_gap
            };
        let lx = w - padding - legends_width;
        // Both columns hang from one top, the group centred on the body.
        let group = first_height.max(second_height);
        let mut ly = ((top + bottom) / 2. - group / 2.).max(padding);
        let legends_top = ly;
        for l in &title_lines {
            text(
                &mut out,
                lx,
                ly + legend_text,
                l,
                legend_text,
                "start",
                true,
            );
            ly += line;
        }
        ly += MM;
        let steps = 60;
        for i in 0..steps {
            let v = bar_high - (bar_high - bar_low) * (i as f64 + 0.5) / steps as f64;
            c.add_rect(
                lx,
                ly + i as f64 * bar_height / steps as f64,
                grid,
                bar_height / steps as f64 + 0.05,
                &self.scale.colour(v),
            );
        }
        let span = (bar_high - bar_low).max(f64::MIN_POSITIVE);
        for v in &breaks {
            let y = ly + (bar_high - v) / span * bar_height;
            // ComplexHeatmap marks each break with short white ticks inside the bar.
            out.push(format!(
                r##""<line x1="{lx:.2}" y1="{y:.2}" x2="{:.2}" y2="{y:.2}" stroke="#FFFFFF" stroke-width="1"/><line x1="{:.2}" y1="{y:.2}" x2="{:.2}" y2="{y:.2}" stroke="#FFFFFF" stroke-width="1"/>"##,
                lx + 0.2 * grid,
                lx + 0.8 * grid,
                lx + grid
            ));
            text(
                &mut out,
                lx + grid + MM,
                y + legend_text * 0.35,
                &break_label(*v),
                legend_text,
                "start",
                false,
            );
        }
        let sx = lx + first_width + legend_gap;
        let mut sy = legends_top;
        for a in self.annotations {
            text(
                &mut out,
                sx,
                sy + legend_text,
                &a.name,
                legend_text,
                "start",
                true,
            );
            sy += line + MM;
            for (level, colour) in a.levels.iter().zip(&a.colours) {
                c.add_rect(sx, sy, grid, grid, colour);
                text(
                    &mut out,
                    sx + grid + MM,
                    sy + grid / 2. + legend_text * 0.35,
                    level,
                    legend_text,
                    "start",
                    false,
                );
                sy += grid;
            }
            sy += legend_gap;
        }
        let svg = c.render();
        let close = svg.rfind("</svg>").unwrap_or(svg.len());
        format!(
            "{}<g font-family=\"Arial, Helvetica, sans-serif\" fill=\"#000000\">{}</g>{}",
            &svg[..close],
            out.join(""),
            &svg[close..]
        )
    }
}
