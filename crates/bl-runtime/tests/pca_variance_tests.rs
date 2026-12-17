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

/// The same table in R:
/// `outer(0:(n-1), 0:(p-1), function(i, j) sin((i+1)*(j+1)*0.7391 + i*i*0.31) + ((i*7+j*13) %% 11)*0.1)`
fn made_up(samples: usize, features: usize) -> Vec<Vec<f64>> {
    (0..samples)
        .map(|i| {
            (0..features)
                .map(|j| {
                    let wave =
                        ((i + 1) as f64 * (j + 1) as f64 * 0.7391 + (i * i) as f64 * 0.31).sin();
                    wave + ((i * 7 + j * 13) % 11) as f64 * 0.1
                })
                .collect()
        })
        .collect()
}

/// Components 1, 2, 3 and 5 of R 4.5.2's `prcomp`: the variance, the second
/// sample's score and the fourth feature's loading, both without their sign.
/// The variances are close together, so stopping early shows. The last two
/// tables are solved by `leading_eigen`, the others whole.
#[test]
fn pca_is_prcomp_for_tall_and_wide_tables() {
    type Case = (usize, usize, [f64; 4], [f64; 4], [f64; 4]);
    let cases: [Case; 4] = [
        (
            60,
            12,
            [1.0689724993, 0.9223381994, 0.8389653715, 0.6969441123],
            [1.20095194, 0.31088409, 0.82619220, 0.16944663],
            [0.16960040, 0.15467765, 0.31507163, 0.26005911],
        ),
        (
            8,
            30,
            [3.7542667454, 3.4470174566, 3.0956483800, 2.1567954673],
            [3.29092093, 1.22855605, 1.38081323, 0.21065769],
            [0.01540792, 0.08590493, 0.00836371, 0.06356171],
        ),
        (
            260,
            230,
            [9.1875448654, 7.7914655776, 4.6989769410, 4.5758100033],
            [3.41673454, 2.41519536, 0.95178678, 0.40533021],
            [0.03577377, 0.06195767, 0.06397007, 0.05038601],
        ),
        (
            230,
            260,
            [9.9309258949, 9.2058379768, 5.5041161240, 5.1922644146],
            [3.22335371, 3.31161720, 0.05274067, 0.27300390],
            [0.01702028, 0.06846137, 0.00476700, 0.07959787],
        ),
    ];
    for (samples, features, variance, score, loading) in cases {
        let pca = bl_core::bio_core::stats_ops::principal_component_analysis(
            &made_up(samples, features),
            5,
        )
        .unwrap();
        for (n, k) in [0, 1, 2, 4].into_iter().enumerate() {
            let near = |got: f64, want: f64, what: &str| {
                assert!(
                    (got - want).abs() < 2e-8,
                    "{samples} x {features}, component {k}: {what} {got}, R has {want}"
                )
            };
            near(pca.explained_variance[k], variance[n], "variance");
            near(pca.transformed_data[1][k].abs(), score[n], "score");
            near(pca.components[k][3].abs(), loading[n], "loading");
        }
    }
}

#[test]
fn pca_gives_the_same_fields_for_a_matrix_and_a_list() {
    for input in [ROWS.to_string(), format!("matrix({ROWS})")] {
        let Value::Record(pca) = eval(&format!("pca({input}, 2)")) else {
            panic!("not a record")
        };
        for (field, rows) in [("scores", 8), ("loadings", 4), ("mean", 4)] {
            match pca.get(field) {
                Some(Value::List(items)) => assert_eq!(items.len(), rows, "{input}: {field}"),
                other => panic!("{input}: {field} is {other:?}"),
            }
        }
    }
}

#[test]
fn components_that_explain_nothing_are_still_unit_vectors_across_the_others() {
    let rows = vec![vec![1.0, 2.0, 0.0, 1.0], vec![3.0, 6.0, 0.0, 1.0]];
    let pca = bl_core::bio_core::stats_ops::principal_component_analysis(&rows, 4).unwrap();
    assert!((pca.explained_variance[0] - 10.0).abs() < 1e-12);
    assert_eq!(&pca.explained_variance[1..], &[0.0, 0.0, 0.0]);
    for (i, a) in pca.components.iter().enumerate() {
        for (j, b) in pca.components.iter().enumerate() {
            let product: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
            let want = if i == j { 1.0 } else { 0.0 };
            assert!((product - want).abs() < 1e-12, "{i} and {j}: {product}");
        }
    }
    let message =
        bl_core::bio_core::stats_ops::principal_component_analysis(&[vec![1.0, 2.0], vec![3.0]], 1)
            .unwrap_err();
    assert!(message.contains("row 2 has 1"), "{message}");
}

#[test]
fn all_components_of_a_larger_table_explain_all_of_it() {
    let rows = made_up(240, 210);
    let pca = bl_core::bio_core::stats_ops::principal_component_analysis(&rows, 210).unwrap();
    let all: f64 = pca.explained_variance_ratio.iter().sum();
    assert!((all - 1.0).abs() < 1e-10, "{all}");
    // The scores and the components give the table back.
    for (i, row) in rows.iter().enumerate() {
        for (j, want) in row.iter().enumerate() {
            let sum: f64 = (0..210)
                .map(|k| pca.transformed_data[i][k] * pca.components[k][j])
                .sum();
            assert!((sum + pca.mean[j] - want).abs() < 1e-9, "row {i}, {j}");
        }
    }
}
