# Expected values for tree_ops_tests.rs, from ape and phangorn, which are run
# here and not otherwise used.
#   Rscript make.R [library folder]
lib <- commandArgs(TRUE)
if (length(lib)) .libPaths(c(.libPaths(), lib))
suppressPackageStartupMessages({library(ape); library(phangorn)})
set.seed(11)
nwk <- function(t) write.tree(t, digits = 12)
cell <- function(x) paste(x, collapse = " ")
rows <- list()
add <- function(op, tree, argument, result)
  rows[[length(rows) + 1]] <<- data.frame(op, tree, argument, result)
numbers <- list()
for (k in 1:8) {
  n <- c(5, 8, 12, 20, 30, 40, 64, 65)[k]
  t <- rtree(n, rooted = k %% 2 == 0)
  t$edge.length <- round(t$edge.length, 5)
  if (k > 4) {
    t$node.label <- c("", sample(50:100, t$Nnode - 1, replace = TRUE))
  }
  text <- nwk(t)
  tip <- sample(t$tip.label, 1)
  add("reroot", text, tip, nwk(root(t, tip, resolve.root = TRUE, edgelabel = TRUE)))
  inner <- which(node.depth(t) %in% 2:max(3, n %/% 3) & node.depth(t) > 1)
  group <- extract.clade(t, inner[inner > n + 1][1])$tip.label
  add("reroot", text, cell(group), nwk(root(t, group, resolve.root = TRUE, edgelabel = TRUE)))
  add("midpoint", text, "", nwk(midpoint(t)))
  gone <- sample(t$tip.label, n %/% 3)
  add("drop", text, cell(gone), nwk(drop.tip(t, gone)))
  add("keep", text, cell(gone), nwk(keep.tip(t, gone)))
  add("ladderize", text, "", cell(read.tree(text = nwk(ladderize(t)))$tip.label))
  # Another tree of the same tips: a few rearrangements away, and far away.
  for (moves in c(2, 30)) {
    other <- rNNI(if (is.rooted(t)) t else multi2di(t), moves)
    other$edge.length <- round(runif(nrow(other$edge)), 5)
    other$node.label <- NULL
    u <- t; u$node.label <- NULL
    a <- unroot(u); b <- unroot(other)
    numbers[[length(numbers) + 1]] <- data.frame(
      first = nwk(u), second = nwk(other),
      rf = RF.dist(a, b), normalized = RF.dist(a, b, normalize = TRUE),
      rooted = if (is.rooted(u)) RF.dist(u, other, rooted = TRUE) else NA,
      weighted = wRF.dist(a, b), score = KF.dist(a, b))
  }
}
write.table(do.call(rbind, rows), "operations.tsv", sep = "\t", quote = FALSE, row.names = FALSE)
d <- do.call(rbind, numbers)
for (n in c("normalized", "weighted", "score")) d[[n]] <- sprintf("%.12g", d[[n]])
write.table(d, "distances.tsv", sep = "\t", quote = FALSE, row.names = FALSE)

# An alignment with gaps, its distances and its neighbour-joining trees.
t <- rtree(9); t$edge.length <- t$edge.length * 0.25
s <- as.character(simSeq(t, l = 400, bf = c(0.3, 0.2, 0.15, 0.35), Q = c(1, 4, 1, 1, 3, 1)))
s[sample(length(s), 150)] <- "-"
writeLines(paste(rownames(s), apply(s, 1, paste, collapse = ""), sep = "\t"), "alignment.tsv")
dna <- as.DNAbin(s)
out <- lapply(c("raw", "JC69", "K80", "TN93"), function(m) {
  d <- dist.dna(dna, m, pairwise.deletion = TRUE)
  data.frame(model = m, distances = cell(sprintf("%.12g", as.vector(d))), tree = nwk(nj(d)))
})
write.table(do.call(rbind, out), "joining.tsv", sep = "\t", quote = FALSE, row.names = FALSE)
