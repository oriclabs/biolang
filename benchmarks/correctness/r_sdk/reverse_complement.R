# Reverse complements: Biostrings reads the FASTA, BioLang computes.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
names(seqs) <- sub(" .*$", "", names(seqs))
rc <- vapply(as.character(seqs), function(s) as.character(unclass(bl$reverse_complement(bl_dna(s)))),
             character(1))

cat(toJSON(list(sequences = as.list(rc)), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
