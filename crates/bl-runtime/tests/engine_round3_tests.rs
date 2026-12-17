//! The third round of engine fixes before 1.9.0: the builtin bugs found while
//! writing a summary for every builtin (crashes, wrong answers, arguments
//! that were read and dropped, and builtins that only pretended to work).

use bl_core::error::BioLangError;
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    Interpreter::new().run(&parsed.program)
}

fn shown(code: &str) -> String {
    match run(code) {
        Ok(value) => format!("{value}"),
        Err(error) => panic!("`{code}` failed: {error}"),
    }
}

fn error(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value} where an error was expected"),
        Err(error) => error.to_string(),
    }
}

fn float(code: &str) -> f64 {
    match run(code) {
        Ok(Value::Float(f)) => f,
        Ok(Value::Int(n)) => n as f64,
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn floats(code: &str) -> Vec<f64> {
    match run(code) {
        Ok(Value::List(items)) => items
            .iter()
            .map(|v| v.as_float().unwrap_or_else(|| panic!("{v:?}")))
            .collect(),
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn int(code: &str) -> i64 {
    match run(code) {
        Ok(Value::Int(n)) => n,
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn close(got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-9 * want.abs().max(1.0),
        "got {got}, want {want}"
    );
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bl-engine3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn lit(path: &std::path::Path) -> String {
    format!("{:?}", path.to_string_lossy().replace('\\', "/"))
}

/// A file from the repository's test data, as a BioLang string literal.
fn data(relative: &str) -> String {
    lit(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
}

fn bam() -> String {
    data("tests/fixtures/browser_reads.bam")
}

// ── Crashes ─────────────────────────────────────────────────────

#[test]
fn kaplan_meier_with_no_events_is_an_error_not_a_panic() {
    let message = error("kaplan_meier([1, 2, 3])");
    assert!(message.contains("needs an events list"), "{message}");
}

#[test]
fn sample_takes_a_list_alone_and_draws_tables_at_random() {
    // sample(list) panicked: it read a count that was not given.
    assert_eq!(int("len(sample([1, 2, 3]))"), 3);
    assert_eq!(int("len(sample(range(0, 20)))"), 5);
    assert_eq!(
        shown("sort(sample([1, 2, 3]))"),
        "[1, 2, 3]",
        "every item once"
    );
    // A table: five rows by default, as documented, not every other row.
    assert_eq!(int("nrow(sample(table({v: [1, 2, 3, 4, 5, 6, 7]})))"), 5);
    let draw = |seed: u64| {
        shown(&format!(
            "set_seed({seed})\nsample(table({{v: range(0, 50)}}), 4) |> col(\"v\")"
        ))
    };
    assert_eq!(draw(1), draw(1), "set_seed makes it repeatable");
    let draws: std::collections::BTreeSet<String> = (1..6).map(draw).collect();
    assert!(draws.len() > 1, "always the same rows: {draws:?}");
    assert!(error("sample(table({v: [1]}), \"2\")").contains("Int"));
}

#[test]
fn write_parquet_takes_every_codec_it_offers_and_keeps_text_as_text() {
    let dir = scratch("parquet");
    for codec in ["gzip", "zstd", "lz4", "snappy", "none"] {
        let path = lit(&dir.join(format!("{codec}.parquet")));
        let code = format!(
            "write_parquet(table({{a: [1, 2], s: [\"x\", \"é\"]}}), {path}, {{compression: \"{codec}\"}})\n\
             read_parquet({path}) |> col(\"s\")"
        );
        assert_eq!(shown(&code), "[x, é]", "{codec}");
    }
    // Rows of records, the shape in the report.
    let path = lit(&dir.join("rows.parquet"));
    assert_eq!(
        shown(&format!(
            "write_parquet([{{b: \"x\"}}], {path})\nread_parquet({path}) |> col(\"b\")"
        )),
        "[x]"
    );
}

// ── Wrong results ───────────────────────────────────────────────

#[test]
fn kmers_of_a_sequence_of_256_bases_or_more() {
    assert_eq!(int("len(kmer_encode(repeat(\"ACGT\", 64), 3))"), 254);
    assert!(int("len(minimizers(repeat(\"ACGT\", 64), 3, 2))") > 0);
}

#[test]
fn a_seeded_gen_int_stays_in_range_and_repeats() {
    for seed in [0, 1, 42, -7, i64::MAX] {
        let n = int(&format!("gen_int(3, 5, {seed})"));
        assert!((3..=5).contains(&n), "seed {seed} gave {n}");
        assert_eq!(n, int(&format!("gen_int(3, 5, {seed})")));
    }
    assert!(error("gen_int(5, 3)").contains("min <= max"));
}

#[test]
fn concat_joins_every_argument() {
    assert_eq!(shown("concat([1], [2], [3])"), "[1, 2, 3]");
    assert_eq!(shown("concat(\"a\", \"b\", \"c\")"), "abc");
    assert!(error("concat([1], \"b\")").contains("List and Str"));
}

#[test]
fn pipe_fuse_runs_its_steps() {
    assert_eq!(shown("pipe_fuse([1, 2, 3], |x| x * 2)"), "[2, 4, 6]");
    assert_eq!(
        shown("pipe_fuse([1, 2, 3], |x| x * 2, |x| x + 1)"),
        "[3, 5, 7]"
    );
    assert!(error("pipe_fuse([1], 2)").contains("functions"));
}

#[test]
fn text_positions_and_widths_count_characters() {
    assert_eq!(int("index_of(\"éab\", \"a\")"), 1);
    assert_eq!(shown("pad_left(\"é\", 3, \"0\")"), "00é");
    assert_eq!(shown("pad_right(\"é\", 3, \".\")"), "é..");
    assert_eq!(shown("pad_left(\"abc\", -1, \"0\")"), "abc");
}

#[test]
fn lambda_gc_leaves_out_missing_p_values() {
    let with_missing = float(
        "lambda_gc(parse_sumstats(\"CHR\\tBP\\tP\\n1\\t1\\t1e-10\\n1\\t2\\t1e-9\\n2\\t3\\t0.4\\nX\\t4\\tNA\\n\").pval)",
    );
    close(with_missing, float("lambda_gc([1e-10, 1e-9, 0.4])"));
    close(with_missing, 82.04419596791);
}

#[test]
fn betweenness_matches_networkx_normalized() {
    // networkx.betweenness_centrality(nx.path_graph("ABCD")) gives
    // {A: 0, B: 2/3, C: 2/3, D: 0}.
    let code = "let b = betweenness_centrality(table([{a: \"A\", b: \"B\"}, {a: \"B\", b: \"C\"}, {a: \"C\", b: \"D\"}]))\n\
                [b |> filter(|r| r.node == \"B\") |> col(\"betweenness\"), b |> filter(|r| r.node == \"A\") |> col(\"betweenness\")] |> flatten()";
    let got = floats(code);
    close(got[0], 2.0 / 3.0);
    close(got[1], 0.0);
    // An edge listed both ways is one edge.
    let twice = floats(
        "betweenness_centrality({A: [\"B\"], B: [\"A\", \"C\"], C: [\"B\", \"D\"], D: [\"C\"]}) |> filter(|r| r.node == \"B\") |> col(\"betweenness\")",
    );
    close(twice[0], 2.0 / 3.0);
}

#[test]
fn network_builtins_take_a_record_of_neighbours() {
    let out = shown("degree_centrality({A: [\"B\", \"C\"], B: [\"C\"]}) |> col(\"degree\")");
    assert_eq!(out, "[2, 2, 2]");
    assert_eq!(
        int("network_enrichment({A: [\"B\"]}, [\"A\"], 100) |> col(\"overlap\") |> first()"),
        1
    );
}

#[test]
fn an_undirected_edge_is_found_and_removed_either_way_round() {
    let g = "let g = add_edge(graph(), \"a\", \"b\")\n";
    assert_eq!(shown(&format!("{g}has_edge(g, \"b\", \"a\")")), "true");
    assert_eq!(
        int(&format!("{g}edge_count(remove_edge(g, \"b\", \"a\"))")),
        0
    );
    let d = "let g = add_edge(graph({directed: true}), \"a\", \"b\")\n";
    assert_eq!(shown(&format!("{d}has_edge(g, \"b\", \"a\")")), "false");
    assert_eq!(
        int(&format!("{d}edge_count(remove_edge(g, \"b\", \"a\"))")),
        1
    );
}

const FEATURECOUNTS: &str = "\"Geneid\\tChr\\tStart\\tEnd\\tStrand\\tLength\\ta\\tb\\ng1\\tc\\t1\\t2\\t+\\t100\\t50\\t100\\ng2\\tc\\t1\\t2\\t+\\t100\\t20\\t40\\n\"";

#[test]
fn count_builtins_skip_the_gene_id_column() {
    // DESeq2's median of ratios: sqrt(1/2) and sqrt(2).
    let factors = floats(&format!(
        "size_factors(parse_featurecounts({FEATURECOUNTS}))"
    ));
    assert_eq!(factors.len(), 2);
    close(factors[0], 0.5f64.sqrt());
    close(factors[1], 2f64.sqrt());
    let tpm = shown(&format!(
        "tpm_matrix(parse_featurecounts({FEATURECOUNTS}), [1000, 2000]) |> col(\"gene_id\")"
    ));
    assert_eq!(tpm, "[g1, g2]");
    let a = floats(&format!(
        "tpm_matrix(parse_featurecounts({FEATURECOUNTS}), [1000, 2000]) |> col(\"a\")"
    ));
    close(a[0], 1e6 * 50.0 / 60.0);
    let corr = shown(&format!(
        "sample_correlation(parse_featurecounts({FEATURECOUNTS})) |> col(\"sample\")"
    ));
    assert_eq!(corr, "[a, b]");
}

#[test]
fn scaling_a_sparse_matrix_scales_its_zeros() {
    let row = floats(
        "let sm = normalize_sparse(sparse_matrix([[1, 0, 2]]), \"scale\")\n[0, 1, 2] |> map(|j| sparse_get(sm, 0, j))",
    );
    // R: scale(c(1, 0, 2)) gives 0, -1, 1 (the sample SD is 1).
    let z = 1.0;
    close(row[0], 0.0);
    close(row[1], -z);
    close(row[2], z);
}

#[test]
fn cnv_segment_breaks_where_the_step_is() {
    let code = "cnv_segment([0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1], 3) |> map(|s| s.start)";
    assert_eq!(shown(code), "[0, 6]");
}

#[test]
fn cell_qc_on_a_sparse_matrix_has_no_negative_zero() {
    let values = floats(
        "cell_qc(sparse_matrix([[1, 0, 2], [0, 3, 0]]), [\"MT-1\", \"b\", \"c\"]) |> col(\"pct_mito\")",
    );
    close(values[0], 100.0 / 3.0);
    assert!(
        values[1] == 0.0 && values[1].is_sign_positive(),
        "{values:?}"
    );
}

#[test]
fn gc_bias_reads_an_alignment_file_or_a_sequence() {
    // The path itself used to be measured as a sequence.
    let reads = int(&format!(
        "gc_bias({}) |> col(\"read_count\") |> sum()",
        bam()
    ));
    assert!(reads > 100, "{reads}");
    close(
        float("gc_bias(dna\"GGCCAATT\") |> col(\"gc_fraction\") |> first()"),
        0.5,
    );
    assert_eq!(int("nrow(gc_bias(\"GGCCAATT\", 4))"), 3);
}

#[test]
fn flank_takes_a_table_of_intervals() {
    let bed = data("../../tests/data/test.bed");
    let code = format!("flank(read_bed({bed}), 20)");
    let Ok(Value::Table(table)) = run(&code) else {
        panic!("{code} gave no table");
    };
    assert_eq!(table.num_rows(), 8);
    assert!(table.col_index("name").is_some(), "other columns kept");
    assert_eq!(
        shown(&format!("{code} |> head(2) |> map(|r| [r.start, r.end])")),
        "[[9980, 10000], [10500, 10520]]"
    );
}

#[test]
fn write_gff_writes_a_missing_score_as_a_dot() {
    let dir = scratch("gff");
    let out = lit(&dir.join("out.gff"));
    let gff = data("../../tests/data/test.gff");
    let text = shown(&format!(
        "write_gff(read_gff({gff}), {out})\nread_text({out})"
    ));
    assert!(!text.contains("nil"), "{text}");
    assert!(text.contains("\t.\t+\t.\t"), "{text}");
}

#[test]
fn write_anndata_takes_a_dense_matrix() {
    let dir = scratch("anndata");
    let path = lit(&dir.join("a.zarr"));
    let code = format!(
        "write_anndata({path}, {{matrix: matrix([[1, 2]]), genes: [\"a\", \"b\"], barcodes: [\"c\"]}})\n\
         read_anndata({path}).matrix"
    );
    assert_eq!(shown(&code), "[[1.0, 2.0]]");
}

#[test]
fn heatmap_labels_rows_with_the_text_column() {
    let svg = shown("heatmap(table([{gene: \"g1\", a: 1.0}, {gene: \"g2\", a: 2.0}]))");
    assert!(svg.contains(">g1<") && svg.contains(">g2<"), "{svg}");
    assert!(!svg.contains(">gene<"), "the label column is not drawn");
}

#[test]
fn svg_only_plots_give_html_and_refuse_spec() {
    for call in [
        "volcano_plot(table([{log2fc: 2.0, pvalue: 0.001}]), OPTS)",
        "density([1, 2, 3, 4], OPTS)",
        "venn({a: [\"x\", \"y\"], b: [\"y\"]}, OPTS)",
    ] {
        let html = shown(&call.replace("OPTS", "{format: \"html\"}"));
        assert!(html.contains("<svg") && html.contains("<html"), "{call}");
        let refused = error(&call.replace("OPTS", "{format: \"spec\"}"));
        assert!(refused.contains("no plot specification"), "{refused}");
    }
}

// ── Arguments that were ignored ─────────────────────────────────

#[test]
fn depth_counts_only_the_region_asked_for() {
    let whole = shown(&format!("depth({}).genome_size", bam()));
    assert_ne!(whole, "1000");
    assert_eq!(
        int(&format!("depth({}, \"chr1:1-1000\").genome_size", bam())),
        1000
    );
    assert_eq!(
        int(&format!("depth({}, \"chr1:1-1000\").mapped_reads", bam())),
        int(&format!(
            "coverage_hist({}, 1000) |> head(1) |> col(\"reads\") |> first()",
            bam()
        ))
    );
    assert_eq!(
        int(&format!(
            "depth({}, \"chr1:1-1000\").total_aligned_bases",
            bam()
        )),
        int(&format!(
            "coverage_hist({}, 1000) |> head(1) |> col(\"bases\") |> first()",
            bam()
        ))
    );
    assert!(error(&format!("depth({}, \"chrZ:1-10\")", bam())).contains("chrZ"));
}

#[test]
fn coverage_hist_bins_by_the_size_given() {
    let per_chrom = int(&format!("nrow(coverage_hist({}))", bam()));
    let binned = int(&format!("nrow(coverage_hist({}, 1000000))", bam()));
    assert_eq!(per_chrom, 2);
    // chr1 and chr2 are about 249 and 242 Mb.
    assert_eq!(binned, 249 + 243);
    assert!(error(&format!("coverage_hist({}, 0)", bam())).contains("positive"));
}

#[test]
fn read_sam_reads_only_the_region() {
    let sam = data("../../tests/data/test.sam");
    assert_eq!(int(&format!("nrow(read_sam({sam}))")), 3);
    assert_eq!(int(&format!("nrow(read_sam({sam}, \"chr2:1-10\"))")), 0);
    assert_eq!(
        int(&format!("nrow(read_sam({sam}, \"chr1:10049-10200\"))")),
        2
    );
    assert_eq!(
        int(&format!("nrow(read_sam({sam}, \"chr1:10050-10199\"))")),
        0
    );
    assert!(error(&format!("read_sam({sam}, \"1:1-10\")")).contains("chr1"));
}

#[test]
fn vaf_to_ccf_divides_by_the_multiplicity() {
    close(float("vaf_to_ccf(0.1, 0.5, 4, 1)"), 0.6);
    close(float("vaf_to_ccf(0.1, 0.5, 4, 2)"), 0.3);
    close(float("vaf_to_ccf(0.1, 0.5, 4)"), 0.6);
    assert!(error("vaf_to_ccf(0.1, 0.5, 4, 0)").contains("multiplicity"));
}

#[test]
fn gene_qc_labels_rows_with_the_gene_names() {
    assert_eq!(
        shown("gene_qc(matrix([[1, 2], [0, 3]]), [\"g1\", \"g2\"]) |> col(\"gene\")"),
        "[g1, g2]"
    );
    assert!(error("gene_qc(matrix([[1, 2]]), [\"g1\"])").contains("1 gene names for a matrix of 2"));
}

#[test]
fn frip_score_takes_the_two_counts_it_uses() {
    close(float("frip_score(250, 1000)"), 0.25);
    // Exactly two arguments: the peaks table the old form took first is
    // an arity error, not an optional third parameter.
    let old = error("frip_score(table({chrom: [\"c\"]}), 1000, 250)");
    assert!(old.contains("argument"), "{old}");
    assert!(error("frip_score(2000, 1000)").contains("more than"));
}

#[test]
fn parameters_that_did_nothing_are_gone() {
    // msa, ecdf_data and normal_qq_data took an options record and never
    // read it.
    for code in [
        "msa([\"ACGT\", \"ACGT\"], {gap: 1})",
        "ecdf_data([1, 2], {})",
        "normal_qq_data([1, 2, 3], {})",
    ] {
        let message = error(code);
        assert!(
            message.contains("expected 1 arguments"),
            "{code}: {message}"
        );
    }
}

#[test]
fn tool_search_refuses_options_quay_cannot_honour() {
    // Checked before any request is made.
    let message = error("tool_search(\"samtools\", {author: \"x\"})");
    assert!(message.contains("'author' is not supported"), "{message}");
}

// ── Stubs ───────────────────────────────────────────────────────

const COUNTER: &str = "let calls = 0\nfn bump(x) {\n  calls = calls + 1\n  x * 2\n}\n";

#[test]
fn memoize_once_and_time_it_wrap_a_function_called_directly() {
    // memoize: the second call with the same argument is not run again.
    assert_eq!(
        int(&format!(
            "{COUNTER}let m = memoize(bump)\nm(2)\nm(2)\nm(3)\ncalls"
        )),
        2
    );
    // once: the first result, every time, from one run.
    assert_eq!(
        shown(&format!("{COUNTER}let o = once(bump)\n[o(5), o(6), calls]")),
        "[10, 10, 1]"
    );
    // time_it: the value passes through (the timing goes to stderr).
    assert_eq!(
        shown(&format!("{COUNTER}let t = time_it(bump)\n[t(4), calls]")),
        "[8, 1]"
    );
    // Two wraps of one function keep separate state.
    assert_eq!(
        shown(&format!(
            "{COUNTER}let a = once(bump)\nlet b = once(bump)\n[a(1), b(2)]"
        )),
        "[2, 4]"
    );
    assert!(error("memoize(1)").contains("needs a function"));
}

#[test]
fn the_once_and_time_it_decorators_do_something() {
    let code = "let calls = 0\n@once\nfn setup() {\n  calls = calls + 1\n  calls\n}\n[setup(), setup(), calls]";
    assert_eq!(shown(code), "[1, 1, 1]");
    let code = "@time_it\nfn double(x) {\n  x * 2\n}\ndouble(21)";
    assert_eq!(int(code), 42);
}

#[test]
fn memory_usage_reports_the_resident_set() {
    let Ok(Value::Record(usage)) = run("memory_usage()") else {
        panic!("memory_usage() gave no record");
    };
    assert!(!usage.contains_key("heap_bytes"));
    if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
        let rss = usage.get("rss_bytes").and_then(Value::as_int).unwrap_or(0);
        let peak = usage
            .get("peak_rss_bytes")
            .and_then(Value::as_int)
            .unwrap_or(0);
        assert!(rss > 1_000_000, "{usage:?}");
        assert!(peak >= rss, "{usage:?}");
    }
}

#[test]
fn epigenetic_age_says_it_has_no_clock() {
    let message = error("epigenetic_age([[0.5, 0.6]], [\"cg1\"])");
    assert!(message.contains("not available"), "{message}");
}

#[cfg(windows)]
#[test]
fn abs_path_gives_a_path_without_the_verbatim_prefix() {
    let dir = scratch("abs");
    let got = shown(&format!("abs_path({})", lit(&dir)));
    assert!(!got.starts_with(r"\\?\"), "{got}");
    assert!(got.chars().nth(1) == Some(':'), "{got}");
}

// ── Smaller ones noted beside the list ──────────────────────────

#[test]
fn gen_str_draws_every_letter() {
    // One draw stepped by a constant gave strings like "hovcjqxel" whose
    // letters after the first followed from it: each letter was the one
    // before plus 7919 mod 26, i.e. plus 15.
    let text = shown("set_seed(3)\ngen_str(40)");
    let letters: Vec<u8> = text.bytes().collect();
    let stepped = letters
        .windows(2)
        .all(|pair| (pair[1] + 26 - pair[0]) % 26 == 15);
    assert!(!stepped, "{text}");
}

#[test]
fn guide_gc_takes_a_dna_value() {
    close(float("guide_gc(dna\"GGCCAATT\")"), 0.5);
}

#[test]
fn sparse_get_outside_the_matrix_is_an_error() {
    assert!(error("sparse_get(sparse_matrix([[1, 2]]), 0, 5)").contains("outside a 1x2"));
    assert!(error("sparse_matrix([[1, 2]], 2)").contains("not two"));
}
