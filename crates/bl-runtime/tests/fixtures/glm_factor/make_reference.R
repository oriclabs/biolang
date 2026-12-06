# Reference values for glm() with categorical predictors and odds ratios.
# Run from this directory:  Rscript make_reference.R > reference.txt
options(digits = 17)
show <- function(name, x) cat(name, "=", paste(format(unname(x), digits = 17), collapse = " "), "\n")
names_of <- function(name, x) cat(name, "=", paste(names(x), collapse = " "), "\n")

if (!file.exists("outbreak.csv")) {
  set.seed(20261207)
  n <- 400
  age <- round(runif(n, 18, 80))
  sex <- sample(c("female", "male"), n, replace = TRUE)
  region <- sample(c("north", "south", "west"), n, replace = TRUE, prob = c(0.4, 0.35, 0.25))
  edu <- sample(1:3, n, replace = TRUE)              # 1 primary, 2 secondary, 3 tertiary
  years <- round(runif(n, 0.5, 4), 2)
  eta <- -2.2 + 0.03 * age + 0.5 * (sex == "male") + c(north = 0, south = 0.7, west = -0.4)[region] - 0.3 * (edu == 3)
  ill <- rbinom(n, 1, plogis(eta))
  visits <- rpois(n, years * exp(-0.5 + 0.4 * (sex == "male") + c(north = 0, south = 0.3, west = -0.2)[region]))
  d <- data.frame(ill, age, sex, region, edu, years, visits)
  d$age[c(7, 50, 222)] <- NA                         # blanks
  d$region[c(13, 300)] <- NA
  d$age[c(90, 91)] <- 999                            # a declared missing code
  write.csv(d, "outbreak.csv", row.names = FALSE, na = "")
}
d <- read.csv("outbreak.csv", na.strings = c("", "NA"))
d$age[d$age == 999] <- NA                            # what set_missing declares
d$edu <- factor(d$edu, levels = 1:3, labels = c("primary", "secondary", "tertiary"))
tight <- glm.control(epsilon = 1e-14, maxit = 100)

cat("# Logistic: ill ~ age + sex + region + edu\n")
m <- glm(ill ~ age + sex + region + edu, binomial, d, control = tight)
s <- summary(m)$coefficients
names_of("logit.terms", coef(m))
show("logit.coef", coef(m)); show("logit.se", s[, 2]); show("logit.z", s[, 3]); show("logit.p", s[, 4])
show("logit.or", exp(coef(m)))
show("logit.or_lower", exp(confint.default(m)[, 1])); show("logit.or_upper", exp(confint.default(m)[, 2]))
show("logit.deviance", deviance(m)); show("logit.null_deviance", m$null.deviance)
show("logit.aic", AIC(m)); show("logit.loglik", logLik(m)); show("logit.df_residual", df.residual(m))
show("logit.n", nobs(m))

cat("# The same with region's reference set to west\n")
d2 <- d; d2$region <- relevel(factor(d2$region), "west")
m2 <- glm(ill ~ age + sex + region + edu, binomial, d2, control = tight)
names_of("relevel.terms", coef(m2)); show("relevel.coef", coef(m2))

cat("# 90% intervals\n")
show("logit90.or_lower", exp(confint.default(m, level = 0.9)[, 1]))

cat("# Poisson with factors and an offset\n")
p <- glm(visits ~ sex + region + offset(log(years)), poisson, d, control = tight)
sp <- summary(p)$coefficients
names_of("pois.terms", coef(p)); show("pois.coef", coef(p)); show("pois.se", sp[, 2])
show("pois.null_deviance", p$null.deviance); show("pois.n", nobs(p))

cat("# One numeric predictor, the path glm used to take on its own\n")
o <- glm(ill ~ age, binomial, d, control = tight)
show("one.coef", coef(o)); show("one.se", summary(o)$coefficients[, 2]); show("one.aic", AIC(o))
