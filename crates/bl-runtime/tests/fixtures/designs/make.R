# Expected values for design_tests.rs, from R's lm, glm and model.matrix.
# Run in this folder: Rscript make.R
num <- function(x) paste0("[", paste(ifelse(is.finite(x), formatC(x, digits = 17, format = "g"), "null"), collapse = ","), "]")
txt <- function(x) paste0("[", paste0('"', x, '"', collapse = ","), "]")
write.csv(warpbreaks, "warpbreaks.csv", row.names = FALSE, quote = FALSE)
cars <- mtcars[, c("mpg", "wt", "hp", "cyl", "gear", "am", "vs")]
write.csv(cars, "cars.csv", row.names = FALSE, quote = FALSE)
out <- c()
add <- function(...) out <<- c(out, paste0("{", paste(c(...), collapse = ","), "}"))
key <- function(k, v) paste0('"', k, '":', v)
case <- function(data, formula, family, reference = NULL) {
  d <- if (data == "cars") cars else { w <- warpbreaks; w[] <- lapply(w, function(x) if (is.factor(x)) factor(as.character(x)) else x); w }
  for (n in names(reference)) d[[n]] <- relevel(factor(d[[n]]), reference[[n]])
  fit <- if (family == "lm") lm(as.formula(formula), d) else
    glm(as.formula(formula), family, d, epsilon = 1e-14, maxit = 100)
  s <- summary(fit); co <- coef(s)
  fields <- c(key("data", txt(data)), key("formula", paste0('"', formula, '"')), key("family", paste0('"', family, '"')),
    key("reference", if (is.null(reference)) "{}" else paste0("{", paste0('"', names(reference), '":"', unlist(reference), '"', collapse = ","), "}")),
    key("terms", txt(rownames(co))), key("coefficients", num(co[, 1])), key("std_errors", num(co[, 2])),
    key("statistics", num(co[, 3])), key("p_values", num(co[, 4])))
  fields <- c(fields, if (family == "lm") c(key("r_squared", num(s$r.squared)), key("adj_r_squared", num(s$adj.r.squared)),
      key("f_statistic", num(s$fstatistic[1])), key("f_p_value", num(pf(s$fstatistic[1], s$fstatistic[2], s$fstatistic[3], lower.tail = FALSE))))
    else c(key("deviance", num(fit$deviance)), key("null_deviance", num(fit$null.deviance)), key("aic", num(fit$aic))))
  add(fields)
}
for (f in c("mpg ~ wt + factor(cyl)", "mpg ~ factor(cyl)", "mpg ~ wt * hp", "mpg ~ wt + wt:hp", "mpg ~ wt - 1",
            "mpg ~ 0 + factor(cyl) + wt", "mpg ~ wt * factor(cyl)", "mpg ~ factor(am) * factor(vs) + wt",
            "mpg ~ factor(am):wt", "mpg ~ factor(am)/wt", "mpg ~ (wt + hp) * factor(am) - hp:factor(am)"))
  case("cars", f, "lm")
for (f in c("breaks ~ wool + tension", "breaks ~ wool * tension", "breaks ~ wool:tension - 1", "breaks ~ 0 + wool + tension")) {
  case("warpbreaks", f, "lm"); case("warpbreaks", f, "poisson")
}
case("warpbreaks", "breaks ~ wool * tension", "lm", list(tension = "M"))
case("warpbreaks", "breaks ~ wool * tension", "poisson", list(tension = "M", wool = "B"))
for (f in c("vs ~ wt + factor(am)", "vs ~ wt - 1", "vs ~ 0 + factor(am) + wt")) case("cars", f, "binomial")
mm <- function(data, formula) {
  d <- if (data == "cars") cars else warpbreaks
  for (n in names(d)) if (is.factor(d[[n]])) d[[n]] <- factor(as.character(d[[n]]))
  m <- model.matrix(as.formula(formula), d)
  add(key("data", txt(data)), key("formula", paste0('"', formula, '"')), key("matrix", num(t(m))), key("terms", txt(colnames(m))))
}
for (f in c("~ wool + tension", "~ wool * tension", "~ wool:tension", "~ 0 + wool + tension", "~ tension/wool", "~ 1")) mm("warpbreaks", f)
mm("cars", "~ factor(cyl) * wt + factor(gear)")
writeLines(c("[", paste(out, collapse = ",\n"), "]"), "expected.json")
