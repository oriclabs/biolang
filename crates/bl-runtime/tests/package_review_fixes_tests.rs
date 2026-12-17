//! Faults found by running every package against small worked inputs.
//!
//! Each of these returned a wrong number, an invented one, or crashed, and
//! nothing had called the builtin with an input whose answer was known.

use bl_core::value::Value;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.into_info().message)?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.into_info().message)?;
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

fn number(code: &str) -> f64 {
    match run(code).unwrap() {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("expected a number, got {other:?}"),
    }
}

fn text(code: &str) -> String {
    match run(code).unwrap() {
        Value::Str(value) => value,
        other => panic!("expected text, got {other:?}"),
    }
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

// R: nnls::nnls(A, b)$x, divided by its sum. The third column is held at 0.
const NNLS: &str = "let a = table({A: [10.0, 0.0, 5.0, 2.0, 7.0], B: [0.0, 8.0, 5.0, 3.0, 1.0], C: [4.0, 4.0, 6.0, 2.0, 5.0]})\n";

#[test]
fn nnls_matches_r_and_does_not_depend_on_the_units() {
    let expected = [0.23338005743, 0.76661994257, 0.0];
    for (i, want) in expected.iter().enumerate() {
        let got = number(&format!("{NNLS}nnls([3.1, 5.9, 4.2, 2.6, 1.0], a)[{i}]"));
        assert!(close(got, *want, 1e-8), "fraction {i}: {got} vs {want}");
    }
    // The same mixture in units a thousand times larger, and a thousand
    // times smaller: the fractions cannot change.
    for scale in ["1000.0", "0.001"] {
        let code = format!(
            "let a = table({{A: [10.0, 0.0, 5.0] |> map(|v| v * {scale}), B: [0.0, 8.0, 5.0] |> map(|v| v * {scale})}})\nnnls([2.5, 6.0, 5.0] |> map(|v| v * {scale}), a)[0]"
        );
        assert!(
            close(number(&code), 0.25, 1e-8),
            "scale {scale}: {}",
            number(&code)
        );
    }
}

#[test]
fn estimate_purity_refuses_a_cell_type_that_is_not_there() {
    let labelled = "estimate_purity(table({cell_type: [\"T\", \"B\"], s1: [0.6, 0.4]}), \"Tumor\")";
    assert!(run(labelled).unwrap_err().contains("Tumor"));
    let unlabelled = "estimate_purity(table({s1: [0.6, 0.4]}), \"Tumor\")";
    assert!(run(unlabelled).unwrap_err().contains("Tumor"));
}

#[test]
fn marker_score_is_the_mean_expression_of_the_marker_genes() {
    let code = "let bulk = table({gene: [\"CD8A\", \"CD19\", \"CD3E\", \"X\"], s1: [5.0, 1.0, 7.0, 2.0], s2: [1.0, 7.0, 3.0, 2.0]})\nlet m = marker_score(bulk, {T: [\"CD8A\", \"CD3E\"], B: [\"CD19\"]})\n";
    assert_eq!(text(&format!("{code}m[0].cell_type")), "B");
    assert!(close(number(&format!("{code}m[0].s2")), 7.0, 1e-12));
    assert!(close(number(&format!("{code}m[1].s1")), 6.0, 1e-12));
    assert!(close(number(&format!("{code}m[1].s2")), 2.0, 1e-12));
    let unknown = "marker_score(table({gene: [\"A\"], s1: [1.0]}), {T: [\"nope\"]})";
    assert!(run(unknown).unwrap_err().contains("nope"));
}

#[test]
fn reference_classify_breaks_a_tied_vote_the_same_way_every_time() {
    let code = "reference_classify([[1.0], [1.0]], [[1.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]], [\"A\", \"A\", \"B\", \"B\"])[0].label";
    for _ in 0..12 {
        assert_eq!(text(code), "A");
    }
}

#[test]
fn pathway_enrichment_ignores_hits_the_database_does_not_know() {
    let code = "let db = table({pathway: [\"p\", \"p\", \"p\", \"q\", \"q\", \"q\", \"q\", \"r\", \"r\", \"r\"], metabolite: [\"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\", \"h\", \"i\", \"j\"]})\nlet known = pathway_enrichment([\"a\", \"b\"], db)\nlet padded = pathway_enrichment([\"a\", \"b\", \"z1\", \"z2\", \"z3\", \"z4\", \"z5\", \"z6\", \"z7\", \"z8\"], db)\n";
    let known = number(&format!("{code}known[0].p_value"));
    let padded = number(&format!("{code}padded[0].p_value"));
    assert!(close(known, padded, 1e-12), "{known} vs {padded}");
}

#[test]
fn newick_branch_lengths_may_carry_a_signed_exponent() {
    let got = number("patristic_distance(nw_parse(\"(A:1e-2,B:2.5E+1);\"), \"A\", \"B\")");
    assert!(close(got, 25.01, 1e-9), "{got}");
}

#[test]
fn upgma_writes_a_tree_whose_root_has_two_children() {
    let tree = text("upgma([\"A\", \"B\", \"C\"], table({A: [0.0, 2.0, 6.0], B: [2.0, 0.0, 6.0], C: [6.0, 6.0, 0.0]}))");
    assert!(
        tree.starts_with("((A:") && tree.ends_with("C:3.000000);"),
        "{tree}"
    );
    assert_eq!(tree.matches('(').count(), 2, "{tree}");
}

#[test]
fn a_missing_p_value_is_neither_a_lead_snp_nor_the_top_of_the_plot() {
    let stats = "let s = parse_sumstats(\"CHR BP SNP P\\n1 100 rsA 1e-10\\n1 5000000 rsB NA\\n3 77 rsC 0.2\\n\")\n";
    assert_eq!(number(&format!("{stats}nrow(clump(s))")), 1.0);
    assert_eq!(number(&format!("{stats}nrow(manhattan_data(s))")), 2.0);
    assert!(
        number(&format!(
            "{stats}max(col(manhattan_data(s), \"neg_log10_p\"))"
        )) < 11.0
    );
    assert_eq!(number("nrow(qq_data([0.5, nil, 0.01]))"), 2.0);
}

#[test]
fn quantile_normalize_gives_tied_values_the_same_result() {
    let code = "let m = quantile_normalize([[5.0, 4.0, 3.0], [2.0, 1.0, 4.0], [3.0, 4.0, 6.0], [4.0, 2.0, 8.0]])\n";
    let first = number(&format!("{code}m[0][1]"));
    let second = number(&format!("{code}m[2][1]"));
    assert!(close(first, second, 1e-12), "{first} vs {second}");
    assert!(close(first, 31.0 / 6.0, 1e-9), "{first}");
    assert!(close(number(&format!("{code}m[1][0]")), 2.0, 1e-9));
}

// ── Drug response ────────────────────────────────────────────────────

#[test]
fn dose_response_curve_is_viability_that_falls_with_dose() {
    let at = |i: usize| {
        number(&format!(
            "dose_response_curve([0.0, 0.000001, 0.01, 1.0, 100.0], 1.0, 1.0, 100.0, 0.0)[{i}]"
        ))
    };
    assert!(close(at(0), 100.0, 1e-12));
    assert!(
        close(at(1), 100.0, 1e-3),
        "no jump just above zero: {}",
        at(1)
    );
    assert!(close(at(2), 99.00990099, 1e-6));
    assert!(close(at(3), 50.0, 1e-12));
    assert!(close(at(4), 0.9900990099, 1e-6));
}

// R: nls(y ~ bottom + (top - bottom) / (1 + (x / ic50)^slope)).
const DOSES: &str = "let x = [0.01, 0.03, 0.1, 0.3, 1.0, 3.0, 10.0, 30.0, 100.0]\nlet y = [98.2, 99.5, 93.1, 85.4, 61.0, 33.2, 14.9, 7.1, 5.6]\n";

#[test]
fn fit_ic50_matches_r_nls_on_falling_viability() {
    let field = |name: &str| number(&format!("{DOSES}fit_ic50(x, y).{name}"));
    assert!(close(field("ic50"), 1.424756413, 1e-5), "{}", field("ic50"));
    assert!(
        close(field("slope"), 1.102447484, 1e-5),
        "{}",
        field("slope")
    );
    assert!(close(field("top"), 99.26903735, 1e-4), "{}", field("top"));
    assert!(
        close(field("bottom"), 4.488702183, 1e-4),
        "{}",
        field("bottom")
    );
    assert!(close(field("r2"), 0.9995615372, 1e-8), "{}", field("r2"));
}

#[test]
fn fit_ic50_fits_a_rising_response_too() {
    // The same data as percent inhibition. `top` is the response at zero
    // dose and `bottom` the response at saturating dose, whichever is larger.
    let field = |name: &str| {
        number(&format!(
            "{DOSES}fit_ic50(x, y |> map(|v| 100.0 - v)).{name}"
        ))
    };
    assert!(close(field("ic50"), 1.424756413, 1e-5));
    assert!(close(field("slope"), 1.102447484, 1e-5));
    assert!(close(field("top"), 0.730962495, 1e-4));
    assert!(close(field("bottom"), 95.51129784, 1e-4));
}

#[test]
fn bliss_excess_is_positive_for_synergy() {
    // Expected viability 56%; observed 40% is 16 points more killing.
    assert!(close(number("bliss_synergy(80.0, 70.0, 40.0)"), 16.0, 1e-9));
    assert!(close(
        number("bliss_synergy(50.0, 50.0, 60.0)"),
        -35.0,
        1e-9
    ));
}

#[test]
fn loewe_synergy_uses_the_observed_effect() {
    // At 50% effect each drug alone needs its IC50.
    assert!(close(
        number("loewe_synergy(1.0, 2.0, 0.5, 1.0, 50.0)"),
        0.0,
        1e-12
    ));
    // At 90% effect each alone needs 9 x IC50 (median-effect equation, slope 1):
    // CI = 0.5/9 + 1/18 = 1/9.
    assert!(close(
        number("loewe_synergy(1.0, 2.0, 0.5, 1.0, 90.0)"),
        8.0 / 9.0,
        1e-12
    ));
    assert!(run("loewe_synergy(1.0, 2.0, 0.5, 1.0, 100.0)").is_err());
    assert!(run("loewe_synergy(0.0, 2.0, 0.5, 1.0, 50.0)").is_err());
}

// ── qPCR and structure ───────────────────────────────────────────────

#[test]
fn genorm_stability_is_the_sd_of_ct_differences() {
    // Worked by hand: gene 0 against gene 1 differs by [-2, -2, -1.6] (sd
    // 0.2309) and against gene 2 by [-8, -5, -9.5] (sd 2.2913); M = 1.2611.
    let code = "let m = genorm_stability(table({s1: [20.0, 22.0, 28.0], s2: [21.0, 23.0, 26.0], s3: [20.5, 22.1, 30.0]}), [0, 1, 2])\n";
    assert!(close(number(&format!("{code}m[0].m_score")), 1.2611, 1e-3));
    assert!(close(number(&format!("{code}m[1].m_score")), 1.3507, 1e-3));
    assert!(close(number(&format!("{code}m[2].m_score")), 2.3809, 1e-3));
}

const HELIX: &str = "let helix = range(0, 9) |> map(|i| [2.3 * cos(i * 1.7453292519943295), 2.3 * sin(i * 1.7453292519943295), 1.5 * i])\n";
const STRAND: &str =
    "let strand = range(0, 9) |> map(|i| [3.3 * i, if i % 2 == 0 { 0.0 } else { 1.8 }, 0.0])\n";
const ZIGZAG: &str = "let zigzag = [[0.0, 0.0, 0.0], [3.8, 0.0, 0.0], [3.8, 3.8, 0.0], [7.6, 3.8, 0.0], [7.6, 7.6, 0.0], [11.4, 7.6, 0.0]]\n";

#[test]
fn secondary_structure_tells_helix_strand_and_coil_apart() {
    let all = |code: &str, name: &str| {
        text(&format!(
            "{code}join(col(secondary_structure({name}), \"ss\"), \"\")"
        ))
    };
    assert_eq!(all(HELIX, "helix"), "HHHHHHHHH");
    assert_eq!(all(STRAND, "strand"), "EEEEEEEEE");
    assert_eq!(all(ZIGZAG, "zigzag"), "CCCCCC");
}

const TWO_CHAINS: &str = "let atoms = table({atom: [\"N\", \"CA\", \"C\", \"N\", \"CA\", \"C\", \"N\", \"CA\", \"C\", \"N\", \"CA\", \"C\"], chain: [\"A\", \"A\", \"A\", \"A\", \"A\", \"A\", \"A\", \"A\", \"A\", \"B\", \"B\", \"B\"], resseq: [9, 9, 9, 10, 10, 10, 11, 11, 11, 9, 9, 9], x: [0.0, 1.4, 2.0, 3.3, 4.0, 5.4, 6.0, 7.3, 8.0, 20.0, 21.4, 22.0], y: [0.0, 0.3, 1.6, 1.7, 3.0, 3.2, 4.5, 4.6, 6.0, 0.0, 0.3, 1.6], z: [0.0, 0.5, 0.2, 1.0, 0.4, 1.1, 0.6, 1.5, 0.9, 0.0, 0.5, 0.2]})\nlet b = backbone_angles(atoms)\n";

#[test]
fn backbone_angles_follow_the_chain_in_file_order() {
    assert_eq!(number(&format!("{TWO_CHAINS}nrow(b)")), 4.0);
    assert_eq!(number(&format!("{TWO_CHAINS}b[0].resseq")), 9.0);
    assert_eq!(number(&format!("{TWO_CHAINS}b[1].resseq")), 10.0);
    assert_eq!(text(&format!("{TWO_CHAINS}b[3].chain")), "B");
    // Residue 10 sits between 9 and 11, so it alone has both angles.
    assert!(number(&format!("{TWO_CHAINS}b[1].phi")).is_finite());
    assert!(number(&format!("{TWO_CHAINS}b[1].psi")).is_finite());
    assert!(number(&format!("{TWO_CHAINS}b[0].phi")).is_nan());
    assert!(number(&format!("{TWO_CHAINS}b[2].psi")).is_nan());
    // Chain B starts afresh: no angle reaches back into chain A.
    assert!(number(&format!("{TWO_CHAINS}b[3].phi")).is_nan());
}

const PDB: &str = "let text = \"MODEL        1\\nATOM      1  CA  ALA A   1       0.000   0.000   0.000  1.00  0.00           C\\nATOM      2  CA AGLY A   2       3.000   4.000   0.000  0.50  0.00           C\\nATOM      3  CA BGLY A   2       9.000   9.000   9.000  0.50  0.00           C\\nENDMDL\\nMODEL        2\\nATOM      1  CA  ALA A   1       5.000   5.000   5.000  1.00  0.00           C\\nENDMDL\\n\"\nlet atoms = pdb_parse(text)\n";

#[test]
fn pdb_parse_keeps_one_model_and_one_alternate_location() {
    assert_eq!(number(&format!("{PDB}nrow(atoms)")), 2.0);
    assert_eq!(
        number(&format!("{PDB}atoms[1].resseq + atoms[1].serial")),
        4.0
    );
    // rmsd and contact_map find x, y and z by name in such a table.
    assert!(close(
        number(&format!("{PDB}rmsd(atoms, atoms)")),
        0.0,
        1e-6
    ));
    assert_eq!(number(&format!("{PDB}nrow(contact_map(atoms, 6.0))")), 1.0);
}

// ── Proteomics, metabolomics, immune repertoires, trees ──────────────

const PROTEINS: &str = "let p = table({a_protein: [\"P1\", \"P2\"], b_gene: [\"G1\", \"G2\"], s1: [3.0, 7.0], s2: [1.0, 15.0], s3: [7.0, 31.0], s4: [15.0, 63.0]})\n";

#[test]
fn proteomics_functions_leave_text_columns_out_of_the_matrix() {
    // Read as zeros, the two name columns shifted every sample index by two.
    assert_eq!(number(&format!("{PROTEINS}len(log2_transform(p)[0])")), 4.0);
    assert!(close(
        number(&format!("{PROTEINS}log2_transform(p)[0][0]")),
        2.0,
        1e-12
    ));
    assert!(close(
        number(&format!(
            "{PROTEINS}protein_ttest(p, [0, 1], [2, 3])[0].mean_a"
        )),
        2.0,
        1e-12
    ));
    assert!(run(&format!("{PROTEINS}protein_ttest(p, [0, 1], [2, 9])"))
        .unwrap_err()
        .contains("9"));
}

#[test]
fn protein_ttest_reports_a_difference_for_values_already_on_the_log_scale() {
    let m = "let m = [[10.0, 12.0, 6.0, 8.0], [0.0, 0.0, 0.0, 0.0]]\n";
    assert!(close(
        number(&format!(
            "{m}protein_ttest(m, [0, 1], [2, 3], true)[0].log2fc"
        )),
        4.0,
        1e-12
    ));
    assert!(close(
        number(&format!("{m}protein_ttest(m, [0, 1], [2, 3])[0].log2fc")),
        (11.0f64 / 7.0).log2(),
        1e-12
    ));
    // 0 / 0 is not a fold change of 1.
    assert!(number(&format!("{m}protein_ttest(m, [0, 1], [2, 3])[1].log2fc")).is_nan());
}

#[test]
fn metabolomics_scaling_leaves_descriptors_and_text_alone() {
    let t = "let t = table({mz: [100.0, 200.0, 300.0], name: [\"a\", \"b\", \"c\"], rt: [1.0, 2.0, 3.0], s1: [3.0, 1.0, 7.0], s2: [4.0, 8.0, 6.0]})\n";
    assert!(close(
        number(&format!("{t}log_transform(t)[0].mz")),
        100.0,
        1e-12
    ));
    assert!(close(
        number(&format!("{t}log_transform(t)[0].s1")),
        2.0,
        1e-12
    ));
    for method in ["median", "sum", "quantile"] {
        let out = format!("{t}let n = normalize_samples(t, \"{method}\")\n");
        assert!(
            close(number(&format!("{out}n[1].mz")), 200.0, 1e-12),
            "{method}"
        );
        assert!(
            close(number(&format!("{out}n[1].rt")), 2.0, 1e-12),
            "{method}"
        );
        assert_eq!(text(&format!("{out}n[1].name")), "b", "{method}");
    }
    // Quantile: sorted rows average to 2, 5, 7.5; s1 = [3, 1, 7] takes them by rank.
    let q = format!("{t}normalize_samples(t, \"quantile\")[2].s1");
    assert!(close(number(&q), 7.5, 1e-12));
}

#[test]
fn pathway_enrichment_does_not_call_an_empty_pathway_significant() {
    let code = "let db = table({pathway: [\"p\", \"p\", \"p\", \"q\", \"q\", \"q\", \"q\", \"r\", \"r\", \"r\"], metabolite: [\"a\", \"b\", \"c\", \"d\", \"e\", \"f\", \"g\", \"h\", \"i\", \"j\"]})\nlet e = pathway_enrichment([\"a\", \"b\", \"c\"], db)\n";
    // All three hits are in p: one way out of choose(10, 3) = 120.
    assert!(close(
        number(&format!(
            "{code}filter(e, |r| r.pathway == \"p\")[0].p_value"
        )),
        1.0 / 120.0,
        1e-12
    ));
    // q has none of the hits; that is not enrichment.
    assert!(close(
        number(&format!(
            "{code}filter(e, |r| r.pathway == \"q\")[0].p_value"
        )),
        1.0,
        1e-12
    ));
}

#[test]
fn parse_vdj_reads_quoted_fields_and_missing_values() {
    let code = "let v = parse_vdj(\"barcode,cdr3,v_gene,j_gene\\nc1,CASS,TRBV1,TRBJ1\\nc1,CAVR,\\\"TRAV1,TRAV2\\\",TRAJ5\\nc2,None,None,TRBJ2\\n\")\n";
    assert_eq!(number(&format!("{code}nrow(v)")), 3.0);
    assert_eq!(text(&format!("{code}v[1].v_gene")), "TRAV1,TRAV2");
    assert_eq!(text(&format!("{code}v[1].j_gene")), "TRAJ5");
    assert_eq!(text(&format!("{code}str(v[2].cdr3 == nil)")), "true");
    assert_eq!(
        number(&format!("{code}clonotype_diversity(v).richness")),
        2.0
    );
    assert_eq!(
        number(&format!("{code}clonotype_diversity(v).total_cells")),
        1.0
    );
    assert_eq!(
        number(&format!("{code}clonotype_diversity(v).total_sequences")),
        2.0
    );
    assert_eq!(text(&format!("{code}vj_usage(v, \"j\")[0].gene")), "TRAJ5");
    assert_eq!(number(&format!("{code}nrow(vj_usage(v, \"j\"))")), 3.0);
    assert!(run("parse_vdj(\"\")").is_err());
    assert!(run("parse_vdj(\"x,y\\n1,2\\n\")")
        .unwrap_err()
        .contains("cdr3"));
}

#[test]
fn nw_parse_reads_quotes_comments_and_spaces_and_refuses_a_broken_tree() {
    let d = |tree: &str| {
        number(&format!(
            "patristic_distance(nw_parse(\"{tree}\"), \"A\", \"B\")"
        ))
    };
    assert!(close(d("(A:1 , B:2);"), 3.0, 1e-12));
    assert!(close(d("(A[&x=1]:1,B:2[c]);"), 3.0, 1e-12));
    assert_eq!(number("len(tree_leaves(nw_parse(\"(A:1 , B:2);\")))"), 2.0);
    assert_eq!(
        text("tree_leaves(nw_parse(\"('Homo sapiens':1,B:2);\"))[0]"),
        "Homo sapiens"
    );
    assert!(run("nw_parse(\"((A:1,B:2);\")")
        .unwrap_err()
        .contains("parenthes"));
    assert!(run("nw_parse(\"(A:1,B:2));\")")
        .unwrap_err()
        .contains("parenthes"));
}

// ── Peak annotation and copy number ──────────────────────────────────

const GENES: &str = "let genes = table({chrom: [\"chr1\", \"chr1\", \"chr1\", \"chr1\"], feature: [\"gene\", \"transcript\", \"exon\", \"gene\"], start: [1000, 1000, 1000, 200000], end: [90000, 90000, 1500, 210000], strand: [\"+\", \"+\", \"+\", \"-\"], gene_id: [\"G1\", \"G1\", \"G1\", \"G2\"], gene_name: [\"ALPHA\", \"ALPHA\", \"ALPHA\", \"BETA\"]})\n";

#[test]
fn annotate_peaks_measures_from_the_tss() {
    let peak = |start: i64, end: i64| {
        format!("{GENES}let a = annotate_peaks(table({{chrom: [\"chr1\"], start: [{start}], end: [{end}]}}), genes)[0]\n")
    };
    // 49 kb into the gene body: inside the gene, far from its start.
    assert_eq!(
        text(&format!("{}a.annotation", peak(50000, 50100))),
        "Intragenic"
    );
    assert_eq!(
        text(&format!("{}a.nearest_gene_id", peak(50000, 50100))),
        "G1"
    );
    assert_eq!(
        number(&format!("{}a.distance_to_gene", peak(50000, 50100))),
        0.0
    );
    assert_eq!(
        number(&format!("{}a.distance_to_tss", peak(50000, 50100))),
        49050.0
    );
    // 500 bp upstream of the start of G1.
    assert_eq!(text(&format!("{}a.annotation", peak(450, 550))), "Promoter");
    // G2 is on the minus strand: its TSS is its end, 210000.
    assert_eq!(
        text(&format!("{}a.annotation", peak(210400, 210600))),
        "Promoter"
    );
    assert_eq!(
        text(&format!("{}a.nearest_gene_id", peak(210400, 210600))),
        "G2"
    );
    assert_eq!(
        text(&format!("{}a.annotation", peak(140000, 140100))),
        "Distal"
    );
}

#[test]
fn annotate_peaks_leaves_a_peak_with_no_gene_on_its_chromosome_unannotated() {
    let code = format!("{GENES}let a = annotate_peaks(table({{chrom: [\"chr3\"], start: [5], end: [50]}}), genes)[0]\n");
    assert_eq!(text(&format!("{code}str(a.nearest_gene_id == nil) + str(a.distance_to_gene == nil) + str(a.annotation == nil)")), "truetruetrue");
}

#[test]
fn promoters_gives_each_gene_one_row() {
    assert_eq!(number(&format!("{GENES}nrow(promoters(genes))")), 2.0);
    assert_eq!(number(&format!("{GENES}promoters(genes)[1].tss")), 210000.0);
}

#[test]
fn parse_gtf_reads_gff3_ids_and_names() {
    let code = "let g = parse_gtf(\"chr1\tsrc\tgene\t1000\t5000\t.\t+\t.\tID=gene1;Name=ALPHA;gene_biotype=protein_coding\\n\")[0]\n";
    assert_eq!(text(&format!("{code}g.gene_id")), "gene1");
    assert_eq!(text(&format!("{code}g.gene_name")), "ALPHA");
    assert_eq!(text(&format!("{code}g.gene_type")), "protein_coding");
}

/// As in DNAcopy: ten bins on each side of a step are enough for a cut, and six
/// are not, as shuffling gives such a step in more than one of 100 tries.
#[test]
fn cbs_segment_finds_a_step_with_no_noise() {
    let step =
        |n: usize| format!("let s = cbs_segment(concat(repeat([0.0], {n}), repeat([1.0], {n})))\n");
    assert_eq!(number(&format!("{}nrow(s)", step(6))), 1.0);
    assert_eq!(number(&format!("{}nrow(s)", step(10))), 2.0);
    let mean = number(&format!("{}s[1].mean_ratio", step(10)));
    assert!(close(mean, 1.0, 1e-12));
}

#[test]
fn cnv_summary_counts_what_cn_call_calls() {
    // log2 ratio -1 is one copy of two: cn_call says CN 1, so it is a deletion.
    let seg = "let seg = table({start: [0, 10], end: [10, 20], mean_ratio: [-1.0, 0.585]})\n";
    assert_eq!(number(&format!("{seg}cn_call(seg, 2)[0].copy_number")), 1.0);
    assert_eq!(
        number(&format!("{seg}cnv_summary(seg).n_bins_deleted")),
        10.0
    );
    assert_eq!(
        number(&format!("{seg}cnv_summary(seg).n_bins_amplified")),
        10.0
    );
    assert!(close(
        number(&format!("{seg}cnv_summary(seg).fraction_altered")),
        1.0,
        1e-12
    ));
}

#[test]
fn log2_ratios_takes_the_pseudocount_as_an_argument() {
    assert!(close(number("log2_ratios([20], [10], 0)[0]"), 1.0, 1e-12));
    assert!(close(
        number("log2_ratios([20], [10])[0]"),
        (21.0f64 / 11.0).log2(),
        1e-12
    ));
    assert!(run("log2_ratios([20], [0], 0)")
        .unwrap_err()
        .contains("zero"));
}

// ── CRISPR screens, GWAS files, motifs, variants, Hi-C ───────────────

const SCREEN: &str = "let s = table({a_guide: [\"g1\", \"g2\", \"g3\", \"g4\"], b_gene: [\"X\", \"X\", \"Y\", \"Y\"], c1: [100, 300, 200, 200], t1: [200, 600, 400, 400]})\n";

#[test]
fn lfc_guides_compares_samples_at_the_same_depth() {
    // The treated sample was sequenced twice as deep and nothing else differs.
    assert!(close(
        number(&format!("{SCREEN}lfc_guides(s, [2], [3])[0].lfc")),
        0.0,
        1e-12
    ));
    assert!(run(&format!("{SCREEN}lfc_guides(s, [0], [3])"))
        .unwrap_err()
        .contains("a_guide"));
    assert!(run(&format!("{SCREEN}lfc_guides(s, [2], [9])"))
        .unwrap_err()
        .contains("9"));
}

#[test]
fn mageck_score_orders_tied_genes_the_same_way_every_time() {
    let first = text(&format!(
        "{SCREEN}join(col(mageck_score(s, [2], [3]), \"gene\"), \",\")"
    ));
    assert_eq!(first, "X,Y");
    for _ in 0..10 {
        assert_eq!(
            text(&format!(
                "{SCREEN}join(col(mageck_score(s, [2], [3]), \"gene\"), \",\")"
            )),
            first
        );
    }
    // Every guide has the same fold change, so every guide shares one rank.
    assert!(close(number(&format!("{SCREEN}mageck_score(s, [2], [3])[0].rra_score - mageck_score(s, [2], [3])[1].rra_score")), 0.0, 1e-12));
}

#[test]
fn parse_sumstats_reads_any_run_of_spaces_and_commas() {
    let spaced =
        "let s = parse_sumstats(\"CHR  BP   SNP P\\n1  100  rsA 1e-10\\nX  250  rsB NA\\n\")\n";
    assert_eq!(text(&format!("{spaced}s[0].snp")), "rsA");
    assert_eq!(text(&format!("{spaced}type(s[0].pos)")), "Int");
    assert!(close(number(&format!("{spaced}s[0].pval")), 1e-10, 1e-20));
    assert_eq!(text(&format!("{spaced}str(s[1].pval == nil)")), "true");
    let comma = "let s = parse_sumstats(\"CHR,BP,SNP,P\\n1,100,rsA,0.5\\n\")\n";
    assert_eq!(number(&format!("{comma}s[0].pos")), 100.0);
    assert!(run("parse_sumstats(\"foo bar\\n1 2\\n\")")
        .unwrap_err()
        .contains("column"));
}

#[test]
fn manhattan_data_keeps_chromosome_names_and_separates_contigs() {
    let code = "let m = manhattan_data(parse_sumstats(\"CHR BP SNP P\\nX 100 rsA 0.5\\nGL000192.1 50 rsB 0.5\\nKI270728.1 60 rsC 0.5\\n1 10 rsD 0.5\\n\"))\n";
    assert_eq!(
        text(&format!("{code}join(col(m, \"chrom\"), \",\")")),
        "1,X,GL000192.1,KI270728.1"
    );
    // Two different contigs do not sit on top of each other.
    assert!(number(&format!("{code}m[3].cumulative_pos - m[2].cumulative_pos")) > 1000.0);
}

#[test]
fn lambda_gc_of_the_median_p_value_is_exactly_one() {
    assert!(close(number("lambda_gc([0.5, 0.5, 0.5])"), 1.0, 1e-13));
    // R: qnorm(0.975), qnorm(0.001)
    assert!(close(number("qnorm(0.975)"), 1.959963984540054, 1e-13));
    assert!(close(number("qnorm(0.001)"), -3.090232306167813, 1e-12));
}

#[test]
fn motif_functions_refuse_what_they_cannot_answer() {
    assert!(number("motif_enrichment([\"AAAA\"], [\"CCCC\"], \"GG\").odds_ratio").is_nan());
    assert!(run("pwm_from_seqs([\"ATCG\", \"AT\", \"ATCGGG\"])")
        .unwrap_err()
        .contains("length"));
    // A matrix from pwm_from_seqs can be scanned with.
    assert!(number("nrow(pwm_scan(\"GGATCG\", pwm_from_seqs([\"ATCG\", \"ATCG\"]), 0.8))") >= 1.0);
}

#[test]
fn gc_bias_reports_whole_windows_only() {
    assert_eq!(number("nrow(gc_bias(\"AAAAAAAAAAGC\", 10))"), 1.0);
    assert_eq!(number("gc_bias(\"AAAAAAAAAAGCGCGCGCGC\", 10)[2].end"), 20.0);
    assert_eq!(number("nrow(gc_bias(\"ACGT\", 10))"), 1.0);
}

#[test]
fn variant_tables_keep_missing_frequencies_missing() {
    assert_eq!(
        text("str(allele_freq(table({info: [\"DP=5\", \"AF=0.25\"]}), \"AF\")[0] == nil)"),
        "true"
    );
    assert!(close(
        number("allele_freq(table({info: [\"DP=5\", \"AF=0.25\"]}), \"AF\")[1]"),
        0.25,
        1e-12
    ));
    // G>A,T is one transition and one transversion.
    let t = "let v = table({ref_: [\"G\", \"A\"], alt: [\"A,T\", \"G\"]})\n";
    assert!(close(number(&format!("{t}titv_ratio(v)")), 2.0, 1e-12));
    assert!(number("titv_ratio(table({ref_: [\"G\"], alt: [\"A\"]}))").is_infinite());
    // The table form of variant_summary is reachable.
    assert!(run(&format!("{t}variant_summary(v)")).is_ok());
}

#[test]
fn insulation_score_covers_every_bin_whose_window_fits() {
    let m = "let m = table({b0: [0.0, 4.0, 0.0, 0.0], b1: [4.0, 0.0, 2.0, 0.0], b2: [0.0, 2.0, 0.0, 8.0], b3: [0.0, 0.0, 8.0, 0.0]})\nlet s = insulation_score(m, 1)\n";
    // Bins 1, 2, 3 have a 1-bin diamond: contacts 4, 2 and 8, mean 14/3.
    assert_eq!(text(&format!("{m}str(s[0] == nil)")), "true");
    assert!(close(
        number(&format!("{m}s[1]")),
        (4.0f64 / (14.0 / 3.0)).log2(),
        1e-12
    ));
    assert!(close(
        number(&format!("{m}s[2]")),
        (2.0f64 / (14.0 / 3.0)).log2(),
        1e-12
    ));
    assert!(close(
        number(&format!("{m}s[3]")),
        (8.0f64 / (14.0 / 3.0)).log2(),
        1e-12
    ));
}

#[test]
fn tss_enrichment_keeps_centre_and_flanks_apart_in_a_short_profile() {
    assert!(close(
        number("tss_enrichment([1, 1, 5, 9, 5, 1, 1], 3)"),
        9.0,
        1e-12
    ));
}

// ── Deconvolution labels and undefined statistics ────────────────────

const MIX: &str = "let reference = table({Bcell: [10.0, 0.0, 5.0], Tcell: [0.0, 8.0, 5.0], gene: [\"g1\", \"g2\", \"g3\"]})\nlet bulk = table({gene: [\"g1\", \"g2\", \"g3\"], s1: [2.5, 6.0, 5.0], s2: [10.0, 0.0, 5.0]})\nlet f = deconvolve(bulk, reference)\n";

#[test]
fn deconvolve_names_its_rows_and_ignores_the_gene_column() {
    assert_eq!(
        text(&format!("{MIX}join(colnames(f), \",\")")),
        "cell_type,s1,s2"
    );
    assert_eq!(
        text(&format!("{MIX}f[0].cell_type + f[1].cell_type")),
        "BcellTcell"
    );
    assert!(close(number(&format!("{MIX}f[0].s1")), 0.25, 1e-8));
    assert!(close(number(&format!("{MIX}f[1].s1")), 0.75, 1e-8));
    assert!(close(number(&format!("{MIX}f[0].s2")), 1.0, 1e-8));
    // The fractions table feeds estimate_purity directly.
    assert!(close(
        number(&format!("{MIX}estimate_purity(f, \"Tcell\")[0]")),
        0.75,
        1e-8
    ));
    let holed = "deconvolve(table({s1: [2.5, nil, 5.0]}), table({A: [10.0, 0.0, 5.0], B: [0.0, 8.0, 5.0]}))";
    assert!(run(holed).unwrap_err().contains("missing"));
}

#[test]
fn cell_type_correlation_carries_the_cell_type_names() {
    let code = "let c = cell_type_correlation(table({cell_type: [\"B\", \"T\"], s1: [0.2, 0.8], s2: [0.5, 0.5], s3: [0.9, 0.1]}))\n";
    assert_eq!(
        text(&format!("{code}join(colnames(c), \",\")")),
        "cell_type,B,T"
    );
    assert!(close(number(&format!("{code}c[0].T")), -1.0, 1e-12));
}

#[test]
fn a_statistic_that_is_undefined_is_not_reported_as_zero() {
    assert!(number("pearson_correlation([1.0, 1.0, 1.0], [2.0, 4.0, 7.0])").is_nan());
    let flat = "let adj = table({cell: [0, 1, 2], neighbor: [1, 2, 0]})\nspatial_moransi([3.0, 3.0, 3.0], adj)";
    assert!(number(flat).is_nan());
}

#[test]
fn lr_score_refuses_a_gene_index_outside_the_matrix() {
    let code = "lr_score([[1.0, 2.0], [3.0, 4.0]], [\"a\", \"b\"], [[0, 7]])";
    assert!(run(code).unwrap_err().contains("7"));
}

/// R writes a plain number as 3.0, also inside a vector.
#[test]
fn lists_of_whole_numbers_may_hold_decimals_without_a_fraction() {
    let distance = "reversal_distance([1.0, 2.0, 3.0, 4.0], [4.0, 3.0, 2.0, 1.0])\n";
    assert_eq!(number(distance), 1.0);
    let fields = "join(cut(\"a,b,c\", \",\", [0.0, 2.0])[0], \" \")\n";
    assert_eq!(text(fields), "a c");
}

/// A share of 1 or 0 arrives whole from JavaScript, and from anyone who
/// writes 1 for 1.0. It scored nothing.
#[test]
fn pwm_scan_counts_whole_shares_and_refuses_what_is_not_one() {
    let scan = |seq: &str, one: &str, none: &str| {
        let position = |base: &str| {
            let share = |b: &str| format!("{b}: {}", if b == base { one } else { none });
            format!(
                "{{{}, {}, {}, {}}}",
                share("A"),
                share("C"),
                share("G"),
                share("T")
            )
        };
        let profile = format!("[{}, {}]", position("T"), position("A"));
        number(&format!("pwm_scan({seq}, {profile}, 0.0)[0].score\n"))
    };
    assert_eq!(scan("\"TA\"", "1.0", "0.0"), 4.0);
    assert_eq!(scan("\"TA\"", "1", "0"), 4.0);
    assert_eq!(scan("rna\"UA\"", "1", "0"), 4.0);
    assert_eq!(
        number("len(pwm_scan(\"GTA\", [[0, 0, 0, 1], [1, 0, 0, 0]], 3))\n"),
        1.0
    );
    assert_eq!(
        text("try { str(pwm_scan(\"TA\", [{A: 1, C: 0, G: 0}], 0)) } catch e { \"refused\" }\n"),
        "refused"
    );
    for wrong in ["float(\"nan\")", "-0.5", "nil"] {
        let code = format!(
            "try {{ str(pwm_scan(\"TA\", [{{A: {wrong}, C: 0, G: 0, T: 1}}], 0)) }} catch e {{ \"refused\" }}\n"
        );
        assert_eq!(text(&code), "refused", "{wrong}");
    }
}

/// R writes 1 as 1.0. A 2 counted as an event in data where it is the only event.
#[test]
fn survival_functions_agree_on_what_an_event_is() {
    for call in [
        "kaplan_meier([1, 2, 3], EVENTS).survival[1]",
        "log_rank_test([1, 2, 3], EVENTS, [2, 3, 4], [1, 1, 1]).p_value",
        "cox_ph([1, 2, 3, 4, 5], concat(EVENTS, [1, 1]), [1, 0, 0, 1, 1]).hazard_ratios[0]",
    ] {
        let with = |events: &str| number(&format!("{}\n", call.replace("EVENTS", events)));
        assert_eq!(with("[1.0, 0.0, 1.0]"), with("[1, 0, 1]"), "{call}");
        assert_eq!(with("[true, false, true]"), with("[1, 0, 1]"), "{call}");
        for wrong in ["[1, 2, 1]", "[1, 0.5, 1]"] {
            let code = format!(
                "try {{ str({}) }} catch e {{ \"refused\" }}\n",
                call.replace("EVENTS", wrong)
            );
            assert_eq!(text(&code), "refused", "{call} {wrong}");
        }
    }
}

/// The curve of a table is a drawing, and it reads the same events.
#[test]
fn the_survival_plot_takes_the_same_events() {
    let plot = |events: &str| {
        text(&format!(
            "try {{ kaplan_meier(table({{time: [1, 2, 3], event: {events}}})) }} catch e {{ \"refused\" }}\n"
        ))
    };
    let drawn = plot("[1, 0, 1]");
    assert!(drawn.contains("<svg"), "{drawn}");
    for same in [
        "[true, false, true]",
        "[1.0, 0.0, 1.0]",
        "[\"1\", \"0\", \"1\"]",
    ] {
        assert_eq!(plot(same), drawn, "{same}");
    }
    for wrong in [
        "[1, 2, 1]",
        "[1, 0.5, 1]",
        "[1, nil, 1]",
        "[\"1\", \"dead\", \"1\"]",
    ] {
        assert_eq!(plot(wrong), "refused", "{wrong}");
    }
}

#[test]
fn a_region_that_starts_after_its_end_is_an_error() {
    let file = std::env::temp_dir().join(format!("bl_backwards_{}.sam", std::process::id()));
    std::fs::write(
        &file,
        "@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:chr1\tLN:5000\n\
         r1\t0\tchr1\t1490\t60\t50M\t*\t0\t0\t*\t*\n",
    )
    .unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    let read = |region: &str| {
        text(&format!(
            "try {{ str(len(read_sam(\"{path}\", \"{region}\"))) }} catch e {{ \"refused\" }}\n"
        ))
    };
    assert_eq!(read("chr1:1500-1520"), "1");
    assert_eq!(read("chr1:1520-1500"), "refused");
    std::fs::remove_file(&file).unwrap();
}

/// The variables of a function made in parallel or lazy work are in a copy.
/// Its `x` was the one outside, and without one outside the search for it
/// never ended.
#[test]
fn a_function_made_in_parallel_or_lazy_work_is_not_its_result() {
    for work in [
        "par_map([1, 2], |x| |y| x + y)",
        "par_map([1, 2], |x| {add: [|y| x + y]})",
        "[1, 2] |> map(make)",
        "to_stream([1, 2]) |> map(|x| |y| x + y) |> collect()",
        "gen() |> collect()",
        "await_all([later(1), later(2)])",
    ] {
        let code = format!(
            "let x = 5\n\
             @parallel(workers: 2)\nfn make(x) {{ |y| x + y }}\n\
             fn* gen() {{ let x = 1\n yield |y| x + y }}\n\
             async fn later(x) {{ |y| x + y }}\n\
             {work}\n"
        );
        let error = run(&code).expect_err(work);
        assert!(error.contains("stay behind"), "{work}: {error}");
    }
    // Inside the work, and from outside it, functions are as everywhere.
    assert_eq!(
        text("let add = |y| y + 1\nstr(par_map([1, 2], |x| ([x, 10] |> map(|y| x + y))))\n"),
        "[[2, 11], [4, 12]]"
    );
    assert_eq!(
        number("let add = |y| y + 1\npar_map([1, 2], |x| add)[1](3)\n"),
        4.0
    );
}

/// Four workers gave 1, 1, 1, 1, 2, 2, 2, 2, and other numbers the next time.
#[test]
fn each_item_of_parallel_work_starts_with_the_same_variables() {
    for workers in [1, 4] {
        let code = format!(
            "let n = 0\nlet seen = [0]\n\
             @parallel(workers: {workers})\n\
             fn next(x) {{ n = n + x\n seen[0] = seen[0] + 1\n [n, seen[0]] }}\n\
             str([1, 2, 3, 4, 5] |> map(next)) + str([n, seen])\n"
        );
        assert_eq!(
            text(&code),
            "[[1, 1], [2, 1], [3, 1], [4, 1], [5, 1]][0, [0]]",
            "{workers} workers"
        );
    }
    assert_eq!(
        text("let n = 0\nstr(par_map([1, 2, 3], |x| { n = n + x\n n }))\n"),
        "[1, 2, 3]"
    );
}

/// What `@memoize` and `@once` keep is shared by all threads. A function kept
/// by one of them ended the process: "index out of bounds". The same held for
/// a future awaited there, and for a stream made there.
#[test]
fn a_function_kept_by_a_thread_is_worked_out_again_elsewhere() {
    for kept in ["@memoize", "@once"] {
        for list in ["[10]", "range(1, 40)"] {
            let code = format!(
                "let x = 1000\n{kept}\nfn make(x) {{ |y| x + y }}\n\
                 @parallel(workers: 3)\nfn prepare(x) {{ let f = make(10)\n f(x) }}\n\
                 let there = {list} |> map(prepare)\n\
                 str(there[0] - {list}[0]) + \" \" + str(make(10)(1)) + \" \" + str(make(10)(2))\n"
            );
            assert_eq!(text(&code), "10 11 12", "{kept} {list}");
        }
    }
    // Kept here, used there, and the other way round.
    assert_eq!(
        text(
            "@memoize\nfn make(x) { |y| x + y }\nlet one = make(1)\n\
             str(par_map([1, 2, 3], |i| make(i)(10))) + str([make(1)(0), make(2)(0), make(3)(0)])\n"
        ),
        "[11, 12, 13][1, 2, 3]"
    );
    // A future is worked out by whoever awaits it first.
    assert_eq!(
        text(
            "async fn later(x) { |y| x + y }\nlet f = later(10)\n\
             str(par_map([1, 2], |i| (await f)(i))) + str((await f)(3))\n"
        ),
        "[11, 12]13"
    );
    // A stream made there hands on a function from there. It can be seen only
    // when it is called.
    let stream = run(
        "let s = par_map([1, 2], |x| { let g = |y| x + y\n to_stream([g]) })\n\
         let f = s[0] |> collect()\nf[0](1)\n",
    );
    assert!(stream.unwrap_err().contains("stay behind"));
}

/// What a plain result costs to keep has not changed.
#[test]
fn memoize_keeps_plain_results_across_threads() {
    assert_eq!(
        text(
            "let calls = [0]\n@memoize\nfn slow(x) { calls[0] = calls[0] + 1\n x * x }\n\
             slow(3)\nslow(3)\nstr(par_map([3, 3, 4], slow)) + str(calls)\n"
        ),
        "[9, 9, 16][1]"
    );
}

#[test]
fn the_mode_is_a_number_of_the_list() {
    // It rounded first: the mode of 1.5, 2.5 and 2.5 was 3.
    assert_eq!(number("mode([1.5, 2.5, 2.5])"), 2.5);
    assert_eq!(number("mode([0.1, 0.2, 0.3, 0.3])"), 0.3);
    assert_eq!(number("mode([3, 1, 1, 3, 2])"), 1.0);
}

#[test]
fn tied_values_are_quantile_normalized_as_in_limma() {
    // limma 3.68, normalizeQuantiles(m, ties = TRUE)
    let table = "quantile_norm([[5, 4, 3], [2, 1, 4], [3, 4, 6], [4, 2, 8], [0, 0, 0], [0, 0, 1], [0, 0, 1.5]])";
    for (row, column, expected) in [
        (0, 0, 17.0 / 3.0),
        (0, 1, 31.0 / 6.0),
        (2, 1, 31.0 / 6.0),
        (4, 0, 1.0 / 3.0),
        (6, 2, 0.5),
    ] {
        assert!(
            close(
                number(&format!("{table}[{row}][{column}]")),
                expected,
                1e-12
            ),
            "{row}, {column}"
        );
    }
}

#[test]
fn normalize_counts_takes_each_row_as_a_sample() {
    let value = |method: &str, at: &str| {
        number(&format!(
            "normalize_counts([[10, 30, 60], [5, 5, 0]], \"{method}\", {{lengths: [1000, 2000, 500]}}){at}"
        ))
    };
    // The second sample: 5 per kilobase and 2.5, of 7.5 together.
    assert!(close(value("tpm", "[1][0]"), 2e6 / 3.0, 1e-6));
    assert!(close(value("rpkm", "[1][1]"), 250_000.0, 1e-6));
    assert!(close(value("cpm", "[0][2]"), 600_000.0, 1e-6));
    assert!(close(value("total", "[0][0]"), 1000.0, 1e-9));
    assert!(close(value("log1p", "[1][0]"), 6f64.ln(), 1e-12));
    // Targets: the means of 10 and 0, 30 and 5, 60 and 5.
    assert!(close(value("quantile", "[0][2]"), 32.5, 1e-12));
    assert!(close(value("quantile", "[1][0]"), 25.0, 1e-12));
    assert!(close(
        value("zscore", "[0][0]"),
        -0.927_172_649_945_534_7,
        1e-12
    ));
    // One sample.
    assert_eq!(number("normalize_counts([1, 3], \"cpm\")[1]"), 750_000.0);
    // Genes in the rows, as many tables have them, do not fit the lengths.
    for method in ["tpm", "rpkm"] {
        let wrong = format!(
            "normalize_counts([[1, 2], [3, 4], [5, 6]], \"{method}\", {{lengths: [1, 2, 3]}})"
        );
        assert!(run(&wrong).unwrap_err().contains("each row is a sample"));
        assert!(run(&format!("normalize_counts([[1, 2]], \"{method}\")")).is_err());
    }
}

#[test]
fn ld_decay_measures_linkage_from_genotypes() {
    let decay = |variants: &str, at: &str| number(&format!("ld_decay([{variants}], 100){at}"));
    let near =
        "{pos: 10, genotypes: [0, 1, 2, 1, 0, 2]}, {pos: 15, genotypes: [0, 1, 2, 0, nil, 2]}";
    // numpy: corrcoef([0, 1, 2, 1, 2], [0, 1, 2, 0, 2])[0, 1] ** 2
    assert!(close(
        decay(near, "[0].r2_mean"),
        0.803_571_428_571_428_6,
        1e-12
    ));
    let fixed = format!("{near}, {{pos: 60, genotypes: [1, 1, 1, 1, 1, 1]}}");
    assert_eq!(decay(&fixed, "[5].n_pairs"), 0.0);
    // Haplotypes give what ld_r2() gives.
    let haplotypes = "{pos: 1, genotypes: [0, 1, 1, 0, 0, 1, 1, 0, 1, 0]}, {pos: 2, genotypes: [0, 1, 1, 0, 0, 0, 1, 0, 1, 1]}";
    assert!(close(decay(haplotypes, "[0].r2_mean"), 0.36, 1e-12));
    assert!(close(
        decay("{pos: 1, freq: 0.5}, {pos: 2, freq: 0.5}", "[0].r2_mean"),
        1.0,
        1e-12
    ));
    for wrong in [
        "{pos: 1}",
        "{pos: 1, genotypes: [0, 3]}",
        "{pos: 1, genotypes: [0, 1]}, {pos: 2, genotypes: [0]}",
        "{pos: 1, genotypes: [0, 1]}, {pos: 2, freq: 0.5}",
    ] {
        assert!(run(&format!("ld_decay([{wrong}])")).is_err(), "{wrong}");
    }
}

// R: nnls::nnls(A, b)$x / sum, as above (scipy.optimize.nnls agrees). The
// gene names are not a fourth cell type with a coefficient of 0.
#[test]
fn nnls_skips_a_column_of_gene_names() {
    let code = "let a = table({gene: [\"g1\", \"g2\", \"g3\", \"g4\", \"g5\"], A: [10.0, 0.0, 5.0, 2.0, 7.0], B: [0.0, 8.0, 5.0, 3.0, 1.0], C: [4.0, 4.0, 6.0, 2.0, 5.0]})\nlet x = nnls([3.1, 5.9, 4.2, 2.6, 1.0], a)\n";
    assert_eq!(number(&format!("{code}len(x)")), 3.0);
    for (i, want) in [0.23338005743, 0.76661994257, 0.0].iter().enumerate() {
        let got = number(&format!("{code}x[{i}]"));
        assert!(close(got, *want, 1e-8), "fraction {i}: {got} vs {want}");
    }
}

// The running sum of Subramanian et al. (2005) with p = 0: +1/N_H per hit,
// -1/(N - N_H) per miss, N_H counting only set genes in the ranking.
// Worked by hand: N = 20, N_H = 4 (g2 g3 g7 g11; "absent" is not ranked),
// steps +0.25 and -0.0625, peak after g11 at 0.5625. The second set sits at
// the bottom: the sum falls to -0.75 just before g18.
#[test]
fn gsea_score_is_the_normalised_running_sum() {
    let ranked = "let r = range(1, 21) |> map(|i| \"g\" + str(i))\n";
    let first = number(&format!(
        "{ranked}gsea_score(r, [\"g2\", \"g3\", \"g7\", \"g11\", \"absent\"])"
    ));
    assert!(close(first, 0.5625, 1e-12), "{first}");
    let second = number(&format!(
        "{ranked}gsea_score(r, [\"g5\", \"g18\", \"g19\", \"g20\"])"
    ));
    assert!(close(second, -0.75, 1e-12), "{second}");
}

// What NCBI BLAST+ blastn (reward 2, penalty -3, gap 5 + 2 per base) reports
// as length and pident for these pairs, worked by hand: the whole query in
// the target is 26 columns at 100%; a target holding only the first 20 query
// bases is 20 at 100%; one mismatch in 30 is 30 at 96.667% (score 55 beats
// either half); one base missing from the target is 40 columns with one gap
// at 97.5% (score 78 - 7 = 71).
#[test]
fn blast_reports_the_alignment_length_and_identity() {
    let hit = |query: &str, target: &str, field: &str| {
        number(&format!(
            "blast(\"{query}\", [{{id: \"t\", sequence: \"{target}\"}}])[0].{field}"
        ))
    };
    let q26 = "ACGTACGTTAGCTAGCTAGGATCCAT";
    assert_eq!(
        hit(q26, "ACGTACGTTAGCTAGCTAGGATCCATGGGG", "alignment_length"),
        26.0
    );
    assert_eq!(
        hit(q26, "ACGTACGTTAGCTAGCTAGGATCCATGGGG", "identity"),
        100.0
    );
    assert_eq!(
        hit(q26, "TTTTACGTACGTTAGCTAGCTAGG", "alignment_length"),
        20.0
    );
    let q30 = "GCTAAAGACAATTACATAACATACACGTCA";
    let one_mismatch = "GGGGGCTAAAGACAATTACCTAACATACACGTCATTTT";
    assert_eq!(hit(q30, one_mismatch, "alignment_length"), 30.0);
    assert!(close(
        hit(q30, one_mismatch, "identity"),
        2900.0 / 30.0,
        1e-9
    ));
    let q40 = "GCTAAAGACAATTACATAACATACACGTCAGCACGAAACT";
    let one_gap = "CCCCGCTAAAGACAATTACATAACTACACGTCAGCACGAAACTCCCC";
    assert_eq!(hit(q40, one_gap, "alignment_length"), 40.0);
    assert!(close(hit(q40, one_gap, "identity"), 97.5, 1e-9));
    // A plain sequence is named by its place in the list.
    assert_eq!(
        text(&format!("blast(\"{q26}\", [\"TTTT\", \"{q26}\"])[0].id")),
        "1"
    );
}
