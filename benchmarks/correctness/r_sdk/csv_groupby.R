# Count and mean age per cohort: BioLang reads the CSV into a data frame,
# base R groups it.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

meta <- bl$csv("data/metadata.csv")
groups <- split(as.numeric(meta$age), meta$cohort)
results <- list()
for (cohort in sort(names(groups))) {
    results[[cohort]] <- list(count = length(groups[[cohort]]),
                              mean_age = round(mean(groups[[cohort]]), 6))
}

cat(toJSON(list(groups = results), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
