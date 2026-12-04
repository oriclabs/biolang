# R reference values for the distributions, robust summaries, tests and
# multivariate measures added in 1.7.0.
#
#   Rscript extended_reference.R > extended_reference.txt
#   bl run extended_biolang.bl > extended.txt
#   python compare.py extended_reference.txt extended.txt
#
# Each line is "@key value". Base R only.
e <- function(k, v) cat(sprintf("@%s %.15g\n", k, as.numeric(v)))
ev <- function(k, v) for (i in seq_along(v)) e(paste0(k, ".", i - 1), v[i])
grid <- function(k, xs, f) ev(k, sapply(xs, f))

a <- c(5.1, 4.9, 6.2, 5.8, 6.0, 5.5, 5.3, 6.7, 4.4, 5.9)
b <- c(6.3, 5.8, 7.1, 6.0, 6.9, 6.6, 5.2, 7.4, 5.5, 6.1)
c3 <- c(7.0, 6.1, 7.9, 6.4, 7.2, 8.1, 6.8, 7.7, 6.0, 7.3)
u <- c(1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3)
w <- c(2.1, 2.9, 4.0, 4.4, 6.5, 6.1, 9.2, 8.3, 10.9, 9.9, 13.2, 5.0)
sk <- c(0.3, 0.4, 0.4, 0.6, 0.7, 0.9, 1.0, 1.1, 1.3, 1.6, 1.8, 2.1, 2.5, 2.9, 3.4, 4.2, 5.1, 6.6, 8.4, 11.9, 15.3, 22.8, 31.0, 47.5, 80.2)

xs <- c(0.01, 0.5, 1.0, 2.5, 7.0, 20.0, 60.0)
ps <- c(0.0001, 0.01, 0.25, 0.5, 0.9, 0.999)
ts <- c(-6, -1.5, 0, 0.3, 2, 9)
x01 <- c(0.001, 0.1, 0.3, 0.5, 0.8, 0.99)
ks <- c(0, 1, 4, 10, 40)

for (v in c(1, 4.5, 30)) grid(paste0("dt.", v), ts, function(x) dt(x, v))
for (v in c(1, 3.5, 40)) {
  grid(paste0("dchisq.", v), xs, function(x) dchisq(x, v))
  grid(paste0("pchisq.", v), xs, function(x) pchisq(x, v))
  grid(paste0("qchisq.", v), ps, function(p) qchisq(p, v))
}
fp <- list(c(2, 5), c(7.5, 30))
for (i in 1:2) {
  d <- fp[[i]]
  grid(paste0("df.", i), xs, function(x) df(x, d[1], d[2]))
  grid(paste0("pf.", i), xs, function(x) pf(x, d[1], d[2]))
  grid(paste0("qf.", i), ps, function(p) qf(p, d[1], d[2]))
}
gp <- list(c(0.5, 2), c(3, 0.5), c(25, 1))
for (i in 1:3) {
  d <- gp[[i]]
  grid(paste0("dgamma.", i), xs, function(x) dgamma(x, d[1], d[2]))
  grid(paste0("pgamma.", i), xs, function(x) pgamma(x, d[1], d[2]))
  grid(paste0("qgamma.", i), ps, function(p) qgamma(p, d[1], d[2]))
}
bp <- list(c(0.5, 0.5), c(2, 5), c(8, 1.5))
for (i in 1:3) {
  d <- bp[[i]]
  grid(paste0("dbeta.", i), x01, function(x) dbeta(x, d[1], d[2]))
  grid(paste0("pbeta.", i), x01, function(x) pbeta(x, d[1], d[2]))
  grid(paste0("qbeta.", i), ps, function(p) qbeta(p, d[1], d[2]))
}
lp <- list(c(0, 1), c(1.5, 0.4))
for (i in 1:2) {
  d <- lp[[i]]
  grid(paste0("dlnorm.", i), xs, function(x) dlnorm(x, d[1], d[2]))
  grid(paste0("plnorm.", i), xs, function(x) plnorm(x, d[1], d[2]))
  grid(paste0("qlnorm.", i), ps, function(p) qlnorm(p, d[1], d[2]))
}
wp <- list(c(0.7, 1), c(2, 3))
for (i in 1:2) {
  d <- wp[[i]]
  grid(paste0("dweibull.", i), xs, function(x) dweibull(x, d[1], d[2]))
  grid(paste0("pweibull.", i), xs, function(x) pweibull(x, d[1], d[2]))
  grid(paste0("qweibull.", i), ps, function(p) qweibull(p, d[1], d[2]))
}
grid("qexp", ps, function(p) qexp(p, 0.5))
grid("qunif", ps, function(p) qunif(p, -1, 4))
for (p in c(0.05, 0.6)) {
  grid(paste0("dgeom.", p), ks, function(k) dgeom(k, p))
  grid(paste0("pgeom.", p), ks, function(k) pgeom(k, p))
}
np <- list(c(3, 0.4), c(0.7, 0.1))
for (i in 1:2) {
  d <- np[[i]]
  grid(paste0("dnbinom.", i), ks, function(k) dnbinom(k, d[1], d[2]))
  grid(paste0("pnbinom.", i), ks, function(k) pnbinom(k, d[1], d[2]))
}
hx <- c(0, 3, 6, 10, 15)
grid("dhyper", hx, function(x) dhyper(x, 30, 70, 20))
grid("phyper", hx, function(x) phyper(x, 30, 70, 20))
grid("qbinom", ps, function(p) qbinom(p, 40, 0.35))
for (l in c(0.8, 12, 150)) grid(paste0("qpois.", l), ps, function(p) qpois(p, l))

for (nm in c("u", "w", "sk")) {
  x <- get(nm)
  e(paste0(nm, ".mad"), mad(x)); e(paste0(nm, ".mad_raw"), mad(x, constant = 1)); e(paste0(nm, ".iqr"), IQR(x))
  e(paste0(nm, ".trim10"), mean(x, trim = 0.1)); e(paste0(nm, ".trim20"), mean(x, trim = 0.2)); e(paste0(nm, ".trim50"), mean(x, trim = 0.5))
  e(paste0(nm, ".geometric"), exp(mean(log(x)))); e(paste0(nm, ".harmonic"), 1 / mean(1 / x)); e(paste0(nm, ".cv"), sd(x) / mean(x))
  s <- sort(x); g <- floor(length(x) * 0.1); wz <- pmin(pmax(x, s[g + 1]), s[length(x) - g])
  e(paste0(nm, ".winsor_mean"), mean(wz)); e(paste0(nm, ".winsor_sd"), sd(wz))
}

mc <- function(k, m, corr) { r <- mcnemar.test(m, correct = corr); e(paste0(k, ".statistic"), r$statistic); e(paste0(k, ".p_value"), r$p.value) }
m1 <- matrix(c(794, 86, 150, 570), 2, byrow = TRUE); m2 <- matrix(c(12, 9, 3, 20), 2, byrow = TRUE)
mc("mcnemar1", m1, TRUE); mc("mcnemar1_nc", m1, FALSE); mc("mcnemar2", m2, TRUE); mc("mcnemar2_nc", m2, FALSE)

lev <- function(k, g, f) {
  z <- lapply(g, function(v) abs(v - f(v)))
  d <- data.frame(z = unlist(z), k = factor(rep(seq_along(g), sapply(g, length))))
  an <- anova(lm(z ~ k, d)); e(paste0(k, ".statistic"), an$`F value`[1]); e(paste0(k, ".df1"), an$Df[1]); e(paste0(k, ".df2"), an$Df[2]); e(paste0(k, ".p_value"), an$`Pr(>F)`[1])
}
gs <- list(g1 = list(a, b, c3), g2 = list(u, sk, a), g3 = list(a[1:4], sk[1:9]))
for (nm in names(gs)) {
  g <- gs[[nm]]
  r <- bartlett.test(g); e(paste0("bartlett.", nm, ".statistic"), r$statistic); e(paste0("bartlett.", nm, ".df"), r$parameter); e(paste0("bartlett.", nm, ".p_value"), r$p.value)
  lev(paste0("levene.", nm), g, median); lev(paste0("levene_mean.", nm), g, mean)
}

fr <- function(k, m) { r <- friedman.test(m); e(paste0(k, ".statistic"), r$statistic); e(paste0(k, ".df"), r$parameter); e(paste0(k, ".p_value"), r$p.value) }
fr("friedman1", cbind(a, b, c3))
tied <- matrix(c(1, 2, 2, 3, 3, 3, 1, 4, 2, 2, 5, 5, 1, 3, 4, 4, 2, 2, 2, 6, 1, 1, 3, 5), ncol = 4, byrow = TRUE)
fr("friedman_tied", tied)

sw <- function(k, x) { r <- shapiro.test(x); e(paste0(k, ".statistic"), r$statistic); e(paste0(k, ".p_value"), r$p.value) }
sw("shapiro.a", a); sw("shapiro.u", u); sw("shapiro.sk", sk); sw("shapiro.abc", c(a, b, c3))
for (n in c(3, 4, 5, 6, 7, 11, 12, 13, 20)) sw(paste0("shapiro.n", n), sk[1:n])
for (n in c(4, 5, 6, 11, 12)) sw(paste0("shapiro.u", n), u[1:n])

act <- c("a", "a", "a", "b", "b", "b", "b", "c", "c", "c", "a", "b"); prd <- c("a", "a", "b", "b", "b", "c", "b", "c", "c", "a", "a", "b")
tb <- table(act, prd); po <- sum(diag(tb)) / sum(tb); pe <- sum(rowSums(tb) * colSums(tb)) / sum(tb)^2
e("confusion.accuracy", po); e("confusion.kappa", (po - pe) / (1 - pe))
ev("confusion.precision", diag(tb) / colSums(tb)); ev("confusion.recall", diag(tb) / rowSums(tb))

A <- cbind(a, b, c3); B <- cbind(u[1:8], w[1:8], sk[1:8])
ev("mahalanobis", mahalanobis(A, colMeans(A), cov(A)))
ev("mahalanobis_given", mahalanobis(A, c(5, 6, 7), diag(c(1, 2, 0.5))))
n1 <- nrow(A); n2 <- nrow(B); p <- 3
Sp <- ((n1 - 1) * cov(A) + (n2 - 1) * cov(B)) / (n1 + n2 - 2); dd <- colMeans(A) - colMeans(B)
T2 <- (n1 * n2 / (n1 + n2)) * as.numeric(t(dd) %*% solve(Sp) %*% dd); Fs <- (n1 + n2 - p - 1) / (p * (n1 + n2 - 2)) * T2
e("hotelling.t2", T2); e("hotelling.f", Fs); e("hotelling.df1", p); e("hotelling.df2", n1 + n2 - p - 1); e("hotelling.p_value", pf(Fs, p, n1 + n2 - p - 1, lower.tail = FALSE))
# Axes are defined up to sign, so the distances between mapped points are
# compared, not the coordinates.
cm <- cmdscale(dist(A), k = 2, eig = TRUE)
ev("cmdscale.eigenvalues", cm$eig[1:3]); ev("cmdscale.distances", as.vector(dist(cm$points))[1:12]); e("cmdscale.fit", cm$GOF[2])

# Shape, by the three estimators e1071 numbers 1 to 3.
for (nm in c("u", "w", "sk")) {
  x <- get(nm); n <- length(x); m <- mean(x)
  m2 <- mean((x - m)^2); g1 <- mean((x - m)^3) / m2^1.5; g2 <- mean((x - m)^4) / m2^2 - 3
  e(paste0(nm, ".skew1"), g1); e(paste0(nm, ".skew2"), g1 * sqrt(n * (n - 1)) / (n - 2)); e(paste0(nm, ".skew3"), g1 * ((n - 1) / n)^1.5)
  e(paste0(nm, ".kurt1"), g2); e(paste0(nm, ".kurt2"), ((n + 1) * g2 + 6) * (n - 1) / ((n - 2) * (n - 3))); e(paste0(nm, ".kurt3"), (g2 + 3) * (1 - 1 / n)^2 - 3)
}
e("aic", -2 * (-12.5) + 2 * 3); e("bic", -2 * (-12.5) + 3 * log(40))

# Maximum likelihood fits. The normal, log-normal, exponential and Poisson
# estimates have closed forms; for the gamma and Weibull only the
# log-likelihood is compared, because fitdistr searches numerically and stops
# within its own tolerance of the maximum.
suppressMessages(library(MASS))
fits <- function(k, x, d, estimates) {
  f <- suppressWarnings(fitdistr(x, d))
  if (estimates) for (nm in names(f$estimate)) e(paste0(k, ".", nm), f$estimate[[nm]])
  e(paste0(k, ".log_likelihood"), f$loglik); e(paste0(k, ".aic"), AIC(f)); e(paste0(k, ".bic"), BIC(f))
}
for (nm in c("u", "sk")) {
  x <- get(nm)
  fits(paste0("fit.", nm, ".normal"), x, "normal", TRUE); fits(paste0("fit.", nm, ".lognormal"), x, "lognormal", TRUE)
  fits(paste0("fit.", nm, ".exponential"), x, "exponential", TRUE)
  fits(paste0("fit.", nm, ".gamma"), x, "gamma", FALSE); fits(paste0("fit.", nm, ".weibull"), x, "weibull", FALSE)
}
fits("fit.poisson", c(0, 2, 1, 4, 3, 0, 1, 2, 5, 2, 1, 3), "Poisson", TRUE)

# Linear discriminant analysis: posterior probabilities for the fitted rows
# and for new ones.
X <- rbind(A, B, cbind(c3, a, b)[1:6, ]); cls <- factor(c(rep("one", 10), rep("two", 8), rep("zed", 6)))
fit <- lda(X, cls); pr <- predict(fit, X)$posterior
ev("lda.priors", fit$prior); ev("lda.means", as.vector(t(fit$means)))
ev("lda.posterior", as.vector(t(pr[c(1, 5, 11, 15, 19, 24), ])))
e("lda.accuracy", mean(predict(fit, X)$class == cls))
nw <- matrix(c(6, 6.5, 7, 4, 5, 8, 7, 6, 6), ncol = 3, byrow = TRUE)
ev("lda.new", as.vector(t(predict(fit, nw)$posterior)))
ev("lda.new_prior", as.vector(t(predict(lda(X, cls, prior = c(0.2, 0.3, 0.5)), nw)$posterior)))
