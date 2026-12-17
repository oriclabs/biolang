//! nb_fit, nb_test, nb_shrink, vst, tmm_factors, gene_lm_fit and
//! gene_lm_test against DESeq2, apeglm, edgeR and limma.
//!
//! The numbers are in `fixtures/expression_models`, written by `make.R`
//! there from simulated counts. DESeq2's line search stops short of the
//! peak of the published dispersion likelihood for many genes, so what
//! follows from the dispersions is compared at DESeq2's own.

use bl_core::value::Value;
use std::collections::HashMap;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.into_info().message)?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.into_info().message)?;
    if let Some(error) = parsed.errors.first() {
        return Err(error.message.clone());
    }
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

fn folder() -> String {
    format!(
        "{}/tests/fixtures/expression_models",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

/// The counts, the samples and the design, then `code`.
fn with_data(code: &str) -> String {
    format!(
        "let counts = read_csv(\"{0}/counts.csv\")\nlet samples = read_csv(\"{0}/samples.csv\")\nlet design = model_matrix(samples, \"~ batch + condition\", {{rows: \"sample\"}})\n{code}",
        folder()
    )
}

fn csv(name: &str) -> HashMap<String, Vec<f64>> {
    let text = std::fs::read_to_string(format!("{}/{name}", folder())).unwrap();
    let mut lines = text.lines();
    let header: Vec<String> = lines.next().unwrap().split(',').map(String::from).collect();
    let mut out: HashMap<String, Vec<f64>> = HashMap::new();
    for line in lines {
        for (name, cell) in header.iter().zip(line.split(',')) {
            out.entry(name.clone())
                .or_default()
                .push(cell.parse().unwrap_or(f64::NAN));
        }
    }
    out
}

fn single() -> HashMap<String, f64> {
    let text = std::fs::read_to_string(format!("{}/single_values.csv", folder())).unwrap();
    text.lines()
        .skip(1)
        .map(|line| {
            let (name, value) = line.split_once(',').unwrap();
            (name.to_string(), value.parse().unwrap())
        })
        .collect()
}

fn field(value: &Value, path: &str) -> Value {
    path.split('.')
        .fold(value.clone(), |value, key| match value {
            Value::Record(map) => map.get(key).unwrap_or_else(|| panic!("no {key}")).clone(),
            other => panic!("{key} of {other:?}"),
        })
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        _ => f64::NAN,
    }
}

fn column(value: &Value, name: &str) -> Vec<f64> {
    let Value::Table(table) = value else {
        panic!("not a table: {value:?}")
    };
    let ix = table.col_index(name).unwrap_or_else(|| panic!("no {name}"));
    table.rows.iter().map(|row| number(&row[ix])).collect()
}

fn numbers(value: &Value) -> Vec<f64> {
    match value {
        Value::List(items) => items.iter().map(number).collect(),
        other => panic!("{other:?}"),
    }
}

/// Every pair within `relative` of the other or `absolute` apart, and
/// missing in both or neither.
fn agree(what: &str, got: &[f64], want: &[f64], relative: f64, absolute: f64) -> usize {
    assert_eq!(got.len(), want.len(), "{what}");
    for (i, (got, want)) in got.iter().zip(want).enumerate() {
        if want.is_nan() && got.is_nan() {
            continue;
        }
        let apart = (got - want).abs();
        assert!(
            apart <= relative * want.abs() || apart <= absolute,
            "{what}, row {}: BioLang {got:e}, expected {want:e}",
            i + 1
        );
    }
    got.len()
}

/// The fit at the dispersions DESeq2 found, as BioLang code.
fn at_their_dispersions() -> String {
    format!(
        "let theirs = read_csv(\"{}/deseq2.csv\").dispersion |> map(|d| if d == nil {{ 1.0 }} else {{ d }})\nlet fit = nb_fit(counts, design, {{dispersions: theirs}})\n",
        folder()
    )
}

#[test]
fn size_factors_and_the_trend() {
    let fit = run(&with_data("nb_fit(counts, design)")).unwrap();
    let one = single();
    let theirs: Vec<f64> = (1..=12)
        .map(|i| one[&format!("size_factor_s{i}")])
        .collect();
    agree(
        "size factors",
        &numbers(&field(&fit, "size_factors")),
        &theirs,
        1e-9,
        0.0,
    );
    agree(
        "base mean",
        &column(&field(&fit, "genes"), "base_mean"),
        &csv("deseq2.csv")["base_mean"],
        1e-9,
        0.0,
    );
    // The trend the counts were simulated with is 0.02 + 3 / mean, with a
    // spread that lifts its mean by a fifth.
    let trend = field(&fit, "trend");
    let asymptotic = number(&field(&trend, "asymptotic"));
    let extra = number(&field(&trend, "extra"));
    println!(
        "trend {asymptotic} {extra}, DESeq2 {} {}",
        one["asymptotic"], one["extra"]
    );
    assert!((0.015..0.035).contains(&asymptotic), "{asymptotic}");
    assert!((2.4..4.5).contains(&extra), "{extra}");
}

#[test]
fn dispersions_are_near_those_of_deseq2() {
    let fit = run(&with_data("nb_fit(counts, design)")).unwrap();
    let ours = column(&field(&fit, "genes"), "dispersion");
    let theirs = &csv("deseq2.csv")["dispersion"];
    let mut apart: Vec<f64> = ours
        .iter()
        .zip(theirs)
        .filter(|(a, _)| a.is_finite())
        .map(|(a, b)| (a / b).ln().abs())
        .collect();
    apart.sort_by(f64::total_cmp);
    let at = |q: f64| apart[(apart.len() as f64 * q) as usize];
    println!(
        "median {} p90 {} max {}",
        at(0.5),
        at(0.9),
        apart[apart.len() - 1]
    );
    assert!(at(0.5) < 0.1 && at(0.9) < 0.3);
}

/// Four pairs of samples leave three degrees of freedom. Many genes then vary
/// less than Poisson counts by their variance while their likelihood still
/// peaks at a small dispersion; when those drew the trend down, the standard
/// errors were a fifth too small and a third more genes passed the test.
#[test]
fn few_samples_find_what_deseq2_finds() {
    let code = format!(
        "let counts = read_csv(\"{0}/few_counts.csv\")\nlet samples = read_csv(\"{0}/few_samples.csv\")\nlet fit = nb_fit(counts, model_matrix(samples, \"~ cell + dex\", {{rows: \"sample\"}}))\n{{fit: fit, test: nb_test(fit, \"dextreated\", {{alpha: 0.05}})}}",
        folder()
    );
    let found = run(&code).unwrap();
    let theirs = csv("few_deseq2.csv");
    let median_ratio = |got: &[f64], want: &[f64]| {
        let mut ratios: Vec<f64> = got
            .iter()
            .zip(want)
            .map(|(g, w)| g / w)
            .filter(|r| r.is_finite())
            .collect();
        ratios.sort_by(f64::total_cmp);
        ratios[ratios.len() / 2]
    };
    let trend = median_ratio(
        &column(&field(&found, "fit.genes"), "trend_dispersion"),
        &theirs["trend"],
    );
    let se = median_ratio(&column(&field(&found, "test.results"), "se"), &theirs["se"]);
    let ours: Vec<bool> = column(&field(&found, "test.results"), "padj")
        .iter()
        .map(|p| *p < 0.05)
        .collect();
    let same = ours
        .iter()
        .zip(&theirs["padj"])
        .filter(|(a, b)| **a && **b < 0.05)
        .count();
    let (ours, theirs) = (
        ours.iter().filter(|a| **a).count(),
        theirs["padj"].iter().filter(|p| **p < 0.05).count(),
    );
    println!("trend {trend}, se {se}, significant {ours}, DESeq2 {theirs}, both {same}");
    assert!((trend - 1.0).abs() < 0.05, "trend {trend}");
    assert!((se - 1.0).abs() < 0.05, "standard errors {se}");
    assert!(same as f64 >= 0.93 * ours.max(theirs) as f64);
}

#[test]
fn wald_tests_agree_with_deseq2_at_its_dispersions() {
    let want = csv("deseq2.csv");
    let base = with_data(&at_their_dispersions());
    let all = "{filter: false, cooks: false}";
    let mut compared = 0;
    let test = |contrast: &str, options: &str| {
        let out = run(&format!("{base}nb_test(fit, {contrast}, {options})")).unwrap();
        (field(&out, "results"), out)
    };
    let (table, out) = test("\"conditiontreated\"", "{cooks: false}");
    for (ours, theirs, relative) in [
        ("log2fc", "log2fc", 1e-4),
        ("se", "se", 1e-6),
        ("stat", "stat", 1e-4),
        ("pvalue", "pvalue", 1e-4),
        ("padj", "padj", 1e-4),
    ] {
        compared += agree(ours, &column(&table, ours), &want[theirs], relative, 1e-5);
    }
    let threshold = number(&field(&out, "filter_threshold"));
    println!(
        "filter {threshold}, DESeq2 {}",
        single()["filter_threshold"]
    );
    for (options, theirs) in [
        ("threshold: 0.5", "beyond"),
        ("threshold: 1, alternative: \"within\"", "within"),
        ("threshold: 0.5, alternative: \"greater\"", "greater"),
        ("threshold: 0.5, alternative: \"less\"", "less"),
    ] {
        let (table, _) = test(
            "\"conditiontreated\"",
            &format!("{{filter: false, cooks: false, {options}}}"),
        );
        compared += agree(theirs, &column(&table, "pvalue"), &want[theirs], 1e-4, 1e-7);
    }
    let (a, _) = test("{conditiontreated: 1, batchb: -1}", all);
    // DESeq2 puts 0 where the samples it takes to be compared have no counts,
    // though the other samples bear on both coefficients here.
    let ours: Vec<f64> = column(&a, "log2fc")
        .iter()
        .zip(&want["contrast_lfc"])
        .map(|(ours, theirs)| if *theirs == 0.0 { 0.0 } else { *ours })
        .collect();
    compared += agree("contrast", &ours, &want["contrast_lfc"], 1e-4, 1e-4);
    compared += agree("se", &column(&a, "se"), &want["contrast_se"], 1e-4, 0.0);
    let (b, _) = test("[0, -1, 1]", all);
    assert_eq!(column(&a, "stat")[4], column(&b, "stat")[4]);
    let (c, _) = test("{factor: \"condition\", level: \"treated\"}", all);
    assert_eq!(column(&c, "pvalue")[4], want_close(&want["pvalue"], 4, &c));
    println!("{compared} values compared");
}

fn want_close(want: &[f64], i: usize, got: &Value) -> f64 {
    let value = column(got, "pvalue")[i];
    assert!((value / want[i] - 1.0).abs() < 1e-4);
    value
}

#[test]
fn shrunken_changes_agree_with_apeglm_and_the_normal_prior() {
    let want = csv("deseq2.csv");
    let base = with_data(&at_their_dispersions());
    let out = run(&format!("{base}nb_shrink(fit, \"conditiontreated\")")).unwrap();
    let scale = number(&field(&out, "prior_scale"));
    let theirs = single()["prior_scale"];
    assert!((scale / theirs - 1.0).abs() < 1e-4, "{scale} {theirs}");
    let table = field(&out, "results");
    // Below a mean of 10 the packages stop at a fitted mean of 0.5, which
    // this does not.
    let mean = &want["base_mean"];
    let far = |ours: &[f64], theirs: &[f64]| {
        let mut d: Vec<f64> = ours
            .iter()
            .zip(theirs)
            .zip(mean)
            .filter(|((a, _), mean)| a.is_finite() && **mean > 10.0)
            .map(|(pair, _)| pair)
            .map(|(a, b)| (a - b).abs())
            .collect();
        d.sort_by(f64::total_cmp);
        (d[d.len() / 2], d[d.len() * 99 / 100], d[d.len() - 1])
    };
    let cauchy = far(&column(&table, "log2fc"), &want["cauchy"]);
    let sd = far(&column(&table, "posterior_sd"), &want["cauchy_sd"]);
    let out = run(&format!(
        "{base}nb_shrink(fit, \"conditiontreated\", {{prior: \"normal\"}})"
    ))
    .unwrap();
    let normal = far(&column(&field(&out, "results"), "log2fc"), &want["normal"]);
    println!("cauchy {cauchy:?} sd {sd:?} normal {normal:?}");
    assert!(cauchy.0 < 1e-3 && cauchy.1 < 0.02, "{cauchy:?}");
    assert!(sd.0 < 1e-3 && sd.1 < 0.02, "{sd:?}");
    assert!(normal.0 < 1e-3 && normal.1 < 0.05, "{normal:?}");
    let rates = column(&table, "lfsr");
    assert!(rates.iter().all(|r| r.is_nan() || (0.0..=0.5).contains(r)));
}

#[test]
fn planted_outliers_are_replaced() {
    let want = csv("outliers.csv");
    let code = format!(
        "let k = read_csv(\"{}/outlier_counts.csv\")\nlet d = model_matrix(table({{g: [\"a\", \"a\", \"a\", \"a\", \"a\", \"a\", \"a\", \"a\", \"b\", \"b\", \"b\", \"b\", \"b\", \"b\", \"b\", \"b\"]}}), \"~ g\")\nlet f = nb_fit(k, d)\n[f.genes, nb_test(f, \"gb\").results]",
        folder()
    );
    let Value::List(out) = run(&code).unwrap() else {
        panic!()
    };
    let replaced = column(&out[0], "replaced");
    let change = column(&out[1], "log2fc");
    let (mut found, mut false_alarms) = (0, 0);
    for g in 0..replaced.len() {
        match (replaced[g] > 0.0, want["planted"][g] == 1.0) {
            (true, true) => {
                found += 1;
                assert!((change[g] - want["log2fc"][g]).abs() < 0.1, "g{}", g + 1);
            }
            (true, false) => false_alarms += 1,
            _ => {}
        }
    }
    println!("{found} of 25 planted outliers replaced, {false_alarms} others");
    assert!(found == 25 && false_alarms == 0);
}

/// Genes with a bad count in groups of three get no p-value, the same ones as
/// DESeq2 leaves without.
#[test]
fn outliers_in_groups_of_three_are_those_deseq2_finds() {
    for (file, samples, formula) in [
        (
            "small_groups_threes",
            "{sample: [\"s1\", \"s2\", \"s3\", \"s4\", \"s5\", \"s6\", \"s7\", \"s8\", \"s9\"], group: [\"a\", \"a\", \"a\", \"b\", \"b\", \"b\", \"c\", \"c\", \"c\"]}",
            "~ group",
        ),
        (
            "small_groups_cells",
            "{sample: [\"s1\", \"s2\", \"s3\", \"s4\", \"s5\", \"s6\", \"s7\", \"s8\", \"s9\", \"s10\", \"s11\", \"s12\"], group: [\"a\", \"a\", \"a\", \"a\", \"a\", \"a\", \"b\", \"b\", \"b\", \"b\", \"b\", \"b\"], batch: [\"x\", \"x\", \"x\", \"y\", \"y\", \"y\", \"x\", \"x\", \"x\", \"y\", \"y\", \"y\"]}",
            "~ batch + group",
        ),
    ] {
        let want = csv(&format!("{file}.csv"));
        let code = format!(
            "let s = table({samples})\nlet k = read_csv(\"{}/{file}.csv\") |> select(\"gene\", {})\nlet f = nb_fit(k, model_matrix(s, \"{formula}\", {{rows: \"sample\"}}))\n[f.genes, table({{flagged: nb_test(f, \"groupb\").results.status |> map(|s| if s == \"outlier\" {{ 1 }} else {{ 0 }})}})]",
            folder(),
            if file.ends_with("cells") { 1..=12 } else { 1..=9 }
                .map(|i| format!("\"s{i}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let Value::List(out) = run(&code).unwrap() else {
            panic!()
        };
        let (distance, flagged) = (column(&out[0], "max_cooks"), column(&out[1], "flagged"));
        let mut together = 0;
        for g in 0..flagged.len() {
            assert_eq!(flagged[g], want["flagged"][g], "{file} g{}", g + 1);
            together += flagged[g] as usize;
            if want["base_mean"][g] > 10.0 {
                let apart = distance[g] / want["max_cooks"][g] - 1.0;
                assert!(apart.abs() < 0.03, "{file} g{}: {apart}", g + 1);
            }
        }
        println!("{file}: the same {together} genes flagged");
        assert!(together >= 14);
    }
}

#[test]
fn vst_and_tmm_agree_with_deseq2_and_edger() {
    let one = single();
    // The transform at DESeq2's trend, worked out by hand from its formula.
    let (a0, a1) = (one["asymptotic"], one["extra"]);
    let k = csv("counts.csv");
    let sizes: Vec<f64> = (1..=12)
        .map(|i| one[&format!("size_factor_s{i}")])
        .collect();
    let counts = bl_core::bio_core::rnaseq::nb::Counts {
        genes: 1,
        samples: 12,
        values: (1..=12).map(|i| k[&format!("s{i}")][4]).collect(),
    };
    let ours = bl_core::bio_core::rnaseq::nb::variance_stabilised(
        &counts,
        &sizes,
        bl_core::bio_core::rnaseq::nb::Trend::Parametric {
            asymptotic: a0,
            extra: a1,
        },
    );
    let theirs: Vec<f64> = (1..=12).map(|i| one[&format!("vst_g5_s{i}")]).collect();
    agree("vst", &ours, &theirs, 1e-8, 0.0);
    for (options, name) in [
        ("{}", "tmm"),
        ("{reference: \"s4\", trim_m: 0.2, trim_a: 0.1}", "tmm2"),
    ] {
        let out = run(&with_data(&format!("tmm_factors(counts, {options})"))).unwrap();
        let theirs: Vec<f64> = (1..=12).map(|i| one[&format!("{name}_s{i}")]).collect();
        agree(name, &numbers(&field(&out, "factors")), &theirs, 1e-8, 0.0);
    }
    // The blind transform has the shape and the names of the counts.
    let Ok(Value::Matrix(m)) = run(&with_data("vst(counts)")) else {
        panic!()
    };
    assert_eq!((m.nrow, m.ncol), (500, 12));
    assert_eq!(m.col_names.as_ref().unwrap()[3], "s4");
}

#[test]
fn moderated_tests_agree_with_limma() {
    let want = csv("limma.csv");
    let one = single();
    let base = with_data(&format!(
        "let e = read_csv(\"{}/logcpm.csv\")\nlet fit = gene_lm_fit(e, model_matrix(samples, \"~ batch * condition + dose\", {{rows: \"sample\"}}))\n",
        folder()
    ));
    let fit = run(&format!("{base}fit")).unwrap();
    for key in ["prior_df", "prior_variance"] {
        let got = number(&field(&fit, key));
        assert!((got / one[key] - 1.0).abs() < 1e-8, "{key} {got}");
    }
    let mut compared = 0;
    let t = run(&format!("{base}gene_lm_test(fit, \"conditiontreated\")")).unwrap();
    let t = field(&t, "results");
    for name in ["log2fc", "stat", "pvalue", "padj"] {
        compared += agree(name, &column(&t, name), &want[name], 1e-8, 1e-12);
    }
    let c = run(&format!(
        "{base}gene_lm_test(fit, {{batchb: -1, conditiontreated: 1}})"
    ))
    .unwrap();
    let c = field(&c, "results");
    compared += agree(
        "contrast",
        &column(&c, "stat"),
        &want["contrast_stat"],
        1e-8,
        1e-12,
    );
    compared += agree("p", &column(&c, "pvalue"), &want["contrast_p"], 1e-8, 1e-12);
    let f = run(&format!(
        "{base}gene_lm_test(fit, [\"conditiontreated\", \"dose\", \"batchb:conditiontreated\"])"
    ))
    .unwrap();
    let f = field(&f, "results");
    compared += agree("F", &column(&f, "stat"), &want["f"], 1e-8, 0.0);
    compared += agree("F p", &column(&f, "pvalue"), &want["f_p"], 1e-8, 0.0);
    println!("{compared} values compared");
}

#[test]
fn samples_are_matched_by_name() {
    // The samples table in another order gives the same fit.
    let a = run(&with_data("nb_fit(counts, design).coefficients")).unwrap();
    let b = run(&with_data(
        "nb_fit(counts, model_matrix(samples |> sort_by(|r| r.dose), \"~ batch + condition\", {rows: \"sample\"})).coefficients",
    ))
    .unwrap();
    let (Value::Matrix(a), Value::Matrix(b)) = (a, b) else {
        panic!()
    };
    for (a, b) in a.data.iter().zip(&b.data) {
        assert!(a.is_nan() && b.is_nan() || (a - b).abs() < 1e-9);
    }
}

#[test]
fn mistakes_are_explained() {
    for (code, said) in [
        ("nb_fit(counts, samples)", "design matrix"),
        ("nb_fit(samples, design)", "both text"),
        ("nb_fit(counts, model_matrix(samples, \"~ batch + condition + factor(dose)\"))", "follows from"),
        ("nb_fit(counts, model_matrix(samples |> head(5), \"~ dose\"))", "5 rows"),
        ("nb_fit(counts |> mutate(\"s1\", |r| -1), design)", "-1"),
        ("nb_fit(counts |> rename(\"s1\", \"z\"), design)", "'z'"),
        ("nb_fit(counts, design, {trend: \"loess\"})", "\"parametric\""),
        ("nb_fit(counts, design, {size_factors: [1, 2]})", "12 numbers"),
        ("nb_test(nb_fit(counts, design), \"condition\")", "conditiontreated"),
        ("nb_test(nb_fit(counts, design), {factor: \"condition\", level: \"treated\", versus: \"mock\"})", "'mock' is not a category of 'condition'; the categories are control, treated"),
        ("nb_test(nb_fit(counts, design), {factor: \"condition\", level: \"Treated\"})", "the categories are control, treated"),
        ("nb_test(nb_fit(counts, design), {factor: \"condition\", level: \"control\"})", "versus: \"treated\""),
        ("nb_test(nb_fit(counts, design), {factor: \"condition\", level: \"control\", versus: \"control\"})", "are the same"),
        ("gene_lm_test(gene_lm_fit(counts, design), {factor: \"condition\", level: \"treated\", versus: \"mock\"})", "the categories are control, treated"),
        ("nb_test(nb_fit(counts, matrix([[1,0],[1,0],[1,0],[1,0],[1,0],[1,0],[1,1],[1,1],[1,1],[1,1],[1,1],[1,1]])), {factor: \"condition\", level: \"treated\"})", "leave out versus"),
        ("nb_test(nb_fit(counts, design), \"batchb\", {alternative: \"within\"})", "threshold"),
        ("nb_test(nb_fit(counts, design), [0, 0, 0])", "every weight"),
        ("nb_test(counts, \"batchb\")", "nb_fit()"),
        ("nb_shrink(nb_fit(counts, design), \"(Intercept)\")", "intercept"),
        ("nb_shrink(nb_fit(counts, design), {batchb: 1, conditiontreated: 1})", "one coefficient"),
        ("tmm_factors(counts, {reference: \"s99\"})", "s99"),
        ("gene_lm_test(gene_lm_fit(counts, design), [\"batchb\", \"batchb\"])", "independent"),
    ] {
        let message = run(&with_data(code)).expect_err(code);
        assert!(message.contains(said), "{code}: {message}");
    }
}

/// The reference has no coefficient, and the design says which it is.
#[test]
fn versus_may_name_the_reference() {
    let code = |fit: &str, test: &str, contrast: &str| {
        with_data(&format!(
            "let three = samples |> mutate(\"group\", |r| if r.batch == \"b\" then \"c\" else (if r.condition == \"treated\" then \"b\" else \"a\"))\nlet f = {fit}(counts, model_matrix(three, \"~ group\", {{rows: \"sample\"}}))\n{test}(f, {contrast})"
        ))
    };
    for (fit, test) in [("nb_fit", "nb_test"), ("gene_lm_fit", "gene_lm_test")] {
        let get = |contrast: &str| run(&code(fit, test, contrast)).unwrap();
        let results = |contrast: &str| field(&get(contrast), "results");
        let short = get("{factor: \"group\", level: \"b\"}");
        let full = get("{factor: \"group\", level: \"b\", versus: \"a\"}");
        assert_eq!(short, full);
        assert_eq!(
            field(&full, "contrast"),
            Value::Str("group: b versus a".into())
        );
        assert_eq!(field(&full, "results"), results("\"groupb\""));
        // The other way round, only the signs differ.
        let back = results("{factor: \"group\", level: \"a\", versus: \"b\"}");
        let forth = field(&full, "results");
        for (name, sign) in [("log2fc", -1.0), ("stat", -1.0), ("pvalue", 1.0)] {
            let want: Vec<f64> = column(&forth, name).iter().map(|v| v * sign).collect();
            agree(name, &column(&back, name), &want, 1e-12, 1e-12);
        }
        // Neither is the reference: b - c, as before.
        let between = results("{factor: \"group\", level: \"b\", versus: \"c\"}");
        assert_eq!(between, results("{groupb: 1, groupc: -1}"));
    }
}

#[test]
fn the_reference_is_the_one_chosen_and_may_be_a_coded_value() {
    let contrast = "{factor: \"condition\", level: \"control\", versus: \"treated\"}";
    let chosen = run(&with_data(&format!(
        "let d = model_matrix(samples, \"~ batch + condition\", {{rows: \"sample\", reference: {{condition: \"treated\"}}}})\nlet f = nb_fit(counts, d)\nlet t = nb_test(f, {contrast})\n[t.contrast, t.results == nb_test(f, \"conditioncontrol\").results]"
    )));
    assert_eq!(
        chosen.unwrap(),
        Value::List(
            vec![
                Value::Str("condition: control versus treated".into()),
                Value::Bool(true)
            ]
            .into()
        )
    );
    let coded = run(&with_data(
        "let s = samples |> mutate(\"arm\", |r| if r.condition == \"treated\" then 2 else 1)\nlet f = nb_fit(counts, model_matrix(s, \"~ factor(arm)\", {rows: \"sample\"}))\nnb_test(f, {factor: \"arm\", level: 2, versus: 1}).results == nb_test(f, \"factor(arm)2\").results",
    ));
    assert_eq!(coded.unwrap(), Value::Bool(true));
}

/// A factor with four levels tested as a whole, at DESeq2's dispersions.
#[test]
fn a_reduced_design_gives_the_likelihood_ratio_test_of_deseq2() {
    let theirs = csv("few_lrt.csv");
    let given: Vec<String> = theirs["dispersion"]
        .iter()
        .map(|d| format!("{d:?}"))
        .collect();
    let code = format!(
        "let counts = read_csv(\"{0}/few_counts.csv\")\nlet samples = read_csv(\"{0}/few_samples.csv\")\nlet fit = nb_fit(counts, model_matrix(samples, \"~ cell + dex\", {{rows: \"sample\"}}), {{dispersions: [{1}]}})\nnb_test(fit, {{reduced: model_matrix(samples, \"~ dex\", {{rows: \"sample\"}})}}, {{alpha: 0.05, cooks: false, filter: false}})",
        folder(),
        given.join(", ")
    );
    let found = run(&code).unwrap();
    assert_eq!(field(&found, "df").to_string(), "3");
    let results = field(&found, "results");
    for (name, close) in [("stat", 1e-4), ("pvalue", 1e-4), ("padj", 1e-4)] {
        for (g, (ours, theirs)) in column(&results, name).iter().zip(&theirs[name]).enumerate() {
            assert!(
                (ours - theirs).abs() < close * theirs.abs().max(1.0),
                "{name} of gene {g}: {ours}, DESeq2 {theirs}"
            );
        }
    }
    let found = |padj: &[f64]| padj.iter().map(|p| *p < 0.05).collect::<Vec<_>>();
    assert_eq!(found(&column(&results, "padj")), found(&theirs["padj"]));
}

#[test]
fn a_reduced_design_must_be_part_of_the_design() {
    let start = "let samples = table({s: [\"a\", \"b\", \"c\", \"d\", \"e\", \"f\"], g: [\"x\", \"x\", \"x\", \"y\", \"y\", \"y\"], h: [1, 2, 4, 1, 2, 4]})\nlet counts = table({gene: [\"g1\", \"g2\", \"none\"], a: [10, 200, 0], b: [12, 180, 0], c: [30, 210, 0], d: [41, 190, 0], e: [39, 230, 0], f: [70, 170, 0]})\nlet fit = nb_fit(counts, model_matrix(samples, \"~ g\", {rows: \"s\"}))\n";
    let message = |code: &str| run(&format!("{start}{code}")).unwrap_err();
    let other =
        message("nb_test(fit, {reduced: model_matrix(samples, \"~ 0 + h\", {rows: \"s\"})})");
    assert!(other.contains("not part of the design"), "{other}");
    let same = message("nb_test(fit, {reduced: model_matrix(samples, \"~ g\", {rows: \"s\"})})");
    assert!(same.contains("must have fewer"), "{same}");
    let size = message(
        "nb_test(fit, {reduced: model_matrix(samples, \"~ 1\", {rows: \"s\"})}, {threshold: 1.0})",
    );
    assert!(size.contains("no threshold"), "{size}");
    // The dispersions of a fit can be given to another, also when a gene has
    // no counts and so no dispersion.
    run(&format!("{start}nb_fit(counts, model_matrix(samples, \"~ 1\", {{rows: \"s\"}}), {{dispersions: fit.genes |> col(\"dispersion\")}})")).unwrap();
    let missing = message("nb_fit(counts, model_matrix(samples, \"~ 1\", {rows: \"s\"}), {dispersions: [nil, 0.1, nil]})");
    assert!(missing.contains("one for each gene"), "{missing}");
}

/// A curve of one's own, as another program fitted it, gives DESeq2's
/// formula at that curve; a wrong one is an error that says what it needs.
#[test]
fn vst_takes_a_given_curve() {
    let code = r#"let counts = table({gene: ["a", "b"], s1: [10, 0], s2: [20, 3], s3: [40, 7]})
vst(counts, {size_factors: [1.0, 1.0, 1.0], trend: {asymptotic: 0.05, extra: 1.5}}) |> matrix_at(0, 2)"#;
    let (a0, a1, q) = (0.05_f64, 1.5_f64, 40.0_f64);
    let b = 1.0 + a1;
    let want = ((b + 2.0 * a0 * q + 2.0 * (a0 * q * (b + a0 * q)).sqrt()) / (4.0 * a0)).log2();
    let got = number(&run(code).unwrap());
    assert!((got - want).abs() < 1e-12, "{got} {want}");
    let error = run(r#"vst(table({gene: ["a"], s1: [1], s2: [2]}), {trend: {asymptotic: 0.05}})"#)
        .unwrap_err();
    assert!(error.contains("trend needs extra"), "{error}");
}

#[test]
fn given_gene_wise_estimates_are_shrunk_as_found_ones_are() {
    let fit = run(&with_data(
        "let found = nb_fit(counts, design)\nlet again = nb_fit(counts, design, {gene_dispersions: found.genes.gene_dispersion})\n{found: found, again: again}",
    ))
    .unwrap();
    for what in ["gene_dispersion", "trend_dispersion", "dispersion"] {
        let a = column(&field(&fit, "found.genes"), what);
        let b = column(&field(&fit, "again.genes"), what);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert!(x == y || (x.is_nan() && y.is_nan()), "{what}: {x} and {y}");
        }
    }
    let both = run(&with_data(
        "let d = nb_fit(counts, design).genes.gene_dispersion\nnb_fit(counts, design, {dispersions: d, gene_dispersions: d})",
    ));
    assert!(format!("{:?}", both.unwrap_err()).contains("not both"));
}

/// With nsub the curve comes from that many rows spanning the means, as
/// DESeq2's vst() fits it; the rest of the transformation is the same.
#[test]
fn vst_can_fit_its_curve_to_rows_spanning_the_means() {
    let all = run(&with_data("vst(counts) |> matrix_at(4, 0)")).unwrap();
    let some = run(&with_data("vst(counts, {nsub: 40}) |> matrix_at(4, 0)")).unwrap();
    let (all, some) = (number(&all), number(&some));
    assert!(
        all.is_finite() && some.is_finite() && all != some,
        "{all} {some}"
    );
    for (code, says) in [
        ("vst(counts, {nsub: 100000})", "fewer than the 100000"),
        ("vst(counts, {nsub: 1})", "nsub must be a whole number"),
        ("vst(counts, {nsub: 2.5})", "nsub must be a whole number"),
        (
            "vst(nb_fit(counts, design), {nsub: 40})",
            "a fit already has its curve",
        ),
    ] {
        let error = run(&with_data(code)).unwrap_err();
        assert!(error.contains(says), "{code}: {error}");
    }
}
