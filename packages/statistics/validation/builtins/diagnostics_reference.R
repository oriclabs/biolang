# R reference values for the statistics package's interval functions and
# the diagnostic reports. Needs epitools, vcd, metafor, BlandAltmanLeh,
# MASS and lmtest. See README.md for how to run it.
suppressMessages({library(survival); library(epitools); library(vcd); library(metafor); library(BlandAltmanLeh); library(MASS); library(lmtest)})
e <- function(k, v) cat(sprintf("@%s %.15g\n", k, as.numeric(v)))
ev <- function(k, v) for (i in seq_along(v)) e(paste0(k, ".", i - 1), v[i])
u <- c(1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3)
w <- c(2.1, 2.9, 4.0, 4.4, 6.5, 6.1, 9.2, 8.3, 10.9, 9.9, 13.2, 25.0)
x <- data.frame(wt = c(2.62, 2.32, 3.215, 3.44, 3.46, 3.57, 3.19, 3.15, 3.44, 3.44, 4.07, 1.615, 1.835, 2.465, 3.52), hp = c(110, 93, 110, 175, 105, 245, 62, 95, 123, 123, 180, 52, 65, 97, 150))
x$y <- c(21.0, 22.8, 21.4, 18.7, 18.1, 14.3, 24.4, 22.8, 19.2, 17.8, 16.4, 30.4, 33.9, 21.5, 45.5)
risk <- function(k, e1, n1_, e2, n2_, level) {
  # epitools wants the reference group first and the outcome's "no" column first.
  m <- rbind(c(n2_, e2), c(n1_, e1))
  rr <- suppressWarnings(epitools::riskratio(m, method = "wald", conf.level = level))$measure[2, ]
  or <- suppressWarnings(epitools::oddsratio(m, method = "wald", conf.level = level))$measure[2, ]
  rd <- prop.test(c(e1, e2), c(e1 + n1_, e2 + n2_), correct = FALSE, conf.level = level)
  e(paste0(k, ".relative_risk.estimate"), rr[1]); e(paste0(k, ".relative_risk.lower"), rr[2]); e(paste0(k, ".relative_risk.upper"), rr[3])
  e(paste0(k, ".odds_ratio.estimate"), or[1]); e(paste0(k, ".odds_ratio.lower"), or[2]); e(paste0(k, ".odds_ratio.upper"), or[3])
  e(paste0(k, ".risk_difference.estimate"), rd$estimate[1] - rd$estimate[2]); e(paste0(k, ".risk_difference.lower"), rd$conf.int[1]); e(paste0(k, ".risk_difference.upper"), rd$conf.int[2])
  e(paste0(k, ".risk_1"), rd$estimate[1]); e(paste0(k, ".risk_2"), rd$estimate[2]) }
risk("risk", 12, 5, 7, 14, 0.95); risk("risk90", 30, 70, 18, 82, 0.90)
kap <- function(k, m) { r <- Kappa(m); ci <- confint(r); e(paste0(k, ".kappa"), r$Unweighted[1]); e(paste0(k, ".lower"), ci[1, 1]); e(paste0(k, ".upper"), ci[1, 2])
  e(paste0(k, ".observed_agreement"), sum(diag(m)) / sum(m)); e(paste0(k, ".chance_agreement"), sum(rowSums(m) * colSums(m)) / sum(m)^2) }
kap("kappa", matrix(c(20, 5, 2, 3, 15, 4, 1, 6, 18), nrow = 3, byrow = TRUE)); kap("kappa2", matrix(c(40, 9, 6, 45), nrow = 2, byrow = TRUE))
ba <- bland.altman.stats(u, w, two = qnorm(0.975))
e("loa.bias", ba$mean.diffs); e("loa.lower_limit", ba$lower.limit); e("loa.upper_limit", ba$upper.limit); e("loa.sd_of_differences", ba$critical.diff / qnorm(0.975))
e("loa.bias_lower", ba$CI.lines["mean.diff.ci.lower"]); e("loa.bias_upper", ba$CI.lines["mean.diff.ci.upper"])
yi <- c(0.2, 0.9, -0.3, 0.4, 0.6); vi <- c(0.04, 0.09, 0.02, 0.06, 0.05)
r <- rma(yi, vi, method = "DL"); p <- predict(r, pi.type = "Riley")
e("pred_int.pooled_effect", r$beta[1]); e("pred_int.pooled_lower", r$ci.lb); e("pred_int.pooled_upper", r$ci.ub); e("pred_int.tau_squared", r$tau2); e("pred_int.q", r$QE); e("pred_int.i_squared", r$I2)
e("pred_int.prediction_lower", p$pi.lb); e("pred_int.prediction_upper", p$pi.ub)
r <- prop.test(3, 40, correct = FALSE); e("prop_ci.lower", r$conf.int[1]); e("prop_ci.upper", r$conf.int[2])
r <- t.test(u, conf.level = 0.99); e("mean_ci.lower", r$conf.int[1]); e("mean_ci.upper", r$conf.int[2]); e("mean_ci.multiplier", qt(0.995, 11))
f <- lm(w ~ u); e("lin.slope", coef(f)[2]); e("lin.intercept", coef(f)[1]); ev("lin.cook", cooks.distance(f)); e("lin.max_cook", max(cooks.distance(f))); e("lin.mse", summary(f)$sigma^2); e("lin.dw", dwtest(f)$statistic)
ev("lin.residuals", resid(f)); ev("lin.fitted", fitted(f))
qqc <- function(r) { q <- qqnorm(r, plot.it = FALSE); cor(q$x, q$y) }
e("lin.qq", qqc(resid(f)))
f <- lm(y ~ hp + wt, x); s <- summary(f)
e("mlin.r2", s$r.squared); e("mlin.adj", s$adj.r.squared); e("mlin.max_cook", max(cooks.distance(f))); e("mlin.mse", s$sigma^2); e("mlin.dw", dwtest(f)$statistic); e("mlin.df", f$df.residual)
vif <- sapply(c("hp", "wt"), function(v) 1 / (1 - summary(lm(as.formula(paste(v, "~", setdiff(c("hp", "wt"), v))), x))$r.squared)); e("mlin.max_vif", max(vif))
ci <- confint(f)
for (i in 1:3) { p <- paste0("mlin.coef.", i - 1); e(paste0(p, ".estimate"), s$coefficients[i, 1]); e(paste0(p, ".standard_error"), s$coefficients[i, 2]); e(paste0(p, ".p_value"), s$coefficients[i, 4]); e(paste0(p, ".confidence_lower"), ci[i, 1]); e(paste0(p, ".confidence_upper"), ci[i, 2]) }
e("mlin.coef.1.vif", vif[1]); e("mlin.coef.2.vif", vif[2]); e("mlin.qq", qqc(resid(f)))
# Convention: the Huber scale is the MAD about the median of the residuals.
# MASS::rlm uses median(|residual|) / 0.6745 without centring, so the same
# iteration is written out here with the centred scale.
X <- cbind(1, x$hp, x$wt); beta <- coef(f)
for (it in 1:500) { r <- x$y - X %*% beta; s <- median(abs(r - median(r))) / qnorm(0.75); wgt <- as.vector(pmin(1, 1.345 / (abs(r) / s))); nb <- solve(t(X) %*% (wgt * X), t(X) %*% (wgt * x$y)); if (max(abs(nb - beta)) < 1e-13) break; beta <- nb }
for (i in 1:3) { e(paste0("rob.coef.", i - 1, ".huber_estimate"), beta[i]); e(paste0("rob.coef.", i - 1, ".ols_estimate"), coef(f)[i]) }
e("rob.scale", s); e("rob.min_weight", min(wgt))
wt <- c(1, 2, 1, 3, 1, 2, 2, 1, 4, 1, 1, 2); wm <- sum(wt * u) / sum(wt)
e("wsum.mean", wm); e("wsum.neff", sum(wt)^2 / sum(wt^2)); e("wsum.deff", length(u) * sum(wt^2) / sum(wt)^2); e("wsum.max_share", max(wt) / sum(wt))
# Convention: the reliability-weight variance, divisor sum(w) - sum(w^2)/sum(w).
e("wsum.variance", sum(wt * (u - wm)^2) / (sum(wt) - sum(wt^2) / sum(wt)))
a <- acf(u, lag.max = 3, plot = FALSE)$acf[2:4]; for (i in 1:3) e(paste0("ts.acf.", i - 1, ".autocorrelation"), a[i])
b <- Box.test(u, lag = 3, type = "Ljung-Box"); e("ts.q", b$statistic); e("ts.p", b$p.value)
tt <- seq_along(u); e("ts.order_cor", cor(tt, u)); e("ts.trend", coef(lm(u ~ tt))[2]); e("ts.diff_mean", mean(diff(u))); e("ts.diff_sd", sd(diff(u))); e("ts.threshold", qnorm(0.975) / sqrt(length(u)))
icc <- function(k, g) { g <- factor(g); s <- summary(aov(u ~ g))[[1]]; msb <- s$`Mean Sq`[1]; msw <- s$`Mean Sq`[2]; n <- table(g); n0 <- (sum(n) - sum(n^2) / sum(n)) / (length(n) - 1)
  e(paste0(k, ".msb"), msb); e(paste0(k, ".icc"), (msb - msw) / (msb + (n0 - 1) * msw)); n0 }
n0 <- icc("clus", rep(c("a", "b", "c", "d"), each = 3)); e("clus.grand", mean(u))
n0 <- icc("clus_unbal", c("a", "a", "a", "a", "a", "b", "b", "c", "c", "c", "d", "d")); e("clus_unbal.size", n0)
f <- lm(w ~ u); e("rel.pearson", cor(u, w)); e("rel.spearman", cor(u, w, method = "spearman")); e("rel.slope", coef(f)[2]); e("rel.intercept", coef(f)[1]); e("rel.r2", summary(f)$r.squared)
n <- length(w); m <- mean(w); m2 <- mean((w - m)^2); g1 <- mean((w - m)^3) / m2^1.5; g2 <- mean((w - m)^4) / m2^2 - 3
# Convention: skewness is the adjusted (type 2) estimate, as in Excel and
# SPSS; excess kurtosis is the plain moment ratio (type 1).
e("shape.skew", g1 * sqrt(n * (n - 1)) / (n - 2)); e("shape.kurt", g2)
e("shape.q1", quantile(w, .25)); e("shape.q3", quantile(w, .75)); e("shape.iqr", IQR(w)); e("shape.sd", sd(w)); e("shape.variance", var(w)); e("shape.mad", mad(w, constant = 1)); e("shape.qq", qqc(w))
e("cmp.variance_ratio", max(var(u), var(w)) / min(var(u), var(w)))
st <- c(5, 8, 12, 15, 20, 22, 30, 31, 40, 44, 51, 60); se <- c(1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1)
for (ty in c("log", "log-log")) { k <- summary(survfit(Surv(st, se) ~ 1, conf.type = ty)); nm <- sub("-", "", ty); ev(paste0("km_", nm, ".ci_lower"), k$lower[1:8]); ev(paste0("km_", nm, ".ci_upper"), k$upper[1:8]) }
w5 <- c(2.1, 2.9, 4.0, 4.4, 6.5, 6.1, 9.2, 8.3, 10.9, 9.9, 13.2, 5.0)
e("spearman_exact.p_value", cor.test(u, w5, method = "spearman", exact = TRUE)$p.value); e("kendall_exact.p_value", cor.test(u, w5, method = "kendall", exact = TRUE)$p.value)
