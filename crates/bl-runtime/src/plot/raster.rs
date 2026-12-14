//! Raster for BioLang plots.
//!
//! Split out of `plot/mod.rs` without changing behaviour: every figure
//! renders byte for byte as it did before.

use super::*;
use bl_core::value::RecordMap;

/// A CSS colour as RGBA, with `alpha` multiplied into its own opacity.
///
/// The rastered and vector paths have to agree on colour as well as position,
/// or the same plot changes appearance when it crosses the raster threshold.
/// On the vector path the SVG viewer reads the colour, so everything a viewer
/// takes is read here too: names, `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
/// `rgb()` and `hsl()`. A viewer paints a colour it cannot read black, and so
/// does this.
pub(crate) fn colour_to_rgba(colour: &str, alpha: f64) -> [u8; 4] {
    let ([r, g, b], own) = parse_css_colour(colour).unwrap_or(([0, 0, 0], 1.0));
    [r, g, b, (alpha.clamp(0.0, 1.0) * own * 255.0) as u8]
}

/// The RGB value and opacity of a CSS colour, or None if it is not one.
pub(crate) fn parse_css_colour(colour: &str) -> Option<([u8; 3], f64)> {
    let colour = colour.trim().to_ascii_lowercase();
    if let Some(digits) = colour.strip_prefix('#') {
        let nibbles: Vec<u8> = digits
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        let bytes: Vec<u8> = match nibbles.len() {
            3 | 4 => nibbles.iter().map(|d| d * 17).collect(),
            6 | 8 => nibbles.chunks(2).map(|d| d[0] * 16 + d[1]).collect(),
            _ => return None,
        };
        let opacity = bytes.get(3).map_or(1.0, |a| f64::from(*a) / 255.0);
        return Some(([bytes[0], bytes[1], bytes[2]], opacity));
    }
    if colour == "none" || colour == "transparent" {
        return Some(([0, 0, 0], 0.0));
    }
    if let Some((kind, rest)) = colour.split_once('(') {
        let parts: Vec<&str> = rest
            .strip_suffix(')')?
            .split([',', ' ', '/'])
            .filter(|part| !part.is_empty())
            .collect();
        if !(3..=4).contains(&parts.len()) {
            return None;
        }
        // A number, or a percentage of `whole`.
        let number = |text: &str, whole: f64| -> Option<f64> {
            let value = match text.strip_suffix('%') {
                Some(percent) => percent.parse::<f64>().ok()? / 100.0 * whole,
                None => text.parse::<f64>().ok()?,
            };
            value.is_finite().then_some(value)
        };
        let opacity = match parts.get(3) {
            Some(text) => number(text, 1.0)?.clamp(0.0, 1.0),
            None => 1.0,
        };
        let byte = |value: f64| value.round().clamp(0.0, 255.0) as u8;
        return match kind {
            "rgb" | "rgba" => Some((
                [
                    byte(number(parts[0], 255.0)?),
                    byte(number(parts[1], 255.0)?),
                    byte(number(parts[2], 255.0)?),
                ],
                opacity,
            )),
            "hsl" | "hsla" => {
                let hue = number(parts[0].trim_end_matches("deg"), 360.0)?.rem_euclid(360.0);
                let saturation = number(parts[1], 1.0)?.clamp(0.0, 1.0);
                let lightness = number(parts[2], 1.0)?.clamp(0.0, 1.0);
                let spread = saturation * lightness.min(1.0 - lightness);
                let channel = |offset: f64| {
                    let k = (offset + hue / 30.0) % 12.0;
                    byte(255.0 * (lightness - spread * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)))
                };
                Some(([channel(0.0), channel(8.0), channel(4.0)], opacity))
            }
            _ => None,
        };
    }
    CSS_COLOURS
        .binary_search_by(|(name, _)| (*name).cmp(colour.as_str()))
        .ok()
        .map(|at| {
            let [_, r, g, b] = CSS_COLOURS[at].1.to_be_bytes();
            ([r, g, b], 1.0)
        })
}

/// The opacity `add_circle` writes into every point. The raster path applies it
/// as an alpha byte instead, so a plot looks the same either side of the
/// threshold.
pub(crate) const POINT_ALPHA: f64 = 0.7;

/// Vector circles are one DOM node each. They are ruinous in quantity: at
/// 200,000 points a scatter measures 13.8 MB and 200,012 elements, against
/// 892 KB and 12 for the same figure rasterised. The raster is flat in the
/// point count -- it is bounded by the pixels of the plot area, not the data --
/// so the crossover is a size, not a ratio.
///
/// Below the threshold vector wins on both size and speed, which is why this is
/// a threshold rather than a mode.
pub(crate) const DEFAULT_RASTER_THRESHOLD: usize = 20_000;

/// Whether a scatter draws as circles or as one image, and at what
/// supersampling.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RasterChoice {
    pub(crate) enabled: bool,
    pub(crate) scale: f64,
}

/// Read the shared `raster`, `raster_threshold` and `raster_scale` options.
///
/// Every scatter-like plot takes the same three, spelled the same way and
/// erroring the same way, so a caller who learns them on one plot knows them on
/// all of them. `builtin` only names the plot in those errors.
pub(crate) fn raster_choice(opts: &RecordMap, builtin: &str, count: usize) -> Result<RasterChoice> {
    let threshold = match opts.get("raster_threshold") {
        None => DEFAULT_RASTER_THRESHOLD,
        Some(Value::Int(value)) if *value > 0 => *value as usize,
        Some(Value::Float(value)) if value.is_finite() && *value >= 1.0 => *value as usize,
        Some(_) => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{builtin}() option 'raster_threshold' must be a positive number"),
                None,
            ))
        }
    };
    let enabled = match opts.get("raster") {
        None => count >= threshold,
        Some(Value::Bool(value)) => *value,
        Some(Value::Str(value)) => match value.to_ascii_lowercase().as_str() {
            "auto" => count >= threshold,
            "on" | "true" => true,
            "off" | "false" => false,
            _ => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("{builtin}() option 'raster' must be 'auto', 'on', 'off', or Bool"),
                    None,
                ))
            }
        },
        Some(_) => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{builtin}() option 'raster' must be 'auto', 'on', 'off', or Bool"),
                None,
            ))
        }
    };
    let scale = match opts.get("raster_scale") {
        None => 2.0,
        Some(Value::Int(value)) if (1..=4).contains(value) => *value as f64,
        Some(Value::Float(value)) if value.is_finite() && (1.0..=4.0).contains(value) => *value,
        Some(_) => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{builtin}() option 'raster_scale' must be between 1 and 4"),
                None,
            ))
        }
    };
    Ok(RasterChoice { enabled, scale })
}

/// Whether a plot was asked to thin, and at what pixel size.
pub(crate) fn thin_requested(opts: &RecordMap, builtin: &str) -> Result<bool> {
    match opts.get("thin") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::Str(value)) => match value.to_ascii_lowercase().as_str() {
            "on" | "true" => Ok(true),
            "off" | "false" => Ok(false),
            _ => Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("{builtin}() option 'thin' must be 'on', 'off', or Bool"),
                None,
            )),
        },
        Some(_) => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{builtin}() option 'thin' must be 'on', 'off', or Bool"),
            None,
        )),
    }
}

/// Keep at most one point per device pixel and drop the rest.
///
/// The contract is deliberately narrow, because this changes what a figure
/// shows and no figure should change quietly. A point is dropped only when
/// another point in the same set lands on the same device pixel, so coverage
/// is very nearly preserved and the extent of the cloud does not move in
/// either axis.
///
/// Very nearly, not exactly: a point is a disc, not a pixel. Two points can
/// share a cell and still have their discs reach a fraction of a pixel in
/// different directions, so an anti-aliased edge sliver can go unpainted.
/// Measured on a 60,000-variant Manhattan plot that was 54 pixels out of
/// 687,514 painted, or 0.008%, and no pixel was painted that would not have
/// been painted anyway.
///
/// What is genuinely lost is overdraw. Points are drawn at alpha 0.7, so a
/// saturated region normally accumulates towards opaque; painted once it
/// reads lighter. On that same figure the median painted pixel did not change
/// alpha at all and the 95th percentile moved by 3 of 255, but in the densest
/// pileups the change reached 138. Density stops being legible as shade, and
/// that is a real change to the figure -- which is why callers must opt in and
/// why they record the counts in the figure itself.
///
/// `rank` chooses the survivor within a cell: the largest value wins, so a
/// Manhattan plot passes -log10(p) and keeps the most significant variant in
/// every pixel -- the one a reader is looking for. Equal ranks resolve by
/// input order, so the result does not depend on hash iteration order.
///
/// Returns ascending indices into `points`, so relative draw order survives.
pub(crate) fn thin_to_pixel_grid(
    points: &[(f64, f64)],
    area: (f64, f64, f64, f64),
    scale: f64,
    rank: &[f64],
) -> Vec<usize> {
    use std::collections::hash_map::Entry;

    let (origin_x, origin_y, _, _) = area;
    let scale = scale.clamp(1.0, 4.0);
    let mut best: HashMap<(i64, i64), usize> = HashMap::with_capacity(points.len() / 4 + 1);
    for (index, &(px, py)) in points.iter().enumerate() {
        if !px.is_finite() || !py.is_finite() {
            continue;
        }
        let cell = (
            ((px - origin_x) * scale).floor() as i64,
            ((py - origin_y) * scale).floor() as i64,
        );
        match best.entry(cell) {
            Entry::Vacant(slot) => {
                slot.insert(index);
            }
            Entry::Occupied(mut slot) => {
                let held = *slot.get();
                let challenger = rank.get(index).copied().unwrap_or(0.0);
                let incumbent = rank.get(held).copied().unwrap_or(0.0);
                if challenger > incumbent {
                    slot.insert(index);
                }
            }
        }
    }
    let mut kept: Vec<usize> = best.into_values().collect();
    kept.sort_unstable();
    kept
}

/// Write a plot as a PNG: `save_png(svg, "figure.png", { scale: 2 })`.
///
/// Rasterises the SVG the plot builtins already return rather than rendering
/// twice. Everything here is downstream of the string `save_svg` would have
/// written, so a PNG cannot disagree with its SVG - and every existing plot got
/// PNG support the moment this landed, including the ones added after it.
///
/// `scale` multiplies the pixel dimensions without changing the drawing. The
/// equivalent `dpi` option uses the SVG/CSS baseline of 96 dpi, so `{dpi: 300}`
/// produces exactly 300/96 times the source pixels. Give one, not both.
///
/// The figure is the same size in inches and simply carries more pixels, which is
/// what a journal asking for 300 dpi wants. Default 2, because a 1x raster of a
/// 600-point figure looks soft on any modern display.
pub(super) fn builtin_save_png(args: Vec<Value>) -> Result<Value> {
    let svg = match &args[0] {
        Value::Str(s) => s.to_string(),
        Value::Record(_) => match builtin_render_plot(vec![args[0].clone()])? {
            Value::Str(svg) if svg.trim_start().starts_with("<svg") => svg.to_string(),
            other => {
                return Err(BioLangError::type_error(
                    format!(
                        "save_png() rendered PlotSpec as {}, expected SVG",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        Value::Nil => {
            return Err(BioLangError::type_error(
                "save_png() received Nil — the plot function before the pipe likely failed or returned nothing".to_string(),
                None,
            ))
        }
        other => {
            return Err(BioLangError::type_error(
                format!("save_png() requires SVG Str or PlotSpec Record, got {}", other.type_of()),
                None,
            ))
        }
    };
    let path = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("save_png() requires Str (path), got {}", other.type_of()),
                None,
            ))
        }
    };
    // Options are the third argument here, not the second - args[1] is the path.
    // parse_options() always reads args[1], so calling it would have silently
    // ignored every option and left `scale` at its default.
    let opts = parse_options(&args[1..]);
    if opts.contains_key("scale") && opts.contains_key("dpi") {
        return Err(BioLangError::type_error(
            "save_png() accepts either scale or dpi, not both",
            None,
        ));
    }
    let scale = match opts.get("dpi") {
        Some(value) => {
            let dpi = value.as_float().unwrap_or(f64::NAN);
            if !dpi.is_finite() || dpi <= 0.0 {
                return Err(BioLangError::type_error(
                    format!("save_png() dpi must be a positive number, got {dpi}"),
                    None,
                ));
            }
            dpi / 96.0
        }
        None => get_opt_f64(&opts, "scale", 2.0),
    };
    if !(scale.is_finite() && scale > 0.0) {
        return Err(BioLangError::type_error(
            format!("save_png() scale must be a positive number, got {scale}"),
            None,
        ));
    }

    render_png(&svg, &path, scale)?;
    Ok(Value::Str(path))
}

/// Point the CSS generic families of a font database at fonts it has. A macro,
/// as the PDF path has a database of another version of fontdb.
#[cfg(feature = "native")]
macro_rules! configure_generic_font_families {
    ($db:expr) => {{
        // fontdb's generic defaults are Windows font names (Arial, Times New Roman,
        // and Courier New). A Linux machine can therefore have plenty of fonts but
        // still render every `font-family="sans-serif"` label as nothing. Point the
        // CSS generic families at fonts that are actually present on this machine.
        let families: Vec<String> = $db
            .faces()
            .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
            .collect();

        let choose = |preferred: &[&str]| {
            preferred
                .iter()
                .find_map(|candidate| {
                    families
                        .iter()
                        .find(|name| name.eq_ignore_ascii_case(candidate))
                        .cloned()
                })
                .or_else(|| families.first().cloned())
        };

        if let Some(family) = choose(&[
            "Arial",
            "DejaVu Sans",
            "Liberation Sans",
            "Noto Sans",
            "Ubuntu",
            "Segoe UI",
            "Helvetica",
        ]) {
            $db.set_sans_serif_family(family);
        }
        if let Some(family) = choose(&[
            "Times New Roman",
            "DejaVu Serif",
            "Liberation Serif",
            "Noto Serif",
            "Georgia",
        ]) {
            $db.set_serif_family(family);
        }
        if let Some(family) = choose(&[
            "Courier New",
            "DejaVu Sans Mono",
            "Liberation Mono",
            "Noto Sans Mono",
            "Consolas",
        ]) {
            $db.set_monospace_family(family);
        }
    }};
}
#[cfg(feature = "native")]
pub(super) use configure_generic_font_families;

#[cfg(feature = "native")]
pub(super) fn svg_font_database() -> std::sync::Arc<resvg::usvg::fontdb::Database> {
    use resvg::usvg;

    // Both PNG export and terminal previews use this cache. Loading the system
    // font database for every plot makes a quick REPL preview feel needlessly
    // slow and can also make two render paths choose different fallback fonts.
    static FONTS: std::sync::OnceLock<std::sync::Arc<usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            configure_generic_font_families!(db);
            std::sync::Arc::new(db)
        })
        .clone()
}

#[cfg(feature = "native")]
pub(super) fn render_png(svg: &str, path: &str, scale: f64) -> Result<()> {
    let png = png_bytes(svg, scale)?;
    bl_core::disk::write(path, png).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("save_png() write failed: {e}"),
            None,
        )
    })
}

/// The SVG drawn at `scale` and encoded as PNG.
#[cfg(feature = "native")]
pub(super) fn png_bytes(svg: &str, scale: f64) -> Result<Vec<u8>> {
    use resvg::{tiny_skia, usvg};

    let png_error = |message: String| BioLangError::runtime(ErrorKind::IOError, message, None);

    let options = usvg::Options {
        fontdb: svg_font_database(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options)
        .map_err(|e| png_error(format!("save_png() could not parse the SVG: {e}")))?;

    let size = tree.size();
    let width = (size.width() as f64 * scale).round().max(1.0);
    let height = (size.height() as f64 * scale).round().max(1.0);
    // A scale of 1e6 on a 600-point figure asks for a 360-gigapixel buffer.
    // Pixmap::new returns None rather than aborting, so say why.
    let mut pixmap = tiny_skia::Pixmap::new(width as u32, height as u32).ok_or_else(|| {
        png_error(format!(
            "save_png() cannot allocate a {width:.0}x{height:.0} image — lower the scale"
        ))
    })?;

    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale as f32, scale as f32),
        &mut pixmap.as_mut(),
    );
    pixmap
        .encode_png()
        .map_err(|e| png_error(format!("save_png() could not encode the image: {e}")))
}

#[cfg(not(feature = "native"))]
pub(super) fn png_bytes(_svg: &str, _scale: f64) -> Result<Vec<u8>> {
    Err(BioLangError::runtime(
        ErrorKind::IOError,
        "PNG rendering is not available in this build".to_string(),
        None,
    ))
}

#[cfg(not(feature = "native"))]
pub(super) fn render_png(_svg: &str, _path: &str, _scale: f64) -> Result<()> {
    // The WASM build has no rasteriser, but the browser does. Failing with the
    // alternative named beats failing with "unknown builtin".
    Err(BioLangError::runtime(
        ErrorKind::IOError,
        "save_png() is not available in this build — use save_svg(), which every browser and \
         image tool can rasterise"
            .to_string(),
        None,
    ))
}

#[cfg(all(test, feature = "native"))]
mod colour_tests {
    use super::*;

    /// The pixel at (x, y) of `svg` as a viewer draws it, over white.
    fn pixels(svg: &str, at: &[(u32, u32)]) -> Vec<[u8; 3]> {
        let png = png_bytes(svg, 1.0).unwrap();
        let image = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        at.iter()
            .map(|&(x, y)| {
                let pixel = image.pixel(x, y).unwrap();
                [pixel.red(), pixel.green(), pixel.blue()]
            })
            .collect()
    }

    /// Every colour name and form, against the SVG renderer's own reading.
    #[test]
    fn colours_are_read_as_an_svg_viewer_reads_them() {
        let mut colours: Vec<String> = CSS_COLOURS.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(colours.len(), 148);
        colours.extend(
            [
                "SteelBlue",
                "#f80",
                "#F80",
                "#ff8800",
                "#FF8800",
                "rgb(12, 200, 99)",
                "rgb(10%,20%,30%)",
                "hsl(210, 60%, 40%)",
                "hsl(0, 100%, 50%)",
                "hsl(120,100%,25%)",
            ]
            .map(str::to_string),
        );
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="4">"#,
            colours.len() * 4
        );
        for (i, colour) in colours.iter().enumerate() {
            svg.push_str(&format!(
                r#"<rect x="{}" y="0" width="4" height="4" fill="{colour}"/>"#,
                i * 4
            ));
        }
        svg.push_str("</svg>");
        let at: Vec<(u32, u32)> = (0..colours.len() as u32).map(|i| (i * 4 + 2, 2)).collect();
        for (colour, drawn) in colours.iter().zip(pixels(&svg, &at)) {
            // The newest name, from CSS Color 4; resvg does not have it.
            if colour == "rebeccapurple" {
                continue;
            }
            let [r, g, b, a] = colour_to_rgba(colour, 1.0);
            assert_eq!(a, 255, "{colour}");
            for (ours, theirs) in [r, g, b].into_iter().zip(drawn) {
                assert!(
                    ours.abs_diff(theirs) <= 1,
                    "{colour}: {r},{g},{b} {drawn:?}"
                );
            }
        }
        assert_eq!(colour_to_rgba("not a colour", 1.0), [0, 0, 0, 255]);
        assert_eq!(colour_to_rgba("#12", 1.0), [0, 0, 0, 255]);
        assert_eq!(colour_to_rgba("none", 1.0)[3], 0);
        assert_eq!(colour_to_rgba("#ff000080", 1.0), [255, 0, 0, 128]);
        assert_eq!(colour_to_rgba("rgba(1, 2, 3, 0.5)", 1.0), [1, 2, 3, 127]);
    }

    /// The same points on both sides of the raster threshold.
    #[test]
    fn a_named_colour_is_the_same_rastered() {
        let points = ["steelblue", "crimson", "#0a0", "navy", "#4e79a7"]
            .iter()
            .enumerate()
            .map(|(i, colour)| (40.0 + 30.0 * i as f64, 60.0, *colour))
            .collect::<Vec<_>>();
        let draw = |enabled: bool| {
            let mut canvas = SvgCanvas::new(220.0, 120.0);
            canvas.margin = Margin {
                top: 10.0,
                right: 10.0,
                bottom: 10.0,
                left: 10.0,
            };
            let area = canvas.point_area();
            let choice = RasterChoice {
                enabled,
                scale: 2.0,
            };
            canvas.add_scatter(&points, 8.0, area, choice);
            let at: Vec<(u32, u32)> = points.iter().map(|p| (p.0 as u32, p.1 as u32)).collect();
            pixels(&canvas.render(), &at)
        };
        for ((vector, raster), point) in draw(false).iter().zip(draw(true)).zip(&points) {
            for (a, b) in vector.iter().zip(raster) {
                assert!(a.abs_diff(b) <= 2, "{}: {vector:?} {raster:?}", point.2);
            }
            assert!(vector.iter().any(|c| *c > 60), "{} is black", point.2);
        }
    }
}
