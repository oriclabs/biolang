# Canonical 5-mers of the first sequence: Biostrings reads it, BioLang's
# kmer_count counts, and R ranks the data frame it returns. No R reference
# exists for this task, so it is compared with the Python one.
suppressPackageStartupMessages({ library(Biostrings); library(jsonlite); library(biolang) })

seqs <- readDNAStringSet("data/sequences.fa")
first <- seqs[1]
k <- 5L
counts <- bl$kmer_count(bl_dna(as.character(first[[1]])), k)
# radix ordering compares bytes, as Python does, not the locale's collation.
ranked <- counts[order(-counts$count, counts$kmer, method = "radix"), ]
top <- head(ranked, 20)

cat(toJSON(list(sequence_id = sub(" .*$", "", names(first)), k = k,
                total_kmers = sum(counts$count), unique_canonical = nrow(counts),
                top_20 = as.list(setNames(top$count, top$kmer))),
           auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
