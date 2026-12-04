# R reference values for the statistical builtins.
#
#   Rscript builtins_reference.R > reference.txt
#   bl run builtins_biolang.bl > biolang.txt
#   python compare.py reference.txt biolang.txt
#
# Each line is "@key value". Where BioLang follows a convention other than
# R's default, the R call below asks for that convention and says so.
suppressMessages(library(survival))
e <- function(k, v) cat(sprintf("@%s %.15g\n", k, as.numeric(v)))
ev <- function(k, v) for (i in seq_along(v)) e(paste0(k, ".", i - 1), v[i])
a <- c(5.1, 4.9, 6.2, 5.8, 6.0, 5.5, 5.3, 6.7, 4.4, 5.9)
b <- c(6.3, 5.8, 7.1, 6.0, 6.9, 6.6, 5.2, 7.4, 5.5, 6.1)
c3 <- c(7.0, 6.1, 7.9, 6.4, 7.2, 8.1, 6.8, 7.7, 6.0, 7.3)
u <- c(1.2, 3.4, 2.2, 5.9, 4.1, 7.7, 6.3, 9.8, 8.0, 11.5, 10.1, 3.3)
w <- c(2.1, 2.9, 4.0, 4.4, 6.5, 6.1, 9.2, 8.3, 10.9, 9.9, 13.2, 5.0)
tt <- function(k, r) { e(paste0(k, ".statistic"), r$statistic); e(paste0(k, ".t_statistic"), r$statistic); e(paste0(k, ".p_value"), r$p.value); e(paste0(k, ".df"), r$parameter); e(paste0(k, ".confidence_lower"), r$conf.int[1]); e(paste0(k, ".confidence_upper"), r$conf.int[2]); e(paste0(k, ".standard_error"), r$stderr) }
r <- t.test(a, b, var.equal = TRUE); tt("ttest", r)
sp <- sqrt((9 * var(a) + 9 * var(b)) / 18); e("ttest.cohens_d", (mean(a) - mean(b)) / sp); e("ttest.mean_diff", mean(a) - mean(b))
e("ttest.hedges_g", (mean(a) - mean(b)) / sp * (1 - 3 / (4 * 18 - 1)))
tt("ttest_paired", t.test(a, b, paired = TRUE)); e("ttest_paired.cohens_dz", mean(a - b) / sd(a - b))
# Convention: the interval is for the difference from the null value.
r <- t.test(a, mu = 5); r$conf.int <- r$conf.int - 5; tt("ttest_one", r); e("ttest_one.cohens_d", (mean(a) - 5) / sd(a))
y <- c(a, b, c3); g <- factor(rep(1:3, each = 10))
fit <- aov(y ~ g); s <- summary(fit)[[1]]
e("anova.f_statistic", s$`F value`[1]); e("anova.p_value", s$`Pr(>F)`[1]); e("anova.ss_between", s$`Sum Sq`[1]); e("anova.ss_within", s$`Sum Sq`[2])
e("anova.eta_squared", s$`Sum Sq`[1] / sum(s$`Sum Sq`)); e("anova.omega_squared", (s$`Sum Sq`[1] - 2 * s$`Mean Sq`[2]) / (sum(s$`Sum Sq`) + s$`Mean Sq`[2]))
ev("anova.group_variances", tapply(y, g, var))
k <- kruskal.test(y, g); e("kruskal.statistic", k$statistic); e("kruskal.p_value", k$p.value); # Convention: (H - k + 1) / (n - k), not H / (n - 1).
e("kruskal.epsilon_squared", (k$statistic - 3 + 1) / (30 - 3))
ev("kruskal.group_rank_sums", tapply(rank(y), g, sum))
tk <- TukeyHSD(fit)$g
for (i in 1:3) { p <- paste0("tukey.", i - 1); e(paste0(p, ".mean_difference"), -tk[i, "diff"]); e(paste0(p, ".confidence_lower"), -tk[i, "upr"]); e(paste0(p, ".confidence_upper"), -tk[i, "lwr"]); e(paste0(p, ".p_adjusted"), tk[i, "p adj"]) }
gl <- list(a, b, c3); pr <- list(c(1, 2), c(1, 3), c(2, 3)); pv <- c()
for (i in 1:3) { r <- t.test(gl[[pr[[i]][1]]], gl[[pr[[i]][2]]]); p <- paste0("pairwise.", i - 1); e(paste0(p, ".statistic"), r$statistic); e(paste0(p, ".df"), r$parameter); e(paste0(p, ".p_value"), r$p.value); e(paste0(p, ".standard_error"), r$stderr); pv <- c(pv, r$p.value) }
pa <- p.adjust(pv, "holm"); for (i in 1:3) e(paste0("pairwise.", i - 1, ".p_adjusted"), pa[i])
r <- chisq.test(c(20, 30, 50), p = c(25, 25, 50) / 100); e("chisq_gof.statistic", r$statistic); e("chisq_gof.p_value", r$p.value)
r <- chisq.test(matrix(c(12, 5, 9, 7, 14, 11), nrow = 2, byrow = TRUE), correct = FALSE); e("chisq_cont.statistic", r$statistic); e("chisq_cont.p_value", r$p.value)
# Convention: a 2x2 table gets the Yates correction, as in R by default.
r <- chisq.test(matrix(c(12, 5, 7, 14), nrow = 2, byrow = TRUE), correct = TRUE); e("chisq_2x2.statistic", r$statistic); e("chisq_2x2.p_value", r$p.value)
arr <- array(c(10, 15, 20, 25, 8, 20, 12, 30, 15, 11, 9, 14), dim = c(2, 2, 3))
mh <- mantelhaen.test(arr, correct = FALSE); or <- as.numeric(mh$estimate); e("mh.common_odds_ratio", or)
bd <- 0; sd_ <- 0; sv <- 0; ex <- c(); vv <- c()
for (j in 1:3) { m <- arr[, , j]; aa <- m[1, 1]; n1 <- sum(m[1, ]); n0 <- sum(m[2, ]); m1 <- sum(m[, 1])
  f <- function(A) A * (n0 - m1 + A) / ((n1 - A) * (m1 - A)) - or
  lo <- max(0, m1 - n0) + 1e-9; hi <- min(n1, m1) - 1e-9; A <- uniroot(f, c(lo, hi), tol = 1e-14)$root
  v <- 1 / (1 / A + 1 / (n1 - A) + 1 / (m1 - A) + 1 / (n0 - m1 + A)); bd <- bd + (aa - A)^2 / v; sd_ <- sd_ + (aa - A); sv <- sv + v; ex <- c(ex, A); vv <- c(vv, v) }
e("mh.breslow_day_statistic", bd); e("mh.breslow_day_p_value", pchisq(bd, 2, lower.tail = FALSE)); e("mh.tarone_statistic", bd - sd_^2 / sv); e("mh.tarone_p_value", pchisq(bd - sd_^2 / sv, 2, lower.tail = FALSE))
ev("mh.expected_exposed_cases", ex); ev("mh.variances", vv)
r <- fisher.test(matrix(c(8, 2, 1, 5), nrow = 2, byrow = TRUE)); e("fisher.p_value", r$p.value); # The conditional estimate and its limits are left out: fisher.test finds
# them with uniroot at its default tolerance, so R is only good to 3 digits.
e("fisher.odds_ratio", 8 * 5 / (2 * 1))
r <- wilcox.test(a, b, exact = FALSE, correct = TRUE); e("wilcoxon.statistic", r$statistic); e("wilcoxon.p_value", r$p.value)
r <- wilcox.test(u, w, paired = TRUE, exact = FALSE, correct = FALSE); e("wilcoxon_paired.w_positive", r$statistic); e("wilcoxon_paired.p_value", r$p.value)
s <- summary(lm(w ~ u)); e("lm1.slope", s$coefficients[2, 1]); e("lm1.intercept", s$coefficients[1, 1]); e("lm1.r_squared", s$r.squared); e("lm1.p_value", s$coefficients[2, 4]); e("lm1.std_error", s$coefficients[2, 2])
r <- ks.test(a, c3); e("ks.statistic", r$statistic); e("ks.p_value", r$p.value)
# Convention: rank correlations use the large-sample p-value (exact = FALSE).
r <- cor.test(u, w, method = "spearman", exact = FALSE); e("spearman.coefficient", r$estimate); e("spearman.p_value", r$p.value)
r <- cor.test(u, w, method = "kendall", exact = FALSE); e("kendall.coefficient", r$estimate); e("kendall.p_value", r$p.value)
r <- suppressWarnings(cor.test(a, b, method = "spearman", exact = FALSE)); e("spearman_ties.coefficient", r$estimate); e("spearman_ties.p_value", r$p.value)
e("cor", cor(a, b))
st <- c(5, 8, 12, 15, 20, 22, 30, 31, 40, 44, 51, 60); se <- c(1, 1, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1)
# Convention: plain (linear) intervals; R defaults to the log type.
km <- summary(survfit(Surv(st, se) ~ 1, conf.type = "plain")); km$lower[is.na(km$lower)] <- 0; km$upper[is.na(km$upper)] <- 0; ev("km.times", km$time); ev("km.at_risk", km$n.risk); ev("km.survival", km$surv); ev("km.ci_lower", km$lower); ev("km.ci_upper", km$upper)
lt <- c(5, 8, 12, 15, 20, 26, 9, 14, 22, 30, 31, 40); le <- c(1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 0, 1); lg <- rep(1:2, each = 6)
r <- survdiff(Surv(lt, le) ~ lg); e("logrank.statistic", r$chisq); e("logrank.p_value", pchisq(r$chisq, 1, lower.tail = FALSE))
meta <- function(k, y, v, random) { wt <- 1 / v; fx <- sum(wt * y) / sum(wt); Q <- sum(wt * (y - fx)^2); df <- length(y) - 1
  tau2 <- max(0, (Q - df) / (sum(wt) - sum(wt^2) / sum(wt))); if (random) wt <- 1 / (v + tau2)
  est <- sum(wt * y) / sum(wt); s <- sqrt(1 / sum(wt))
  e(paste0(k, ".pooled_effect"), est); e(paste0(k, ".se"), s); e(paste0(k, ".ci_lower"), est - qnorm(.975) * s); e(paste0(k, ".ci_upper"), est + qnorm(.975) * s)
  e(paste0(k, ".q_stat"), Q); e(paste0(k, ".p_q"), pchisq(Q, df, lower.tail = FALSE)); e(paste0(k, ".i_squared"), max(0, (Q - df) / Q) * 100); if (random) e(paste0(k, ".tau_squared"), tau2) }
my <- c(0.2, 0.9, -0.3, 0.4); mv <- c(0.04, 0.09, 0.02, 0.06)
meta("meta_fixed", my, mv, FALSE); meta("meta_random", my, mv, TRUE)
e("power_t_n.n", ceiling(power.t.test(delta = 0.5, power = 0.8)$n))
# Convention: both rejection tails are counted (strict = TRUE).
e("power_t_power.power", power.t.test(n = 20, delta = 0.5, strict = TRUE)$power)
e("power_prop_power.power", power.prop.test(n = 50, p1 = 0.3, p2 = 0.5)$power)
e("power_prop_n.n_raw", power.prop.test(power = 0.9, p1 = 0.3, p2 = 0.5)$n)
e("power_analysis.n", ceiling(power.t.test(delta = 0.5, power = 0.8)$n))
n <- 100; p <- (2 * 30 + 50) / 200; ex <- c(p^2, 2 * p * (1 - p), (1 - p)^2) * n; x2 <- sum((c(30, 50, 20) - ex)^2 / ex)
e("hw.chi2", x2); e("hw.p_value", pchisq(x2, 1, lower.tail = FALSE)); e("hw.p", p)
e("desc.mean", mean(u)); e("desc.median", median(u)); e("desc.sd", sd(u)); e("desc.var", var(u))
e("desc.q10", quantile(u, .1)); e("desc.q25", quantile(u, .25)); e("desc.q75", quantile(u, .75)); e("desc.q90", quantile(u, .9))
e("dist.dbinom", dbinom(3, 10, .4)); e("dist.pbinom", pbinom(3, 10, .4)); e("dist.dpois", dpois(3, 2.5)); e("dist.ppois", ppois(3, 2.5))
e("dist.dexp", dexp(1.2, .7)); e("dist.pexp", pexp(1.2, .7)); e("dist.dunif", dunif(.3, 0, 2)); e("dist.punif", punif(.3, 0, 2))
e("dist.dnorm", dnorm(1.3, 1, 2)); e("dist.pnorm", pnorm(1.3, 1, 2)); e("dist.qnorm", qnorm(.83, 1, 2)); e("dist.qnorm_tail", qnorm(1e-4)); e("dist.pnorm_tail", pnorm(-6.5))
e("dist.pt", pt(1.7, 7)); e("dist.pt_neg", pt(-3.2, 2.5)); e("dist.qt", qt(.9, 7)); e("dist.qt_small", qt(.975, 1)); e("dist.qt_tail", qt(.0005, 30))
e("dist.dbinom_big", dbinom(400, 1000, .4)); e("dist.ppois_big", ppois(120, 100)); e("dist.pbinom_big", pbinom(380, 1000, .4))
ps <- c(0.01, 0.04, 0.03, 0.2, 0.001, 0.5, 0.04)
for (m in c("holm", "bonferroni", "BH", "fdr", "hochberg", "BY", "hommel")) ev(paste0("padj_", m), p.adjust(ps, m))
d <- data.frame(y = c(21.0, 22.8, 21.4, 18.7, 18.1, 14.3, 24.4, 22.8, 19.2, 17.8, 16.4, 30.4, 33.9, 21.5, 15.5), wt = c(2.62, 2.32, 3.215, 3.44, 3.46, 3.57, 3.19, 3.15, 3.44, 3.44, 4.07, 1.615, 1.835, 2.465, 3.52), hp = c(110, 93, 110, 175, 105, 245, 62, 95, 123, 123, 180, 52, 65, 97, 150), k = c(3, 1, 2, 6, 2, 9, 0, 1, 4, 3, 7, 0, 1, 2, 5))
s <- summary(lm(y ~ wt + hp, d)); ev("lm2.coefficients", s$coefficients[, 1]); ev("lm2.std_errors", s$coefficients[, 2]); ev("lm2.t_values", s$coefficients[, 3]); ev("lm2.p_values", s$coefficients[, 4])
e("lm2.r_squared", s$r.squared); e("lm2.adj_r_squared", s$adj.r.squared); e("lm2.f_statistic", s$fstatistic[1]); e("lm2.f_p_value", pf(s$fstatistic[1], s$fstatistic[2], s$fstatistic[3], lower.tail = FALSE))
s <- summary(lm(y ~ wt, d)); e("lm1t.slope", s$coefficients[2, 1]); e("lm1t.intercept", s$coefficients[1, 1]); e("lm1t.r_squared", s$r.squared); e("lm1t.p_value", s$coefficients[2, 4]); e("lm1t.std_error", s$coefficients[2, 2])
g <- data.frame(y = c(0, 0, 1, 0, 1, 0, 1, 1, 0, 1, 1, 0, 1, 0, 1, 1), a = c(1, 2, 3, 4, 5, 6, 7, 8, 2, 9, 4, 6, 3, 1, 8, 5), b = c(0.5, 1.5, 0.2, 2.5, 1.0, 3.0, 2.0, 0.7, 1.9, 1.1, 2.2, 0.9, 3.0, 2.4, 0.3, 1.6))
gm <- function(k, f, stat) { s <- summary(f); ev(paste0(k, ".coefficients"), s$coefficients[, 1]); ev(paste0(k, ".standard_errors"), s$coefficients[, 2]); ev(paste0(k, ".p_values"), s$coefficients[, 4]); e(paste0(k, ".aic"), AIC(f)); if (stat == "ll") e(paste0(k, ".log_likelihood"), logLik(f)) else e(paste0(k, ".deviance"), deviance(f)) }
# R stops iterating at a relative deviance change of 1e-8, which leaves its
# standard errors good to about 4 digits; iterate to convergence instead.
tight <- glm.control(epsilon = 1e-14, maxit = 100)
gm("glm_bin2", glm(y ~ a + b, binomial, g, control = tight), "ll"); gm("glm_bin1", glm(y ~ a, binomial, g, control = tight), "ll")
gm("glm_pois2", glm(k ~ wt + hp, poisson, d, control = tight), "dev"); gm("glm_pois1", glm(k ~ hp, poisson, d, control = tight), "dev")
cx <- function(k, f) { s <- summary(f); ev(paste0(k, ".coefficients"), s$coefficients[, 1]); ev(paste0(k, ".standard_errors"), s$coefficients[, 3]); ev(paste0(k, ".pvalues"), s$coefficients[, 5]); ev(paste0(k, ".hazard_ratios"), s$conf.int[, 1]); ev(paste0(k, ".hazard_ratio_lower"), s$conf.int[, 3]); ev(paste0(k, ".hazard_ratio_upper"), s$conf.int[, 4]); e(paste0(k, ".concordance"), s$concordance[1]) }
x1 <- c(51, 62, 57, 70, 45, 66, 54, 73, 49, 58, 61, 47); x2 <- c(0, 0, 1, 1, 1, 1, 0, 1, 0, 1, 0, 1)
cx("cox", coxph(Surv(st, se) ~ x1 + x2))
ct <- c(5, 5, 8, 8, 8, 12, 15, 15, 20, 22); ce <- c(1, 1, 1, 0, 1, 1, 1, 1, 0, 1); cxv <- c(51, 62, 57, 70, 45, 66, 54, 73, 49, 58)
# Convention: cox_ph() handles tied event times with the Breslow method;
# stats_cox_diagnostics() offers Efron, which is R's default.
cx("cox_ties", coxph(Surv(ct, ce) ~ cxv, ties = "breslow"))
r <- prop.test(9, 10, correct = FALSE); e("prop_ci.lower", r$conf.int[1]); e("prop_ci.upper", r$conf.int[2])
r <- prop.test(37, 120, correct = FALSE); e("prop_ci2.lower", r$conf.int[1]); e("prop_ci2.upper", r$conf.int[2])
r <- t.test(u); e("mean_ci.lower", r$conf.int[1]); e("mean_ci.upper", r$conf.int[2]); e("mean_ci.standard_error", r$stderr)
z <- qnorm(.975); r1 <- 12 / 17; r2 <- 7 / 21
e("risk.risk_difference.estimate", r1 - r2); sed <- sqrt(r1 * (1 - r1) / 17 + r2 * (1 - r2) / 21); e("risk.risk_difference.lower", r1 - r2 - z * sed); e("risk.risk_difference.upper", r1 - r2 + z * sed)
slr <- sqrt(1 / 12 - 1 / 17 + 1 / 7 - 1 / 21); e("risk.relative_risk.estimate", r1 / r2); e("risk.relative_risk.lower", exp(log(r1 / r2) - z * slr)); e("risk.relative_risk.upper", exp(log(r1 / r2) + z * slr))
slo <- sqrt(1 / 12 + 1 / 5 + 1 / 7 + 1 / 14); o <- 12 * 14 / (5 * 7); e("risk.odds_ratio.estimate", o); e("risk.odds_ratio.lower", exp(log(o) - z * slo)); e("risk.odds_ratio.upper", exp(log(o) + z * slo))
km_ <- matrix(c(20, 5, 2, 3, 15, 4, 1, 6, 18), nrow = 3, byrow = TRUE); N <- sum(km_); po <- sum(diag(km_)) / N; pe <- sum(rowSums(km_) * colSums(km_)) / N^2; kap <- (po - pe) / (1 - pe)
e("kappa.kappa", kap); e("kappa.observed_agreement", po); e("kappa.chance_agreement", pe)
dd <- u - w; e("loa.bias", mean(dd)); e("loa.sd_of_differences", sd(dd)); e("loa.lower_limit", mean(dd) - z * sd(dd)); e("loa.upper_limit", mean(dd) + z * sd(dd))
