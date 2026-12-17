//! gsea_multilevel, running_enrichment and gsea_plot against fgsea and the
//! exact distribution of the Kolmogorov-Smirnov statistic.
//!
//! The numbers are in `fixtures/gsea`, written by `make.R` there.

use bl_core::value::{Table, Value};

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
        "{}/tests/fixtures/gsea",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn data(code: &str) -> String {
    format!(
        "let ranked = read_csv(\"{0}/ranking.csv\")\nlet sets = read_gmt(\"{0}/sets.gmt\")\n{code}",
        folder()
    )
}

fn csv(name: &str) -> Vec<Vec<String>> {
    std::fs::read_to_string(format!("{}/{name}", folder()))
        .unwrap()
        .lines()
        .skip(1)
        .map(|l| l.split(',').map(String::from).collect())
        .collect()
}

fn field(value: &Value, key: &str) -> Value {
    match value {
        Value::Record(map) => map.get(key).unwrap_or_else(|| panic!("no {key}")).clone(),
        other => panic!("{other:?}"),
    }
}

fn table(value: &Value, key: &str) -> Table {
    match field(value, key) {
        Value::Table(t) => t,
        other => panic!("{other:?}"),
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(n) => *n as f64,
        _ => f64::NAN,
    }
}

/// gsea() compared the score with shuffled ones of either sign, which made the
/// p-values about half of fgsea's.
#[test]
fn gsea_gives_the_p_values_of_fgsea() {
    let Value::Table(got) = run(&data("gsea(ranked, sets)")).unwrap() else {
        panic!("expected a table")
    };
    let mut compared = 0;
    for want in csv("fgsea.csv") {
        let expected: f64 = want[4].parse().unwrap();
        let name = Value::Str(want[0].clone());
        let row = got.rows.iter().find(|row| row[0] == name).unwrap();
        let p = number(&row[3]);
        // About half of the 1000 shuffled scores have the sign.
        let error = (expected * (1.0 - expected) / 400.0).sqrt() + 1.0 / 400.0;
        assert!(
            (p - expected).abs() < 4.0 * error,
            "{}: {p} {expected}",
            want[0]
        );
        compared += usize::from(expected > 0.05);
    }
    assert!(compared >= 3, "only {compared} sets without a signal");
}

#[test]
fn scores_and_p_values_agree_with_fgsea() {
    let out = run(&data(
        "gsea_multilevel(ranked, sets, {min_size: 1, permutations: 5000, smallest_p: 1e-20})",
    ))
    .unwrap();
    let got = table(&out, "results");
    let (mut worst, mut off) = (0.0f64, Vec::new());
    for want in csv("fgsea.csv") {
        let row = got
            .rows
            .iter()
            .find(|r| r[0] == Value::Str(want[0].clone()))
            .unwrap();
        let w = |i: usize| want[i].parse::<f64>().unwrap();
        assert_eq!(number(&row[1]), w(1));
        assert!((number(&row[2]) - w(2)).abs() < 1e-9, "{}", want[0]);
        assert!((number(&row[3]) / w(3) - 1.0).abs() < 0.03, "{}", want[0]);
        let (p, error) = (number(&row[4]), number(&row[6]));
        let spread: f64 = want[5].parse().unwrap();
        if w(4) < 1e-20 {
            // Further down the unoptimised tests take minutes.
            assert_eq!(p, 1e-20);
            continue;
        }
        let apart = (p / w(4)).log2();
        // Five runs of fgsea were averaged.
        let expected = (error * error + spread * spread / 5.0).sqrt();
        println!(
            "{} p {p:.3e} fgsea {:.3e} log2 apart {apart:.3} error {error:.3}",
            want[0],
            w(4)
        );
        worst = worst.max(apart.abs());
        off.push(apart / expected);
        let Value::Str(edge) = &row[7] else { panic!() };
        let edge: Vec<&str> = edge.split(',').collect();
        assert_eq!(edge.len() as f64, w(6), "{}", want[0]);
        // fgsea lists the edge of a depleted set from the bottom up.
        let first = if w(2) > 0.0 {
            edge[0]
        } else {
            edge[edge.len() - 1]
        };
        assert_eq!(first, want[7]);
    }
    let rms = (off.iter().map(|x| x * x).sum::<f64>() / off.len() as f64).sqrt();
    println!(
        "{} sets, worst {worst:.2} in log2 p, {rms:.2} of the error stated",
        off.len()
    );
    assert!(worst < 2.0 && rms < 1.6, "{worst} {rms}");
}

#[test]
fn unweighted_p_values_match_the_exact_distribution() {
    for row in csv("exact_unweighted.csv") {
        let genes: Vec<String> = row[0].split(' ').map(|h| format!("\"g{h}\"")).collect();
        // Half of all random sets score above zero, and such a set is
        // compared with those only.
        let exact = 2.0 * row[2].parse::<f64>().unwrap();
        let mut logs = Vec::new();
        for seed in 1..=5 {
            let out = run(&format!(
                "let t = table({{gene: range(1, 2001) |> map(|i| f\"g{{i}}\"), score: range(1, 2001) |> map(|i| 3000.0 - i)}})\ngsea_multilevel(t, [{{name: \"s\", genes: [{}]}}], {{weight: 0, seed: {seed}, sample_size: 101}})",
                genes.join(", ")
            ))
            .unwrap();
            let t = table(&out, "results");
            assert!((number(&t.rows[0][2]) - row[1].parse::<f64>().unwrap()).abs() < 1e-9);
            logs.push(number(&t.rows[0][4]).log2());
        }
        let mean = logs.iter().sum::<f64>() / 5.0;
        println!(
            "exact {exact:.3e}, split {:.3e}, log2 apart {:.3}",
            mean.exp2(),
            mean - exact.log2()
        );
        assert!((mean - exact.log2()).abs() < 1.0, "{exact:e} {logs:?}");
    }
}

#[test]
fn the_seed_decides_the_result_and_the_other_sets_do_not() {
    let code = |sets: &str, seed: i32| {
        data(&format!("gsea_multilevel(ranked, {sets}, {{seed: {seed}, max_size: 100}}).results |> filter(|r| r.term == \"set02\")"))
    };
    let a = run(&code("sets", 1)).unwrap();
    assert_eq!(a, run(&code("sets", 1)).unwrap());
    assert_ne!(a, run(&code("sets", 2)).unwrap());
    let Value::Table(a) = a else { panic!() };
    let Value::Table(b) = run(&code("[{name: \"set02\", genes: sets.set02}]", 1)).unwrap() else {
        panic!()
    };
    assert_eq!(a.rows[0][4], b.rows[0][4]);
}

#[test]
fn equal_scores_do_not_depend_on_their_order() {
    let code = |order: &str, ties: &str| {
        format!(
            "let t = table({{gene: range(0, 300) |> map(|i| f\"g{{i}}\"), score: range(0, 300) |> map(|i| int((300 - i) / 50) - 2)}}) {order}\nlet g = range(60, 80) |> map(|i| f\"g{{i}}\")\nrunning_enrichment(t, g, {{ties: \"{ties}\"}}).es"
        )
    };
    let turned = "|> sort_by(|r| r.gene)";
    assert_eq!(run(&code("", "together")), run(&code(turned, "together")));
    assert_ne!(run(&code("", "in_order")), run(&code(turned, "in_order")));
    let out = run(&data("let t = ranked |> mutate(\"score\", |r| round(r.score, 0))\ngsea_multilevel(t, sets, {max_size: 50}).notes")).unwrap();
    assert!(
        format!("{out}").contains("genes share their score"),
        "{out}"
    );
}

#[test]
fn sets_outside_the_sizes_are_listed() {
    let out = run(&data(
        "gsea_multilevel(ranked, sets, {min_size: 15, max_size: 200})",
    ))
    .unwrap();
    let left = table(&out, "left_out");
    let got = table(&out, "results");
    assert_eq!(left.rows.len() + got.rows.len(), 40);
    let reasons = format!("{:?}", left.rows);
    assert!(reasons.contains("fewer than 15 genes") && reasons.contains("more than 200 genes"));
    // The first is the most significant.
    assert!(number(&got.rows[0][4]) < number(&got.rows[5][4]));
}

#[test]
fn a_limit_is_marked_as_one() {
    let out = run(&data("gsea_multilevel(ranked, sets, {smallest_p: 1e-6})")).unwrap();
    let t = table(&out, "results");
    let first = &t.rows[0];
    assert_eq!(number(&first[4]), 1e-6);
    assert_eq!(first[6], Value::Nil);
    assert!(format!("{}", field(&out, "notes")).contains("upper limits"));
}

#[test]
fn the_figure_shows_the_set() {
    let Value::Str(svg) = run(&data("gsea_plot(ranked, sets.set02, {title: \"Set 2\"})")).unwrap()
    else {
        panic!()
    };
    assert!(
        svg.contains("ES 0.681") && svg.contains("Set 2") && svg.contains("Rank among 2000 genes")
    );
    assert_eq!(svg.matches("data-label").count(), 50);
    let Value::Str(html) = run(&data("gsea_plot(ranked, sets.set02, {format: \"html\"})")).unwrap()
    else {
        panic!()
    };
    assert!(html.contains("<html"));
    let Value::Str(sketch) =
        run(&data("gsea_plot(ranked, sets.set02, {format: \"ascii\"})")).unwrap()
    else {
        panic!()
    };
    assert!(sketch.contains('*'));
}

#[test]
fn text_and_file_give_the_same_sets() {
    let same = run(&format!(
        "let a = parse_gmt(read_text(\"{0}/sets.gmt\"))\nlet b = read_gmt(\"{0}/sets.gmt\")\nkeys(a) == keys(b) and a.set01 == b.set01 and a.set40 == b.set40",
        folder()
    ));
    assert_eq!(same, Ok(Value::Bool(true)));
}

#[test]
fn mistakes_are_explained() {
    for (code, said) in [
        ("gsea_multilevel([1, 2], sets)", "a Table"),
        (
            "gsea_multilevel(ranked, sets, {score_col: \"stat\"})",
            "no column 'stat'",
        ),
        ("gsea_multilevel(ranked, \"hallmark\")", "a Map of names"),
        (
            "gsea_multilevel(ranked, sets, {min_size: 50, max_size: 10})",
            "above max_size",
        ),
        (
            "gsea_multilevel(ranked, sets, {ties: \"random\"})",
            "\"together\"",
        ),
        (
            "gsea_multilevel(table({gene: [\"a\", \"a\", \"b\"], score: [1, 2, 3]}), sets)",
            "more than once",
        ),
        (
            "running_enrichment(ranked, [\"nope\"])",
            "none of the set's genes",
        ),
        ("gsea_plot(ranked, sets.set02, {width: 10})", "at least 200"),
    ] {
        let message = run(&data(code)).expect_err(code);
        assert!(message.contains(said), "{code}: {message}");
    }
}
