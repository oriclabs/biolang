# Expected values for gsea_tests.rs, from fgsea (MIT licence).
#   Rscript make.R [library folder]
# The ranking and the sets are simulated here. p-values are the mean of log2 p
# over five runs of fgseaMultilevel with a sample ten times the usual one.
lib <- commandArgs(TRUE)
if (length(lib)) .libPaths(c(.libPaths(), lib))
suppressPackageStartupMessages(library(fgsea))
set.seed(7)
n <- 2000
score <- round(rt(n, 5) * 1.3 + 0.1, 4)
score <- score + (duplicated(score)) * (seq_len(n) / 1e6)
names(score) <- sprintf("g%04d", sample(n))
score <- sort(score, decreasing = TRUE)
sets <- list()
for (i in 1:40) {
  size <- sample(c(5, 10, 15, 20, 30, 50, 80, 120, 200, 400), 1)
  lean <- c(0, 0, 0.3, 0.6, 1, 1.5, 2.5)[sample(7, 1)] * sample(c(-1, 1), 1)
  weight <- exp(-lean * seq_len(n) / n * 2)
  sets[[sprintf("set%02d", i)]] <- sample(names(score), size, prob = weight)
}
fmt <- function(x) sprintf("%.10g", x)
write.csv(data.frame(gene = names(score), score = fmt(score)), "ranking.csv",
          row.names = FALSE, quote = FALSE)
writeLines(vapply(names(sets), function(s) paste(c(s, "simulated", sets[[s]]), collapse = "\t"), ""),
           "sets.gmt")
runs <- lapply(1:5, function(seed) {
  set.seed(seed)
  r <- fgseaMultilevel(sets, score, sampleSize = 1001, nPermSimple = 100000, eps = 0,
                       minSize = 1, maxSize = 500, nproc = 1)
  r[match(names(sets), r$pathway), ]
})
p <- sapply(runs, function(r) log2(r$pval))
write.csv(data.frame(term = names(sets), size = runs[[1]]$size, es = fmt(runs[[1]]$ES),
                     nes = fmt(rowMeans(sapply(runs, function(r) r$NES))),
                     p = fmt(2^rowMeans(p)), spread = fmt(apply(p, 1, sd)),
                     edge = sapply(runs[[1]]$leadingEdge, length),
                     edge_first = sapply(runs[[1]]$leadingEdge, function(g) g[1])),
          "fgsea.csv", row.names = FALSE, quote = FALSE)

# With equal weights the score is the one-sided two-sample
# Kolmogorov-Smirnov statistic, whose distribution is known exactly.
m <- 20
exact <- lapply(c(5, 8, 10, 12, 14, 16, 18), function(top) {
  # `top` of the 20 genes at the very top, the rest spread evenly.
  hits <- c(seq_len(top), round(seq(top + 60, n - 40, length.out = m - top)))
  x <- -hits
  y <- -setdiff(seq_len(n), hits)
  k <- ks.test(x, y, alternative = "less", exact = TRUE)
  data.frame(hits = paste(hits, collapse = " "), d = fmt(k$statistic), p = fmt(k$p.value))
})
write.csv(do.call(rbind, exact), "exact_unweighted.csv", row.names = FALSE, quote = FALSE)
