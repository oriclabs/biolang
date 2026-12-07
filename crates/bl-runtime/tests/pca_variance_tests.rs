//! `explained_variance_ratio` is each component's share of the *total*
//! variance, as R's `summary(prcomp(m))` and scikit-learn report it. It used
//! to be the share of the components requested, so it always summed to 1 and
//! asking for two components of a four-column matrix claimed they explained
//! everything. Reference values are from R 4.6 `prcomp(m)$sdev^2 / sum(...)`.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn eval(code: &str) -> Value {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let result = Parser::new(tokens).parse().unwrap();
    let mut interp = Interpreter::new();
    interp.run(&result.program).unwrap()
}

const ROWS: &str = "[[2.5, 2.4, 1.0, 0.3], [0.5, 0.7, 3.1, 0.8], [2.2, 2.9, 0.4, 1.1], [1.9, 2.2, 2.2, 0.2], [3.1, 3.0, 1.5, 0.9], [2.3, 2.7, 0.9, 1.4], [2.0, 1.6, 2.8, 0.5], [1.0, 1.1, 1.7, 0.6]]";

const R_RATIOS: [f64; 2] = [0.7878766762, 0.1504892799];

fn ratios(value: Value) -> Vec<f64> {
    let Value::List(items) = value else {
        panic!("not a list: {value:?}")
    };
    items
        .iter()
        .map(|item| match item {
            Value::Float(x) => *x,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn assert_matches_r(got: &[f64]) {
    assert_eq!(got.len(), 2, "{got:?}");
    for (got, want) in got.iter().zip(R_RATIOS) {
        assert!((got - want).abs() < 1e-6, "got {got}, R gives {want}");
    }
}

#[test]
fn matrix_pca_ratios_are_shares_of_the_total_variance() {
    let code = format!("pca(matrix({ROWS}), 2).explained_variance_ratio");
    assert_matches_r(&ratios(eval(&code)));
}

#[test]
fn list_pca_ratios_are_shares_of_the_total_variance() {
    let code = format!("pca({ROWS}, 2).explained_variance_ratio");
    assert_matches_r(&ratios(eval(&code)));
}

#[test]
fn bio_core_pca_ratios_are_shares_of_the_total_variance() {
    let rows: Vec<Vec<f64>> = vec![
        vec![2.5, 2.4, 1.0, 0.3],
        vec![0.5, 0.7, 3.1, 0.8],
        vec![2.2, 2.9, 0.4, 1.1],
        vec![1.9, 2.2, 2.2, 0.2],
        vec![3.1, 3.0, 1.5, 0.9],
        vec![2.3, 2.7, 0.9, 1.4],
        vec![2.0, 1.6, 2.8, 0.5],
        vec![1.0, 1.1, 1.7, 0.6],
    ];
    let result = bl_core::bio_core::stats_ops::principal_component_analysis(&rows, 2).unwrap();
    assert_matches_r(&result.explained_variance_ratio);
}
