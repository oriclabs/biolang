//! Faults found by running every package against small worked inputs.
//!
//! Each of these returned a wrong number, an invented one, or crashed, and
//! nothing had called the builtin with an input whose answer was known.

use bl_core::value::Value;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code).tokenize().map_err(|e| e.message)?;
    let parsed = bl_parser::Parser::new(tokens).parse().map_err(|e| e.message)?;
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.message)
}

fn number(code: &str) -> f64 {
    match run(code).unwrap() {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn text(code: &str) -> String {
    match run(code).unwrap() {
        Value::Str(value) => value,
        other => panic!("expected text, got {other:?}"),
    }
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

// R: nnls::nnls(A, b)$x, divided by its sum. The third column is held at 0.
const NNLS: &str = "let a = table({A: [10.0, 0.0, 5.0, 2.0, 7.0], B: [0.0, 8.0, 5.0, 3.0, 1.0], C: [4.0, 4.0, 6.0, 2.0, 5.0]})\n";

#[test]
fn nnls_matches_r_and_does_not_depend_on_the_units() {
    let expected = [0.23338005743, 0.76661994257, 0.0];
    for (i, want) in expected.iter().enumerate() {
        let got = number(&format!("{NNLS}nnls([3.1, 5.9, 4.2, 2.6, 1.0], a)[{i}]"));
        assert!(close(got, *want, 1e-8), "fraction {i}: {got} vs {want}");
    }
    // The same mixture in units a thousand times larger, and a thousand
    // times smaller: the fractions cannot change.
    for scale in ["1000.0", "0.001"] {
        let code = format!(
            "let a = table({{A: [10.0, 0.0, 5.0] |> map(|v| v * {scale}), B: [0.0, 8.0, 5.0] |> map(|v| v * {scale})}})\nnnls([2.5, 6.0, 5.0] |> map(|v| v * {scale}), a)[0]"
        );
        assert!(close(number(&code), 0.25, 1e-8), "scale {scale}: {}", number(&code));
    }
}

#[test]
fn estimate_purity_refuses_a_cell_type_that_is_not_there() {
    let labelled = "estimate_purity(table({cell_type: [\"T\", \"B\"], s1: [0.6, 0.4]}), \"Tumor\")";
    assert!(run(labelled).unwrap_err().contains("Tumor"));
    let unlabelled = "estimate_purity(table({s1: [0.6, 0.4]}), \"Tumor\")";
    assert!(run(unlabelled).unwrap_err().contains("Tumor"));
}

#[test]
fn marker_score_is_the_mean_expression_of_the_marker_genes() {
    let code = "let bulk = table({gene: [\"CD8A\", \"CD19\", \"CD3E\", \"X\"], s1: [5.0, 1.0, 7.0, 2.0], s2: [1.0, 7.0, 3.0, 2.0]})\nlet m = marker_score(bulk, {T: [\"CD8A\", \"CD3E\"], B: [\"CD19\"]})\n";
    assert_eq!(text(&format!("{code}m[0].cell_type")), "B");
    assert!(close(number(&format!("{code}m[0].s2")), 7.0, 1e-12));
    assert!(close(number(&format!("{code}m[1].s1")), 6.0, 1e-12));
    assert!(close(number(&format!("{code}m[1].s2")), 2.0, 1e-12));
    let unknown = "marker_score(table({gene: [\"A\"], s1: [1.0]}), {T: [\"nope\"]})";
    assert!(run(unknown).unwrap_err().contains("nope"));
}

#[test]
fn reference_classify_breaks_a_tied_vote_the_same_way_every_time() {
    let code = "reference_classify([[1.0], [1.0]], [[1.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]], [\"A\", \"A\", \"B\", \"B\"])[0].label";
    for _ in 0..12 {
        assert_eq!(text(code), "A");
    }
}

#[test]
fn pathway_enrichment_ignores_hits_the_database_does_not_know() {
    let code = "let db = table({pathway: [\"p\", \"p\", \"p\", \"q\", \"q\", \"q\", \"q\", \"r\", \"r\", \"r\"], metabolite: [\"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\", \"h\", \"i\", \"j\"]})\nlet known = pathway_enrichment([\"a\", \"b\"], db)\nlet padded = pathway_enrichment([\"a\", \"b\", \"z1\", \"z2\", \"z3\", \"z4\", \"z5\", \"z6\", \"z7\", \"z8\"], db)\n";
    let known = number(&format!("{code}known[0].p_value"));
    let padded = number(&format!("{code}padded[0].p_value"));
    assert!(close(known, padded, 1e-12), "{known} vs {padded}");
}

#[test]
fn newick_branch_lengths_may_carry_a_signed_exponent() {
    let got = number("patristic_distance(nw_parse(\"(A:1e-2,B:2.5E+1);\"), \"A\", \"B\")");
    assert!(close(got, 25.01, 1e-9), "{got}");
}

#[test]
fn upgma_writes_a_tree_whose_root_has_two_children() {
    let tree = text("upgma([\"A\", \"B\", \"C\"], table({A: [0.0, 2.0, 6.0], B: [2.0, 0.0, 6.0], C: [6.0, 6.0, 0.0]}))");
    assert!(tree.starts_with("((A:") && tree.ends_with("C:3.000000);"), "{tree}");
    assert_eq!(tree.matches('(').count(), 2, "{tree}");
}

#[test]
fn a_missing_p_value_is_neither_a_lead_snp_nor_the_top_of_the_plot() {
    let stats = "let s = parse_sumstats(\"CHR BP SNP P\\n1 100 rsA 1e-10\\n1 5000000 rsB NA\\n3 77 rsC 0.2\\n\")\n";
    assert_eq!(number(&format!("{stats}nrow(clump(s))")), 1.0);
    assert_eq!(number(&format!("{stats}nrow(manhattan_data(s))")), 2.0);
    assert!(number(&format!("{stats}max(col(manhattan_data(s), \"neg_log10_p\"))")) < 11.0);
    assert_eq!(number("nrow(qq_data([0.5, nil, 0.01]))"), 2.0);
}

#[test]
fn quantile_normalize_gives_tied_values_the_same_result() {
    let code = "let m = quantile_normalize([[5.0, 4.0, 3.0], [2.0, 1.0, 4.0], [3.0, 4.0, 6.0], [4.0, 2.0, 8.0]])\n";
    let first = number(&format!("{code}m[0][1]"));
    let second = number(&format!("{code}m[2][1]"));
    assert!(close(first, second, 1e-12), "{first} vs {second}");
    assert!(close(first, 31.0 / 6.0, 1e-9), "{first}");
    assert!(close(number(&format!("{code}m[1][0]")), 2.0, 1e-9));
}
