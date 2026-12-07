# Mixed-model fixtures

Written by `make_fixtures.R` with R 4.6, lme4 2.1 and lmerTest 3.2 (versions
recorded in `expected.json`), so `mixed_tests.rs` checks `lmer()` and
`glmer()` against what lme4 and lmerTest report.

| File | What it is |
|---|---|
| `sleepstudy.csv` | lme4's sleepstudy: reaction times of 18 subjects over 10 days. Fitted with correlated slopes (REML and ML), uncorrelated slopes `(Days \|\| Subject)` and an intercept only |
| `penicillin.csv` | lme4's Penicillin: crossed plates and samples |
| `pastes.csv` | lme4's Pastes: casks nested in batches, `(1 \| batch/cask)` |
| `cake.csv` | lme4's cake: a factor-by-numeric interaction and an interaction grouping `(1 \| recipe:replicate)` |
| `singular.csv` | Simulated, with no difference between groups: a singular fit |
| `trial.csv` | Simulated trial, 300 subjects by 6 visits, random intercepts and slopes, some visits and scores missing |
| `cbpp.csv` | lme4's cbpp: a binomial outcome as `cbind(incidence, healthy)` |
| `grouseticks.csv` | lme4's grouseticks: Poisson counts with two crossed groupings |
| `binary.csv` | Simulated 0/1 responses, 150 subjects crossed with 30 items |
| `expected.json` | Each model's formula and lme4/lmerTest output: fixed effects with standard errors, Satterthwaite df and p-values, variance components, θ, conditional modes, log-likelihood, AIC, BIC, deviance, the first fitted values |

The fits use lme4's optimiser with tolerances far tighter than its defaults, so
the expected values are the optimum itself rather than where the default
stopping rule leaves it (about 1e-6 away in θ). For glmer, `std_error` is what
lme4 prints, from a Hessian by plain central differences, and
`std_error_richardson` is the same Hessian by numDeriv's Richardson
extrapolation, which is what BioLang computes.

To regenerate: `Rscript make_fixtures.R` in this folder, with lme4, lmerTest,
numDeriv and jsonlite installed. The simulated data use a fixed seed.
