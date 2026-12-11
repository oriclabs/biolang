//! Values that disagreed with Biopython, Bioconductor or samtools in the
//! cross-implementation samples, and with the SDK stress tests.

use bl_core::error::BioLangError;
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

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

/// A fresh scratch folder for one test.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bl-engine-fixes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A path as a BioLang string literal.
fn lit(path: &std::path::Path) -> String {
    format!("{:?}", path.to_string_lossy().replace('\\', "/"))
}

// ── VCF: a missing QUAL is nil ──────────────────────────────────────────

const VCF: &str = "##fileformat=VCFv4.2\n\
#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n\
chr1\t100\t.\tA\tG\t50\tPASS\tDP=20\n\
chr1\t200\t.\tC\tT\t.\tPASS\tDP=5\n\
chr1\t300\t.\tG\tA\t30\tPASS\tDP=12\n";

#[test]
fn a_missing_vcf_qual_is_nil_and_left_out_of_the_mean() {
    let dir = scratch("vcf");
    let path = dir.join("calls.vcf");
    std::fs::write(&path, VCF).unwrap();
    let p = lit(&path);
    assert_eq!(
        shown(&format!(
            "read_vcf({p}) |> map(|v| v.qual) |> map(|q| str(q)) |> join(\" \")"
        )),
        "50.0 nil 30.0"
    );
    assert_eq!(
        shown(&format!(
            "read_vcf({p}) |> filter(|v| v.qual == nil) |> len()"
        )),
        "1"
    );
    // The mean is over the two variants with a QUAL: (50 + 30) / 2.
    assert_eq!(
        shown(&format!("variant_summary(read_vcf({p}))[0].mean_qual")),
        "40.0"
    );
    // Written back, the missing QUAL is "." again.
    let out = dir.join("out.vcf");
    let o = lit(&out);
    run(&format!("write_vcf(read_vcf({p}), {o})")).unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("chr1\t200\t.\tC\tT\t.\tPASS"), "{written}");
    // A variant made without a QUAL has none.
    assert_eq!(
        shown("variant(\"chr1\", 5, \"A\", \"G\").qual == nil"),
        "true"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ── SAM: an aligned read's interval is 0-based half-open ────────────────

#[test]
fn an_aligned_reads_interval_is_the_bed_interval() {
    let code = "let r = aligned_read({qname: \"r\", flag: 0, rname: \"chr1\", pos: 10, mapq: 60, cigar: \"5M\", seq: \"ACGTA\", qual: \"IIIII\"})\n\
                [r.interval.start, r.interval.end, r.end_pos]";
    assert_eq!(shown(code), "[9, 14, 14]");
}

// ── coord_convert reads a VCF position ──────────────────────────────────

#[test]
fn coord_convert_takes_a_vcf_pos() {
    assert_eq!(
        shown("let s = coord_convert(coord_vcf({chrom: \"chr1\", pos: 1001}), \"bed\")\n[s.start, s.end]"),
        "[1000, 1001]"
    );
    // A deletion spans its REF allele.
    assert_eq!(
        shown("let s = coord_convert(coord_vcf({chrom: \"chr1\", pos: 1001, ref: \"ACG\"}), \"bed\")\n[s.start, s.end]"),
        "[1000, 1003]"
    );
    assert_eq!(
        shown("let s = coord_convert(coord_gff({chrom: \"chr1\", start: 1001, end: 2000}), \"bed\")\n[s.start, s.end]"),
        "[1000, 2000]"
    );
    // Neither start nor pos: an error, not 0.
    assert!(run("coord_convert(coord_vcf({chrom: \"chr1\"}), \"bed\")").is_err());
}

// ── align: affine traceback and modes ───────────────────────────────────

#[test]
fn align_strings_agree_with_the_affine_score() {
    // One gap of two (-4 - 2) and a match: -5. The strings were GGT / -G-,
    // two gaps that score -9.
    assert_eq!(
        shown(
            r#"let a = align("GGT", "G", "global", 1, -1, -1, -4)
[a.score, a.aligned1, a.aligned2]"#
        ),
        "[-5, GGT, G--]"
    );
}

#[test]
fn align_refuses_an_unknown_mode() {
    let error = run(r#"align("ACGT", "ACGT", "locl")"#).unwrap_err();
    assert!(error.message.contains("unknown mode 'locl'"), "{error}");
    assert_eq!(shown(r#"align("ACGT", "ACGT", "local").score"#), "8");
}

// ── flagstat, fastq_stats and n50 ───────────────────────────────────────

const SAM: &str = "@SQ\tSN:chr1\tLN:1000\n\
r1\t99\tchr1\t100\t60\t5M\t=\t200\t105\tACGTA\tIIIII\n\
r1\t147\tchr1\t200\t60\t5M\t=\t100\t-105\tACGTA\tIIIII\n\
r1\t355\tchr1\t300\t0\t5M\t=\t200\t0\tACGTA\tIIIII\n\
r2\t2129\tchr1\t400\t60\t5M\t=\t200\t0\tACGTA\tIIIII\n\
r3\t4\t*\t0\t0\t*\t*\t0\t0\tACGTA\tIIIII\n";

#[test]
fn flagstat_counts_pairs_over_primary_records_and_reads_sam_records() {
    let dir = scratch("sam");
    let path = dir.join("small.sam");
    std::fs::write(&path, SAM).unwrap();
    let p = lit(&path);
    let summary = |reads: &str| {
        shown(&format!(
            "let f = flagstat({reads})\n[f.total, f.mapped, f.secondary, f.supplementary, f.paired, f.proper_pair, f.read1, f.read2]"
        ))
    };
    // Five records; the secondary (355) and supplementary (2129) ones are
    // left out of the pair counts, as samtools does.
    let expected = "[5, 4, 1, 1, 2, 2, 1, 1]";
    assert_eq!(
        summary(&format!("read_sam({p}) |> map(|r| aligned_read(r))")),
        expected
    );
    // The records sam() streams, and read_sam's table, gave zeros or a
    // type error.
    assert_eq!(summary(&format!("sam({p}) |> collect()")), expected);
    assert_eq!(summary(&format!("read_sam({p})")), expected);
    assert!(run("flagstat([1, 2])").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fastq_stats_takes_a_path() {
    let dir = scratch("fastq");
    let path = dir.join("reads.fastq");
    let text = "@a\nACGT\n+\nIIII\n@b\nAC\n+\n##\n";
    std::fs::write(&path, text).unwrap();
    let p = lit(&path);
    assert_eq!(
        shown(&format!(
            "let s = fastq_stats({p})\n[s.n_reads, s.total_bases]"
        )),
        "[2, 6]"
    );
    assert_eq!(
        shown(&format!(
            "let s = fastq_stats(read_text({p}))\n[s.n_reads, s.total_bases]"
        )),
        "[2, 6]"
    );
    assert!(run("fastq_stats(\"no/such/file.fastq\")").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn n50_is_the_smallest_length_covering_half() {
    // Total 7: 3 alone covers 3, under half; 3 + 2 covers 5.
    assert_eq!(shown("n50([3, 2, 2])"), "2");
    assert_eq!(shown("n50([2, 2, 2, 2])"), "2");
    assert_eq!(shown("n50([10, 1, 1, 1, 1])"), "10");
    assert_eq!(shown("n50([])"), "0");
}

// ── checkpoints ─────────────────────────────────────────────────────────

#[test]
fn resume_checkpoint_returns_the_value_saved() {
    let name = format!("bl-engine-fixes-{}", std::process::id());
    assert_eq!(
        shown(&format!(
            "checkpoint(\"{name}\", {{genes: [\"TP53\", \"BRCA1\"], n: 2, ratio: 0.5}})\n\
             let r = resume_checkpoint(\"{name}\")\n\
             [r.genes[1], r.n, r.ratio, type(r.n)]"
        )),
        "[BRCA1, 2, 0.5, Int]"
    );
    if let Some(home) = dirs_home() {
        let _ = std::fs::remove_file(
            home.join(".biolang")
                .join("checkpoints")
                .join(format!("{name}.json")),
        );
    }
    assert_eq!(
        shown("resume_checkpoint(\"bl-engine-fixes-never-saved\")"),
        "nil"
    );
}

#[test]
fn checkpoint_names_cannot_leave_the_checkpoint_folder() {
    for name in ["../x", "a/b", "a\\\\b", "..", ".hidden", "", "C:x"] {
        assert!(
            run(&format!("checkpoint(\"{name}\", 1)")).is_err(),
            "checkpoint name {name:?} was accepted"
        );
        assert!(run(&format!("resume_checkpoint(\"{name}\")")).is_err());
    }
}

fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
}

// ── -0.0, round and validate_seq ────────────────────────────────────────

#[test]
fn empty_float_sums_are_positive_zero() {
    // A row with no stored entries summed to -0.0.
    let sums =
        shown("let m = sparse_matrix(2, 2, [{row: 0, col: 0, val: 1.5}])\nsparse_row_sums(m)");
    assert_eq!(sums, "[1.5, 0.0]");
}

#[test]
fn round_decides_on_the_exact_binary_value() {
    // 2.675 is stored as 2.67499999999999982...
    assert_eq!(shown("round(2.675, 2)"), "2.67");
    assert_eq!(shown("round(1.005, 2)"), "1.0");
    // Exact ties round away from zero.
    assert_eq!(shown("round(0.125, 2)"), "0.13");
    assert_eq!(shown("round(-0.125, 2)"), "-0.13");
    assert_eq!(shown("round(2.5)"), "3");
    assert_eq!(shown("round(1234.5678, 2)"), "1234.57");
}

#[test]
fn validate_seq_accepts_what_the_constructors_accept() {
    assert_eq!(shown("validate_seq(dna(\"ACGTR\"))"), "true");
    assert_eq!(shown("validate_seq(rna(\"ACGUN\"))"), "true");
    assert_eq!(shown("validate_seq(\"ACGTX\")"), "false");
    assert_eq!(shown("validate_seq(\"acgtn\")"), "true");
}

// ── Modules, plugins and SAM's "*" ──────────────────────────────────────

#[test]
fn a_host_can_call_a_function_of_a_module_imported_under_a_name() {
    // The SDKs call by name; "gc.double" was looked up as one variable.
    let mut interpreter = Interpreter::new();
    interpreter.register_virtual_module("engine_fixes_gc.bl", "fn double(x) { x * 2 }");
    let tokens = Lexer::new("import \"engine_fixes_gc.bl\" as gc")
        .tokenize()
        .unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    interpreter.run(&parsed.program).unwrap();
    assert_eq!(
        interpreter
            .call_named_value("gc.double", vec![Value::Int(21)])
            .unwrap(),
        Value::Int(42)
    );
    assert_eq!(
        interpreter
            .call_named_value_with_named("gc.double", vec![Value::Int(4)], vec![])
            .unwrap(),
        Value::Int(8)
    );
    assert!(interpreter.call_named_value("gc.triple", vec![]).is_err());
    assert!(interpreter.call_named_value("nope.double", vec![]).is_err());
}

/// A plugin in ~/.biolang/plugins whose kind no runner handles, so calling
/// one of its operations fails at once with "unsupported plugin kind",
/// after the call has reached the plugin.
fn fake_plugin(name: &str, operations: &[&str]) -> std::path::PathBuf {
    let dir = dirs_home()
        .expect("a home folder")
        .join(".biolang")
        .join("plugins")
        .join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let operations: Vec<String> = operations.iter().map(|o| format!("{o:?}")).collect();
    std::fs::write(
        dir.join("plugin.json"),
        format!(
            "{{\"spec_version\": \"1\", \"name\": {name:?}, \"version\": \"0.0.1\", \
             \"description\": \"test\", \"kind\": \"no-such-kind\", \
             \"entrypoint\": \"main.txt\", \"operations\": [{}]}}",
            operations.join(", ")
        ),
    )
    .unwrap();
    std::fs::write(dir.join("main.txt"), "").unwrap();
    dir
}

#[test]
fn a_plugin_operation_can_be_called_as_a_field_of_its_import() {
    // `mf.find_motifs(...)` was "cannot call field 'find_motifs' on Record".
    let name = format!("bl-engine-fixes-call-{}", std::process::id());
    let dir = fake_plugin(&name, &["find_motifs"]);
    let result = run(&format!(
        "import \"{name}\" as mf\nmf.find_motifs([\"ATCGAT\"], 6)"
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let message = result.unwrap_err().to_string();
    assert!(message.contains("unsupported plugin kind"), "{message}");
}

#[test]
fn a_plugin_operation_named_like_a_builtin_is_warned_about() {
    let name = format!("bl-engine-fixes-shadow-{}", std::process::id());
    let dir = fake_plugin(&name, &["gc_content", "plugin_only_op"]);
    let warned = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = warned.clone();
    bl_core::warnings::reset();
    bl_core::warnings::set_sink(Some(std::sync::Arc::new(move |m: &str| {
        sink.lock().unwrap().push(m.to_string())
    })));
    let result = run(&format!("import \"{name}\"\n1"));
    bl_core::warnings::set_sink(None);
    let _ = std::fs::remove_dir_all(&dir);
    result.unwrap();
    let warned = warned.lock().unwrap();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("'gc_content'"), "{warned:?}");
}

#[test]
fn an_aligned_read_takes_sams_star_for_no_qualities() {
    // `qual: "*"` was "seq length (4) must match qual length (1)".
    let read = "aligned_read({qname: \"r\", flag: 0, rname: \"chr1\", pos: 1, mapq: 60, \
                cigar: \"4M\", seq: \"ACGT\", qual: \"*\"})";
    assert_eq!(shown(&format!("{read}.qual")), shown("qual\"\""));
}
