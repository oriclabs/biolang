/// Result of differential expression analysis for a single gene.
#[derive(Debug, Clone)]
pub struct DiffExprResult {
    pub gene: String,
    pub log2fc: f64,
    pub pvalue: f64,
    pub padj: f64,
    pub mean_a: f64,
    pub mean_b: f64,
}

/// Perform differential expression analysis using Welch's t-test.
///
/// - `counts`: rows are genes, columns are samples
/// - `groups`: group assignment for each column (e.g., [0, 0, 0, 1, 1, 1])
/// - `gene_names`: optional names for each gene (row)
///
/// Returns DiffExprResult per gene with log2 fold change, p-value, and BH-adjusted p-value.
pub fn diff_expr(
    counts: &[Vec<f64>],
    groups: &[usize],
    gene_names: Option<&[String]>,
) -> Vec<DiffExprResult> {
    if counts.is_empty() || groups.is_empty() {
        return vec![];
    }

    let n_genes = counts.len();
    let n_samples = groups.len();

    // Separate sample indices by group
    let mut group_a: Vec<usize> = Vec::new();
    let mut group_b: Vec<usize> = Vec::new();
    for (i, &g) in groups.iter().enumerate() {
        if g == 0 {
            group_a.push(i);
        } else {
            group_b.push(i);
        }
    }

    if group_a.is_empty() || group_b.is_empty() {
        return vec![];
    }

    let na = group_a.len() as f64;
    let nb = group_b.len() as f64;

    let mut results = Vec::with_capacity(n_genes);

    for i in 0..n_genes {
        let row = &counts[i];
        if row.len() < n_samples {
            continue;
        }

        let vals_a: Vec<f64> = group_a.iter().map(|&j| row[j]).collect();
        let vals_b: Vec<f64> = group_b.iter().map(|&j| row[j]).collect();

        let mean_a = vals_a.iter().sum::<f64>() / na;
        let mean_b = vals_b.iter().sum::<f64>() / nb;

        let var_a = if na > 1.0 {
            vals_a.iter().map(|x| (x - mean_a).powi(2)).sum::<f64>() / (na - 1.0)
        } else {
            0.0
        };
        let var_b = if nb > 1.0 {
            vals_b.iter().map(|x| (x - mean_b).powi(2)).sum::<f64>() / (nb - 1.0)
        } else {
            0.0
        };

        let pvalue = welch_p_value(mean_a, mean_b, var_a, var_b, na, nb);

        // Log2 fold change (add pseudocount to avoid log(0))
        let pseudo = 1.0;
        let log2fc = ((mean_b + pseudo) / (mean_a + pseudo)).log2();

        let gene_name = gene_names
            .and_then(|names| names.get(i))
            .cloned()
            .unwrap_or_else(|| format!("gene_{i}"));

        results.push(DiffExprResult {
            gene: gene_name,
            log2fc,
            pvalue,
            padj: 0.0, // filled in below
            mean_a,
            mean_b,
        });
    }

    // Benjamini-Hochberg correction
    bh_adjust(&mut results);

    results
}

/// Two-sided p-value of Welch's t-test, or NaN when the test is undefined.
///
/// The reference distribution is Student's t with Welch-Satterthwaite degrees
/// of freedom. With a handful of replicates per group that matters a great
/// deal: at t = 3 on 4 degrees of freedom the true p is 0.040, where the
/// normal distribution says 0.0027.
fn welch_p_value(mean_a: f64, mean_b: f64, var_a: f64, var_b: f64, na: f64, nb: f64) -> f64 {
    // A variance needs two observations.
    if na < 2.0 || nb < 2.0 {
        return f64::NAN;
    }
    let term_a = var_a / na;
    let term_b = var_b / nb;
    let se = (term_a + term_b).sqrt();
    if se <= 1e-10 {
        // No spread in either group. Equal means are simply not different;
        // unequal means leave the statistic undefined, which is not the same
        // as "not significant".
        return if (mean_a - mean_b).abs() <= 1e-10 {
            1.0
        } else {
            f64::NAN
        };
    }
    let t = (mean_a - mean_b) / se;
    let df =
        (term_a + term_b).powi(2) / (term_a.powi(2) / (na - 1.0) + term_b.powi(2) / (nb - 1.0));
    (2.0 * crate::stats_ops::students_t_sf(t.abs(), df)).min(1.0)
}

/// Benjamini-Hochberg p-value adjustment.
///
/// Genes with no p-value (NaN) are left out: they keep NaN and do not count
/// towards the number of tests, as in R's `p.adjust`.
fn bh_adjust(results: &mut [DiffExprResult]) {
    let mut indices: Vec<usize> = (0..results.len())
        .filter(|&i| !results[i].pvalue.is_nan())
        .collect();
    for result in results.iter_mut() {
        result.padj = f64::NAN;
    }
    let n = indices.len();
    if n == 0 {
        return;
    }
    indices.sort_by(|&a, &b| results[a].pvalue.total_cmp(&results[b].pvalue));

    // padj = min(p * n / rank, 1), made monotone from the largest p down.
    let mut prev = 1.0f64;
    for rank in (0..n).rev() {
        let idx = indices[rank];
        let adjusted = (results[idx].pvalue * n as f64 / (rank + 1) as f64).min(1.0);
        results[idx].padj = adjusted.min(prev);
        prev = results[idx].padj;
    }
}
