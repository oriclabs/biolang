# Upper tails from R, each asked for with lower.tail = FALSE.
# Run in this folder: Rscript upper_tails.R
g <- function(d, x, a, b, p) data.frame(dist = d, x = x, a = a, b = b, p = p)
out <- list(g("normal", z <- c(0.1, 1, 1.96, 5, 8, 9, 15, 25, 37), 0, 0, pnorm(z, lower.tail = FALSE)))
for (v in c(1, 2, 3.5, 10, 56, 1000, 1e6)) { t <- c(0.2, 1.5, 3, 8, 20, 60, 1e3, 1e6); out[[length(out) + 1]] <- g("t", t, v, 0, pt(t, v, lower.tail = FALSE)) }
for (v in c(1, 2, 3, 10, 56, 1000)) { x <- v * c(0.5, 1, 1.5, 3, 10, 25); out[[length(out) + 1]] <- g("chisq", x, v, 0, pchisq(x, v, lower.tail = FALSE)) }
for (v in list(c(1, 5), c(3, 56), c(2, 1000), c(7.5, 21.3), c(40, 4000), c(4, 1e6), c(1, 3))) { f <- c(0.5, 1, 2, 10, 61.8, 300, 1e4); out[[length(out) + 1]] <- g("f", f, v[1], v[2], pf(f, v[1], v[2], lower.tail = FALSE)) }
x <- c(0.1, 0.5, 1, 1.5, 2.5, 10, 33.3, 1000, 1e6, 1e8); out[[length(out) + 1]] <- g("lgamma", x, 0, 0, lgamma(x))
d <- do.call(rbind, out); d <- d[d$dist == "lgamma" | d$p > 1e-300, ]
for (n in c("x", "a", "b", "p")) d[[n]] <- format(d[[n]], digits = 17, trim = TRUE)
write.csv(d, "upper_tails.csv", row.names = FALSE, quote = FALSE)
