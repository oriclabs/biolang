# Write the mixed-model fixtures: the data, and what lme4 and lmerTest fit.
#
# Run in this folder with lme4, lmerTest and jsonlite installed:
#
#     Rscript make_fixtures.R
#
# expected.json holds, per model, what lme4 (lmer, glmer) and lmerTest
# (Satterthwaite degrees of freedom and p-values for lmer) report: fixed
# effects, variance components, conditional modes, log-likelihood and
# information criteria. mixed_tests.rs fits the same formulas to the same
# CSV files and compares.

suppressPackageStartupMessages({
  library(lme4)
  library(lmerTest)
  library(jsonlite)
})

# Factors are written as text, so they are categories when read back.
write_data <- function(df, name) {
  write.csv(df, paste0(name, ".csv"), row.names = FALSE, quote = TRUE)
  name
}

data(sleepstudy, Penicillin, Pastes, cake, cbpp, grouseticks, package = "lme4")
sleep <- write_data(transform(sleepstudy, Subject = as.character(Subject)), "sleepstudy")
penicillin <- write_data(transform(Penicillin, plate = as.character(plate), sample = as.character(sample)), "penicillin")
pastes <- write_data(transform(Pastes[, c("strength", "batch", "cask")],
  batch = as.character(batch), cask = as.character(cask)), "pastes")
cake2 <- cake[, c("replicate", "recipe", "temp", "angle")]
cake2$replicate <- as.integer(as.character(cake2$replicate))
cake2$recipe <- as.character(cake2$recipe)
cakefile <- write_data(cake2, "cake")
cbpp2 <- transform(cbpp, herd = as.character(herd), period = as.character(period),
  healthy = size - incidence)
cbppfile <- write_data(cbpp2, "cbpp")
grouse <- grouseticks[, c("TICKS", "BROOD", "LOCATION", "YEAR", "cHEIGHT")]
grouse <- transform(grouse, BROOD = as.character(BROOD), LOCATION = as.character(LOCATION),
  YEAR = as.character(YEAR))
grousefile <- write_data(grouse, "grouseticks")

set.seed(20261207)
# A random intercept with no variance between groups: a singular fit.
flat <- data.frame(g = rep(sprintf("g%02d", 1:12), each = 6), x = rnorm(72))
noise <- rnorm(72, sd = 1)
flat$y <- 2 + 0.5 * flat$x + noise - ave(noise, flat$g) # no group differs
flatfile <- write_data(flat, "singular")

# A longitudinal trial: 300 subjects, 6 visits, treatment by time, random
# intercepts and slopes; some visits missing.
subjects <- 300
trial <- expand.grid(visit = 0:5, subject = sprintf("s%03d", 1:subjects))
arm <- setNames(sample(c("placebo", "drug"), subjects, TRUE), sprintf("s%03d", 1:subjects))
trial$arm <- arm[trial$subject]
b0 <- setNames(rnorm(subjects, sd = 4), names(arm))
b1 <- setNames(rnorm(subjects, sd = 1), names(arm))
trial$score <- 50 + b0[trial$subject] + (-1 + b1[trial$subject]) * trial$visit -
  1.5 * (trial$arm == "drug") * trial$visit + rnorm(nrow(trial), sd = 3)
trial <- trial[runif(nrow(trial)) > 0.08, c("subject", "arm", "visit", "score")]
trial$score[sample(nrow(trial), 5)] <- NA
trialfile <- write_data(trial, "trial")

# Binary responses with crossed subjects and items.
nsub <- 150; nitem <- 30
binary <- expand.grid(subject = sprintf("p%03d", 1:nsub), item = sprintf("i%02d", 1:nitem))
binary$x <- rnorm(nrow(binary))
us <- rnorm(nsub, sd = 1); ui <- rnorm(nitem, sd = 0.6)
eta <- -0.3 + 0.8 * binary$x + us[as.integer(binary$subject)] + ui[as.integer(binary$item)]
binary$y <- rbinom(nrow(binary), 1, plogis(eta))
binary <- transform(binary, subject = as.character(subject), item = as.character(item))
binaryfile <- write_data(binary, "binary")

# lme4's default optimiser stops when θ moves less than about 1e-6, so its
# estimates sit that far from the optimum. These fits converge to the optimum
# itself, so that the comparison tests BioLang's arithmetic rather than where
# two optimisers happen to stop. (Against the default settings BioLang agrees
# to about 1e-4 in the reported statistics, as two lme4 optimisers do.)
tight <- list(xtol_abs = 1e-13, ftol_abs = 1e-15, xtol_rel = 0, ftol_rel = 0, maxeval = 1e5)
lmer <- function(...) lmerTest::as_lmerModLmerTest(lme4::lmer(..., control = lmerControl(optimizer = "nloptwrap", optCtrl = tight)))
# The data and family go into the call itself, so update() can re-create the
# model's deviance function below.
glmer <- function(formula, data, family) eval(bquote(lme4::glmer(.(formula), data = .(data), family = .(family),
  control = glmerControl(optimizer = "nloptwrap", optCtrl = tight, tolPwrss = 1e-12))))

describe <- function(m, file, formula, factors, family = NULL, options = list()) {
  is_lmer <- is(m, "lmerMod")
  co <- if (is_lmer) summary(m)$coefficients else summary(m)$coefficients
  vc <- as.data.frame(VarCorr(m))
  vc$var1[is.na(vc$var1)] <- ""
  vc$var2[is.na(vc$var2)] <- ""
  re <- ranef(m)
  out <- list(
    file = paste0(file, ".csv"),
    formula = formula,
    factors = factors,
    options = options,
    terms = rownames(co),
    estimate = unname(co[, 1]),
    std_error = unname(co[, 2]),
    statistic = unname(co[, if (is_lmer) "t value" else "z value"]),
    p_value = unname(co[, ncol(co)]),
    varcorr = list(grp = vc$grp, var1 = vc$var1, var2 = vc$var2, vcov = vc$vcov, sdcor = vc$sdcor),
    theta = unname(getME(m, "theta")),
    log_lik = as.numeric(logLik(m)),
    df_log_lik = attr(logLik(m), "df"),
    aic = AIC(m),
    bic = BIC(m),
    nobs = nobs(m),
    ngrps = as.list(ngrps(m)),
    singular = isSingular(m),
    ranef = lapply(re, function(d) list(levels = rownames(d), columns = names(d),
      values = lapply(names(d), function(n) unname(d[[n]])))),
    fitted_head = unname(head(fitted(m), 10))
  )
  if (is_lmer) {
    out$df <- unname(co[, "df"])
    out$sigma <- sigma(m)
    out$reml <- isREML(m)
    out$reml_criterion <- if (isREML(m)) unname(getME(m, "devcomp")$cmp["REML"]) else NULL
    out$deviance <- if (isREML(m)) NULL else deviance(m)
  } else {
    out$family <- family
    out$deviance <- deviance(m)
    # lme4 takes these standard errors from a Hessian of the Laplace deviance
    # by plain central differences (step 1e-4), which is good to about 1e-5.
    # numDeriv's Richardson extrapolation on the same deviance function gives
    # them to about 1e-8, which is what BioLang computes.
    dd <- update(m, devFunOnly = TRUE)
    nth <- length(getME(m, "theta"))
    h <- numDeriv::hessian(dd, c(getME(m, "theta"), fixef(m)))
    out$std_error_richardson <- unname(sqrt(diag(2 * solve(h)))[-(1:nth)])
  }
  out
}

expected <- list()
expected$sleep_slopes <- describe(lmer(Reaction ~ Days + (Days | Subject), sleepstudy),
  sleep, "Reaction ~ Days + (Days | Subject)", list())
expected$sleep_slopes_ml <- describe(lmer(Reaction ~ Days + (Days | Subject), sleepstudy, REML = FALSE),
  sleep, "Reaction ~ Days + (Days | Subject)", list(), options = list(reml = FALSE))
expected$sleep_uncorrelated <- describe(lmer(Reaction ~ Days + (Days || Subject), sleepstudy),
  sleep, "Reaction ~ Days + (Days || Subject)", list())
expected$sleep_intercept <- describe(lmer(Reaction ~ Days + (1 | Subject), sleepstudy),
  sleep, "Reaction ~ Days + (1 | Subject)", list())
expected$penicillin <- describe(lmer(diameter ~ 1 + (1 | plate) + (1 | sample), Penicillin),
  penicillin, "diameter ~ 1 + (1 | plate) + (1 | sample)", list())
expected$pastes <- describe(lmer(strength ~ 1 + (1 | batch/cask), Pastes),
  pastes, "strength ~ 1 + (1 | batch/cask)", list())
cake2$recipe <- factor(cake2$recipe)
expected$cake <- describe(lmer(angle ~ recipe * temp + (1 | recipe:replicate), cake2),
  cakefile, "angle ~ recipe * temp + (1 | recipe:replicate)", list("recipe"))
expected$singular <- describe(lmer(y ~ x + (1 | g), flat),
  flatfile, "y ~ x + (1 | g)", list())
trial$arm <- factor(trial$arm, levels = c("drug", "placebo"))
expected$trial <- describe(lmer(score ~ arm * visit + (visit | subject), trial),
  trialfile, "score ~ arm * visit + (visit | subject)", list("arm"))

cbpp2$period <- factor(cbpp2$period)
expected$cbpp <- describe(glmer(cbind(incidence, healthy) ~ period + (1 | herd), cbpp2, family = binomial),
  cbppfile, "cbind(incidence, healthy) ~ period + (1 | herd)", list("period"), "binomial")
grouse$YEAR <- factor(grouse$YEAR)
expected$grouseticks <- describe(glmer(TICKS ~ YEAR + cHEIGHT + (1 | BROOD) + (1 | LOCATION), grouse, family = poisson),
  grousefile, "TICKS ~ YEAR + cHEIGHT + (1 | BROOD) + (1 | LOCATION)", list("YEAR"), "poisson")
expected$binary <- describe(glmer(y ~ x + (1 | subject) + (1 | item), binary, family = binomial),
  binaryfile, "y ~ x + (1 | subject) + (1 | item)", list(), "binomial")

expected$versions <- list(R = as.character(getRversion()), lme4 = as.character(packageVersion("lme4")),
  lmerTest = as.character(packageVersion("lmerTest")))
write_json(expected, "expected.json", digits = NA, auto_unbox = TRUE, pretty = TRUE, null = "null", na = "null")
cat("wrote", length(expected) - 1, "models\n")
