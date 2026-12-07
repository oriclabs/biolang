//! Builtins with two names. Each alias must be the same function as the name
//! the docs teach, or the help that says "Alias of `read_csv`" is a lie.
//! `csv` and `read_csv` had drifted apart (one streamed, the other read URLs
//! and the browser's in-memory files), as had `ncol` and `ncols`.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::aliases::{canonical_name, BUILTIN_ALIASES};
use bl_runtime::Interpreter;
use std::collections::HashMap;

fn shown(code: &str) -> String {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(!parsed.has_errors(), "`{code}` did not parse");
    match Interpreter::new().run(&parsed.program) {
        Ok(Value::Str(text)) => text,
        Ok(value) => format!("{value}"),
        Err(error) => format!("error: {}", error.message),
    }
}

#[test]
fn every_alias_names_a_registered_builtin_with_the_same_arity() {
    let arities: HashMap<String, _> = bl_runtime::builtins::all_builtin_arities()
        .into_iter()
        .collect();
    for (alias, canonical) in BUILTIN_ALIASES {
        assert_ne!(alias, canonical);
        let alias_arity = arities
            .get(*alias)
            .unwrap_or_else(|| panic!("{alias} is not a builtin"));
        let canonical_arity = arities
            .get(*canonical)
            .unwrap_or_else(|| panic!("{canonical} is not a builtin"));
        assert_eq!(alias_arity, canonical_arity, "{alias} and {canonical}");
        // An alias of an alias would make the help point at a second alias.
        assert!(
            canonical_name(canonical).is_none(),
            "{canonical} is itself an alias"
        );
    }
    assert_eq!(canonical_name("typeof"), Some("type"));
    assert_eq!(canonical_name("type"), None);
    assert_eq!(
        canonical_name("seq_len"),
        None,
        "seq_len only takes sequences; it is not len"
    );
}

#[test]
fn each_alias_gives_the_same_answer_as_its_canonical_name() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("t.csv");
    let tsv = dir.path().join("t.tsv");
    std::fs::write(&csv, "gene,count\nTP53,4\nBRCA1,7\n").unwrap();
    std::fs::write(&tsv, "gene\tcount\nTP53\t4\nBRCA1\t7\n").unwrap();
    let csv = csv.to_string_lossy().replace('\\', "/");
    let tsv = tsv.to_string_lossy().replace('\\', "/");

    let cases = [
        ("typeof(dna\"ACGT\")", "type(dna\"ACGT\")"),
        ("to_string(3.5)", "str(3.5)"),
        ("to_table([{a: 1}, {a: 2}])", "table([{a: 1}, {a: 2}])"),
        (
            "ncols(table({a: [1], b: [2]}))",
            "ncol(table({a: [1], b: [2]}))",
        ),
        (
            "ncols(matrix([[1, 2, 3], [4, 5, 6]]))",
            "ncol(matrix([[1, 2, 3], [4, 5, 6]]))",
        ),
        ("inspect([1, 2], |x| x)", "tap([1, 2], |x| x)"),
        (&format!("csv(\"{csv}\")"), &format!("read_csv(\"{csv}\")")),
        (
            &format!("type(csv(\"{csv}\", {{stream: true}}))"),
            &format!("type(read_csv(\"{csv}\", {{stream: true}}))"),
        ),
        (&format!("tsv(\"{tsv}\")"), &format!("read_tsv(\"{tsv}\")")),
    ];
    for (alias, canonical) in cases {
        assert_eq!(shown(alias), shown(canonical), "{alias}  vs  {canonical}");
        assert!(
            !shown(canonical).starts_with("error"),
            "{canonical}: {}",
            shown(canonical)
        );
    }
}
