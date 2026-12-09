# R's garbage collector running at the worst moment, from the package's
# first native call on. Runs in a process of its own (Rscript tests/gc.R),
# because the first call is the point: extendr sets up its bookkeeping then,
# allocating while the value just made is not yet protected, and a
# collection at that moment freed the value while it was being filled. It
# showed as `bl$gc_content(...)` failing with "SET_STRING_ELT() can only be
# applied to a 'character vector'", or a crash, after Biostrings had read a
# large FASTA file. gctorture() collects at every allocation, so here it
# fails every time.

library(biolang)

gctorture(TRUE)
names <- bl_builtins()
gctorture(FALSE)
stopifnot(length(names) > 1000, "gc_content" %in% names)

gctorture(TRUE)
gc_fraction <- bl$gc_content(bl_dna("ATGCGC"))
values <- bl_eval('[1, 2, 3] |> map(|x| {n: x, s: str(x)})')
gctorture(FALSE)
stopifnot(abs(gc_fraction - 4 / 6) < 1e-12)
stopifnot(identical(values[[3]]$s, "3"))

cat("gc: ok\n")
