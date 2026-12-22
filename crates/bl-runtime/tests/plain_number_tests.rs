//! Arguments and columns as other tools write them: a chromosome or a gene
//! that is a number, a position with a decimal point, and counts far larger or
//! smaller than usual. Each gives the same answer as its usual form, or an
//! error that says what is wrong.
#![cfg(feature = "native")]

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, String> {
    let tokens = Lexer::new(code).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    Interpreter::new()
        .run(&program.program)
        .map_err(|e| e.into_info().message)
}

fn shown(code: &str) -> String {
    format!("{}", run(code).unwrap_or_else(|e| panic!("{code}: {e}")))
}

fn number(code: &str) -> f64 {
    match run(code) {
        Ok(Value::Float(f)) => f,
        Ok(Value::Int(n)) => n as f64,
        other => panic!("{code}: {other:?}"),
    }
}

fn close(code: &str, expected: f64) {
    let got = number(code);
    assert!(
        (got - expected).abs() <= 1e-9 * expected.abs(),
        "{code} gave {got}, expected {expected}"
    );
}

fn refused(code: &str, part: &str) {
    match run(code) {
        Err(message) => assert!(message.contains(part), "{code}: {message}"),
        Ok(value) => panic!("{code} gave {value}"),
    }
}

/// Two tables of intervals and one of genes, with chromosomes 1 and 2 and the
/// positions written as given.
fn tables(chromosome: impl Fn(u8) -> String, decimals: &str) -> String {
    let (one, two) = (chromosome(1), chromosome(2));
    let d = decimals;
    format!(
        r#"let a = table([{{chrom: {one}, start: 100{d}, end: 200{d}}}, {{chrom: {one}, start: 150{d}, end: 260{d}}}, {{chrom: {two}, start: 10{d}, end: 90{d}}}])
let b = table([{{chrom: {one}, start: 120{d}, end: 180{d}}}, {{chrom: {two}, start: 500{d}, end: 570{d}}}])
let genes = table([{{gene_id: {one}, gene_name: {one}, chrom: {one}, start: 90{d}, end: 300{d}, strand: "+", feature: "gene"}}, {{gene_id: {two}, gene_name: {two}, chrom: {two}, start: 40{d}, end: 99{d}, strand: "-", feature: "gene"}}])
"#
    )
}

/// `data.frame(chrom = "chr1", start = 100, end = 200)` in R holds 100.0 and
/// 200.0, and `read_csv` reads chromosomes 1 and 2 as numbers. Both gave an
/// empty table from the interval functions, without a word.
#[test]
fn intervals_may_have_numbers_for_names_and_decimals_for_positions() {
    let text = |n: u8| format!("\"{n}\"");
    let bare = |n: u8| n.to_string();
    let usual = tables(text, "");
    let both = tables(|n| format!("{n}.0"), ".0");
    for other in [tables(bare, ""), tables(text, ".0"), both] {
        for (call, rows) in [
            ("merge_intervals(a)", 2),
            ("intersect(a, b)", 2),
            ("subtract(a, b)", 1),
            ("closest(a, b)", 3),
            ("flank(a, 5)", 6),
            ("bed_intersect(a, b)", 2),
            ("merge_peaks(a)", 2),
            ("gene_bodies(genes)", 2),
            (
                "annotate_peaks(a, genes) |> filter(|r| r.nearest_gene_id != nil)",
                3,
            ),
        ] {
            let run = |setup: &str| shown(&format!("{setup}nrow({call})"));
            assert_eq!(run(&usual), rows.to_string(), "{call}");
            assert_eq!(run(&other), rows.to_string(), "{call} with {other}");
        }
        for call in [
            "merge_intervals(a) |> map(|r| f\"{r.chrom}:{r.start}-{r.end}\") |> join(\" \")",
            "add_chr(a) |> map(|r| r.chrom) |> join(\" \")",
            "to_interval(a) |> map(|iv| str(iv)) |> join(\" \")",
            "nrow(query_overlaps(interval_tree(a), \"1\", 160, 170))",
        ] {
            let run = |setup: &str| shown(&format!("{setup}{call}"));
            assert_eq!(run(&other), run(&usual), "{call}");
        }
    }
}

#[test]
fn a_row_that_is_not_an_interval_is_named() {
    let table = r#"table([{chrom: "1", start: 1, end: 5}, {chrom: "1", start: 2.5, end: 9}])"#;
    for call in ["merge_intervals", "interval_tree"] {
        refused(&format!("{call}({table})"), "row 2 is not an interval");
    }
}

/// Entrez genes are numbers. They all became the gene ".", with one length.
#[test]
fn genes_may_be_numbers() {
    for id in ["\"{}\"", "{}", "{}.0"] {
        let gene = |n: u32| id.replace("{}", &n.to_string());
        let setup = format!(
            r#"let counts = table([{{gene: {a}, count: 10}}, {{gene: {b}, count: 10}}])
let lengths = table([{{gene: {b}, length: 3000}}, {{gene: {a}, length: 1000}}])
let ranked = table([{{gene: {a}, score: 3.0}}, {{gene: {b}, score: 1.0}}, {{gene: {c}, score: -2.0}}])
let sets = {{one: [{a}, {b}], two: [{c}]}}
"#,
            a = gene(7157),
            b = gene(672),
            c = gene(675)
        );
        let run = |call: &str| shown(&format!("{setup}{call}"));
        assert_eq!(
            run(r#"tpm(counts, lengths) |> map(|r| f"{r.gene} {round(r.tpm)}") |> join(" ")"#),
            "7157 750000 672 250000"
        );
        assert_eq!(
            run(r#"cpm(counts) |> map(|r| f"{r.gene} {round(r.cpm)}") |> join(" ")"#),
            "7157 500000 672 500000"
        );
        assert_eq!(
            run(&format!(
                "ora([{}], sets, 100) |> filter(|r| r.overlap > 0) |> len()",
                gene(7157)
            )),
            "1"
        );
        assert_eq!(
            run("gsea(ranked, sets) |> filter(|r| r.term == \"one\") |> map(|r| r.leading_edge) |> join(\" \")"),
            "7157,672"
        );
        assert_eq!(run(&format!("strip_chr({}) == \"7\"", gene(7))), "true");
    }
}

/// A gene without a length was taken to be 1,000 bases long, which changes the
/// TPM of every other gene as well.
#[test]
fn a_gene_without_a_length_is_an_error() {
    let tables = r#"let counts = table({gene: ["a", "b"], count: [10, 20]})
let lengths = table({gene: ["a"], length: [1000]})
"#;
    for call in ["tpm(counts, lengths)", "fpkm(counts, lengths, 1000)"] {
        refused(
            &format!("{tables}{call}"),
            "1 of 2 genes have no length, such as b",
        );
    }
}

/// A column of numeric gene ids was counted as one more sample.
#[test]
fn a_column_of_numeric_gene_ids_is_not_a_sample() {
    let table = |id: &str| {
        format!(
            "table([{{gene_id: {id}101{id}, s1: 10, s2: 22}}, {{gene_id: {id}102{id}, s1: 30, s2: 3}}, {{gene_id: {id}103{id}, s1: 4, s2: 5}}])"
        )
    };
    for call in [
        "size_factors(T)",
        "nrow(filter_low_counts(T, 10, 2))",
        "normalize_samples(T) |> select(\"s1\", \"s2\")",
    ] {
        let run = |id: &str| shown(&call.replace('T', &table(id)));
        assert_eq!(run(""), run("\""), "{call}");
    }
}

/// Expected values from R 4.5.2.
#[test]
fn large_counts_have_the_probability_r_gives() {
    // C(n, k) alone is past the largest Float here; these were inf or NaN.
    close("dbinom(500, 2000, 0.25)", 0.02059757143332068);
    close("pbinom(500, 2000, 0.25)", 0.5120143601681713);
    close("pbinom(1030, 100000, 0.01)", 0.833902484646911);
    close("ppois(1000, 1000.0)", 0.508409367168506);
    close("ppois(1000000, 1000000.0)", 0.5002659614862837);
    close("phyper(500, 1000, 9000, 5000)", 0.5132947149806469);
    close("dbinom(3, 10, 0.5)", 0.1171875);
    assert_eq!(number("dbinom(1030, 2000, 0.000001)"), 0.0);
    assert_eq!(number("pbinom(12, 10, 0.5)"), 1.0);
    for below_zero in [
        "dbinom(-1, 10, 0.5)",
        "pbinom(-1, 10, 0.5)",
        "dpois(-1, 2.0)",
        "ppois(-1, 2.0)",
    ] {
        assert_eq!(number(below_zero), 0.0, "{below_zero}");
    }
    assert_eq!(number("qbinom(1, 400, 0.25)"), 400.0);
    assert_eq!(number("qbinom(0.999999999, 100000, 0.01)"), 1194.0);
    assert_eq!(number("qpois(0.5, 1000000.0)"), 1_000_000.0);
    refused("dbinom(5, 10, 1.5)", "prob must lie between 0 and 1");
    refused("pbinom(5, -10, 0.5)", "must not be negative");
}

/// Each of these went through every count up to the one given, so the call
/// never came back.
#[test]
fn huge_counts_come_back() {
    let huge = i64::MAX;
    assert_eq!(number(&format!("ppois({huge}, 3.0)")), 1.0);
    assert_eq!(number(&format!("pbinom({huge}, {huge}, 0.5)")), 1.0);
    assert_eq!(number(&format!("factorial({huge})")), f64::INFINITY);
    close("factorial(170)", 7.257415615308882e306);
    close(&format!("choose({huge}, 3)"), 1.3077295282055584e56);
    refused(
        &format!("phyper({huge}, {huge}, {huge}, {huge})"),
        "too large",
    );
    refused(
        &format!("fisher_exact({huge}, {huge}, {huge}, {huge})"),
        "too large",
    );
    let one = shown("set_seed(1)\nrbinom(1, 4000000000, 0.5)[0] > 1999000000");
    assert_eq!(one, "true");
}

/// Read counts of an allele on the two strands. The test tried every table
/// with a sum for each, so this took minutes. R 4.5.2: fisher.test().
#[test]
fn fisher_exact_takes_read_counts() {
    close(
        "fisher_exact(100500, 100000, 100000, 101000).p_value",
        0.018072851539733963,
    );
    // Tables as unlikely as the observed one count, whatever the rounding.
    close("fisher_exact(3, 1, 1, 3).p_value", 0.48571428571428577);
    refused("fisher_exact(2.5, 1, 1, 3)", "whole number");
    refused("fisher_exact(-2, 1, 1, 3)", "must not be negative");
}

#[test]
fn a_number_of_values_that_cannot_be_is_refused() {
    for call in [
        "rnorm(-1)",
        "rbinom(-1, 5, 0.5)",
        "rpois(-1, 2.0)",
        "gen_str(-1)",
    ] {
        refused(call, "must not be negative");
    }
    let huge = i64::MAX;
    for call in [
        "rnorm(N)",
        "runif(N)",
        "gen_str(N)",
        "kfold(N, 5)",
        "hist([1.0, 2.0], N)",
    ] {
        refused(
            &call.replace('N', &huge.to_string()),
            "more than the memory left",
        );
    }
}

#[test]
fn rows_of_different_lengths_are_named() {
    for call in [
        "quantile_normalize",
        "quantile_norm",
        "impute_minvalue",
        "leiden",
    ] {
        refused(
            &format!("{call}([[1, 2], [3]])"),
            "row 2 has 1 values and row 1 has 2",
        );
    }
    refused("batch_correct([[1, 2], [3]], [1, 2])", "row 2 has 1 values");
    refused("leiden([[1, 2, 3], [3, 4, 5]])", "square");
}

#[test]
fn nothing_to_draw_is_an_error_or_an_empty_plot() {
    refused("density([])", "at least one number");
    refused("violin([])", "at least one number");
    refused("grouped_bar_plot([], [])", "at least one value");
    run("bar_chart(table([]))").unwrap();
}

#[test]
fn letters_of_several_bytes_are_text_like_any_other() {
    assert_eq!(shown("normalize_chrom(\"é日本\")"), "chré日本");
    refused("six_frame_translate(\"é日本\")", "is not a sequence letter");
}

/// k = 300 was cut to a byte, 44, and the k-mers of 32 bases were turned round
/// for the other strand without being complemented.
#[test]
fn k_mers_are_as_long_as_asked() {
    for k in ["0", "-1", "33", "300", "5000000000"] {
        for call in ["kmer_encode", "kmer_count", "kmer_distinct"] {
            refused(
                &format!("{call}(dna(\"ACGTACGTAC\" * 40), {k})"),
                "k must be between 1 and 32",
            );
        }
        refused(
            &format!("minimizers(dna(\"ACGTACGTAC\" * 40), {k}, 5)"),
            "k must be between 1 and 32",
        );
    }
    refused(
        "minimizers(dna(\"ACGTACGTAC\"), 3, 0)",
        "w must be at least 1",
    );
    refused("kmers(dna(\"ACGT\"), 0)", "k must be at least 1");
    let strands = r#"let s = "ACGTTGCAACGGATCCATTAGCAGTTTACGCC"
kmer_distinct([dna(s), reverse_complement(dna(s))], 32)"#;
    assert_eq!(shown(strands), "1");
}

/// These came out in a new order each time.
#[test]
fn the_same_data_gives_the_same_rows() {
    let cells = "[[1.0, 0.0], [2.0, 0.0], [3.0, 0.1], [4.0, 0.0], [5.0, 0.2], [6.0, 0.0]]";
    for call in [
        format!("str(snn_graph({cells}, 4))"),
        format!("str(wnn_graph({cells}, {cells}, 3))"),
        "str(diff_table(table([{k: \"a\", v: 1}, {k: \"b\", v: 1}, {k: \"c\", v: 1}, {k: \"d\", v: 1}]), table([{k: \"a\", v: 2}, {k: \"b\", v: 2}, {k: \"c\", v: 2}, {k: \"d\", v: 2}]), \"k\"))".to_string(),
    ] {
        let first = shown(&call);
        for _ in 0..5 {
            assert_eq!(shown(&call), first, "{call}");
        }
    }
}
