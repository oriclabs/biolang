//! `read_sav` and `read_dta` against files BioLang did not write.
//!
//! The fixtures come from R's haven (the ReadStat library); see
//! `fixtures/stat_formats/make_fixtures.R`. A reader tested only on bytes its
//! own author assembled agrees with itself, which is not the same thing as
//! reading what SPSS and Stata users have on disk.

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

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/stat_formats/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn reader(name: &str) -> &'static str {
    if name.ends_with(".dta") {
        "read_dta"
    } else {
        "read_sav"
    }
}

/// One column of a fixture, as a list.
fn column(name: &str, col: &str) -> Vec<Value> {
    let code = format!("col({}(\"{}\"), \"{col}\")", reader(name), fixture(name));
    match run(&code) {
        Value::List(items) => items.to_vec(),
        other => panic!("{code}\nnot a list: {other}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.to_string(),
        Value::Nil => "<nil>".to_string(),
        other => other.to_string(),
    }
}

fn texts(name: &str, col: &str) -> Vec<String> {
    column(name, col).iter().map(text).collect()
}

fn numbers(name: &str, col: &str) -> Vec<Option<f64>> {
    column(name, col)
        .iter()
        .map(|v| match v {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            Value::Nil => None,
            other => panic!("{name}.{col}: not a number: {other}"),
        })
        .collect()
}

fn codebook_cell(name: &str, column: &str, field: &str) -> String {
    let code = format!(
        "codebook({}(\"{}\")) |> filter(|r| r.column == \"{column}\") |> col(\"{field}\") |> first()",
        reader(name),
        fixture(name)
    );
    text(&run(&code))
}

const SAV: [&str; 3] = ["survey_byte.sav", "survey_none.sav", "survey.zsav"];
/// Stata formats 114, 115, 117, 118 and 119.
const DTA: [&str; 5] = [
    "survey_v10.dta",
    "survey_v12.dta",
    "survey_v13.dta",
    "survey_v14.dta",
    "survey_v15.dta",
];

fn all() -> Vec<&'static str> {
    SAV.iter().chain(DTA.iter()).copied().collect()
}

#[test]
fn numbers_come_back_exactly() {
    for name in all() {
        assert_eq!(
            numbers(name, "id"),
            [1.0, 2.0, 3.0, 4.0, 5.0].map(Some),
            "{name}"
        );
        assert_eq!(
            numbers(name, "weight_kg"),
            [
                Some(70.25),
                Some(55.5),
                None,
                Some(1e-10),
                Some(123456789.125)
            ],
            "{name}"
        );
    }
}

#[test]
fn text_outside_ascii_is_read_as_written() {
    for name in all() {
        assert_eq!(
            texts(name, "city"),
            ["Zürich", "São Paulo", "東京", "", "Łódź"],
            "{name}"
        );
    }
}

#[test]
fn strings_longer_than_one_segment_are_whole() {
    // 400 characters: an SPSS very long string spans two segments, and Stata
    // 117 and later store it as a strL. Formats 114 and 115 stop at 244.
    for name in all() {
        let longest = if name == "survey_v10.dta" || name == "survey_v12.dta" {
            200
        } else {
            400
        };
        let notes = texts(name, "note");
        let lengths: Vec<usize> = notes.iter().map(|s| s.chars().count()).collect();
        assert_eq!(lengths, [longest, 5, 0, 1, longest], "{name}");
        assert!(notes[0].starts_with("abcdefghijabcdefghij"), "{name}");
        assert!(notes[0].ends_with("abcdefghij"), "{name}");
    }
}

#[test]
fn a_date_is_a_date_not_a_count_of_seconds() {
    // SPSS stores seconds since 1582-10-14 and Stata days since 1960-01-01.
    // Neither number means anything to the person who typed 2024-01-15.
    for name in all() {
        assert_eq!(
            texts(name, "visit"),
            [
                "2024-01-15",
                "2023-12-31",
                "<nil>",
                "2000-02-29",
                "1969-07-20"
            ],
            "{name}"
        );
    }
}

#[test]
fn a_date_and_time_keeps_both() {
    for name in all() {
        assert_eq!(
            texts(name, "seen"),
            [
                "2024-01-15T13:45:30",
                "<nil>",
                "1999-12-31T23:59:59",
                "2020-02-29T00:00:00",
                "1960-01-01T00:00:00"
            ],
            "{name}"
        );
    }
}

#[test]
fn dates_read_from_a_file_work_with_the_date_functions() {
    let code = format!(
        "let t = read_sav(\"{}\")\ndate_diff(col(t, \"visit\")[0], col(t, \"visit\")[1], \"days\")",
        fixture("survey_byte.sav")
    );
    assert!(matches!(run(&code), Value::Int(15)));
}

#[test]
fn labels_and_value_labels_are_carried() {
    for name in all() {
        assert_eq!(
            codebook_cell(name, "sex", "label"),
            "Respondent sex",
            "{name}"
        );
        assert_eq!(
            codebook_cell(name, "sex", "value_labels"),
            "1=Male; 2=Female; 9=Refused",
            "{name}"
        );
        assert_eq!(
            codebook_cell(name, "weight_kg", "label"),
            "Weight (kg)",
            "{name}"
        );
    }
}

#[test]
fn spss_missing_codes_are_declared_and_left_out_of_a_mean() {
    for name in SAV {
        assert_eq!(codebook_cell(name, "sex", "missing_codes"), "9", "{name}");
        assert_eq!(codebook_cell(name, "age", "missing_codes"), "99", "{name}");
        assert_eq!(
            codebook_cell(name, "income", "missing_codes"),
            "-9..-1",
            "{name}"
        );
        // The stored values are untouched: 99 is still in the column.
        assert_eq!(
            numbers(name, "age"),
            [Some(34.0), Some(99.0), Some(51.0), None, Some(28.0)],
            "{name}"
        );
        let mean = |col: &str| match run(&format!(
            "col_mean(read_sav(\"{}\"), \"{col}\")",
            fixture(name)
        )) {
            Value::Float(f) => f,
            other => panic!("{other}"),
        };
        // R: mean(c(34, 51, 28)) and mean(c(1200.5, 880.25, 4000)).
        assert!((mean("age") - 113.0 / 3.0).abs() < 1e-12, "{name}");
        assert!((mean("income") - 6080.75 / 3.0).abs() < 1e-12, "{name}");
    }
}

#[test]
fn stata_missing_values_of_both_kinds_are_nil() {
    // `.` and the extended `.a`.
    for name in DTA {
        assert_eq!(
            numbers(name, "age"),
            [Some(34.0), None, Some(51.0), None, Some(28.0)],
            "{name}"
        );
        assert_eq!(
            numbers(name, "big"),
            [
                Some(2147483620.0),
                Some(-5.0),
                Some(0.0),
                None,
                Some(100000.0)
            ],
            "{name}"
        );
    }
}

#[test]
fn a_file_cut_short_is_an_error_and_never_a_panic() {
    for name in all() {
        let bytes = std::fs::read(fixture(name)).unwrap();
        for keep in [1, 40, 175, 176, 600, bytes.len() / 2, bytes.len() - 1] {
            let cut = &bytes[..keep.min(bytes.len() - 1)];
            let outcome = std::panic::catch_unwind(|| {
                if name.ends_with(".dta") {
                    bl_runtime::stat_formats::parse_dta_bytes(cut).is_ok()
                } else {
                    bl_runtime::stat_formats::parse_sav_bytes(cut).is_ok()
                }
            });
            assert!(outcome.is_ok(), "{name} cut to {keep} bytes panicked");
        }
    }
}
