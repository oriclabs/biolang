//! SAS transport files (`.xpt`, versions 5 and 8), read against files BioLang
//! did not write. The fixtures come from R's haven (the ReadStat library);
//! see `fixtures/sas/make_fixtures.R`, and the `*.reference.txt` files beside
//! them for what haven reads back.

use bl_core::value::{Table, Value};
use bl_runtime::stat_formats::call_stat_formats_builtin;
use bl_runtime::xport::{parse_xpt_bytes, xpt_member_names, Member};

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/sas/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap()
}

fn read(name: &str) -> Table {
    match call_stat_formats_builtin("read_xpt", vec![Value::Str(fixture(name))]).unwrap() {
        Value::Table(t) => t,
        other => panic!("{other:?}"),
    }
}

fn column(table: &Table, name: &str) -> Vec<Value> {
    let i = table
        .columns
        .iter()
        .position(|c| c == name)
        .unwrap_or_else(|| panic!("no column {name} in {:?}", table.columns));
    table.rows.iter().map(|row| row[i].clone()).collect()
}

fn s(text: &str) -> Value {
    Value::Str(text.into())
}

fn label(table: &Table, name: &str) -> Option<String> {
    table.meta.as_ref()?.columns.get(name)?.label.clone()
}

/// A file with two datasets, as SAS writes one: the library header once,
/// then each member. haven writes one member per file, so the second
/// file's member is appended to the first.
fn two_members() -> Vec<u8> {
    let mut out = bytes("dm_v5.xpt");
    out.extend_from_slice(&bytes("vs_v5.xpt")[240..]);
    out
}

#[test]
fn version_5_reads_as_haven_reads_it() {
    for name in ["dm_v5.xpt", "dm_v8.xpt"] {
        let t = read(name);
        assert_eq!(
            &t.columns[..8],
            &["USUBJID", "AGE", "WEIGHT", "SITE", "VISITDT", "SEENDTM", "DOSETM", "SCORE"],
            "{name}"
        );
        assert_eq!(t.rows.len(), 5, "{name}");
        assert_eq!(
            column(&t, "USUBJID"),
            vec![
                s("STUDY1-001"),
                s("STUDY1-002"),
                s("STUDY1-003"),
                s(""),
                s("STUDY1-005")
            ],
            "{name}"
        );
        assert_eq!(
            column(&t, "AGE"),
            vec![
                Value::Int(34),
                Value::Nil,
                Value::Int(51),
                Value::Int(0),
                Value::Int(28)
            ],
            "{name}"
        );
        assert_eq!(
            column(&t, "WEIGHT"),
            vec![
                Value::Float(70.25),
                Value::Float(55.5),
                Value::Float(-0.125),
                Value::Float(1e-10),
                Value::Float(123456789.125),
            ],
            "{name}"
        );
        // haven writes UTF-8 bytes.
        assert_eq!(
            column(&t, "SITE"),
            vec![s("Zürich"), s("São Paulo"), s("Łódź"), s("x"), s("")],
            "{name}"
        );
    }
}

#[test]
fn dates_and_datetimes_become_iso_text_and_times_stay_seconds() {
    for name in ["dm_v5.xpt", "dm_v8.xpt"] {
        let t = read(name);
        assert_eq!(
            column(&t, "VISITDT"),
            vec![
                s("2024-01-15"),
                s("2023-12-31"),
                Value::Nil,
                s("2000-02-29"),
                s("1959-07-20")
            ],
            "{name}"
        );
        assert_eq!(
            column(&t, "SEENDTM"),
            vec![
                s("2024-01-15T13:45:30"),
                Value::Nil,
                s("1999-12-31T23:59:59"),
                s("2020-02-29T00:00:00"),
                s("1960-01-01T00:00:00"),
            ],
            "{name}"
        );
        // A TIME format is a duration, as SPSS's TIME stays a number.
        assert_eq!(
            column(&t, "DOSETM"),
            vec![
                Value::Int(30_600),
                Value::Nil,
                Value::Int(0),
                Value::Int(86_399),
                Value::Int(43_200),
            ],
            "{name}"
        );
    }
}

#[test]
fn lettered_missing_values_are_nil() {
    // .A and .Z, then the ordinary missing value.
    let t = read("dm_v5.xpt");
    assert_eq!(
        column(&t, "SCORE"),
        vec![
            Value::Float(1.5),
            Value::Nil,
            Value::Int(3),
            Value::Nil,
            Value::Nil
        ]
    );
}

#[test]
fn labels_come_with_the_table() {
    let t = read("dm_v5.xpt");
    let meta = t.meta.as_ref().expect("labels");
    assert_eq!(meta.dataset_label.as_deref(), Some("Demographics"));
    assert_eq!(
        label(&t, "AGE").as_deref(),
        Some("Age at screening (years)")
    );
    assert_eq!(label(&t, "WEIGHT").as_deref(), Some("Body weight (kg)"));
    assert_eq!(label(&t, "VISITDT").as_deref(), Some("Visit date"));
    assert_eq!(label(&t, "USUBJID"), None);
}

#[test]
fn version_8_keeps_long_names_labels_and_strings() {
    let t = read("dm_v8.xpt");
    assert_eq!(t.columns.len(), 10);
    assert_eq!(
        column(&t, "A_VARIABLE_NAME_LONGER_THAN_8"),
        (1..=5).map(Value::Int).collect::<Vec<_>>()
    );
    assert_eq!(
        label(&t, "A_VARIABLE_NAME_LONGER_THAN_8").as_deref(),
        Some("A label much longer than the forty characters version 5 allows for a variable")
    );
    let long = "abcdefghij".repeat(30);
    assert_eq!(
        column(&t, "NOTE"),
        vec![s(&long), s("short"), s(""), s("y"), s(&long)]
    );
}

#[test]
fn members_are_listed_and_chosen_by_name_or_number() {
    assert_eq!(xpt_member_names(&bytes("dm_v5.xpt")).unwrap(), vec!["DM"]);
    assert_eq!(
        xpt_member_names(&bytes("dm_v8.xpt")).unwrap(),
        vec!["DEMOGRAPHICS"]
    );

    let both = two_members();
    assert_eq!(xpt_member_names(&both).unwrap(), vec!["DM", "VS"]);
    // The first member by default.
    assert_eq!(
        parse_xpt_bytes(&both, &Member::Index(1))
            .unwrap()
            .rows
            .len(),
        5
    );
    for which in [
        Member::Name("VS".into()),
        Member::Name("vs".into()),
        Member::Index(2),
    ] {
        let vs = parse_xpt_bytes(&both, &which).unwrap();
        assert_eq!(vs.columns, vec!["USUBJID", "SYSBP"]);
        assert_eq!(column(&vs, "SYSBP"), vec![Value::Int(120), Value::Int(135)]);
        assert_eq!(
            column(&vs, "USUBJID"),
            vec![s("STUDY1-001"), s("STUDY1-002")]
        );
    }
    let missing = parse_xpt_bytes(&both, &Member::Name("AE".into()))
        .unwrap_err()
        .into_info()
        .message;
    assert!(
        missing.contains("AE") && missing.contains("DM, VS"),
        "{missing}"
    );
    let past = parse_xpt_bytes(&both, &Member::Index(3))
        .unwrap_err()
        .into_info()
        .message;
    assert!(past.contains("2 datasets"), "{past}");
}

#[test]
fn the_builtins_take_a_member_and_list_them() {
    let names =
        call_stat_formats_builtin("xpt_members", vec![Value::Str(fixture("vs_v5.xpt"))]).unwrap();
    assert_eq!(names, Value::List(vec![s("VS")].into()));
    let by_name = call_stat_formats_builtin(
        "read_xpt",
        vec![Value::Str(fixture("dm_v8.xpt")), s("DEMOGRAPHICS")],
    )
    .unwrap();
    let Value::Table(t) = by_name else { panic!() };
    assert_eq!(t.rows.len(), 5);
}

#[test]
fn other_files_are_refused_with_a_reason() {
    let dta = format!(
        "{}/tests/fixtures/stat_formats/survey_v15.dta",
        env!("CARGO_MANIFEST_DIR")
    );
    let error = call_stat_formats_builtin("read_xpt", vec![Value::Str(dta)])
        .unwrap_err()
        .into_info()
        .message;
    assert!(
        error.contains("read_xpt()") && error.contains("not a SAS transport file"),
        "{error}"
    );

    // Cut short anywhere, a file is an error, never a panic.
    let whole = bytes("dm_v8.xpt");
    for end in (0..whole.len()).step_by(37) {
        let _ = parse_xpt_bytes(&whole[..end], &Member::Index(1));
        let _ = xpt_member_names(&whole[..end]);
    }
}
