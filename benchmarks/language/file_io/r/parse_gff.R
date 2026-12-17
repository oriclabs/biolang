# File I/O: Parse GFF3 annotations (5,000 genes with exons)
# Every feature is kept, with its nine columns parsed as BioLang's gff()
# parses them: start and end as integers, score as a number or NA.
lines <- readLines("data/annotations.gff3")
data_lines <- lines[!startsWith(lines, "#")]
fields <- strsplit(data_lines, "\t", fixed = TRUE)
fields <- fields[lengths(fields) >= 9]
column <- function(i) vapply(fields, `[`, "", i)
score <- column(6)
features <- data.frame(
  seqid = column(1), source = column(2), type = column(3),
  start = as.integer(column(4)), end = as.integer(column(5)),
  score = suppressWarnings(as.numeric(ifelse(score == ".", NA, score))),
  strand = column(7), phase = column(8), attributes = column(9)
)
cat(sprintf("Total features: %d\n", nrow(features)))
cat(sprintf("Genes: %d\n", sum(features$type == "gene")))
cat(sprintf("Exons: %d\n", sum(features$type == "exon")))
