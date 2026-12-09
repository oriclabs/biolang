//! The symmetric eigen solver behind `eigenvalues`, `svd` and matrix `pca`.
//!
//! The QR iteration it replaced shifted by the bottom-right entry, which on
//! [[2, 1], [1, 2]] made the shifted matrix singular and returned [2, 2] for
//! eigenvalues 3 and 1. PCA's power iteration started every component from
//! the same vector, so a second component orthogonal to it came back as 0.

use bio_core::stats_ops::{principal_component_analysis, symmetric_eigen};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-10
}

fn check_decomposition(m: &[Vec<f64>]) {
    let n = m.len();
    let (values, vectors) = symmetric_eigen(m);
    assert_eq!(values.len(), n);
    for w in values.windows(2) {
        assert!(w[0] >= w[1], "eigenvalues not largest first: {values:?}");
    }
    for (k, v) in vectors.iter().enumerate() {
        for i in 0..n {
            let av: f64 = (0..n).map(|j| m[i][j] * v[j]).sum();
            assert!(
                close(av, values[k] * v[i]),
                "A v != lambda v for eigenvalue {}",
                values[k]
            );
        }
        for (l, u) in vectors.iter().enumerate() {
            let dot: f64 = v.iter().zip(u).map(|(a, b)| a * b).sum();
            assert!(
                close(dot, if k == l { 1.0 } else { 0.0 }),
                "vectors not orthonormal"
            );
        }
    }
}

#[test]
fn two_by_two_with_a_singular_shift() {
    let (values, vectors) = symmetric_eigen(&[vec![2.0, 1.0], vec![1.0, 2.0]]);
    assert!(close(values[0], 3.0) && close(values[1], 1.0), "{values:?}");
    let h = 0.5_f64.sqrt();
    assert!(
        close(vectors[0][0], h) && close(vectors[0][1], h),
        "{vectors:?}"
    );
    assert!(close(vectors[1][0].abs(), h) && close(vectors[1][1].abs(), h));
}

#[test]
fn larger_and_repeated_eigenvalues() {
    check_decomposition(&[
        vec![4.0, 1.0, 2.0, 0.5],
        vec![1.0, 3.0, 0.0, 1.5],
        vec![2.0, 0.0, 5.0, -1.0],
        vec![0.5, 1.5, -1.0, 2.0],
    ]);
    // Every vector is an eigenvector of the identity.
    let identity: Vec<Vec<f64>> = (0..3)
        .map(|i| (0..3).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    let (values, _) = symmetric_eigen(&identity);
    assert!(values.iter().all(|&v| close(v, 1.0)));
    check_decomposition(&identity);
    // A rank-one matrix: one nonzero eigenvalue.
    check_decomposition(&[
        vec![1.0, 2.0, 3.0],
        vec![2.0, 4.0, 6.0],
        vec![3.0, 6.0, 9.0],
    ]);
}

#[test]
fn pca_finds_the_second_component() {
    // numpy: PCA().fit(X).explained_variance_ratio_ == [0.8, 0.2]
    let x = vec![
        vec![1.0, 2.0],
        vec![2.0, 1.0],
        vec![3.0, 4.0],
        vec![4.0, 3.0],
    ];
    let result = principal_component_analysis(&x, 2).unwrap();
    assert!(
        close(result.explained_variance_ratio[0], 0.8),
        "{:?}",
        result.explained_variance_ratio
    );
    assert!(
        close(result.explained_variance_ratio[1], 0.2),
        "{:?}",
        result.explained_variance_ratio
    );
    // The covariance is [[5/3, 1], [1, 5/3]], with eigenvalues 8/3 and 2/3.
    assert!(close(result.explained_variance[0], 8.0 / 3.0));
    assert!(close(result.explained_variance[1], 2.0 / 3.0));
}
