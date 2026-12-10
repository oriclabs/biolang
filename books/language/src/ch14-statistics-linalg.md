# Chapter 12: Statistics and Linear Algebra

Bioinformatics is quantitative at its core. Whether you are testing for
differential expression, running principal component analysis on a
transcriptome, or modeling drug kinetics, you need robust numerical tools.
BioLang provides built-in statistics functions, matrix operations, and an ODE
solver so these analyses live alongside your data processing code.

## Descriptive Statistics

All descriptive stats operate on lists of numbers.

```biolang
let coverage = read_tsv("sample_depth.tsv") |> col("depth")

let summary = {
  mean: mean(coverage),
  median: median(coverage),
  sd: stdev(coverage),
  var: variance(coverage),
  q25: quantile(coverage, 0.25),
  q75: quantile(coverage, 0.75),
  iqr: quantile(coverage, 0.75) - quantile(coverage, 0.25),
}

println("Coverage: mean=" + str(summary.mean) + " median=" + str(summary.median))
```

These functions handle missing values gracefully: `nil` entries are skipped
with a warning.

## Hypothesis Testing

### t-test

Compare expression levels between two conditions.

```biolang
let tumor = read_tsv("expr.tsv") |> filter(|r| r.group == "tumor") |> col("BRCA1")
let normal = read_tsv("expr.tsv") |> filter(|r| r.group == "normal") |> col("BRCA1")

let result = ttest(tumor, normal, {variance: "welch"})
# result includes method, statistic, p_value, df, mean_diff,
# confidence_interval, cohens_d, and hedges_g

if result.pvalue < 0.05 then
  println("BRCA1 significantly different (p=" + str(result.pvalue) + ")")
```

Welch's test is the default for two independent means, as in R, because it
does not assume the groups share a variance. Pass `{variance: "pooled"}` for
the Student test; every result states its `method`.
Use `ttest_paired(before, after)` when the observations are genuinely paired.

### Wilcoxon Rank-Sum

For an independent-group rank/distribution comparison. This is not simply a
test of medians, and using ranks does not by itself provide an appropriate
sampling model for raw sequencing counts.

```biolang
let treated = [1240, 890, 1560, 2100, 780, 1890, 1345]
let control = [450, 520, 380, 610, 490, 430, 550]

let result = wilcoxon(treated, control)
# Default follows R: the exact test for untied groups of under 50 each,
# otherwise the normal approximation with continuity correction.
# result includes method, p_value, and rank_biserial effect size.

let small_exact = wilcoxon(treated, control, {method: "exact"})
# Exact mode requires untied observations and at most 50 total observations.

let r_normal = wilcoxon(treated, control, {
  method: "normal",
  continuity: true
})
```

### Chi-squared Test

Test whether observed genotype frequencies match Hardy-Weinberg expectations.

```biolang
let observed = [210, 480, 310]  # AA, Aa, aa genotypes
let n = sum(observed)
let p = (2.0 * observed[0] + observed[1]) / (2.0 * n)
let q = 1.0 - p
let expected = [p * p * n, 2 * p * q * n, q * q * n]

let result = chi_square(observed, expected)
# result => {statistic: 0.918, pvalue: 0.632, df: 2}
# df is categories - 1; hardy_weinberg(210, 480, 310) gives the 1-df test
# that allows for p being estimated from the same counts (p = 0.338)

if result.pvalue > 0.05 then
  println("Population is in Hardy-Weinberg equilibrium")
```

<!-- block-equivalents: book-ch14-hwe-chi-square -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
from scipy.stats import chisquare

observed = [210, 480, 310]  # AA, Aa, aa genotypes
n = sum(observed)
p = (2.0 * observed[0] + observed[1]) / (2.0 * n)
q = 1.0 - p
expected = [p * p * n, 2 * p * q * n, q * q * n]

result = chisquare(observed, expected)
# statistic=0.918, pvalue=0.632 on 2 df; chisquare(..., ddof=1) gives the
# Hardy-Weinberg test that allows for estimating p (pvalue=0.338)

if result.pvalue > 0.05:
    print("Population is in Hardy-Weinberg equilibrium")
```

*R*

```r
observed <- c(210, 480, 310)  # AA, Aa, aa genotypes
n <- sum(observed)
p <- (2.0 * observed[1] + observed[2]) / (2.0 * n)
q <- 1.0 - p
expected <- c(p * p * n, 2 * p * q * n, q * q * n)

result <- chisq.test(observed, p = expected / n)
# X-squared = 0.918, df = 2, p-value = 0.632

if (result$p.value > 0.05) {
  cat("Population is in Hardy-Weinberg equilibrium\n")
}
```

</details>
<!-- /block-equivalents -->

### ANOVA

Compare expression across multiple tissue types.

```biolang
let brain = read_tsv("expr.tsv") |> filter(|r| r.tissue == "brain") |> col("TP53")
let liver = read_tsv("expr.tsv") |> filter(|r| r.tissue == "liver") |> col("TP53")
let lung = read_tsv("expr.tsv") |> filter(|r| r.tissue == "lung") |> col("TP53")
let kidney = read_tsv("expr.tsv") |> filter(|r| r.tissue == "kidney") |> col("TP53")

let groups = [brain, liver, lung, kidney]

# Safer mean comparison when group variances may differ.
let result = anova(groups, {variance: "welch"})
# result states method and includes F, p, both df values, eta_squared,
# omega_squared, group means, variances, sizes, and sums of squares.

# Classical equal-variance ANOVA remains explicit and backwards compatible.
let classical = anova(groups)

# If classical ANOVA's shared-variance model is defensible, Tukey-Kramer gives
# genuine studentized-range all-pairs inference and simultaneous intervals.
let tukey = tukey_hsd(groups, {confidence: 0.95})

# For a rank/distribution comparison instead of a mean comparison:
let ranks = kruskal_wallis(groups)
# ranks includes tie_correction and epsilon_squared.

# Adjusted pairwise mean tests are labelled separately from Tukey HSD.
let pairs = pairwise_ttest(groups, {
  variance: "welch",
  adjust: "holm"
})
```

For measurements taken twice from the same subjects, preserve the pairing:

```biolang
let before = [12.1, 13.5, 11.8, 14.2, 15.0, 13.0]
let after  = [11.7, 12.9, 11.5, 13.1, 14.4, 12.8]

let paired_ranks = wilcoxon_paired(before, after)
# Differences are before - after. The result reports V, the number of
# non-zero pairs, tie/zero flags, and paired rank-biserial effect size.
```

The independent `wilcoxon()` and paired `wilcoxon_paired()` functions answer
different study-design questions and are intentionally separate.

These procedures answer different questions. Kruskal-Wallis is not simply a
test of medians, and pairwise Welch tests with Holm correction are not Tukey
HSD. `tukey_hsd` uses the pooled residual variance from classical ANOVA, while
`pairwise_ttest` estimates each pair's standard error independently.

### Fisher's Exact Test

Test enrichment of a mutation in cases versus controls.

```biolang
# Contingency table: mutation+/case, mutation-/case, mutation+/ctrl, mutation-/ctrl
let result = fisher_exact(45, 155, 12, 188)
# The result labels odds_ratio_estimator as "sample_cross_product" and
# confidence_interval_method as "wald_log_odds".
```

## Distributions

Each distribution has a density `d…`, a cumulative probability `p…` and a
quantile `q…`, with arguments in R's order.

```
pnorm(1.96)                 # 0.975
qt(0.975, 9)                # 2.262: the multiplier for a 95% interval, n = 10
1.0 - pchisq(7.81, 3)       # 0.05: the p-value of a chi-square statistic
qf(0.95, 2, 27)             # 3.354
pgamma(3.0, 2, 0.5)         # shape 2, rate 0.5
qbeta(0.975, 2, 5)          # upper end of a 95% interval for a proportion
plnorm(1.8, 0.2, 0.7)       # meanlog, sdlog
pweibull(1.4, 2, 3)         # shape, scale
dnbinom(4, 3, 0.4)          # 4 failures before the 3rd success
phyper(2, 7, 13, 5)         # at most 2 marked in 5 draws from 7 marked, 13 not
```

## Robust Summaries

```
let x = [2.1, 3.4, 1.9, 8.7, 4.4, 3.8, 2.9, 5.1, 40.0, 3.3]

mad(x)                # 1.705: median absolute deviation, scaled as in R
mad(x, 1)             # 1.15: the raw value
iqr(x)                # 1.925
trimmed_mean(x, 0.1)  # 4.2125: drops the lowest and the highest value
winsorize(x, 0.1)     # 40.0 becomes 8.7 and 1.9 becomes 2.1
geometric_mean(x)     # 4.556
harmonic_mean(x)      # 3.609
cv(x)                 # 1.529: SD / mean
skewness(x)           # 3.006: a long right tail
kurtosis(x)           # 9.233: excess kurtosis, 0 for a normal distribution
```

## Fitting a Distribution

```
let waits = [0.3, 0.4, 0.4, 0.6, 0.7, 0.9, 1.0, 1.1, 1.3, 1.6, 1.8, 2.1, 2.5, 2.9, 3.4, 4.2, 5.1, 6.6, 8.4, 11.9]

let fit = fit_distribution(waits, "lognormal")
fit.parameters        # {meanlog: 0.545, sdlog: 1.029}
fit.aic               # 83.72

# Lower AIC is the better description of these values.
for name in ["normal", "lognormal", "exponential", "gamma", "weibull"] {
    println(name + "  " + str(round(fit_distribution(waits, name).aic, 2)))
}

set_seed(7)
let simulated = rlnorm(1000, fit.parameters.meanlog, fit.parameters.sdlog)
```

## Assumption Checks and Paired Designs

```
let groups = [[4.1, 5.2, 6.3, 5.8, 4.9], [7.2, 9.9, 3.1, 12.4, 6.6], [5.5, 5.9, 6.1, 5.7, 6.4, 5.2]]

levene_test(groups)          # equal spread? Brown-Forsythe form by default
bartlett_test(groups)        # the same question, assuming normal data
shapiro_wilk(groups[0])      # normality of one sample
mcnemar_test([[794, 150], [86, 570]])   # paired yes/no: only 150 and 86 count
friedman_test([[5.4, 5.5, 5.55], [5.85, 5.7, 5.75], [5.2, 5.6, 5.5]])
# each returns {statistic, p_value, method, ...}
```

A large p-value from `levene_test` or `shapiro_wilk` is not evidence that the
assumption holds; small samples rarely reject anything.

## Classification and Multivariate Distance

```
let result = confusion_matrix(["a", "a", "b", "b"], ["a", "b", "b", "b"])
# result.matrix is the table of actual against predicted;
# result.accuracy, result.kappa, result.per_class (precision, recall, f1)

mahalanobis(points)          # squared distance of each row from the centre
hotelling_t2(group_a, group_b)   # two-group test on several measurements
cmdscale(distances, 2)       # a 2-D map from a distance matrix

let model = lda(points, labels)          # linear discriminant analysis
model.accuracy                           # on the rows it was fitted to
lda_predict(model, new_points).predicted # classes for new rows

# An honest accuracy holds rows out: fit on train, score on test.
for fold in kfold(len(points), 5) {
    let fitted = lda(map(fold.train, |i| points[i]), map(fold.train, |i| labels[i]))
    let guess = lda_predict(fitted, map(fold.test, |i| points[i])).predicted
}
```

The statistics package adds Bayesian estimates with an exact posterior:

```
import "statistics" as stat

stat.bayes_proportion(7, 20)                       # mean, median, 95% credible interval
stat.bayes_proportion(7, 20, {threshold: 0.5})     # and P(proportion > 0.5)
stat.bayes_rate(12, 340.5)                         # events per unit of exposure
stat.bayes_compare_proportions(18, 30, 9, 30)      # P(first > second), difference
```

## Multiple Testing Correction

When testing thousands of genes, you must correct for multiple comparisons.
`p_adjust` supports Bonferroni, Benjamini-Hochberg (BH), and
Benjamini-Yekutieli (BY) methods.

```biolang
let genes = read_tsv("gene_expression.tsv")
let gene_names = genes |> col("gene_name")
let tumor_cols = columns(genes) |> filter(|c| starts_with(c, "tumor_"))
let normal_cols = columns(genes) |> filter(|c| starts_with(c, "normal_"))

let pvalues = range(0, len(genes))
  |> map(|i| {
       let t = tumor_cols |> map(|c| col(genes, c)[i])
       let n = normal_cols |> map(|c| col(genes, c)[i])
       ttest(t, n).pvalue
     })

let adjusted_bh = p_adjust(pvalues, "BH")
let adjusted_bonf = p_adjust(pvalues, "bonferroni")

let significant = range(0, len(adjusted_bh))
  |> filter(|i| adjusted_bh[i] < 0.05)
  |> map(|i| {gene: gene_names[i], p: pvalues[i], q: adjusted_bh[i]})

println(str(len(significant)) + " genes significant at FDR < 0.05")
```

## Correlation

Compute Pearson or Spearman correlation between expression profiles.

```biolang
let expr = read_tsv("tpm_matrix.tsv")
let gene_a = expr |> col("EGFR")
let gene_b = expr |> col("ERBB2")

let pearson = cor(gene_a, gene_b)
# pearson => 0.72 (cor gives the coefficient alone)

let spearman = spearman(gene_a, gene_b)
# spearman => {coefficient: 0.68, p_value: 0.00004, ...}
```

## Linear Models

Fit a linear model to predict expression from covariates.

```biolang
let data = read_tsv("sample_metadata.tsv")
let model = lm(~gene_expr ~ age + batch_id, data)
# model => {
#   coefficients: [5.2, 0.03, -1.1],
#   std_errors: [0.8, 0.01, 0.4],
#   p_values: [0.001, 0.02, 0.008],
#   r_squared: 0.45,
#   adj_r_squared: 0.42,
#   f_statistic: 12.3,
#   f_p_value: 0.00002
# }
```

## Nonlinear Models

Enzyme kinetics, dose-response curves, growth and decay are not straight
lines. `nls` fits a model you write as a function. The model takes one
observation's x and the parameters and returns the predicted y; the starting
values name the parameters.

```biolang
let substrate = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0]
let rate      = [1.7, 3.0, 4.9, 6.9, 8.8, 10.5, 11.3]

# Michaelis-Menten: v = Vmax * S / (Km + S)
let fit = nls(substrate, rate, |s, p| p.vmax * s / (p.km + s), {vmax: 10, km: 1})

println(fit.params.vmax, fit.params.km)
println(fit.std_errors.vmax, fit.std_errors.km)
```

The result also carries `fitted`, `residuals`, `rss`, `sigma`, `df`,
`iterations` and `converged`. When x is a table the model receives one row at
a time, so a model with several predictors reads `row.dose` and `row.hours`.

Starting values matter. A nonlinear fit finds the nearest minimum, which is
not always the best one, so start from values of the right order of
magnitude. When the search finds no minimum, or ends where a parameter has
stopped affecting the curve, `nls` stops with an error that says which, and
returns no estimates: a number that looks like a fit and is not one is worse
than no number.

## Matrix Creation and Operations

Create matrices from data and perform standard operations.

```biolang
# Create a 3x3 count matrix (genes x samples)
let counts = matrix([
  [120, 340, 250],
  [890, 1200, 1050],
  [45, 30, 55]
])

# Transpose: samples x genes
let transposed = transpose(counts)

# Matrix multiplication
let product = mat_mul(transpose(counts), counts)  # 3x3 covariance-like

# Element-wise operations with mat_map
let log_counts = mat_map(counts, |x| log2(x + 1))

# Basic properties
println("Trace: " + str(trace(product)))
println("Rank: " + str(rank(counts)))
println("Frobenius norm: " + str(norm(counts)))
```

<!-- block-equivalents: book-ch14-matrix-ops -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
import numpy as np

# Create a 3x3 count matrix (genes x samples); BioLang's matrices hold floats
counts = np.array([
    [120, 340, 250],
    [890, 1200, 1050],
    [45, 30, 55],
], dtype=float)

# Transpose: samples x genes
transposed = counts.T

# Matrix multiplication
product = counts.T @ counts  # 3x3 covariance-like

# Element-wise operations
log_counts = np.log2(counts + 1)

# Basic properties
print("Trace: " + str(np.trace(product)))
print("Rank: " + str(np.linalg.matrix_rank(counts)))
print("Frobenius norm: " + str(np.linalg.norm(counts)))
```

*R*

```r
# A number written as BioLang and Python write it: the shortest digits that
# read back as the same double, and ".0" on a whole float
num <- function(x) {
  if (x == trunc(x)) return(sprintf("%.1f", x))
  for (d in 15:17) {
    s <- sprintf("%.*g", d, x)
    if (as.numeric(s) == x) return(s)
  }
}

# Create a 3x3 count matrix (genes x samples)
counts <- matrix(c(
  120, 340, 250,
  890, 1200, 1050,
  45, 30, 55
), nrow = 3, byrow = TRUE)

# Transpose: samples x genes
transposed <- t(counts)

# Matrix multiplication
product <- t(counts) %*% counts  # 3x3 covariance-like

# Element-wise operations
log_counts <- log2(counts + 1)

# Basic properties
print(paste0("Trace: ", num(sum(diag(product)))))
print(paste0("Rank: ", qr(counts)$rank))
print(paste0("Frobenius norm: ", num(norm(counts, "F"))))
```

</details>
<!-- /block-equivalents -->

## Linear Algebra

### Determinant and Inverse

```biolang
let cov = matrix([
  [1.0, 0.8, 0.3],
  [0.8, 1.0, 0.5],
  [0.3, 0.5, 1.0]
])

let det = determinant(cov)
println("Determinant: " + str(det))  # non-zero => invertible

let precision = inverse(cov)  # precision matrix
```

### Eigenvalues and Eigenvectors

```biolang
let eigen = eigenvalues(cov)
# eigen => {values: [2.1, 0.7, 0.2], vectors: [[...], [...], [...]]}

# Proportion of variance explained by each component
let total = sum(eigen.values)
let prop = eigen.values |> map(|v| v / total)
println("PC1 explains " + str(prop[0] * 100) + "% of variance")
```

### Singular Value Decomposition

```biolang
let result = svd(counts)
# result => {u: matrix, d: [singular values], vt: matrix}
```

### Solving Linear Systems

```biolang
# Solve Ax = b
let a = matrix([[2, 1], [1, 3]])
let b = [5, 11]
let x = solve(a, b)
# x => [0.8, 3.4]
```

## ODE Solving

`ode_solve` uses a 4th-order Runge-Kutta integrator. The signature is:

```biolang
ode_solve(derivative_fn, initial_state, [t_start, t_end, dt])
```

It returns `{t: [...], y: [...]}`. As in SciPy's `solve_ivp`, `y` holds one
list per state variable: `y[k][i]` is variable `k` at time `t[i]`. With a
single variable, `y` is that variable's list.

## Example: Differential Expression Analysis

Run t-tests across all genes and correct for multiple testing.

```biolang
let expr = read_tsv("counts_normalized.tsv")
let metadata = read_tsv("sample_info.tsv")

let case_ids = metadata |> filter(|r| r.condition == "treated") |> col("sample_id")
let ctrl_ids = metadata |> filter(|r| r.condition == "control") |> col("sample_id")

let gene_names = expr |> col("gene_id")
let results = gene_names |> map(|gene| {
  let case_vals = case_ids |> map(|id| expr[id][index_of(gene_names, gene)])
  let ctrl_vals = ctrl_ids |> map(|id| expr[id][index_of(gene_names, gene)])
  let test = ttest(case_vals, ctrl_vals)
  let fc = mean(case_vals) / mean(ctrl_vals)
  {gene: gene, log2fc: log2(fc), pvalue: test.pvalue}
})

let p_vals = results |> map(|r| r.pvalue)
let q_vals = p_adjust(p_vals, "BH")

let de_genes = range(0, len(results))
  |> map(|i| {...results[i], q_value: q_vals[i]})
  |> filter(|r| r.q_value < 0.05 && abs(r.log2fc) > 1.0)
  |> sort_by(|r| r.q_value)

println(str(len(de_genes)) + " differentially expressed genes")
de_genes |> take(20) |> each(|g| println(g.gene + " log2FC=" + str(g.log2fc)))
de_genes |> table() |> write_tsv("de_results.tsv")
```

## Example: PCA on Gene Expression

Use the covariance matrix eigendecomposition to project samples into PC space.

```biolang
let expr = read_tsv("tpm_matrix.tsv")
let sample_ids = expr |> columns() |> filter(|n| n != "gene_id")
let n_genes = len(expr)
let n_samples = len(sample_ids)

# Build samples x genes matrix
let data = sample_ids
  |> map(|id| expr |> col(id))
  |> matrix()

# Center each gene (column) to zero mean by rebuilding column-wise
let centered_data = range(0, n_samples) |> map(|i| {
  range(0, n_genes) |> map(|j| {
    let col_vals = mat_col(data, j)
    col_vals[i] - mean(col_vals)
  })
})
let centered = matrix(centered_data)

# Covariance matrix (samples x samples)
let cov = mat_mul(centered, transpose(centered))
  |> mat_map(|x| x / (n_genes - 1))

# Eigendecomposition
let eigen = eigenvalues(cov)
let total_var = sum(eigen.values)

# Project onto first 2 PCs
let pc1 = mat_col(eigen.vectors, 0)
let pc2 = mat_col(eigen.vectors, 1)

let pca_coords = range(0, n_samples)
  |> map(|i| {
       sample: sample_ids[i],
       pc1: pc1[i],
       pc2: pc2[i],
     })

println("PC1: " + str(eigen.values[0] / total_var * 100) + "% variance")
println("PC2: " + str(eigen.values[1] / total_var * 100) + "% variance")
pca_coords |> table() |> write_tsv("pca_coordinates.tsv")
```

## Example: Pharmacokinetic Modeling

Model oral drug absorption and elimination using a two-compartment ODE system.

```biolang
# Parameters for a typical oral drug
let ka = 1.0      # absorption rate (1/hr)
let ke = 0.2      # elimination rate (1/hr)
let dose = 500.0  # mg

# State: [gut_amount, plasma_concentration]
# gut depletes by absorption, plasma gains from gut and loses by elimination
let pk_model = |t, y| [
  -ka * y[0],              # dA_gut/dt = -ka * A_gut
  ka * y[0] - ke * y[1],   # dC_plasma/dt = ka * A_gut - ke * C_plasma
]

let initial = [dose, 0.0]
let solution = ode_solve(pk_model, initial, [0.0, 24.0, 0.1])

# Find Cmax and Tmax
let plasma = solution.y[1]
let cmax = max(plasma)
let tmax_idx = index_of(plasma, cmax)
let tmax = solution.t[tmax_idx]

println("Tmax: " + str(tmax) + " hr")
println("Cmax: " + str(cmax) + " mg")

# Half-life
let t_half = log(2) / ke
println("Half-life: " + str(t_half) + " hr")

# AUC by trapezoidal rule
let auc = range(0, len(plasma) - 1)
  |> map(|i| (plasma[i] + plasma[i + 1]) / 2.0 * (solution.t[i + 1] - solution.t[i]))
  |> sum()
println("AUC(0-24h): " + str(auc) + " mg*hr")
```

## Example: Population Genetics (Hardy-Weinberg)

Simulate genotype frequencies and test for equilibrium across loci.

```text
# Conceptual or diagnostic example; not directly executable.
# Observed genotype counts at 50 SNP loci
let loci = read_tsv("genotype_counts.tsv")
# columns: locus, AA, Aa, aa

let hwe_results = loci |> map(|loc| {
  let obs = [loc.AA, loc.Aa, loc.aa]
  let n = sum(obs)
  let p = (2 * loc.AA + loc.Aa) / (2 * n)
  let q = 1.0 - p

  let exp = [p * p * n, 2 * p * q * n, q * q * n]
  let test = chi_square(obs, exp)

  {
    locus: loc.locus,
    p_freq: p,
    q_freq: q,
    chi2: test.statistic,
    pvalue: test.pvalue,
  }
})

# Correct for multiple testing
let p_vals = hwe_results |> map(|r| r.pvalue)
let q_vals = p_adjust(p_vals, "BH")

let departures = range(0, len(hwe_results))
  |> map(|i| {...hwe_results[i], q_value: q_vals[i]})
  |> filter(|r| r.q_value < 0.05)

println(str(len(departures)) + " loci depart from HWE (FDR < 0.05):")
departures |> each(|r| print("  " + r.locus + " chi2=" + str(r.chi2)
                              + " q=" + str(r.q_value)))
```

## The Same in SciPy and R

BioLang's correctness suite runs each of these in BioLang, in Python (SciPy) and in R, and they appear here only because the values matched on the last run; the suite also runs them through BioLang's Python and R packages. The full set is on the [equivalents page](https://biolang.dev/docs/examples/equivalents.html).

<!-- verified-equivalents: ttest_welch mann_whitney chi_square_fit fisher_exact pearson spearman_rho kendall_tau kendall_p p_adjust_bh quantile_q1 ks_two_sample kruskal_wallis anova_oneway hardy_weinberg -->

#### `ttest`

*BioLang*

```biolang
println(ttest([5.1, 4.9, 5.6, 5.8, 6.0], [6.2, 6.8, 7.1, 6.9, 7.4]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.ttest([5.1, 4.9, 5.6, 5.8, 6.0], [6.2, 6.8, 7.1, 6.9, 7.4])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.ttest_ind([5.1, 4.9, 5.6, 5.8, 6.0], [6.2, 6.8, 7.1, 6.9, 7.4], equal_var=False).pvalue)
```

*R*

```r
print(t.test(c(5.1, 4.9, 5.6, 5.8, 6.0), c(6.2, 6.8, 7.1, 6.9, 7.4))$p.value)
```

Returns `0.001255678311914527` in BioLang, `0.0012556783119145821` in SciPy, `0.001255678311915` in R.

#### `wilcoxon`

*BioLang*

```biolang
println(wilcoxon([1.1, 2.2, 3.3, 4.4, 5.5], [6.1, 7.2, 8.3, 9.4, 10.5]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.wilcoxon([1.1, 2.2, 3.3, 4.4, 5.5], [6.1, 7.2, 8.3, 9.4, 10.5])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.mannwhitneyu([1.1, 2.2, 3.3, 4.4, 5.5], [6.1, 7.2, 8.3, 9.4, 10.5], alternative="two-sided", method="exact").pvalue)
```

*R*

```r
print(wilcox.test(c(1.1, 2.2, 3.3, 4.4, 5.5), c(6.1, 7.2, 8.3, 9.4, 10.5))$p.value)
```

Returns `0.007936507936507936` in BioLang, `0.007936507936507936` in SciPy, `0.007936507936508` in R.

#### `chi_square`

*BioLang*

```biolang
println(chi_square([20, 30, 50], [30, 30, 40]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.chiSquare([20, 30, 50], [30, 30, 40])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.chisquare([20, 30, 50], [30, 30, 40]).pvalue)
```

*R*

```r
print(chisq.test(c(20, 30, 50), p = c(30, 30, 40) / 100)$p.value)
```

Returns `0.054113766222821574` in BioLang, `0.05411376622282158` in SciPy, `0.05411376622282` in R.

#### `fisher_exact`

*BioLang*

```biolang
println(fisher_exact(8, 2, 1, 5).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.fisherExact(8, 2, 1, 5)).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.fisher_exact([[8, 2], [1, 5]]).pvalue)
```

*R*

```r
print(fisher.test(matrix(c(8, 1, 2, 5), nrow = 2))$p.value)
```

Returns `0.03496503496503493` in BioLang, `0.034965034965034975` in SciPy, `0.03496503496503` in R.

#### `cor`

*BioLang*

```biolang
println(cor([1.0, 2.0, 3.0, 4.0, 5.0], [2.0, 4.1, 5.9, 8.2, 9.9]))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.cor([1.0, 2.0, 3.0, 4.0, 5.0], [2.0, 4.1, 5.9, 8.2, 9.9]));
```

*SciPy*

```python
from scipy import stats
print(stats.pearsonr([1.0, 2.0, 3.0, 4.0, 5.0], [2.0, 4.1, 5.9, 8.2, 9.9]).statistic)
```

*R*

```r
print(cor(c(1.0, 2.0, 3.0, 4.0, 5.0), c(2.0, 4.1, 5.9, 8.2, 9.9)))
```

Returns `0.9991551336721894` in BioLang, `0.9991551336721898` in SciPy, `0.9991551336722` in R.

#### `spearman`

*BioLang*

```biolang
println(spearman([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0]).coefficient)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.spearman([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0])).coefficient);
```

*SciPy*

```python
from scipy import stats
print(stats.spearmanr([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0]).statistic)
```

*R*

```r
print(cor(c(1.0, 2.0, 3.0, 4.0, 5.0), c(5.0, 6.0, 7.0, 8.0, 7.0), method = "spearman"))
```

Returns `0.8207826816681233` in BioLang, `0.8207826816681233` in SciPy, `0.8207826816681` in R.

#### `kendall`

*BioLang*

```biolang
println(kendall([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0]).coefficient)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.kendall([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0])).coefficient);
```

*SciPy*

```python
from scipy import stats
print(stats.kendalltau([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0]).statistic)
```

*R*

```r
print(cor(c(1.0, 2.0, 3.0, 4.0, 5.0), c(5.0, 6.0, 7.0, 8.0, 7.0), method = "kendall"))
```

Returns `0.7378647873726218` in BioLang, `0.7378647873726218` in SciPy, `0.7378647873726` in R.

*BioLang*

```biolang
println(kendall([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.kendall([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.kendalltau([1.0, 2.0, 3.0, 4.0, 5.0], [5.0, 6.0, 7.0, 8.0, 7.0]).pvalue)
```

*R*

```r
print(suppressWarnings(cor.test(c(1.0, 2.0, 3.0, 4.0, 5.0), c(5.0, 6.0, 7.0, 8.0, 7.0), method = "kendall", exact = FALSE))$p.value)
```

Returns `0.07697417298126316` in BioLang, `0.07697417298126674` in SciPy, `0.07697417298127` in R.

#### `p_adjust`

*BioLang*

```biolang
println(p_adjust([0.01, 0.02, 0.03, 0.04, 0.05], "BH"))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.pAdjust([0.01, 0.02, 0.03, 0.04, 0.05], "BH"));
```

*SciPy*

```python
from scipy import stats
print(list(stats.false_discovery_control([0.01, 0.02, 0.03, 0.04, 0.05])))
```

*R*

```r
print(p.adjust(c(0.01, 0.02, 0.03, 0.04, 0.05), "BH"))
```

Returns `[0.049999999999999996,0.049999999999999996,0.049999999999999996,0.05,0.05]` in BioLang, `[0.05,0.05,0.05,0.05,0.05]` in SciPy, `[0.05,0.05,0.05,0.05,0.05]` in R.

#### `quantile`

*BioLang*

```biolang
println(quantile([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0], 0.25))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.quantile([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0], 0.25));
```

*Python*

```python
import statistics
print(statistics.quantiles([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0], n=4, method="inclusive")[0])
```

*R*

```r
print(quantile(c(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0), 0.25, names = FALSE))
```

Returns `3.25` in BioLang, `3.25` in Python, `3.25` in R.

#### `ks_test`

*BioLang*

```biolang
println(ks_test([0.1, 0.4, 0.7, 0.2, 0.9], [0.3, 0.5, 0.6, 0.8, 1.2]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.ksTest([0.1, 0.4, 0.7, 0.2, 0.9], [0.3, 0.5, 0.6, 0.8, 1.2])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.ks_2samp([0.1, 0.4, 0.7, 0.2, 0.9], [0.3, 0.5, 0.6, 0.8, 1.2]).pvalue)
```

*R*

```r
print(ks.test(c(0.1, 0.4, 0.7, 0.2, 0.9), c(0.3, 0.5, 0.6, 0.8, 1.2))$p.value)
```

Returns `0.873015873015873` in BioLang, `0.873015873015873` in SciPy, `0.8730158730159` in R.

#### `kruskal_wallis`

*BioLang*

```biolang
println(kruskal_wallis([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.kruskalWallis([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.kruskal([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]).pvalue)
```

*R*

```r
print(kruskal.test(list(c(1, 2, 3), c(4, 5, 6), c(7, 8, 9)))$p.value)
```

Returns `0.027323722447292562` in BioLang, `0.02732372244729252` in SciPy, `0.02732372244729` in R.

#### `anova`

*BioLang*

```biolang
println(anova([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.5, 9.0]]).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.anova([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.5, 9.0]])).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.f_oneway([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.5, 9.0]).pvalue)
```

*R*

```r
print(oneway.test(v ~ g, data.frame(v = c(1, 2, 3, 4, 5, 6, 7, 8.5, 9), g = factor(rep(1:3, each = 3))), var.equal = TRUE)$p.value)
```

Returns `0.000927987551015752` in BioLang, `0.0009279875510157005` in SciPy, `0.0009279875510157` in R.

#### `hardy_weinberg`

*BioLang*

```biolang
println(hardy_weinberg(50, 40, 10).p_value)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.hardyWeinberg(50, 40, 10)).p_value);
```

*SciPy*

```python
from scipy import stats
print(stats.chisquare([50, 40, 10], [49, 42, 9], ddof=1).pvalue)
```

*R*

```r
print(pchisq(sum((c(50, 40, 10) - c(49, 42, 9))^2 / c(49, 42, 9)), df = 1, lower.tail = FALSE))
```

Returns `0.6339386838813608` in BioLang, `0.6339386838813456` in SciPy, `0.6339386838813` in R.

<!-- /verified-equivalents -->

## Summary

BioLang's numerical toolbox covers the statistical tests and linear algebra
operations that appear throughout computational biology. Descriptive stats,
hypothesis tests with multiple-testing correction, matrix decompositions, and
ODE integration are all available as built-in functions, keeping your analysis
in a single language from raw data to publication-ready results.
