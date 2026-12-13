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
        .map_err(|e| e.message)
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
