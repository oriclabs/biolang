# Translation of the first three sequences, trimmed to whole codons:
# Biostrings reads them, BioLang transcribes and translates.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
names(seqs) <- sub(" .*$", "", names(seqs))
results <- list()
for (i in seq_len(min(3, length(seqs)))) {
    s <- as.character(seqs[[i]])
    s <- substr(s, 1, (nchar(s) %/% 3) * 3)
    results[[names(seqs)[i]]] <- as.character(unclass(bl$translate(bl$transcribe(bl_dna(s)))))
}

cat(toJSON(list(translations = results), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
