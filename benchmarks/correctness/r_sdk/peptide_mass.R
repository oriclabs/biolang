# Integer peptide masses: BioLang's peptide_mass on R strings. No R
# reference exists for this task, so it is compared with the Python one.
suppressPackageStartupMessages({ library(jsonlite); library(biolang) })

peptides <- c("SKADYEK", "MTEITAAMVKELRESTGAGMMDCK", "WYVGA", "PEPTIDEK")
results <- lapply(peptides, function(p) list(peptide = p, mass = bl$peptide_mass(bl_protein(p))))

cat(toJSON(list(peptides = results), auto_unbox = TRUE, pretty = TRUE, digits = 10))
cat("\n")
