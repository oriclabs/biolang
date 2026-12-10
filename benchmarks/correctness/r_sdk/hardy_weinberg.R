# Hardy-Weinberg expected genotype counts: R holds the cohorts, BioLang's
# hardy_weinberg computes.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

cohorts <- list(
    list(name = "cohort_1", aa = 1469L, ab = 138L, bb = 5L),
    list(name = "cohort_2", aa = 900L,  ab = 850L, bb = 250L),
    list(name = "cohort_3", aa = 320L,  ab = 480L, bb = 200L)
)
results <- lapply(cohorts, function(c) {
    hw <- bl$hardy_weinberg(c$aa, c$ab, c$bb)
    list(name = c$name, n = c$aa + c$ab + c$bb,
         p = round(hw$p, 9), q = round(hw$q, 9),
         exp_aa = round(hw$exp_aa, 6), exp_ab = round(hw$exp_ab, 6),
         exp_bb = round(hw$exp_bb, 6))
})

cat(toJSON(list(cohorts = results), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
