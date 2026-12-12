//! What holds for every plot: one asked for as a specification and drawn
//! later is the one asked for as SVG, whatever options it was given, and its
//! marks can be seen on the dark theme. Also how axes are named and shared
//! legends agree.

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

const DATA: &str = r##"let genes = to_table([
    {gene: "TP53", log2fc: 2.5, pvalue: 0.00001, baseMean: 100.0},
    {gene: "MYC", log2fc: -1.75, pvalue: 0.001, baseMean: 20.0},
    {gene: "ACTB", log2fc: 0.1, pvalue: 0.9, baseMean: 5000.0}])
let snps = to_table([
    {chrom: "1", pos: 100, pvalue: 1e-9, rsid: "rs1"}, {chrom: "1", pos: 900, pvalue: 0.5, rsid: "rs2"},
    {chrom: "2", pos: 50, pvalue: 0.01, rsid: "rs3"}, {chrom: "2", pos: 80, pvalue: 0.02, rsid: "rs4"}])
let samples = to_table([
    {sample: "s1", group: "a", g1: 1.0, g2: 2.0, g3: 0.5}, {sample: "s2", group: "a", g1: 1.5, g2: 2.5, g3: 0.1},
    {sample: "s3", group: "b", g1: 9.0, g2: 0.5, g3: 3.5}, {sample: "s4", group: "b", g1: 8.0, g2: 0.7, g3: 3.1}])
let cells = to_table([
    {barcode: "AAAC", umap1: 1.0, umap2: 2.0, cluster: "T", LYZ: 0.0}, {barcode: "CCCG", umap1: 3.0, umap2: 1.0, cluster: "B", LYZ: 4.5}])
let trial = to_table([
    {time: 2.0, event: 1, arm: "drug"}, {time: 5.0, event: 0, arm: "drug"},
    {time: 1.0, event: 1, arm: "placebo"}, {time: 3.0, event: 1, arm: "placebo"}])
let studies = to_table([
    {label: "Smith 2020", estimate: 0.8, lower: 0.6, upper: 1.1}, {label: "Jones 2021", estimate: 1.2, lower: 0.9, upper: 1.6}])
let bands = to_table([
    {chrom: "chr1", start: 0, end: 100, stain: "gneg", name: "p1", log2ratio: 0.5, score: 3.0},
    {chrom: "chr1", start: 100, end: 250, stain: "gpos75", name: "q1", log2ratio: -0.6, score: 5.0},
    {chrom: "chr2", start: 0, end: 150, stain: "acen", name: "p1", log2ratio: 0.0, score: 2.0}])
let track = bands |> filter(|r| r.chrom == "chr1")
let muts = to_table([{position: 10, label: "R10K", count: 3}, {position: 60, label: "V60E", count: 9}])
let calls = to_table([{score: 0.9, label: 1}, {score: 0.8, label: 0}, {score: 0.6, label: 1}, {score: 0.2, label: 0}])
let junctions = to_table([{start: 10, end: 60, count: 5}, {start: 60, end: 120, count: 2}])
let levels = to_table([{group: "a", value: 1.0}, {group: "a", value: 2.0}, {group: "a", value: 2.5}, {group: "b", value: 4.0}, {group: "b", value: 5.0}, {group: "b", value: 5.5}])
let pairs = to_table([{treatment: "x", outcome: "yes"}, {treatment: "x", outcome: "no"}, {treatment: "y", outcome: "yes"}, {treatment: "y", outcome: "yes"}])
"##;

/// What every plot takes.
const COMMON: [&str; 10] = [
    "theme: \"dark\"",
    "theme: \"publication\"",
    "theme: \"dark\", palette: \"okabe_ito\"",
    "palette: \"okabe_ito\"",
    "palette: \"viridis\"",
    "title: \"A title\"",
    "subtitle: \"Under it\"",
    "caption: \"At the foot\"",
    "width: 500, height: 333",
    "names: false",
];

/// Each plot, with what it takes of its own.
const PLOTS: [(&str, &[&str]); 25] = [
    (
        "volcano(genes, {OPT})",
        &[
            "fc_threshold: 2.0",
            "p_threshold: 0.0005",
            "xlabel: \"x\", ylabel: \"y\"",
            "name_col: \"gene\"",
        ],
    ),
    ("ma_plot(genes, {OPT})", &["xlabel: \"x\", ylabel: \"y\""]),
    (
        "umap_plot(cells, {color_col: \"cluster\", OPT})",
        &[
            "xlab: \"x\", ylab: \"y\"",
            "point_size: 7",
            "label_groups: true",
            "label_col: \"barcode\"",
            "aspect: \"equal\"",
            "title: \"Subset\"",
            "theme: \"seurat\"",
        ],
    ),
    (
        "feature_plot(cells, {feature: \"LYZ\", OPT})",
        &[
            "feature_label: \"Lysozyme\"",
            "min_cutoff: 1.0",
            "theme: \"seurat\"",
        ],
    ),
    (
        "pca_plot(samples, {group_col: \"group\", OPT})",
        &[
            "labels: true",
            "point_radius: 9",
            "panel_border: true",
            "legend_title: \"Arm\"",
        ],
    ),
    (
        "pca_plot(samples, {precomputed: true, pc1_col: \"g1\", pc2_col: \"g2\", color_col: \"group\", OPT})",
        &["point_radius: 9", "legend_title: \"Arm\""],
    ),
    (
        "heatmap(samples |> select(\"sample\", \"g1\", \"g2\"), {OPT})",
        &[
            "colors: \"reds\"",
            "colors: \"rdbu\", center: 2.0",
            "show_values: true",
            "legend_title: \"z\"",
            "cluster: true",
            "row_labels: false",
        ],
    ),
    (
        "clustered_heatmap(genes |> select(\"gene\", \"log2fc\", \"pvalue\"), {OPT})",
        &[
            "colors: \"reds\"",
            "dendrogram: \"none\"",
            "legend_title: \"z\"",
            "row_labels: false",
        ],
    ),
    (
        "violin(levels, {OPT})",
        &["xlab: \"x\", ylab: \"y\"", "legend: false", "variant: \"seurat\""],
    ),
    (
        "violin_plot(levels, {value: \"value\", group: \"group\", OPT})",
        &[
            "xlab: \"x\", ylab: \"y\"",
            "legend: false",
            "theme: \"seurat\"",
            "legend_title: \"Arm\"",
        ],
    ),
    (
        "dot_plot([[1.0, 0.0, 3.0], [0.0, 2.0, 4.0], [1.0, 1.0, 0.0]], [\"a\", \"a\", \"b\"], {genes: [\"x\", \"y\", \"z\"], OPT})",
        &["theme: \"seurat\""],
    ),
    (
        "manhattan(snps, {OPT})",
        &[
            "threshold: 1e-5",
            "highlight: [\"1\"]",
            "label: \"rsid\"",
            "xlabel: \"x\", ylabel: \"y\"",
        ],
    ),
    (
        "qq_plot([0.01, 0.2, 0.5, 0.9, 0.0001], {OPT})",
        &["envelope: false", "xlabel: \"x\", ylabel: \"y\""],
    ),
    (
        "rainfall(snps, {OPT})",
        &["short_distance: 10", "xlabel: \"x\", ylabel: \"y\""],
    ),
    ("ideogram(bands, {OPT})", &["xlabel: \"x\""]),
    (
        "cnv_plot(bands, {OPT})",
        &["gain_threshold: 1.0", "xlabel: \"x\", ylabel: \"y\""],
    ),
    (
        "coverage_track(track, {OPT})",
        &["color: \"#ff0000\"", "xlabel: \"x\", ylabel: \"y\""],
    ),
    (
        "genome_track(track, {OPT})",
        &["show_labels: false", "color: \"#ff0000\"", "xlabel: \"x\""],
    ),
    (
        "lollipop(muts, {OPT})",
        &[
            "length: 100",
            "show_labels: false",
            "color: \"#ff0000\"",
            "xlabel: \"x\", ylabel: \"y\"",
        ],
    ),
    (
        "sashimi(junctions, {OPT})",
        &["color: \"#ff0000\"", "xlabel: \"x\", ylabel: \"y\""],
    ),
    (
        "circos(cells |> select(\"barcode\", \"umap1\") |> rename(\"barcode\", \"chrom\") |> rename(\"umap1\", \"end\"), {OPT})",
        &["gap_degrees: 9", "track_width: 30"],
    ),
    (
        "kaplan_meier(trial, {time: \"time\", event: \"event\", group: \"arm\", format: \"svg\", OPT})",
        &[
            "xlabel: \"x\", ylabel: \"y\"",
            "legend: false",
            "legend_title: \"Arm\"",
            "censor_marks: false",
            "confidence: false",
            "line_width: 5",
            "panel_border: true",
        ],
    ),
    (
        "forest_plot(studies, {OPT})",
        &["scale: \"log\"", "reference: 1.0", "xlabel: \"x\""],
    ),
    (
        "roc_curve(calls, {OPT})",
        &["show_auc: false", "xlabel: \"x\", ylabel: \"y\""],
    ),
    (
        "plot(genes, {x: \"log2fc\", y: \"baseMean\", OPT})",
        &["xlabel: \"x\", ylabel: \"y\"", "type: \"line\""],
    ),
];

fn call(plot: &str, options: &str) -> String {
    plot.replace("OPT", options)
        .replace(", })", "})")
        .replace("{, ", "{")
}

#[test]
fn a_specification_keeps_every_option_the_figure_takes() {
    let mut lost = Vec::new();
    let mut compared = 0;
    for (plot, own) in PLOTS {
        for options in COMMON.iter().chain(own) {
            let direct = run(&format!("{DATA}{}", call(plot, options)));
            let Ok(Value::Str(direct)) = direct else {
                lost.push(format!("{}: {direct:?}", call(plot, options)));
                continue;
            };
            let as_spec = call(plot, &format!("{options}, format: \"spec\""))
                .replace("format: \"svg\", ", "");
            let later = run(&format!("{DATA}render_plot({as_spec})"));
            let Ok(Value::Str(later)) = later else {
                lost.push(format!("{as_spec}: {later:?}"));
                continue;
            };
            compared += 1;
            if later != direct {
                lost.push(as_spec);
                continue;
            }
            let html = call(plot, &format!("{options}, format: \"html\""))
                .replace("format: \"svg\", ", "");
            match run(&format!("{DATA}{html}")) {
                Ok(Value::Str(page)) if page.contains(direct.trim()) => {}
                _ => lost.push(html),
            }
        }
    }
    println!("{compared} figures compared");
    assert!(
        lost.is_empty(),
        "{} differ:\n{}",
        lost.len(),
        lost.join("\n")
    );
}

fn svg(source: &str) -> String {
    match run(&format!("{DATA}{source}")) {
        Ok(Value::Str(text)) => text,
        other => panic!("{source}: {other:?}"),
    }
}

/// The contrast ratio of WCAG 2 between the dark page and `colour` on it.
fn contrast_on_dark(colour: &str, opacity: f64) -> f64 {
    let channels = |colour: &str| -> [f64; 3] {
        std::array::from_fn(|i| {
            u8::from_str_radix(&colour[1 + 2 * i..3 + 2 * i], 16).unwrap() as f64 / 255.0
        })
    };
    let luminance = |colour: [f64; 3]| {
        let [r, g, b] = colour.map(|x| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (mark, page) = (channels(colour), channels("#1b1e24"));
    let shown = std::array::from_fn(|i| mark[i] * opacity + page[i] * (1.0 - opacity));
    (luminance(shown) + 0.05) / (luminance(page) + 0.05)
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let start = element.find(&format!(" {name}=\""))? + name.len() + 3;
    element[start..].split('"').next()
}

/// The marks of a dark figure that stand out less than 3 to 1 from the page,
/// by their fill or by their outline.
fn faint_marks(figure: &str) -> Vec<String> {
    figure
        .split('<')
        .filter(|element| {
            ["circle", "rect", "path", "polygon", "polyline", "ellipse"]
                .iter()
                .any(|name| element.starts_with(&format!("{name} ")))
        })
        .filter(|element| {
            let number =
                |name: &str| attribute(element, name).map_or(1.0, |v| v.parse::<f64>().unwrap());
            let shown: Vec<f64> = ["fill", "stroke"]
                .iter()
                .filter_map(|paint| {
                    let colour = attribute(element, paint).filter(|c| c.len() == 7)?;
                    let opacity = number("opacity") * number(&format!("{paint}-opacity"));
                    // The page, the panel and the grid are not marks.
                    (!["#1b1e24", "#33373f"].contains(&colour))
                        .then(|| contrast_on_dark(colour, opacity))
                })
                .collect();
            !shown.is_empty() && shown.iter().all(|&contrast| contrast < 3.0)
        })
        .map(str::to_string)
        .collect()
}

#[test]
fn marks_stand_out_on_the_dark_theme() {
    let groups = "let many = to_table(range(0, 24) |> map(|i| {umap1: i * 1.0, umap2: i * 1.0, cluster: f\"c{i}\"}))\n";
    let mut faint = Vec::new();
    for palette in [
        "",
        ", palette: \"okabe_ito\"",
        ", palette: \"viridis\"",
        ", palette: \"cividis\"",
    ] {
        let options = format!("theme: \"dark\"{palette}");
        for (plot, _) in PLOTS {
            // The cells of a heatmap are read against each other, the bands
            // of an ideogram are outlined stains, the span behind a copy
            // number profile is a background, and the areas under a coverage
            // track and a ROC curve have their line on top.
            if [
                "heatmap",
                "clustered",
                "ideogram",
                "cnv_plot",
                "coverage",
                "roc",
            ]
            .iter()
            .any(|name| plot.starts_with(name))
            {
                continue;
            }
            for mark in faint_marks(&svg(&call(plot, &options))) {
                faint.push(format!("{plot} {palette}: {mark}"));
            }
        }
        let figure = svg(&format!(
            "{groups}umap_plot(many, {{color_col: \"cluster\", {options}}})"
        ));
        assert!(figure.matches("<circle").count() >= 48);
        faint.extend(faint_marks(&figure));
    }
    for plot in [
        "venn({a: [\"1\", \"2\"], b: [\"2\", \"3\"]}, {format: \"svg\", theme: \"dark\"})",
        "density([1.0, 2.0, 3.0], {format: \"svg\", theme: \"dark\"})",
        "histogram([1, 2, 2, 3], {theme: \"dark\"})",
    ] {
        faint.extend(faint_marks(&svg(plot)));
    }
    assert!(faint.is_empty(), "{}:\n{}", faint.len(), faint.join("\n"));
}

#[test]
fn points_in_a_raster_have_the_colours_of_the_dark_theme() {
    let picture = |theme: &str| {
        let figure = svg(&format!("volcano(genes, {{raster: true{theme}}})"));
        let start = figure.find("data:image/png;base64,").expect(&figure);
        figure[start..].split('"').next().unwrap().to_string()
    };
    assert_ne!(picture(""), picture(", theme: \"dark\""));
}

fn axes(source: &str) -> (bool, Vec<String>) {
    let figure = svg(source);
    let written: Vec<String> = figure
        .split("<text")
        .skip(1)
        .filter_map(|text| Some(text.split_once('>')?.1.split('<').next()?.to_string()))
        .collect();
    (figure.contains("UMAP"), written)
}

#[test]
fn the_axes_of_an_embedding_are_named_by_its_columns() {
    let points =
        |x: &str, y: &str| format!("to_table([{{{x}: 1.0, {y}: 2.0}}, {{{x}: 3.0, {y}: 1.0}}])");
    for (x, y, options, first, second, umap) in [
        (
            "umap1",
            "umap2",
            "title: \"Subset\"",
            "UMAP 1",
            "UMAP 2",
            true,
        ),
        (
            "UMAP1",
            "UMAP2",
            "title: \"t-SNE of cells\"",
            "UMAP 1",
            "UMAP 2",
            true,
        ),
        ("pc1", "pc2", "title: \"Subset\"", "PC 1", "PC 2", false),
        ("pc1", "pc2", "", "PC 1", "PC 2", false),
        ("tSNE1", "tSNE2", "", "t-SNE 1", "t-SNE 2", false),
        ("x", "y", "", "UMAP 1", "UMAP 2", true),
        (
            "x",
            "y",
            "title: \"tSNE, all cells\"",
            "t-SNE 1",
            "t-SNE 2",
            false,
        ),
        ("x", "y", "title: \"Genes by counts\"", "x", "y", false),
        (
            "umap1",
            "umap2",
            "xlab: \"first\", ylab: \"second\", title: \"T\"",
            "first",
            "second",
            false,
        ),
    ] {
        let table = points(x, y);
        for source in [
            format!("umap_plot({table}, {{{options}}})"),
            format!("umap_plot([{{{x}: 1.0, {y}: 2.0}}, {{{x}: 3.0, {y}: 1.0}}], {{{options}}})"),
            format!("render_plot(umap_plot({table}, {{format: \"spec\", {options}}}))"),
        ] {
            let source = source.replace(", })", "})");
            let (says_umap, written) = axes(&source);
            for name in [first, second] {
                assert!(
                    written.iter().any(|text| text == name),
                    "{source}: {written:?}"
                );
            }
            assert_eq!(says_umap, umap, "{source}");
        }
    }
}

#[test]
fn umap_columns_are_drawn_before_plain_x_and_y() {
    let both = "to_table([{x: 10.0, y: 20.0, umap1: 1.0, umap2: 2.0}, {x: 30.0, y: 10.0, umap1: 3.0, umap2: 1.0}])";
    let figure = svg(&format!("umap_plot({both}, {{title: \"Subset\"}})"));
    assert!(figure.contains("UMAP 1 1, UMAP 2 2"), "{figure}");
}

#[test]
fn a_point_without_a_coordinate_is_left_out() {
    let figure =
        svg("umap_plot([{umap1: 1.0, umap2: 2.0}, {umap1: 2.0}, {umap1: 3.0, umap2: 1.0}])");
    assert_eq!(figure.matches("<circle").count(), 2, "{figure}");
}

#[test]
fn a_shared_legend_needs_one_title() {
    let grid = |pca: &str, third: &str| {
        run(&format!(
            "{DATA}let points = samples |> select(\"group\", \"g1\", \"g2\") |> rename(\"g1\", \"umap1\") |> rename(\"g2\", \"umap2\")
let first = umap_plot(points, {{color_col: \"group\", format: \"spec\"}})
let second = pca_plot(samples, {{group_col: \"group\", format: \"spec\"{pca}}})
plot_grid([first, second{third}], {{legend: \"shared\"}})"
        ))
    };
    let Ok(Value::Str(figure)) = grid("", "") else {
        panic!("{:?}", grid("", ""));
    };
    assert_eq!(figure.matches(">group<").count(), 1, "{figure}");
    let third =
        ", pca_plot(samples, {group_col: \"group\", legend_title: \"Arm\", format: \"spec\"})";
    let error = grid("", third).unwrap_err();
    assert!(
        error.contains("panels B and C have different legend titles"),
        "{error}"
    );
    let error = grid(", palette: \"okabe_ito\"", "").unwrap_err();
    assert!(
        error.contains("panels A and B have different legends"),
        "{error}"
    );
}

#[test]
fn the_outermost_points_are_whole() {
    for plot in ["volcano", "ma_plot"] {
        for width in [300, 800] {
            let figure = svg(&format!("{plot}(genes, {{width: {width}}})"));
            let number =
                |element: &str, name| attribute(element, name).unwrap().parse::<f64>().unwrap();
            let lines: Vec<&str> = figure
                .split('<')
                .filter(|e| e.starts_with("line "))
                .collect();
            // The x axis is the lowest line from side to side.
            let axis = lines
                .iter()
                .filter(|e| attribute(e, "y1") == attribute(e, "y2"))
                .max_by(|a, b| {
                    let width = |e: &str| number(e, "x2") - number(e, "x1");
                    width(a).total_cmp(&width(b))
                })
                .unwrap();
            let (left, right) = (number(axis, "x1"), number(axis, "x2"));
            for point in figure.split('<').filter(|e| e.starts_with("circle ")) {
                let (x, r) = (number(point, "cx"), number(point, "r"));
                assert!(
                    x - r >= left && x + r <= right,
                    "{plot} {width}: {left} {right} {point}"
                );
            }
        }
    }
}
