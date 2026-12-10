# Variants with QUAL >= 30 per chromosome: BioLang reads and filters the
# VCF, and its variants pass through R unchanged between the calls.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

variants <- bl$read_vcf("data/variants.vcf")
passed <- bl$filter_by(variants, "quality", ">=", 30L)
counts <- bl$count_by(passed, "chrom")
if (is.data.frame(counts)) {
    per_chrom <- setNames(as.list(as.integer(counts$count)), counts$key)
} else {
    per_chrom <- setNames(lapply(counts, function(r) as.integer(r$count)),
                          vapply(counts, function(r) r$key, character(1)))
}

cat(toJSON(list(total_variants = length(variants), passed_qual30 = length(passed),
                per_chromosome = per_chrom),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
