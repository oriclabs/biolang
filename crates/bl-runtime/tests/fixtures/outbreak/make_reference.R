# Reference values for the outbreak tools: epidemiological weeks, age groups,
# epidemic curves and attack-rate tables. Run from this directory:
#   Rscript make_reference.R > reference.txt
# Needs lubridate (1.9.5 was used) for the CDC (MMWR) week.
suppressPackageStartupMessages(library(lubridate))
options(digits = 17)
show <- function(name, x) cat(name, "=", paste(format(unname(x), digits = 17), collapse = " "), "\n")

# Every day across eleven year boundaries, including the 53-week years
# (ISO: 2015, 2020, 2026; MMWR: 2014, 2020, 2025).
days <- seq(as.Date("2014-12-20"), as.Date("2026-01-10"), by = "day")
weeks <- data.frame(
  date = format(days),
  iso_year = isoyear(days), iso_week = isoweek(days),
  iso_start = format(floor_date(days, "week", week_start = 1)),
  mmwr_year = epiyear(days), mmwr_week = epiweek(days),
  mmwr_start = format(floor_date(days, "week", week_start = 7))
)
write.csv(weeks, "weeks.csv", row.names = FALSE)

if (!file.exists("line_list.csv")) {
  set.seed(20261208)
  n <- 140
  onset <- as.Date("2025-12-20") + round(rgamma(n, shape = 3, rate = 0.35))
  onset[c(5, 60, 61)] <- NA
  age <- round(c(runif(n - 6, 0, 90), 4.99, 5, 14.5, 15, 64.9, 65), 2)
  age[c(9, 33)] <- NA
  sex <- sample(c("female", "male"), n, replace = TRUE)
  ill <- rbinom(n, 1, 0.55)
  yn <- function(p) ifelse(runif(n) < p, "yes", "no")
  chicken <- yn(0.6); cake <- yn(0.5)
  salad <- ifelse(ill == 1, yn(0.85), yn(0.35))
  # Nobody who skipped the dessert wine fell ill: a zero cell.
  wine <- ifelse(ill == 1, "yes", yn(0.5))
  chicken[c(3, 70)] <- NA
  write.csv(data.frame(id = seq_len(n), onset = format(onset), age, sex, ill, chicken, salad, cake, wine),
            "line_list.csv", row.names = FALSE, na = "")
}
d <- read.csv("line_list.csv", na.strings = c("", "NA"))
d$onset <- as.Date(d$onset)

cat("# age groups with lower bounds 0, 5, 15, 45, 65\n")
g <- cut(d$age, c(0, 5, 15, 45, 65, Inf), right = FALSE, labels = c("0-4", "5-14", "15-44", "45-64", "65+"))
show("age.counts", as.vector(table(g))); show("age.missing", sum(is.na(g)))
cat("age.tail =", paste(as.character(tail(g, 6)), collapse = " "), "\n")

cat("# daily epidemic curve, every day from first to last onset\n")
on <- d$onset[!is.na(d$onset)]
span <- seq(min(on), max(on), by = "day")
show("day.first", format(min(on))); show("day.n", length(span))
show("day.counts", as.vector(table(factor(format(on), levels = format(span)))))
cat("# weekly (ISO) curve\n")
wk <- floor_date(on, "week", week_start = 1)
wspan <- seq(min(wk), max(wk), by = "week")
show("week.starts", format(wspan)); show("week.counts", as.vector(table(factor(format(wk), levels = format(wspan)))))
cat("# weekly curve by sex\n")
for (s in c("female", "male")) {
  w <- floor_date(d$onset[!is.na(d$onset) & d$sex == s], "week", week_start = 1)
  show(paste0("week.", s), as.vector(table(factor(format(w), levels = format(wspan)))))
}

cat("# attack-rate table for ill by each food\n")
for (food in c("chicken", "salad", "cake", "wine")) {
  x <- d[!is.na(d[[food]]) & !is.na(d$ill), ]
  a <- sum(x[[food]] == "yes" & x$ill == 1); b <- sum(x[[food]] == "yes" & x$ill == 0)
  c <- sum(x[[food]] == "no" & x$ill == 1); dd <- sum(x[[food]] == "no" & x$ill == 0)
  zero <- a == 0 || c == 0
  A <- a + 0.5 * zero; B <- b + 0.5 * zero; C <- c + 0.5 * zero; D <- dd + 0.5 * zero
  rr <- (A / (A + B)) / (C / (C + D))
  se <- sqrt(1 / A - 1 / (A + B) + 1 / C - 1 / (C + D))
  show(paste0(food, ".cells"), c(a, b, c, dd))
  show(paste0(food, ".attack"), c(a / (a + b), c / (c + dd)))
  show(paste0(food, ".rr"), c(rr, exp(log(rr) - qnorm(0.975) * se), exp(log(rr) + qnorm(0.975) * se)))
  show(paste0(food, ".fisher_p"), fisher.test(matrix(c(a, c, b, dd), 2))$p.value)
}
