//! save_pdf(): the page, and that text and lines are still text and lines.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(source: &str) -> Result<Value, String> {
    let tokens = Lexer::new(source).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens)
        .parse()
        .map_err(|e| e.to_string())?
        .program;
    Interpreter::new().run(&program).map_err(|e| e.to_string())
}

const FIGURE: &str = r#"let t = range(0, 40) |> map(|i| {gene: "g" + str(i), log2fc: float(i) / 10.0 - 2.0, pvalue: 1.0 / float(1 + i * i)}) |> to_table()
let figure = volcano(t, {title: "Treated against control", width: 800, height: 600, OPT})
"#;

/// Save the figure and read the file again: the bytes, and its text as an
/// independent reader finds it.
fn saved(figure_options: &str, options: &str) -> (Vec<u8>, String) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("figure.pdf");
    let shown = path.to_string_lossy().replace('\\', "/");
    let source = format!(
        "{}save_pdf(figure, \"{shown}\", {{{options}}})",
        FIGURE.replace("OPT", figure_options)
    );
    match run(&source) {
        Ok(Value::Str(returned)) => assert_eq!(returned, shown),
        other => panic!("{other:?}"),
    }
    let bytes = std::fs::read(&path).unwrap();
    // Each letter has a place of its own, between which this reader puts spaces.
    let text = pdf_extract::extract_text_from_mem(&bytes)
        .expect("readable")
        .replace(char::is_whitespace, "");
    (bytes, text)
}

/// The sides of the page in points.
fn page(bytes: &[u8]) -> (f64, f64) {
    let text = String::from_utf8_lossy(bytes);
    let found = regex::Regex::new(r"/MediaBox\s*\[0 0 ([0-9.]+) ([0-9.]+)\]")
        .unwrap()
        .captures(&text)
        .expect("a page size")
        .iter()
        .skip(1)
        .map(|side| side.unwrap().as_str().parse().unwrap())
        .collect::<Vec<f64>>();
    (found[0], found[1])
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

#[test]
fn the_page_has_the_size_asked_for() {
    const MM: f64 = 72.0 / 25.4;
    for (options, wanted) in [
        ("", (600.0, 450.0)),
        ("width_mm: 85", (85.0 * MM, 63.75 * MM)),
        ("height_mm: 60", (80.0 * MM, 60.0 * MM)),
        ("width_mm: 85.5, height_mm: 120", (85.5 * MM, 120.0 * MM)),
    ] {
        let (bytes, _) = saved("names: true", options);
        assert!(bytes.starts_with(b"%PDF-1."));
        assert!(close(page(&bytes), wanted), "{options}: {:?}", page(&bytes));
    }
}

#[test]
fn text_is_text_and_only_a_raster_layer_is_an_image() {
    let (vector, text) = saved("names: true", "");
    assert!(text.contains("Treatedagainstcontrol"), "{text}");
    assert!(text.contains("log2(FC)[log2fc]"), "{text}");
    let images = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .matches("/Subtype/Image")
            .count()
            + String::from_utf8_lossy(bytes)
                .matches("/Subtype /Image")
                .count()
    };
    assert_eq!(images(&vector), 0);
    let (raster, text) = saved("raster: true", "");
    assert!(text.contains("Treatedagainstcontrol"));
    assert!(images(&raster) > 0);
}

#[test]
fn what_cannot_be_saved_says_why() {
    for (call, message) in [
        (
            "save_pdf(1, \"a.pdf\")",
            "requires SVG Str or PlotSpec Record",
        ),
        ("save_pdf(\"hello\", \"a.pdf\")", "requires an SVG document"),
        (
            "save_pdf(\"<svg></svg>\", \"a.pdf\")",
            "width and height, or a viewBox",
        ),
        (
            "save_pdf(\"<svg width=\\\"1\\\" height=\\\"1\\\"></svg>\", \"a.pdf\", {width_mm: -2})",
            "width_mm must be a number above 0",
        ),
    ] {
        let error = run(call).unwrap_err();
        assert!(error.contains(message), "{call}: {error}");
    }
}
