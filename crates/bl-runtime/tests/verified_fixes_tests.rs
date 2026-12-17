//! Bugs found by checking the guides' examples against NumPy, BioPython and
//! R: wrong eigenvalues (and so wrong `svd` and matrix `pca`), `float(true)`
//! failing where `int(true)` works, and `.gz` output written uncompressed.

use bl_core::value::Value;

fn try_run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lex");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parse");
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

fn run(code: &str) -> Value {
    try_run(code).unwrap_or_else(|e| panic!("{code}: {e}"))
}

fn floats(code: &str) -> Vec<f64> {
    match run(code) {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Float(f) => *f,
                Value::Int(n) => *n as f64,
                other => panic!("{code}: expected numbers, got {other:?}"),
            })
            .collect(),
        other => panic!("{code}: expected List, got {other:?}"),
    }
}

fn assert_close(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-9, "{got:?} vs {want:?}");
    }
}

#[test]
fn eigenvalues_svd_and_pca_of_a_symmetric_matrix() {
    assert_close(
        &floats("eigenvalues(matrix([[2.0, 1.0], [1.0, 2.0]])).values"),
        &[3.0, 1.0],
    );
    assert_close(
        &floats("svd(matrix([[2.0, 1.0], [1.0, 2.0]])).d"),
        &[3.0, 1.0],
    );
    assert_close(
        &floats("pca(matrix([[1.0, 2.0], [2.0, 1.0], [3.0, 4.0], [4.0, 3.0]]), 2).explained_variance_ratio"),
        &[0.8, 0.2],
    );
    // Largest first, so first() is the largest eigenvalue.
    let values =
        floats("eigenvalues(matrix([[1.0, 0.0, 0.0], [0.0, 5.0, 0.0], [0.0, 0.0, 3.0]])).values");
    assert_close(&values, &[5.0, 3.0, 1.0]);
}

#[test]
fn eigenvalues_rejects_a_non_symmetric_matrix() {
    let err = try_run("eigenvalues(matrix([[1.0, 2.0], [0.0, 1.0]]))").unwrap_err();
    assert!(err.contains("symmetric"), "{err}");
}

#[test]
fn float_converts_booleans_like_int() {
    assert!(matches!(run("float(true)"), Value::Float(f) if f == 1.0));
    assert!(matches!(run("float(false)"), Value::Float(f) if f == 0.0));
    assert!(matches!(run(r#"into(true, "Float")"#), Value::Float(f) if f == 1.0));
}

#[test]
fn gz_output_is_compressed_and_reads_back() {
    let dir = std::env::temp_dir().join(format!("bl-gz-output-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
    let (gz, plain, bed) = (path("out.fq.gz"), path("out.fq"), path("out.bed.gz"));
    let code = format!(
        r#"let reads = [{{id: "r1", seq: "ACGT", quality: "IIII"}}, {{id: "r2", seq: "GGCC", quality: "IIII"}}]
write_fastq(reads, "{gz}")
write_fastq(reads, "{plain}")
write_bed([{{chrom: "chr1", start: 10, end: 20}}], "{bed}")
len(read_fastq("{gz}"))"#
    );
    assert!(matches!(run(&code), Value::Int(2)));

    let magic = |p: &str| std::fs::read(p).unwrap()[..2].to_vec();
    assert_eq!(magic(&gz), [0x1f, 0x8b], "out.fq.gz is not gzip");
    assert_eq!(magic(&bed), [0x1f, 0x8b], "out.bed.gz is not gzip");
    assert_eq!(&magic(&plain), b"@r", "out.fq should stay plain text");

    let bed_code = format!(
        r#"let t = read_bed("{bed}")
[nrow(t), col(t, "start")[0]]"#
    );
    assert_close(&floats(&bed_code), &[1.0, 10.0]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn eigenvalues_rejects_nan() {
    let err = try_run(
        r#"let n = float("nan")
eigenvalues(matrix([[1.0, n], [n, 1.0]]))"#,
    )
    .unwrap_err();
    assert!(err.contains("finite"), "{err}");
}

#[test]
fn a_bedgraph_table_written_to_gz_is_complete() {
    let dir = std::env::temp_dir().join(format!("bl-bedgraph-gz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir
        .join("signal.bedgraph.gz")
        .to_string_lossy()
        .replace('\\', "/");
    let code = format!(
        r#"let t = table({{chrom: ["chr1", "chr1"], start: [0, 100], end: [100, 200], value: [1.5, 2.5]}})
write_bedgraph(t, "{path}")"#
    );
    assert!(matches!(run(&code), Value::Int(2)));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes[..2], [0x1f, 0x8b], "not gzip");
    // A finished BGZF file ends with the 28-byte empty block.
    assert!(
        bytes.len() > 28 && bytes[bytes.len() - 28..bytes.len() - 24] == [0x1f, 0x8b, 0x08, 0x04]
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Text, lines, gene sets and GTF files compressed as .gz read as they do
/// uncompressed; a semicolon inside a GTF value stays in it.
#[test]
fn compressed_text_files_read_as_plain_ones() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("bl-gz-text-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = [
        ("a.txt", "x\ny\n"),
        ("a.gmt", "SET\tabout it\tTP53\tBRCA1\n"),
        (
            "a.gtf",
            "chr1\ts\tgene\t1\t9\t.\t+\t.\tgene_id \"g1\"; note \"a; b\"; tag \"basic\"; tag \"MANE\";\n",
        ),
    ];
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        gz.write_all(text.as_bytes()).unwrap();
        std::fs::write(dir.join(format!("{name}.gz")), gz.finish().unwrap()).unwrap();
    }
    let path = |name: &str| dir.join(name).display().to_string().replace('\\', "/");
    for call in ["read_text", "read_lines", "read_gmt", "read_gtf"] {
        let file = match call {
            "read_gmt" => "a.gmt",
            "read_gtf" => "a.gtf",
            _ => "a.txt",
        };
        let plain = run(&format!("str({call}(\"{}\"))", path(file)));
        let packed = run(&format!("str({call}(\"{}.gz\"))", path(file)));
        assert_eq!(plain.to_string(), packed.to_string(), "{call}");
    }
    let attributes = run(&format!(
        "read_gtf(\"{}\") |> first() |> |r| str(r.attributes)",
        path("a.gtf")
    ));
    let want = run("str({gene_id: \"g1\", note: \"a; b\", tag: [\"basic\", \"MANE\"]})");
    assert_eq!(attributes.to_string(), want.to_string());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A correlation or covariance matrix has a row and a column for each column
/// of its input, under that column's name; a table of it keeps the names.
#[test]
fn correlation_keeps_the_names_of_the_columns() {
    let m = "matrix_from_table(table({a: [1.0, 2.0, 4.0], b: [2.0, 1.0, 0.5], c: [3.0, 3.5, 5.0]}), [\"a\", \"b\", \"c\"])";
    for call in ["cor_matrix", "cov_matrix"] {
        let names = run(&format!(
            "let t = to_table({call}({m}))\nstr([t.name, columns(t)])"
        ));
        assert_eq!(
            names.to_string(),
            run("str([[\"a\", \"b\", \"c\"], [\"name\", \"a\", \"b\", \"c\"]])").to_string(),
            "{call}"
        );
    }
    let value = run(&format!(
        "to_table(cor_matrix({m})) |> filter(|r| r.name == \"a\") |> first() |> |r| r.b"
    ));
    assert_eq!(
        value.to_string(),
        run(&format!("matrix_at(cor_matrix({m}), 0, 1)")).to_string()
    );
}

#[test]
fn select_takes_its_names_in_a_list_too() {
    let t = "table({a: [1, 2], b: [3, 4], c: [5, 6]})";
    let one_by_one = run(&format!("str(select({t}, \"c\", \"a\"))"));
    let listed = run(&format!("str(select({t}, [\"c\", \"a\"]))"));
    assert_eq!(one_by_one.to_string(), listed.to_string());
    assert_eq!(
        run(&format!("columns(select({t}, [\"c\", \"a\"]))")).to_string(),
        run("[\"c\", \"a\"]").to_string()
    );
    assert!(try_run(&format!("select({t}, [\"c\", 1])")).is_err());
}

#[test]
fn a_table_is_already_a_table() {
    let t = "table({a: [1, 2], b: [3, 4]})";
    assert_eq!(
        run(&format!("str(to_table({t}))")).to_string(),
        run(&format!("str({t})")).to_string()
    );
}

#[test]
fn precomputed_scores_do_not_claim_a_share_of_nothing() {
    let t = "table({sample: [\"a\", \"b\", \"c\"], PC1: [1.0, -2.0, 1.0], PC2: [0.5, 0.0, -0.5]})";
    let plain = run(&format!("pca_plot({t}, {{precomputed: true}})")).to_string();
    assert!(!plain.contains("0.0%"), "{plain}");
    assert!(
        plain.contains(">PC1<") && plain.contains(">PC2<"),
        "{plain}"
    );
    let given = run(&format!(
        "pca_plot({t}, {{precomputed: true, pc1_variance_percent: 72.1, pc2_variance_percent: 23.8}})"
    ))
    .to_string();
    assert!(
        given.contains("PC1 (72.1%)") && given.contains("PC2 (23.8%)"),
        "{given}"
    );
    // A spec keeps an unknown share as nil, and draws the same as the plot.
    let spec = run(&format!(
        "render_plot(pca_plot({t}, {{precomputed: true, format: \"spec\"}}))"
    ))
    .to_string();
    assert_eq!(spec, plain);
}

#[test]
fn ggplot_colours_go_to_the_groups_in_sorted_order() {
    let svg = eval_str(
        r#"pca_plot(table({PC1: [1.0, 2.0, 3.0], PC2: [1.0, 0.0, 2.0], group: ["knockdown", "control", "overexpression"]}),
            {precomputed: true, color: "group", palette: "ggplot"})"#,
    );
    // ggplot's three hues, #f8766d, #00ba38 and #619cff, go to control, knockdown
    // and overexpression, whatever order the samples come in.
    let at = |text: &str| svg.find(text).unwrap_or_else(|| panic!("{text} missing"));
    assert!(at(">control<") < at(">knockdown<") && at(">knockdown<") < at(">overexpression<"));
    let point = |colour: &str| svg.matches(&format!("fill=\"{colour}\"")).count();
    assert!(
        point("#f8766d") >= 2 && point("#00ba38") >= 2 && point("#619cff") >= 2,
        "{svg}"
    );
}

#[test]
fn pheatmap_colours_are_r_own() {
    // R: colorRampPalette(rev(RColorBrewer::brewer.pal(7, "RdYlBu")))(100), at
    // the lowest, the middle bins and the highest value.
    let svg = eval_str(
        r#"clustered_heatmap(table({gene: ["a", "b"], x: [0.0, 0.335], y: [0.66, 1.0]}), {colors: "rdylbu"})"#,
    );
    for colour in ["#4575b4", "#e0f3f7", "#fedf8f", "#d73027"] {
        assert!(
            svg.contains(&format!("fill=\"{colour}\"")),
            "{colour} missing"
        );
    }
}

#[test]
fn heatmap_column_names_can_stand_upright() {
    let svg = eval_str(
        r#"clustered_heatmap(table({gene: ["a", "b"], x: [0.0, 1.0], y: [1.0, 0.0]}), {theme: "ggplot", column_label_angle: 90})"#,
    );
    assert!(svg.contains("rotate(90,"), "{svg}");
    let err =
        eval_err(r#"clustered_heatmap(table({gene: ["a"], x: [1.0]}), {column_label_angle: 30})"#);
    assert!(err.contains("45 or 90"), "{err}");
}

#[test]
fn a_colour_key_over_a_narrow_range_keeps_its_labels_apart() {
    let svg = eval_str(
        r#"clustered_heatmap(table({gene: ["a", "b"], x: [0.991, 1.0], y: [1.0, 0.993]}), {theme: "ggplot"})"#,
    );
    for label in [">0.991<", ">0.996<", ">1.000<"] {
        assert!(svg.contains(label), "{label} missing");
    }
}

#[test]
fn pca_signs_follow_scikit_learn_when_asked() {
    // scikit-learn 1.10, PCA(2).fit_transform of these rows.
    let data = "[[2.0, 0.0, 1.0], [0.0, 3.0, 1.0], [1.0, 1.0, 4.0], [5.0, 1.0, 0.0]]";
    let theirs = [
        [0.52904953, 0.409343039],
        [-1.803193643, -2.010500601],
        [-2.041512772, 1.708135886],
        [3.315656885, -0.106978324],
    ];
    let scores = |sign: &str| {
        floats(&format!(
            "pca({data}, 2, {{sign: \"{sign}\"}}).scores |> flatten()"
        ))
    };
    let flat = theirs.iter().flatten().copied().collect::<Vec<_>>();
    assert_close(&scores("loading"), &flat);
    // The largest score of PC2 is -2.01, so the older rule turns PC2.
    let older = theirs
        .iter()
        .flat_map(|r| [r[0], -r[1]])
        .collect::<Vec<_>>();
    assert_close(&scores("score"), &older);
    // Options may follow the data alone, and a matrix takes them too.
    assert_close(
        &floats(&format!(
            "pca({data}, {{sign: \"loading\"}}).scores |> map(|r| r[0])"
        )),
        &theirs.map(|r| r[0]),
    );
    assert_close(
        &floats(&format!(
            "pca(matrix({data}), 2, {{sign: \"loading\"}}).scores |> flatten()"
        )),
        &flat,
    );
    assert!(eval_err(&format!("pca({data}, 2, {{sign: \"r\"}})"))
        .contains("\"sum\", \"loading\" or \"score\""));
}

#[test]
fn ma_plot_draws_as_plotma_when_given_alpha() {
    let t = r#"table({gene: ["a", "b", "c", "d"], base_mean: [5.0, 50.0, 500.0, 0.0], log2fc: [3.0, 0.4, -0.2, 0.0], padj: [0.01, 0.2, 0.001, nil]})"#;
    let svg = eval_str(&format!(
        r#"ma_plot({t}, {{alpha: 0.05, y_limits: [-2, 2], x_scale: "log10"}})"#
    ));
    // a beyond the limit, as an open triangle; c marked blue; b in gray60;
    // d, without reads, left off the log axis.
    assert!(
        svg.contains("<polygon") && svg.contains("fill=\"none\" stroke=\"#0000ff\""),
        "{svg}"
    );
    assert!(
        svg.contains("fill=\"#0000ff\"") && svg.contains("fill=\"#999999\""),
        "{svg}"
    );
    assert!(svg.contains("3 rendered of 4 rows; 2 marked"), "{svg}");
    for tick in [">10<", ">100<"] {
        assert!(svg.contains(tick), "{tick} missing");
    }
    // The same through the specification.
    let spec = eval_str(&format!(
        r#"render_plot(ma_plot({t}, {{alpha: 0.05, y_limits: [-2, 2], x_scale: "log10", format: "spec"}}))"#
    ));
    assert!(spec.contains("2 marked"), "{spec}");
    assert!(
        eval_err(&format!(r#"ma_plot({t}, {{alpha: 0.05, p: "q"}})"#)).contains("no 'q' column")
    );
    // Without alpha, nothing changes.
    let old = eval_str(&format!("ma_plot({t})"));
    assert!(old.contains("#e15759") && !old.contains("#0000ff"));
}

#[test]
fn dispersion_plot_draws_as_plotdispests() {
    let genes = r#"table({gene: ["a", "b", "c", "d"], base_mean: [2.0, 30.0, 400.0, 0.0],
        gene_dispersion: [0.5, 0.00000001, 0.2, nil], trend_dispersion: [0.4, 0.05, 0.01, nil],
        dispersion: [0.45, 0.05, 0.2, nil], dispersion_outlier: [false, false, true, false]})"#;
    let svg = eval_str(&format!("dispersion_plot({genes})"));
    // Three genes with reads, each as three points; c kept its own value and is circled.
    for colour in ["#000000", "#ff0000", "#1e90ff"] {
        assert!(
            svg.matches(&format!("fill=\"{colour}\"")).count() >= 3,
            "{colour}"
        );
    }
    assert_eq!(svg.matches("fill=\"none\" stroke=\"#1e90ff\"").count(), 1);
    for text in [
        ">gene-est<",
        ">fitted<",
        ">final<",
        ">mean of normalized counts<",
        ">dispersion<",
        "1 kept their own value",
    ] {
        assert!(svg.contains(text), "{text} missing");
    }
    // What nb_fit returns works as well as its genes table.
    let fitted = eval_str(&format!("dispersion_plot({{genes: {genes}}})"));
    assert_eq!(fitted, svg);
    assert!(eval_err("dispersion_plot(1)").contains("what nb_fit returns"));
}

#[test]
fn heatmap_colours_can_be_listed_and_borders_left_off() {
    let data = r#"table({gene: ["a", "b"], x: [0.0, 0.5], y: [0.99, 1.0]})"#;
    let svg = eval_str(&format!(
        r##"clustered_heatmap({data}, {{theme: "ggplot", colors: ["#eff3ff", "#6baed6", "#08519c"], border: false}})"##
    ));
    // Three equal bins of the range 0 to 1: 0 in the first, 0.5 in the second, 0.99 and 1 in the last.
    for (colour, at_least) in [("#eff3ff", 1), ("#6baed6", 1), ("#08519c", 2)] {
        assert!(
            svg.matches(&format!("fill=\"{colour}\"")).count() >= at_least,
            "{colour}"
        );
    }
    assert!(!svg.contains("fill=\"none\" stroke="), "no cell borders");
    // The key shows the three colours as three equal blocks, not a ramp.
    let key_blocks = svg.matches("width=\"12.0\"").count();
    assert_eq!(key_blocks, 3, "{svg}");
    let grey = eval_str(&format!(
        r##"clustered_heatmap({data}, {{theme: "ggplot", border: "#999999"}})"##
    ));
    assert!(grey.contains("fill=\"none\" stroke=\"#999999\""));
    assert!(
        eval_err(&format!("clustered_heatmap({data}, {{colors: [1, 2]}})"))
            .contains("list of colours")
    );
}

#[test]
fn ggplot_colours_go_to_heatmap_groups_in_sorted_order() {
    let data = r#"table({gene: ["a", "b"], s1: [1.0, 0.5], s2: [0.5, 1.0], s3: [0.2, 0.3]})"#;
    let svg = eval_str(&format!(
        r#"clustered_heatmap({data}, {{theme: "ggplot", palette: "ggplot", column_annotations: {{group: ["knockdown", "control", "overexpression"]}}}})"#
    ));
    // control, knockdown and overexpression take #f8766d, #00ba38 and #619cff.
    let legend = |level: &str, colour: &str| {
        let at = svg
            .find(&format!(">group: {level}<"))
            .or_else(|| svg.find(&format!(">{level}<")))
            .unwrap_or_else(|| panic!("{level} missing"));
        svg[..at].rfind(&format!("fill=\"{colour}\"")).is_some()
    };
    assert!(
        legend("control", "#f8766d")
            && legend("knockdown", "#00ba38")
            && legend("overexpression", "#619cff"),
        "{svg}"
    );
}

fn eval_str(code: &str) -> String {
    match run(code) {
        Value::Str(text) => text.to_string(),
        other => panic!("not text: {other:?}"),
    }
}

fn eval_err(code: &str) -> String {
    try_run(code).expect_err("should fail")
}
