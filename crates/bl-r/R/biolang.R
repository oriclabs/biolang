# The biolang package's R interface. The native routines it calls return
# list(ok, value, warnings) or list(ok = FALSE, kind, message, warnings);
# .bl_result() turns those into a value, R warnings, and a classed error.

.bl_state <- new.env(parent = emptyenv())

# Before anything else reaches the Rust half: see prepare() in
# src/rust/src/lib.rs. Without it, the package's first native call could
# lose its result to R's garbage collector.
.onLoad <- function(libname, pkgname) prepare()

.bl_result <- function(result) {
  for (message in result$warnings) {
    warning(message, call. = FALSE)
  }
  if (isTRUE(result$ok)) {
    return(result$value)
  }
  condition <- structure(
    class = c("biolang_error", "error", "condition"),
    list(message = result$message, call = NULL, kind = result$kind)
  )
  stop(condition)
}

.bl_pointer <- function(session) {
  if (is.null(session)) session <- bl_default_session()
  if (!inherits(session, "bl_session")) {
    stop("`session` is a BioLang session from bl_session()", call. = FALSE)
  }
  session$pointer
}

#' Open a BioLang session
#'
#' A session keeps its variables and functions from one call to the next.
#' It runs on an engine thread of its own; close it with bl_close(), or let
#' R's garbage collector end it.
#' @export
bl_session <- function() {
  session <- new.env(parent = emptyenv())
  session$pointer <- .bl_result(session_open())
  class(session) <- "bl_session"
  session
}

#' Close a session
#' @export
bl_close <- function(session) {
  invisible(session_close(.bl_pointer(session)))
}

#' The session the functions use when not given one, opened on first use
#' @export
bl_default_session <- function() {
  current <- .bl_state$default
  if (is.null(current) || !session_is_open(current$pointer)) {
    current <- bl_session()
    .bl_state$default <- current
  }
  current
}

#' Run BioLang code
#'
#' @param code BioLang source; the value of its last expression is returned.
#' @param bindings A named list of R values to define as variables first.
#' @param session A session from bl_session(); by default the shared one.
#' @export
bl_eval <- function(code, bindings = NULL, session = NULL) {
  pointer <- .bl_pointer(session)
  for (name in names(bindings)) {
    .bl_result(session_assign(pointer, name, bindings[[name]]))
  }
  .bl_result(session_eval(pointer, paste(code, collapse = "\n")))
}

#' Call a BioLang builtin, or a function a session defined, with R values
#' @export
bl_call <- function(function_name, ..., session = NULL) {
  .bl_result(session_call(.bl_pointer(session), function_name, list(...)))
}

#' Read a session variable
#' @export
bl_get <- function(name, session = NULL) {
  .bl_result(session_get(.bl_pointer(session), name))
}

#' Define a session variable from an R value
#' @export
bl_assign <- function(name, value, session = NULL) {
  invisible(.bl_result(session_assign(.bl_pointer(session), name, value)))
}

#' Sequences, sets and tuples
#'
#' BioLang checks a sequence's letters when it receives it.
#' @export
bl_dna <- function(x) .bl_sequence(x, "bl_dna")
#' @export
bl_rna <- function(x) .bl_sequence(x, "bl_rna")
#' @export
bl_protein <- function(x) .bl_sequence(x, "bl_protein")

.bl_sequence <- function(x, class) {
  if (!is.character(x) || length(x) != 1 || is.na(x)) {
    stop("a sequence is one string", call. = FALSE)
  }
  structure(as.character(x), class = class)
}

#' @export
bl_as_set <- function(x) structure(unique(x), class = "bl_set")

#' @export
bl_tuple <- function(...) structure(list(...), class = "bl_tuple")

#' The engine's version
#' @export
bl_version <- function() engine_version()

#' The names of BioLang's builtin functions
#' @export
bl_builtins <- function() builtin_names()

#' Every builtin as a function: bl$gc_content(bl_dna("ATGC"))
#' @export
bl <- structure(list(), class = "bl_builtins")

#' @export
`$.bl_builtins` <- function(x, name) {
  if (!name %in% .bl_builtin_set()) {
    stop(sprintf("BioLang has no builtin named '%s'", name), call. = FALSE)
  }
  function(...) bl_call(name, ...)
}

#' @export
.DollarNames.bl_builtins <- function(x, pattern = "") {
  grep(pattern, .bl_builtin_set(), value = TRUE)
}

.bl_builtin_set <- function() {
  if (is.null(.bl_state$builtins)) .bl_state$builtins <- builtin_names()
  .bl_state$builtins
}

#' @export
print.bl_builtins <- function(x, ...) {
  cat(sprintf("BioLang's %d builtins: bl$name(...) calls one.\n", length(.bl_builtin_set())))
  invisible(x)
}

#' @export
print.bl_session <- function(x, ...) {
  cat(if (session_is_open(x$pointer)) "<BioLang session>\n" else "<BioLang session, closed>\n")
  invisible(x)
}

.bl_print_sequence <- function(x, label) {
  text <- unclass(x)
  if (nchar(text) > 60) text <- paste0(substr(text, 1, 57), "...")
  cat(sprintf("%s %s\n", label, text))
  invisible(x)
}

#' @export
print.bl_dna <- function(x, ...) .bl_print_sequence(x, "DNA")
#' @export
print.bl_rna <- function(x, ...) .bl_print_sequence(x, "RNA")
#' @export
print.bl_protein <- function(x, ...) .bl_print_sequence(x, "Protein")

#' @export
print.bl_set <- function(x, ...) {
  cat("BioLang set:\n")
  print(unclass(x), ...)
  invisible(x)
}

#' @export
print.bl_tuple <- function(x, ...) {
  cat("BioLang tuple:\n")
  print(unclass(x), ...)
  invisible(x)
}

#' @export
format.bl_value <- function(x, ...) {
  described <- value_describe(x)
  sprintf("<BioLang %s> %s", described[1], described[2])
}

#' @export
print.bl_value <- function(x, ...) {
  cat(format(x), "\n", sep = "")
  invisible(x)
}
