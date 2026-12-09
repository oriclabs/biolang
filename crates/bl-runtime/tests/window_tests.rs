//! Window functions on tables, whole and per group, held to R.
//!
//! Expected values come from base R 4.6.1 on the same data:
//! `ave(v, p, FUN = cumsum)` and friends for the grouped forms,
//! `rank(x, ties.method = "min", na.last = "keep")` for rank (dplyr's
//! `min_rank`), and `stats::filter(x, rep(1/k, k), sides = 1)` for the
//! right-aligned rolling mean.

use bl_core::value::Value;

const DATA: &str = r#"let t = table([
  {p: "a", v: 5,   w: 1.5},
  {p: "b", v: 10,  w: 2.0},
  {p: "a", v: nil, w: 4.0},
  {p: "a", v: 3,   w: 2.5},
  {p: "b", v: 10,  w: 3.0},
  {p: "c", v: 7,   w: 1.0},
  {p: "a", v: 3,   w: 6.0},
  {p: "b", v: 20,  w: 5.0}
])
"#;

fn run(code: &str) -> Value {
    let source = format!("{DATA}{code}");
    let tokens = bl_lexer::Lexer::new(&source).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => value,
        Err(error) => panic!("{code}\n{error}"),
    }
}

/// The last column of the table `code` produces, as text.
fn last_column(code: &str) -> Vec<String> {
    let Value::Table(table) = run(code) else {
        panic!("{code}: not a table")
    };
    let c = table.columns.len() - 1;
    table
        .rows
        .iter()
        .map(|row| match &row[c] {
            Value::Nil => "nil".to_string(),
            Value::Float(x) => format!("{x}"),
            other => other.to_string(),
        })
        .collect()
}

fn expect(code: &str, r: &str) {
    let want: Vec<String> = r
        .split(", ")
        .map(|s| match s.parse::<f64>() {
            Ok(x) => format!("{x}"),
            Err(_) => s.to_string(),
        })
        .collect();
    assert_eq!(last_column(code), want, "{code}");
}

#[test]
fn lag_and_lead_within_each_group() {
    expect(
        r#"lag(t, "v", {by: "p"})"#,
        "nil, nil, 5, nil, 10, nil, 3, 10",
    );
    expect(
        r#"lag(t, "v", 2, {by: "p"})"#,
        "nil, nil, nil, 5, nil, nil, nil, 10",
    );
    expect(
        r#"lead(t, "v", {by: "p"})"#,
        "nil, 10, 3, 3, 20, nil, nil, nil",
    );
}

#[test]
fn cumulative_functions_within_each_group_stop_at_a_missing_value() {
    expect(
        r#"cumsum(t, "v", {by: "p"})"#,
        "5, 10, nil, nil, 20, 7, nil, 40",
    );
    expect(
        r#"cumsum(t, "w", {by: "p"})"#,
        "1.5, 2, 5.5, 8, 5, 1, 14, 10",
    );
    expect(
        r#"cummax(t, "v", {by: "p"})"#,
        "5, 10, nil, nil, 10, 7, nil, 20",
    );
    expect(
        r#"cummin(t, "w", {by: "p"})"#,
        "1.5, 2, 1.5, 1.5, 2, 1, 1.5, 2",
    );
}

#[test]
fn cumsum_over_the_whole_table_is_missing_after_the_first_missing_value() {
    // R: cumsum(c(5, 10, NA, ...)) is NA from the NA on.
    expect(r#"cumsum(t, "v")"#, "5, 15, nil, nil, nil, nil, nil, nil");
}

#[test]
fn cumsum_of_whole_numbers_stays_whole() {
    let Value::Table(table) = run(r#"cumsum(t, "v", {by: "p"})"#) else {
        panic!()
    };
    assert_eq!(table.rows[0][3], Value::Int(5));
}

#[test]
fn rank_is_min_rank_and_leaves_missing_values_missing() {
    expect(r#"rank(t, "v")"#, "3, 5, nil, 1, 5, 4, 1, 7");
    expect(r#"rank(t, "v", {by: "p"})"#, "3, 1, nil, 1, 1, 1, 1, 3");
}

#[test]
fn row_number_counts_within_each_group() {
    expect(r#"row_number(t, {by: "p"})"#, "1, 1, 2, 3, 2, 1, 4, 3");
}

#[test]
fn rolling_windows_within_each_group() {
    expect(
        r#"rolling_mean(t, "w", 2, {by: "p"})"#,
        "nil, nil, 2.75, 3.25, 2.5, nil, 4.25, 4",
    );
    expect(
        r#"rolling_sum(t, "w", 2, {by: "p"})"#,
        "nil, nil, 5.5, 6.5, 5, nil, 8.5, 8",
    );
}

#[test]
fn groups_can_be_several_columns() {
    // Every (p, v) pair is its own group except the two rows of (a, 3) and
    // (b, 10).
    expect(
        r#"row_number(t, {by: ["p", "v"]})"#,
        "1, 1, 1, 1, 2, 1, 2, 1",
    );
}

#[test]
fn rows_keep_their_order_and_columns() {
    let Value::Table(table) = run(r#"lag(t, "v", {by: "p"})"#) else {
        panic!()
    };
    assert_eq!(table.columns, ["p", "v", "w", "v_lag1"]);
    let ps: Vec<String> = table.rows.iter().map(|r| r[0].to_string()).collect();
    assert_eq!(ps, ["a", "b", "a", "a", "b", "c", "a", "b"]);
}

#[test]
fn a_missing_group_column_is_named() {
    let message = match run(r#"try { lag(t, "v", {by: "patient"}) } catch e { str(e) }"#) {
        Value::Str(s) => s.to_string(),
        other => panic!("{other}"),
    };
    assert!(message.contains("lag()"), "{message}");
    assert!(message.contains("'patient'"), "{message}");
}

#[test]
fn an_unknown_option_is_named() {
    let message = match run(r#"try { cumsum(t, "v", {group: "p"}) } catch e { str(e) }"#) {
        Value::Str(s) => s.to_string(),
        other => panic!("{other}"),
    };
    assert!(message.contains("unknown option 'group'"), "{message}");
}
