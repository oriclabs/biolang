//! What a review of the 1.9.0 analysis builtins found: results that were
//! wrong without a word, and input that stopped the process.

use bl_core::value::Value;
use bl_runtime::interrupt::set_interrupt_flag;

fn run(code: &str) -> Result<Value, bl_core::error::BioLangError> {
    let tokens = bl_lexer::Lexer::new(code).tokenize()?;
    let parsed = bl_parser::Parser::new(tokens).parse()?;
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    bl_runtime::Interpreter::new().run(&parsed.program)
}

fn fails(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("{code} gave {value}"),
        Err(e) => e.into_info().message,
    }
}

fn says(code: &str, what: &[&str]) {
    let message = fails(code);
    for what in what {
        assert!(message.contains(what), "{message}\nwithout {what}");
    }
}

fn text(code: &str) -> String {
    run(code)
        .unwrap_or_else(|e| panic!("{code}: {}", e.message))
        .to_string()
}

fn numbers(code: &str) -> Vec<f64> {
    let Value::List(items) = run(code).unwrap_or_else(|e| panic!("{code}: {}", e.message)) else {
        panic!("{code} is not a list")
    };
    let number = |v: &Value| match v {
        Value::Float(x) => *x,
        Value::Int(i) => *i as f64,
        Value::Nil => f64::NAN,
        other => panic!("{other} is not a number"),
    };
    items.iter().map(number).collect()
}

/// Three groups of three samples, with another factor and a covariate.
const DATA: &str = r#"
let s = table({sample: ["s1","s2","s3","s4","s5","s6","s7","s8","s9"], g: ["A","A","A","B","B","B","C","C","C"],
    t: ["x","y","x","y","x","y","x","y","y"], z: [1.0, 2, 3, 4, 5, 7, 2, 5, 1]})
let c = table(range(1, 41) |> map(|i| {gene: f"g{i}", s1: 50*i, s2: 45*i + 3, s3: 60*i + 1, s4: 52*i, s5: 47*i + 9,
    s6: 55*i + 2, s7: 90*i, s8: 30*i + 5, s9: 49*i + i % 7}))
let names = ["s1","s2","s3","s4","s5","s6","s7","s8","s9"]
let lg = table(range(1, 41) |> map(|i| {gene: f"g{i}", s1: sin(i), s2: cos(i), s3: sin(i + 2), s4: cos(3*i) + i, s5: sin(5*i) + i,
    s6: cos(i + 1) + i, s7: sin(2*i), s8: cos(4*i), s9: sin(i + 9)}))
"#;

fn same(a: &[f64], b: &[f64], what: &str) {
    assert!(!a.is_empty() && a.len() == b.len(), "{what}");
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x - y).abs() < 2e-5 * (1.0 + x.abs()),
            "{what}: {x} and {y}"
        );
    }
}

#[test]
fn designs_with_and_without_an_intercept_test_the_same() {
    for (with, without) in [
        ("~ g", "~ 0 + g"),
        ("~ g + z", "~ 0 + g + z"),
        ("~ t + g", "~ 0 + g + t"),
        ("~ g * t", "~ 0 + g * t"),
        ("~ g * z", "~ 0 + g * z"),
    ] {
        for (fit, test, data, columns) in [
            ("nb_fit", "nb_test", "c", ["log2fc", "se", "pvalue"]),
            (
                "gene_lm_fit",
                "gene_lm_test",
                "lg",
                ["log2fc", "stat", "pvalue"],
            ),
        ] {
            for level in ["A", "B", "C"] {
                for versus in ["A", "B", "C"] {
                    if level == versus {
                        continue;
                    }
                    let of = |formula: &str, versus: &str, column: &str| {
                        numbers(&format!(
                            "{DATA}{test}({fit}({data}, model_matrix(s, \"{formula}\", {{rows: \"sample\"}})), {{factor: \"g\", level: \"{level}\"{versus}}}).results.{column}"
                        ))
                    };
                    let named = format!(", versus: \"{versus}\"");
                    for column in columns {
                        let what = format!("{test} {with} {level} {versus} {column}");
                        let expected = of(with, &named, column);
                        same(&expected, &of(without, &named, column), &what);
                        // The reference need not be named.
                        if versus == "A" {
                            same(&expected, &of(with, "", column), &what);
                            same(&expected, &of(without, "", column), &what);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_contrast_says_what_it_holds_for_or_why_there_is_none() {
    let test = |formula: &str, contrast: &str| {
        format!("{DATA}nb_test(nb_fit(c, model_matrix(s, \"{formula}\", {{rows: \"sample\"}})), {contrast}).contrast")
    };
    let level = "{factor: \"g\", level: \"C\"}";
    assert_eq!(text(&test("~ 0 + g", level)), "g: C versus A");
    assert_eq!(
        text(&test("~ 0 + g * t", level)),
        "g: C versus A, where t is x"
    );
    assert_eq!(text(&test("~ g * z", level)), "g: C versus A, where z is 0");
    says(
        &test("~ 0 + g", "{factor: \"g\", level: \"A\"}"),
        &["the others are compared with"],
    );
    says(
        &test("~ 0 + g:t", level),
        &["no coefficient for 'C'", "gC:tx"],
    );
    // A design that has lost its categories does not know the reference.
    let plain = "let m = model_matrix(s, \"~ 0 + g\", {rows: \"sample\"})\nlet f = nb_fit(c, matrix([[1,0,0],[1,0,0],[1,0,0],[0,1,0],[0,1,0],[0,1,0],[0,0,1],[0,0,1],[0,0,1]]))\n";
    assert_eq!(
        text(&format!(
            "{DATA}{plain}nb_test(f, [-1, 0, 1]).weights |> keys() |> len()"
        )),
        "2"
    );
}

#[test]
fn a_mean_is_not_shrunk() {
    let shrink = |what: &str| {
        format!("{DATA}nb_shrink(nb_fit(c, model_matrix(s, \"~ 0 + g\", {{rows: \"sample\"}})), {what})")
    };
    says(&shrink("\"gC\""), &["mean of a group", "intercept"]);
    says(
        &shrink("{factor: \"g\", level: \"C\"}"),
        &["one coefficient", "intercept"],
    );
}

#[test]
fn an_anova_of_one_value_has_no_p_value() {
    let of = |groups: &str| {
        let out = numbers(&format!(
            "let a = anova({groups})\n[a.f_statistic, a.p_value]"
        ));
        (out[0], out[1])
    };
    for groups in [
        "[[0,0,0],[0,0,0],[0,0,0]]",
        "[[0.1,0.1,0.1],[0.1,0.1,0.1]]",
        "[[1],[1]]",
    ] {
        if run(&format!("anova({groups})")).is_ok() {
            let (f, p) = of(groups);
            assert!(f.is_nan() && p.is_nan(), "{groups}: {f} {p}");
        }
    }
    assert_eq!(of("[[0.1,0.1,0.1],[0.3,0.3,0.3]]"), (f64::INFINITY, 0.0));
}

#[test]
fn a_set_that_was_not_tested_does_not_count() {
    let ranked = |score: &str| {
        format!("let r = table({{gene: range(1, 61) |> map(|i| f\"g{{i}}\"), score: range(1, 61) |> map(|i| {score})}})\nlet sets = {{x: range(1, 21) |> map(|i| f\"g{{i}}\"), y: range(5, 41) |> map(|i| f\"g{{i}}\"), zero: [\"g30\"]}}\n")
    };
    // Of these sets one has only genes with a score of 0.
    let code = ranked("30.0 - i");
    let get = |sets: &str, column: &str| {
        numbers(&format!("{code}let out = gsea_multilevel(r, {sets}, {{min_size: 1}}).results |> arrange(\"term\")\nout.{column}"))
    };
    let (p, q) = (get("sets", "p_value"), get("sets", "fdr"));
    assert_eq!(p.iter().filter(|p| p.is_nan()).count(), 1, "{p:?}");
    let mut tested: Vec<(f64, f64)> = p.iter().copied().zip(q.iter().copied()).collect();
    for (p, q) in &tested {
        assert_eq!(p.is_nan(), q.is_nan());
    }
    tested.retain(|(p, _)| !p.is_nan());
    tested.sort_by(|a, b| a.0.total_cmp(&b.0));
    let last = tested[tested.len() - 1];
    assert!((last.0 - last.1).abs() < 1e-12);
    assert!((tested[0].1 - (2.0 * tested[0].0).min(last.1)).abs() < 1e-12);
}

#[test]
fn numbers_too_large_to_hold_are_refused() {
    let gsea = |options: &str| {
        format!("gsea_multilevel(table({{gene: [\"a\",\"b\",\"c\"], score: [1.0, 0.5, -2]}}), {{s: [\"a\"]}}, {{min_size: 1, {options}}})")
    };
    says(&gsea("permutations: 1e14"), &["permutations", "1000000"]);
    says(
        &gsea("sample_size: 100000000000000"),
        &["sample_size", "100000000000000"],
    );
}

#[test]
fn fits_stop_when_asked() {
    let code = format!("{DATA}let big = table(range(1, 3000) |> map(|i| {{gene: i, s1: 50*i, s2: 45*i + 3, s3: 60*i + 1, s4: 52*i, s5: 47*i + 9, s6: 55*i + 2, s7: 90*i, s8: 30*i + 5, s9: 49*i}}))\nwhile true {{ nb_fit(big, model_matrix(s, \"~ g + z\", {{rows: \"sample\"}}), {{gene_col: \"gene\"}}) }}");
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    set_interrupt_flag(Some(flag.clone()));
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let result = run(&code);
    stopper.join().unwrap();
    set_interrupt_flag(None);
    assert_eq!(
        result.unwrap_err().kind,
        bl_core::error::ErrorKind::Interrupted
    );
}

#[test]
fn a_column_of_numeric_identifiers_is_not_a_sample() {
    let table = |name: &str| {
        format!("let k = table([{{{name}: 101, s1: 4, s2: 5, s3: 9}}, {{{name}: 202, s1: 40, s2: 50, s3: 70}}])\nlet one = matrix([[1],[1],[1]])\n")
    };
    for name in ["entrez", "gene_id", "EntrezGeneID", "id"] {
        for call in [
            "nb_fit(k, one)",
            "vst(k)",
            "tmm_factors(k)",
            "gene_lm_fit(k, one)",
        ] {
            says(&format!("{}{call}", table(name)), &[name, "gene_col"]);
        }
    }
    let of = |call: &str| text(&format!("{}{call}", table("entrez")));
    assert_eq!(
        of("tmm_factors(k, {gene_col: \"entrez\"}).samples"),
        "[s1, s2, s3]"
    );
    assert_eq!(
        of("gene_lm_fit(k, one, {gene_col: \"entrez\"}).genes.gene"),
        "[101, 202]"
    );
    assert_eq!(
        of("nb_fit(k, one, {gene_col: \"entrez\", trend: \"mean\"}).genes.gene"),
        "[101, 202]"
    );
    says(
        &format!("{}tmm_factors(k, {{gene_col: \"nope\"}})", table("entrez")),
        &["nope"],
    );
    // A sample may end in "id" without being one.
    run(&format!("{}tmm_factors(k)", table("covid"))).unwrap();
}

#[test]
fn identifiers_written_as_decimals_are_not_a_sample_either() {
    let table = |ids: &str| {
        format!("let counts = table({{gene_id: [{ids}], s1: [4.0, 40.0, 10.0], s2: [5.0, 50.0, 12.0], s3: [9.0, 70.0, 25.0]}})\n")
    };
    for ids in [
        "101.0, 202.0, 303.0",
        "101, 202.0, 303",
        "101.0, 202, 303.0",
    ] {
        let counts = table(ids);
        for call in [
            "tmm_factors(counts)",
            "vst(counts)",
            "gene_lm_fit(counts, [[1.0], [1.0], [1.0]])",
        ] {
            says(
                &format!("{counts}{call}"),
                &["gene_id", "looks like identifiers", "gene_col"],
            );
        }
        // Named as the genes, they give what names in text give.
        assert_eq!(
            text(&format!(
                "{counts}tmm_factors(counts, {{gene_col: \"gene_id\"}})"
            )),
            text(&format!(
                "{}tmm_factors(counts)",
                table("\"a\", \"b\", \"c\"")
            )),
        );
    }
    // Only names of identifiers are refused: counts may be decimals as well.
    let plain =
        "table({gene: [\"a\", \"b\", \"c\"], s1: [4.0, 40.0, 10.0], s2: [5.0, 50.0, 12.0]})";
    run(&format!("tmm_factors({plain})")).unwrap();
}

#[test]
fn duplicate_sample_names_are_an_error() {
    let code = |names: &str| {
        format!("let k = table([{{gene: \"a\", s1: 4, s2: 5, s3: 9}}, {{gene: \"b\", s1: 40, s2: 50, s3: 70}}])\nlet s = table({{sample: {names}, g: [\"x\", \"y\", \"y\"]}})\nnb_fit(k, model_matrix(s, \"~ g\", {{rows: \"sample\"}}))")
    };
    says(
        &code("[\"s1\", \"s2\", \"s2\"]"),
        &["'s2'", "more than once"],
    );
}

#[test]
fn a_fit_of_poisson_counts_has_no_trend_for_another_reason() {
    let code = "let k = table([{gene: \"a\", s1: 50, s2: 50, s3: 50}, {gene: \"b\", s1: 40, s2: 40, s3: 40}])\nlet one = matrix([[1],[1],[1]])\n";
    let message = fails(&format!("{code}vst(nb_fit(k, one))"));
    assert!(!message.contains("were given"), "{message}");
    let given = fails(&format!(
        "{code}vst(nb_fit(k, one, {{dispersions: [0.1, 0.1]}}))"
    ));
    assert!(given.contains("were given"), "{given}");
}

#[test]
fn formulas_with_too_many_terms_are_refused_soon() {
    let started = std::time::Instant::now();
    let letters: Vec<String> = ('a'..='r').map(String::from).collect();
    let record: Vec<String> = letters.iter().map(|l| format!("{l}: 1.5")).collect();
    let product = format!(
        "lm(\"y ~ {}\", table([{{y: 1.0, {}}}]))",
        letters.join(" * "),
        record.join(", ")
    );
    says(&product, &["10000 terms"]);
    let names: Vec<String> = (0..20_000).map(|i| format!("v{i}")).collect();
    let wide = bl_core::value::Table::new(
        std::iter::once("y".to_string()).chain(names).collect(),
        (0..5)
            .map(|r| {
                (0..=20_000)
                    .map(|c| Value::Float(f64::from((r * c) % 7)))
                    .collect()
            })
            .collect(),
    );
    let mut interpreter = bl_runtime::Interpreter::new();
    interpreter
        .env_mut()
        .define("wide".into(), Value::Table(wide));
    let tokens = bl_lexer::Lexer::new("lm(\"y ~ .\", wide)")
        .tokenize()
        .unwrap();
    let program = bl_parser::Parser::new(tokens).parse().unwrap().program;
    let message = interpreter.run(&program).unwrap_err().into_info().message;
    assert!(message.contains("more observations"), "{message}");
    // Categories count: two columns of 60 stand for 3,600 coefficients.
    let many = "let t = table(range(0, 3600) |> map(|i| {y: i * 1.0, a: f\"a{i % 60}\", b: f\"b{int(i / 60)}\"}))\n";
    says(
        &format!("{many}lm(\"y ~ a * b\", t)"),
        &["more observations"],
    );
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    assert_eq!(
        text("model_matrix(table([{a: 1, b: 2, c: 3}, {a: 2, b: 5, c: 1}]), \"~ a * b + c - a:b + b:a\").col_names"),
        "[(Intercept), a, b, c, a:b]"
    );
}

#[test]
fn a_heatmap_may_have_short_rows_but_no_longer_ones() {
    for options in ["{}", "{cluster: true}", "{show_values: true}"] {
        let options = options
            .replace('}', ", format: \"svg\"}")
            .replace("{, ", "{");
        assert!(text(&format!("heatmap([[1,2,3],[4,5]], {options})")).contains("<svg"));
        says(
            &format!("heatmap([[4,5],[1,2,3]], {options})"),
            &["row 2", "3 values", "first row 2"],
        );
    }
}

#[test]
fn a_superposition_needs_finite_points() {
    says(
        "superpose([[0,0,0],[1,0,0],[0,float(\"nan\"),0]], [[0,0,0],[1,0,0],[0,1,0]])",
        &["point 3", "first", "finite"],
    );
}

#[test]
fn an_apostrophe_inside_a_name_is_a_letter() {
    let svg = text("phylo_tree(\"(O'Brien:1,B:2,'C ''d':3);\", {format: \"svg\"})");
    for tip in ["Brien", ">B<", "C "] {
        assert!(svg.contains(tip), "{tip} is not in {svg}");
    }
    says("phylo_tree(\"('O:1,B:2);\")", &["does not end"]);
    says("nw_parse(\"('O:1,B:2);\")", &["does not end"]);
    assert_eq!(
        text("nw_parse(\"(O'Brien:1,B:2,'C ''d':3);\").label"),
        "[, O'Brien, B, C 'd]"
    );
}

#[test]
fn x_and_y_are_drawn_before_umap_columns() {
    let svg = |record: &str| {
        text(&format!("umap_plot(table([{record}, {{x: 3, y: 1, UMAP1: 2, UMAP2: 5}}, {{x: 4, y: 8, UMAP1: 1, UMAP2: 1}}]), {{format: \"svg\"}})"))
    };
    let first = svg("{x: 1, y: 2, UMAP1: 9, UMAP2: 7}");
    assert_eq!(first, svg("{x: 1, y: 2, UMAP1: 4, UMAP2: 3}"));
    assert_ne!(first, svg("{x: 2, y: 2, UMAP1: 9, UMAP2: 7}"));
}

#[test]
fn other_blocks_do_not_break_the_trees_of_a_nexus_file() {
    let tree = "BEGIN TREES;\n  TRANSLATE 1 O'Brien, 2 'B, ''c', 3 D;\n  TREE one = [&R] ((1:1,2:2):1,3:3);\nEND;\n";
    for (before, after) in [
        ("", ""),
        ("BEGIN NOTES;\n  text x = the 5' end;\nEND;\n", ""),
        (
            "BEGIN NOTES;\n  text [x = don't;\nendblock;\n",
            "BEGIN PAUP; say 'no; end;\n",
        ),
        (
            "BEGIN TAXA;\n  DIMENSIONS NTAX=3;\n  TAXLABELS O'Brien B D;\nEND;\n",
            "",
        ),
    ] {
        let path = std::env::temp_dir().join(format!("bl-nexus-{}.nex", std::process::id()));
        std::fs::write(&path, format!("#NEXUS\n{before}{tree}{after}")).unwrap();
        let path = path.to_string_lossy().replace('\\', "/");
        assert_eq!(
            text(&format!(
                "tree_leaves(nw_parse(nexus_tree(read_text(\"{path}\")))) |> sort()"
            )),
            "[B, 'c, D, O'Brien]",
            "{before}"
        );
    }
}

#[test]
fn a_panel_may_be_titled_like_a_handler() {
    let grid = |svg: &str| format!("len(plot_grid([{svg}], {{format: \"svg\"}}))");
    let panel = |inside: &str| {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\">{inside}</svg>"
        );
        grid(&format!("{svg:?}"))
    };
    run(&grid(
        "heatmap([[1,2],[3,4]], {title: \"x onset = 3\", format: \"svg\"})",
    ))
    .unwrap();
    for fine in [
        "<text>x onset = 3</text>",
        "<text aria-label=\"x onset = 3\" font-size=\"3\">one</text>",
        "<text aria-label='a > b onload=1'/>",
    ] {
        run(&panel(fine)).unwrap_or_else(|e| panic!("{fine}: {}", e.message));
    }
    for handler in [
        "<g onload=\"x()\"/>",
        "<g onload='x()'/>",
        "<g onload=x()>",
        "<g\nonload=x()>",
        "<g\tonload = x()>",
        "<g/onload=x()>",
        "<g a/onload=x()>",
        "<g a=\"1\"onload=\"x()\"/>",
        "<g a='>' ONLoad=\"x()\"/>",
        "<g a=b'c onload=x() d='>'/>",
        "<!-- \" --><g onclick=\"x()\"/>",
        "<text>a < b</text><g oNcLiCk=x()>",
        "<svg:g onload=\"x()\"/>",
        "<g a=\"onload=x()",
        "<g =onload onfocusin=x()>",
    ] {
        says(&panel(handler), &["plot_grid()"]);
    }
}

#[test]
fn ma_plot_draws_the_results_of_nb_test() {
    // A gene that was not tested has no fold change.
    let spec = |columns: &str| {
        text(&format!(
            "ma_plot(table({{gene: [\"g1\", \"g2\", \"g3\"], {columns}, log2fc: [2.0, -1.5, nil]}}), {{format: \"spec\"}}) |> json_stringify()"
        ))
    };
    let new = spec("base_mean: [100.0, 200.0, 0.0]");
    assert!(new.contains("base_mean"), "{new}");
    // DESeq2's name still comes first when a table has both.
    let both = spec("base_mean: [1.0, 1.0, 1.0], baseMean: [100.0, 200.0, 0.0]");
    assert_eq!(both, spec("baseMean: [100.0, 200.0, 0.0]"));
    says(
        "ma_plot(table({mean: [1.0], log2fc: [1.0]}))",
        &["column 'baseMean' not found"],
    );
}
