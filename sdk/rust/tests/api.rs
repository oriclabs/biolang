//! The parts of the crate the shared cases do not reach: values both ways,
//! opaque values, typed methods, errors, output, threads and interrupts.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use biolang::{args, Dna, Error, Matrix, Protein, Record, Rna, Session, Table, Value};

fn round_trip(bl: &Session, value: impl Into<Value>) -> Value {
    bl.set("x", value).unwrap();
    bl.get("x").unwrap()
}

#[test]
fn values_come_back_as_they_went() {
    let bl = Session::new().unwrap();
    let record: Record = [
        ("gene".to_string(), Value::from("TP53")),
        ("hits".to_string(), Value::from(vec![1, 2])),
    ]
    .into_iter()
    .collect();
    let table = Table::new(
        ["gene", "n"],
        vec![args!["TP53", 1], args!["MYC", Value::Nil]],
    )
    .unwrap();
    let mut design = Matrix::new(2, 2, vec![1.0, 2.0, 3.0, 4.0]).unwrap();
    design.row_names = Some(vec!["r1".into(), "r2".into()]);
    design.levels = Some(vec![("group".into(), vec!["a".into(), "b".into()])]);
    let cases: Vec<Value> = vec![
        Value::Nil,
        true.into(),
        7.into(),
        (-7i32).into(),
        200u8.into(),
        (1i64 << 62).into(),
        1.5.into(),
        6.0.into(),
        0.5f32.into(),
        "TP53".into(),
        args![1, "a", Value::Nil].into(),
        vec!["a", "b"].into(),
        record.clone().into(),
        Value::Map(record),
        Dna::new("ACGT").into(),
        Rna::new("ACGU").into(),
        Protein::new("MEEP").into(),
        Value::Tuple(args![1, "a"]),
        table.into(),
        design.into(),
        Value::record([("$ref", 1)]),
        Value::Float(f64::INFINITY),
    ];
    for value in cases {
        assert_eq!(round_trip(&bl, value.clone()), value);
    }
    // 6.0 stays a Float and 6 an Int.
    assert_eq!(bl.eval("6.0").unwrap(), Value::Float(6.0));
    assert_eq!(bl.eval("6").unwrap(), Value::Int(6));
    assert!(round_trip(&bl, f64::NAN).as_f64().unwrap().is_nan());
    // A set loses its duplicates in BioLang.
    assert_eq!(
        round_trip(&bl, Value::Set(args!["s1", "s2", "s1"])),
        Value::Set(args!["s1", "s2"])
    );
    // A sequence is checked and uppercased as dna() does it.
    assert_eq!(
        round_trip(&bl, Dna::new("acgt")),
        Value::Dna(Dna::new("ACGT"))
    );
}

#[test]
fn malformed_values_are_argument_errors() {
    let bl = Session::new().unwrap();
    let bad_row = Table {
        columns: vec!["a".into(), "b".into()],
        rows: vec![args![1]],
        meta: None,
    };
    let bad_matrix = Matrix {
        nrow: 2,
        ncol: 2,
        data: vec![1.0],
        ..Matrix::default()
    };
    for value in [
        Dna::new("ACGZ").into(),
        Rna::new("ACGT").into(),
        Value::Table(bad_row),
        Value::Matrix(bad_matrix),
    ] {
        let error = bl.set("y", value).unwrap_err();
        assert_eq!(error.kind, "ArgumentError", "{error}");
    }
    assert_eq!(bl.set("not a name", 1).unwrap_err().kind, "ArgumentError");
    assert_eq!(
        Table::new(["a", "a"], vec![]).unwrap_err().kind,
        "ArgumentError"
    );
    assert_eq!(
        Table::new(["a"], vec![args![1, 2]]).unwrap_err().kind,
        "ArgumentError"
    );
    let records = [Value::record([("gene", "TP53"), ("cuont", "3")])
        .as_record()
        .unwrap()
        .clone()];
    assert!(Table::from_records(["gene", "count"], &records)
        .unwrap_err()
        .message
        .contains("cuont"));
    assert!(bl.call("len", args!["héllo 🧬"]).is_ok());
}

#[test]
fn an_opaque_value_goes_back_as_itself() {
    let bl = Session::new().unwrap();
    let variant = bl.eval(r#"variant("chr1", 100, "A", "G")"#).unwrap();
    let Value::Opaque(opaque) = &variant else {
        panic!("{variant:?}")
    };
    assert_eq!(opaque.type_name(), "Variant");
    assert_eq!(variant.get("pos"), Some(&Value::Int(100)));
    assert!(bl.is_snp(&variant).unwrap());
    bl.set("v", variant.clone()).unwrap();
    assert_eq!(bl.eval("v.pos").unwrap(), Value::Int(100));
    // And to another session.
    let other = Session::new().unwrap();
    assert_eq!(
        other.call("is_snp", args![variant]).unwrap(),
        Value::Bool(true)
    );
    let range = bl.eval("1..4").unwrap();
    assert_eq!(range.type_name(), "Range");
    bl.set("y", range.clone()).unwrap();
    assert_eq!(bl.eval("str(y)").unwrap(), Value::Str(range.to_string()));
}

#[test]
fn the_methods_give_what_call_gives() {
    let bl = Session::new().unwrap();
    let counts = Table::new(
        ["gene", "count"],
        vec![args!["TP53", 120], args!["MYC", 45]],
    )
    .unwrap();
    let ambiguous = Value::record([("ambiguous", "count")]);
    let seq = Dna::new("ATGCGC");
    assert_eq!(
        Value::from(bl.gc_content(&seq).unwrap()),
        bl.call("gc_content", args![&seq]).unwrap()
    );
    assert_eq!(bl.gc_content(Dna::new("GCNN")).unwrap(), 1.0);
    assert_eq!(
        bl.gc_content_with(Dna::new("GCNN"), args![ambiguous])
            .unwrap(),
        0.5
    );
    assert_eq!(bl.mean(vec![1, 2, 3, 4]).unwrap(), 2.5);
    assert_eq!(bl.nrow(&counts).unwrap(), 2);
    assert_eq!(
        Value::from(bl.select(&counts, "gene", args![]).unwrap()),
        bl.call("select", args![&counts, "gene"]).unwrap()
    );
    assert_eq!(bl.max(3, args![7, 5]).unwrap(), Value::Int(7));
    assert_eq!(
        bl.head(vec![1, 2, 3, 4, 5, 6]).unwrap(),
        bl.call("head", args![vec![1, 2, 3, 4, 5, 6]]).unwrap()
    );
    assert_eq!(
        bl.head_with(vec![1, 2, 3], args![2]).unwrap(),
        Value::from(vec![1, 2])
    );
    assert_eq!(
        bl.set_builtin(vec!["a", "b", "a"]).unwrap(),
        Value::Set(args!["a", "b"])
    );
    let method = bl.mean("not a list").unwrap_err();
    let called = bl.call("mean", args!["not a list"]).unwrap_err();
    assert_eq!(method, called);
}

#[test]
fn typed_methods_return_rust_types() {
    let bl = Session::new().unwrap();
    let gc: f64 = bl.gc_content(Dna::new("GGCA")).unwrap();
    let n: i64 = bl.len(Dna::new("ACGT")).unwrap();
    let upper: String = bl.upper("tp53").unwrap();
    let rna: Rna = bl.transcribe(Dna::new("ATGGCC")).unwrap();
    let protein: Protein = bl.translate(&rna).unwrap();
    let records = vec![Value::record([
        ("gene", Value::from("TP53")),
        ("count", 3.into()),
    ])];
    let table: Table = bl.to_table(records).unwrap();
    assert_eq!(
        (gc, n, upper.as_str(), rna.as_str(), protein.as_str()),
        (0.75, 4, "TP53", "AUGGCC", "MA")
    );
    assert_eq!(table.column("gene").unwrap(), vec![&Value::from("TP53")]);
    // sum is Int|Float, so it returns the Value as it came.
    assert_eq!(bl.sum(vec![1, 2, 3]).unwrap(), Value::Int(6));
    // The max of an empty column is nil, which is not the Float col_max promises.
    let empty = Table::new(["a"], vec![]).unwrap();
    let error = bl.col_max(empty, "a").unwrap_err();
    assert_eq!(
        error.to_string(),
        "ReturnTypeError: col_max returned Nil, not Float"
    );
    // An error from the call itself comes through as it is.
    assert_eq!(bl.len(42).unwrap_err().kind, "TypeError");
}

#[test]
fn an_error_names_its_kind_once() {
    let bl = Session::new().unwrap();
    for error in [
        bl.eval("gc_content(42)").unwrap_err(),
        bl.call("gc_content", args![42]).unwrap_err(),
    ] {
        let text = error.to_string();
        assert_eq!(text.matches("TypeError").count(), 1, "{text}");
        assert!(text.starts_with("TypeError: "), "{text}");
        let _: &dyn std::error::Error = &error;
    }
    assert_eq!(Error::new("IOError", "gone").to_string(), "IOError: gone");
}

#[test]
fn printing_goes_to_the_output_and_survives_an_error() {
    let bl = Session::new().unwrap();
    let printed = Arc::new(Mutex::new(String::new()));
    let sink = printed.clone();
    bl.set_output(Some(move |text: &str| sink.lock().unwrap().push_str(text)));
    bl.eval(r#"println("hello")"#).unwrap();
    assert_eq!(*printed.lock().unwrap(), "hello\n");
    printed.lock().unwrap().clear();
    let error = bl.eval("println(\"before\")\nnope()").unwrap_err();
    assert_eq!(error.kind, "NameError");
    assert_eq!(*printed.lock().unwrap(), "before\n");
    bl.println(args!["hello", 1]).unwrap();
    assert!(printed.lock().unwrap().ends_with("hello 1\n"));
}

#[test]
fn deep_recursion_is_an_error_not_a_crash() {
    let bl = Session::new().unwrap();
    bl.eval("fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }")
        .unwrap();
    assert_eq!(bl.eval("depth(500)").unwrap(), Value::Int(500));
    assert_eq!(bl.eval("depth(100000)").unwrap_err().kind, "RecursionLimit");
}

#[test]
fn a_call_can_be_interrupted_from_another_thread() {
    let bl = Session::new().unwrap();
    let result = std::thread::scope(|scope| {
        let running = scope.spawn(|| bl.eval("let n = 0\nwhile true { n = n + 1 }"));
        std::thread::sleep(Duration::from_millis(300));
        bl.interrupt();
        running.join().unwrap()
    });
    assert!(result.unwrap_err().is_interrupted());
    assert_eq!(bl.eval("1 + 1").unwrap(), Value::Int(2));
}

#[test]
fn eval_timeout_stops_a_long_call() {
    let bl = Session::new().unwrap();
    let start = Instant::now();
    let error = bl
        .eval_timeout("while true { }", Duration::from_millis(200))
        .unwrap_err();
    assert!(error.is_interrupted(), "{error}");
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(
        bl.eval_timeout("2 * 21", Duration::from_secs(60)).unwrap(),
        Value::Int(42)
    );
}

#[test]
fn threads_take_turns_on_one_session() {
    let bl = Session::new().unwrap();
    bl.eval("let total = 0").unwrap();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..25 {
                    bl.eval("total = total + 1").unwrap();
                }
            });
        }
    });
    assert_eq!(bl.get("total").unwrap(), Value::Int(100));
}

#[test]
fn work_too_large_for_memory_is_an_error() {
    let bl = Session::new().unwrap();
    assert_eq!(
        bl.eval("zeros(100000000, 100000000)").unwrap_err().kind,
        "MemoryError"
    );
    assert_eq!(bl.eval("3").unwrap(), Value::Int(3));
}

#[test]
fn the_engine_lists_its_builtins_and_version() {
    assert!(Session::builtin_names().iter().any(|n| n == "gc_content"));
    assert_eq!(Session::version(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn a_table_keeps_its_dictionary_between_calls() {
    let bl = Session::new().unwrap();
    let t = Table::new(["code", "group"], vec![args![1, "a"], args![99, "b"]]).unwrap();
    // 99 declared missing in one call, the mean taken in another: the table
    // that came back must still say so, or the mean is 50.
    let marked = bl.set_missing(t, "code", args![99]).unwrap();
    assert!(marked.meta.is_some());
    assert_eq!(bl.col_mean(marked.clone(), "code").unwrap(), 1.0);

    // Labels and the measurement level come back too.
    let labelled = bl
        .set_measure(
            bl.set_var_label_with(marked.clone(), "code", args!["Code"])
                .unwrap(),
            "group",
            "nominal",
        )
        .unwrap();
    let entry = bl.col_meta(labelled.clone(), "code").unwrap();
    assert_eq!(entry.get("label"), Some(&Value::from("Code")));

    // A column dropped in Rust takes its entry with it; the rest stay.
    let mut fewer = labelled;
    fewer.columns.truncate(1);
    for row in &mut fewer.rows {
        row.truncate(1);
    }
    assert_eq!(bl.col_mean(fewer, "code").unwrap(), 1.0);
}
