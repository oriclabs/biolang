//! The outbreak tools against R.
//!
//! Every expected value is from `fixtures/outbreak/`: `weeks.csv` and
//! `reference.txt` were written by `make_reference.R` with R 4.6.1 and
//! lubridate 1.9.5. None was produced by BioLang.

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

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/outbreak/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn line_list() -> String {
    format!("let d = read_csv(\"{}\")\n", fixture("line_list.csv"))
}

fn list(value: Value, what: &str) -> Vec<Value> {
    match value {
        Value::List(items) => items.iter().cloned().collect(),
        other => panic!("{what}: not a list: {other}"),
    }
}

fn ints(code: &str) -> Vec<i64> {
    list(run(code), code)
        .into_iter()
        .map(|v| match v {
            Value::Int(n) => n,
            other => panic!("{code}: not an integer: {other}"),
        })
        .collect()
}

fn strs(code: &str) -> Vec<String> {
    list(run(code), code)
        .into_iter()
        .map(|v| v.to_string())
        .collect()
}

fn error_of(code: &str) -> String {
    match run(&format!("try {{ {code} }} catch e {{ str(e) }}")) {
        Value::Str(message) => message.to_string(),
        other => panic!("{code}: expected an error, got {other}"),
    }
}

// --- epi_week: every day from 2014-12-20 to 2026-01-10 ------------------------

#[test]
fn epi_weeks_match_lubridate_on_every_day_across_eleven_new_years() {
    let csv = std::fs::read_to_string(fixture("weeks.csv")).expect("weeks.csv");
    let rows: Vec<Vec<String>> = csv
        .lines()
        .skip(1)
        .map(|line| {
            line.split(',')
                .map(|f| f.trim_matches('"').to_string())
                .collect()
        })
        .collect();
    assert_eq!(rows.len(), 4040);
    let path = fixture("weeks.csv");
    for (system, year, week, start) in [("iso", 1, 2, 3), ("mmwr", 4, 5, 6)] {
        let code = format!(
            "read_csv(\"{path}\") |> col_values(\"date\") |> map(|d| epi_week(d, \"{system}\"))"
        );
        let got = list(run(&code), &code);
        for (row, value) in rows.iter().zip(&got) {
            let Value::Record(record) = value else {
                panic!("{system} {}: not a record", row[0])
            };
            let field = |name: &str| record.get(name).expect(name).to_string();
            let expected_label = format!("{}-W{:0>2}", row[year], row[week]);
            assert_eq!(
                (field("year"), field("week"), field("start"), field("label")),
                (
                    row[year].clone(),
                    row[week].clone(),
                    row[start].clone(),
                    expected_label
                ),
                "{system} week of {}",
                row[0]
            );
        }
    }
}

#[test]
fn iso_is_the_default_week_system() {
    assert_eq!(
        run("epi_week(\"2021-01-03\").label").to_string(),
        "2020-W53"
    );
    assert_eq!(
        run("epi_week(\"2021-01-03\", \"cdc\").label").to_string(),
        "2021-W01"
    );
    assert_eq!(run("epi_week(nil)"), Value::Nil);
}

// --- age_group: cut(age, c(0, 5, 15, 45, 65, Inf), right = FALSE) -------------

#[test]
fn age_groups_match_cut() {
    let groups = format!(
        "{}let g = age_group(col_values(d, \"age\"), [0, 5, 15, 45, 65])\n",
        line_list()
    );
    let counts = ints(&format!(
        "{groups}map([\"0-4\", \"5-14\", \"15-44\", \"45-64\", \"65+\"], |label| len(filter(g, |x| x == label)))"
    ));
    assert_eq!(counts, [8, 11, 48, 36, 35]);
    assert_eq!(
        ints(&format!("{groups}[len(filter(g, |x| x == nil))]")),
        [2]
    );
    // The last six ages are 4.99, 5, 14.5, 15, 64.9 and 65: each bound
    // opens its own group.
    let tail = strs(&format!("{groups}slice(g, len(g) - 6, len(g))"));
    assert_eq!(tail, ["0-4", "5-14", "5-14", "15-44", "45-64", "65+"]);
}

#[test]
fn age_groups_take_labels_and_single_ages() {
    assert_eq!(
        run("age_group(70, [0, 18, 65], [\"child\", \"adult\", \"older adult\"])").to_string(),
        "older adult"
    );
    assert_eq!(run("age_group(17.9, [18, 65])"), Value::Nil);
    assert_eq!(run("age_group(nil, [0, 18])"), Value::Nil);
}

// --- epi_curve ---------------------------------------------------------------

#[test]
fn a_daily_curve_has_every_day_including_the_empty_ones() {
    let curve = format!("{}let c = epi_curve(d, \"onset\")\n", line_list());
    assert_eq!(
        ints(&format!("{curve}col_values(c, \"count\")")),
        [2, 2, 9, 7, 8, 14, 12, 10, 13, 18, 11, 10, 3, 4, 1, 3, 3, 0, 4, 1, 1, 0, 0, 0, 0, 1]
    );
    assert_eq!(
        strs(&format!("{curve}col_values(c, \"start\")"))[0],
        "2025-12-20"
    );
}

#[test]
fn a_weekly_curve_matches_r() {
    let curve = format!(
        "{}let c = epi_curve(d, \"onset\", {{interval: \"week\"}})\n",
        line_list()
    );
    assert_eq!(
        strs(&format!("{curve}col_values(c, \"start\")")),
        [
            "2025-12-15",
            "2025-12-22",
            "2025-12-29",
            "2026-01-05",
            "2026-01-12"
        ]
    );
    assert_eq!(
        strs(&format!("{curve}col_values(c, \"label\")")),
        ["2025-W51", "2025-W52", "2026-W01", "2026-W02", "2026-W03"]
    );
    assert_eq!(
        ints(&format!("{curve}col_values(c, \"count\")")),
        [4, 73, 50, 9, 1]
    );
}

#[test]
fn a_curve_by_group_has_a_column_per_group_and_a_total() {
    let curve = format!(
        "{}let c = epi_curve(d, \"onset\", {{interval: \"week\", group: \"sex\"}})\n",
        line_list()
    );
    assert_eq!(
        strs(&format!("{curve}colnames(c)")),
        ["start", "label", "female", "male", "total"]
    );
    assert_eq!(
        ints(&format!("{curve}col_values(c, \"female\")")),
        [2, 37, 31, 3, 0]
    );
    assert_eq!(
        ints(&format!("{curve}col_values(c, \"male\")")),
        [2, 36, 19, 6, 1]
    );
    assert_eq!(
        ints(&format!("{curve}col_values(c, \"total\")")),
        [4, 73, 50, 9, 1]
    );
}

#[test]
fn monthly_curves_and_a_wider_range() {
    // Dec 20-31 and Jan 1-14 of the daily counts above.
    let monthly = format!(
        "{}let c = epi_curve(d, \"onset\", {{interval: \"month\", from: \"2025-11-03\"}})
",
        line_list()
    );
    assert_eq!(
        ints(&format!("{monthly}col_values(c, \"count\")")),
        [0, 116, 21]
    );
    assert_eq!(
        strs(&format!("{monthly}col_values(c, \"label\")")),
        ["2025-11", "2025-12", "2026-01"]
    );
}

// --- attack_rates ------------------------------------------------------------

fn close(what: &str, got: &Value, want: f64, tolerance: f64) {
    let got = match got {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        other => panic!("{what}: not a number: {other}"),
    };
    let scale = want.abs().max(f64::MIN_POSITIVE);
    assert!(
        (got - want).abs() <= tolerance * scale,
        "{what}: BioLang {got:e}, R {want:e}"
    );
}

#[test]
fn attack_rate_tables_match_r() {
    let table = format!(
        "{}attack_rates(d, \"ill\", [\"chicken\", \"salad\", \"cake\", \"wine\"])",
        line_list()
    );
    let Value::Table(t) = run(&table) else {
        panic!("not a table")
    };
    // (a, b, c, d), attack rates, RR with its interval, Fisher's p.
    let expected: [(&str, [f64; 4], [f64; 3], f64); 4] = [
        (
            "chicken",
            [38.0, 34.0, 41.0, 25.0],
            [
                0.84959349593495936,
                0.63667926130604524,
                1.13370915656073112,
            ],
            0.30373663631985853,
        ),
        (
            "salad",
            [67.0, 21.0, 14.0, 38.0],
            [2.8279220779220782, 1.7802021500920615, 4.4922669475405144],
            1.735736452279762e-08,
        ),
        (
            "cake",
            [35.0, 26.0, 46.0, 33.0],
            [
                0.98538845331432645,
                0.74045494774021647,
                1.31134298837296148,
            ],
            1.0,
        ),
        // Nobody who skipped the wine fell ill: half is added to each cell.
        (
            "wine",
            [81.0, 26.0, 0.0, 33.0],
            [
                51.3148148148148167,
                3.2691411622380779,
                805.4746151359283886,
            ],
            3.1330641685036418e-16,
        ),
    ];
    for (row, (name, [a, b, c, d], [rr, lower, upper], p)) in t.rows.iter().zip(expected) {
        let get = |column: &str| &row[t.col_index(column).expect(column)];
        assert_eq!(get("exposure").to_string(), name);
        close(name, get("exposed_ill"), a, 0.0);
        close(name, get("exposed_total"), a + b, 0.0);
        close(name, get("unexposed_ill"), c, 0.0);
        close(name, get("unexposed_total"), c + d, 0.0);
        close(name, get("attack_rate_exposed"), a / (a + b), 1e-15);
        close(name, get("attack_rate_unexposed"), c / (c + d), 1e-15);
        close(name, get("risk_ratio"), rr, 1e-12);
        close(name, get("rr_lower"), lower, 1e-12);
        close(name, get("rr_upper"), upper, 1e-12);
        close(name, get("p_value"), p, 1e-9);
    }
}

// --- what is refused ---------------------------------------------------------

#[test]
fn an_impossible_or_foreign_date_is_an_error() {
    let message = error_of("epi_week(\"2025-02-30\")");
    assert!(message.contains("2025-02-30"), "{message}");
    let message = error_of("epi_week(\"20/12/2025\")");
    assert!(message.contains("date_parse"), "{message}");
}

#[test]
fn a_yes_no_column_with_another_answer_names_it() {
    let message = error_of(
        "attack_rates(table({ill: [1, 0], ham: [\"yes\", \"maybe\"]}), \"ill\", [\"ham\"])",
    );
    assert!(
        message.contains("ham") && message.contains("maybe") && message.contains("row 2"),
        "{message}"
    );
}

#[test]
fn unknown_options_are_errors() {
    let message = error_of(&format!(
        "{}epi_curve(d, \"onset\", {{interval: \"fortnight\"}})",
        line_list()
    ));
    assert!(message.contains("fortnight"), "{message}");
    let message = error_of(&format!(
        "{}epi_curve(d, \"onset\", {{groop: \"sex\"}})",
        line_list()
    ));
    assert!(
        message.contains("groop") && message.contains("group"),
        "{message}"
    );
}
