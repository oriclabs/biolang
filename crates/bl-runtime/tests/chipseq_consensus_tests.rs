use bl_core::value::{Table, Value};
use bl_runtime::chipseq::call_chipseq_builtin;

fn peak_table(rows: &[(&str, i64, i64)]) -> Value {
    Value::Table(Table::new(
        vec!["chrom".to_string(), "start".to_string(), "end".to_string()],
        rows.iter()
            .map(|(chrom, start, end)| {
                vec![
                    Value::Str((*chrom).to_string()),
                    Value::Int(*start),
                    Value::Int(*end),
                ]
            })
            .collect(),
    ))
}

#[test]
fn consensus_counts_sample_support_after_unioning_overlaps() {
    let first = peak_table(&[("chr1", 0, 10), ("chr1", 100, 110)]);
    let second = peak_table(&[("chr1", 5, 15), ("chr1", 200, 210)]);
    let Value::Table(result) = call_chipseq_builtin(
        "consensus_peaks",
        vec![Value::List(vec![first, second].into()), Value::Int(2)],
    )
    .unwrap() else {
        panic!("consensus did not return a table")
    };
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.rows[0][0], Value::Str("chr1".to_string()));
    assert_eq!(result.rows[0][1], Value::Int(0));
    assert_eq!(result.rows[0][2], Value::Int(15));
    assert_eq!(result.rows[0][3], Value::Int(2));
}

fn membership(sets: Vec<(&str, Value)>, options: Option<Value>) -> Table {
    let record = Value::Record(
        sets.into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect::<bl_core::value::RecordMap>()
            .into(),
    );
    let mut args = vec![record];
    args.extend(options);
    match call_chipseq_builtin("interval_membership", args).unwrap() {
        Value::Table(t) => t,
        _ => panic!("expected a table"),
    }
}

/// As ChIPpeakAnno's findOverlapsOfPeaks counts with connectedPeaks = "merge":
/// connected peaks are one region however many they hold, and peaks that only
/// touch join too, as GRanges' reduce() joins them.
#[test]
fn interval_membership_counts_each_connected_cluster_once() {
    let a = peak_table(&[("chr1", 0, 10), ("chr1", 30, 40), ("chr2", 0, 5)]);
    let b = peak_table(&[("chr1", 5, 12), ("chr1", 20, 30), ("chr1", 50, 60)]);
    let c = peak_table(&[("chr1", 8, 9), ("chr1", 11, 25)]);
    let t = membership(
        vec![("a", a.clone()), ("b", b.clone()), ("c", c.clone())],
        None,
    );
    assert_eq!(
        t.columns,
        [
            "chrom",
            "start",
            "end",
            "a",
            "b",
            "c",
            "n_sets",
            "n_intervals"
        ]
    );
    let rows: Vec<String> = t
        .rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    // 0-12, 11-25 and 20-30 overlap, and 30-40 touches 20-30: one region.
    assert_eq!(
        rows,
        [
            "chr1 0 40 true true true 3 6",
            "chr1 50 60 false true false 1 1",
            "chr2 0 5 true false false 1 1",
        ]
    );
    let apart = membership(
        vec![("a", a), ("b", b), ("c", c)],
        Some(Value::Record(
            [("touching".to_string(), Value::Bool(false))]
                .into_iter()
                .collect::<bl_core::value::RecordMap>()
                .into(),
        )),
    );
    assert_eq!(
        apart.rows.len(),
        4,
        "30-40 stays apart when touching is false"
    );
    assert_eq!(apart.rows[1][1], Value::Int(30));
    let error = call_chipseq_builtin("interval_membership", vec![peak_table(&[])]).unwrap_err();
    assert!(
        error.message.contains("Record of tables"),
        "{}",
        error.message
    );
}
