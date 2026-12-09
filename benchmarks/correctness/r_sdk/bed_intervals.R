# BED summary: BioLang reads the file into a data frame and merges
# overlapping intervals, base R does the counting.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

regions <- bl$read_bed("data/regions.bed")
per_chrom <- table(regions$chrom)
merged <- bl$merge_intervals(regions)

cat(toJSON(list(n_intervals = nrow(regions),
                total_span = sum(regions$end - regions$start),
                per_chromosome = as.list(setNames(as.integer(per_chrom), names(per_chrom))),
                merged_count = nrow(merged)),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
