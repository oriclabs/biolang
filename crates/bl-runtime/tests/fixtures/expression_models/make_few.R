# Writes few_counts.csv, few_samples.csv and few_deseq2.csv: simulated counts
# of four pairs of samples, as in a study of four cell lines with and without
# a treatment, and what DESeq2 finds in them. Three degrees of freedom are
# left over, which is where the dispersions are hardest to estimate.
#   Rscript make_few.R
suppressPackageStartupMessages(library(DESeq2))
set.seed(20261213)
n <- 1500
cell <- factor(rep(c("a", "b", "c", "d"), each = 2))
dex <- factor(rep(c("control", "treated"), 4))
mu <- exp(rnorm(n, 5, 1.8))
alpha <- (0.01 + 3 / mu) * exp(rnorm(n, 0, 0.8))
change <- ifelse(runif(n) < 0.2, rnorm(n), 0)
depth <- c(1.0, 0.9, 1.2, 0.7, 1.2, 1.4, 0.9, 1.0)
lines <- matrix(rnorm(4 * n, 0, 0.2), n)[, as.integer(cell)]
means <- mu * exp(lines) * 2^(outer(change, ifelse(dex == "treated", 0.5, -0.5)))
counts <- matrix(rnbinom(8 * n, mu = t(t(means) * depth), size = 1 / alpha), n,
                 dimnames = list(sprintf("g%04d", 1:n), paste0("s", 1:8)))
counts <- counts[rowSums(counts) >= 10, ]
samples <- data.frame(cell, dex, row.names = colnames(counts))
fit <- DESeq(DESeqDataSetFromMatrix(counts, samples, ~ cell + dex), quiet = TRUE)
res <- results(fit, alpha = 0.05)
trend <- attr(dispersionFunction(fit), "coefficients")
cat("trend", trend, "significant", sum(res$padj < 0.05, na.rm = TRUE), "\n")
write.csv(data.frame(gene = rownames(counts), counts), "few_counts.csv", row.names = FALSE, quote = FALSE)
write.csv(data.frame(sample = rownames(samples), samples), "few_samples.csv", row.names = FALSE, quote = FALSE)
write.csv(data.frame(trend = signif(mcols(fit)$dispFit, 10), se = signif(res$lfcSE, 10), padj = signif(res$padj, 10)),
          "few_deseq2.csv", row.names = FALSE, quote = FALSE, na = "")
