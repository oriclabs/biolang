//! read_excel against R's readxl.
//!
//! `fixtures/excel/outbreak.xlsx` was written by writexl and read back by
//! readxl 1.6.0 in `make_fixtures.R`; `reference.txt` is what readxl saw.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => value,
        Err(error) => panic!("{code}\n{error}"),
    }
}

fn book() -> String {
    format!(
        "{}/tests/fixtures/excel/outbreak.xlsx",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn column(options: &str, name: &str) -> Vec<Value> {
    match run(&format!(
        "col_values(read_excel(\"{}\"{options}), \"{name}\")",
        book()
    )) {
        Value::List(items) => items.iter().cloned().collect(),
        other => panic!("{name}: not a list: {other}"),
    }
}

fn text(s: &str) -> Value {
    Value::Str(s.into())
}

fn error_of(code: &str) -> String {
    match run(&format!("try {{ {code} }} catch e {{ str(e) }}")) {
        Value::Str(message) => message.to_string(),
        other => panic!("{code}: expected an error, got {other}"),
    }
}

#[test]
fn the_first_sheet_reads_as_readxl_reads_it() {
    assert_eq!(
        run(&format!("colnames(read_excel(\"{}\"))", book())).to_string(),
        "[id, onset, age, sex, ill, note, seen]"
    );
    assert_eq!(
        run(&format!("nrow(read_excel(\"{}\"))", book())),
        Value::Int(8)
    );
    assert_eq!(
        column("", "id"),
        (1..=8).map(Value::Int).collect::<Vec<_>>()
    );
    // A date column with no times is dates; one with times keeps them.
    assert_eq!(
        column("", "onset"),
        [
            text("2025-12-20"),
            text("2025-12-21"),
            Value::Nil,
            text("2025-12-29"),
            text("2026-01-02"),
            text("2025-12-24"),
            text("2025-12-25"),
            text("2026-02-28"),
        ]
    );
    assert_eq!(
        column("", "seen"),
        [
            text("2025-12-20T08:30:00"),
            text("2025-12-21T23:59:59"),
            Value::Nil,
            text("2025-12-29T00:00:00"),
            text("2026-01-02T12:00:00"),
            text("2025-12-24T06:15:30"),
            text("2025-12-25T18:45:00"),
            text("2026-02-28T09:00:00"),
        ]
    );
    assert_eq!(
        column("", "age"),
        [
            Value::Float(34.0),
            Value::Float(4.5),
            Value::Float(71.0),
            Value::Nil,
            Value::Float(15.0),
            Value::Float(0.25),
            Value::Float(88.0),
            Value::Float(42.0),
        ]
    );
    assert_eq!(column("", "sex")[4], Value::Nil);
    assert_eq!(
        column("", "ill"),
        [
            Value::Bool(true),
            Value::Bool(false),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
            Value::Nil,
            Value::Bool(true),
            Value::Bool(false),
        ]
    );
    // Text survives accents, dashes and line breaks; empty text is missing.
    let note = column("", "note");
    assert_eq!(note[1], Value::Nil);
    assert_eq!(note[2], text("café — dîner"));
    assert_eq!(note[3], text("line\nbreak"));
}

#[test]
fn a_sheet_is_chosen_by_name_or_position() {
    for options in [", {sheet: \"labs\"}", ", {sheet: 2}"] {
        assert_eq!(
            column(options, "sample"),
            [text("S1"), text("S2"), text("S3")]
        );
        assert_eq!(
            column(options, "ct"),
            [Value::Float(22.5), Value::Nil, Value::Float(31.25)]
        );
    }
    assert_eq!(
        run(&format!("excel_sheets(\"{}\")", book())).to_string(),
        "[cases, labs]"
    );
}

#[test]
fn rows_can_be_skipped_and_the_header_left_off() {
    let table = format!(
        "read_excel(\"{}\", {{sheet: \"labs\", header: false}})",
        book()
    );
    assert_eq!(
        run(&format!("colnames({table})")).to_string(),
        "[column_1, column_2, column_3]"
    );
    assert_eq!(run(&format!("nrow({table})")), Value::Int(4));
    let skipped = format!("read_excel(\"{}\", {{sheet: \"labs\", skip: 1}})", book());
    assert_eq!(
        run(&format!("colnames({skipped})")).to_string(),
        "[S1, positive, 22.5]"
    );
}

#[test]
fn a_missing_sheet_lists_the_sheets() {
    let message = error_of(&format!("read_excel(\"{}\", {{sheet: \"lab\"}})", book()));
    assert!(
        message.contains("'lab'") && message.contains("cases, labs"),
        "{message}"
    );
    let message = error_of(&format!("read_excel(\"{}\", {{sheet: 3}})", book()));
    assert!(message.contains("2 sheet"), "{message}");
}

#[test]
fn a_file_that_is_not_a_spreadsheet_says_so() {
    let csv = book().replace("excel/outbreak.xlsx", "outbreak/line_list.csv");
    let message = error_of(&format!("read_excel(\"{csv}\")"));
    assert!(message.contains("not a spreadsheet"), "{message}");
}

#[test]
fn an_unknown_option_is_an_error() {
    let message = error_of(&format!("read_excel(\"{}\", {{sheets: \"labs\"}})", book()));
    assert!(
        message.contains("sheets") && message.contains("sheet, skip and header"),
        "{message}"
    );
}
