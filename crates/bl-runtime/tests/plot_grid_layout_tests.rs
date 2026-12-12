//! plot_grid() with cells of unequal size, panels that span cells, and one
//! legend taken from the panels.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(source: &str) -> Result<Value, String> {
    let source = format!("{DATA}{source}");
    let tokens = Lexer::new(&source).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens)
        .parse()
        .map_err(|e| e.to_string())?
        .program;
    Interpreter::new().run(&program).map_err(|e| e.to_string())
}

fn text(source: &str) -> String {
    match run(source) {
        Ok(Value::Str(text)) => text,
        other => panic!("{source}\ngave {other:?}"),
    }
}

const DATA: &str = r#"
let t = to_table([{x: 1, a: 2, b: 3}, {x: 2, a: 4, b: 5}])
let cells = to_table([
    {x: 1.0, y: 2.0, cluster: "T cells"}, {x: 3.0, y: 1.0, cluster: "B cells"}, {x: 2.0, y: 2.0, cluster: "T cells"}])
let one = plot(t, {x: "x", y: "a"})
let two = plot(t, {x: "x", y: ["a", "b"], theme: "publication"})
"#;

/// x, y, width and height of each panel.
fn places(svg: &str) -> Vec<[f64; 4]> {
    svg.split("<svg x=\"")
        .skip(1)
        .map(|tag| {
            let mut numbers = tag.split('"').step_by(2).take(4);
            [(); 4].map(|_| numbers.next().unwrap().parse().unwrap())
        })
        .collect()
}

#[test]
fn equal_weights_give_the_usual_figure() {
    let usual = text("plot_grid([one, one, one, one])");
    assert_eq!(
        usual,
        text("plot_grid([one, one, one, one], {widths: [1, 1], heights: [2, 2]})")
    );
    assert_eq!(
        usual,
        text("plot_grid([one, one, one, one], {layout: [\"AB\", \"CD\"]})")
    );
}

#[test]
fn weights_share_out_the_same_total() {
    let svg = text("plot_grid([one, one, one, one], {widths: [3, 1], heights: [1, 2]})");
    assert_eq!(
        places(&svg),
        [
            [20.0, 16.0, 630.0, 220.0],
            [668.0, 16.0, 210.0, 220.0],
            [20.0, 254.0, 630.0, 440.0],
            [668.0, 254.0, 210.0, 440.0]
        ]
    );
    // The page is the size it was.
    let usual = text("plot_grid([one, one, one, one])");
    assert_eq!(svg.split('>').next(), usual.split('>').next());
}

#[test]
fn a_panel_can_span_cells() {
    let svg = text("plot_grid([one, one, one], {layout: [\"AAB\", \"CCB\"]})");
    assert_eq!(
        places(&svg),
        [
            [20.0, 16.0, 858.0, 330.0],
            [896.0, 16.0, 420.0, 678.0],
            [20.0, 364.0, 858.0, 330.0]
        ]
    );
    let empty = text("plot_grid([one, one], {layout: [\"A.\", \".B\"]})");
    assert_eq!(
        places(&empty),
        [[20.0, 16.0, 420.0, 330.0], [458.0, 364.0, 420.0, 330.0]]
    );
}

#[test]
fn a_layout_that_cannot_be_drawn_says_why() {
    for (options, message) in [
        ("layout: [\"AB\", \"C\"]", "same number of letters"),
        ("layout: [\"AA\", \"AB\"]", "panel A is not a rectangle"),
        ("layout: [\"AB\", \"AB\"]", "no cell for panel C"),
        (
            "layout: [\"ABCD\"]",
            "layout has 'D', but the 3 panels are A to C",
        ),
        (
            "layout: [\"ABC\"], columns: 2",
            "columns is 2, but layout has 3",
        ),
        ("layout: \"ABC\"", "List of texts"),
        (
            "widths: [1, 2, 3]",
            "widths must be a List of 2 positive numbers, one for each column",
        ),
        (
            "heights: [1, 0]",
            "heights must be a List of 2 positive numbers, one for each row",
        ),
        ("legend: \"shared\"", "needs a panel with a legend"),
        ("legend: \"one\"", "shared"),
    ] {
        let error = run(&format!("plot_grid([one, one, one], {{{options}}})")).unwrap_err();
        assert!(error.contains(message), "{options}: {error}");
    }
}

#[test]
fn a_specification_is_drawn_to_the_shape_of_its_cell() {
    let svg = text(
        "let s = plot_spec(t, {x: \"x\", y: \"a\"})
        plot_grid([s, umap_plot(cells, {color_col: \"cluster\", format: \"spec\"})], {widths: [3, 1]})",
    );
    // 800 x 600 goes into 420 x 330 at 0.525, so 630 x 330 is 1200 x 628.57.
    assert!(svg.contains("viewBox=\"0 0 1200.00 628.57\""), "{svg}");
    // The other has the same scale, though its usual size is 600 x 450.
    assert!(svg.contains("viewBox=\"0 0 400.00 628.57\""));
    // A finished figure keeps its shape.
    let fixed = text("plot_grid([one, one], {widths: [3, 1]})");
    assert_eq!(fixed.matches("viewBox=\"0 0 800.00 600.00\"").count(), 2);
}

#[test]
fn one_legend_stands_for_the_panels() {
    let svg = text("plot_grid([two, one, two], {legend: \"shared\"})");
    assert!(!svg.contains("data-legend"), "the panels lost theirs");
    assert_eq!(svg.matches(">b</text>").count(), 1, "{svg}");
    // The margin the legend had goes to the panel.
    let wide: f64 = svg
        .split("viewBox=\"0 0 ")
        .nth(2)
        .and_then(|rest| rest.split(' ').next())
        .unwrap()
        .parse()
        .unwrap();
    assert!((600.0..760.0).contains(&wide), "{wide}");
    let groups = text(
        "let p = umap_plot(cells, {color_col: \"cluster\"})
        let q = pca_plot(cells, {precomputed: true, pc1_col: \"x\", pc2_col: \"y\", group_col: \"cluster\"})
        plot_grid([p, p], {legend: \"shared\"})",
    );
    assert_eq!(groups.matches(">T cells</text>").count(), 1);
    roxmltree::Document::parse(&groups).expect("well-formed");
}

#[test]
fn legends_that_differ_are_not_merged() {
    let error =
        run("plot_grid([two, umap_plot(cells, {color_col: \"cluster\"})], {legend: \"shared\"})")
            .unwrap_err();
    assert!(
        error.contains("panels A and B have different legends"),
        "{error}"
    );
}

#[test]
fn every_legend_of_groups_can_be_shared() {
    for plot in [
        "pca_plot(cells, {precomputed: true, pc1_col: \"x\", pc2_col: \"y\", group_col: \"cluster\", legend_title: \"Type\"})",
        "umap_plot(cells, {color_col: \"cluster\"})",
        "layered_plot(cells, {x: \"x\", y: \"y\", color_by: \"cluster\"})",
        "violin_plot(cells, {value: \"x\", group: \"cluster\", legend: true, legend_title: \"Type\"})",
        "kaplan_meier(cells |> mutate(\"event\", |r| 1), {time: \"x\", event: \"event\", group: \"cluster\"})",
    ] {
        let svg = text(&format!("plot_grid([{plot}, {plot}], {{legend: \"shared\"}})"));
        assert!(!svg.contains("data-legend"), "{plot}");
        let spec = run(&format!(
            "plot_grid([{plot}, {plot}], {{legend: \"shared\", format: \"spec\"}})"
        ))
        .unwrap();
        let Value::Record(spec) = spec else { panic!() };
        let Some(Value::Table(legend)) = spec.get("legend") else { panic!() };
        assert_eq!(legend.num_rows(), 2, "{plot}");
        assert_eq!(
            spec.contains_key("legend_title"),
            plot.contains("Type") || plot.contains("layered"),
            "{plot}"
        );
    }
}
