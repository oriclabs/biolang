# Simulated counts and what DESeq2, apeglm, edgeR and limma say of them, used
# as black boxes. Run in this folder: Rscript make.R [library folder]
# Written with R 4.5.2, DESeq2 1.52.0, apeglm 1.34.0.
a <- commandArgs(TRUE); if (length(a)) .libPaths(c(a[1], .libPaths()))
suppressMessages({library(DESeq2); library(edgeR); library(limma)})
save <- function(d, f) { for (n in names(d)) if (is.double(d[[n]])) d[[n]] <- signif(d[[n]], 10); write.csv(d, f, row.names = FALSE, quote = FALSE, na = "") }
set.seed(20); G <- 500
cd <- expand.grid(rep = 1:3, batch = c("a", "b"), condition = c("control", "treated"))
cd$sample <- paste0("s", 1:12); cd$dose <- round(runif(12, 0, 3), 2)
mu <- exp(runif(G, 0, 9)); disp <- exp(log(0.02 + 3/mu) + rnorm(G, 0, .6))
lfc <- ifelse(runif(G) < .25, rnorm(G, 0, 1.5), 0); be <- rnorm(G, 0, .5); s <- exp(rnorm(12, 0, .3))
k <- matrix(rnbinom(G*12, mu = outer(mu, s) * 2^(outer(lfc, cd$condition == "treated") + outer(be, cd$batch == "b")), size = 1/disp), G)
k[1, ] <- 0L; k[2, cd$batch == "a"] <- 0L; storage.mode(k) <- "integer"; dimnames(k) <- list(paste0("g", 1:G), cd$sample)
save(data.frame(gene = rownames(k), k), "counts.csv"); save(cd[, c("sample", "batch", "condition", "dose")], "samples.csv")
dds <- DESeqDataSetFromMatrix(k, data.frame(cd, row.names = cd$sample), ~batch + condition)
dds <- DESeq(dds, quiet = TRUE); dds <- nbinomWaldTest(dds, betaTol = 1e-12, maxit = 500, quiet = TRUE)
last <- "condition_treated_vs_control"
r <- results(dds, name = last, cooksCutoff = FALSE)
wald <- function(...) results(dds, name = last, independentFiltering = FALSE, cooksCutoff = FALSE, ...)$pvalue
w <- results(dds, contrast = c(0, -1, 1), independentFiltering = FALSE, cooksCutoff = FALSE)
sa <- lfcShrink(dds, coef = last, type = "apeglm", quiet = TRUE)
b <- mcols(dds)[[last]]; b <- abs(b[is.finite(b) & abs(b) < 10]); v <- (quantile(b, .95) / qnorm(.975))^2
n <- nbinomWaldTest(dds, betaPrior = TRUE, betaPriorVar = c(1e6, 1e6, v), modelMatrixType = "standard", betaTol = 1e-12, maxit = 500, quiet = TRUE)
save(data.frame(gene = rownames(k), dispersion = dispersions(dds), base_mean = r$baseMean, log2fc = r$log2FoldChange, se = r$lfcSE, stat = r$stat, pvalue = r$pvalue, padj = r$padj,
  beyond = wald(lfcThreshold = .5), within = wald(lfcThreshold = 1, altHypothesis = "lessAbs"), greater = wald(lfcThreshold = .5, altHypothesis = "greater"), less = wald(lfcThreshold = .5, altHypothesis = "less"),
  contrast_lfc = w$log2FoldChange, contrast_se = w$lfcSE, cauchy = sa$log2FoldChange, cauchy_sd = sa$lfcSE, normal = mcols(n)[[last]]), "deseq2.csv")
vs <- assay(varianceStabilizingTransformation(dds, blind = FALSE)); co <- attr(dispersionFunction(dds), "coefficients")
one <- data.frame(name = c(paste0("size_factor_", cd$sample), "asymptotic", "extra", "prior_scale", "filter_threshold", paste0("vst_g5_", cd$sample)),
  value = c(sizeFactors(dds), co, priorInfo(sa)$prior.control$prior.scale / log(2), metadata(r)$filterThreshold, vs[5, ]))
f <- calcNormFactors(k, method = "TMM"); f2 <- calcNormFactors(k, method = "TMM", refColumn = 4, logratioTrim = .2, sumTrim = .1)
one <- rbind(one, data.frame(name = c(paste0("tmm_", cd$sample), paste0("tmm2_", cd$sample)), value = c(f, f2)))
e <- log2(base::t(base::t(k) / colSums(k) * 1e6) + 1)[rowMeans(k) > 5, ]; e <- round(e, 6)
X <- model.matrix(~batch * condition + dose, cd); fit <- eBayes(lmFit(e, X)); C <- cbind(c(0, -1, 1, 0, 0)); ct <- eBayes(contrasts.fit(lmFit(e, X), C))
one <- rbind(one, data.frame(name = c("prior_df", "prior_variance"), value = c(fit$df.prior, fit$s2.prior)))
Fs <- topTable(fit, coef = 3:5, number = Inf, sort.by = "none")
save(data.frame(gene = rownames(e), e), "logcpm.csv")
save(data.frame(gene = rownames(e), log2fc = fit$coefficients[, 3], stat = fit$t[, 3], pvalue = fit$p.value[, 3], padj = p.adjust(fit$p.value[, 3], "BH"), contrast_stat = ct$t[, 1], contrast_p = ct$p.value[, 1], f = Fs$F, f_p = Fs$P.Value), "limma.csv")
save(one, "single_values.csv")
# Two groups of eight with outliers planted in 25 genes.
set.seed(21); G <- 300; mu <- exp(runif(G, 2, 8)); k <- matrix(rnbinom(G*16, mu = outer(mu, exp(rnorm(16, 0, .2))), size = 1/exp(log(.05 + 2/mu) + rnorm(G, 0, .5))), G)
hit <- sample(G, 25); for (g in hit) { j <- sample(16, 1); k[g, j] <- k[g, j] * 30L + 300L }
storage.mode(k) <- "integer"; dimnames(k) <- list(paste0("g", 1:G), paste0("s", 1:16))
d <- DESeq(DESeqDataSetFromMatrix(k, data.frame(group = factor(rep(c("a", "b"), each = 8)), row.names = colnames(k)), ~group), quiet = TRUE); r <- results(d)
save(data.frame(gene = rownames(k), k), "outlier_counts.csv")
save(data.frame(gene = rownames(k), planted = as.integer(seq_len(G) %in% hit), log2fc = r$log2FoldChange, pvalue = r$pvalue), "outliers.csv")
# Outliers in small groups, where DESeq2 gives no p-value: three groups of
# three, and two groups in two batches with three samples in each cell.
set.seed(22)
for (f in c("threes", "cells")) {
  G <- 240; n <- if (f == "threes") 9 else 12
  cd <- data.frame(group = factor(rep(c("a", "b", "c"), each = 3, length.out = n)), batch = factor("x"), row.names = paste0("s", 1:n))
  if (f == "cells") cd <- data.frame(group = factor(rep(c("a", "b"), each = 6)), batch = factor(rep(rep(c("x", "y"), each = 3), 2)), row.names = paste0("s", 1:n))
  mu <- exp(runif(G, 1, 9)); k <- matrix(rnbinom(G*n, mu = outer(mu, exp(rnorm(n, 0, .25))), size = 1/exp(log(.03 + 3/mu) + rnorm(G, 0, .6))), G)
  hit <- sample(G, 40); for (g in hit) { j <- sample(n, 1); k[g, j] <- k[g, j] * sample(c(5L, 10L, 25L), 1) + sample(c(10L, 50L, 200L), 1) }
  storage.mode(k) <- "integer"; dimnames(k) <- list(paste0("g", 1:G), rownames(cd))
  d <- DESeq(DESeqDataSetFromMatrix(k, cd, if (f == "threes") ~group else ~batch + group), quiet = TRUE); r <- results(d, name = "group_b_vs_a")
  save(data.frame(gene = rownames(k), k, planted = as.integer(seq_len(G) %in% hit), base_mean = r$baseMean, max_cooks = mcols(d)$maxCooks, flagged = as.integer(is.na(r$pvalue) & r$baseMean > 0)), paste0("small_groups_", f, ".csv"))
}
