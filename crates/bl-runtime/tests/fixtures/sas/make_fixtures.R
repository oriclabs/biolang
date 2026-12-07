# Writes the SAS files that sas_xpt_tests.rs and sas7bdat_tests.rs read,
# and what haven reads back from them.
#
# They come from haven (the ReadStat library), not from BioLang, so the tests
# check the reader against an independent writer. Version 5 is the format the
# FDA requires for submissions; version 8 allows long names, labels and
# strings.
#
#   Rscript make_fixtures.R        # R 4.6.1, haven 2.6.0
#
# iris.sas7bdat is haven's own example (haven/examples, MIT licence),
# written by SAS.
library(haven)

long <- paste(rep("abcdefghij", 30), collapse = "")  # 300 characters

base <- data.frame(
  USUBJID = c("STUDY1-001", "STUDY1-002", "STUDY1-003", "", "STUDY1-005"),
  AGE = c(34, NA, 51, 0, 28),
  WEIGHT = c(70.25, 55.5, -0.125, 1e-10, 123456789.125),
  SITE = c("Zürich", "São Paulo", "Łódź", "x", ""),
  VISITDT = as.Date(c("2024-01-15", "2023-12-31", NA, "2000-02-29", "1959-07-20")),
  SEENDTM = as.POSIXct(
    c("2024-01-15 13:45:30", NA, "1999-12-31 23:59:59", "2020-02-29 00:00:00", "1960-01-01 00:00:00"),
    tz = "UTC"
  ),
  DOSETM = hms::hms(c(8 * 3600 + 30 * 60, NA, 0, 23 * 3600 + 59 * 60 + 59, 12 * 3600)),
  stringsAsFactors = FALSE
)
# SAS's lettered missing values: .A and .Z.
base$SCORE <- c(1.5, tagged_na("a"), 3, tagged_na("z"), NA)
attr(base$AGE, "label") <- "Age at screening (years)"
attr(base$WEIGHT, "label") <- "Body weight (kg)"
attr(base$VISITDT, "label") <- "Visit date"
attr(base, "label") <- "Demographics"

write_xpt(base, "dm_v5.xpt", version = 5, name = "DM")

v8 <- base
v8$A_VARIABLE_NAME_LONGER_THAN_8 <- c(1, 2, 3, 4, 5)
v8$NOTE <- c(long, "short", "", "y", long)
attr(v8$A_VARIABLE_NAME_LONGER_THAN_8, "label") <-
  "A label much longer than the forty characters version 5 allows for a variable"
write_xpt(v8, "dm_v8.xpt", version = 8, name = "DEMOGRAPHICS")

# A second dataset, for a file with two members (assembled in the tests).
vs <- data.frame(USUBJID = c("STUDY1-001", "STUDY1-002"), SYSBP = c(120, 135))
write_xpt(vs, "vs_v5.xpt", version = 5, name = "VS")

# A SAS dataset (.sas7bdat). haven writes them uncompressed; the compressed
# ones come from pandas (see pandas/README.md).
write_sas(base, "dm.sas7bdat")

# What haven reads back, one value per line: the reference for the tests.
show <- function(x) {
  if (is.character(x)) return(ifelse(is.na(x), "<NA>", x))
  tag <- if (is.double(x)) na_tag(x) else rep(NA, length(x))
  out <- ifelse(is.na(x), "<NA>", format(x, digits = 15, trim = TRUE))
  ifelse(!is.na(tag), paste0("<NA ", tag, ">"), out)
}
for (file in c("dm_v5.xpt", "dm_v8.xpt", "vs_v5.xpt", "dm.sas7bdat")) {
  back <- if (grepl("xpt$", file)) read_xpt(file) else read_sas(file)
  lines <- c(paste("label", attr(back, "label") %||% ""))
  for (name in names(back)) {
    col <- back[[name]]
    lines <- c(lines, paste0("column ", name, " | ", paste(class(col), collapse = "/"),
      " | ", attr(col, "label") %||% "", " | ", attr(col, "format.sas") %||% ""))
    lines <- c(lines, paste0("  ", show(col)))
  }
  writeLines(lines, sub("\\.(xpt|sas7bdat)$", ".reference.txt", file), useBytes = TRUE)
}
