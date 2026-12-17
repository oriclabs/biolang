//! Engine fixes for 1.10: answers that changed from run to run, Unicode text
//! counted in bytes (and a crash), error labels, edge cases in genome tiling,
//! copy-number and fragment bins, and the variable dictionary lost by table
//! verbs.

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

fn error(code: &str) -> BioLangError {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value} where an error was expected"),
        Err(error) => error,
    }
}

fn keys(code: &str) -> Vec<String> {
    match run(code) {
        Ok(Value::Record(fields)) | Ok(Value::Map(fields)) => fields.keys().cloned().collect(),
        other => panic!("`{code}` gave {other:?}"),
    }
}

// ── 1. The same answer every run ─────────────────────────────────────

#[test]
fn codon_usage_keys_are_sorted() {
    for _ in 0..10 {
        assert_eq!(
            keys(r#"codon_usage(dna"TTTAAAATGAAAGGG")"#),
            ["AAA", "ATG", "GGG", "TTT"]
        );
    }
}

#[test]
fn kmer_index_keys_are_in_first_seen_order() {
    for _ in 0..10 {
        assert_eq!(keys(r#"kmer_index("GTACG", 1)"#), ["G", "T", "A", "C"]);
    }
}

#[test]
fn group_by_keeps_groups_in_first_seen_order() {
    for _ in 0..10 {
        assert_eq!(
            keys(r#"group_by(table({g: ["b", "a", "b", "c"], v: [1, 2, 3, 4]}), "g")"#),
            ["b", "a", "c"]
        );
    }
}

#[test]
fn group_stats_returns_a_table_in_first_seen_group_order() {
    let code = r#"group_by(table({g: ["b", "a", "b", "c"], v: [1, 2, 3, 4]}), "g")
        |> group_stats("v", "sum")"#;
    for _ in 0..10 {
        let Ok(Value::Table(t)) = run(code) else {
            panic!("group_stats did not give a Table")
        };
        assert_eq!(t.columns, ["key", "value"]);
        let rows: Vec<(String, i64)> = t
            .rows
            .iter()
            .map(|r| (r[0].to_string(), r[1].as_int().unwrap()))
            .collect();
        assert_eq!(rows, [("b".into(), 4), ("a".into(), 2), ("c".into(), 4)]);
    }
}

#[test]
fn eulerian_cycle_without_a_start_ignores_isolated_nodes() {
    for _ in 0..20 {
        assert_eq!(
            shown(r#"eulerian_cycle({D: [], C: ["A"], B: ["C"], A: ["B"]})"#),
            "[A, B, C, A]"
        );
    }
}

// ── 2. sign of zero ──────────────────────────────────────────────────

#[test]
fn sign_of_zero_is_zero() {
    assert_eq!(
        shown("[sign(0.0), sign(-0.0), sign(-2.5), sign(3.0)]"),
        "[0.0, 0.0, -1.0, 1.0]"
    );
}

// ── 3. Text counts characters ────────────────────────────────────────

#[test]
fn len_slice_and_index_of_count_characters() {
    assert_eq!(shown(r#"len("naïve")"#), "5");
    assert_eq!(shown(r#"index_of("naïve x", "x")"#), "6");
    // This ended the process: byte 1 lies inside "É".
    assert_eq!(shown(r#"slice("Émile", 0, 1)"#), "É");
    assert_eq!(shown(r#"slice("Émile", 1)"#), "mile");
    assert_eq!(shown(r#"slice("Émile", 3, 99)"#), "le");
    assert_eq!(shown(r#"substr("Émile", 1, 2)"#), "mi");
}

#[test]
fn a_sequence_builtin_given_non_ascii_text_is_an_error_not_a_crash() {
    for code in [r#"kmer_index("ÉaÉb", 2)"#, r#"windows("ÉaÉb", 2)"#] {
        let message = error(code).to_string();
        assert!(message.contains("'É'"), "{code}: {message}");
    }
}

// ── 4. error() is not a TypeError ────────────────────────────────────

#[test]
fn a_raised_error_is_labelled_error() {
    assert_eq!(shown(r#"try_call(|| error("msg")).error"#), "Error: msg");
    assert_eq!(error(r#"error("msg")"#).to_string(), "Error: msg");
}

// ── 5. tile_genome ───────────────────────────────────────────────────

#[test]
fn tile_genome_stops_at_the_tile_that_reaches_the_end() {
    let Ok(Value::Table(t)) = run("tile_genome({chr1: 2500}, 1000, 200)") else {
        panic!("tile_genome did not give a Table")
    };
    let spans: Vec<(i64, i64)> = t
        .rows
        .iter()
        .map(|r| (r[1].as_int().unwrap(), r[2].as_int().unwrap()))
        .collect();
    assert_eq!(spans, [(0, 1000), (800, 1800), (1600, 2500)]);
}

// ── 6. fragment_size_dist ────────────────────────────────────────────

#[test]
fn the_overflow_fragment_bin_has_no_end() {
    let Ok(Value::Table(t)) = run("fragment_size_dist([5, 2000])") else {
        panic!("fragment_size_dist did not give a Table")
    };
    let last = t.rows.last().unwrap();
    assert_eq!(last[0], Value::Int(1000));
    assert_eq!(last[1], Value::Nil);
    assert_eq!(last[2], Value::Int(1));
}

// ── 7. gene strand ───────────────────────────────────────────────────

#[test]
fn a_gene_from_a_symbol_has_no_strand() {
    assert_eq!(shown(r#"gene("TP53").strand"#), "");
    assert!(
        shown(r#"gene("TP53")"#).contains(":."),
        "{}",
        shown(r#"gene("TP53")"#)
    );
}

// ── 8. validate_seq ──────────────────────────────────────────────────

#[test]
fn validate_seq_checks_each_kind_against_its_own_alphabet() {
    assert_eq!(shown(r#"validate_seq(protein"EFILPQ")"#), "true");
    assert_eq!(shown(r#"validate_seq("EFILPQ")"#), "false");
    assert_eq!(shown(r#"validate_seq("ACGTN")"#), "true");
}

// ── 9. allele_specific_cn ────────────────────────────────────────────

#[test]
fn the_major_copy_number_is_never_below_the_minor() {
    let Ok(Value::Table(t)) = run("allele_specific_cn([0.5, 0.5, 0.3], [0.58, 0.0, 1.0])") else {
        panic!("allele_specific_cn did not give a Table")
    };
    for row in t.rows.iter() {
        let (total, major, minor) = (
            row[0].as_int().unwrap(),
            row[1].as_int().unwrap(),
            row[2].as_int().unwrap(),
        );
        assert!(major >= minor, "{row:?}");
        assert_eq!(major + minor, total, "{row:?}");
    }
    assert_eq!(t.rows[0][1], Value::Int(2));
    assert_eq!(t.rows[0][2], Value::Int(1));
}

// ── 10. assert with a message ────────────────────────────────────────

#[test]
fn an_assert_with_a_message_gets_no_hint_to_add_one() {
    let with =
        error(r#"assert 3 > 10, "too small""#).format_with_source(r#"assert 3 > 10, "too small""#);
    assert!(!with.contains("add a message"), "{with}");
    let without = error("assert 3 > 10").format_with_source("assert 3 > 10");
    assert!(without.contains("add a message"), "{without}");
}

// ── 11. The variable dictionary survives table verbs ─────────────────

#[test]
fn variable_labels_survive_table_verbs() {
    let base = r#"let t = table({id: [1, 2, 3], s: [1, 9, 4]}) |> set_var_label({s: "Smoker"})
"#;
    for verb in [
        "filter(t, |r| r.id > 1)",
        "t |> filter(|r| r.id > 1)",
        "t |> mutate(\"z\", |r| r.id * 2)",
        "t |> head(2)",
        "t |> tail(2)",
        "t |> slice(0, 2)",
        "t |> distinct()",
        "t |> sort_by(|r| r.s)",
        "t |> sort_by(|a, b| a.s - b.s)",
        "t |> arrange(\"s\")",
        "t |> select(\"id\", \"s\")",
        "t |> filter_by(\"id\", \">\", 1)",
    ] {
        let code = format!("{base}col_meta({verb}, \"s\").label");
        assert_eq!(shown(&code), "Smoker", "{verb}");
    }
    let renamed = format!("{base}col_meta(t |> rename(\"s\", \"smoke\"), \"smoke\").label");
    assert_eq!(shown(&renamed), "Smoker");
}

#[test]
fn mutate_drops_the_label_of_a_column_it_replaces() {
    let code = r#"let t = table({id: [1, 2], s: [1, 9]}) |> set_var_label({s: "Smoker", id: "ID"})
let m = t |> mutate("s", |r| r.s * 10)
[col_meta(m, "s").label, col_meta(m, "id").label]"#;
    assert_eq!(shown(code), "[nil, ID]");
}

// ── 12. The dataset label is shown ───────────────────────────────────

#[test]
fn the_dataset_label_is_shown_with_the_table_and_its_codebook() {
    let base = r#"let t = table({id: [1, 2]}) |> set_dataset_label("Study A")
"#;
    for code in ["t", "codebook(t)"] {
        let text = shown(&format!("{base}{code}"));
        assert!(text.contains("Study A"), "{code}: {text}");
    }
    let glimpse = shown(&format!("{base}glimpse(t)"));
    assert!(glimpse.contains("Dataset: Study A"), "{glimpse}");
}

// ── 13. describe ─────────────────────────────────────────────────────

#[test]
fn describe_lists_only_numeric_columns() {
    let Ok(Value::Table(t)) =
        run(r#"describe(table({id: [1, 2], name: ["a", "b"], x: [0.5, 1.5]}))"#)
    else {
        panic!("describe did not give a Table")
    };
    let columns: Vec<String> = t.rows.iter().map(|r| r[0].to_string()).collect();
    assert_eq!(columns, ["id", "x"]);
}

#[test]
fn describe_keeps_a_numeric_column_whose_values_are_all_missing_codes() {
    let Ok(Value::Table(t)) =
        run(r#"table({x: [99, 99]}) |> set_missing("x", [99]) |> describe()"#)
    else {
        panic!("describe did not give a Table")
    };
    assert_eq!(t.rows.len(), 1);
    let row = &t.rows[0];
    assert_eq!(row[0], Value::Str("x".into()));
    assert_eq!(row[1], Value::Str("int".into()));
    assert_eq!(row[3], Value::Int(2), "null_count");
    assert_eq!(row[4], Value::Nil, "mean");
}

// ── 14. Small floats in a table ──────────────────────────────────────

#[test]
fn a_tiny_p_value_shows_in_scientific_notation() {
    let text = shown("table({p: [0.000000041, 0.5]})");
    assert!(text.contains("4.1e-8"), "{text}");
}
