# Global alignment scores (match 1, mismatch -1, gap -2): Biostrings reads
# the sequences, BioLang aligns.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
names(seqs) <- sub(" .*$", "", names(seqs))
n <- min(4, length(seqs))
subs <- substr(as.character(seqs[1:n]), 1, 120)
results <- list()
for (i in 1:(n - 1)) {
    al <- bl$align(bl_dna(subs[[i]]), bl_dna(subs[[i + 1]]), "global", 1L, -1L, -2L)
    results[[i]] <- list(a = names(seqs)[i], b = names(seqs)[i + 1], score = al$score)
}

cat(toJSON(list(alignments = results), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
