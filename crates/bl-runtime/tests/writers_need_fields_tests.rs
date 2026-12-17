//! A writer given a record without a field it needs says so. It once wrote an
//! empty sequence, position 0 or no line at all, and counted it as written.
#![cfg(feature = "native")]

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

/// Runs `call` with `OUT` as the path of a file, and gives what it returned
/// and the lines written.
fn written(call: &str) -> Result<(Value, Vec<String>), String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("out");
    let code = call.replace("OUT", &format!("{:?}", path.to_string_lossy()));
    let tokens = Lexer::new(&code).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    let result = Interpreter::new().run(&program.program);
    let text = std::fs::read_to_string(&path);
    match result {
        Ok(value) => Ok((value, text.unwrap().lines().map(str::to_string).collect())),
        Err(error) => {
            assert!(text.is_err(), "{call} left a file");
            Err(error.into_info().message)
        }
    }
}

fn refused(call: &str, why: &str) {
    match written(call) {
        Ok((_, lines)) => panic!("{call} wrote {lines:?}"),
        Err(error) => assert_eq!(error, why, "{call}"),
    }
}

fn lines(call: &str) -> Vec<String> {
    written(call).unwrap_or_else(|e| panic!("{call}: {e}")).1
}

#[test]
fn a_missing_field_is_an_error_that_names_the_record_and_its_fields() {
    refused(
        r#"write_fasta([{id: "a", seq: "AC"}, {id: "b", sequence: "GT"}], OUT)"#,
        "write_fasta(): record 2 has no seq; its fields are id, sequence",
    );
    refused(
        r#"write_fastq([{name: "a", seq: "AC"}], OUT)"#,
        "write_fastq(): record 1 has no id; its fields are name, seq",
    );
    refused(
        r#"write_bed(to_table([{chrom: "1", start: 5, end: 9}, {chrom: "1", start: nil, end: 9}]), OUT)"#,
        "write_bed(): record 2 has no start; its fields are chrom, start, end",
    );
    refused(
        r#"write_bedgraph([{chrom: "1", start: 5, end: 9, depth: 3}], OUT)"#,
        "write_bedgraph(): record 1 has no value or score or signal; its fields are chrom, start, end, depth",
    );
    refused(
        r#"write_vcf([{chrom: "1", pos: 5, reference: "A", alt: "C"}], OUT)"#,
        "write_vcf(): record 1 has no ref; its fields are chrom, pos, reference, alt",
    );
    refused(
        r#"write_gff([{contig: "1", start: 5, end: 9}], OUT)"#,
        "write_gff(): record 1 has no seqid or chrom; its fields are contig, start, end",
    );
}

#[test]
fn an_item_that_is_no_record_is_an_error() {
    for writer in ["fasta", "fastq", "bed", "bedgraph", "vcf", "gff"] {
        refused(
            &format!("write_{writer}([5], OUT)"),
            &format!("write_{writer}(): item 1 is Int, not a record"),
        );
    }
}

#[test]
fn values_a_file_cannot_hold_are_errors() {
    refused(
        r#"write_fastq([{id: "a", seq: "ACGT", quality: "II"}], OUT)"#,
        "write_fastq(): record 1 has 4 bases and 2 qualities",
    );
    refused(
        r#"write_bedgraph([{chrom: "1", start: 5, end: 9, value: "high"}], OUT)"#,
        "write_bedgraph(): value or score or signal of record 1 must be a number, got Str",
    );
}

#[test]
fn fields_that_may_be_missing_still_may() {
    assert_eq!(
        lines(r#"write_fasta([{id: "a", seq: "AC", description: nil}, {id: "b", seq: ""}], OUT)"#),
        [">a", "AC", ">b"]
    );
    assert_eq!(
        lines(r#"write_vcf([{chrom: "1", pos: 5, ref: "A", id: nil}], OUT)"#)[2],
        "1\t5\t.\tA\t.\t.\t.\t."
    );
    assert_eq!(
        lines(r#"write_bed([{chrom: "1", start: 5, end: 9}, interval("2", 1, 3)], OUT)"#),
        ["1\t5\t9", "2\t1\t3"]
    );
    assert_eq!(
        lines(r#"write_bedgraph(to_table([{a: "1", b: 5, c: 9, d: 1.5}]), OUT)"#),
        ["1\t5\t9\t1.5"]
    );
}
