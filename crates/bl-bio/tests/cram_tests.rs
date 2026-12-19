//! CRAM files read against htslib, which wrote them (see
//! fixtures/cram/make_fixtures.py): every field of every read as samtools
//! prints it, and the reads samtools returns for each region.

use std::path::PathBuf;

use bl_bio::cram::{cram_stream, read_cram, CramOptions};
use bl_core::value::{Table, Value};

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/cram/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn with_reference(region: Option<&str>) -> CramOptions {
    CramOptions {
        reference: Some(fixture("ref.fa")),
        region: region.map(str::to_string),
    }
}

fn table(value: Value) -> Table {
    match value {
        Value::Table(t) => t,
        other => panic!("expected a table, got {}", other.type_of()),
    }
}

fn cell(value: &Value) -> String {
    match value {
        Value::Str(s) => s.clone(),
        Value::Int(n) => n.to_string(),
        other => panic!("unexpected cell {other:?}"),
    }
}

fn rows(table: &Table) -> Vec<Vec<String>> {
    table
        .rows
        .iter()
        // The SAM fields; the flag and position fields after them are
        // computed from these.
        .map(|row| row.iter().take(11).map(cell).collect())
        .collect()
}

/// samtools view's lines, the first eleven fields, with "=" for "the same
/// sequence" spelled out as read_bam spells it.
fn expected() -> Vec<Vec<String>> {
    std::fs::read_to_string(fixture("expected.sam"))
        .unwrap()
        .lines()
        .map(|line| {
            let mut fields: Vec<String> = line.split('\t').take(11).map(str::to_string).collect();
            if fields[6] == "=" {
                fields[6] = fields[2].clone();
            }
            fields
        })
        .collect()
}

fn message(result: bl_core::error::Result<Value>) -> String {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.message,
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("biolang_cram_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn every_version_reads_as_htslib_wrote_it() {
    let want = expected();
    assert_eq!(want.len(), 470);
    for name in ["v30.cram", "v31.cram", "multiref.cram"] {
        let t = table(read_cram(&fixture(name), &with_reference(None)).unwrap());
        assert_eq!(
            t.columns[..11],
            [
                "qname", "flag", "rname", "pos", "mapq", "cigar", "rnext", "pnext", "tlen", "seq",
                "qual"
            ]
        );
        assert_eq!(t.columns, bl_core::value::ALIGNED_READ_FIELDS);
        let got = rows(&t);
        assert_eq!(got.len(), want.len(), "{name}");
        for (i, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{name}, read {}", i + 1);
        }
    }
}

#[test]
fn a_file_carrying_its_bases_needs_no_reference() {
    let want = expected();
    for name in ["embedded.cram", "noref.cram", "multiref_noref.cram"] {
        let t = table(read_cram(&fixture(name), &CramOptions::default()).unwrap());
        assert_eq!(rows(&t), want, "{name}");
    }
}

#[test]
fn a_region_holds_the_reads_samtools_returns() {
    let regions: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("regions.json")).unwrap()).unwrap();
    for name in [
        "v30.cram",
        "v31.cram",
        "noref.cram",
        "multiref.cram",
        "multiref_noref.cram",
    ] {
        let options = |region: &str| CramOptions {
            reference: (!name.contains("noref")).then(|| fixture("ref.fa")),
            region: Some(region.to_string()),
        };
        for (region, reads) in regions.as_object().unwrap() {
            let t = table(read_cram(&fixture(name), &options(region)).unwrap());
            let got: Vec<String> = t
                .rows
                .iter()
                .map(|row| format!("{}\t{}", cell(&row[0]), cell(&row[1])))
                .collect();
            let want: Vec<String> = reads
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r.as_str().unwrap().to_string())
                .collect();
            assert_eq!(got, want, "{name} {region}");
        }
    }
}

#[test]
fn a_stream_yields_the_rows_the_table_holds() {
    for region in [None, Some("chr1:5000-9000")] {
        let t = table(read_cram(&fixture("v31.cram"), &with_reference(region)).unwrap());
        let Value::Stream(stream) =
            cram_stream(&fixture("v31.cram"), &with_reference(region)).unwrap()
        else {
            panic!("expected a stream")
        };
        let streamed: Vec<Vec<String>> = stream
            .collect_all()
            .iter()
            .map(|record| match record {
                Value::Record(r) => t
                    .columns
                    .iter()
                    .take(11)
                    .map(|c| cell(r.get(c).unwrap()))
                    .collect(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(streamed, rows(&t), "{region:?}");
    }
}

#[test]
fn a_missing_or_wrong_reference_is_explained() {
    // None given: the table and the stream both say what to pass.
    for result in [
        read_cram(&fixture("v30.cram"), &CramOptions::default()),
        cram_stream(&fixture("v30.cram"), &CramOptions::default()),
        read_cram(&fixture("multiref.cram"), &CramOptions::default()),
    ] {
        let m = message(result);
        assert!(
            m.contains("reference genome") && m.contains("reference:"),
            "{m}"
        );
    }

    // The same names and lengths with one base changed: the MD5 check.
    let dir = scratch("wrong_ref");
    let reference = std::fs::read_to_string(fixture("ref.fa")).unwrap();
    let at = reference.find('\n').unwrap() + 100;
    let mut changed = reference.into_bytes();
    changed[at] = if changed[at] == b'A' { b'C' } else { b'A' };
    let wrong = dir.join("wrong.fa");
    std::fs::write(&wrong, &changed).unwrap();
    std::fs::copy(fixture("ref.fa.fai"), dir.join("wrong.fa.fai")).unwrap();
    let options = CramOptions {
        reference: Some(wrong.to_str().unwrap().to_string()),
        region: None,
    };
    let m = message(read_cram(&fixture("v30.cram"), &options));
    assert!(m.contains("does not match") && m.contains("MD5"), "{m}");

    // A reference without one of the file's sequences names it.
    let chr1_only = dir.join("chr1.fa");
    let text = std::fs::read_to_string(fixture("ref.fa")).unwrap();
    let chr1: String = text.split('>').nth(1).map(|s| format!(">{s}")).unwrap();
    std::fs::write(&chr1_only, &chr1).unwrap();
    let fai = std::fs::read_to_string(fixture("ref.fa.fai")).unwrap();
    std::fs::write(
        dir.join("chr1.fa.fai"),
        fai.lines().next().unwrap().to_string() + "\n",
    )
    .unwrap();
    let options = CramOptions {
        reference: Some(chr1_only.to_str().unwrap().to_string()),
        region: None,
    };
    let m = message(read_cram(&fixture("v30.cram"), &options));
    assert!(m.contains("no sequence chr2"), "{m}");

    // A reference without its .fai.
    let unindexed = dir.join("plain.fa");
    std::fs::copy(fixture("ref.fa"), &unindexed).unwrap();
    let options = CramOptions {
        reference: Some(unindexed.to_str().unwrap().to_string()),
        region: None,
    };
    let m = message(read_cram(&fixture("v30.cram"), &options));
    assert!(m.contains("index_file"), "{m}");
}

#[test]
fn other_files_regions_and_names_are_checked() {
    let m = message(read_cram(&fixture("ref.fa"), &CramOptions::default()));
    assert!(m.contains("not a CRAM"), "{m}");
    // CRAM 2.1, which htslib still writes on request, is refused by name
    // with the command that converts it.
    let dir = scratch("old_version");
    let old = dir.join("old.cram");
    let mut bytes = std::fs::read(fixture("v30.cram")).unwrap();
    bytes[4..6].copy_from_slice(&[2, 1]);
    std::fs::write(&old, &bytes).unwrap();
    let m = message(read_cram(old.to_str().unwrap(), &with_reference(None)));
    assert!(m.contains("CRAM 2.1") && m.contains("version=3.0"), "{m}");
    let dir = scratch("no_crai");
    let sam = dir.join("reads.sam");
    std::fs::write(&sam, "@HD\tVN:1.6\n").unwrap();
    let m = message(read_cram(sam.to_str().unwrap(), &CramOptions::default()));
    assert!(m.contains("read_sam"), "{m}");

    // A region needs the .crai.
    let copy = dir.join("v30.cram");
    std::fs::copy(fixture("v30.cram"), &copy).unwrap();
    let options = CramOptions {
        reference: Some(fixture("ref.fa")),
        region: Some("chr1:1-100".into()),
    };
    let m = message(read_cram(copy.to_str().unwrap(), &options));
    assert!(m.contains(".crai") && m.contains("samtools index"), "{m}");

    // A name the file does not have, and the mitochondrion's other name.
    let m = message(read_cram(
        &fixture("v30.cram"),
        &with_reference(Some("chr9:1-10")),
    ));
    assert!(m.contains("no sequence named 'chr9'"), "{m}");
    let m = message(read_cram(&fixture("v30.cram"), &with_reference(Some("MT"))));
    assert!(m.contains("chrM"), "{m}");
}

#[test]
fn damage_is_an_error_never_a_crash() {
    // Cut short or overwritten anywhere, a file reads as an error or a
    // table. A panic here would take the whole program down.
    for name in ["v30.cram", "v31.cram", "noref.cram"] {
        let whole = std::fs::read(fixture(name)).unwrap();
        let dir = scratch(&format!("damage_{}", name.replace('.', "_")));
        let path = dir.join(name);
        let path = path.to_str().unwrap();
        let options = CramOptions {
            reference: (name != "noref.cram").then(|| fixture("ref.fa")),
            region: None,
        };
        for end in (0..whole.len()).step_by(1499) {
            std::fs::write(path, &whole[..end]).unwrap();
            let _ = read_cram(path, &options);
        }
        for at in (0..whole.len()).step_by(211) {
            let mut damaged = whole.clone();
            for b in damaged.iter_mut().skip(at).take(8) {
                *b ^= 0xA5;
            }
            std::fs::write(path, &damaged).unwrap();
            let _ = read_cram(path, &options);
        }
    }
}

#[test]
fn a_region_reads_only_the_containers_the_index_points_to() {
    // Damage every container holding chr2: a chr1 region still reads, so
    // it never touched them; the whole file does not.
    let index = noodles_cram::crai::fs::read(fixture("v30.cram.crai")).unwrap();
    let mut bytes = std::fs::read(fixture("v30.cram")).unwrap();
    for entry in index
        .iter()
        .filter(|e| e.reference_sequence_id() == Some(1))
    {
        let at = entry.offset() as usize + entry.landmark() as usize + 20;
        for b in bytes.iter_mut().skip(at).take(16) {
            *b ^= 0xFF;
        }
    }
    let dir = scratch("skip");
    let path = dir.join("v30.cram");
    std::fs::write(&path, &bytes).unwrap();
    std::fs::copy(fixture("v30.cram.crai"), dir.join("v30.cram.crai")).unwrap();
    let path = path.to_str().unwrap();

    let region = table(read_cram(path, &with_reference(Some("chr1:5000-9000"))).unwrap());
    let whole = table(
        read_cram(
            &fixture("v30.cram"),
            &with_reference(Some("chr1:5000-9000")),
        )
        .unwrap(),
    );
    assert_eq!(rows(&region), rows(&whole));
    assert!(read_cram(path, &with_reference(None)).is_err());
    assert!(read_cram(path, &with_reference(Some("chr2"))).is_err());
}

fn record(pairs: &[(&str, &str)]) -> Value {
    let mut fields = bl_core::value::RecordMap::new();
    for (key, value) in pairs {
        fields.insert(key.to_string(), Value::Str(value.to_string()));
    }
    Value::Record(fields.into())
}

#[test]
fn the_builtins_take_a_region_or_a_record_of_options() {
    use bl_bio::call_bio_builtin;
    let path = Value::Str(fixture("v31.cram"));
    let reference = fixture("ref.fa");
    let want = table(
        read_cram(
            &fixture("v31.cram"),
            &with_reference(Some("chr2:3100-3300")),
        )
        .unwrap(),
    );

    let got = table(
        call_bio_builtin(
            "read_cram",
            vec![
                path.clone(),
                record(&[("reference", &reference), ("region", "chr2:3100-3300")]),
            ],
        )
        .unwrap(),
    );
    assert_eq!(rows(&got), rows(&want));

    // A file carrying its bases reads with only a region.
    let noref = table(
        call_bio_builtin(
            "read_cram",
            vec![
                Value::Str(fixture("noref.cram")),
                Value::Str("chr2:3100-3300".into()),
            ],
        )
        .unwrap(),
    );
    assert_eq!(rows(&noref), rows(&want));

    // cram() is a stream unless asked for a table.
    let options = record(&[("reference", &reference)]);
    assert!(matches!(
        call_bio_builtin("cram", vec![path.clone(), options.clone()]).unwrap(),
        Value::Stream(_)
    ));
    let mut as_table = bl_core::value::RecordMap::new();
    as_table.insert("reference".into(), Value::Str(reference.clone()));
    as_table.insert("table".into(), Value::Bool(true));
    let t = table(
        call_bio_builtin("cram", vec![path.clone(), Value::Record(as_table.into())]).unwrap(),
    );
    assert_eq!(t.rows.len(), 470);

    let m = message(call_bio_builtin(
        "read_cram",
        vec![path.clone(), record(&[("refrence", "x")])],
    ));
    assert!(m.contains("no option 'refrence'"), "{m}");
    let m = message(call_bio_builtin("read_cram", vec![path, Value::Int(3)]));
    assert!(m.contains("second argument"), "{m}");
}

#[test]
fn a_cram_given_to_read_bam_is_pointed_to_read_cram() {
    for func in ["read_bam", "bam"] {
        let m = message(bl_bio::call_bio_builtin(
            func,
            vec![Value::Str(fixture("v30.cram"))],
        ));
        assert!(m.contains("read_cram"), "{func}: {m}");
    }
}

/// gc_bias reads SAM and CRAM as well as BAM, and the same reads give the
/// same table whichever file holds them.
#[test]
fn gc_bias_reads_sam_and_cram() {
    let gc = |name: &str| {
        table(bl_bio::call_bio_builtin("gc_bias", vec![Value::Str(fixture(name))]).unwrap())
    };
    let from_sam = gc("expected.sam");
    assert!(!from_sam.rows.is_empty());
    let total: i64 = from_sam
        .rows
        .iter()
        .map(|row| match &row[1] {
            Value::Int(n) => *n,
            other => panic!("{other:?}"),
        })
        .sum();
    assert!(total > 0);
    assert_eq!(gc("embedded.cram").rows, from_sam.rows);
}

/// The SAM text a program that shows SAM is given: the header, then each
/// read as samtools view writes it (its eleven fields; "=" kept as SAM has it).
#[test]
fn as_sam_text_as_samtools_writes_it() {
    use bl_bio::cram::cram_sam_text;
    let want: Vec<Vec<String>> = std::fs::read_to_string(fixture("expected.sam"))
        .unwrap()
        .lines()
        .map(|l| l.split('\t').take(11).map(str::to_string).collect())
        .collect();
    for (name, options) in [
        ("v31.cram", with_reference(None)),
        ("embedded.cram", CramOptions::default()),
    ] {
        let (text, n, all, problem) = cram_sam_text(&fixture(name), &options, 0).unwrap();
        assert_eq!((n, all, problem), (want.len(), true, None), "{name}");
        assert!(text.starts_with("@"), "{name}: a header first");
        let got: Vec<Vec<String>> = text
            .lines()
            .filter(|l| !l.starts_with('@'))
            .map(|l| l.split('\t').take(11).map(str::to_string).collect())
            .collect();
        assert_eq!(got, want, "{name}");
    }
    let (text, n, all, _) =
        cram_sam_text(&fixture("embedded.cram"), &CramOptions::default(), 10).unwrap();
    assert_eq!((n, all), (10, false));
    assert_eq!(text.lines().filter(|l| !l.starts_with('@')).count(), 10);
    let err = cram_sam_text(&fixture("v31.cram"), &CramOptions::default(), 0)
        .err()
        .unwrap();
    assert!(err.message.contains("reference"), "{}", err.message);
}

/// MD and NM as samtools view prints them, every line whole, tags included:
/// from the FASTA given, and, for a CRAM that carries the reference's bases
/// (embed_ref), from those bases without a FASTA.
#[test]
fn embedded_reference_gives_md_and_nm_as_samtools() {
    use bl_bio::cram::cram_sam_text;
    for (name, options, samtools) in [
        (
            "embedded.cram",
            CramOptions::default(),
            "embedded.samtools.sam",
        ),
        ("v31.cram", with_reference(None), "v31.samtools.sam"),
    ] {
        let want = std::fs::read_to_string(fixture(samtools)).unwrap();
        let (text, n, _, _) = cram_sam_text(&fixture(name), &options, 0).unwrap();
        let got: Vec<&str> = text.lines().filter(|l| !l.starts_with('@')).collect();
        let want: Vec<&str> = want.lines().collect();
        assert_eq!(n, want.len(), "{name}");
        assert!(want.iter().filter(|l| l.contains("\tMD:Z:")).count() > 400);
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(g, w, "{name}");
        }
    }
}

/// In pieces, a CRAM gives the same SAM text as at once, whatever the size
/// of the pieces, and says when it is done.
#[test]
fn sam_pieces_join_to_the_whole_text() {
    use bl_bio::cram::{cram_sam_text, SamPieces};
    for (name, options) in [
        ("v31.cram", with_reference(None)),
        ("embedded.cram", CramOptions::default()),
    ] {
        let (whole, n, _, _) = cram_sam_text(&fixture(name), &options, 0).unwrap();
        for chars in [1, 5_000, 1 << 30] {
            let mut pieces = SamPieces::open(&fixture(name), &options).unwrap();
            let mut joined = String::new();
            let mut count = 0;
            while !pieces.done {
                joined.push_str(&pieces.next(chars).unwrap());
                count += 1;
                assert!(count < 10_000);
            }
            assert_eq!(pieces.next(chars).unwrap(), "");
            assert_eq!(
                (pieces.records, joined.as_str()),
                (n, whole.as_str()),
                "{name} {chars}"
            );
            assert!(pieces.bytes_read() > 0);
        }
    }
}
