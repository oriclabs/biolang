//! Upper tails keep their relative accuracy however small they are.
//!
//! One minus the distribution function is exactly 0 once the tail is below
//! about 1e-16. Expected values are R's with lower.tail = FALSE; see
//! `fixtures/upper_tails.R`.

use bio_core::stats_ops::*;

#[test]
fn upper_tails_agree_with_r_down_to_1e_300() {
    let (mut seen, mut smallest, mut worst) = (0, 1.0f64, 0.0f64);
    for line in include_str!("fixtures/upper_tails.csv").lines().skip(1) {
        let cells: Vec<&str> = line.trim().split(',').collect();
        let v: Vec<f64> = cells[1..].iter().map(|c| c.parse().unwrap()).collect();
        let (x, a, b, want) = (v[0], v[1], v[2], v[3]);
        let got = match cells[0] {
            "normal" => normal_sf(x),
            "t" => students_t_sf(x, a),
            "chisq" => chi_square_sf(x, a as usize),
            "f" => f_distribution_sf(x, a, b),
            "lgamma" => ln_gamma(x),
            other => panic!("{other}"),
        };
        let error = (got - want).abs() / want.abs().max(1e-300);
        // ln gamma is 0 at 1 and crosses it at 2.
        let error = if want == 0.0 { got.abs() } else { error };
        worst = worst.max(error);
        assert!(error < 1e-9, "{line}: got {got:e}, off by {error:e}");
        if cells[0] != "lgamma" {
            smallest = smallest.min(want);
        }
        seen += 1;
    }
    println!("{seen} values, worst {worst:e}, smallest {smallest:e}");
    assert!(seen > 130 && smallest < 1e-280);
}

#[test]
fn the_f_test_of_a_strong_fit_is_not_nought() {
    // F of about 1e5 on 1 and 58 degrees of freedom.
    let x: Vec<Vec<f64>> = (0..60).map(|i| vec![i as f64]).collect();
    let y: Vec<f64> = (0..60)
        .map(|i| 3.0 * i as f64 + ((i * 7919) % 13) as f64 * 0.1)
        .collect();
    let fit = multiple_linear_regression(&y, &x).unwrap();
    assert!(fit.f_p_value > 0.0 && fit.f_p_value < 1e-80, "{fit:?}");
    // With one predictor the F test is the t test.
    assert!((fit.f_p_value / fit.p_values[1] - 1.0).abs() < 1e-9);
    let groups = [x[..20].concat(), x[20..40].concat(), x[40..].concat()];
    let p = anova(&groups).unwrap().p_value;
    assert!(p > 0.0 && p < 1e-20, "{p:e}");
    assert!(welch_anova(&groups).unwrap().p_value > 0.0);
}
