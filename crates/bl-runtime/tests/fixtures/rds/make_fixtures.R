# R 4.5: .rds and .RData files for read_rds/read_rdata, with each object's
# values written as CSV (write.csv, NA as "NA") to compare against.
# Rscript make_fixtures.R
set.seed(1)
df <- data.frame(
  gene = c("TP53", "BRCA1", NA, "EGFR", "MYC"),
  count = c(10L, NA, 3L, 250000L, -7L),
  score = c(1.5, NA, -0.25, 1e-10, 123456.789),
  ok = c(TRUE, FALSE, NA, TRUE, TRUE),
  group = factor(c("a", "b", "a", NA, "c")),
  day = as.Date(c("2024-01-31", "1969-12-31", NA, "2000-02-29", "2026-12-20")),
  stringsAsFactors = FALSE
)
df$utf8 <- c("caf\u00e9", "\u03b1-helix", "plain", "", "\u4e2d")
saveRDS(df, "frame.rds")
saveRDS(df, "frame_v2.rds", version = 2)
saveRDS(df, "frame_plain.rds", compress = FALSE)
saveRDS(df, "frame_ascii.rds", ascii = TRUE)
saveRDS(df, "frame_xz.rds", compress = "xz")
write.csv(df, "frame.csv", row.names = FALSE)

named <- data.frame(x = 1:3, y = c(0.1, 0.2, 0.3), row.names = c("r1", "r2", "r3"))
saveRDS(named, "rownames.rds")
write.csv(named, "rownames.csv")

m <- matrix(c(1.5, 2, 3, 4, 5, 6), nrow = 2, dimnames = list(c("g1", "g2"), c("s1", "s2", "s3")))
saveRDS(m, "matrix.rds")
saveRDS(1:10, "intseq.rds")             # compact ALTREP sequence
saveRDS(c(a = 1, b = 2.5), "named.rds")
saveRDS(list(name = "x", values = 1:3, nested = list(k = TRUE)), "list.rds")
saveRDS(list(1, "two", NULL), "unnamed.rds")
saveRDS(as.character(1:5), "deferred.rds") # deferred string ALTREP
saveRDS(new.env(), "env.rds")
saveRDS(function(x) x + 1, "function.rds")

a <- 42L; b <- df
save(a, b, file = "objects.RData")
