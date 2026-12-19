//! BCF files written by bcftools (fixtures/bcf/make_fixtures.sh): every
//! record as the VCF line `bcftools view` prints for it, and read_bcf giving
//! what read_vcf gives for those lines.

use bl_bio::bcf::BcfReader;

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/bcf/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn lines_of<R: std::io::Read>(bcf: &mut BcfReader<R>) -> Vec<String> {
    let mut out = Vec::new();
    bcf.for_each_line(|l| {
        out.push(l.to_string());
        Ok(())
    })
    .unwrap();
    out
}

fn check(bcf_path: &str, expected_path: &str) {
    let bytes = std::fs::read(bcf_path).unwrap();
    let mut bcf = BcfReader::from_bytes(&bytes).unwrap();
    let got = lines_of(&mut bcf);
    let want: Vec<String> = std::fs::read_to_string(expected_path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(got.len(), want.len(), "{bcf_path}: records");
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert_eq!(g, w, "{bcf_path}, record {}", i + 1);
    }
}

#[test]
fn records_as_bcftools_prints_them() {
    for name in ["edge", "small"] {
        check(
            &fixture(&format!("{name}.bcf")),
            &fixture(&format!("{name}.expected.vcf")),
        );
    }
    // Uncompressed BCF (bcftools -Ou) reads the same
    check(
        &fixture("edge.uncompressed.bcf"),
        &fixture("edge.expected.vcf"),
    );
}

#[test]
fn the_header_is_the_vcf_header() {
    let bytes = std::fs::read(fixture("edge.bcf")).unwrap();
    let mut bcf = BcfReader::from_bytes(&bytes).unwrap();
    let header = bcf.header().to_string();
    assert!(header.starts_with("##fileformat=VCFv4.2"));
    assert!(header.ends_with(
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tNA00001\tNA00002\tNA00003"
    ));
    let (vcf, n, all, problem) = bcf.to_vcf(0);
    assert_eq!((n, all, problem), (9, true, None));
    assert_eq!(vcf.lines().filter(|l| !l.starts_with('#')).count(), 9);
    // The first records only: not all of them
    let mut bcf = BcfReader::from_bytes(&bytes).unwrap();
    let (vcf, n, all, _) = bcf.to_vcf(4);
    assert_eq!((n, all), (4, false));
    assert_eq!(vcf.lines().filter(|l| !l.starts_with('#')).count(), 4);
    let (_, n, all, _) = BcfReader::from_bytes(&bytes).unwrap().to_vcf(9);
    assert_eq!((n, all), (9, true));
}

#[test]
fn read_bcf_gives_what_read_vcf_gives() {
    for name in ["edge", "small"] {
        let from_bcf = bl_bio::io::read_bcf(&fixture(&format!("{name}.bcf"))).unwrap();
        // The same records as a VCF file: the header, then bcftools' lines
        let bytes = std::fs::read(fixture(&format!("{name}.bcf"))).unwrap();
        let bcf = BcfReader::from_bytes(&bytes).unwrap();
        let dir = std::env::temp_dir().join(format!("biolang_bcf_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vcf = dir.join(format!("{name}.vcf"));
        let text = format!(
            "{}\n{}",
            bcf.header(),
            std::fs::read_to_string(fixture(&format!("{name}.expected.vcf"))).unwrap()
        );
        std::fs::write(&vcf, text).unwrap();
        let from_vcf = bl_bio::io::read_vcf(vcf.to_str().unwrap()).unwrap();
        assert_eq!(format!("{from_bcf:?}"), format!("{from_vcf:?}"), "{name}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn not_bcf_is_refused() {
    let err = BcfReader::from_bytes(b"##fileformat=VCFv4.2\n")
        .err()
        .unwrap();
    assert!(err.message.contains("not a BCF file"), "{}", err.message);
    // -Ou still frames the bytes as BGZF; cut the plain bytes inside the last record
    use std::io::Read;
    let mut cut = Vec::new();
    flate2::read::MultiGzDecoder::new(&std::fs::read(fixture("edge.bcf")).unwrap()[..])
        .read_to_end(&mut cut)
        .unwrap();
    cut.truncate(cut.len() - 10);
    let mut bcf = BcfReader::from_bytes(&cut).unwrap();
    let err = bcf.for_each_line(|_| Ok(())).err().unwrap();
    assert!(err.message.contains("ends early"), "{}", err.message);
    // as text: the records before the cut, and the reason
    let (_, n, all, problem) = BcfReader::from_bytes(&cut).unwrap().to_vcf(0);
    assert_eq!((n, all), (8, false));
    assert!(problem.unwrap().contains("ends early"));
}

/// Large files: BIOLANG_BCF_CHECK=<dir> with <name>.bcf and the lines
/// `bcftools view -H` prints as <name>.expected.vcf.
#[test]
#[ignore]
fn large_files_as_bcftools_prints_them() {
    let dir = std::env::var("BIOLANG_BCF_CHECK").expect("BIOLANG_BCF_CHECK");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "bcf") {
            let expected = path.with_extension("expected.vcf");
            let start = std::time::Instant::now();
            check(path.to_str().unwrap(), expected.to_str().unwrap());
            eprintln!("{}: agrees, {:?}", path.display(), start.elapsed());
        }
    }
}

/// In pieces, a BCF gives the same VCF text as at once, whatever the size
/// of the pieces, and says when it is done.
#[test]
fn vcf_pieces_join_to_the_whole_text() {
    use bl_bio::io::{bcf_vcf_text, VcfPieces};
    for name in ["edge.bcf", "edge.uncompressed.bcf", "small.bcf"] {
        let (whole, n, _, _) = bcf_vcf_text(&fixture(name), 0).unwrap();
        for chars in [1, 300, 1 << 30] {
            let mut pieces = VcfPieces::open(&fixture(name)).unwrap();
            let mut joined = String::new();
            while !pieces.done {
                joined.push_str(&pieces.next(chars).unwrap());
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

/// Sites only: each record's first eight columns, as `bcftools view -G`
/// prints them; and the samples again when asked.
#[test]
fn sites_only_ends_records_after_info() {
    use bl_bio::io::{bcf_vcf_text, VcfPieces};
    let (whole, _, _, _) = bcf_vcf_text(&fixture("edge.bcf"), 0).unwrap();
    let records: Vec<&str> = whole.lines().filter(|l| !l.starts_with('#')).collect();
    let mut pieces = VcfPieces::open(&fixture("edge.bcf")).unwrap();
    let header = pieces.next(1).unwrap(); // the header and the first record
    assert!(header.lines().last().unwrap() == records[0]);
    pieces.set_sites_only(true);
    let second = pieces.next(1).unwrap();
    let want: Vec<&str> = records[1].split('\t').take(8).collect();
    assert_eq!(second.trim_end(), want.join("\t"));
    pieces.set_sites_only(false);
    assert_eq!(pieces.next(1).unwrap().trim_end(), records[2]);
}
