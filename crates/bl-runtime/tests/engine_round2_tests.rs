//! The second round of engine fixes before 1.9.0: unknown options, aligned
//! reads from the SAM/BAM readers, statistics checked against R and scipy,
//! and the bugs from the documentation audit.

use bl_core::error::BioLangError;
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;
use std::sync::{Arc, Mutex};

fn run(code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    Interpreter::new().run(&parsed.program)
}

fn shown(code: &str) -> String {
    match run(code) {
        Ok(value) => format!("{value}"),
        Err(error) => panic!("`{code}` failed: {error}"),
    }
}

fn error(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value} where an error was expected"),
        Err(error) => error.to_string(),
    }
}

fn float(code: &str) -> f64 {
    match run(code) {
        Ok(Value::Float(f)) => f,
        Ok(Value::Int(n)) => n as f64,
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn floats(code: &str) -> Vec<f64> {
    match run(code) {
        Ok(Value::List(items)) => items
            .iter()
            .map(|v| v.as_float().unwrap_or_else(|| panic!("{v:?}")))
            .collect(),
        other => panic!("`{code}` gave {other:?}"),
    }
}

fn close(got: f64, want: f64) {
    assert!(
        (got - want).abs() <= 1e-9 * want.abs().max(1.0),
        "got {got}, want {want}"
    );
}

/// Run `code` and return the warnings it raised.
fn warnings_of(code: &str) -> (Result<Value, BioLangError>, Vec<String>) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = seen.clone();
    bl_core::warnings::reset();
    bl_core::warnings::set_sink(Some(Arc::new(move |m: &str| {
        sink.lock().unwrap().push(m.to_string())
    })));
    let result = run(code);
    bl_core::warnings::set_sink(None);
    let seen = seen.lock().unwrap().clone();
    (result, seen)
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bl-engine2-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn lit(path: &std::path::Path) -> String {
    format!("{:?}", path.to_string_lossy().replace('\\', "/"))
}

const TABLE: &str = r#"let t = table([{log2fc: 2.0, pvalue: 0.001}, {log2fc: -0.1, pvalue: 0.5}])"#;

// ── 1. Unknown options ─────────────────────────────────────────────────

#[test]
fn an_unknown_option_warns_once_per_statement_with_a_suggestion() {
    let (result, warned) = warnings_of(&format!(
        "{TABLE}\nfor i in range(0, 3) {{ volcano(t, {{titel: \"x\"}}) }}\nvolcano(t, {{titel: \"y\"}})"
    ));
    result.unwrap();
    assert_eq!(
        warned.len(),
        2,
        "one per statement, not per loop turn: {warned:?}"
    );
    assert!(
        warned[0].contains("volcano(): unknown option 'titel'"),
        "{warned:?}"
    );
    assert!(warned[0].contains("did you mean 'title'"), "{warned:?}");
}

#[test]
fn a_known_option_raises_no_warning() {
    let (result, warned) = warnings_of(&format!(
        "{TABLE}\nvolcano(t, {{title: \"x\", fc_threshold: 1.5, p_threshold: 0.01, width: 600}})\n\
         histogram([1, 2, 2, 3], {{bins: 3, title: \"h\"}})"
    ));
    result.unwrap();
    assert!(warned.is_empty(), "{warned:?}");
}

#[test]
fn options_read_through_helpers_raise_no_warning() {
    // layered_plot reads x, y and layers in `Chart::new` and the rest in
    // `chart.svg()`; the scan has to follow both to see those keys.
    let (result, warned) = warnings_of(
        "let t = table([{treatment: \"A\", response: 2.0}, {treatment: \"B\", response: 5.0}])\n\
         layered_plot(t, {x: \"treatment\", y: \"response\", layers: [{geom: \"point\"}]})\n\
         layered_plot(t, {x: \"treatment\", y: \"response\", color_by: \"treatment\", title: \"t\", \
         theme: \"bw\", layers: [{geom: \"jitter\", alpha: 0.3}, {geom: \"boxplot\", fill: \"none\", outliers: false}]})",
    );
    result.unwrap();
    assert!(warned.is_empty(), "{warned:?}");
    // The text plots keep each one's keys in a list their dispatcher checks
    // first; `format` is among them.
    let (result, warned) = warnings_of(
        "bar_chart([1, 2, 3], {format: \"ascii\"})\n\
         boxplot([1, 2, 3, 4], {format: \"ascii\"})\n\
         heatmap_ascii([[1, 2], [3, 4]], {format: \"ascii\"})",
    );
    result.unwrap();
    assert!(warned.is_empty(), "{warned:?}");
    let (result, warned) = warnings_of(
        "let t = table([{treatment: \"A\", response: 2.0}])\n\
         layered_plot(t, {x: \"treatment\", y: \"response\", layrs: []})",
    );
    result.unwrap();
    assert!(
        warned.len() == 1 && warned[0].contains("did you mean 'layers'"),
        "{warned:?}"
    );
}

#[test]
fn an_unknown_heatmap_colour_scheme_is_an_error() {
    let message = error("heatmap([[1, 2], [3, 4]], {colors: \"rainbow\"})");
    assert!(message.contains("unknown colors \"rainbow\""), "{message}");
    assert!(message.contains("\"viridis\""), "{message}");
    shown("heatmap([[1, 2], [3, 4]], {colors: \"reds\"})");
}

#[test]
fn an_unknown_enzyme_is_an_error_and_a_site_still_works() {
    let message = error("restriction_sites(dna\"GAATTCAAGAATTC\", \"EcoR1\")");
    assert!(message.contains("unknown enzyme \"EcoR1\""), "{message}");
    assert!(message.contains("EcoRI"), "{message}");
    assert_eq!(
        shown("len(restriction_sites(dna\"GAATTCAAGAATTC\", \"EcoRI\"))"),
        "2"
    );
    // A site written out, exact or with IUPAC codes, is still searched for.
    for site in ["GAATTC", "GANTTC"] {
        let hits = shown(&format!(
            "len(restriction_sites(dna\"GAATTCAAGAATTC\", \"{site}\"))"
        ));
        assert_ne!(hits, "0", "{site}");
    }
}

// ── 2. Aligned reads from the readers ──────────────────────────────────

const SAM: &str = "@HD\tVN:1.6\n\
@SQ\tSN:chr1\tLN:1000\n\
r1\t99\tchr1\t10\t60\t5M2S\t=\t50\t45\tACGTACG\tIIIIIII\n\
r2\t1107\tchr1\t20\t30\t3M1D2M\t=\t5\t-20\tACGTA\t*\n\
r3\t4\t*\t0\t0\t*\t*\t0\t0\tACG\t###\n";

#[test]
fn sam_records_have_the_aligned_read_fields() {
    let dir = scratch("sam");
    let path = dir.join("reads.sam");
    std::fs::write(&path, SAM).unwrap();
    let p = lit(&path);
    for reader in [format!("read_sam({p})"), format!("sam({p}) |> collect()")] {
        assert_eq!(
            shown(&format!(
                "{reader} |> map(|r| [r.qname, r.is_mapped, r.is_reverse, r.is_paired, r.is_duplicate, r.end_pos, r.is_mate_reverse]) |> str()"
            )),
            "[[r1, true, false, true, false, 14, true], [r2, true, true, true, true, 25, false], [r3, false, false, false, false, -1, false]]",
            "{reader}"
        );
        // The SAM columns keep their names and types.
        assert_eq!(
            shown(&format!(
                "let r = first({reader})\n[r.flag, r.pos, r.cigar, r.seq, r.qual, str(r.interval)] |> str()"
            )),
            "[99, 10, 5M2S, ACGTACG, IIIIIII, chr1:9-14(+)]"
        );
    }
    // A record from a reader still makes an AlignedRead, and its fields agree.
    assert_eq!(
        shown(&format!(
            "let r = read_sam({p}) |> to_records() |> first()\nlet a = aligned_read(r)\n[a.end_pos == r.end_pos, a.is_secondary == r.is_secondary] |> str()"
        )),
        "[true, true]"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bam_records_have_the_aligned_read_fields() {
    let bam = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/browser_reads.bam"
    );
    let p = format!("{:?}", bam.replace('\\', "/"));
    assert_eq!(
        shown(&format!(
            "bam({p}) |> filter(|r| r.qname == \"unmapped1\") |> collect() |> map(|r| [r.is_mapped, r.is_unmapped]) |> str()"
        )),
        "[[false, true]]"
    );
    assert_eq!(
        shown(&format!(
            "read_bam({p}) |> filter(|r| r.qname == \"read1\") |> map(|r| [r.is_paired, r.is_proper_pair, r.is_read1, r.end_pos]) |> str()"
        )),
        "[[true, true, true, 10049]]"
    );
}

#[test]
fn a_sam_reader_given_a_bam_says_so() {
    let bam = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/browser_reads.bam"
    );
    let p = format!("{:?}", bam.replace('\\', "/"));
    for call in [format!("read_sam({p})"), format!("sam({p})")] {
        let message = error(&call);
        assert!(
            message.contains("this is a BAM file; use bam() or read_bam()"),
            "{call}: {message}"
        );
    }
}

#[test]
fn aligned_read_values_have_the_mate_and_cigar_fields() {
    assert_eq!(
        shown(
            r#"let a = aligned_read({qname: "q", flag: 555, rname: "c", pos: 5, mapq: 9, cigar: "3S4M", rnext: "=", pnext: 1, tlen: 0, seq: "ACGTACG", qual: "*"})
[a.is_mate_unmapped, a.is_mate_reverse, a.is_qc_fail, a.cigar_ops |> map(|o| o.op + str(o.len)) |> join(",")] |> str()"#
        ),
        "[true, true, true, S3,M4]"
    );
}

// ── 3. Statistics, checked against R 4.5.2 and scipy ───────────────────

#[test]
fn cor_test_matches_r() {
    // cor.test(1:8, c(2,1,4,3,7,8,6,9)) in R 4.5.2.
    let base = "let x = [1, 2, 3, 4, 5, 6, 7, 8]\nlet y = [2, 1, 4, 3, 7, 8, 6, 9]\n";
    close(
        float(&format!("{base}cor_test(x, y).estimate")),
        0.8964214570007953,
    );
    close(
        float(&format!("{base}cor_test(x, y).statistic")),
        4.9543369430686264,
    );
    close(float(&format!("{base}cor_test(x, y).df")), 6.0);
    close(
        float(&format!("{base}cor_test(x, y).p_value")),
        0.0025667660962532253,
    );
    let ci = floats(&format!("{base}cor_test(x, y).conf_int"));
    close(ci[0], 0.5206086452865100);
    close(ci[1], 0.9812527738012913);
    // scipy.stats.pearsonr(x, y, alternative="greater").pvalue
    close(
        float(&format!(
            "{base}cor_test(x, y, {{alternative: \"greater\"}}).p_value"
        )),
        0.0012833830481266215,
    );
    // cor.test(..., alternative = "less", conf.level = 0.9)$conf.int
    let ci = floats(&format!(
        "{base}cor_test(x, y, {{alternative: \"less\", conf_level: 0.9}}).conf_int"
    ));
    assert_eq!(ci[0], -1.0);
    close(ci[1], 0.96587452549036812);
    // Spearman gives what spearman() gives.
    close(
        float(&format!(
            "{base}cor_test(x, y, {{method: \"spearman\"}}).estimate"
        )),
        float(&format!("{base}spearman(x, y).coefficient")),
    );
    let message = error(&format!("{base}cor_test(x, y, {{method: \"pearsn\"}})"));
    assert!(message.contains("\"pearson\""), "{message}");
}

#[test]
fn quantile_takes_a_list_and_rs_nine_types() {
    let data = "[3.1, 1.2, 5.5, 2.2, 9.9, 4.4, 7.0]";
    let probs = "[0, 0.1, 0.25, 0.5, 0.9, 1]";
    // quantile(d, probs, type = t, names = FALSE) in R 4.5.2.
    let r: [[f64; 6]; 9] = [
        [1.2, 1.2, 2.2, 4.4, 9.9, 9.9],
        [1.2, 1.2, 2.2, 4.4, 9.9, 9.9],
        [1.2, 1.2, 2.2, 4.4, 7.0, 9.9],
        [1.2, 1.2, 1.9500000000000002, 3.75, 7.8699999999999992, 9.9],
        [
            1.2,
            1.4000000000000001,
            2.4250000000000003,
            4.4,
            9.3200000000000003,
            9.9,
        ],
        [1.2, 1.2, 2.2, 4.4, 9.9, 9.9],
        [
            1.2,
            1.8000000000000003,
            2.6500000000000004,
            4.4,
            8.1600000000000001,
            9.9,
        ],
        [
            1.2,
            1.2666666666666666,
            2.3500000000000005,
            4.4,
            9.7066666666666670,
            9.9,
        ],
        [1.2, 1.3, 2.3687500000000004, 4.4, 9.6100000000000012, 9.9],
    ];
    for (t, want) in r.iter().enumerate() {
        let got = floats(&format!("quantile({data}, {probs}, {{type: {}}})", t + 1));
        for (g, w) in got.iter().zip(want) {
            close(*g, *w);
        }
    }
    // Type 7 is the default, as in R and numpy, and one probability gives one number.
    close(float(&format!("quantile({data}, 0.9)")), 8.16);
    close(float("quantile([2, 4, 6, 8], 0.5, {type: 2})"), 5.0);
    close(float("quantile(range(1, 11), 0.35, {type: 6})"), 3.85);
    assert!(error("quantile([1, 2], 0.5, {type: 10})").contains("1 to 9"));
}

#[test]
fn chi_square_contingency_takes_a_matrix() {
    // scipy.stats.chi2_contingency([[10,20,30],[6,9,17]], correction=False)
    let got = "chi_square_contingency(matrix([[10, 20, 30], [6, 9, 17]]))";
    close(float(&format!("{got}.statistic")), 0.27157465150403504);
    close(float(&format!("{got}.p_value")), 0.873028283380073);
}

#[test]
fn translate_takes_a_genetic_code_and_biopythons_options() {
    // Bio.Seq.Seq("ATGGCCATTGTAATGGGCCGCTGAAAGGGTGCCCGATAG").translate(...)
    let s = r#"dna"ATGGCCATTGTAATGGGCCGCTGAAAGGGTGCCCGATAG""#;
    assert_eq!(shown(&format!("str(translate({s}))")), "MAIVMGR");
    assert_eq!(
        shown(&format!("str(translate({s}, {{to_stop: false}}))")),
        "MAIVMGR*KGAR*"
    );
    assert_eq!(
        shown(&format!(
            "str(translate({s}, {{table: 2, to_stop: false}}))"
        )),
        "MAIVMGRWKGAR*"
    );
    assert_eq!(
        shown(&format!("str(translate({s}, {{table: 2}}))")),
        "MAIVMGRWKGAR"
    );
    // GTG starts a bacterial CDS and is read as M there.
    assert_eq!(
        shown(r#"str(translate(dna"GTGAAACCCTAG", {table: 11, cds: true}))"#),
        "MKP"
    );
    assert!(error(r#"translate(dna"ATGAAA", {cds: true})"#).contains("not a stop codon"));
    assert!(error(r#"translate(dna"ATG", {table: 7})"#).contains("unknown genetic code table 7"));
}

#[test]
fn bed_intersect_can_keep_bs_columns() {
    let code = r#"let a = table([{chrom: "chr1", start: 0, end: 100, name: "a1"}])
let b = table([{chrom: "chr1", start: 50, end: 150, name: "b1", score: 7}])
let out = bed_intersect(a, b, {keep_b: true})
[out.columns, out.b_name, out.b_score, out.overlap_length] |> str()"#;
    assert_eq!(
        shown(code),
        "[[chrom, start, end, name, b_chrom, b_start, b_end, b_name, b_score, overlap_start, overlap_end, overlap_length], [b1], [7], [50]]"
    );
}

#[test]
fn a_set_sorts_into_a_list() {
    assert_eq!(shown("sort(set([3, 1, 2]))"), "[1, 2, 3]");
    assert_eq!(shown("set([3, 1, 2]) |> sort(|a, b| b - a)"), "[3, 2, 1]");
}

#[test]
fn group_by_takes_a_key_function() {
    assert_eq!(
        shown(
            "let g = group_by([1, 2, 3, 4, 5], |x| x % 2)\n[keys(g), g[\"1\"], g[\"0\"]] |> str()"
        ),
        "[[0, 1], [1, 3, 5], [2, 4]]"
    );
    assert_eq!(
        shown(
            "let t = table([{g: \"a\", n: 1}, {g: \"b\", n: 5}, {g: \"c\", n: 9}])\n\
             let parts = t |> group_by(|r| r.n > 2)\n[keys(parts), nrow(parts[\"true\"])] |> str()"
        ),
        "[[false, true], 2]"
    );
    assert_eq!(
        shown("to_stream([\"aa\", \"b\", \"cc\"]) |> group_by(|s| len(s)) |> keys() |> str()"),
        "[1, 2]"
    );
    // A column name still works.
    assert_eq!(
        shown("let t = table([{g: \"a\"}, {g: \"a\"}])\nnrow(group_by(t, \"g\")[\"a\"])"),
        "2"
    );
}

#[test]
fn read_tsv_takes_read_csvs_options() {
    let dir = scratch("tsv");
    let path = dir.join("noheader.tsv");
    std::fs::write(&path, "1\t2\n3\t4\n").unwrap();
    let p = lit(&path);
    assert_eq!(
        shown(&format!("nrow(read_tsv({p}, {{header: false}}))")),
        "2"
    );
    assert_eq!(
        shown(&format!(
            "read_tsv({p}, {{stream: true}}) |> collect() |> len()"
        )),
        "1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn date_add_moves_months_and_years_along_the_calendar() {
    // dateutil.relativedelta gives the same.
    let day = |code: &str| shown(code)[..10].to_string();
    assert_eq!(day(r#"date_add("2024-01-31", 1, "months")"#), "2024-02-29");
    assert_eq!(day(r#"date_add("2023-01-31", 1, "month")"#), "2023-02-28");
    assert_eq!(day(r#"date_add("2024-02-29", 1, "years")"#), "2025-02-28");
    assert_eq!(day(r#"date_add("2024-03-31", -1, "months")"#), "2024-02-29");
    assert_eq!(day(r#"date_add("2024-01-01", 2, "weeks")"#), "2024-01-15");
    assert!(error(r#"date_add("2024-01-01", 1, "fortnights")"#).contains("unknown unit"));
}

#[test]
fn sparse_matrix_takes_a_table() {
    let code = r#"let t = table([{gene: "g1", a: 0, b: 3}, {gene: "g2", a: 5, b: 0}])
let m = sparse_matrix(t)
[nnz(m), to_record(to_dense(m)).row_names, to_record(m).col_names] |> str()"#;
    assert_eq!(shown(code), "[2, [g1, g2], [a, b]]");
    let triplets = r#"let t = table([{row: 0, col: 2, val: 1.5}, {row: 1, col: 0, val: 2}])
let m = sparse_matrix(t)
[to_record(m).nrow, to_record(m).ncol, nnz(m)] |> str()"#;
    assert_eq!(shown(triplets), "[2, 3, 2]");
}

// ── 4. The documentation audit ─────────────────────────────────────────

#[test]
fn kmer_count_refuses_k_outside_1_to_32() {
    for k in ["0", "33", "300"] {
        let message = error(&format!("kmer_count(dna\"ACGTACGT\", {k})"));
        assert!(message.contains("between 1 and 32"), "{k}: {message}");
    }
    shown("kmer_count(dna\"ACGTACGT\", 32)");
}

#[test]
fn protein_validates_its_letters_and_positions_count_from_one() {
    assert!(error(r#"protein("MK1!")"#).contains("invalid amino acid '1' at position 3"));
    assert!(error(r#"dna("ATXG")"#).contains("invalid DNA base 'X' at position 3"));
    assert!(error(r#"rna("AUTG")"#).contains("invalid RNA base 'T' at position 3"));
    assert_eq!(shown(r#"str(protein("mkv*"))"#), "MKV*");
}

#[test]
fn write_bed_takes_intervals_and_read_bed_keeps_bed12() {
    let dir = scratch("bed");
    let out = dir.join("iv.bed");
    let p = lit(&out);
    assert_eq!(
        shown(&format!(
            r#"write_bed([interval("chr1", 1, 10, "+"), interval("chr2", 5, 6)], {p})"#
        )),
        "2"
    );
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "chr1\t1\t10\t.\t0\t+\nchr2\t5\t6\n"
    );

    let bed12 = dir.join("genes.bed");
    std::fs::write(
        &bed12,
        "chr1\t100\t500\ttx1\t0\t+\t120\t480\t255,0,0\t2\t50,60,\t0,340,\n\
         chr1\t600\t700\ttx2\n",
    )
    .unwrap();
    let p = lit(&bed12);
    assert_eq!(
        shown(&format!(
            "let t = read_bed({p})\n[ncol(t), t.strand, t.thick_start, t.block_count, t.block_starts] |> str()"
        )),
        "[12, [+, nil], [120, nil], [2, nil], [0,340,, nil]]"
    );
    assert_eq!(
        shown(&format!(
            "bed({p}) |> collect() |> map(|r| len(keys(r))) |> str()"
        )),
        "[12, 4]"
    );
    // Written back, the twelve columns come out as they went in.
    let again = dir.join("again.bed");
    let q = lit(&again);
    shown(&format!(
        "write_bed(read_bed({p}) |> filter(|r| r.name == \"tx1\"), {q})"
    ));
    assert_eq!(
        std::fs::read_to_string(&again).unwrap(),
        "chr1\t100\t500\ttx1\t0\t+\t120\t480\t255,0,0\t2\t50,60,\t0,340,\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn consensus_handles_gaps_rna_and_protein() {
    assert_eq!(shown(r#"consensus(["A-", "A-"])"#), "A-");
    assert_eq!(shown(r#"consensus([rna"ACGU", rna"ACGU"])"#), "ACGU");
    assert_eq!(
        shown(r#"consensus([protein"MKV", protein"MKL", protein"MRL"])"#),
        "MKL"
    );
    assert_eq!(shown(r#"consensus([dna"A", dna"T"])"#), "A");
}

#[test]
fn subseq_shows_a_negative_start_as_given() {
    let message = error(r#"subseq(dna"ACGT", -5, 2)"#);
    assert!(message.contains("subseq(-5, 2)"), "{message}");
}

#[test]
fn writers_take_a_stream() {
    let dir = scratch("streams");
    let fa = dir.join("in.fa");
    std::fs::write(&fa, ">a\nACGT\n>b\nGGCC\n").unwrap();
    let out = dir.join("out.fa");
    assert_eq!(
        shown(&format!("write_fasta(fasta({}), {})", lit(&fa), lit(&out))),
        "2"
    );
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        ">a\nACGT\n>b\nGGCC\n"
    );
    let fq = dir.join("out.fq");
    let (result, warned) = warnings_of(&format!("write_fastq(fasta({}), {})", lit(&fa), lit(&fq)));
    assert_eq!(result.unwrap(), Value::Int(2));
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("Phred 40"), "{warned:?}");
    assert_eq!(
        std::fs::read_to_string(&fq).unwrap(),
        "@a\nACGT\n+\nIIII\n@b\nGGCC\n+\nIIII\n"
    );
    let bed = dir.join("out.bed");
    assert_eq!(
        shown(&format!(
            "write_bed(to_stream([{{chrom: \"c\", start: 1, end: 2}}]), {})",
            lit(&bed)
        )),
        "1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_key_anywhere_left_of_a_coalesce_falls_through() {
    assert_eq!(
        shown(
            r#"let m = {a: 1}
env("BIOLANG_SURELY_UNSET_VAR") ?? m["x"] ?? 4"#
        ),
        "4"
    );
    assert_eq!(
        shown(
            r#"let m = {a: 1}
nil ?? m.x ?? m["y"] ?? m.a"#
        ),
        "1"
    );
}

#[test]
fn bitwise_and_binds_tighter_than_comparison() {
    assert_eq!(shown("5 & 4 == 4"), "true");
    assert_eq!(shown("5 & 2 == 0"), "true");
    assert_eq!(shown("6 ^ 3 == 5"), "true");
    assert_eq!(shown("1 + 2 & 3"), "3");
}

#[test]
fn a_used_up_stream_is_an_error_for_every_consumer() {
    let code = "let st = to_stream([1, 2, 3])\nlet first = count(st)\n";
    assert_eq!(shown(&format!("{code}first")), "3");
    for consumer in ["count(st)", "collect(st)", "len(collect(st))"] {
        let message = error(&format!("{code}{consumer}"));
        assert!(
            message.contains("stream already consumed"),
            "{consumer}: {message}"
        );
    }
    // next() still says nil at the end.
    assert_eq!(shown(&format!("{code}next(st)")), "nil");
    // And stream_take() an empty list, so a loop that takes batches stops after
    // a last batch that was not full.
    assert_eq!(shown(&format!("{code}len(stream_take(st, 2))")), "0");
    assert_eq!(
        shown("let s = to_stream([1, 2, 3])\n[len(stream_take(s, 2)), len(stream_take(s, 2)), len(stream_take(s, 2))]"),
        "[2, 1, 0]"
    );
}

#[test]
fn a_huge_count_does_not_reserve_memory_for_it() {
    for take in [
        "stream_take(s, n)",
        "take(s, n)",
        "head(s, n)",
        "collect(stream_chunks(s, n))[0]",
    ] {
        let code = format!("let n = 1 << 60\nlet s = to_stream([1, 2, 3])\nlen({take})");
        assert_eq!(shown(&code), "3", "{take}");
    }
}

// ── 5. to_record ───────────────────────────────────────────────────────

#[test]
fn to_record_gives_what_field_access_gives() {
    // Field by field, for each kind of value.
    assert_eq!(
        shown(
            r#"let v = interval("chr1", 5, 10, "-")
let r = to_record(v)
[r.chrom == v.chrom, r.start == v.start, r.end == v.end, r.strand == v.strand] |> str()"#
        ),
        "[true, true, true, true]"
    );
    assert_eq!(
        shown(
            r#"let v = variant("chr1", 100, "A", "G")
let r = to_record(v)
[r.chrom == v.chrom, r.pos == v.pos, r.ref == v.ref, r.alt == v.alt, r.is_snp == v.is_snp, r.is_transition == v.is_transition, r.variant_type == v.variant_type] |> str()"#
        ),
        "[true, true, true, true, true, true, true]"
    );
    assert_eq!(
        shown(
            r#"let v = aligned_read({qname: "q", flag: 83, rname: "c", pos: 5, mapq: 9, cigar: "3S4M", rnext: "=", pnext: 1, tlen: 0, seq: "ACGTACG", qual: "IIIIIII"})
let r = to_record(v)
[r.flag == v.flag, r.is_reverse == v.is_reverse, r.end_pos == v.end_pos, r.interval == v.interval, r.cigar_ops == v.cigar_ops, r.is_mate_reverse == v.is_mate_reverse] |> str()"#
        ),
        "[true, true, true, true, true, true]"
    );
    assert!(error("to_record(5)").contains("to_record() takes a value with fields"));
}
