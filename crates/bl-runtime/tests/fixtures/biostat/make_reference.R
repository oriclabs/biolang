# Reference values for biostat_conformance_tests.rs, and the data they use.
#
#   Rscript make_reference.R > reference.txt
#
# R 4.6.1 with irr, vcd, dunn.test and BlandAltmanLeh. Nothing here is
# computed by BioLang.
options(digits = 15)
p <- function(tag, ...) cat(tag, formatC(c(...), digits = 15, format = "g"), "\n")

# PlantGrowth, the three groups.
ctrl <- c(4.17, 5.58, 5.18, 6.11, 4.50, 4.61, 5.17, 4.53, 5.33, 5.14)
trt1 <- c(4.81, 4.17, 4.41, 3.59, 5.87, 3.83, 6.03, 4.89, 4.32, 4.69)
trt2 <- c(6.31, 5.12, 5.54, 5.50, 5.37, 5.29, 4.92, 6.15, 5.80, 5.26)
y <- c(ctrl, trt1, trt2); g <- factor(rep(c("ctrl", "trt1", "trt2"), each = 10))

# Hollander & Wolfe's base-running times: 22 players, three ways round first base.
rounding <- matrix(c(5.40, 5.50, 5.55, 5.85, 5.70, 5.75, 5.20, 5.60, 5.50, 5.55, 5.50, 5.40,
  5.90, 5.85, 5.70, 5.45, 5.55, 5.60, 5.40, 5.40, 5.35, 5.45, 5.50, 5.35,
  5.25, 5.15, 5.00, 5.85, 5.80, 5.70, 5.25, 5.20, 5.10, 5.65, 5.55, 5.45,
  5.60, 5.35, 5.45, 5.05, 5.00, 4.95, 5.50, 5.50, 5.40, 5.45, 5.55, 5.50,
  5.55, 5.55, 5.35, 5.45, 5.50, 5.55, 5.50, 5.45, 5.25, 5.65, 5.60, 5.40,
  5.70, 5.65, 5.55, 6.30, 6.30, 6.25), ncol = 3, byrow = TRUE)
write.table(rounding, "rounding_times.csv", sep = ",", row.names = FALSE, col.names = c("round_out", "narrow", "wide"))

# --- Repeated-measures ANOVA with sphericity corrections ---------------------
mlm <- lm(rounding ~ 1); idata <- data.frame(cond = factor(1:3))
s <- anova(mlm, X = ~1, idata = idata, test = "Spherical")
p("rm anova F df1 df2 p gg_eps hf_eps p_gg p_hf", s$F[1], s$`num Df`[1], s$`den Df`[1], s$`Pr(>F)`[1],
  attr(s, "heading") |> (\(h) as.numeric(sub(".*: +", "", grep("Greenhouse", h, value = TRUE))))(),
  attr(s, "heading") |> (\(h) as.numeric(sub(".*: +", "", grep("Huynh", h, value = TRUE))))(),
  s$`G-G Pr`[1], s$`H-F Pr`[1])
long <- data.frame(v = as.vector(rounding), subj = factor(rep(1:22, 3)), cond = factor(rep(1:3, each = 22)))
aa <- summary(aov(v ~ cond + Error(subj / cond), long))
p("rm ss subjects cond error", aa[[1]][[1]]$`Sum Sq`, aa[[2]][[1]]$`Sum Sq`)
mt <- mauchly.test(mlm, X = ~1, idata = idata); p("mauchly W p", mt$statistic, mt$p.value)

# --- Two-way ANOVA, unbalanced ----------------------------------------------
tw <- data.frame(
  y = c(12.1, 14.3, 11.8, 15.2, 16.9, 18.4, 17.7, 13.5, 12.9, 21.0, 22.4, 19.8, 20.5, 23.1, 15.5, 14.8, 16.2, 25.3, 27.1, 24.6),
  a = factor(c("lo", "lo", "lo", "lo", "lo", "lo", "lo", "lo", "lo", "hi", "hi", "hi", "hi", "hi", "hi", "hi", "hi", "hi", "hi", "hi")),
  b = factor(c("x", "x", "x", "y", "y", "y", "y", "z", "z", "x", "x", "x", "x", "x", "y", "y", "y", "z", "z", "z")))
write.csv(tw, "twoway_unbalanced.csv", row.names = FALSE)
t1 <- anova(lm(y ~ a * b, tw)); p("twoway type1 ss", t1$`Sum Sq`); p("twoway type1 df", t1$Df); p("twoway type1 F", t1$`F value`[1:3]); p("twoway type1 p", t1$`Pr(>F)`[1:3])
rss <- function(f) deviance(lm(f, tw)); full <- lm(y ~ a * b, tw); mse <- deviance(full) / df.residual(full)
ss2 <- c(rss(y ~ b) - rss(y ~ a + b), rss(y ~ a) - rss(y ~ a + b), rss(y ~ a + b) - rss(y ~ a * b))
p("twoway type2 ss", ss2); p("twoway type2 F", ss2 / c(1, 2, 2) / mse); p("twoway type2 p", pf(ss2 / c(1, 2, 2) / mse, c(1, 2, 2), df.residual(full), lower.tail = FALSE))
t3 <- drop1(lm(y ~ a * b, tw, contrasts = list(a = contr.sum, b = contr.sum)), . ~ ., test = "F")
p("twoway type3 ss", t3$`Sum of Sq`[2:4]); p("twoway type3 F", t3$`F value`[2:4]); p("twoway type3 p", t3$`Pr(>F)`[2:4])

# --- Dunn's test -------------------------------------------------------------
suppressMessages(library(dunn.test))
for (meth in c("none", "bonferroni", "holm", "bh")) {
  d <- dunn.test(y, g, method = meth, kw = FALSE, table = FALSE, altp = TRUE)
  p(paste("dunn", meth, paste(d$comparisons, collapse = "|"), "z"), d$Z); p(paste("dunn", meth, "p"), d$altP); p(paste("dunn", meth, "padj"), d$altP.adjusted)
}

# --- Agreement ---------------------------------------------------------------
suppressMessages(library(irr)); suppressMessages(library(vcd))
r1 <- c("a", "a", "b", "b", "c", "a", "b", "c", "c", "a", "b", "b", "a", "c", "c", "a", "a", "b", "c", "b", "a", "b", "c", "a", "b")
r2 <- c("a", "b", "b", "b", "c", "a", "a", "c", "b", "a", "b", "c", "a", "c", "c", "a", "b", "b", "c", "b", "a", "b", "a", "a", "b")
k <- kappa2(data.frame(r1, r2)); p("kappa irr value z p", k$value, k$statistic, k$p.value)
vk <- Kappa(table(r1, r2)); p("kappa vcd unweighted value ase ci", vk$Unweighted, confint(vk)[1, ])
o1 <- c(1, 2, 3, 4, 2, 3, 1, 4, 4, 2, 3, 3, 1, 2, 4, 1, 3, 2, 4, 3); o2 <- c(1, 2, 2, 4, 3, 3, 2, 4, 3, 2, 4, 3, 1, 1, 4, 2, 3, 2, 3, 3)
p("kappa linear", kappa2(data.frame(o1, o2), "equal")$value, kappa2(data.frame(o1, o2), "equal")$statistic)
p("kappa quadratic", kappa2(data.frame(o1, o2), "squared")$value, kappa2(data.frame(o1, o2), "squared")$statistic)
ratings <- matrix(c(9, 2, 5, 8, 6, 1, 3, 2, 8, 4, 6, 8, 7, 1, 2, 6, 10, 5, 6, 9, 6, 2, 4, 7), ncol = 4, byrow = TRUE)
for (model in c("oneway", "twoway")) for (type in c("consistency", "agreement")) for (unit in c("single", "average")) {
  if (model == "oneway" && type == "agreement") next
  i <- icc(ratings, model, type, unit); p(paste("icc", model, type, unit), i$value, i$Fvalue, i$df1, i$df2, i$p.value, i$lbound, i$ubound)
}
suppressMessages(library(BlandAltmanLeh))
ba_a <- c(494, 395, 516, 434, 476, 557, 413, 442, 650, 433, 417, 656, 267, 478, 178, 423, 427)
ba_b <- c(512, 430, 520, 428, 500, 600, 364, 380, 658, 445, 432, 626, 260, 477, 259, 350, 451)
bs <- bland.altman.stats(ba_a, ba_b); p("bland altman mean sd lower upper", bs$mean.diffs, sd(bs$diffs), bs$lower.limit, bs$upper.limit); p("bland altman ci", bs$CI.lines)
