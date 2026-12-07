.libPaths(c(Sys.getenv("RLIB"), .libPaths()))
suppressMessages(library(comorbidity))
out <- Sys.getenv("OUT")
cats <- as.vector(outer(LETTERS, sprintf("%02d", 0:99), paste0))
codes <- c(cats, as.vector(outer(cats, as.character(0:9), paste0)))
d <- data.frame(id = seq_along(codes), code = codes)
for (map in c("charlson_icd10_quan", "elixhauser_icd10_quan")) {
  x <- comorbidity(d, "id", "code", map = map, assign0 = FALSE)
  flags <- as.matrix(x[, -1])
  hit <- which(rowSums(flags) > 0)
  lines <- vapply(hit, function(i) paste(codes[i], paste(colnames(flags)[flags[i, ] == 1], collapse = ",")), "")
  writeLines(lines, file.path(out, paste0(map, ".txt")))
  cat(map, length(hit), paste(colnames(flags), collapse=" "), "\n")
}
