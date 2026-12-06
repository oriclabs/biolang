use bl_bio::intervals::call_interval_builtin;
use bl_core::value::{Table, Value};

fn make_bed_table(intervals: &[(&str, i64, i64)]) -> Value {
    let columns = vec!["chrom".to_string(), "start".to_string(), "end".to_string()];
    let rows: Vec<Vec<Value>> = intervals
        .iter()
        .map(|(c, s, e)| vec![Value::Str(c.to_string()), Value::Int(*s), Value::Int(*e)])
        .collect();
    Value::Table(Table::new(columns, rows))
}

#[test]
fn test_intersect() {
    let a = make_bed_table(&[("chr1", 100, 200), ("chr1", 300, 400), ("chr2", 100, 200)]);
    let b = make_bed_table(&[("chr1", 150, 250), ("chr2", 500, 600)]);
    let result = call_interval_builtin("intersect", vec![a, b]).unwrap();
    if let Value::Table(t) = result {
        assert_eq!(t.num_rows(), 1);
        assert_eq!(t.rows[0][1], Value::Int(100));
    } else {
        panic!("expected Table");
    }
}

#[test]
fn test_merge_intervals() {
    let t = make_bed_table(&[
        ("chr1", 100, 200),
        ("chr1", 150, 300),
        ("chr1", 500, 600),
        ("chr2", 100, 200),
    ]);
    let result = call_interval_builtin("merge_intervals", vec![t]).unwrap();
    if let Value::Table(t) = result {
        assert_eq!(t.num_rows(), 3);
        assert_eq!(t.rows[0][2], Value::Int(300));
    } else {
        panic!("expected Table");
    }
}

#[test]
fn test_subtract() {
    let a = make_bed_table(&[("chr1", 100, 200), ("chr1", 300, 400)]);
    let b = make_bed_table(&[("chr1", 150, 250)]);
    let result = call_interval_builtin("subtract", vec![a, b]).unwrap();
    if let Value::Table(t) = result {
        assert_eq!(t.num_rows(), 1);
        assert_eq!(t.rows[0][1], Value::Int(300));
    } else {
        panic!("expected Table");
    }
}

#[test]
fn test_closest() {
    let a = make_bed_table(&[("chr1", 100, 200)]);
    let b = make_bed_table(&[("chr1", 500, 600), ("chr1", 300, 400)]);
    let result = call_interval_builtin("closest", vec![a, b]).unwrap();
    if let Value::Table(t) = result {
        assert_eq!(t.num_rows(), 1);
        assert_eq!(t.rows[0][3], Value::Int(200));
    } else {
        panic!("expected Table");
    }
}

#[test]
fn test_flank() {
    let t = make_bed_table(&[("chr1", 1000, 2000)]);
    let result = call_interval_builtin("flank", vec![t, Value::Int(500)]).unwrap();
    if let Value::Table(t) = result {
        assert_eq!(t.num_rows(), 2);
        assert_eq!(t.rows[0][1], Value::Int(500));
        assert_eq!(t.rows[0][2], Value::Int(1000));
        assert_eq!(t.rows[1][1], Value::Int(2000));
        assert_eq!(t.rows[1][2], Value::Int(2500));
    } else {
        panic!("expected Table");
    }
}

// ── warnings for inputs that cannot mean what was intended ──────────

fn named(chrom_column: &str, rows: &[(&str, i64, i64)]) -> bl_core::value::Table {
    bl_core::value::Table::new(
        vec![
            chrom_column.to_string(),
            "start".to_string(),
            "end".to_string(),
        ],
        rows.iter()
            .map(|(c, s, e)| vec![Value::Str(c.to_string()), Value::Int(*s), Value::Int(*e)])
            .collect(),
    )
}

fn warnings(a: &bl_core::value::Table, b: &bl_core::value::Table) -> Vec<String> {
    bl_bio::intervals::mismatch_warnings("intersect", a, 0, b, 0)
}

#[test]
fn a_chr_prefix_on_one_side_only_is_warned_about() {
    let with = named(
        "chrom",
        &[
            ("chr1", 0, 10),
            ("chr2", 5, 9),
            ("chrX", 1, 2),
            ("chrY", 1, 2),
        ],
    );
    let without = named("chrom", &[("1", 0, 10), ("X", 3, 4)]);
    let found = warnings(&with, &without);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("chr1, chr2, chrX, ..."), "{}", found[0]);
    assert!(found[0].contains("the second has 1, X."), "{}", found[0]);
    assert!(found[0].contains("strip_chr()"), "{}", found[0]);
    assert_eq!(warnings(&without, &with).len(), 1);
}

#[test]
fn tables_that_agree_or_merely_differ_are_not_warned_about() {
    let a = named("chrom", &[("chr1", 0, 10), ("chr2", 0, 10)]);
    // Shares a name.
    assert!(warnings(&a, &named("chrom", &[("chr2", 0, 5), ("chrM", 0, 5)])).is_empty());
    // About different chromosomes altogether: no overlap, and no mistake.
    assert!(warnings(&a, &named("chrom", &[("chr7", 0, 5)])).is_empty());
    assert!(warnings(&a, &named("chrom", &[("7", 0, 5)])).is_empty());
    // One name agrees and another differs only by prefix: the data are mixed, not mismatched.
    assert!(warnings(&a, &named("chrom", &[("chr1", 0, 5), ("2", 0, 5)])).is_empty());
    // Nothing to compare.
    assert!(warnings(&a, &named("chrom", &[])).is_empty());
}

#[test]
fn bed_columns_against_gff_columns_are_warned_about() {
    let bed = named("chrom", &[("chr1", 99, 200)]);
    let gff = named("seqid", &[("chr1", 100, 200)]);
    let found = warnings(&bed, &gff);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("first table has BED columns and the second has GFF columns"),
        "{}",
        found[0]
    );
    assert!(found[0].contains("off by one"), "{}", found[0]);
    assert!(warnings(&gff, &bed)[0].contains("first table has GFF columns"));
    assert!(warnings(&gff, &gff).is_empty());
    assert!(warnings(&bed, &bed).is_empty());
    // Both mistakes at once are both reported.
    assert_eq!(warnings(&bed, &named("seqid", &[("1", 100, 200)])).len(), 2);
}

#[test]
fn the_two_names_of_the_mitochondrion_are_recognised_as_one() {
    let ucsc = named("chrom", &[("chrM", 0, 100)]);
    let ensembl = named("chrom", &[("MT", 0, 100)]);
    let found = warnings(&ucsc, &ensembl);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("chrM") && found[0].contains("MT"),
        "{}",
        found[0]
    );
}
