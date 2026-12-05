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
