//! Motif builtins against Biostrings and BioPython.
//!
//! Found by checking the motifs guide's examples beside both libraries:
//! `motif_count` and `motif_find` skipped overlapping matches, and `consensus`
//! broke ties toward the last base. Expected values are what Biostrings'
//! `countPattern` / `matchPattern` and BioPython's `nt_search` and
//! `Bio.motifs` consensus give.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lex");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parse");
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .unwrap_or_else(|e| panic!("{code}: {}", e.message))
}

fn int(code: &str) -> i64 {
    match run(code) {
        Value::Int(n) => n,
        other => panic!("{code}: expected Int, got {other:?}"),
    }
}

fn text(code: &str) -> String {
    match run(code) {
        Value::Str(s) => s.to_string(),
        other => panic!("{code}: expected Str, got {other:?}"),
    }
}

#[test]
fn motif_count_includes_overlapping_matches() {
    // countPattern("AA", DNAString("AAAA")) = 3; nt_search finds 0, 1, 2.
    assert_eq!(int(r#"motif_count(dna"AAAA", "AA")"#), 3);
    // countPattern("ATGN", DNAString("ATGATGC"), fixed = FALSE) = 2.
    assert_eq!(int(r#"motif_count(dna"ATGATGC", "ATGN")"#), 2);
    // Matches that do not overlap are unchanged.
    assert_eq!(int(r#"motif_count(dna"ATGCATGGATGT", "ATGN")"#), 3);
}

#[test]
fn motif_find_agrees_with_find_motif_and_motif_count() {
    assert_eq!(int(r#"len(motif_find(dna"AAAA", "AA"))"#), 3);
    assert_eq!(
        text(r#"str(motif_find(dna"AAAA", "AA") |> map(|m| m.start))"#),
        "[0, 1, 2]"
    );
    assert_eq!(text(r#"str(find_motif(dna"AAAA", "AA"))"#), "[0, 1, 2]");
}

#[test]
fn consensus_breaks_ties_toward_the_first_base() {
    // Bio.motifs.create([Seq("A"), Seq("T")]).consensus is "A".
    assert_eq!(text(r#"consensus([dna"A", dna"T"])"#), "A");
    assert_eq!(text(r#"consensus([dna"AG", dna"GA"])"#), "AA");
    // A clear majority is unchanged.
    assert_eq!(
        text(r#"consensus([dna"ACGT", dna"ACGA", dna"ACTT"])"#),
        "ACGT"
    );
}
