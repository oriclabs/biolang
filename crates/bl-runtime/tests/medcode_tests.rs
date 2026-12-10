//! Medical coding: ICD-10 helpers, the Charlson and Elixhauser indices
//! against R's comorbidity package, and ATC levels.

use bl_core::value::{RecordMap, Table, Value};
use bl_runtime::medcode::call_medcode_builtin;

fn call(name: &str, args: Vec<Value>) -> Value {
    call_medcode_builtin(name, args).unwrap()
}

fn s(text: &str) -> Value {
    Value::Str(text.into())
}

fn list(items: &[&str]) -> Value {
    Value::List(items.iter().map(|t| s(t)).collect::<Vec<_>>().into())
}

fn options(pairs: &[(&str, Value)]) -> Value {
    let mut map = RecordMap::new();
    for (k, v) in pairs {
        map.insert((*k).into(), v.clone());
    }
    Value::Record(map.into())
}

fn field(record: &Value, key: &str) -> Value {
    match record {
        Value::Record(map) => map.get(key).cloned().unwrap_or(Value::Nil),
        other => panic!("expected Record, got {other:?}"),
    }
}

#[test]
fn icd_normalize_cleans_and_dots_codes() {
    assert_eq!(call("icd_normalize", vec![s(" e119 ")]), s("E11.9"));
    assert_eq!(call("icd_normalize", vec![s("E11.9")]), s("E11.9"));
    assert_eq!(call("icd_normalize", vec![s("i10")]), s("I10"));
    assert_eq!(call("icd_normalize", vec![s("S72.001A")]), s("S72.001A"));
    assert_eq!(
        call(
            "icd_normalize",
            vec![s("E11.9"), options(&[("dot", Value::Bool(false))])]
        ),
        s("E119")
    );
    // Not ICD-10: nil, so the bad codes can be found and counted.
    assert_eq!(call("icd_normalize", vec![s("250.00")]), Value::Nil);
    assert_eq!(call("icd_normalize", vec![s("E1")]), Value::Nil);
    assert_eq!(
        call("icd_normalize", vec![list(&["c349", "x"])]),
        Value::List(vec![s("C34.9"), Value::Nil].into())
    );
}

#[test]
fn icd_chapter_names_the_chapter() {
    let chapter = call("icd_chapter", vec![s("E11.9")]);
    assert_eq!(field(&chapter, "chapter"), Value::Int(4));
    assert_eq!(field(&chapter, "roman"), s("IV"));
    assert_eq!(
        field(&chapter, "title"),
        s("Endocrine, nutritional and metabolic diseases")
    );
    // Boundaries that split a letter.
    assert_eq!(
        field(&call("icd_chapter", vec![s("D48.1")]), "chapter"),
        Value::Int(2)
    );
    assert_eq!(
        field(&call("icd_chapter", vec![s("D50.0")]), "chapter"),
        Value::Int(3)
    );
    assert_eq!(
        field(&call("icd_chapter", vec![s("H59")]), "chapter"),
        Value::Int(7)
    );
    assert_eq!(
        field(&call("icd_chapter", vec![s("H60")]), "chapter"),
        Value::Int(8)
    );
    assert_eq!(
        field(&call("icd_chapter", vec![s("O9A.1")]), "chapter"),
        Value::Int(15)
    );
    assert_eq!(
        field(&call("icd_chapter", vec![s("T81.4")]), "chapter"),
        Value::Int(19)
    );
    assert_eq!(
        field(&call("icd_chapter", vec![s("U07.1")]), "chapter"),
        Value::Int(22)
    );
    assert_eq!(call("icd_chapter", vec![s("nonsense")]), Value::Nil);
}

#[test]
fn icd_match_takes_prefixes_and_ranges() {
    let diabetes = list(&["E10", "E11"]);
    assert_eq!(
        call("icd_match", vec![s("E11.65"), diabetes.clone()]),
        Value::Bool(true)
    );
    assert_eq!(
        call("icd_match", vec![s("E12.0"), diabetes]),
        Value::Bool(false)
    );
    let ihd = s("I20-I25");
    assert_eq!(
        call("icd_match", vec![s("I25.10"), ihd.clone()]),
        Value::Bool(true)
    );
    assert_eq!(
        call("icd_match", vec![s("I26.0"), ihd.clone()]),
        Value::Bool(false)
    );
    // Ranges on subcodes compare at the bounds' length.
    let some = s("E11.0-E11.5");
    assert_eq!(
        call("icd_match", vec![s("E11.52"), some.clone()]),
        Value::Bool(true)
    );
    assert_eq!(
        call("icd_match", vec![s("E11.6"), some.clone()]),
        Value::Bool(false)
    );
    assert_eq!(call("icd_match", vec![s("E11"), some]), Value::Bool(false));
    assert_eq!(
        call(
            "icd_match",
            vec![list(&["I21.0", "J45", "bad"]), list(&["I21*", "J4"])]
        ),
        Value::List(vec![Value::Bool(true), Value::Bool(true), Value::Bool(false)].into())
    );
    assert!(call_medcode_builtin("icd_match", vec![s("I21"), s("I25-I20")]).is_err());
}

/// Every 3-character category and every 4-character code under it, each
/// on its own, gives exactly the conditions R's comorbidity gives
/// (fixtures/comorbidity/generate.R wrote the reference).
#[test]
fn comorbidity_maps_match_r_on_every_code() {
    for (func, fixture) in [
        (
            "charlson_index",
            include_str!("fixtures/comorbidity/charlson_icd10_quan.txt"),
        ),
        (
            "elixhauser_index",
            include_str!("fixtures/comorbidity/elixhauser_icd10_quan.txt"),
        ),
    ] {
        let expected: std::collections::HashMap<&str, &str> = fixture
            .lines()
            .filter_map(|line| line.trim().split_once(' '))
            .collect();
        let mut mismatches = Vec::new();
        for letter in 'A'..='Z' {
            for number in 0..100 {
                let category = format!("{letter}{number:02}");
                let mut codes = vec![category.clone()];
                codes.extend((0..10).map(|d| format!("{category}{d}")));
                for code in codes {
                    let result = call(
                        func,
                        vec![
                            list(&[code.as_str()]),
                            options(&[("hierarchy", Value::Bool(false))]),
                        ],
                    );
                    let Value::List(found) = field(&result, "conditions") else {
                        panic!("conditions is a List")
                    };
                    let found: Vec<String> = found.iter().map(|v| v.to_string()).collect();
                    let want = expected.get(code.as_str()).copied().unwrap_or("");
                    if found.join(",") != want {
                        mismatches.push(format!("{code}: bl [{}] R [{want}]", found.join(",")));
                    }
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "{func}: {} codes differ from R:\n{}",
            mismatches.len(),
            mismatches
                .iter()
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

fn patients() -> Value {
    let rows = [
        (1, "I21.4"),
        (1, "E11.9"),
        (1, "E11.22"),
        (2, "K70.30"),
        (2, "K72.10"),
        (2, "C18.9"),
        (3, "C78.00"),
        (3, "C34.90"),
        (4, "I10"),
        (4, "I13.0"),
        (4, "F32.9"),
        (4, "F10.20"),
        (5, "Z00.00"),
        (6, "E66.01"),
        (6, "F11.20"),
        (6, "D50.0"),
    ];
    Value::Table(Table::new(
        vec!["patient".into(), "dx".into()],
        rows.iter()
            .map(|(id, code)| vec![Value::Int(*id), s(code)])
            .collect(),
    ))
}

fn scores(func: &str, weights: &str, hierarchy: bool) -> Vec<i64> {
    let result = call(
        func,
        vec![
            patients(),
            options(&[
                ("id", s("patient")),
                ("code", s("dx")),
                ("weights", s(weights)),
                ("hierarchy", Value::Bool(hierarchy)),
            ]),
        ],
    );
    let Value::Table(table) = result else {
        panic!("expected Table")
    };
    let col = table.col_index("score").unwrap();
    table
        .rows
        .iter()
        .map(|row| match row[col] {
            Value::Int(n) => n,
            ref other => panic!("{other:?}"),
        })
        .collect()
}

/// Scores per patient from comorbidity::score(), with assign0 TRUE (the
/// hierarchy) and FALSE.
#[test]
fn comorbidity_scores_match_r() {
    let charlson = "charlson_index";
    assert_eq!(scores(charlson, "charlson", true), [3, 5, 6, 1, 0, 0]);
    assert_eq!(scores(charlson, "quan", true), [1, 6, 6, 2, 0, 0]);
    assert_eq!(scores(charlson, "none", true), [2, 2, 1, 1, 0, 0]);
    assert_eq!(scores(charlson, "charlson", false), [4, 6, 8, 1, 0, 0]);
    assert_eq!(scores(charlson, "quan", false), [1, 8, 8, 2, 0, 0]);
    assert_eq!(scores(charlson, "none", false), [3, 3, 2, 1, 0, 0]);
    let elix = "elixhauser_index";
    assert_eq!(scores(elix, "vw", true), [0, 15, 12, 4, 0, -13]);
    assert_eq!(scores(elix, "none", true), [1, 3, 1, 4, 0, 3]);
    assert_eq!(scores(elix, "vw", false), [0, 15, 16, 4, 0, -13]);
    assert_eq!(scores(elix, "none", false), [2, 3, 2, 5, 0, 3]);
}

#[test]
fn one_patients_codes_give_a_record() {
    let result = call("charlson_index", vec![list(&["I21.4", "E11.9", "E11.22"])]);
    assert_eq!(field(&result, "score"), Value::Int(3));
    assert_eq!(field(&result, "mi"), Value::Bool(true));
    // The hierarchy drops uncomplicated diabetes once complicated is present.
    assert_eq!(field(&result, "diab"), Value::Bool(false));
    assert_eq!(field(&result, "diabwc"), Value::Bool(true));
    assert_eq!(field(&result, "conditions"), list(&["mi", "diabwc"]));
    let table = call(
        "charlson_index",
        vec![
            patients(),
            options(&[("id", s("patient")), ("code", s("dx"))]),
        ],
    );
    let Value::Table(table) = table else { panic!() };
    assert_eq!(table.columns[0], "patient");
    assert_eq!(table.columns.last().unwrap(), "score");
    assert_eq!(table.rows.len(), 6);
    assert!(call_medcode_builtin("charlson_index", vec![patients()]).is_err());
    assert!(call_medcode_builtin(
        "elixhauser_index",
        vec![list(&["I10"]), options(&[("weights", s("quan"))])]
    )
    .is_err());
}

#[test]
fn atc_level_truncates_to_a_level() {
    let code = s("N02BE01");
    let level = |l: i64| call("atc_level", vec![code.clone(), Value::Int(l)]);
    assert_eq!(level(1), s("N"));
    assert_eq!(level(2), s("N02"));
    assert_eq!(level(3), s("N02B"));
    assert_eq!(level(4), s("N02BE"));
    assert_eq!(level(5), s("N02BE01"));
    assert_eq!(call("atc_level", vec![s("n02b"), Value::Int(3)]), s("N02B"));
    // Too short for the level, or not ATC: nil.
    assert_eq!(call("atc_level", vec![s("N02"), Value::Int(4)]), Value::Nil);
    assert_eq!(
        call("atc_level", vec![s("E11.9"), Value::Int(1)]),
        Value::Nil
    );
    assert!(call_medcode_builtin("atc_level", vec![code, Value::Int(6)]).is_err());
}
