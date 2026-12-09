# GC content per sequence: Biostrings reads the FASTA, BioLang computes.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
names(seqs) <- sub(" .*$", "", names(seqs))
gc <- vapply(as.character(seqs), function(s) round(bl$gc_content(bl_dna(s)), 6), numeric(1))

cat(toJSON(list(gc_per_sequence = as.list(gc), n_sequences = length(seqs)),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
