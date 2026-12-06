# Reference values for glm() with an offset, quasi-Poisson and negative
# binomial families. Run from this directory:
#   Rscript make_reference.R > reference.txt
suppressPackageStartupMessages(library(MASS))
options(digits = 17)
show <- function(name, x) cat(name, "=", paste(format(unname(x), digits = 17), collapse = " "), "\n")

if (!file.exists("clinic_visits.csv")) {
  set.seed(20261206)
  n <- 120
  age10 <- round(runif(n, 2, 8), 2)          # age in decades
  exposed <- rbinom(n, 1, 0.45)
  years <- round(runif(n, 0.5, 6), 2)        # person-years of follow-up
  mu <- years * exp(-1.2 + 0.25 * age10 + 0.6 * exposed)
  visits <- rnbinom(n, size = 1.8, mu = mu)
  write.csv(data.frame(visits, age10, exposed, years), "clinic_visits.csv", row.names = FALSE)
}
d <- read.csv("clinic_visits.csv")
d$log_years <- log(d$years)
tight <- glm.control(epsilon = 1e-14, maxit = 200)

cat("# Poisson with offset(log(years))\n")
p <- glm(visits ~ age10 + exposed + offset(log(years)), poisson, d, control = tight)
sp <- summary(p)$coefficients
show("pois.coef", coef(p)); show("pois.se", sp[, 2]); show("pois.z", sp[, 3]); show("pois.p", sp[, 4])
show("pois.deviance", deviance(p)); show("pois.aic", AIC(p)); show("pois.loglik", logLik(p))
show("pois.rr", exp(coef(p)))
show("pois.rr_lower", exp(coef(p) - qnorm(0.975) * sp[, 2])); show("pois.rr_upper", exp(coef(p) + qnorm(0.975) * sp[, 2]))
show("pois.df_residual", df.residual(p))

cat("# Quasi-Poisson, same model\n")
q <- glm(visits ~ age10 + exposed + offset(log(years)), quasipoisson, d, control = tight)
sq <- summary(q)$coefficients
show("quasi.dispersion", summary(q)$dispersion); show("quasi.se", sq[, 2]); show("quasi.t", sq[, 3]); show("quasi.p", sq[, 4])
show("quasi.rr_lower", exp(coef(q) - qt(0.975, df.residual(q)) * sq[, 2]))
show("quasi.rr_upper", exp(coef(q) + qt(0.975, df.residual(q)) * sq[, 2]))

cat("# Negative binomial. glm.nb stops theta at a loose tolerance, so the\n")
cat("# reference alternates the two steps it takes until neither moves.\n")
nb0 <- glm.nb(visits ~ age10 + exposed + offset(log(years)), d)
show("nb.glm_nb_theta", nb0$theta)
theta <- nb0$theta
for (i in 1:200) {
  f <- glm(visits ~ age10 + exposed + offset(log(years)), negative.binomial(theta), d, control = tight)
  mu <- fitted(f); y <- d$visits
  score <- function(t) sum(digamma(y + t) - digamma(t) + log(t) + 1 - log(t + mu) - (y + t) / (mu + t))
  new <- uniroot(score, c(theta / 10, theta * 10), tol = 1e-15)$root
  if (abs(new - theta) < 1e-13 * theta) break
  theta <- new
}
f <- glm(visits ~ age10 + exposed + offset(log(years)), negative.binomial(theta), d, control = tight)
sf <- summary(f, dispersion = 1)$coefficients
mu <- fitted(f); y <- d$visits
info <- sum(-trigamma(y + theta) + trigamma(theta) - 1 / theta + 2 / (mu + theta) - (y + theta) / (mu + theta)^2)
ll <- sum(dnbinom(y, size = theta, mu = mu, log = TRUE))
show("nb.theta", theta); show("nb.theta_se", sqrt(1 / info))
show("nb.coef", coef(f)); show("nb.se", sf[, 2]); show("nb.z", sf[, 3]); show("nb.p", sf[, 4])
show("nb.loglik", ll); show("nb.aic", -2 * ll + 2 * (length(coef(f)) + 1)); show("nb.deviance", deviance(f))
show("nb.rr", exp(coef(f)))
show("nb.rr_lower", exp(coef(f) - qnorm(0.975) * sf[, 2])); show("nb.rr_upper", exp(coef(f) + qnorm(0.975) * sf[, 2]))
cat("# glm.nb itself, for comparison\n")
show("nb.glm_nb_coef", coef(nb0)); show("nb.glm_nb_aic", AIC(nb0)); show("nb.glm_nb_se_theta", nb0$SE.theta)

cat("# Negative binomial without an offset\n")
n2 <- glm.nb(visits ~ age10 + exposed, d)
show("nb2.glm_nb_theta", n2$theta); show("nb2.glm_nb_coef", coef(n2))
