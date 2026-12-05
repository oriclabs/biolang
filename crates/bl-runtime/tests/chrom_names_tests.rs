//! The warning about `chr1` against `1` tells the user to call strip_chr() or
//! add_chr(); those have to work on the tables the warning is about.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn shown(code: &str) -> String {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    match Interpreter::new().run(&parsed.program) {
        Ok(value) => format!("{value}"),
        Err(error) => panic!("`{code}` failed: {error}"),
    }
}

const BED: &str =
    "let t = table({chrom: [\"chr1\", \"2\", \"chrM\"], start: [0, 5, 9], end: [10, 9, 12]})\n";
const GFF: &str = "let g = table({seqid: [\"1\", \"chrX\"], start: [1, 5], end: [10, 9]})\n";

#[test]
fn strip_chr_and_add_chr_rename_a_tables_chromosomes() {
    assert_eq!(
        shown(&format!("{BED}strip_chr(t) |> col(\"chrom\")")),
        "[1, 2, M]"
    );
    assert_eq!(
        shown(&format!("{BED}add_chr(t) |> col(\"chrom\")")),
        "[chr1, chr2, chrM]"
    );
    assert_eq!(
        shown(&format!("{GFF}g |> add_chr() |> col(\"seqid\")")),
        "[chr1, chrX]"
    );
    // Everything else is untouched, and so is the table that was passed.
    assert_eq!(
        shown(&format!(
            "{BED}let u = strip_chr(t)\n[col(u, \"start\"), col(t, \"chrom\"), ncol(u)]"
        )),
        "[[0, 5, 9], [chr1, 2, chrM], 3]"
    );
}

#[test]
fn a_table_without_a_chromosome_column_is_an_error_not_a_silent_copy() {
    let tokens = Lexer::new("strip_chr(table({a: [1]}))").tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    let error = Interpreter::new()
        .run(&parsed.program)
        .unwrap_err()
        .to_string();
    assert!(error.contains("chrom"), "{error}");
    let _ = Value::Nil;
}
