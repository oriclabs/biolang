//! Bugs found by checking the guides' examples against NumPy, BioPython and
//! R: wrong eigenvalues (and so wrong `svd` and matrix `pca`), `float(true)`
//! failing where `int(true)` works, and `.gz` output written uncompressed.

use bl_core::value::Value;

fn try_run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lex");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parse");
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.message)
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
