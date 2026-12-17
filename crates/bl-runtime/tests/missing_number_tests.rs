//! NaN, which is how numpy and pandas mark a missing number, and orders that
//! contradict themselves. A list of more than twenty values with NaN in it
//! stopped the whole process in sort(), quantile() and the rank tests.
#![cfg(feature = "native")]

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, String> {
    let setup = r#"let nan = sqrt(-1.0)
let xs = range(0, 200) |> map(|i| if i % 7 == 3 then nan else (i * 37 % 101) * 1.0)
let ok = range(0, 200) |> map(|i| (i * 29 % 97) * 1.0)
let mixed = range(0, 200) |> map(|i| if i % 3 == 0 then nil else if i % 3 == 1 then f"t{i}" else i)
"#;
    let tokens = Lexer::new(&format!("{setup}{code}"))
        .tokenize()
        .map_err(|e| e.to_string())?;
    let program = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    Interpreter::new()
        .run(&program.program)
        .map_err(|e| e.into_info().message)
}

fn shown(code: &str) -> String {
    format!("{}", run(code).unwrap_or_else(|e| panic!("{code}: {e}")))
}

#[test]
fn nan_sorts_last() {
    // 29 of the 200 values are NaN.
    for call in [
        "sort(xs)",
        "sort_by(xs, |x| x)",
        "arrange(table({x: xs}), \"x\").x",
    ] {
        let count = |from, to| {
            shown(&format!(
                "let s = {call}\nrange({from}, {to}) |> filter(|i| str(s[i]) == \"NaN\") |> len()"
            ))
        };
        assert_eq!(count(0, 171), "0", "{call}");
        assert_eq!(count(171, 200), "29", "{call}");
        assert_eq!(
            shown(&format!(
                "let s = {call}\nrange(1, 171) |> filter(|i| s[i - 1] > s[i]) |> len()"
            )),
            "0",
            "{call}"
        );
    }
    assert_eq!(
        shown("let s = arrange(table({x: xs}), \"-x\").x\nf\"{s[0]} {s[170]} {s[171]}\""),
        "100.0 0.0 NaN"
    );
}

#[test]
fn a_statistic_of_nan_is_nan() {
    for call in [
        "median(xs)",
        "quantile(xs, 0.25)",
        "mean(xs)",
        "summary(xs).median",
    ] {
        assert_eq!(shown(call), "NaN", "{call}");
    }
}

#[test]
fn rank_tests_say_which_value_is_missing() {
    for call in [
        "wilcoxon(xs, ok)",
        "wilcoxon_paired(xs, ok)",
        "spearman(xs, ok)",
        "kendall(xs, ok)",
        "ks_test(xs, ok)",
        "cor_test(xs, ok)",
        "bootstrap(xs, \"median\", 50)",
        "permutation_test(xs, ok, \"mean_diff\")",
        "kaplan_meier(xs, ok |> map(|x| 1))",
    ] {
        match run(call) {
            Err(message) => assert!(message.contains("value 4 is NaN"), "{call}: {message}"),
            Ok(value) => panic!("{call} gave {value}"),
        }
    }
}

/// R: p.adjust(c(0.01, NaN, 0.03, 0.2), "BH") is 0.030 NaN 0.045 0.200.
#[test]
fn p_adjust_passes_over_nan() {
    for (method, expected) in [
        ("BH", "[0.03, NaN, 0.045, 0.2]"),
        ("bonferroni", "[0.03, NaN, 0.09, 0.6]"),
        ("holm", "[0.03, NaN, 0.06, 0.2]"),
        ("hochberg", "[0.03, NaN, 0.06, 0.2]"),
    ] {
        assert_eq!(
            shown(&format!(
                "str(p_adjust([0.01, nan, 0.03, 0.2], \"{method}\") |> map(|p| if p > 0.0 then round(p, 6) else p))"
            )),
            expected,
            "{method}"
        );
    }
}

#[test]
fn an_order_that_contradicts_itself_is_not_a_crash() {
    for call in [
        "sort(ok, |a, b| -1)",
        "sort(ok, |a, b| 1)",
        "sort(ok, |a, b| if a > b then 1 else 1)",
        "sort_by(ok, |a, b| random() - 0.5)",
        "sort_by(mixed, |x| x)",
        "arrange(table({x: mixed}), \"x\").x",
        "arrange(table({x: mixed}), \"-x\").x",
    ] {
        assert_eq!(shown(&format!("len({call})")), "200", "{call}");
    }
    assert_eq!(shown("str(sort([3, 1, 2], |a, b| b - a))"), "[3, 2, 1]");
    let error = run("sort(mixed)").unwrap_err();
    assert!(
        error.contains("cannot compare values for sorting"),
        "{error}"
    );
    assert_eq!(shown("str(sort([3, 1.5, 2]))"), "[1.5, 2, 3]");
}

#[test]
fn a_missing_length_or_ratio_is_not_a_number() {
    let error =
        run("tpm_matrix(table({gene: [\"a\", \"b\"], s1: [10, 20]}), [1000, nil])").unwrap_err();
    assert!(error.contains("gene 2 has no length"), "{error}");
    assert_eq!(
        shown("str(cn_call(table({mean_ratio: [0.0, nil, 1.0]}), 2).copy_number)"),
        "[2, nil, 4]"
    );
}

#[test]
fn a_missing_value_is_not_a_zero() {
    let counts = r#"table([{gene: "a", s1: 10, s2: 22}, {gene: "b", s1: 30, s2: nil}, {gene: "c", s1: 8, s2: 13}])"#;
    let square = r#"table([{a: 0.0, b: 2.0}, {a: nil, b: 0.0}])"#;
    for call in [
        format!("size_factors({counts})"),
        format!("tpm_matrix({counts}, [1000, 2000, 500])"),
        format!("sample_correlation({counts})"),
        format!("beta_diversity({counts})"),
        format!("ice_normalize({square})"),
        format!("distance_decay({square})"),
        format!("upgma([\"a\", \"b\"], {square})"),
        "umap([[1.0, 2.0], [nil, 3.0], [2.0, 5.0]], 2)".to_string(),
        "neighbor_joining([[0.0, 2.0, 3.0], [2.0, 0.0, nil], [3.0, 4.0, 0.0]])".to_string(),
        "relative_abundance([1, nil, 3])".to_string(),
        "relative_abundance([1.0, nan, 3.0])".to_string(),
        "tss_enrichment([1.0, nil, 3.0], 1)".to_string(),
        "bliss_synergy(50, nil, 20)".to_string(),
        "bliss_synergy(50, \"60\", 20)".to_string(),
        "upgma([\"a\", \"b\", \"c\"], table([{a: 0.0, b: 2.0}, {a: 2.0, b: 0.0}]))".to_string(),
    ] {
        let name = call.split('(').next().unwrap();
        let error = run(&call).expect_err(&call);
        assert!(error.starts_with(name), "{call}: {error}");
    }
}

#[test]
fn a_missing_value_has_no_rank() {
    let drugs =
        r#"table([{drug: "a", ic50: nil}, {drug: "b", ic50: 5.0}, {drug: "c", ic50: 0.1}])"#;
    assert_eq!(
        shown(&format!("rank_col({drugs}, \"ic50\").ic50_rank")),
        "[nil, 2.0, 1.0]"
    );
    assert_eq!(shown(&format!("drug_rank({drugs}).drug")), "[c, b, a]");
    assert_eq!(shown(&format!("drug_rank({drugs}).rank")), "[1, 2, nil]");
}

#[test]
fn a_count_is_not_negative() {
    for call in [
        "head([1, 2, 3], -1)",
        "tail([1, 2, 3], -1)",
        "take([1, 2, 3], -1)",
        "drop([1, 2, 3], -1)",
        "chunk([1, 2, 3], -1)",
        "stream_take(to_stream([1, 2]), -1)",
        "find_orfs(dna\"ATGAAATTTTAA\", -5)",
        "kmeans([[1.0], [2.0]], -1)",
    ] {
        let error = run(call).expect_err(call);
        assert!(
            error.contains("must not be negative, got -"),
            "{call}: {error}"
        );
    }
    // R writes every plain number as a decimal.
    assert_eq!(shown("take([1, 2, 3], 2.0)"), "[1, 2]");
    assert_eq!(shown("stream_take(to_stream([1, 2, 3]), 2.0)"), "[1, 2]");
    assert!(run("take([1, 2, 3], 1.5)").is_err());
}

#[test]
fn a_branch_length_is_a_number() {
    let error = run(r#"nw_parse("(a:0.1x,b:2);")"#).unwrap_err();
    assert!(error.contains("'0.1x' is not a number"), "{error}");
    assert_eq!(
        shown(r#"nw_parse("(a:1e-3,b:2[&&NHX:S=x],c);").branch_length"#),
        "[0.0, 0.001, 2.0, 0.0]"
    );
}
