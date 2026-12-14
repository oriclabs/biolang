//! `save_pdf()`: a plot as a one-page PDF, with lines as lines and text as
//! text, from the same SVG that `save_svg()` writes.

use super::*;

/// The sides of the page in millimetres, for a figure of `width` by `height`
/// pixels at 96 to the inch. One side given sets the other by the figure's
/// shape; with both, the figure is fitted inside.
fn page_size(opts: &RecordMap, width: f64, height: f64) -> Result<(f64, f64)> {
    let side = |key: &str| match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        // The PDF format stops at 200 inches.
        Some(value) => match value.as_float() {
            Some(side) if side > 0.0 && side <= 5_080.0 => Ok(Some(side)),
            _ => Err(BioLangError::type_error(
                format!("save_pdf() {key} must be a number above 0 and up to 5080"),
                None,
            )),
        },
    };
    Ok(match (side("width_mm")?, side("height_mm")?) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * height / width),
        (None, Some(h)) => (h * width / height, h),
        (None, None) => (width * 25.4 / 96.0, height * 25.4 / 96.0),
    })
}

/// `save_pdf(svg_or_spec, path, {width_mm?, height_mm?}?)`.
pub(super) fn builtin_save_pdf(args: Vec<Value>) -> Result<Value> {
    let svg = match &args[0] {
        Value::Str(svg) => svg.clone(),
        Value::Record(_) => match builtin_render_plot(vec![args[0].clone()])? {
            Value::Str(svg) if svg.trim_start().starts_with("<svg") => svg,
            other => {
                return Err(BioLangError::type_error(
                    format!(
                        "save_pdf() rendered PlotSpec as {}, expected SVG",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "save_pdf() requires SVG Str or PlotSpec Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let Value::Str(path) = &args[1] else {
        return Err(BioLangError::type_error(
            format!("save_pdf() requires Str (path), got {}", args[1].type_of()),
            None,
        ));
    };
    // The options are the third argument; parse_options() reads the second.
    let opts = parse_options(&args[1..]);
    let start = svg.find("<svg").ok_or_else(|| {
        BioLangError::type_error("save_pdf() requires an SVG document or PlotSpec", None)
    })?;
    let figure = &svg[start..];
    let (width, height) = svg_dimensions(figure).map_err(|_| {
        BioLangError::type_error(
            "save_pdf() needs an SVG with a width and height, or a viewBox",
            None,
        )
    })?;
    let (page_width, page_height) = page_size(&opts, width, height)?;
    // A page around the figure sets the size whatever the figure declares.
    let page = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{page_width}mm" height="{page_height}mm" viewBox="0 0 {width} {height}">{figure}</svg>"#
    );
    write_pdf(&page, path)?;
    Ok(Value::Str(path.clone()))
}

#[cfg(feature = "native")]
fn write_pdf(svg: &str, path: &str) -> Result<()> {
    use svg2pdf::usvg;

    // svg2pdf is built on an earlier usvg than the PNG path, with a font
    // database of its own type; the fonts are chosen by the same rule.
    static FONTS: std::sync::OnceLock<std::sync::Arc<usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    let fontdb = FONTS
        .get_or_init(|| {
            let mut fonts = usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            configure_generic_font_families!(fonts);
            std::sync::Arc::new(fonts)
        })
        .clone();
    let failed = |message: String| BioLangError::runtime(ErrorKind::IOError, message, None);
    let options = usvg::Options {
        fontdb,
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options)
        .map_err(|error| failed(format!("save_pdf() could not parse the SVG: {error}")))?;
    let pdf = svg2pdf::to_pdf(
        &tree,
        svg2pdf::ConversionOptions::default(),
        svg2pdf::PageOptions { dpi: 96.0 },
    )
    .map_err(|error| failed(format!("save_pdf() could not write the figure: {error}")))?;
    bl_core::disk::write(path, pdf)
        .map_err(|error| failed(format!("save_pdf() write failed: {error}")))
}

#[cfg(not(feature = "native"))]
fn write_pdf(_svg: &str, _path: &str) -> Result<()> {
    Err(BioLangError::runtime(
        ErrorKind::IOError,
        "save_pdf() is not available in this build — use save_svg(), and print it to a PDF from \
         the browser"
            .to_string(),
        None,
    ))
}
