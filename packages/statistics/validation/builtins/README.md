# Statistical builtins against R

`builtins_reference.R` and `builtins_biolang.bl` run the same sixty or so
calls on the same data and print one `@key value` line per number.
`compare.py` checks that every R value is matched to one part in a million.
`reference.txt` is the R output this was last run against (R 4.6.1, with the
`survival` package that ships with it).

```
Rscript builtins_reference.R > reference.txt
BIOLANG_PATH=../../.. bl run builtins_biolang.bl > biolang.txt
python compare.py reference.txt biolang.txt
```

It covers the t tests, ANOVA, Kruskal-Wallis, Tukey and pairwise comparisons,
chi-square, Mantel-Haenszel and Breslow-Day, Fisher, the Wilcoxon tests,
`lm`, `glm`, `cox_ph`, Kolmogorov-Smirnov, the correlations, Kaplan-Meier, the
log-rank test, meta-analysis, power, the distribution functions, `p_adjust`
and the interval functions of this package.

## Where BioLang and R's defaults differ

These are choices, not faults. The R script asks for the same choice in each
case, and says so beside the call.

| Function | BioLang | R default |
|---|---|---|
| `ttest_one` | interval for the difference from the null value | interval for the mean |
| `kruskal_wallis` | `epsilon_squared` is (H - k + 1) / (n - k) | not reported; some texts use H / (n - 1) |
| `spearman`, `kendall` | large-sample p-value | exact p-value for small samples without ties |
| `kaplan_meier` | plain (linear) interval | log interval |
| `cox_ph` | Breslow handling of tied event times | Efron (available from `stats_cox_diagnostics`) |
| `power_t_test` | counts both rejection tails | counts one (`strict = FALSE`) |
| `meta_analysis` | fixed-effect result reports `tau_squared` as 0 | n/a |

Two places where R itself is the less precise side:

- `glm` in R stops when the deviance changes by less than 1e-8, which leaves
  its standard errors accurate to about four digits. The script iterates R to
  convergence, and BioLang then agrees to eight digits.
- `fisher.test` finds the conditional odds ratio and its limits with a root
  finder at its default tolerance. Those three values are left out.
