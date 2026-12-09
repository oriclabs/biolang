# Length and GC summary: Biostrings reads the FASTA, BioLang gives GC
# content, N50 and the mean.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
lengths <- width(seqs)
gc <- vapply(as.character(seqs), function(s) bl$gc_content(bl_dna(s)), numeric(1), USE.NAMES = FALSE)

cat(toJSON(list(n_sequences = length(seqs), total_length = sum(lengths),
                n50 = bl$n50(lengths), min_length = min(lengths),
                max_length = max(lengths), mean_gc = round(bl$mean(gc), 6)),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
