# Shannon and Simpson diversity of GFF feature types: base R counts the
# types, BioLang's alpha_diversity computes both indices.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

lines <- readLines("data/annotations.gff3")
lines <- lines[!startsWith(lines, "#") & nzchar(trimws(lines))]
types <- vapply(strsplit(lines, "\t", fixed = TRUE),
                function(p) if (length(p) >= 3) p[3] else NA_character_, character(1))
counts <- table(types[!is.na(types)])
abundances <- as.integer(counts[order(names(counts))])

cat(toJSON(list(n_categories = length(abundances), n_observations = sum(abundances),
                shannon = round(bl$alpha_diversity(abundances, "shannon"), 9),
                simpson = round(bl$alpha_diversity(abundances, "simpson"), 9)),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
