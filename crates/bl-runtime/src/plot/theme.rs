//! Theme for BioLang plots.
//!
//! Split out of `plot/mod.rs` without changing behaviour: every figure
//! renders byte for byte as it did before.

use super::*;
use bl_core::value::RecordMap;
use std::sync::OnceLock;

/// Categorical colours, in the order they are handed out.
///
/// Callers index this modulo its length, so a plot with more groups than
/// colours silently reuses them. At eight that happened constantly: clustering
/// 2700 PBMCs gave eleven groups, and clusters 8, 9 and 10 came out the same
/// colours as 0, 1 and 2 - two different cell types sharing a colour on the one
/// figure the whole analysis is read from. Single-cell work routinely produces
/// fifteen to thirty clusters.
///
/// The first eight are unchanged, so existing figures keep the colours they
/// had. The rest extend Tableau's twenty with darker and lighter variants,
/// ordered so that adjacent entries stay distinguishable - neighbouring indices
/// are what a reader has to tell apart.
pub(crate) const PALETTE: [&str; 24] = [
    // Tableau 10 (the original eight, order preserved)
    "#4e79a7", "#f28e2b", "#e15759", "#76b7b2", "#59a14f", "#edc948", "#b07aa1", "#ff9da7",
    // Tableau 10, remaining two
    "#9c755f", "#bab0ac", // Tableau 20 pairs, picked for contrast against the above
    "#a0cbe8", "#ffbe7d", "#8cd17d", "#b6992d", "#86bcb6", "#fabfd2", "#d37295", "#d4a6c8",
    // Deeper tones, so a long legend does not drift pale
    "#1b4965", "#7a4419", "#8b2e2e", "#2d6a4f", "#5a189a", "#0b525b",
];

/// A ggplot/Seurat-like discrete palette for single-cell figures.
///
/// This is opt-in through `{theme: "seurat"}` so generic BioLang plots retain
/// their existing colours. The ordering starts with the familiar ggplot hues
/// and then uses high-contrast extensions for datasets with many clusters.
pub(crate) const SEURAT_PALETTE: [&str; 24] = [
    "#f8766d", "#7cae00", "#00bfc4", "#c77cff", "#e58700", "#00ba38", "#619cff", "#f564e3",
    "#b79f00", "#00c08b", "#00a9ff", "#cd9600", "#7b61a8", "#00a08a", "#ff6f91", "#6a994e",
    "#1982c4", "#ff924c", "#8ac926", "#6a4c93", "#d81159", "#218380", "#fbb13c", "#5f0f40",
];

/// R `scales::hue_pal()`, the discrete colour scale ggplot2 uses by default.
///
/// ggplot recomputes evenly spaced hues for each group count, so a fixed table
/// is only correct at the single `n` it was copied from. Hues start at 15
/// degrees and step by 360/n at chroma 100 and luminance 65 in CIE-LUV, then
/// convert to sRGB against the D65 white point that R's `hcl()` assumes.
pub(crate) fn hue_palette(count: usize) -> Vec<String> {
    let count = count.max(1);
    (0..count)
        .map(|index| {
            let hue = (15.0 + 360.0 * index as f64 / count as f64).to_radians();
            luv_to_hex(65.0, 100.0 * hue.cos(), 100.0 * hue.sin())
        })
        .collect()
}

/// Text in the order R's sort() and factor() give it in an English locale:
/// letters regardless of case (cKO before WT), a lower-case letter before its
/// capital when that is all that differs. ggplot's groups and pheatmap's
/// annotations take their colours in this order.
pub(crate) fn r_text_order(values: &mut [String]) {
    values.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| b.cmp(a))
    });
}

/// CIE-LUV to sRGB, matching R's `hcl()` including its out-of-gamut clamp.
fn luv_to_hex(lightness: f64, u_star: f64, v_star: f64) -> String {
    const WHITE_X: f64 = 95.047;
    const WHITE_Y: f64 = 100.0;
    const WHITE_Z: f64 = 108.883;
    if lightness <= 0.0 {
        return "#000000".to_string();
    }
    let denominator = WHITE_X + 15.0 * WHITE_Y + 3.0 * WHITE_Z;
    let u = u_star / (13.0 * lightness) + 4.0 * WHITE_X / denominator;
    let v = v_star / (13.0 * lightness) + 9.0 * WHITE_Y / denominator;
    let y = WHITE_Y
        * if lightness > 8.0 {
            ((lightness + 16.0) / 116.0).powi(3)
        } else {
            lightness / 903.3
        };
    let x = y * 9.0 * u / (4.0 * v);
    let z = y * (12.0 - 3.0 * u - 20.0 * v) / (4.0 * v);
    let (x, y, z) = (x / 100.0, y / 100.0, z / 100.0);
    let linear = [
        3.240479 * x - 1.537150 * y - 0.498535 * z,
        -0.969256 * x + 1.875992 * y + 0.041556 * z,
        0.055648 * x - 0.204043 * y + 1.057311 * z,
    ];
    // `hcl(fixup = TRUE)` is R's default: clamp rather than refuse a hue that
    // falls outside sRGB.
    let channel = |value: f64| -> u8 {
        let gamma = if value <= 0.003_130_8 {
            12.92 * value
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        (gamma * 255.0).round().clamp(0.0, 255.0) as u8
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(linear[0]),
        channel(linear[1]),
        channel(linear[2])
    )
}

pub(crate) fn sequential_color(t: f64) -> String {
    let t = t.clamp(0.0, 1.0);
    let r = (64.0 + t * 191.0) as u8;
    let g = (64.0 + (1.0 - (2.0 * t - 1.0).abs()) * 128.0) as u8;
    let b = (255.0 - t * 191.0) as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Perceptually ordered blue-green-yellow ramp for publication figures.
///
/// Equal numerical steps should look approximately equal in the legend. The
/// historical blue-red ramp is retained by the default theme; this ramp is
/// intentionally opt-in because colour changes are analytically visible.
pub(crate) fn publication_sequential_color(t: f64) -> String {
    const STOPS: [(f64, [u8; 3]); 5] = [
        (0.00, [68, 1, 84]),
        (0.25, [59, 82, 139]),
        (0.50, [33, 145, 140]),
        (0.75, [94, 201, 98]),
        (1.00, [253, 231, 37]),
    ];
    let value = t.clamp(0.0, 1.0);
    let upper = STOPS
        .iter()
        .position(|(at, _)| value <= *at)
        .unwrap_or(STOPS.len() - 1);
    let lower = upper.saturating_sub(1);
    let (lo_at, lo) = STOPS[lower];
    let (hi_at, hi) = STOPS[upper];
    let local = if (hi_at - lo_at).abs() < f64::EPSILON {
        0.0
    } else {
        (value - lo_at) / (hi_at - lo_at)
    };
    // Work in floating point because some channels decrease between stops.
    let channel = |index: usize| {
        (f64::from(lo[index]) + local * (f64::from(hi[index]) - f64::from(lo[index]))).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(0), channel(1), channel(2))
}

/// Perceptually balanced blue-white-red ramp for values centred on zero.
///
/// Dot plots encode a per-gene z-score, where zero has scientific meaning.
/// A sequential ramp makes a neutral value look like an intermediate amount;
/// this diverging ramp instead gives negative and positive departures equal
/// visual weight. As with the other publication colours, it is opt-in so
/// existing figures retain their historical output.
pub(crate) fn publication_diverging_color(t: f64) -> String {
    const STOPS: [(f64, [u8; 3]); 3] = [
        (0.0, [59, 76, 192]),
        (0.5, [247, 247, 247]),
        (1.0, [180, 4, 38]),
    ];
    let value = t.clamp(0.0, 1.0);
    let upper = STOPS
        .iter()
        .position(|(at, _)| value <= *at)
        .unwrap_or(STOPS.len() - 1);
    let lower = upper.saturating_sub(1);
    let (lo_at, lo) = STOPS[lower];
    let (hi_at, hi) = STOPS[upper];
    let local = if (hi_at - lo_at).abs() < f64::EPSILON {
        0.0
    } else {
        (value - lo_at) / (hi_at - lo_at)
    };
    let channel = |index: usize| {
        (f64::from(lo[index]) + local * (f64::from(hi[index]) - f64::from(lo[index]))).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(0), channel(1), channel(2))
}

/// Seurat FeaturePlot's familiar low-expression grey to high-expression blue.
pub(crate) fn seurat_feature_color(t: f64) -> String {
    let t = t.clamp(0.0, 1.0);
    let channel = |low: f64, high: f64| (low + t * (high - low)).round() as u8;
    let r = channel(211.0, 0.0);
    let g = channel(211.0, 0.0);
    let b = channel(211.0, 255.0);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// A palette asked for by name with `{palette: "..."}`. All three can be told
/// apart with the common forms of colour blindness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NamedPalette {
    OkabeIto,
    Viridis,
    Cividis,
}

impl NamedPalette {
    pub(crate) const NAMES: [&'static str; 3] = ["okabe_ito", "viridis", "cividis"];

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().replace('-', "_").as_str() {
            "okabe_ito" => Some(Self::OkabeIto),
            "viridis" => Some(Self::Viridis),
            "cividis" => Some(Self::Cividis),
            _ => None,
        }
    }

    /// The colour of group `index` of `count`. Viridis and cividis are spread
    /// evenly over the groups; Okabe and Ito's eight repeat past the eighth.
    fn category(self, index: usize, count: usize, dark: bool) -> &'static str {
        if self == Self::OkabeIto {
            return OKABE_ITO[index % OKABE_ITO.len()];
        }
        let count = count.max(1);
        let t = (index % count) as f64 / (count - 1).max(1) as f64;
        if !dark {
            return self.ramp(t, false);
        }
        // Groups are drawn as points and bars, so each has to stand out.
        static LIGHTER: [OnceLock<Vec<String>>; 2] = [OnceLock::new(), OnceLock::new()];
        let (colours, lighter) = match self {
            Self::Cividis => (&CIVIDIS, &LIGHTER[1]),
            Self::OkabeIto | Self::Viridis => (&VIRIDIS, &LIGHTER[0]),
        };
        &lighter.get_or_init(|| colours.iter().map(|c| legible_on_dark(c)).collect())
            [Self::step(t, true)]
    }

    /// The colour at `t` from 0 to 1. Okabe and Ito's set has no order, so a
    /// value drawn under it takes viridis. On a dark page the scale starts a
    /// fifth of the way up, as its first colours are as dark as the page.
    fn ramp(self, t: f64, dark: bool) -> &'static str {
        let step = Self::step(t, dark);
        match self {
            Self::OkabeIto | Self::Viridis => VIRIDIS[step],
            Self::Cividis => CIVIDIS[step],
        }
    }

    fn step(t: f64, dark: bool) -> usize {
        let t = t.clamp(0.0, 1.0);
        let t = if dark { 0.2 + 0.8 * t } else { t };
        (t * 255.0).round() as usize
    }
}

/// Colours that plots draw marks, lines and notes in and that stand out less
/// than 3 to 1 from the dark page at the opacity of a point (0.7), with what
/// the dark theme draws instead. Those of one palette are picked to stay
/// apart from its other colours.
const DARK_MARKS: [(&str, &str); 34] = [
    ("#4e79a7", "#6a92c8"),
    ("#e15759", "#e86566"),
    ("#9c755f", "#aa8a7a"),
    ("#1b4965", "#3a9bdc"),
    ("#7a4419", "#c5783e"),
    ("#8b2e2e", "#d36988"),
    ("#2d6a4f", "#3d9c70"),
    ("#5a189a", "#a771e6"),
    ("#0b525b", "#2c9aa6"),
    ("#0072b2", "#3191d8"),
    ("#d55e00", "#e0691a"),
    ("#7b61a8", "#9a86c0"),
    ("#1982c4", "#3f93d6"),
    ("#6a4c93", "#917be1"),
    ("#d81159", "#ef538a"),
    ("#218380", "#45989a"),
    ("#5f0f40", "#be7498"),
    ("#d62728", "#e46263"),
    ("#6b7280", "#848a95"),
    ("#475569", "#818b98"),
    ("#4575b4", "#648cc0"),
    ("#d73027", "#e1655e"),
    ("#f44336", "#f55549"),
    ("#555555", "#8a8a8a"),
    ("#cc2222", "#dc6767"),
    ("#343a40", "#878a8e"),
    ("#5f6b76", "#828b94"),
    ("#f01505", "#f4564a"),
    ("#c048c0", "#ca64ca"),
    ("#595959", "#8a8a8a"),
    ("#7f7f7f", "#8a8a8a"),
    ("#64748b", "#7d8b9e"),
    ("#5f6368", "#b4b9c2"),
    ("#686d76", "#9aa0aa"),
];

/// The palette named in a plot's options. A list of colours is read by the
/// plots that take one; a name nothing knows is a warning, as the figure is
/// still drawn in its usual colours.
fn named_palette(opts: &RecordMap) -> Option<NamedPalette> {
    let name = match opts.get("palette") {
        Some(Value::Str(name)) if !name.is_empty() => name,
        _ => return None,
    };
    let palette = NamedPalette::from_name(name);
    if palette.is_none() && !name.eq_ignore_ascii_case("ggplot") {
        bl_core::warnings::warn_once_keyed(
            &format!("unknown palette {name}"),
            &format!(
                "unknown palette \"{name}\" is ignored; the names are {}",
                NamedPalette::NAMES.join(", ")
            ),
        );
    }
    palette
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PlotThemeKind {
    Legacy,
    Publication,
    Minimal,
    Ggplot,
    Classic,
    Dark,
}

/// Presentation tokens shared by runtime and biological plots.
///
/// Plot geometry must not know about fonts, grids, or journal sizing. Keeping
/// those decisions here lets an existing figure retain its historical output
/// while `{theme: "publication"}` opts into the more carefully laid-out form.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlotTheme {
    pub(crate) kind: PlotThemeKind,
    pub(crate) name: &'static str,
    pub(crate) font_family: &'static str,
    pub(crate) text_colour: &'static str,
    pub(crate) axis_colour: &'static str,
    pub(crate) grid_colour: &'static str,
    pub(crate) panel_colour: &'static str,
    pub(crate) background_colour: &'static str,
    pub(crate) title_size: f64,
    pub(crate) subtitle_size: f64,
    pub(crate) axis_title_size: f64,
    pub(crate) tick_size: f64,
    pub(crate) legend_size: f64,
    pub(crate) caption_size: f64,
    pub(crate) axis_width: f64,
    pub(crate) grid_width: f64,
    /// Set by `{palette: "..."}`, for the plots' group and value colours.
    pub(crate) palette: Option<NamedPalette>,
}

impl PlotTheme {
    pub(crate) fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "publication" | "paper" => Self {
                kind: PlotThemeKind::Publication,
                name: "publication",
                font_family: "Arial, Helvetica, sans-serif",
                text_colour: "#202124",
                axis_colour: "#303238",
                grid_colour: "#e5e7eb",
                panel_colour: "#ffffff",
                background_colour: "#ffffff",
                title_size: 17.0,
                subtitle_size: 11.5,
                axis_title_size: 12.0,
                tick_size: 10.5,
                legend_size: 10.5,
                caption_size: 9.0,
                axis_width: 1.0,
                grid_width: 0.75,
                palette: None,
            },
            // ggplot2 `theme_classic()`: white panel, no grid, black axes.
            "classic" => Self {
                kind: PlotThemeKind::Classic,
                name: "classic",
                font_family: "Arial, Helvetica, sans-serif",
                text_colour: "#333333",
                axis_colour: "#000000",
                grid_colour: "#ffffff",
                panel_colour: "#ffffff",
                background_colour: "#ffffff",
                title_size: 16.0,
                subtitle_size: 11.0,
                axis_title_size: 13.0,
                tick_size: 11.0,
                legend_size: 12.0,
                caption_size: 9.0,
                axis_width: 1.0,
                grid_width: 0.0,
                palette: None,
            },
            // For dark pages and slides. `on_background` turns the dark ink
            // that plots draw themselves light as well.
            "dark" => Self {
                kind: PlotThemeKind::Dark,
                name: "dark",
                font_family: "Arial, Helvetica, sans-serif",
                text_colour: "#e6e8eb",
                axis_colour: "#b4b9c2",
                grid_colour: "#33373f",
                panel_colour: "#1b1e24",
                background_colour: "#1b1e24",
                title_size: 16.0,
                subtitle_size: 11.0,
                axis_title_size: 11.5,
                tick_size: 10.0,
                legend_size: 10.0,
                caption_size: 8.5,
                axis_width: 0.8,
                grid_width: 0.65,
                palette: None,
            },
            "minimal" => Self {
                kind: PlotThemeKind::Minimal,
                name: "minimal",
                font_family: "Arial, Helvetica, sans-serif",
                text_colour: "#202124",
                axis_colour: "#4b4f58",
                grid_colour: "#eef0f2",
                panel_colour: "#ffffff",
                background_colour: "#ffffff",
                title_size: 16.0,
                subtitle_size: 11.0,
                axis_title_size: 11.5,
                tick_size: 10.0,
                legend_size: 10.0,
                caption_size: 8.5,
                axis_width: 0.8,
                grid_width: 0.65,
                palette: None,
            },
            // Compatibility preset for lessons that reproduce an analysis
            // originally taught with ggplot2. This is deliberately a visual
            // preset only; it does not change the data or plot geometry.
            "ggplot" | "ggplot2" => Self {
                kind: PlotThemeKind::Ggplot,
                name: "ggplot",
                font_family: "Arial, Helvetica, sans-serif",
                text_colour: "#333333",
                axis_colour: "#333333",
                grid_colour: "#ffffff",
                panel_colour: "#ebebeb",
                background_colour: "#ffffff",
                title_size: 16.0,
                subtitle_size: 11.0,
                axis_title_size: 13.0,
                tick_size: 11.0,
                legend_size: 12.0,
                caption_size: 9.0,
                axis_width: 0.8,
                grid_width: 1.0,
                palette: None,
            },
            // `seurat` intentionally remains presentation-compatible with the
            // old renderer. It changes palettes in biological plots, not the
            // whole layout. Existing saved figures therefore do not move.
            _ => Self {
                kind: PlotThemeKind::Legacy,
                name: "biolang",
                font_family: "sans-serif",
                text_colour: "#111111",
                axis_colour: "#333333",
                grid_colour: "#ffffff",
                panel_colour: "#ffffff",
                background_colour: "#ffffff",
                title_size: 16.0,
                subtitle_size: 11.0,
                axis_title_size: 13.0,
                tick_size: 11.0,
                legend_size: 12.0,
                caption_size: 9.0,
                axis_width: 1.0,
                grid_width: 0.0,
                palette: None,
            },
        }
    }

    pub(crate) fn is_adaptive(self) -> bool {
        self.kind != PlotThemeKind::Legacy
    }

    pub(crate) fn is_dark(self) -> bool {
        self.kind == PlotThemeKind::Dark
    }

    /// The colour of group `index` of `count`: the named palette's if one was
    /// asked for, or `usual`.
    pub(crate) fn category(self, index: usize, count: usize, usual: &'static str) -> &'static str {
        self.palette.map_or(usual, |palette| {
            palette.category(index, count, self.is_dark())
        })
    }

    /// The colours of `count` groups where ggplot2's hues are the usual ones.
    pub(crate) fn group_colours(self, count: usize) -> Vec<String> {
        match self.palette {
            Some(palette) => (0..count)
                .map(|index| palette.category(index, count, self.is_dark()).to_string())
                .collect(),
            None => hue_palette(count),
        }
    }

    /// The colour of the value at `t` from 0 to 1 under a named palette.
    pub(crate) fn ramp(self, t: f64) -> Option<String> {
        self.palette
            .map(|palette| palette.ramp(t, self.is_dark()).to_string())
    }

    /// The colour of a point or bar for the value at `t` from 0 to 1: that of
    /// the named palette, or of `usual` without one. On the dark page every
    /// value has to stand out, so a palette starts at its first colour that
    /// does. A heatmap, whose cells fill their area, takes [`Self::ramp`].
    pub(crate) fn mark_ramp(self, t: f64, usual: impl Fn(f64) -> String) -> String {
        let t = t.clamp(0.0, 1.0);
        match self.palette {
            Some(palette) if self.is_dark() => {
                let (colours, first) = match palette {
                    NamedPalette::Cividis => (&CIVIDIS, 148),
                    NamedPalette::OkabeIto | NamedPalette::Viridis => (&VIRIDIS, 141),
                };
                let step = first as f64 + (255 - first) as f64 * t;
                colours[step.round() as usize].to_string()
            }
            Some(palette) => palette.ramp(t, false).to_string(),
            None if self.is_dark() => legible_on_dark(&usual(t)),
            None => usual(t),
        }
    }

    /// The opacity of a line or shape drawn at `usual` on a white page. On the
    /// dark page it is at least that of a point.
    pub(crate) fn mark_opacity(self, usual: f64) -> f64 {
        if self.is_dark() {
            usual.max(super::raster::POINT_ALPHA)
        } else {
            usual
        }
    }

    /// The attributes of a see-through area in `colour`. On the dark page it
    /// has an outline, which is not see-through, to show where it ends.
    pub(crate) fn area_style(self, colour: &str, opacity: &str) -> String {
        if self.is_dark() {
            format!(
                r#"fill="{colour}" fill-opacity="{opacity}" stroke="{colour}" stroke-width="1.5""#
            )
        } else {
            format!(r#"fill="{colour}" opacity="{opacity}""#)
        }
    }

    /// `element`, an SVG element, as it should show on this theme's
    /// background. Plots draw outlines, whiskers and guides in fixed blacks
    /// and pale greys, and their marks in colours picked for a white page: on
    /// the dark theme the blacks become its axis colour, the pale greys its
    /// grid colour, and the colours that would be hard to see their lighter
    /// [`DARK_MARKS`]. Black text keeps its fill, as labels inside a cell are
    /// picked against the cell.
    pub(crate) fn on_background(self, element: &str) -> String {
        let text = element.starts_with("<text");
        let mut out = String::with_capacity(element.len());
        let mut rest = element;
        while let Some((start, stroke)) = [(" fill=\"", false), (" stroke=\"", true)]
            .iter()
            .filter_map(|&(name, stroke)| Some((rest.find(name)? + name.len(), stroke)))
            .min()
        {
            let end = start + rest[start..].find('"').unwrap_or(rest.len() - start);
            out.push_str(&rest[..start]);
            out.push_str(self.ink(&rest[start..end], stroke || !text));
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    /// A colour as it is drawn on this theme's background; `neutral` says
    /// whether blacks and pale greys are to change too.
    pub(crate) fn ink(self, colour: &str, neutral: bool) -> &str {
        const BLACKS: [&str; 9] = [
            "#000", "#000000", "#111", "#111111", "#202020", "#222", "#333", "#333333", "black",
        ];
        const PALE: [&str; 6] = ["#ccc", "#ddd", "#eee", "#cccccc", "#dddddd", "#eeeeee"];
        if !self.is_dark() {
            return colour;
        }
        if BLACKS.contains(&colour) {
            return if neutral { self.axis_colour } else { colour };
        }
        if PALE.contains(&colour) {
            return if neutral { self.grid_colour } else { colour };
        }
        DARK_MARKS
            .iter()
            .find(|(usual, _)| usual.eq_ignore_ascii_case(colour))
            .map_or(colour, |(_, shown)| shown)
    }
}

/// `colour`, a `#rrggbb`, mixed with as much white as it takes to stand out
/// 3 to 1 from the dark page at the opacity points are drawn with.
fn legible_on_dark(colour: &str) -> String {
    let Some(([r, g, b], _)) = super::raster::parse_css_colour(colour) else {
        return colour.to_string();
    };
    let mixed = |white: f64| {
        [r, g, b].map(|channel| (f64::from(channel) + (255.0 - f64::from(channel)) * white).round())
    };
    let white = (0..=100)
        .map(|step| f64::from(step) / 100.0)
        .find(|&white| contrast_on_dark(mixed(white), super::raster::POINT_ALPHA) >= 3.0)
        .unwrap_or(1.0);
    let [r, g, b] = mixed(white).map(|channel| channel as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The contrast ratio of WCAG 2 between the dark page and a colour drawn on
/// it at `opacity`.
fn contrast_on_dark(colour: [f64; 3], opacity: f64) -> f64 {
    const PAGE: [f64; 3] = [27.0, 30.0, 36.0];
    let luminance = |colour: [f64; 3]| {
        let [r, g, b] = colour.map(|channel| {
            let channel = channel / 255.0;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let shown: [f64; 3] = std::array::from_fn(|i| colour[i] * opacity + PAGE[i] * (1.0 - opacity));
    (luminance(shown) + 0.05) / (luminance(PAGE) + 0.05)
}

pub(crate) fn plot_theme(opts: &RecordMap) -> PlotTheme {
    PlotTheme {
        palette: named_palette(opts),
        ..PlotTheme::from_name(get_opt_str(opts, "theme", "biolang"))
    }
}

/// Theme for the statistical plot family.
///
/// These plots reproduce analyses that are taught in R, so they default to
/// ggplot2's appearance rather than BioLang's legacy palette. Biological
/// figures keep `plot_theme` and its historical look. `{theme: "..."}`
/// overrides either.
pub(crate) fn stats_plot_theme(opts: &RecordMap) -> PlotTheme {
    PlotTheme {
        palette: named_palette(opts),
        ..PlotTheme::from_name(get_opt_str(opts, "theme", "ggplot"))
    }
}
