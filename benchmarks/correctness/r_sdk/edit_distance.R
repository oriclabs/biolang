# Pairwise edit distance over five sequences: Biostrings reads them,
# BioLang computes.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
names(seqs) <- sub(" .*$", "", names(seqs))
n <- min(5, length(seqs))
subs <- substr(as.character(seqs[1:n]), 1, 300)
pairs <- list()
for (i in 1:(n - 1)) {
    for (j in (i + 1):n) {
        pairs[[length(pairs) + 1]] <- list(a = names(seqs)[i], b = names(seqs)[j],
                                           distance = bl$edit_distance(subs[[i]], subs[[j]]))
    }
}

cat(toJSON(list(pairs = pairs), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
