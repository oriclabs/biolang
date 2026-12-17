# The cases every BioLang SDK runs (sdk/conformance/cases.json), through R
# values. Wire values in a case become R values ({"$dna": "AC"} is
# bl_dna("AC")), results become wire values again, and the comparison is
# strict about types: 6L and 6 differ, as Int and Float do in BioLang.
#
# BIOLANG_CONFORMANCE names the cases file; from a checkout it is found by
# itself. Without it (a check of a source tarball) the test says so and stops.

library(biolang)

`%||%` <- function(a, b) if (is.null(a)) b else a

candidates <- c(
  Sys.getenv("BIOLANG_CONFORMANCE"),
  file.path("..", "..", "..", "sdk", "conformance", "cases.json"),
  file.path("..", "..", "..", "..", "sdk", "conformance", "cases.json")
)
cases_path <- Filter(function(p) nzchar(p) && file.exists(p), candidates)[1]
if (is.na(cases_path) || !requireNamespace("jsonlite", quietly = TRUE)) {
  cat("conformance cases or jsonlite not found; skipping\n")
  quit(save = "no")
}

from_wire <- function(v) {
  tags <- names(v)
  if (is.list(v) && length(v) == 1 && !is.null(tags) && startsWith(tags, "$")) {
    body <- v[[1]]
    return(switch(tags,
      "$dna" = bl_dna(body),
      "$rna" = bl_rna(body),
      "$protein" = bl_protein(body),
      "$set" = bl_as_set(lapply(body, from_wire)),
      "$tuple" = do.call(bl_tuple, lapply(body, from_wire)),
      "$record" = lapply(body, from_wire),
      "$float" = c("NaN" = NaN, "Infinity" = Inf, "-Infinity" = -Inf)[[body]],
      "$table" = table_from_wire(body),
      "$matrix" = matrix_from_wire(body),
      stop("no R value for the tag ", tags)
    ))
  }
  if (is.list(v)) return(lapply(v, from_wire))
  v
}

table_from_wire <- function(body) {
  columns <- unlist(body$columns)
  frame <- lapply(seq_along(columns), function(j) {
    values <- lapply(body$rows, function(row) row[[j]])
    if (all(vapply(values, function(x) length(x) == 1 && is.atomic(x), logical(1)))) unlist(values) else I(values)
  })
  names(frame) <- columns
  as.data.frame(frame, stringsAsFactors = FALSE, check.names = FALSE)
}

matrix_from_wire <- function(body) {
  names <- list(unlist(body$row_names), unlist(body$col_names))
  x <- matrix(as.double(unlist(body$data)), body$nrow, body$ncol, byrow = TRUE,
    dimnames = if (length(unlist(names)) > 0) names)
  attr(x, "levels") <- if (!is.null(body$levels)) lapply(body$levels, unlist)
  x
}

matrix_to_wire <- function(x) {
  body <- list(nrow = nrow(x), ncol = ncol(x), data = lapply(as.vector(t(x)), wire_scalar))
  if (!is.null(rownames(x))) body$row_names <- as.list(rownames(x))
  if (!is.null(colnames(x))) body$col_names <- as.list(colnames(x))
  if (!is.null(attr(x, "levels"))) body$levels <- lapply(attr(x, "levels"), as.list)
  list("$matrix" = body)
}

wire_scalar <- function(v) {
  if (is.double(v) && is.nan(v)) return(list("$float" = "NaN"))
  if (is.na(v)) return(NULL)
  if (is.double(v) && is.infinite(v)) return(list("$float" = if (v > 0) "Infinity" else "-Infinity"))
  v
}

to_wire <- function(x) {
  if (is.null(x)) return(NULL)
  for (kind in c("dna", "rna", "protein")) {
    if (inherits(x, paste0("bl_", kind))) return(setNames(list(unclass(x)[[1]]), paste0("$", kind)))
  }
  if (inherits(x, "data.frame")) {
    rows <- lapply(seq_len(nrow(x)), function(i) unname(lapply(x, function(column) to_wire(column[[i]]))))
    return(list("$table" = list(columns = as.list(names(x)), rows = rows)))
  }
  if (is.matrix(x)) return(matrix_to_wire(x))
  if (inherits(x, "bl_set")) return(list("$set" = to_wire_items(unclass(x))))
  if (inherits(x, "bl_tuple")) return(list("$tuple" = to_wire_items(unclass(x))))
  if (is.list(x)) return(lapply(x, to_wire))
  # A BioLang list of one comes back as I(x).
  if (inherits(x, "AsIs")) return(to_wire_items(unclass(x)))
  if (is.atomic(x) && length(x) == 1) return(wire_scalar(x))
  to_wire_items(x)
}

to_wire_items <- function(x) {
  if (is.list(x)) unname(lapply(x, to_wire)) else lapply(unname(as.list(x)), wire_scalar)
}

ordered <- function(items) items[order(vapply(items, function(v) paste(deparse(v), collapse = ""), ""))]

same <- function(got, expected) {
  if (is.list(expected) && identical(names(expected), "$set")) {
    return(is.list(got) && identical(names(got), "$set") &&
      same(ordered(got[["$set"]]), ordered(expected[["$set"]])))
  }
  if (is.null(expected)) return(is.null(got))
  if (is.list(expected)) {
    if (!is.list(got) || length(got) != length(expected)) return(FALSE)
    keys <- names(expected)
    if (!is.null(keys) && length(keys) > 0) {
      if (is.null(names(got)) || !setequal(names(got), keys)) return(FALSE)
      for (key in keys) if (!same(got[[key]], expected[[key]])) return(FALSE)
      return(TRUE)
    }
    for (i in seq_along(expected)) if (!same(got[[i]], expected[[i]])) return(FALSE)
    return(TRUE)
  }
  identical(got, expected)
}

run_step <- function(session, step) {
  printed_file <- tempfile()
  connection <- file(printed_file, open = "w")
  sink(connection)
  outcome <- tryCatch(
    {
      value <- if (!is.null(step$eval)) {
        bl_eval(step$eval, session = session)
      } else if (!is.null(step$call)) {
        do.call(bl_call, c(list(step$call), lapply(step$args, from_wire), list(session = session)))
      } else if (!is.null(step$set)) {
        bl_assign(step$set, from_wire(step$value), session = session)
      } else {
        bl_get(step$get, session = session)
      }
      list(ok = TRUE, value = value)
    },
    biolang_error = function(e) list(ok = FALSE, kind = e$kind, message = conditionMessage(e)),
    finally = {
      sink()
      close(connection)
    }
  )
  size <- file.size(printed_file)
  printed <- if (size > 0) readChar(printed_file, size, useBytes = TRUE) else ""
  outcome$output <- gsub("\r\n", "\n", printed, fixed = TRUE)
  outcome
}

# A bundled package's function, called in a case by its private name
# (__bl_apis.ncbi_gene), as bl$apis$ncbi_gene, or NULL.
package_function <- function(name) {
  parts <- regmatches(name, regexec("^__bl_([A-Za-z_][A-Za-z0-9_]*)\\.(.+)$", name))[[1]]
  if (length(parts) != 3) return(NULL)
  tryCatch(`$`(`$`(bl, parts[2]), parts[3]), error = function(e) NULL)
}

check <- function(got, expect) {
  wrong <- character()
  if (!identical(got$ok, expect$ok)) wrong <- c(wrong, "ok")
  if ("value" %in% names(expect) && !same(to_wire(got$value), expect$value)) wrong <- c(wrong, "value")
  if (!is.null(expect$output) && !is.null(got$output) && !identical(got$output, expect$output)) wrong <- c(wrong, "output")
  if (!is.null(expect$error_kind) && !identical(got$kind, expect$error_kind)) wrong <- c(wrong, "error_kind")
  if (!is.null(expect$error_contains) && !grepl(expect$error_contains, got$message %||% "", fixed = TRUE)) {
    wrong <- c(wrong, "error_contains")
  }
  wrong
}

document <- jsonlite::fromJSON(cases_path, simplifyVector = FALSE)

# Each package's private name, as every SDK makes it.
for (name in names(document$package_aliases$names)) {
  got <- biolang:::.bl_alias(name)
  want <- document$package_aliases$names[[name]]
  if (!identical(got, want)) stop(sprintf("alias of '%s' is %s, not %s", name, got, want))
}
failures <- character()
steps <- 0
for (case in document$cases) {
  session <- bl_session()
  for (index in seq_along(case$steps)) {
    step <- case$steps[[index]]
    if (isTRUE(step$wire_only) || isTRUE(step$handles)) next
    steps <- steps + 1
    expect <- step$expect
    got <- run_step(session, step)
    wrong <- character()
    if (!identical(got$ok, expect$ok)) wrong <- c(wrong, "ok")
    if ("value" %in% names(expect) && !same(to_wire(got$value), expect$value)) wrong <- c(wrong, "value")
    if (!is.null(expect$output) && !identical(got$output, expect$output)) wrong <- c(wrong, "output")
    if (!is.null(expect$error_kind) && !identical(got$kind, expect$error_kind)) wrong <- c(wrong, "error_kind")
    if (!is.null(expect$error_contains) && !grepl(expect$error_contains, got$message %||% "", fixed = TRUE)) {
      wrong <- c(wrong, "error_contains")
    }
    if (length(wrong) > 0) {
      failures <- c(failures, sprintf(
        "%s, step %d: %s wrong (value=%s, output=%s, error=%s: %s)",
        case$name, index - 1, paste(wrong, collapse = ", "),
        paste(deparse(to_wire(got$value)), collapse = ""), deparse(got$output),
        got$kind %||% "", got$message %||% ""
      ))
    }
    # The same call through bl$apis$ncbi_gene, in the shared session, which
    # imports the package itself.
    method <- if (!is.null(step$call)) package_function(step$call)
    if (!is.null(method)) {
      steps <- steps + 1
      got <- tryCatch(
        list(ok = TRUE, value = do.call(method, lapply(step$args, from_wire))),
        biolang_error = function(e) list(ok = FALSE, kind = e$kind, message = conditionMessage(e))
      )
      wrong <- check(got, expect)
      if (length(wrong) > 0) {
        failures <- c(failures, sprintf(
          "%s, step %d, through bl$%s: %s wrong (value=%s, error=%s: %s)",
          case$name, index - 1, sub("^__bl_", "", step$call), paste(wrong, collapse = ", "),
          paste(deparse(to_wire(got$value)), collapse = ""), got$kind %||% "", got$message %||% ""
        ))
      }
    }
  }
  bl_close(session)
}

cat(sprintf("%d of %d steps passed\n", steps - length(failures), steps))
if (length(failures) > 0) stop(paste(c("", failures), collapse = "\n"))
