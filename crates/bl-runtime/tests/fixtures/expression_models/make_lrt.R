# Writes few_lrt.csv: DESeq2's dispersions of few_counts.csv and its
# likelihood ratio test of the whole of `cell`, three coefficients at once.
#   Rscript make_lrt.R
suppressPackageStartupMessages(library(DESeq2))
counts <- read.csv("few_counts.csv", row.names = 1)
samples <- read.csv("few_samples.csv", row.names = 1, stringsAsFactors = TRUE)
fit <- DESeq(DESeqDataSetFromMatrix(counts, samples, ~ cell + dex), test = "LRT", reduced = ~ dex, quiet = TRUE)
res <- results(fit, alpha = 0.05, cooksCutoff = FALSE, independentFiltering = FALSE)
cat("significant", sum(res$padj < 0.05, na.rm = TRUE), "\n")
write.csv(data.frame(dispersion = signif(dispersions(fit), 17), stat = signif(res$stat, 10), pvalue = signif(res$pvalue, 10), padj = signif(res$padj, 10)),
          "few_lrt.csv", row.names = FALSE, quote = FALSE, na = "")
