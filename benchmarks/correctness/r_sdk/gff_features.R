# Features per type: BioLang reads the GFF into a data frame, base R counts.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

features <- bl$read_gff("data/annotations.gff3")
by_type <- table(features$type)

cat(toJSON(list(total_features = nrow(features),
                by_type = as.list(setNames(as.integer(by_type), names(by_type)))),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
