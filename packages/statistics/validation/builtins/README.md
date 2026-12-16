# Statistical builtins against R

Two pairs of scripts run the same calls on the same data in R and in BioLang
and print one `@key value` line per number. `compare.py` checks that every R
value is matched to one part in a million. The `*_reference.txt` files are the
R output this was last run against (R 4.6.1): 355 values for the builtins,
196 for the package functions and diagnostic reports, and 676 for the
distributions, summaries, extra tests, distribution fits and discriminant
analysis.

```
Rscript builtins_reference.R > reference.txt
BIOLANG_PATH=../../.. bl run builtins_biolang.bl > biolang.txt
python compare.py reference.txt biolang.txt

Rscript diagnostics_reference.R > diagnostics_reference.txt
BIOLANG_PATH=../../.. bl run diagnostics_biolang.bl > diagnostics.txt
python compare.py diagnostics_reference.txt diagnostics.txt

Rscript extended_reference.R > extended_reference.txt
BIOLANG_PATH=../../.. bl run extended_biolang.bl > extended.txt
python compare.py extended_reference.txt extended.txt
```

The first pair needs only R and its `survival` package. The second also needs
`epitools`, `vcd`, `metafor`, `BlandAltmanLeh`, `MASS` and `lmtest`. The third
needs only `MASS`, which ships with R.

| Pair | Covers |
|---|---|
| `builtins_*` | t tests, ANOVA, Kruskal-Wallis, Tukey and pairwise comparisons, chi-square, Mantel-Haenszel and Breslow-Day, Fisher, Wilcoxon, `lm`, `glm`, `cox_ph`, Kolmogorov-Smirnov, correlations, Kaplan-Meier, log-rank, meta-analysis, power, distribution functions, `p_adjust` |
| `diagnostics_*` | `risk_comparison` (epitools), `kappa` (vcd), `limits_of_agreement` (BlandAltmanLeh), `prediction_interval` (metafor), the linear, multiple-linear and robust diagnostics, weighted summary, time-series and cluster diagnostics, shape, the Kaplan-Meier interval types and exact rank-correlation p-values |

`bootstrap` and `permutation_test` draw random samples, so they are checked
against known answers in `crates/bl-runtime/tests/stats_r_conformance_tests.rs`:
an exact permutation p-value by enumeration, and the theoretical bootstrap
standard error of a mean.

## Where BioLang and R's defaults differ

These are choices, not faults. The R script asks for the same choice in each
case, and says so beside the call.

| Function | BioLang | R default |
|---|---|---|
| `ttest_one` | interval for the difference from the null value | interval for the mean |
| `spearman` | exact p-value up to 9 pairs without ties, t approximation beyond; `{exact: true}` gives R's | exact (Edgeworth past 9) up to 1290 pairs without ties |
| `kendall` | large-sample p-value; `{exact: true}` gives R's | exact p-value for fewer than 50 pairs without ties |
| `kaplan_meier` | plain (linear) interval; `{interval: "log"}` gives R's | log interval |
| `stats_robust_linear_diagnostics` | Huber scale is the MAD about the median | `MASS::rlm` uses the median absolute residual, uncentred |
| `stats_weighted_summary` | reliability-weight variance | no base function |
| `stats_shape` | adjusted (type 2) skewness, moment (type 1) excess kurtosis | no base function |
| `limits_of_agreement` | Bland and Altman's 1999 standard error for a limit | `BlandAltmanLeh` uses sqrt(3 s^2 / n) |
| `cox_ph` | Breslow handling of tied event times | Efron (available from `stats_cox_diagnostics`) |
| `power_t_test` | counts both rejection tails | counts one (`strict = FALSE`) |
| `meta_analysis` | fixed-effect result reports `tau_squared` as 0 | n/a |

Two places where R itself is the less precise side:

- `glm` in R stops when the deviance changes by less than 1e-8, which leaves
  its standard errors accurate to about four digits. The script iterates R to
  convergence, and BioLang then agrees to eight digits.
- `fisher.test` finds the conditional odds ratio and its limits with a root
  finder at its default tolerance. Those three values are left out.
