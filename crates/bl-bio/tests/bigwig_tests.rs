//! The bigWig reader is our own, so that reading one needs no C library and
//! no async runtime. It is tested against files written by `bigtools`, the
//! reference Rust implementation (see `tests/data/bigwig/README.md`): an
//! independent writer, with the bedGraph they were made from as the answer.

use std::path::{Path, PathBuf};

use bl_bio::bigwig::{bigwig_stream, read_bigwig};
use bl_core::value::Value;

type Interval = (String, i64, i64, f64);

/// A base of chr2 that lies inside one interval of the fixture.
const POINT: i64 = 31130;

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/data/bigwig")
        .join(name)
}

fn s(path: &Path) -> String {
    path.to_str().unwrap().to_string()
}

/// The intervals the fixtures were written from.
fn truth() -> Vec<Interval> {
    std::fs::read_to_string(data("track.bedGraph"))
        .unwrap()
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            (
                fields[0].to_string(),
                fields[1].parse().unwrap(),
                fields[2].parse().unwrap(),
                fields[3].parse().unwrap(),
            )
        })
        .collect()
}

fn interval(chrom: &Value, start: &Value, end: &Value, value: &Value) -> Interval {
    match (chrom, start, end, value) {
        (Value::Str(c), Value::Int(s), Value::Int(e), Value::Float(v)) => (c.clone(), *s, *e, *v),
        other => panic!("unexpected row {other:?}"),
    }
}

fn rows(value: Value) -> Vec<Interval> {
    let Value::Table(table) = value else {
        panic!("expected a table, got {}", value.type_of())
    };
    assert_eq!(table.columns, ["chrom", "start", "end", "value"]);
    table
        .rows
        .iter()
        .map(|row| interval(&row[0], &row[1], &row[2], &row[3]))
        .collect()
}

fn streamed(value: Value) -> Vec<Interval> {
    let Value::Stream(stream) = value else {
        panic!("expected a stream, got {}", value.type_of())
    };
    std::iter::from_fn(|| stream.next())
        .map(|item| {
            let Value::Record(record) = item else {
                panic!("expected a record")
            };
            interval(
                &record["chrom"],
                &record["start"],
                &record["end"],
                &record["value"],
            )
        })
        .collect()
}

#[test]
fn a_whole_file_reads_back_every_interval_that_was_written() {
    let truth = truth();
    assert_eq!(truth.len(), 6500);
    for name in ["track.bw", "track_uncompressed.bw"] {
        let path = s(&data(name));
        // Values are stored as 32-bit floats; the fixture's are eighths,
        // which survive that exactly.
        assert_eq!(rows(read_bigwig(&path, None).unwrap()), truth, "{name}");
        assert_eq!(
            streamed(bigwig_stream(&path, None).unwrap()),
            truth,
            "{name}"
        );
    }
}

#[test]
fn a_region_holds_exactly_the_intervals_that_overlap_it() {
    let truth = truth();
    // Regions as a user writes them: 1-based, both ends included. The
    // intervals are 0-based with the end excluded, so base `b` of a region
    // is inside an interval when start < b <= end.
    for (region, chrom, first, last) in [
        ("chr1:1-500", "chr1", 1i64, 500i64),
        ("chr1:100,000-100,400", "chr1", 100_000, 100_400),
        // One base, inside the 600th interval of chr2.
        ("chr2:31130-31130", "chr2", POINT, POINT),
        ("chrM:1-100000", "chrM", 1, 100_000),
        ("chr1:150000-400000", "chr1", 150_000, 400_000),
        ("chr2", "chr2", 1, i64::MAX),
    ] {
        let expected: Vec<Interval> = truth
            .iter()
            .filter(|(c, start, end, _)| c == chrom && *start < last && *end >= first)
            .cloned()
            .collect();
        for name in ["track.bw", "track_uncompressed.bw"] {
            let path = s(&data(name));
            assert_eq!(
                rows(read_bigwig(&path, Some(region)).unwrap()),
                expected,
                "{name} {region}"
            );
            assert_eq!(
                streamed(bigwig_stream(&path, Some(region)).unwrap()),
                expected,
                "{name} {region}"
            );
        }
    }
    // The one-base case must be asking about a base that has a value.
    assert_eq!(
        truth
            .iter()
            .filter(|(c, start, end, _)| c == "chr2" && *start < POINT && *end >= POINT)
            .count(),
        1
    );
    // Past the last interval of a sequence: nothing, not an error.
    assert_eq!(
        rows(read_bigwig(&s(&data("track.bw")), Some("chrM:900000-900100")).unwrap()),
        vec![]
    );
}

#[test]
fn mistakes_are_named() {
    let path = s(&data("track.bw"));
    let message =
        |result: bl_core::error::Result<Value>| result.err().expect("an error").to_string();

    let wrong_name = message(read_bigwig(&path, Some("1:1-100")));
    assert!(wrong_name.contains("calls it 'chr1'"), "{wrong_name}");
    let unknown = message(bigwig_stream(&path, Some("chr9:1-100")));
    assert!(
        unknown.contains("no sequence named 'chr9'") && unknown.contains("chr1"),
        "{unknown}"
    );
    let missing = message(read_bigwig(&s(&data("absent.bw")), None));
    assert!(missing.to_lowercase().contains("not found"), "{missing}");

    let wrong_format = message(read_bigwig(&s(&data("track.bedGraph")), None));
    assert!(wrong_format.contains("not a bigWig"), "{wrong_format}");
}

#[test]
fn a_file_cut_short_is_an_error_and_never_a_panic() {
    let bytes = std::fs::read(data("track.bw")).unwrap();
    let dir = std::env::temp_dir().join(format!("biolang_bigwig_cut_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Every way of losing the tail: mid-header, mid-data, mid-index.
    for keep in [10, 63, 64, 200, bytes.len() / 3, bytes.len() / 2] {
        let cut = dir.join(format!("cut_{keep}.bw"));
        std::fs::write(&cut, &bytes[..keep]).unwrap();
        let result = read_bigwig(&s(&cut), None);
        assert!(
            result.is_err(),
            "{keep} of {} bytes read as a whole file",
            bytes.len()
        );
    }
    // The end of the file holds the zoomed-out summaries, which a read of the
    // intervals does not use: losing only those loses no interval.
    let cut = dir.join("cut_tail.bw");
    std::fs::write(&cut, &bytes[..bytes.len() - 100]).unwrap();
    if let Ok(table) = read_bigwig(&s(&cut), None) {
        assert_eq!(rows(table), truth());
    }
    // And damage in the middle: every byte of the index region flipped in turn
    // would take too long, so a spread of them.
    for at in (0..bytes.len()).step_by(bytes.len() / 97) {
        let mut damaged = bytes.clone();
        damaged[at] ^= 0xFF;
        let path = dir.join("damaged.bw");
        std::fs::write(&path, &damaged).unwrap();
        let _ = read_bigwig(&s(&path), None);
        let _ = read_bigwig(&s(&path), Some("chr1:1-5000"));
    }
}

#[test]
fn the_builtins_take_a_region_like_the_other_readers() {
    let path = s(&data("track.bw"));
    let call = |name: &str, second: Option<Value>| {
        let mut args = vec![Value::Str(path.clone())];
        args.extend(second);
        bl_bio::call_bio_builtin(name, args)
    };
    assert_eq!(rows(call("read_bigwig", None).unwrap()).len(), 6500);
    let region = rows(call("read_bigwig", Some(Value::Str("chrM".into()))).unwrap());
    assert_eq!(region.len(), 300);
    assert_eq!(
        streamed(call("bigwig", Some(Value::Str("chrM".into()))).unwrap()),
        region
    );
    assert_eq!(streamed(call("bigwig", None).unwrap()).len(), 6500);
    let typo = call("read_bigwig", Some(Value::Int(4)))
        .err()
        .unwrap()
        .to_string();
    assert!(typo.contains("second argument"), "{typo}");
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn scratch(name: &str, bytes: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("biolang_bigwig_bad_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    s(&path)
}

#[test]
fn an_index_that_points_back_at_itself_is_refused_at_once() {
    // The R-tree's root is 48 bytes into the index. Make its first child the
    // root itself: a walk that only counts its steps follows the loop for
    // millions of reads before it gives up.
    let mut bytes = std::fs::read(data("track.bw")).unwrap();
    let root = u64_at(&bytes, 24) as usize + 48;
    assert_eq!(bytes[root], 0, "the fixture's root should be an inner node");
    let first_child = root + 4 + 16;
    bytes[first_child..first_child + 8].copy_from_slice(&(root as u64).to_le_bytes());
    let path = scratch("loop.bw", &bytes);

    let started = std::time::Instant::now();
    for region in [None, Some("chr1:1-500")] {
        let error = read_bigwig(&path, region)
            .err()
            .expect("an error")
            .to_string();
        assert!(error.contains("loops back on itself"), "{error}");
    }
    assert!(
        started.elapsed().as_secs() < 5,
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn a_block_larger_than_the_file_says_it_can_be_is_an_error_not_a_short_read() {
    // The header states the largest size a block inflates to. With that set
    // below what the blocks really hold, every block is too large: the read
    // must say so, not hand back whatever fitted.
    let mut bytes = std::fs::read(data("track.bw")).unwrap();
    bytes[52..56].copy_from_slice(&64u32.to_le_bytes());
    let path = scratch("small_buffer.bw", &bytes);
    let error = read_bigwig(&path, None)
        .err()
        .expect("an error")
        .to_string();
    assert!(error.contains("larger than"), "{error}");
}

#[test]
fn a_stream_that_has_ended_stays_ended() {
    let path = s(&data("track.bw"));
    let Value::Stream(stream) = bigwig_stream(&path, Some("chrM:1-50")).unwrap() else {
        panic!("expected a stream")
    };
    while stream.next().is_some() {}
    assert!(stream.next().is_none());
    assert!(stream.next().is_none());
}
