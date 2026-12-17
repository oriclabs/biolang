//! Population genetics and GWAS values checked against R.
//!
//! The expected numbers come from R 4.6: `pchisq` for the Hardy-Weinberg
//! p-value, `cor(a, b)^2` for r-squared, `qchisq` for genomic inflation and
//! Tajima's (1989) formula written out.

use bl_core::value::Value;

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.to_string())?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.to_string())?;
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.to_string())
}

fn number(code: &str) -> f64 {
    match run(code).unwrap() {
        Value::Float(value) => value,
        Value::Int(value) => value as f64,
        other => panic!("expected a number from {code}, got {other:?}"),
    }
}

fn close(actual: f64, expected: f64) {
    let tolerance = 1e-9_f64.max(expected.abs() * 1e-8);
    assert!(
        (actual - expected).abs() <= tolerance,
        "got {actual}, R gives {expected}"
    );
}

#[test]
fn hardy_weinberg_p_value_matches_pchisq() {
    close(number("hwe_test(300, 500, 200)[0].chi2"), 0.102030405061);
    close(number("hwe_test(300, 500, 200)[0].pvalue"), 0.74940654105);
    close(number("hwe_test(298, 489, 213)[0].pvalue"), 0.637907263782);
    // Far in the tail the old approximation was out by a factor of ten.
    close(number("hwe_test(10, 5, 40)[0].pvalue"), 3.86938250674e-08);
    // Counts in exact equilibrium: no evidence against it at all.
    close(number("hwe_test(360, 480, 160)[0].pvalue"), 1.0);
}

#[test]
fn genomic_inflation_matches_r() {
    for name in ["lambda_gc", "genomic_inflation"] {
        close(
            number(&format!(
                "{name}([0.01, 0.2, 0.5, 0.7, 0.9, 0.04, 0.33, 0.000000001, 0.061])"
            )),
            3.61011853895,
        );
    }
}

#[test]
fn ld_r2_of_haplotypes_is_the_squared_correlation() {
    close(
        number("ld_r2([0, 1, 1, 0, 0, 1, 1, 0, 1, 0], [0, 1, 1, 0, 0, 0, 1, 0, 1, 1])"),
        0.36,
    );
}

#[test]
fn ld_r2_refuses_genotype_dosages() {
    // 0/1/2 genotypes are not haplotypes; the result used to be a
    // meaningless number capped at 1.
    let error = run("ld_r2([0, 1, 1, 2, 0, 1, 2, 0], [0, 1, 1, 2, 0, 1, 1, 0])").unwrap_err();
    assert!(error.contains("0 or 1"), "{error}");
}

#[test]
fn tajima_d_matches_the_formula_in_r() {
    close(
        number("tajima_d([19, 36, 0, 51, 19, 0], 20)"),
        -1.20570574182,
    );
}

#[test]
fn nucleotide_diversity_is_mean_pairwise_difference_per_site() {
    close(
        number("nucleotide_diversity([\"ACGTACGTAC\", \"ACGTACGTAT\", \"ACGAACGTAC\", \"TCGTACGTAC\", \"ACGTACGTAC\"])"),
        0.12,
    );
}

const SMALL_GROUPS: &str = "[[0.81, 0.74, 0.69, 0.52, 0.61, 0.48], [0.30, 0.42, 0.35, 0.39, 0.44, 0.31], [0.92, 0.88, 0.95, 0.60, 0.71, 0.55]]";

/// R: `t.test(a, b)` (Welch) on three samples a side. The p-value used to
/// come from a normal curve, which at these sample sizes reported 1.6e-7
/// where the t distribution gives 0.0136.
#[test]
fn methylation_and_protein_t_tests_use_the_t_distribution() {
    let expected = [0.0157845936942, 0.673699341417, 0.0135825147764];
    for function in ["differential_methylation", "protein_ttest"] {
        for (row, p) in expected.iter().enumerate() {
            close(
                number(&format!(
                    "{function}({SMALL_GROUPS}, [0, 1, 2], [3, 4, 5])[{row}].p_value"
                )),
                *p,
            );
        }
    }
    close(
        number(&format!(
            "differential_methylation({SMALL_GROUPS}, [0, 1, 2], [3, 4, 5])[0].t_stat"
        )),
        4.04979338316,
    );
}

/// R: `hierfstat::wc(data, diploid = FALSE)$FST` on the same allele counts.
#[test]
fn fst_matches_hierfstat() {
    let pairs = "fn pairs(ac, n) { map(ac, |c| [c, n]) }\n";
    close(
        number(&format!("{pairs}fst_weir_cockerham(pairs([45, 12, 89, 3, 67], 200), pairs([78, 5, 92, 8, 34], 200))")),
        0.0338319504499,
    );
    close(
        number(&format!(
            "{pairs}fst_weir_cockerham(pairs([10, 30, 22], 40), pairs([31, 12, 25], 60))"
        )),
        0.217840719489,
    );
    // Two samples from what is in effect one population: the estimate is
    // slightly negative. Forcing it to 0 biases any average of estimates.
    close(
        number(&format!(
            "{pairs}fst_weir_cockerham(pairs([20, 31, 9], 50), pairs([21, 30, 10], 50))"
        )),
        -0.0194424773064,
    );
}

/// R: `pegas::tajima.test` and `pegas::nuc.div` on six aligned sequences
/// with three variable sites.
#[test]
fn tajima_d_and_diversity_match_pegas() {
    close(number("tajima_d([5, 8, 8], 6)"), 0.338388809447);
    close(
        number("nucleotide_diversity([\"ACGTACGTAC\", \"ACGTACGTAT\", \"ACGAACGTAC\", \"TCGTACGTAC\", \"ACGTACGTAC\", \"ACGAACGTAT\"])"),
        0.14,
    );
}
