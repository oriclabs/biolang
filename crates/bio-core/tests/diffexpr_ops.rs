use bio_core::diffexpr_ops::*;

#[test]
fn test_diff_expr() {
    // 3 genes, 6 samples (3 per group)
    let counts = vec![
        vec![10.0, 12.0, 11.0, 50.0, 48.0, 52.0], // significantly different
        vec![20.0, 21.0, 19.0, 20.0, 22.0, 18.0], // not different
        vec![5.0, 6.0, 4.0, 100.0, 95.0, 105.0],  // very different
    ];
    let groups = vec![0, 0, 0, 1, 1, 1];
    let names = vec!["GENE_A".into(), "GENE_B".into(), "GENE_C".into()];

    let results = diff_expr(&counts, &groups, Some(&names));
    assert_eq!(results.len(), 3);

    // GENE_A should have significant fold change
    assert!(results[0].log2fc.abs() > 1.0);
    // GENE_B should have small fold change
    assert!(results[1].log2fc.abs() < 0.5);
}

#[test]
fn test_normal_cdf() {
    // Access normal_cdf indirectly through diff_expr behavior
    // The module's normal_cdf is private, so we test it through diff_expr
    // Test that diff_expr returns reasonable p-values
    let counts = vec![
        vec![10.0, 10.0, 10.0, 10.0, 10.0, 10.0], // identical groups
    ];
    let groups = vec![0, 0, 0, 1, 1, 1];
    let results = diff_expr(&counts, &groups, None);
    assert_eq!(results.len(), 1);
    // p-value should be high (not significant) for identical groups
    assert!(results[0].pvalue > 0.5);
}

fn pvalue(a: &[f64], b: &[f64]) -> f64 {
    let row: Vec<f64> = a.iter().chain(b).copied().collect();
    let mut groups = vec![0; a.len()];
    groups.extend(vec![1; b.len()]);
    diff_expr(&[row], &groups, None)[0].pvalue
}

/// Reference values are SciPy's `ttest_ind(a, b, equal_var=False)`.
#[test]
fn small_sample_p_values_come_from_the_t_distribution() {
    let shift = 3.0 * (2.0f64 / 3.0).sqrt();
    // t = 3 on 4 degrees of freedom. The normal approximation says 0.0027.
    let p = pvalue(&[0.0, 1.0, 2.0], &[shift, 1.0 + shift, 2.0 + shift]);
    assert!((p - 0.039941968071718854).abs() < 1e-9, "{p}");

    // Unequal variances: Welch-Satterthwaite gives 2.94 degrees of freedom.
    let p = pvalue(&[10.0, 12.0, 11.0], &[50.0, 48.0, 52.0]);
    assert!((p - 9.234389714073774e-05).abs() < 1e-10, "{p}");

    let p = pvalue(&[20.0, 21.0, 19.0], &[20.0, 22.0, 18.0]);
    assert!((p - 1.0).abs() < 1e-12, "{p}");
}

#[test]
fn a_gene_that_cannot_be_tested_has_no_p_value() {
    // Both groups constant but different: the statistic is undefined, and
    // "not significant" would be the wrong thing to report.
    let results = diff_expr(
        &[
            vec![5.0, 5.0, 5.0, 9.0, 9.0, 9.0],
            vec![10.0, 12.0, 11.0, 50.0, 48.0, 52.0],
        ],
        &[0, 0, 0, 1, 1, 1],
        None,
    );
    assert!(results[0].pvalue.is_nan());
    assert!(results[0].padj.is_nan());
    // The untestable gene does not count towards the correction of the other.
    assert!((results[1].padj - results[1].pvalue).abs() < 1e-15);

    // One sample in a group: no variance to estimate.
    assert!(pvalue(&[1.0], &[2.0, 3.0, 4.0]).is_nan());
}

#[test]
fn identical_constant_groups_are_not_different() {
    assert_eq!(pvalue(&[7.0, 7.0, 7.0], &[7.0, 7.0, 7.0]), 1.0);
}
