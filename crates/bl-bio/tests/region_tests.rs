//! Region queries must return exactly what a full read filtered by overlap
//! returns: an index changes how much of the file is read, never the answer.

use std::path::PathBuf;

use bl_bio::io::{read_bam, read_bed, read_gff, read_vcf};
use bl_bio::region::*;
use bl_core::value::{Table, Value};
use noodles_core::Position;
use noodles_sam as sam;
use sam::alignment::io::Write as _;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("biolang_region_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn s(path: &std::path::Path) -> String {
    path.to_str().unwrap().to_string()
}

fn table(value: Value) -> Table {
    match value {
        Value::Table(t) => t,
        other => panic!("expected a table, got {}", other.type_of()),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => *n,
        other => panic!("expected an int, got {other:?}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.clone(),
        other => panic!("expected a string, got {other:?}"),
    }
}

fn message(result: bl_core::error::Result<Value>) -> String {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.to_string(),
    }
}

/// 4000 reads of 50 bases, three bases apart on chr1 then chr2: enough to
/// span many compressed blocks, so a query has something to skip.
fn write_bam(path: &std::path::Path, sorted: bool) {
    let order = if sorted { "coordinate" } else { "unsorted" };
    let header: sam::Header =
        format!("@HD\tVN:1.6\tSO:{order}\n@SQ\tSN:chr1\tLN:20000\n@SQ\tSN:chr2\tLN:20000\n")
            .parse()
            .unwrap();
    let mut writer = noodles_bam::io::Writer::new(std::fs::File::create(path).unwrap());
    writer.write_header(&header).unwrap();
    let cigar: sam::alignment::record_buf::Cigar = [sam::alignment::record::cigar::Op::new(
        sam::alignment::record::cigar::op::Kind::Match,
        50,
    )]
    .into_iter()
    .collect();
    for reference in 0..2usize {
        for i in 0..2000usize {
            let record = sam::alignment::RecordBuf::builder()
                .set_name(format!("r{reference}_{i}"))
                .set_flags(sam::alignment::record::Flags::empty())
                .set_reference_sequence_id(reference)
                .set_alignment_start(Position::try_from(1 + i * 3).unwrap())
                .set_cigar(cigar.clone())
                .set_sequence(vec![b'A'; 50].into())
                .set_quality_scores(vec![30u8; 50].into())
                .build();
            writer.write_alignment_record(&header, &record).unwrap();
        }
    }
    writer.try_finish().unwrap();
}

#[test]
fn a_bam_region_holds_exactly_the_reads_that_overlap_it() {
    let dir = dir("bam");
    let bam = dir.join("reads.bam");
    write_bam(&bam, true);
    let index = index_file(&s(&bam)).unwrap();
    assert_eq!(text(&index), format!("{}.bai", s(&bam)));

    let all = table(read_bam(&s(&bam)).unwrap());
    for (region, name, start, end) in [
        ("chr1:1000-1100", "chr1", 1000, 1100),
        ("chr2:1-1", "chr2", 1, 1),
        ("chr2:5,990-6,060", "chr2", 5990, 6060),
        ("chr1", "chr1", 1, 20000),
    ] {
        let expected: Vec<String> = all
            .rows
            .iter()
            .filter(|r| text(&r[2]) == name && int(&r[3]) <= end && int(&r[3]) + 49 >= start)
            .map(|r| text(&r[0]))
            .collect();
        let got = table(read_bam_region(&s(&bam), region).unwrap());
        assert_eq!(got.columns, all.columns);
        let got: Vec<String> = got.rows.iter().map(|r| text(&r[0])).collect();
        assert!(!expected.is_empty(), "{region} should match something");
        assert_eq!(got, expected, "{region}");
    }
    // Past the last read: nothing, not an error.
    assert_eq!(
        table(read_bam_region(&s(&bam), "chr1:19000-19500").unwrap())
            .rows
            .len(),
        0
    );
}

#[test]
fn a_bam_region_explains_a_missing_index_and_a_wrong_name() {
    let dir = dir("bam_errors");
    let bam = dir.join("reads.bam");
    write_bam(&bam, true);
    let missing = message(read_bam_region(&s(&bam), "chr1:1-10"));
    assert!(missing.contains("index_file("), "{missing}");

    index_file(&s(&bam)).unwrap();
    let wrong = message(read_bam_region(&s(&bam), "1:1-10"));
    assert!(wrong.contains("calls it 'chr1'"), "{wrong}");
    let nonsense = message(read_bam_region(&s(&bam), "chr1:ten-20"));
    assert!(nonsense.contains("not a region"), "{nonsense}");

    let unsorted = dir.join("unsorted.bam");
    write_bam(&unsorted, false);
    let refused = message(index_file(&s(&unsorted)));
    assert!(refused.contains("not sorted"), "{refused}");
}

/// Write `text` bgzip-compressed and indexed, returning the .gz path.
fn indexed(dir: &std::path::Path, name: &str, text: &str) -> String {
    let plain = dir.join(name);
    std::fs::write(&plain, text).unwrap();
    let gz = format!("{}.gz", s(&plain));
    bgzip_file(&s(&plain), &gz).unwrap();
    assert_eq!(text_of(index_file(&gz)), format!("{gz}.tbi"));
    gz
}

fn text_of(result: bl_core::error::Result<Value>) -> String {
    text(&result.unwrap())
}

fn positions(value: Value) -> Vec<(String, i64)> {
    match value {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Variant(v) => (v.chrom.clone(), v.pos),
                other => panic!("expected a variant, got {other:?}"),
            })
            .collect(),
        other => panic!("expected a list, got {}", other.type_of()),
    }
}

#[test]
fn a_vcf_region_holds_exactly_the_variants_that_overlap_it() {
    let dir = dir("vcf");
    let mut vcf = String::from("##fileformat=VCFv4.2\n##contig=<ID=1>\n##contig=<ID=2>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n");
    for chrom in ["1", "2"] {
        for i in 0..3000 {
            vcf.push_str(&format!(
                "{chrom}\t{}\t.\tA\tG\t50\tPASS\tDP=10\n",
                100 + i * 7
            ));
        }
    }
    let gz = indexed(&dir, "calls.vcf", &vcf);

    let all = positions(read_vcf(&gz).unwrap());
    assert_eq!(all.len(), 6000, "bgzip output must read back whole");
    for (region, chrom, start, end) in [
        ("1:5000-5100", "1", 5000, 5100),
        ("2:100-100", "2", 100, 100),
        ("2", "2", 1, i64::MAX),
    ] {
        let expected: Vec<(String, i64)> = all
            .iter()
            .filter(|(c, p)| c == chrom && *p >= start && *p <= end)
            .cloned()
            .collect();
        assert!(!expected.is_empty());
        assert_eq!(
            positions(read_vcf_region(&gz, region).unwrap()),
            expected,
            "{region}"
        );
    }
    assert_eq!(positions(read_vcf_region(&gz, "1:1-99").unwrap()), vec![]);
    // A sequence with no variants is an empty answer; the other prefix is a mistake.
    assert_eq!(positions(read_vcf_region(&gz, "MT:1-100").unwrap()), vec![]);
    let wrong = message(read_vcf_region(&gz, "chr1:5000-5100"));
    assert!(wrong.contains("calls it '1'"), "{wrong}");
}

#[test]
fn a_vcf_region_finds_a_variant_that_starts_before_it() {
    let dir = dir("vcf_span");
    let vcf = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n\
               chr1\t100\tdel\tACGTACGTAC\tA\t50\tPASS\t.\n\
               chr1\t200\tsv\tN\t<DEL>\t50\tPASS\tSVTYPE=DEL;END=900\n\
               chr1\t950\tsnp\tA\tG\t50\tPASS\t.\n";
    let gz = indexed(&dir, "span.vcf", vcf);
    assert_eq!(
        positions(read_vcf_region(&gz, "chr1:105-106").unwrap()),
        vec![("chr1".to_string(), 100)]
    );
    assert_eq!(
        positions(read_vcf_region(&gz, "chr1:110-150").unwrap()),
        vec![]
    );
    assert_eq!(
        positions(read_vcf_region(&gz, "chr1:500-600").unwrap()),
        vec![("chr1".to_string(), 200)]
    );
    assert_eq!(
        positions(read_vcf_region(&gz, "chr1:901-960").unwrap()),
        vec![("chr1".to_string(), 950)]
    );
}

#[test]
fn a_bed_region_is_asked_in_one_based_coordinates() {
    let dir = dir("bed");
    // [99,200) covers bases 100..200; [200,300) covers 201..300.
    let gz = indexed(
        &dir,
        "regions.bed",
        "chr1\t99\t200\ta\nchr1\t200\t300\tb\nchr2\t0\t10\tc\n",
    );
    let names = |region: &str| -> Vec<String> {
        table(read_bed_region(&gz, region).unwrap())
            .rows
            .iter()
            .map(|r| text(&r[3]))
            .collect()
    };
    assert_eq!(names("chr1:99-99"), Vec::<String>::new());
    assert_eq!(names("chr1:100-100"), vec!["a"]);
    assert_eq!(names("chr1:200-200"), vec!["a"]);
    assert_eq!(names("chr1:201-201"), vec!["b"]);
    assert_eq!(names("chr1:200-201"), vec!["a", "b"]);
    assert_eq!(names("chr2"), vec!["c"]);
    // The rows are the file's own: still 0-based starts.
    let row = table(read_bed_region(&gz, "chr1:100-100").unwrap());
    let whole = table(read_bed(&gz).unwrap());
    assert_eq!(row.columns, whole.columns);
    assert_eq!(int(&row.rows[0][1]), 99);
}

#[test]
fn a_gff_region_holds_the_features_that_overlap_it() {
    let dir = dir("gff");
    let gff = "##gff-version 3\n\
               chr1\tsrc\tgene\t100\t500\t.\t+\t.\tID=g1\n\
               chr1\tsrc\texon\t100\t200\t.\t+\t.\tID=e1\n\
               chr1\tsrc\texon\t400\t500\t.\t+\t.\tID=e2\n\
               chr2\tsrc\tgene\t10\t90\t.\t-\t.\tID=g2\n";
    let gz = indexed(&dir, "genes.gff", gff);
    let ids = |region: &str| -> Vec<String> {
        table(read_gff_region(&gz, region).unwrap())
            .rows
            .iter()
            .map(|r| format!("{:?}", r[8]))
            .collect()
    };
    assert_eq!(ids("chr1:300-300").len(), 1);
    assert!(ids("chr1:300-300")[0].contains("g1"));
    assert_eq!(ids("chr1:200-400").len(), 3);
    assert_eq!(ids("chr1:501-600").len(), 0);
    assert_eq!(ids("chr2").len(), 1);
    assert_eq!(table(read_gff(&gz).unwrap()).rows.len(), 4);
}

#[test]
fn a_fasta_region_is_the_matching_slice_of_the_sequence() {
    let dir = dir("fasta");
    let chr1: String = "ACGTTGCAAT".repeat(25);
    let chr2 = "GGGGCCCCAAAATTTTACGT";
    let mut fasta = String::from(">chr1 first\n");
    for line in chr1.as_bytes().chunks(60) {
        fasta.push_str(std::str::from_utf8(line).unwrap());
        fasta.push('\n');
    }
    fasta.push_str(&format!(">chr2\n{}\n{}\n", &chr2[..10], &chr2[10..]));
    let fa = dir.join("ref.fa");
    std::fs::write(&fa, fasta).unwrap();

    let missing = message(read_fasta_region(&s(&fa), "chr1:1-10"));
    assert!(missing.contains("index_file("), "{missing}");
    assert_eq!(text_of(index_file(&s(&fa))), format!("{}.fai", s(&fa)));

    let seq = |region: &str| -> String {
        let t = table(read_fasta_region(&s(&fa), region).unwrap());
        assert_eq!(t.columns, vec!["id", "description", "seq", "length"]);
        assert_eq!(text(&t.rows[0][0]), region);
        match &t.rows[0][2] {
            Value::DNA(d) => {
                assert_eq!(int(&t.rows[0][3]), d.data.len() as i64);
                d.data.clone()
            }
            other => panic!("expected DNA, got {other:?}"),
        }
    };
    assert_eq!(seq("chr1:1-10"), &chr1[0..10]);
    assert_eq!(seq("chr1:55-130"), &chr1[54..130]);
    assert_eq!(seq("chr2:9-12"), &chr2[8..12]);
    assert_eq!(seq("chr2"), chr2);
    let wrong = message(read_fasta_region(&s(&fa), "2:1-4"));
    assert!(wrong.contains("calls it 'chr2'"), "{wrong}");
}

#[test]
fn an_index_is_refused_for_files_that_cannot_be_seeked_into() {
    let dir = dir("refused");
    let vcf = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t500\t.\tA\tG\t50\tPASS\t.\nchr1\t100\t.\tA\tG\t50\tPASS\t.\n";
    let plain = dir.join("unsorted.vcf");
    std::fs::write(&plain, vcf).unwrap();
    let uncompressed = message(index_file(&s(&plain)));
    assert!(uncompressed.contains("bgzip("), "{uncompressed}");

    let gz = format!("{}.gz", s(&plain));
    bgzip_file(&s(&plain), &gz).unwrap();
    let unsorted = message(index_file(&gz));
    assert!(unsorted.contains("not sorted"), "{unsorted}");

    // Plain gzip has the right name and the wrong structure.
    let gzip = dir.join("plain.vcf.gz");
    let mut encoder = flate2::write::GzEncoder::new(
        std::fs::File::create(&gzip).unwrap(),
        flate2::Compression::default(),
    );
    std::io::Write::write_all(&mut encoder, vcf.as_bytes()).unwrap();
    encoder.finish().unwrap();
    let not_bgzf = message(index_file(&s(&gzip)));
    assert!(not_bgzf.contains("bgzip"), "{not_bgzf}");

    let no_index = message(read_vcf_region(&gz, "chr1:1-1000"));
    assert!(no_index.contains("index_file("), "{no_index}");
}

#[test]
fn compressing_a_file_onto_itself_is_refused_and_leaves_it_whole() {
    let dir = dir("bgzip_same");
    let path = dir.join("calls.vcf");
    std::fs::write(&path, "##fileformat=VCFv4.2\nchr1\t1\t.\tA\tG\t.\t.\t.\n").unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(bgzip_file(&s(&path), &s(&path)).is_err());
    // The same file by another spelling.
    let other = dir.join(".").join("calls.vcf");
    assert!(bgzip_file(&s(&path), &s(&other)).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_sequence_named_like_a_header_keyword_is_still_a_record() {
    let dir = dir("track_contig");
    let bed = "track name=demo\nbrowser position chr1\ntrack1\t0\t10\ta\nbrowserX\t5\t9\tb\n";
    let gz = indexed(&dir, "odd.bed", bed);
    let whole = table(read_bed(&gz).unwrap());
    assert_eq!(whole.rows.len(), 2, "{:?}", whole.rows);
    assert_eq!(
        table(read_bed_region(&gz, "track1:1-5").unwrap())
            .rows
            .len(),
        1
    );
    assert_eq!(
        table(read_bed_region(&gz, "browserX").unwrap()).rows.len(),
        1
    );
}

#[test]
fn a_csi_index_serves_a_region_as_a_tabix_one_does() {
    use noodles_csi::binning_index::index::header::Builder as HeaderBuilder;
    use noodles_csi::binning_index::index::reference_sequence::bin::Chunk;
    use noodles_csi::binning_index::index::reference_sequence::index::BinnedIndex;
    use noodles_csi::binning_index::Indexer;
    use std::io::BufRead;

    let dir = dir("csi");
    let mut vcf =
        String::from("##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n");
    for chrom in ["chr1", "chr2"] {
        for i in 0..2000 {
            vcf.push_str(&format!("{chrom}\t{}\t.\tA\tG\t50\tPASS\t.\n", 10 + i * 5));
        }
    }
    let plain = dir.join("calls.vcf");
    std::fs::write(&plain, &vcf).unwrap();
    let gz = format!("{}.gz", s(&plain));
    bgzip_file(&s(&plain), &gz).unwrap();

    // Build the .csi by hand; index_file() writes .tbi.
    let names = ["chr1", "chr2"];
    let header = HeaderBuilder::vcf()
        .set_reference_sequence_names(names.iter().map(|n| (*n).into()).collect())
        .build();
    let mut indexer = Indexer::<BinnedIndex>::new(14, 5).set_header(header);
    let mut reader = std::fs::File::open(&gz)
        .map(noodles_bgzf::io::Reader::new)
        .unwrap();
    let mut line = String::new();
    let mut from = reader.virtual_position();
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let to = reader.virtual_position();
        if !line.starts_with('#') {
            let fields: Vec<&str> = line.split('\t').collect();
            let id = names.iter().position(|n| *n == fields[0]).unwrap();
            let pos = Position::try_from(fields[1].parse::<usize>().unwrap()).unwrap();
            indexer
                .add_record(Some((id, pos, pos, true)), Chunk::new(from, to))
                .unwrap();
        }
        from = to;
    }
    noodles_csi::fs::write(format!("{gz}.csi"), &indexer.build(names.len())).unwrap();
    assert!(!std::path::Path::new(&format!("{gz}.tbi")).exists());

    let got = positions(read_vcf_region(&gz, "chr2:5000-5100").unwrap());
    let expected: Vec<(String, i64)> = (0..2000)
        .map(|i| 10 + i * 5)
        .filter(|p| (5000..=5100).contains(p))
        .map(|p| ("chr2".to_string(), p))
        .collect();
    assert_eq!(expected.len(), 21);
    assert_eq!(got, expected);
}

#[test]
fn the_mitochondrion_under_its_other_name_is_pointed_out() {
    let dir = dir("mito");
    let vcf = "##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nMT\t100\t.\tA\tG\t50\tPASS\t.\n";
    let gz = indexed(&dir, "mito.vcf", vcf);
    let wrong = message(read_vcf_region(&gz, "chrM:1-200"));
    assert!(wrong.contains("calls it 'MT'"), "{wrong}");
}
