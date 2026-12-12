//! Names on the marks of a plot: what each carries, how many get one, and
//! that the drawing itself is the same with and without them.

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

fn svg(source: &str) -> String {
    match run(source) {
        Ok(Value::Str(text)) => text,
        other => panic!("{source}\ngave {other:?}"),
    }
}

/// The figure as it is without names: every `<title>` inside a mark, the data
/// attributes and the unseen targets taken away again.
fn without_names(svg: &str) -> String {
    let drop = |text: &str, pattern: &str, with: &str| {
        regex::Regex::new(pattern)
            .unwrap()
            .replace_all(text, with)
            .into_owned()
    };
    let text = drop(
        svg,
        r##"<(?:circle|rect) [^>]*fill="none" pointer-events="all"[^>]*><title>[^<]*</title></(?:circle|rect)>\s*"##,
        "",
    );
    let text = drop(&text, r##" data-(?:label|value)="[^"]*""##, "");
    let text = drop(&text, r##" pointer-events="none""##, "");
    let text = drop(
        &text,
        r##"><title>[^<]*</title></(?:circle|rect|line|path)>"##,
        "/>",
    );
    drop(&text, r##"\s*/>\s*"##, "/>")
}

const GENES: &str = r#"let genes = to_table([
    {gene: "TP53", log2fc: 2.5, pvalue: 0.00001, baseMean: 100.0},
    {gene: "A&B <1>", log2fc: -1.75, pvalue: 0.001, baseMean: 20.0},
    {gene: "ACTB", log2fc: 0.1, pvalue: 0.9, baseMean: 5000.0}])
"#;
const OTHERS: &str = r#"let snps = to_table([
    {chrom: "1", pos: 100, pvalue: 1e-9, rsid: "rs1"},
    {chrom: "1", pos: 900, pvalue: 0.5, rsid: "rs2"},
    {chrom: "2", pos: 50, pvalue: 0.01, rsid: "rs3"}])
let samples = to_table([
    {sample: "s1", group: "a", g1: 1.0, g2: 2.0, g3: 0.5},
    {sample: "s2", group: "a", g1: 1.5, g2: 2.5, g3: 0.1},
    {sample: "s3", group: "b", g1: 9.0, g2: 0.5, g3: 3.5}])
let cells = to_table([
    {barcode: "AAAC", x: 1.0, y: 2.0, cluster: "T", LYZ: 0.0},
    {barcode: "CCCG", x: 3.0, y: 1.0, cluster: "B", LYZ: 4.5}])
let trial = to_table([
    {time: 2.0, event: 1, arm: "drug"}, {time: 5.0, event: 0, arm: "drug"},
    {time: 1.0, event: 1, arm: "placebo"}, {time: 3.0, event: 1, arm: "placebo"}])
let studies = to_table([
    {label: "Smith 2020", estimate: 0.8, lower: 0.6, upper: 1.1},
    {label: "Jones 2021", estimate: 1.2, lower: 0.9, upper: 1.6}])
"#;

/// Each plot, and a name it must carry.
const PLOTS: [(&str, &str, &str); 12] = [
    ("volcano(genes, {OPT})", "TP53", "log2fc 2.5, pvalue 1e-5"),
    ("ma_plot(genes, {OPT})", "ACTB", "baseMean 5000, log2fc 0.1"),
    (
        "volcano_plot(genes, {OPT})",
        "TP53",
        "log2 fold change 2.5, p 1e-5",
    ),
    ("manhattan(snps, {OPT})", "rs1", "1:100, p 1e-9"),
    (
        "pca_plot(samples, {group_col: \"group\", OPT})",
        "s3",
        ", b",
    ),
    (
        "umap_plot(cells, {color_col: \"cluster\", OPT})",
        "AAAC",
        "UMAP 1 1, UMAP 2 2, T",
    ),
    (
        "umap_plot(cells, {feature: \"LYZ\", OPT})",
        "CCCG",
        "LYZ 4.5",
    ),
    (
        "plot(genes, {x: \"log2fc\", y: \"baseMean\", OPT})",
        "TP53",
        "log2fc 2.5, baseMean 100",
    ),
    (
        "layered_plot(samples, {x: \"group\", y: \"g1\", layers: [{geom: \"point\"}], OPT})",
        "s1",
        "group a, g1 1",
    ),
    (
        "heatmap(samples |> select(\"sample\", \"g1\", \"g2\"), {OPT})",
        "s3, g1",
        "9",
    ),
    (
        "clustered_heatmap(genes |> select(\"gene\", \"log2fc\", \"pvalue\"), {OPT})",
        "TP53, log2fc",
        "2.5",
    ),
    (
        "forest_plot(studies, {OPT})",
        "Smith 2020",
        "0.8 (0.6 to 1.1)",
    ),
];

#[test]
fn marks_carry_the_name_and_values_they_were_drawn_from() {
    for (plot, label, value) in PLOTS {
        let source = format!("{GENES}{OTHERS}{}", plot.replace("OPT", "title: \"t\""));
        let figure = svg(&source);
        let mark = figure
            .split("data-label=\"")
            .skip(1)
            .find(|rest| rest.starts_with(&format!("{label}\"")))
            .unwrap_or_else(|| panic!("no mark for {label} in {plot}\n{figure}"));
        let title = mark
            .split("<title>")
            .nth(1)
            .unwrap()
            .split("</title>")
            .next()
            .unwrap();
        assert!(title.starts_with(&format!("{label}: ")), "{plot}: {title}");
        assert!(title.contains(value), "{plot}: {title}");
        assert!(mark.contains("data-value=\""), "{plot}");
    }
}

#[test]
fn names_change_nothing_that_is_drawn() {
    for (plot, ..) in PLOTS {
        let figure = |opt: &str| svg(&format!("{GENES}{OTHERS}{}", plot.replace("OPT", opt)));
        let (named, plain) = (figure("names: true"), figure("names: false"));
        assert!(!plain.contains("data-label"), "{plot}");
        assert!(named.len() > plain.len(), "{plot}");
        assert_eq!(without_names(&named), without_names(&plain), "{plot}");
    }
}

#[test]
fn a_survival_curve_names_each_step() {
    let figure = svg(&format!(
        "{OTHERS}kaplan_meier(trial, {{time: \"time\", event: \"event\", group: \"arm\"}})"
    ));
    assert!(
        figure.contains("<title>drug: time 2, survival 0.5, at risk 2, events 1</title>"),
        "{figure}"
    );
    assert!(figure.contains("placebo: time 3, survival 0, at risk 1, events 1"));
}

#[test]
fn a_name_is_escaped_and_a_grid_takes_the_panel() {
    let figure = svg(&format!("{GENES}volcano(genes)"));
    assert!(
        figure.contains("data-label=\"A&amp;B &lt;1&gt;\""),
        "{figure}"
    );
    roxmltree::Document::parse(&figure).expect("well-formed");
    let grid = svg(
        "let t = to_table([{gene: \"x onclick=1\", log2fc: 2.0, pvalue: 0.01}, {gene: \"b\", log2fc: 1.0, pvalue: 0.5}])
        plot_grid([volcano(t), volcano(t)])",
    );
    assert!(grid.contains("x onclick&#61;1"));
}

#[test]
fn past_the_limit_only_the_top_marks_are_named() {
    let many = "let t = range(0, 1500) |> map(|i| {gene: \"g\" + str(i), log2fc: 1.0, pvalue: 1.0 / float(i + 2)}) |> to_table()\n";
    let count = |source: &str| {
        svg(&format!("{many}{source}"))
            .matches("data-label")
            .count()
    };
    assert_eq!(count("volcano(t)"), 1000);
    assert_eq!(count("volcano(t, {names: 5})"), 5);
    assert_eq!(count("volcano(t, {names: true})"), 1500);
    assert!(svg(&format!("{many}volcano(t, {{names: 1}})")).contains("data-label=\"g1499\""));
    // A raster keeps its names on unseen squares above the image.
    let raster = svg(&format!("{many}volcano(t, {{raster: true, names: 5}})"));
    assert_eq!(
        raster
            .matches("fill=\"none\" pointer-events=\"all\"")
            .count(),
        5
    );
    // Nothing ranks the points of a scatter.
    assert_eq!(count("plot(t, {x: \"log2fc\", y: \"pvalue\"})"), 0);
}

#[test]
fn a_specification_keeps_the_names() {
    // volcano_plot() has no specification.
    for (plot, label, _) in PLOTS
        .into_iter()
        .filter(|plot| !plot.0.starts_with("volcano_plot"))
    {
        let direct = svg(&format!(
            "{GENES}{OTHERS}{}",
            plot.replace("OPT", "names: 2")
        ));
        let drawn = svg(&format!(
            "{GENES}{OTHERS}render_plot({})",
            plot.replace("OPT", "names: 2, format: \"spec\"")
        ));
        assert_eq!(
            direct.matches("data-label").count(),
            drawn.matches("data-label").count(),
            "{plot} {label}"
        );
    }
}

#[test]
fn the_column_of_names_can_be_chosen() {
    let figure = svg(&format!(
        "{OTHERS}manhattan(snps |> mutate(\"near\", |row| \"gene_\" + row.rsid), {{name_col: \"near\"}})"
    ));
    assert!(figure.contains("data-label=\"gene_rs1\""));
    for (source, message) in [
        (
            "manhattan(snps, {name_col: \"none\"})",
            "column 'none' not found",
        ),
        (
            "manhattan(snps, {names: -1})",
            "'names' must be a whole number",
        ),
    ] {
        let error = run(&format!("{OTHERS}{source}")).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}
