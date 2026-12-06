# An Excel workbook for read_excel(), written by writexl and read back by
# readxl for the reference. Run from this directory:
#   Rscript make_fixtures.R > reference.txt
suppressPackageStartupMessages({ library(writexl); library(readxl) })
options(digits = 17)

cases <- data.frame(
  id = 1:8,
  onset = as.Date(c("2025-12-20", "2025-12-21", NA, "2025-12-29", "2026-01-02", "2025-12-24", "2025-12-25", "2026-02-28")),
  age = c(34, 4.5, 71, NA, 15, 0.25, 88, 42),
  sex = c("female", "male", "male", "female", NA, "female", "male", "female"),
  ill = c(TRUE, FALSE, TRUE, TRUE, FALSE, NA, TRUE, FALSE),
  note = c("ate salad", "", "café — dîner", "line\nbreak", "long text that runs on", "x", "y", "z"),
  stringsAsFactors = FALSE
)
seen <- as.POSIXct(c("2025-12-20 08:30:00", "2025-12-21 23:59:59", NA, "2025-12-29 00:00:00",
                     "2026-01-02 12:00:00", "2025-12-24 06:15:30", "2025-12-25 18:45:00", "2026-02-28 09:00:00"), tz = "UTC")
cases$seen <- seen
labs <- data.frame(sample = c("S1", "S2", "S3"), result = c("positive", "negative", "positive"), ct = c(22.5, NA, 31.25))
write_xlsx(list(cases = cases, labs = labs), "outbreak.xlsx")

for (sheet in c("cases", "labs")) {
  x <- read_excel("outbreak.xlsx", sheet = sheet)
  cat("#", sheet, "\n")
  cat(sheet, ".columns = ", paste(names(x), collapse = " "), "\n", sep = "")
  cat(sheet, ".types = ", paste(sapply(x, function(c) class(c)[1]), collapse = " "), "\n", sep = "")
  cat(sheet, ".nrow = ", nrow(x), "\n", sep = "")
  for (col in names(x)) {
    v <- x[[col]]
    shown <- if (inherits(v, "POSIXct")) format(v, "%Y-%m-%dT%H:%M:%S", tz = "UTC") else format(v, digits = 17)
    shown[is.na(v)] <- "NA"
    cat(sheet, ".", col, " = ", paste(shQuote(shown, "cmd"), collapse = " "), "\n", sep = "")
  }
}
cat("sheets =", paste(excel_sheets("outbreak.xlsx"), collapse = " "), "\n")
