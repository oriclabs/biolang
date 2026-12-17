//! SAS datasets (`.sas7bdat`), read against files BioLang did not write:
//! files SAS wrote (pandas' test data, `fixtures/sas/pandas`, with the values
//! pandas expects) and files haven wrote (`fixtures/sas/make_fixtures.R`).

use bl_core::value::{Table, Value};
use bl_runtime::sas7bdat::parse_sas7bdat_bytes;
use bl_runtime::stat_formats::call_stat_formats_builtin;

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/sas/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn read(name: &str) -> Table {
    match call_stat_formats_builtin("read_sas", vec![Value::Str(fixture(name))]) {
        Ok(Value::Table(t)) => t,
        Ok(other) => panic!("{name}: {other:?}"),
        Err(e) => panic!("{name}: {e}"),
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

/// A CSV line split on commas (the reference files quote nothing).
fn csv(name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let text = std::fs::read_to_string(fixture(name)).unwrap();
    let mut lines = text
        .lines()
        .map(|l| l.split(',').map(str::to_string).collect::<Vec<_>>());
    let header = lines.next().unwrap();
    (header, lines.collect())
}

/// Days from 1960-01-01 as an ISO date (Howard Hinnant's civil_from_days).
fn sas_date(days: i64) -> String {
    let z = days - 3653 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// Every cell of `table` against pandas' expected CSV. Empty cells are
/// missing: nil for numbers, empty text for strings. `dates` are columns
/// SAS shows as dates, whose CSV values are days from 1960.
fn matches_csv(name: &str, table: &Table, reference: &str, dates: &[&str]) {
    let (header, rows) = csv(reference);
    assert_eq!(table.columns, header, "{name}");
    assert_eq!(table.rows.len(), rows.len(), "{name}");
    for (r, (got, want)) in table.rows.iter().zip(&rows).enumerate() {
        for (c, (value, expected)) in got.iter().zip(want).enumerate() {
            let at = format!("{name} row {} {}", r + 1, header[c]);
            match value {
                Value::Nil => assert_eq!(expected, "", "{at}"),
                Value::Str(text) if dates.contains(&header[c].as_str()) => {
                    let days: i64 = expected.parse().unwrap_or_else(|_| panic!("{at}"));
                    assert_eq!(text.as_str(), sas_date(days), "{at}");
                }
                Value::Str(text) => assert_eq!(text.as_str(), expected, "{at}"),
                Value::Int(i) => assert_eq!(*i as f64, expected.parse::<f64>().unwrap(), "{at}"),
                Value::Float(f) => {
                    let e: f64 = expected.parse().unwrap();
                    assert!(
                        (f - e).abs() <= 1e-12 * e.abs().max(1.0),
                        "{at}: {f} vs {e}"
                    );
                }
                other => panic!("{at}: {other:?}"),
            }
        }
    }
}

#[test]
fn every_layout_and_compression_sas_writes() {
    // 32/64-bit, little/big-endian, uncompressed, RLE and RDC: see
    // fixtures/sas/pandas/README.md.
    for i in 1..=15 {
        let name = format!("pandas/test{i}.sas7bdat");
        let table = read(&name);
        matches_csv(
            &name,
            &table,
            "pandas/test_sas7bdat_1.csv",
            &["Column4", "Column12"],
        );
    }
}

#[test]
fn utf8_text() {
    let table = read("pandas/test16.sas7bdat");
    matches_csv(
        "test16",
        &table,
        "pandas/test_sas7bdat_2.csv",
        &["Column4", "Column12"],
    );
    assert_eq!(column(&table, "Column2")[0], s("高雄市"));
}

#[test]
fn dates_and_datetimes_at_the_limits() {
    let t = read("pandas/datetime.sas7bdat");
    let dates = vec![
        s("1677-09-22"),
        s("1960-01-01"),
        s("2016-02-29"),
        s("2262-04-11"),
    ];
    assert_eq!(column(&t, "Date1"), dates);
    assert_eq!(column(&t, "Date2"), dates);
    assert_eq!(
        column(&t, "DateTime"),
        vec![
            s("1677-09-21T00:12:44"),
            s("1960-01-01T00:00:00"),
            s("2016-02-29T23:59:59"),
            s("2262-04-11T23:47:16"),
        ]
    );
    // Fractions of a second, to the millisecond.
    assert_eq!(column(&t, "DateTimeHi")[2], s("2016-02-29T23:59:59.123"));
    // A Taiwanese-calendar format still holds days from 1960.
    assert_eq!(column(&t, "Taiw")[0], s("1912-01-01"));
}

#[test]
fn an_older_file_and_empty_datasets() {
    // SAS 9.0, as haven reads it: 32 rows, columns summing to these.
    let airline = read("pandas/airline.sas7bdat");
    assert_eq!(airline.columns, vec!["YEAR", "Y", "W", "R", "L", "K"]);
    assert_eq!(airline.rows.len(), 32);
    let sum = |c: &str| {
        column(&airline, c)
            .iter()
            .map(|v| match v {
                Value::Int(i) => *i as f64,
                Value::Float(f) => *f,
                other => panic!("{other:?}"),
            })
            .sum::<f64>()
    };
    assert_eq!(sum("YEAR"), 62832.0);
    assert!((sum("Y") - 321.60600173473358).abs() < 1e-9);

    let none = read("pandas/zero_rows.sas7bdat");
    assert!(!none.columns.is_empty());
    assert!(none.rows.is_empty());
    let nothing = read("pandas/zero_variables.sas7bdat");
    assert!(nothing.columns.is_empty());
}

#[test]
fn haven_files_with_labels_dates_and_missing_values() {
    let t = read("dm.sas7bdat");
    assert_eq!(
        t.columns,
        vec!["USUBJID", "AGE", "WEIGHT", "SITE", "VISITDT", "SEENDTM", "DOSETM", "SCORE"]
    );
    assert_eq!(
        column(&t, "USUBJID"),
        vec![
            s("STUDY1-001"),
            s("STUDY1-002"),
            s("STUDY1-003"),
            s(""),
            s("STUDY1-005")
        ]
    );
    assert_eq!(
        column(&t, "AGE"),
        vec![
            Value::Int(34),
            Value::Nil,
            Value::Int(51),
            Value::Int(0),
            Value::Int(28)
        ]
    );
    assert_eq!(
        column(&t, "WEIGHT"),
        vec![
            Value::Float(70.25),
            Value::Float(55.5),
            Value::Float(-0.125),
            Value::Float(1e-10),
            Value::Float(123456789.125),
        ]
    );
    assert_eq!(
        column(&t, "SITE"),
        vec![s("Zürich"), s("São Paulo"), s("Łódź"), s("x"), s("")]
    );
    assert_eq!(
        column(&t, "VISITDT"),
        vec![
            s("2024-01-15"),
            s("2023-12-31"),
            Value::Nil,
            s("2000-02-29"),
            s("1959-07-20")
        ]
    );
    assert_eq!(column(&t, "SEENDTM")[0], s("2024-01-15T13:45:30"));
    assert_eq!(column(&t, "DOSETM")[0], Value::Int(30_600));
    // .A and .Z are missing values like the ordinary one.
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
    let meta = t.meta.as_ref().expect("labels");
    let label = |c: &str| meta.columns.get(c).and_then(|m| m.label.clone());
    assert_eq!(label("AGE").as_deref(), Some("Age at screening (years)"));
    assert_eq!(label("VISITDT").as_deref(), Some("Visit date"));
    assert_eq!(label("USUBJID"), None);

    // haven's example (SAS-written), as haven reads it.
    let iris = read("iris.sas7bdat");
    assert_eq!(iris.rows.len(), 150);
    assert_eq!(column(&iris, "Species")[149], s("virgin"));
    let total: f64 = column(&iris, "Sepal_Length")
        .iter()
        .map(|v| match v {
            Value::Int(i) => *i as f64,
            Value::Float(f) => *f,
            other => panic!("{other:?}"),
        })
        .sum();
    assert!((total - 876.5).abs() < 1e-9);
}

#[test]
fn other_files_are_refused_and_damage_is_an_error() {
    let xpt = call_stat_formats_builtin("read_sas", vec![Value::Str(fixture("dm_v5.xpt"))])
        .unwrap_err()
        .into_info()
        .message;
    assert!(xpt.contains("read_xpt"), "{xpt}");
    let back = call_stat_formats_builtin("read_xpt", vec![Value::Str(fixture("dm.sas7bdat"))])
        .unwrap_err()
        .into_info()
        .message;
    assert!(back.contains("read_sas"), "{back}");

    // Cut short or overwritten anywhere, a file is an error or a table,
    // never a panic.
    for name in [
        "pandas/test2.sas7bdat",
        "pandas/test11.sas7bdat",
        "dm.sas7bdat",
    ] {
        let whole = std::fs::read(fixture(name)).unwrap();
        for end in (0..whole.len()).step_by(997) {
            let _ = parse_sas7bdat_bytes(&whole[..end]);
        }
        for at in (0..whole.len()).step_by(131) {
            let mut damaged = whole.clone();
            for b in damaged.iter_mut().skip(at).take(8) {
                *b ^= 0xA5;
            }
            let _ = parse_sas7bdat_bytes(&damaged);
        }
    }
}
