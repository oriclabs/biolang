//! One definition of GC content.
//!
//! `gc_content()` is GC over the bases whose GC state is known. Every other
//! builtin that reports a GC fraction used its own count over the full
//! length, so a sequence with Ns had one GC from `gc_content()` and another
//! from `base_counts()`, `qc_report()`, `gc_per_read()` and the rest.

use bl_core::value::Value;

fn run(code: &str) -> Value {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => value,
        Err(error) => panic!("{code}\n{error}"),
    }
}

fn number(code: &str) -> f64 {
    match run(code) {
        Value::Float(f) => f,
        Value::Int(i) => i as f64,
        other => panic!("{code}\nnot a number: {other}"),
    }
}

/// Half the bases are N. Of the ones that were called, three in four are G or C.
const WITH_NS: &str = "GGCANNNN";

#[test]
fn gc_content_is_over_the_known_bases() {
    assert_eq!(number(&format!("gc_content(dna\"{WITH_NS}\")")), 0.75);
}

#[test]
fn base_counts_agrees_with_gc_content() {
    assert_eq!(number(&format!("base_counts(dna\"{WITH_NS}\").GC")), 0.75);
}

#[test]
fn qc_report_agrees_with_gc_content() {
    let code = format!("qc_report([{{seq: \"{WITH_NS}\", quality: \"IIIIIIII\"}}]).gc_mean");
    assert_eq!(number(&code), 0.75);
}

#[test]
fn gc_per_read_agrees_with_gc_content() {
    let code = format!("gc_per_read(\"@r1\\n{WITH_NS}\\n+\\nIIIIIIII\\n\")[0]");
    assert_eq!(number(&code), 0.75);
}

#[test]
fn guide_gc_agrees_with_gc_content() {
    assert_eq!(number(&format!("guide_gc(\"{WITH_NS}\")")), 0.75);
}

#[test]
fn a_gc_window_is_over_the_known_bases_in_it() {
    let code = format!("gc_bias(\"{WITH_NS}\", 8) |> col(\"gc_fraction\") |> first()");
    assert_eq!(number(&code), 0.75);
}

// ── Counting the unknown bases, as Bioconductor's usual idiom does ──
//
// `letterFrequency(x, "GC", as.prob = TRUE)` in Biostrings is G and C over
// the full width: N stays in the denominator and S is not counted. Someone
// checking a BioLang result against an R pipeline needs that number too.

#[test]
fn gc_content_can_count_unknown_bases_in_the_length() {
    assert_eq!(
        number("gc_content(dna\"GGCANNNN\", {ambiguous: \"count\"})"),
        0.375
    );
    assert_eq!(
        number("gc_content(dna\"ATCGATCGATCGDDDD\", {ambiguous: \"count\"})"),
        0.375
    );
    // S is not G or C to a count of letters.
    assert_eq!(
        number("gc_content(dna\"GCSS\", {ambiguous: \"count\"})"),
        0.5
    );
    assert_eq!(
        number("gc_content(dna\"NNNN\", {ambiguous: \"count\"})"),
        0.0
    );
}

#[test]
fn removing_unknown_bases_is_the_default_and_can_be_named() {
    assert_eq!(
        number("gc_content(dna\"GGCANNNN\", {ambiguous: \"remove\"})"),
        0.75
    );
    assert_eq!(number("gc_content(dna\"GGCANNNN\")"), 0.75);
}

fn refused(code: &str) -> String {
    let tokens = bl_lexer::Lexer::new(code).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    match bl_runtime::Interpreter::new().run(&parsed.program) {
        Ok(value) => panic!("{code}\nreturned {value}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_misspelled_option_is_an_error_not_the_default() {
    let unknown_value = refused("gc_content(dna\"GGCA\", {ambiguous: \"weighted\"})");
    assert!(
        unknown_value.contains("\"remove\" or \"count\""),
        "{unknown_value}"
    );
    let unknown_key = refused("gc_content(dna\"GGCA\", {ambigous: \"count\"})");
    assert!(unknown_key.contains("ambigous"), "{unknown_key}");
    let not_a_record = refused("gc_content(dna\"GGCA\", \"count\")");
    assert!(not_a_record.contains("ambiguous"), "{not_a_record}");
}
