//! Files R 4.5 saved (fixtures/rds/make_fixtures.R), read back with
//! read_rds and read_rdata and compared with what R wrote as CSV.
#![cfg(feature = "zlib")]

use bl_core::value::Value;
use bl_runtime::rds::{read_rdata_bytes, read_rds_bytes};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/rds/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn rds(name: &str) -> Value {
    read_rds_bytes(&fixture(name), "read_rds").unwrap_or_else(|e| panic!("{name}: {}", e.message))
}

/// A cell as R's write.csv writes it: NA, TRUE/FALSE, numbers with up to
/// 15 significant digits, text unquoted here.
fn cell(v: &Value) -> String {
    match v {
        Value::Nil => "NA".into(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Int(n) => n.to_string(),
        Value::Float(f) => {
            let s = format!("{:.15e}", f);
            let r: f64 = s.parse().unwrap();
            if r == r.trunc() && r.abs() < 1e15 {
                format!("{}", r as i64)
            } else if r.abs() < 1e-4 {
                format!("{:e}", r).replace("e-", "e-")
            } else {
                format!("{r}")
            }
        }
        Value::Str(s) => s.clone(),
        other => format!("{other:?}"),
    }
}

/// R's CSV, unquoted: the header and each row.
fn csv(name: &str) -> Vec<Vec<String>> {
    let text = String::from_utf8(fixture(name)).unwrap();
    text.lines()
        .map(|l| {
            let mut out = Vec::new();
            let (mut field, mut quoted) = (String::new(), false);
            for c in l.chars() {
                match c {
                    '"' => quoted = !quoted,
                    ',' if !quoted => out.push(std::mem::take(&mut field)),
                    _ => field.push(c),
                }
            }
            out.push(field);
            out
        })
        .collect()
}

fn table_rows(v: &Value) -> (Vec<String>, Vec<Vec<String>>) {
    let Value::Table(t) = v else {
        panic!("not a table: {v:?}")
    };
    (
        t.columns.clone(),
        t.rows
            .iter()
            .map(|r| r.iter().map(cell).collect())
            .collect(),
    )
}

#[test]
fn a_data_frame_as_r_wrote_it() {
    let want = csv("frame.csv");
    for name in ["frame.rds", "frame_v2.rds", "frame_plain.rds"] {
        let (cols, rows) = table_rows(&rds(name));
        assert_eq!(cols, want[0], "{name}");
        // write.csv writes "" for an empty string and NA for missing text;
        // both come back here as the cell text
        let want_rows: Vec<Vec<String>> = want[1..].to_vec();
        assert_eq!(rows.len(), want_rows.len(), "{name}");
        for (i, (g, w)) in rows.iter().zip(&want_rows).enumerate() {
            assert_eq!(g, w, "{name}, row {}", i + 1);
        }
    }
}

#[test]
fn row_names_come_first() {
    let want = csv("rownames.csv");
    let (cols, rows) = table_rows(&rds("rownames.rds"));
    assert_eq!(cols, ["rownames", "x", "y"]);
    assert_eq!(rows, want[1..].to_vec());
}

#[test]
fn matrices_vectors_and_lists() {
    let (cols, rows) = table_rows(&rds("matrix.rds"));
    assert_eq!(cols, ["rownames", "s1", "s2", "s3"]);
    assert_eq!(rows, [["g1", "1.5", "3", "5"], ["g2", "2", "4", "6"]]);
    let Value::List(seq) = rds("intseq.rds") else {
        panic!()
    };
    assert_eq!(
        seq.iter().map(cell).collect::<Vec<_>>(),
        (1..=10).map(|i| i.to_string()).collect::<Vec<_>>()
    );
    let Value::List(d) = rds("deferred.rds") else {
        panic!()
    };
    assert_eq!(
        d.iter().map(cell).collect::<Vec<_>>(),
        ["1", "2", "3", "4", "5"]
    );
    let Value::Record(n) = rds("named.rds") else {
        panic!()
    };
    assert_eq!((cell(&n["a"]), cell(&n["b"])), ("1".into(), "2.5".into()));
    let Value::Record(l) = rds("list.rds") else {
        panic!()
    };
    assert_eq!(cell(&l["name"]), "x");
    let Value::Record(nested) = &l["nested"] else {
        panic!()
    };
    assert_eq!(cell(&nested["k"]), "TRUE");
    let Value::List(u) = rds("unnamed.rds") else {
        panic!()
    };
    assert_eq!(u.len(), 3);
    assert!(matches!(u[2], Value::Nil));
}

#[test]
fn rdata_holds_named_objects() {
    let v = read_rdata_bytes(&fixture("objects.RData"), "read_rdata").unwrap();
    let Value::Record(r) = v else { panic!() };
    assert_eq!(r.keys().collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(cell(&r["a"]), "42");
    let (cols, _) = table_rows(&r["b"]);
    assert_eq!(cols[0], "gene");
}

#[test]
fn what_is_not_data_is_refused_by_name() {
    for (name, says) in [
        ("env.rds", "an environment"),
        ("function.rds", "a function"),
        ("frame_xz.rds", "bzip2 or xz"),
        ("frame_ascii.rds", "ASCII"),
    ] {
        let err = read_rds_bytes(&fixture(name), "read_rds")
            .err()
            .unwrap_or_else(|| panic!("{name} read"));
        assert!(err.message.contains(says), "{name}: {}", err.message);
    }
    let err = read_rds_bytes(b"not R", "read_rds").err().unwrap();
    assert!(
        err.message.contains("not a file R saved"),
        "{}",
        err.message
    );
}

/// Two cells agree: the same text, or numbers equal to R's 15 digits.
fn same(got: &str, want: &str) -> bool {
    if got == want {
        return true;
    }
    match (got.parse::<f64>(), want.parse::<f64>()) {
        (Ok(a), Ok(b)) => a == b || ((a - b).abs() / a.abs().max(b.abs())) < 1e-14,
        _ => false,
    }
}

/// Real files: BIOLANG_RDS_CHECK=<dir> with <name>.rds and the CSV R's
/// write.csv made of it (<name>.csv; row names as its first, unnamed,
/// column). An .rds of an S4 object, with no CSV, must be refused.
#[test]
#[ignore]
fn real_files_as_r_wrote_them() {
    let dir = std::env::var("BIOLANG_RDS_CHECK").expect("BIOLANG_RDS_CHECK");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rds") {
            continue;
        }
        let start = std::time::Instant::now();
        let got = read_rds_bytes(&std::fs::read(&path).unwrap(), "read_rds");
        let csv_path = path.with_extension("csv");
        if !csv_path.exists() {
            let err = got
                .err()
                .unwrap_or_else(|| panic!("{} read, but R has no CSV of it", path.display()));
            eprintln!("{}: refused: {}", path.display(), err.message);
            continue;
        }
        let got = got.unwrap_or_else(|e| panic!("{}: {}", path.display(), e.message));
        let text = std::fs::read_to_string(&csv_path).unwrap();
        let mut want = text.lines().map(|l| {
            let mut out = Vec::new();
            let (mut field, mut quoted) = (String::new(), false);
            for c in l.chars() {
                match c {
                    '"' => quoted = !quoted,
                    ',' if !quoted => out.push(std::mem::take(&mut field)),
                    _ => field.push(c),
                }
            }
            out.push(field);
            out
        });
        let header = want.next().unwrap();
        let (cols, rows) = table_rows(&got);
        let want_cols: Vec<String> = header
            .iter()
            .map(|h| {
                if h.is_empty() {
                    "rownames".to_string()
                } else {
                    h.clone()
                }
            })
            .collect();
        assert_eq!(cols, want_cols, "{}", path.display());
        let mut n = 0;
        for (i, (g, w)) in rows.iter().zip(want).enumerate() {
            for (j, (a, b)) in g.iter().zip(&w).enumerate() {
                assert!(
                    same(a, b),
                    "{}, row {}, column {}: {a} but R wrote {b}",
                    path.display(),
                    i + 1,
                    cols[j]
                );
            }
            n += 1;
        }
        assert_eq!(n, rows.len(), "{}: rows", path.display());
        checked += rows.len() * cols.len();
        eprintln!(
            "{}: {} rows x {} columns agree, {:?}",
            path.display(),
            rows.len(),
            cols.len(),
            start.elapsed()
        );
    }
    eprintln!("{checked} cells agree");
}
