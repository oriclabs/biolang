//! The dark theme and the named palettes.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn svg(code: &str) -> String {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let program = Parser::new(tokens).parse().unwrap().program;
    match Interpreter::new().run(&program) {
        Ok(Value::Str(text)) => text,
        Ok(other) => panic!("{code}: {other}"),
        Err(e) => panic!("{code}: {}", e.message),
    }
}

const CELLS: &str = "let cells = to_table([{x: 1.0, y: 2.0, g: \"a\"}, {x: 2.0, y: 1.0, g: \"b\"}, {x: 3.0, y: 3.0, g: \"c\"}])\n";

#[test]
fn a_named_palette_colours_groups() {
    let groups = |options: &str| {
        svg(&format!(
            "{CELLS}layered_plot(cells, {{x: \"x\", y: \"y\", layers: [{{geom: \"point\", color_by: \"g\"}}]{options}}})"
        ))
    };
    let okabe = groups(", palette: \"okabe_ito\"");
    for colour in ["#e69f00", "#56b4e9", "#009e73"] {
        assert!(okabe.contains(colour), "{colour}");
    }
    // Three groups take the ends and the middle of viridis.
    let viridis = groups(", palette: \"viridis\"");
    for colour in ["#440154", "#21918c", "#fde725"] {
        assert!(viridis.contains(colour), "{colour} {viridis}");
    }
    assert!(!groups("").contains("#e69f00"));
}

#[test]
fn a_named_palette_colours_values_and_series() {
    let heat = svg("heatmap([[0.0, 0.5], [0.75, 1.0]], {palette: \"cividis\"})");
    assert!(
        heat.contains("#00224e") && heat.contains("#fee838"),
        "{heat}"
    );
    let lines = svg("plot(to_table([{x: 1, a: 2, b: 3}, {x: 2, a: 4, b: 5}]), {type: \"line\", y: [\"a\", \"b\"], palette: \"okabe_ito\"})");
    assert!(
        lines.contains("#e69f00") && lines.contains("#56b4e9"),
        "{lines}"
    );
    let bars = svg(
        "plot(to_table([{x: 1, a: 2}, {x: 2, a: 4}]), {type: \"bar\", palette: \"okabe_ito\"})",
    );
    assert!(bars.contains("#e69f00") && bars.contains("#56b4e9"));
}

#[test]
fn the_dark_theme_has_no_white_page_and_no_black_ink() {
    for plot in [
        "plot(cells, {type: \"scatter\", theme: \"dark\"})",
        "plot(select(cells, \"x\", \"y\"), {type: \"bar\", theme: \"dark\"})",
        "plot(select(cells, \"x\", \"y\"), {type: \"box\", theme: \"dark\"})",
        "volcano(to_table([{gene: \"a\", log2fc: 2.0, pvalue: 0.001}, {gene: \"b\", log2fc: 0.1, pvalue: 0.5}]), {theme: \"dark\"})",
        "histogram([1, 2, 2, 3, 3, 3], {format: \"svg\", theme: \"dark\"})",
        "layered_plot(cells, {x: \"x\", y: \"y\", layers: [{geom: \"point\"}], theme: \"dark\"})",
    ] {
        let figure = svg(&format!("{CELLS}{plot}"));
        let page = figure.find("#1b1e24").unwrap_or_else(|| panic!("{plot}: {figure}"));
        let white = figure.find("\"#ffffff\"").unwrap_or(usize::MAX);
        assert!(page < white, "{plot}");
        for ink in ["\"#333\"", "\"#333333\"", "\"#111111\"", "\"black\"", "'#222222'"] {
            assert!(!figure.contains(ink), "{plot}: {ink}");
        }
    }
}

#[test]
fn other_themes_leave_a_plot_with_one_look_alone() {
    let figure = |theme: &str| {
        svg(&format!(
            "{CELLS}plot(select(cells, \"x\", \"y\"), {{type: \"box\"{theme}}})"
        ))
    };
    assert_eq!(figure(""), figure(", theme: \"publication\""));
    assert_ne!(figure(""), figure(", theme: \"dark\""));
}

#[test]
fn a_legend_has_the_colours_of_its_series() {
    let figure = svg("plot(to_table([{x: 1, a: 2, b: 3}, {x: 2, a: 4, b: 5}]), {type: \"line\", y: [\"a\", \"b\"], palette: \"viridis\"})");
    for colour in ["#440154", "#fde725"] {
        assert_eq!(
            figure.matches(&format!("stroke=\"{colour}\"")).count(),
            2,
            "{colour}: {figure}"
        );
    }
    assert!(!figure.contains("#4e79a7"));
}
