//! `load_ppi` reads the STRING links format, whose first line is a header.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
    let parsed = bl_parser::Parser::new(tokens).parse().unwrap();
    bl_runtime::Interpreter::new().run(&parsed.program).unwrap()
}

#[test]
fn the_header_row_is_not_an_edge() {
    let text = "protein1 protein2 combined_score\\n9606.A 9606.B 900\\n9606.B 9606.C 800\\n9606.X 9606.Y 300";
    let table = run(&format!("load_ppi(\"{text}\")"));
    let Value::Table(table) = table else {
        panic!("expected a table")
    };
    // Two edges pass the default score of 400; the header is not a third.
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0][0], Value::Str("9606.A".into()));
}

#[test]
fn a_file_with_no_score_column_keeps_every_edge() {
    let Value::Table(table) = run("load_ppi(\"A B\\nB C\")") else {
        panic!("expected a table")
    };
    assert_eq!(table.rows.len(), 2);
}
