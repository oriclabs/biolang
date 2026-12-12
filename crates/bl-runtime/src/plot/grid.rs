//! The layout of a multi-panel figure: cells of unequal size, panels that
//! span cells, and one legend taken from the panels.

use super::*;
use bl_core::value::RecordMap;

/// Where the panels of a grid go.
pub(super) struct GridLayout {
    pub(super) columns: usize,
    pub(super) rows: usize,
    /// For each panel: first row, first column, rows and columns covered.
    pub(super) cells: Vec<[usize; 4]>,
    widths: Option<Vec<f64>>,
    heights: Option<Vec<f64>>,
    pub(super) drawn: bool,
}

fn invalid(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::TypeError, format!("plot_grid() {message}"), None)
}

/// Weights for the columns or the rows, as sizes that keep the usual mean.
fn weights(opts: &RecordMap, key: &str, count: usize, usual: f64) -> Result<Option<Vec<f64>>> {
    let Some(value) = opts.get(key) else {
        return Ok(None);
    };
    let wrong = || {
        invalid(format!(
            "{key} must be a List of {count} positive numbers, one for each {}",
            if key == "widths" { "column" } else { "row" }
        ))
    };
    let Value::List(items) = value else {
        return Err(wrong());
    };
    let items: Vec<f64> = items
        .iter()
        .filter_map(Value::as_float)
        .filter(|weight| weight.is_finite() && *weight > 0.0)
        .collect();
    let given = match value {
        Value::List(all) => all.len(),
        _ => 0,
    };
    if items.len() != count || given != count {
        return Err(wrong());
    }
    let total: f64 = items.iter().sum();
    Ok(Some(
        items
            .iter()
            .map(|weight| usual * count as f64 * weight / total)
            .collect(),
    ))
}

/// Read `layout`: one text for each row of the figure, one letter for each
/// cell, A for the first panel, B for the second, and `.` for an empty cell.
fn drawn_layout(value: &Value, panels: usize) -> Result<(usize, usize, Vec<[usize; 4]>)> {
    let rows: Vec<Vec<char>> = match value {
        Value::List(items) => items
            .iter()
            .map(|item| item.as_str().map(|row| row.chars().collect()))
            .collect::<Option<_>>(),
        _ => None,
    }
    .ok_or_else(|| {
        invalid(
            "layout must be a List of texts, one for each row, such as [\"AAB\", \"CCB\"]".into(),
        )
    })?;
    let columns = rows.first().map_or(0, Vec::len);
    if columns == 0 || rows.iter().any(|row| row.len() != columns) {
        return Err(invalid(
            "layout rows must all have the same number of letters".into(),
        ));
    }
    let letters: Vec<char> = ('A'..='Z').chain('a'..='z').collect();
    if panels > letters.len() {
        return Err(invalid(format!(
            "layout takes at most {} panels",
            letters.len()
        )));
    }
    for letter in rows.iter().flatten() {
        if *letter != '.' && !letters[..panels].contains(letter) {
            return Err(invalid(format!(
                "layout has '{letter}', but the {panels} panels are {} to {}",
                letters[0],
                letters[panels - 1]
            )));
        }
    }
    let cells = letters[..panels]
        .iter()
        .map(|letter| {
            let held: Vec<(usize, usize)> = (0..rows.len())
                .flat_map(|row| (0..columns).map(move |column| (row, column)))
                .filter(|&(row, column)| rows[row][column] == *letter)
                .collect();
            let (Some(top), Some(left), Some(bottom), Some(right)) = (
                held.iter().map(|cell| cell.0).min(),
                held.iter().map(|cell| cell.1).min(),
                held.iter().map(|cell| cell.0).max(),
                held.iter().map(|cell| cell.1).max(),
            ) else {
                return Err(invalid(format!("layout has no cell for panel {letter}")));
            };
            let (height, width) = (bottom - top + 1, right - left + 1);
            if held.len() != height * width {
                return Err(invalid(format!(
                    "layout: panel {letter} is not a rectangle"
                )));
            }
            Ok([top, left, height, width])
        })
        .collect::<Result<_>>()?;
    Ok((columns, rows.len(), cells))
}

impl GridLayout {
    pub(super) fn new(
        opts: &RecordMap,
        panels: usize,
        panel_width: f64,
        panel_height: f64,
    ) -> Result<Self> {
        let (columns, rows, cells) = match opts.get("layout") {
            Some(value) => {
                let (columns, rows, cells) = drawn_layout(value, panels)?;
                let asked = get_opt_f64(opts, "columns", columns as f64);
                if asked != columns as f64 {
                    return Err(invalid(format!(
                        "columns is {asked}, but layout has {columns}; give one of the two"
                    )));
                }
                (columns, rows, cells)
            }
            None => {
                let columns = get_opt_f64(opts, "columns", (panels as f64).sqrt().ceil()) as usize;
                if columns == 0 || columns > panels.max(1) {
                    return Err(invalid(
                        "columns must be an integer between 1 and the panel count".into(),
                    ));
                }
                if get_opt_f64(opts, "columns", columns as f64).fract() != 0.0 {
                    return Err(invalid("columns must be an integer".into()));
                }
                let cells = (0..panels)
                    .map(|index| [index / columns, index % columns, 1, 1])
                    .collect();
                (columns, panels.div_ceil(columns), cells)
            }
        };
        Ok(Self {
            columns,
            rows,
            cells,
            widths: weights(opts, "widths", columns, panel_width)?,
            heights: weights(opts, "heights", rows, panel_height)?,
            drawn: opts.contains_key("layout"),
        })
    }

    /// Whether every panel has a cell of the same size, as without `widths`,
    /// `heights` and `layout`.
    pub(super) fn equal(&self) -> bool {
        self.widths.is_none() && self.heights.is_none() && !self.drawn
    }

    /// The start and length of `span` cells from `first`.
    fn extent(
        sizes: &Option<Vec<f64>>,
        usual: f64,
        gap: f64,
        first: usize,
        span: usize,
    ) -> (f64, f64) {
        let gaps = (span - 1) as f64 * gap;
        match sizes {
            Some(sizes) => (
                sizes[..first].iter().sum::<f64>() + first as f64 * gap,
                sizes[first..first + span].iter().sum::<f64>() + gaps,
            ),
            None => (first as f64 * (usual + gap), span as f64 * usual + gaps),
        }
    }

    /// x, y, width and height of a panel, from the corner of the grid.
    pub(super) fn place(&self, panel: usize, width: f64, height: f64, gap: f64) -> [f64; 4] {
        let [row, column, row_span, column_span] = self.cells[panel];
        let (x, w) = Self::extent(&self.widths, width, gap, column, column_span);
        let (y, h) = Self::extent(&self.heights, height, gap, row, row_span);
        [x, y, w, h]
    }
}

/// A legend of names and colours, as a panel declares it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PanelLegend {
    pub(super) title: String,
    /// Name, and colour as `#rrggbb`.
    pub(super) entries: Vec<(String, String)>,
}

/// The opening tag of a legend. `left` is where the legend starts when only
/// the legend is to the right of it.
pub(crate) fn legend_group_open<'a>(
    title: &str,
    entries: impl Iterator<Item = (&'a str, &'a str)>,
    left: Option<f64>,
) -> String {
    let entries: Vec<[String; 2]> = entries
        .map(|(name, colour)| {
            let [r, g, b, _] = colour_to_rgba(colour, 1.0);
            [name.to_string(), format!("#{r:02x}{g:02x}{b:02x}")]
        })
        .collect();
    let json = serde_json::json!({ "title": title, "entries": entries }).to_string();
    let left = left
        .map(|left| format!(" data-legend-left=\"{left:.1}\""))
        .unwrap_or_default();
    format!("<g data-legend=\"{}\"{left}>", escape_mark(&json))
}

fn unescape(text: &str) -> String {
    text.replace("&#61;", "=")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The legend of a panel, the panel without it, and how much of the panel's
/// width is in use once it is gone.
pub(super) fn take_legend(svg: &str, width: f64) -> Option<(PanelLegend, String, f64)> {
    let group = regex::Regex::new(
        r#"(?s)<g data-legend="([^"]*)"(?: data-legend-left="([0-9.]+)")?>.*?</g>"#,
    )
    .unwrap();
    let found = group.captures(svg)?;
    let parsed: serde_json::Value = serde_json::from_str(&unescape(&found[1])).ok()?;
    let entries = parsed["entries"]
        .as_array()?
        .iter()
        .map(|entry| {
            Some((
                entry[0].as_str()?.to_string(),
                entry[1].as_str()?.to_string(),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    let legend = PanelLegend {
        title: parsed["title"].as_str()?.to_string(),
        entries,
    };
    let rest = group.replace_all(svg, "").into_owned();
    let used = match found
        .get(2)
        .and_then(|left| left.as_str().parse::<f64>().ok())
    {
        Some(left) => text_extent(&rest).max(left).min(width),
        None => width,
    };
    Some((legend, rest, used))
}

/// How far to the right the text of a figure reaches, so that a title longer
/// than the panel is not cut when the legend's margin is.
fn text_extent(svg: &str) -> f64 {
    let text = regex::Regex::new(r#"<text([^>]*)>([^<]*)"#).unwrap();
    let attribute = |tag: &str, name: &str| {
        regex::Regex::new(&format!(r#"\s{name}=["']([^"']*)["']"#))
            .unwrap()
            .captures(tag)
            .map(|found| found[1].to_string())
    };
    text.captures_iter(svg)
        .filter(|found| !found[1].contains("rotate("))
        .filter_map(|found| {
            let number = |name: &str| attribute(&found[1], name)?.parse::<f64>().ok();
            let length = estimate_text_width(&unescape(&found[2]), number("font-size")?);
            let x = number("x")?;
            Some(match attribute(&found[1], "text-anchor").as_deref() {
                Some("middle") => x + length / 2.0,
                Some("end") => x,
                _ => x + length,
            })
        })
        .fold(0.0, f64::max)
        + 6.0
}

/// The legend the panels share, from those that have one.
pub(super) fn shared_legend(panels: &[(usize, PanelLegend)]) -> Result<PanelLegend> {
    let Some((first, legend)) = panels.first() else {
        return Err(invalid(
            "legend \"shared\" needs a panel with a legend of names and colours".into(),
        ));
    };
    let mut shared = legend.clone();
    let mut titled = first;
    for (panel, other) in &panels[1..] {
        // Some plots write no title over their legend, and one is enough.
        let same_title =
            shared.title.is_empty() || other.title.is_empty() || shared.title == other.title;
        if other.entries != shared.entries || !same_title {
            let against = if other.entries != shared.entries {
                first
            } else {
                titled
            };
            return Err(invalid(format!(
                "legend \"shared\": panels {} and {} have different {}; leave each its own, or give a Table with label and color",
                spreadsheet_panel_tag(*against),
                spreadsheet_panel_tag(*panel),
                if same_title { "legends" } else { "legend titles" }
            )));
        }
        if shared.title.is_empty() && !other.title.is_empty() {
            shared.title = other.title.clone();
            titled = panel;
        }
    }
    Ok(shared)
}

impl SvgCanvas {
    /// Put the elements drawn since `start` in a group that says which legend
    /// they are.
    pub(crate) fn legend_group<'a>(
        &mut self,
        start: usize,
        title: &str,
        entries: impl Iterator<Item = (&'a str, &'a str)>,
        left: Option<f64>,
    ) {
        if start >= self.elements.len() {
            return;
        }
        let open = legend_group_open(title, entries, left);
        self.elements[start].insert_str(0, &open);
        self.elements.last_mut().unwrap().push_str("</g>");
    }
}
