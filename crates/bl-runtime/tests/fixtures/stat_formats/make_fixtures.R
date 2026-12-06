# Writes the files that stat_formats_conformance_tests.rs reads.
#
# They come from haven (the ReadStat library), not from BioLang, so the tests
# check the readers against an independent writer of both formats.
#
#   Rscript make_fixtures.R        # R 4.6.1, haven 2.6.0
library(haven)

long <- paste(rep("abcdefghij", 40), collapse = "")  # 400 characters

survey <- data.frame(
  id = 1:5,
  city = c("Zürich", "São Paulo", "東京", "", "Łódź"),
  note = c(long, "short", "", "x", long),
  visit = as.Date(c("2024-01-15", "2023-12-31", NA, "2000-02-29", "1969-07-20")),
  seen = as.POSIXct(
    c("2024-01-15 13:45:30", NA, "1999-12-31 23:59:59", "2020-02-29 00:00:00", "1960-01-01 00:00:00"),
    tz = "UTC"
  ),
  weight_kg = c(70.25, 55.5, NA, 1e-10, 123456789.125),
  stringsAsFactors = FALSE
)
attr(survey$weight_kg, "label") <- "Weight (kg)"
attr(survey, "label") <- "District survey"

# SPSS: declared missing codes, a missing range, value labels.
spss <- survey
spss$sex <- labelled_spss(c(1, 2, 2, 1, 9),
  labels = c(Male = 1, Female = 2, Refused = 9), na_values = 9, label = "Respondent sex")
spss$age <- labelled_spss(c(34, 99, 51, NA, 28), na_values = 99, label = "Age in years")
spss$income <- labelled_spss(c(1200.5, -1, 880.25, 4000, -2), na_range = c(-9, -1), label = "Monthly income")
write_sav(spss, "survey_byte.sav", compress = "byte")
write_sav(spss, "survey_none.sav", compress = "none")
write_sav(spss, "survey.zsav", compress = "zsav")

# Stata: value labels, a system missing and an extended missing (.a), and a
# long integer near the top of its range.
stata <- survey
stata$sex <- labelled(c(1, 2, 2, 1, 9),
  labels = c(Male = 1, Female = 2, Refused = 9), label = "Respondent sex")
stata$age <- c(34, NA, 51, tagged_na("a"), 28)
attr(stata$age, "label") <- "Age in years"
stata$big <- c(2147483620L, -5L, 0L, NA, 100000L)
# haven's version numbers: 10 -> format 114, 12 -> 115, 13 -> 117, 14 -> 118, 15 -> 119.
for (v in c(10, 12, 13, 14, 15)) {
  out <- stata
  if (v < 13) out$note <- substr(out$note, 1, 200)  # no long strings before 117
  write_dta(out, sprintf("survey_v%d.dta", v), version = v)
}
