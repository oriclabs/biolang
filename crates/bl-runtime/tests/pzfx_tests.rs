//! GraphPad Prism .pzfx tables, read as R's pzfx::read_pzfx reads them
//! (fixtures/pzfx/assays.pzfx; the expected values are R's output).

use bl_core::value::{RecordMap, Table, Value};
use bl_runtime::stat_formats::call_stat_formats_builtin;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/pzfx/assays.pzfx"
);

fn read(args: Vec<Value>) -> Table {
    let mut all = vec![Value::Str(FIXTURE.into())];
    all.extend(args);
    match call_stat_formats_builtin("read_pzfx", all).unwrap() {
        Value::Table(t) => t,
        other => panic!("{other:?}"),
    }
}

fn strike(how: &str) -> Value {
    let mut map = RecordMap::new();
    map.insert("strike".into(), Value::Str(how.into()));
    Value::Record(map.into())
}

fn f(v: f64) -> Value {
    Value::Float(v)
}

#[test]
fn lists_the_tables() {
    let titles =
        call_stat_formats_builtin("pzfx_tables", vec![Value::Str(FIXTURE.into())]).unwrap();
    assert_eq!(
        titles,
        Value::List(
            vec![
                Value::Str("IC50 assay".into()),
                Value::Str("Cytokine summary".into()),
                Value::Str("Grades".into()),
            ]
            .into()
        )
    );
}

#[test]
fn reads_replicates_with_excluded_cells_and_decimal_commas() {
    let t = read(vec![]);
    assert_eq!(
        t.columns,
        [
            "Dose",
            "Compound A_1",
            "Compound A_2",
            "Compound A_3",
            "Compound B_1",
            "Compound B_2",
            "Compound B_3"
        ]
    );
    assert_eq!(t.rows.len(), 6);
    assert_eq!(
        t.rows[0],
        vec![
            f(0.001),
            f(99.1),
            f(98.4),
            f(100.2),
            f(97.5),
            f(99.0),
            f(98.2)
        ]
    );
    // Excluded in Prism, so missing; an empty cell, missing.
    assert_eq!(t.rows[1][2], Value::Nil);
    assert_eq!(t.rows[3][3], Value::Nil);
    // Compound B has five rows; the sixth is padded.
    assert_eq!(t.rows[5][4], Value::Nil);
    // Selecting by title gives the same table.
    assert_eq!(read(vec![Value::Str("IC50 assay".into())]).rows, t.rows);
}

#[test]
fn excluded_cells_can_be_kept_or_starred() {
    let kept = read(vec![Value::Int(1), strike("keep")]);
    assert_eq!(kept.rows[1][2], f(250.0));
    let starred = read(vec![strike("star")]);
    assert_eq!(starred.rows[1][2], Value::Str("250*".into()));
    assert_eq!(starred.rows[0][0], Value::Str("0.001".into()));
}

#[test]
fn reads_summary_columns_row_titles_and_text() {
    let t = read(vec![Value::Int(2)]);
    assert_eq!(t.columns, ["ROWTITLE", "IL-6_MEAN", "IL-6_SD", "IL-6_N"]);
    assert_eq!(
        t.rows[0],
        vec![Value::Str("Day 1".into()), f(12.5), f(2.1), f(6.0)]
    );
    assert_eq!(t.rows[1][1], f(30.25));
    // A HugeTable, holding text.
    let grades = read(vec![Value::Int(3)]);
    assert_eq!(grades.columns, ["Grade"]);
    assert_eq!(grades.rows[1][0], Value::Str("high".into()));
}

#[test]
fn bad_selections_are_explained() {
    let err = |table: Value| {
        call_stat_formats_builtin("read_pzfx", vec![Value::Str(FIXTURE.into()), table])
            .unwrap_err()
            .into_info()
            .message
    };
    assert!(err(Value::Int(4)).contains("out of range"));
    assert!(err(Value::Str("Nope".into())).contains("IC50 assay"));
}
