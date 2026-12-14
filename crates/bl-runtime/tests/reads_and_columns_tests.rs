//! Functions of one value given a read, a table of reads or a column of one,
//! and what is said of a decorator that does not exist.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn try_run(code: &str) -> Result<Value, String> {
    let tokens = Lexer::new(code).tokenize().expect("lexes");
    let program = Parser::new(tokens).parse().expect("parses").program;
    Interpreter::new()
        .run(&program)
        .map_err(|e| e.message.clone())
}

fn shown(code: &str) -> String {
    format!("{}", try_run(code).expect(code))
}

const READS: &str = r##"
let reads = [
  {id: "a", seq: dna"ACGTACGTAC", length: 10, quality: "IIIII#####"},
  {id: "b", seq: dna"GGGC", length: 4, quality: "IIII"}
] |> table()
"##;

#[test]
fn a_read_is_trimmed_with_its_sequence() {
    let code = format!(
        "{READS}\nlet r = trim_quality(reads |> first(), 20)\n[str(r.seq), r.quality, r.length, r.id]"
    );
    // The quality alone says how much is left, and the read agrees with it.
    let kept = shown("len(trim_quality(\"IIIII#####\", 20))");
    let n: usize = kept.parse().unwrap();
    assert!(n > 0 && n < 10, "{n}");
    assert_eq!(
        shown(&code),
        format!("[{}, {}, {n}, a]", &"ACGTACGTAC"[..n], &"IIIII#####"[..n])
    );
}

#[test]
fn fasta_text_may_start_with_a_blank_line() {
    let code =
        "read_fasta(\"\\n>a first\\nAC\\nGT\\n>b\\nG\\n\") |> map(|r| str(r.seq)) |> collect()";
    assert_eq!(shown(code), "[ACGT, G]");
}

#[test]
fn a_table_of_reads_is_trimmed_row_by_row() {
    let code = format!(
        "{READS}\nlet t = reads |> trim_quality(20)\n[type(t), columns(t), t.length, t.id]"
    );
    let n = shown("len(trim_quality(\"IIIII#####\", 20))");
    assert_eq!(
        shown(&code),
        format!("[Table, [id, seq, length, quality], [{n}, 4], [a, b]]")
    );
}

#[test]
fn a_table_without_qualities_is_an_error_that_says_so() {
    let error = try_run("trim_quality([{id: \"a\", seq: dna\"AC\"}] |> table(), 20)").unwrap_err();
    assert!(error.contains("row 1 has no quality"), "{error}");
}

#[test]
fn a_column_gives_a_value_for_each_row() {
    assert_eq!(
        shown(&format!(
            "{READS}\n[mean_phred(reads.quality), gc_content(reads.seq)]"
        )),
        "[[21.0, 40.0], [0.5, 1.0]]"
    );
    assert_eq!(shown("gc_content([dna\"GC\", nil])"), "[1.0, nil]");
    assert_eq!(shown("min_phred([\"I#\", nil])"), "[2, nil]");
    let error = try_run("gc_content([dna\"GC\", 5])").unwrap_err();
    assert!(error.contains("item 1 is Int"), "{error}");
}

#[test]
fn reduce_goes_over_the_rows_of_a_table() {
    for code in [
        "reduce(reads, |sum, read| sum + read.length, 0)",
        "reads |> reduce(0, |sum, read| sum + read.length)",
        "reads |> map(|r| r.length) |> reduce(|a, b| a + b)",
    ] {
        assert_eq!(shown(&format!("{READS}\n{code}")), "14", "{code}");
    }
}

#[test]
fn a_negative_number_of_genes_is_an_error() {
    let table = "[{gene: \"a\", score: 1.0}, {gene: \"b\", score: 2.0}] |> table()";
    assert_eq!(shown(&format!("nrow(essential_genes({table}, 1))")), "1");
    assert_eq!(shown(&format!("nrow(essential_genes({table}, 1.0))")), "1");
    assert!(try_run(&format!("essential_genes({table}, -2)")).is_err());
}

#[test]
fn a_negative_limit_is_not_sent_to_a_database() {
    let error = try_run("ncbi_search(\"gene\", \"TP53\", -3)").unwrap_err();
    assert!(error.contains("got -3"), "{error}");
}

#[test]
fn json_is_compressed_when_its_name_says_so() {
    let dir = std::env::temp_dir().join(format!("bl-json-gz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("x.json.gz").to_string_lossy().replace('\\', "/");
    assert_eq!(
        shown(&format!(
            "write_json({{a: [1, 2.5, \"x\"]}}, \"{path}\")\nread_json(\"{path}\").a"
        )),
        "[1, 2.5, x]"
    );
    assert_eq!(std::fs::read(&path).unwrap()[..2], [0x1f, 0x8b]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn very_small_and_large_numbers_are_short_in_a_csv_file() {
    let dir = std::env::temp_dir().join(format!("bl-csv-e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("x.csv").to_string_lossy().replace('\\', "/");
    assert_eq!(
        shown(&format!(
            "let t = [{{a: 1e-200, b: 1.5e300, c: -2.5e-7, d: 0.0001, e: 123456.5, f: 0.0}}] |> table()\n\
             write_csv(t, \"{path}\")\n\
             read_csv(\"{path}\") == t"
        )),
        "true"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap().lines().nth(1),
        Some("1e-200,1.5e300,-2.5e-7,0.0001,123456.5,0")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_decorator_that_does_not_exist_is_named_in_a_warning() {
    use std::sync::Mutex;
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    bl_core::warnings::set_sink(Some(std::sync::Arc::new(|message: &str| {
        SEEN.lock().unwrap().push(message.to_string())
    })));
    bl_core::warnings::reset();
    assert_eq!(shown("@paralel\nfn f(x) { x }\nf(1)"), "1");
    assert_eq!(shown("@twice\nfn g(x) { x }\ng(1)"), "1");
    assert_eq!(shown("@memoize\nfn h(x) { x }\nh(1)"), "1");
    // A function of the script's own is a decorator too.
    assert_eq!(
        shown("fn plus(f) { |x| f(x) + 1 }\n@plus\nfn k(x) { x }\nk(1)"),
        "2"
    );
    bl_core::warnings::set_sink(None);
    assert_eq!(
        *SEEN.lock().unwrap(),
        [
            "there is no decorator @paralel, so f() runs without it; did you mean @parallel?",
            "there is no decorator @twice, so g() runs without it",
        ]
    );
}

#[test]
fn motif_functions_take_dna_and_rna() {
    // The same answers for text, DNA and RNA; U is read as T.
    for (one, two) in [
        (r#""TATAAT""#, r#""TATGAT""#),
        (r#"dna"TATAAT""#, r#"dna"TATGAT""#),
        (r#"rna"UAUAAU""#, r#"rna"UAUGAU""#),
    ] {
        assert_eq!(shown(&format!(r#"iupac_scan({one}, "TATRAT")"#)), "[0]");
        assert_eq!(
            shown(&format!(
                "let m = pwm_from_seqs([{one}, {two}])\n[nrow(m), pwm_scan({one}, m, 0.9) |> nrow()]"
            )),
            "[6, 1]"
        );
        assert_eq!(
            shown(&format!(
                r#"let e = motif_enrichment([{one}, {two}], ["GGGGGG"], "TATRAT")
[e.fg_hits, e.bg_hits]"#
            )),
            "[2, 0]"
        );
    }
    assert_eq!(
        shown(r#"to_string(pwm_from_seqs([rna"UAU"])) == to_string(pwm_from_seqs(["TAT"]))"#),
        "true"
    );
}

#[test]
fn a_missing_sequence_is_named_by_its_place() {
    let message = try_run(r#"motif_enrichment(["ACGT", nil], ["ACGT"], "ACG")"#).unwrap_err();
    assert!(
        message.contains("fg_seqs must be sequences") && message.contains("item 1 is Nil"),
        "{message}"
    );
}

#[test]
fn align_takes_its_settings_as_a_record() {
    let same = |named: &str, placed: &str| {
        assert_eq!(
            shown(&format!(r#"align("HEAGAWGHEE", "PAWHEAE", {named})"#)),
            shown(&format!(r#"align("HEAGAWGHEE", "PAWHEAE", {placed})"#)),
            "{named}"
        )
    };
    same("{gap_open: -5}", r#""global", 2, -1, -2, -5"#);
    same("{match: 3}", r#""global", 3"#);
    same("{mode: \"local\"}", r#""local""#);
    same(
        "{matrix: \"blosum62\", gap_open: -10, gap: -1}",
        r#""global", 2, -1, -1, -10, "blosum62""#,
    );
    same("\"local\", {gap: -4}", r#""local", 2, -1, -4"#);
    let message = try_run(r#"align("ACGT", "ACG", {gap_opn: -5})"#).unwrap_err();
    assert!(message.contains("unknown option 'gap_opn'"), "{message}");
    let message = try_run(r#"align("ACGT", "ACG", "local", {mode: "global"})"#).unwrap_err();
    assert!(message.contains("given twice"), "{message}");
}
