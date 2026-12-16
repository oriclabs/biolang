# The parts of the R package the shared cases do not reach.

library(biolang)

expect_kind <- function(expr, kind) {
  got <- tryCatch({
    force(expr)
    "no error"
  }, biolang_error = function(e) e$kind)
  if (!identical(got, kind)) stop(sprintf("expected a %s, got %s", kind, got), call. = FALSE)
}

# Builtins as functions, and the shared session.
stopifnot(identical(bl$gc_content(bl_dna("GGCA")), 0.75))
stopifnot(identical(bl_call("mean", c(1, 2, 4.5)), 2.5))
stopifnot("gc_content" %in% bl_builtins())
stopifnot(grepl("^[0-9]+\\.[0-9]+\\.[0-9]+", bl_version()))
stopifnot(identical(unclass(bl$reverse_complement(bl_dna("AACG"))), "CGTT"))

# Vectors: R has no scalars, so one value is a value, and I() keeps a list of one.
stopifnot(identical(bl_eval("[1, 2, 3]"), c(1L, 2L, 3L)))
stopifnot(identical(bl_eval("[1.5, nil]"), c(1.5, NA)))
stopifnot(identical(bl_eval('["a", nil]'), c("a", NA)))
stopifnot(identical(bl_eval("[1, 2.5]"), c(1, 2.5)))
stopifnot(identical(bl_call("len", c(4, 5, 6)), 3L))
stopifnot(identical(bl_call("len", I(5)), 1L))
# A list of one comes back as I(), so it goes back as a list of one: records
# holding one-element lists (an interval tree's chromosome) round-trip.
stopifnot(identical(bl_eval("[7]"), I(7L)))
stopifnot(identical(bl_call("len", bl_eval("[7]")), 1L))
stopifnot(identical(bl_call("type", bl_eval('{genes: ["TP53"]}')$genes), "List"))
genes <- data.frame(chrom = c("chr1", "chr3"), start = c(100L, 100L), end = c(200L, 200L))
stopifnot(identical(nrow(bl$query_overlaps(bl$interval_tree(genes), "chr3", 150L, 151L)), 1L))
# Dates have no BioLang type: refused, not sent as numbers.
date_error <- tryCatch(bl_call("type", as.Date("2024-01-02")), biolang_error = function(e) e$kind)
stopifnot(identical(date_error, "ArgumentError"))
stopifnot(identical(
  tryCatch(bl_call("len", data.frame(when = Sys.time())), biolang_error = function(e) e$kind),
  "ArgumentError"
))
stopifnot(identical(bl_eval("type(x)", bindings = list(x = 5L)), "Int"))
stopifnot(identical(bl_eval("type(x)", bindings = list(x = 5)), "Float"))
stopifnot(isTRUE(bl_eval("x == nil", bindings = list(x = NA))))
# 2 is a double in R. As an argument, or an option in a named list, one whole
# number is an Int, so a count needs no L; other numbers and vectors stay.
stopifnot(
  identical(bl_call("type", 5), "Int"), identical(bl_call("type", 5.5), "Float"),
  identical(bl_call("type", 1e300), "Float"), identical(bl_call("type", Inf), "Float"),
  identical(bl$head(c(1.5, 2.5, 3.5), 2), c(1.5, 2.5)),
  identical(bl$kmers(bl_dna("ACGTA"), 3), c("ACG", "CGT", "GTA")),
  identical(bl$round(3.14159, 2), 3.14),
  identical(bl$mean(c(1, 2, 4)), bl$mean(c(1L, 2L, 4L)))
)
two_groups <- data.frame(gene = c("a", "b"), c1 = c(1, 5), c2 = c(2, 6), t1 = c(9, 5), t2 = c(8, 7))
stopifnot(identical(
  bl$diff_expr(two_groups, c(0, 0, 1, 1)), bl$diff_expr(two_groups, c(0L, 0L, 1L, 1L))
))
stopifnot(identical(bl_eval("3000000000"), 3e9))   # past R's 32-bit integers

# Records and lists.
record <- bl_eval('{gene: "TP53", hits: [1, 2]}')
stopifnot(identical(record$gene, "TP53"), identical(record$hits, c(1L, 2L)))
# An empty record stays a record, also inside another, and an empty list a list.
kind <- function(x) bl_eval("type(x)", bindings = list(x = x))
empty <- bl_eval("{qualifiers: {}, parts: []}")
stopifnot(
  identical(names(empty$qualifiers), character(0)), is.null(names(empty$parts)),
  identical(kind(empty$qualifiers), "Record"), identical(kind(empty$parts), "List"),
  identical(kind(list()), "List"), identical(kind(list(a = 1)[FALSE]), "Record")
)
stopifnot(identical(bl_eval("[1, \"a\"]"), list(1L, "a")))

# Data frames, with NA as nil and factors as their labels.
frame <- data.frame(gene = c("TP53", "MYC"), n = c(1L, NA), stringsAsFactors = FALSE)
bl_assign("frame", frame)
back <- bl_get("frame")
stopifnot(inherits(back, "data.frame"), identical(back$gene, frame$gene), identical(back$n, frame$n))
kept <- bl_eval("frame |> filter(|r| r.n != nil)")
stopifnot(identical(kept$gene, "TP53"))
factored <- bl_eval("x", bindings = list(x = data.frame(g = factor(c("b", "a", NA)))))
stopifnot(identical(factored$g, c("b", "a", NA)))

# Matrices keep their shape and names; R stores them by column, BioLang by row.
m <- matrix(c(1, 2, 3, 4, 5, 6), nrow = 2, dimnames = list(c("r1", "r2"), c("a", "b", "c")))
stopifnot(identical(bl_eval("x", bindings = list(x = m)), m))

# Sequences are checked as dna() checks them.
stopifnot(identical(unclass(bl_eval("x", bindings = list(x = bl_dna("acgt")))), "ACGT"))
expect_kind(bl_assign("x", bl_dna("ACGZ")), "ArgumentError")

# Values R has no type for are held, and go back unchanged.
held <- bl_eval("1..4")
stopifnot(inherits(held, "bl_value"), identical(bl_call("len", held), 3L))
stopifnot(grepl("Range", format(held)))

# Refusals.
expect_kind(bl_call("map", list(1, 2), function(x) x), "ArgumentError")
deep <- list()
for (i in 1:250) deep <- list(deep)
expect_kind(bl_assign("x", deep), "ArgumentError")
expect_kind(bl_eval("undefined_thing"), "NameError")

# Printing goes to the R console (and so to sink() and capture.output()).
printed <- capture.output(ignored <- bl_eval('println("hello")'))
stopifnot(identical(printed, "hello"))

# bl_help() says what a builtin does, or finds those about a word.
printed <- capture.output(entry <- bl_help("align"))
stopifnot(
  startsWith(printed[1], "align(seq1, seq2"),
  any(grepl("Example", printed)),
  identical(entry$name, "align")
)
invisible(capture.output(found <- bl_help("Phred")))
stopifnot("mean_phred" %in% found)
stopifnot(inherits(try(bl_help("no_such_thing"), silent = TRUE), "try-error"))
stopifnot(all(bl_builtins() %in% .subset2(biolang:::.bl_help_table(), "name")))

# Warnings are R warnings.
warned <- character()
invisible(withCallingHandlers(
  bl_eval('
    let a = table({chrom: ["chr1"], start: [0], end: [10]})
    let b = table({chrom: ["1"], start: [0], end: [10]})
    bed_intersect(a, b)
  '),
  warning = function(w) {
    warned <<- c(warned, conditionMessage(w))
    invokeRestart("muffleWarning")
  }
))
stopifnot(length(warned) > 0, any(grepl("chr", warned)))

# Sessions are separate, keep their variables, and can be closed.
a <- bl_session()
b <- bl_session()
invisible(bl_eval("let x = 1", session = a))
stopifnot(identical(bl_eval("x + 1", session = a), 2L))
expect_kind(bl_eval("x", session = b), "NameError")
bl_close(a)
bl_close(a)
expect_kind(bl_eval("1", session = a), "SessionError")
bl_close(b)

# A deep recursion is an error, not a crash of R.
s <- bl_session()
invisible(bl_eval("fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }", session = s))
stopifnot(identical(bl_eval("depth(590)", session = s), 590L))
expect_kind(bl_eval("depth(100000)", session = s), "RecursionLimit")
bl_close(s)

# While a call runs, R's thread keeps checking for Ctrl-C with
# R_CheckUserInterrupt. An elapsed-time limit is raised from that same
# check, so it stands in for the key: the call stops as Interrupted, R
# carries on, and the session still works.
s <- bl_session()
started <- Sys.time()
# R reports the limit as an error before handing it back; keep it quiet.
quiet <- options(show.error.messages = FALSE)
stopped <- tryCatch({
  setTimeLimit(elapsed = 1, transient = TRUE)
  bl_eval("let n = 0\nwhile true { n = n + 1 }", session = s)
  "not stopped"
}, biolang_error = function(e) e$kind, error = function(e) conditionMessage(e))
setTimeLimit()
options(quiet)
stopifnot(identical(stopped, "Interrupted"))
stopifnot(as.numeric(difftime(Sys.time(), started, units = "secs")) < 30)
stopifnot(identical(bl_eval("1 + 1", session = s), 2L))
bl_close(s)

# Packages: any package by name, and bundles registered from R.
s <- bl_session()
name <- bl_register_package(c(
  '{"schema": 1, "name": "r_calc", "version": "0.1.0", "capabilities": [],',
  ' "modules": {"r_calc": "import \\"r_calc/src/h\\" as h\\nfn twice(x) { h.dbl(x) }\\nfn option(x, o) { o.k }\\nfn peek(p) { read_text(p) }",',
  '             "r_calc/src/h": "fn dbl(x) { x * 2 }"}}'), session = s)
stopifnot(identical(name, "r_calc"))
calc <- bl_use("r_calc", session = s)
stopifnot(identical(calc$twice(21), 42L))
stopifnot(identical(calc$option(1, k = 5), 5L))
stopifnot(identical(sort(.DollarNames(calc)), c("option", "peek", "twice")))
expect_kind(calc$peek("biolang.R"), "PermissionDenied")
stopifnot(inherits(tryCatch(calc$missing, error = function(e) e), "error"))
bl_register_package('{"schema": 1, "name": "r_calc", "version": "0.2.0", "modules": {"r_calc": "fn twice(x) { x * 3 }"}}', session = s)
stopifnot(identical(calc$twice(2), 6L))
expect_kind(bl_register_package('{"schema": 1, "name": "r_new", "version": "1", "biolang": ">=99", "modules": {"r_new": "1"}}', session = s), "PackageError")
stopifnot(inherits(tryCatch(bl_use('apis" as x'), error = function(e) e), "error"))
bl_close(s)
# The shared session keeps a registered bundle when it is reopened.
bl_register_package('{"schema": 1, "name": "r_kept", "version": "1", "modules": {"r_kept": "fn v() { 3 }"}}')
kept <- bl_use("r_kept")
stopifnot(identical(kept$v(), 3L))
bl_close(bl_default_session())
stopifnot(identical(kept$v(), 3L))
stopifnot("ncbi_gene" %in% .DollarNames(bl_use("apis")))

cat("all R package checks passed\n")
