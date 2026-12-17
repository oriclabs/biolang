# File I/O: Parse VCF (50K variants, ~2.3 MB)
# Each record is parsed as BioLang's vcf() parses it: POS as an integer,
# QUAL as a number, and INFO as a list of typed values.
lines <- readLines("data/variants.vcf")
data_lines <- lines[!startsWith(lines, "#")]
fields <- strsplit(data_lines, "\t", fixed = TRUE)
column <- function(i) vapply(fields, `[`, "", i)
typed <- function(text) {
  number <- suppressWarnings(as.numeric(text))
  if (is.na(number)) text else number
}
info <- lapply(strsplit(column(8), ";", fixed = TRUE), function(items) {
  pairs <- strsplit(items[items != "."], "=", fixed = TRUE)
  values <- lapply(pairs, function(p) if (length(p) == 2) typed(p[2]) else TRUE)
  names(values) <- vapply(pairs, `[`, "", 1)
  values
})
qual <- column(6)
records <- data.frame(
  chrom = column(1), pos = as.integer(column(2)), id = column(3),
  ref = column(4), alt = column(5),
  qual = suppressWarnings(as.numeric(ifelse(qual == ".", NA, qual))),
  filter = column(7)
)
records$info <- info
cat(sprintf("Records: %d\n", nrow(records)))
