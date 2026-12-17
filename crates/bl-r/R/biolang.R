# The biolang package's R interface. The native routines it calls return
# list(ok, value, warnings) or list(ok = FALSE, kind, message, warnings);
# .bl_result() turns those into a value, R warnings, and a classed error.

.bl_state <- new.env(parent = emptyenv())
.bl_state$bundles <- list()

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
#' @return A session (class `bl_session`) to pass as `session =`.
#' @examples
#' s <- bl_session()
#' bl_eval("let total = 10", session = s)
#' bl_eval("total + 5", session = s)  # 15
#' bl_close(s)
#' @export
bl_session <- function() {
  session <- new.env(parent = emptyenv())
  session$pointer <- .bl_result(session_open())
  class(session) <- "bl_session"
  session
}

#' Close a session
#'
#' Ends the session's engine thread and frees its variables. Closing again
#' does nothing; a call to a closed session is an error.
#' @param session A session from bl_session().
#' @return NULL, invisibly.
#' @export
bl_close <- function(session) {
  invisible(session_close(.bl_pointer(session)))
}

#' The session the functions use when not given one, opened on first use
#'
#' bl_eval(), bl_call(), bl_get(), bl_assign() and `bl$name()` use it when
#' no `session` is given. If it was closed, a new one is opened.
#' @return The shared session (class `bl_session`).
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
#' @return The value of the last expression, as an R value: a number,
#'   string, list, data frame for a table, and so on.
#' @examples
#' bl_eval("1 + 2")                                   # 3
#' bl_eval("gc_content(seq)", bindings = list(seq = bl_dna("ATGC")))  # 0.5
#' @export
bl_eval <- function(code, bindings = NULL, session = NULL) {
  pointer <- .bl_pointer(session)
  for (name in names(bindings)) {
    .bl_result(session_assign(pointer, name, bindings[[name]]))
  }
  .bl_result(session_eval(pointer, paste(code, collapse = "\n")))
}

#' Call a BioLang builtin, or a function a session defined, with R values
#'
#' A single whole number is sent as a BioLang Int, so \code{2} works where a count
#' is needed and \code{2L} is not necessary. The numbers in a vector or a data frame
#' keep their R type.
#'
#' @param function_name The builtin's or function's name, as a string.
#' @param ... The arguments, as R values.
#' @param session A session from bl_session(); by default the shared one.
#' @return What the function returned, as an R value.
#' @examples
#' bl_call("gc_content", bl_dna("ATGCGC"))  # 0.667
#' @export
bl_call <- function(function_name, ..., session = NULL) {
  .bl_result(session_call(.bl_pointer(session), function_name, list(...)))
}

#' Read a session variable
#'
#' @param name The variable's name.
#' @param session A session from bl_session(); by default the shared one.
#' @return The variable's value, as an R value. An undefined name is an
#'   error of kind NameError.
#' @export
bl_get <- function(name, session = NULL) {
  .bl_result(session_get(.bl_pointer(session), name))
}

#' Define a session variable from an R value
#'
#' @param name The variable's name; it must be a BioLang name.
#' @param value An R value: a number, string, vector, list, data frame...
#' @param session A session from bl_session(); by default the shared one.
#' @return NULL, invisibly.
#' @export
bl_assign <- function(name, value, session = NULL) {
  invisible(.bl_result(session_assign(.bl_pointer(session), name, value)))
}

#' A DNA sequence
#'
#' BioLang checks a sequence's letters when it receives it.
#' @param x One string of bases.
#' @return The string, of class `bl_dna`, which BioLang receives as DNA.
#' @examples
#' bl_call("reverse_complement", bl_dna("ATGC"))
#' @export
bl_dna <- function(x) .bl_sequence(x, "bl_dna")

#' An RNA sequence
#'
#' BioLang checks the letters when it receives it: U, not T.
#' @param x One string of bases.
#' @return The string, of class `bl_rna`, which BioLang receives as RNA.
#' @export
bl_rna <- function(x) .bl_sequence(x, "bl_rna")

#' A protein sequence
#'
#' One letter for each residue; BioLang checks them when it receives it.
#' @param x One string of residues.
#' @return The string, of class `bl_protein`, which BioLang receives as a
#'   Protein.
#' @export
bl_protein <- function(x) .bl_sequence(x, "bl_protein")

.bl_sequence <- function(x, class) {
  if (!is.character(x) || length(x) != 1 || is.na(x)) {
    stop("a sequence is one string", call. = FALSE)
  }
  structure(as.character(x), class = class)
}

#' A BioLang set
#'
#' Distinct values, in the order they first appear.
#' @param x A vector or list.
#' @return `unique(x)`, of class `bl_set`, which BioLang receives as a Set.
#' @examples
#' bl_call("len", bl_as_set(c("s1", "s2", "s1")))  # 2
#' @export
bl_as_set <- function(x) structure(unique(x), class = "bl_set")

#' A BioLang tuple
#'
#' A fixed list of values, which BioLang receives as a Tuple.
#' @param ... The values, in order.
#' @return A list of class `bl_tuple`.
#' @export
bl_tuple <- function(...) structure(list(...), class = "bl_tuple")

#' The engine's version
#' @return The version, as a string such as "1.9.0".
#' @export
bl_version <- function() engine_version()

#' The names of BioLang's builtin functions
#' @return A character vector of the names.
#' @export
bl_builtins <- function() builtin_names()

#' What a BioLang builtin does
#'
#' Prints the builtin's signature, what it does and an example in BioLang.
#' @param name The builtin's name, such as `"align"`. For a name there is no
#'   builtin of, lists the builtins whose name or description has it.
#' @return The builtin's name, signature, summary and example as a list, or
#'   the names listed, invisibly.
#' @examples
#' bl_help("gc_content")
#' bl_help("phred")                   # the builtins about Phred scores
#' @export
bl_help <- function(name) {
  if (!is.character(name) || length(name) != 1 || is.na(name)) {
    stop("bl_help() takes one name, such as bl_help(\"align\")", call. = FALSE)
  }
  help <- .bl_help_table()
  row <- match(name, help$name)
  if (is.na(row)) {
    found <- grepl(name, help$name, fixed = TRUE) |
      grepl(tolower(name), tolower(help$summary), fixed = TRUE)
    if (!any(found)) {
      stop(sprintf("BioLang has no builtin named '%s', nor one about it", name), call. = FALSE)
    }
    cat(sprintf("No builtin is named '%s'. About it:\n", name))
    cat(paste0("  ", help$name[found], collapse = "\n"), "\n", sep = "")
    return(invisible(help$name[found]))
  }
  entry <- as.list(help[row, ])
  cat(entry$signature, "\n", sep = "")
  if (nzchar(entry$summary)) {
    cat("\n", paste(strwrap(entry$summary), collapse = "\n"), "\n", sep = "")
  }
  if (nzchar(entry$example)) {
    cat("\nExample (BioLang):\n", paste0("  ", strsplit(entry$example, "\n")[[1]], collapse = "\n"), "\n", sep = "")
  }
  invisible(entry)
}

# The help of the builtins and of the bundled packages' functions (named
# "apis.ncbi_gene"), from inst/builtins.tsv and inst/packages.tsv.
.bl_help_table <- function() {
  if (is.null(.bl_state$help)) {
    builtins <- .bl_tsv("builtins.tsv", 4)
    .bl_state$help <- rbind(builtins, .bl_package_table()[names(builtins)])
  }
  .bl_state$help
}

# A table written by scripts/generate-r-help.mjs: a header line, then one
# line a row, `width` cells each.
.bl_tsv <- function(file, width) {
  lines <- readLines(system.file(file, package = "biolang", mustWork = TRUE), encoding = "UTF-8")
  cells <- strsplit(lines, "\t", fixed = TRUE)
  cells <- vapply(cells, function(row) c(row, rep("", width - length(row))), character(width))
  # \\, \n and \t in a cell are a backslash, a line break and a tab.
  cells[] <- gsub("\001", "\\", gsub("\\t", "\t", gsub("\\n", "\n",
    gsub("\\\\", "\001", cells, fixed = TRUE), fixed = TRUE), fixed = TRUE), fixed = TRUE)
  table <- as.data.frame(t(cells[, -1, drop = FALSE]), stringsAsFactors = FALSE)
  names(table) <- cells[, 1]
  table
}

# The bundled packages' functions (inst/packages.tsv): name, signature,
# summary, example, package, function, parameters, required, most, flat.
.bl_package_table <- function() {
  if (is.null(.bl_state$packages)) .bl_state$packages <- .bl_tsv("packages.tsv", 10)
  .bl_state$packages
}

#' Every BioLang builtin as an R function
#'
#' `bl$name` is the builtin `name` as a function, called with R values in
#' the shared session: `bl$gc_content(x)` is `bl_call("gc_content", x)`.
#' Typing `bl$` completes the names, and `bl_help("gc_content")` says what one does.
#'
#' The functions of the bundled `apis` package (database clients) are
#' `bl$apis$name`: `bl$apis$ncbi_gene("TP53")` is `ncbi_gene("TP53")` after
#' `import "apis"`, and `bl_help("apis.ncbi_gene")` says what one does.
#' @format An empty list of class `bl_builtins`.
#' @examples
#' bl$gc_content(bl_dna("ATGC"))      # 0.5
#' bl$mean(c(1, 2, 4.5))              # 2.5
#' \dontrun{
#' bl$apis$ncbi_gene("TP53")          # needs the network
#' }
#' @export
bl <- structure(list(), class = "bl_builtins")

#' A builtin as an R function: `bl$gc_content`
#'
#' An unknown name is an error.
#' @param x `bl`.
#' @param name The builtin's name.
#' @return A function that calls the builtin with its arguments in the
#'   shared session.
#' @export
`$.bl_builtins` <- function(x, name) {
  if (name %in% .bl_package_table()$package) {
    return(structure(list(), class = "bl_package", package = name))
  }
  if (!name %in% .bl_builtin_set()) {
    stop(sprintf("BioLang has no builtin named '%s'", name), call. = FALSE)
  }
  function(...) bl_call(name, ...)
}

#' Completes `bl$` to the builtins' names in RStudio and the R console
#' @param x `bl`.
#' @param pattern The text typed so far, as a regular expression.
#' @return The builtin names that match.
#' @export
.DollarNames.bl_builtins <- function(x, pattern = "") {
  grep(pattern, .bl_builtin_set(), value = TRUE)
}

# The builtins, and the apis functions that were builtins before 1.10, which
# keep their plain names (bl$ncbi_gene) for compatibility: the engine loads
# the package when one is called by name. bl$apis$ncbi_gene is the documented form.
.bl_builtin_set <- function() {
  if (is.null(.bl_state$builtins)) {
    table <- .bl_package_table()
    .bl_state$builtins <- union(builtin_names(), table[["function"]][table$flat == "1"])
  }
  .bl_state$builtins
}

#' Prints how many builtins `bl` has, and how to call one
#' @param x `bl`.
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_builtins <- function(x, ...) {
  cat(sprintf("BioLang's %d builtins: bl$name(...) calls one.\n", length(.bl_builtin_set())))
  invisible(x)
}

#' A bundled package's function as an R function: `bl$apis$ncbi_gene`
#'
#' The function takes the package function's parameters by place or by
#' name, then `session`: the shared one when NULL. One with a default may be
#' left out, and NULL leaves it to the default. The first call in a session
#' imports the package there as `__bl_apis`, a name of its own that keeps
#' the session's variables apart. An unknown name is an error.
#'
#' Every package also has `update(version = NULL)`, which installs its newest
#' release from the BioLang Registry (or the release given: an older one rolls
#' back to it) for the next session, and `version()`, which gives the versions
#' installed, built in and used. They are `package_update()` and
#' `package_version()` with the package's name.
#' @param x `bl$apis`.
#' @param name The function's name.
#' @return A function that calls the package's function with R values.
#' @export
`$.bl_package` <- function(x, name) {
  package <- attr(x, "package")
  # As the session's own calls: installing is not limited by what the
  # package's code may do.
  if (name == "update") {
    return(function(version = NULL, session = NULL) {
      if (is.null(session)) session <- bl_default_session()
      arguments <- c(list(package), if (!is.null(version)) list(version))
      .bl_result(session_call(.bl_pointer(session), "package_update", arguments))
    })
  }
  if (name == "version") {
    return(function(session = NULL) {
      if (is.null(session)) session <- bl_default_session()
      .bl_result(session_call(.bl_pointer(session), "package_version", list(package)))
    })
  }
  table <- .bl_package_table()
  row <- which(table$package == package & table[["function"]] == name)
  if (length(row) != 1) {
    stop(sprintf("the BioLang package '%s' has no function named '%s'", package, name), call. = FALSE)
  }
  .bl_package_function(package, name,
    strsplit(table$parameters[row], ",", fixed = TRUE)[[1]],
    as.integer(table$required[row]), as.integer(table$most[row]) < 0)
}

.bl_package_function <- function(package, name, parameters, required, rest) {
  call_name <- sprintf("__bl_%s.%s", package, name)
  run <- function() {
    here <- environment()
    arguments <- lapply(parameters, function(p) get(p, envir = here, inherits = FALSE))
    count <- length(arguments)
    while (count > required && is.null(arguments[[count]])) count <- count - 1
    arguments <- arguments[seq_len(count)]
    if (rest) arguments <- c(arguments, eval(quote(list(...)), here))
    session <- .bl_package_session(here$session, package)
    .bl_result(session_call(session$pointer, call_name, arguments))
  }
  formal <- rep(alist(x = ), length(parameters))
  for (i in seq_along(parameters)) if (i > required) formal[i] <- list(NULL)
  names(formal) <- parameters
  if (rest) formal <- c(formal, alist(... = ))
  formals(run) <- c(formal, list(session = NULL))
  run
}

# The session, once it has imported the package as __bl_<package>. The
# shared session, if it was reopened, gets the bundles registered into it
# again first.
.bl_package_session <- function(session, package) {
  shared <- is.null(session)
  if (shared) session <- bl_default_session()
  pointer <- .bl_pointer(session)
  if (!package %in% session$imported) {
    if (shared && !is.null(.bl_state$bundles[[package]])) {
      .bl_result(session_register_package(pointer, .bl_state$bundles[[package]]))
    }
    .bl_result(session_eval(pointer, sprintf('import "%s" as %s', package, .bl_alias(package))))
    session$imported <- c(session$imported, package)
  }
  session
}

# The private name a package is imported under: "_" doubled and "-" written
# "_h", so no two package names share one ("a-b" and "a_b" did).
.bl_alias <- function(package) {
  paste0("__bl_", gsub("-", "_h", gsub("_", "__", package, fixed = TRUE), fixed = TRUE))
}

.bl_check_package_name <- function(name) {
  if (!is.character(name) || length(name) != 1 || is.na(name) ||
      !grepl("^[a-z][a-z0-9_-]{0,63}$", name)) {
    stop("a package name is lowercase letters, digits, '_' and '-', starting with a letter",
      call. = FALSE)
  }
  name
}

#' Use a BioLang package from R
#'
#' A package's functions as R functions: `pgx <- bl_use("pgx")`, then
#' `pgx$star_alleles(calls)`. The package is one installed with
#' `bl install`, one in `./packages`, a bundled one (`apis`), or one
#' registered with bl_register_package(). It is imported the first time one
#' of its functions is called. Arguments go by place; named arguments are
#' gathered into the record of options a function takes last.
#' @param name The package's name.
#' @param session A session from bl_session(); by default the shared one.
#' @return The package (class `bl_use`); `$name` is one of its functions.
#' @examples
#' \dontrun{
#' apis <- bl_use("apis")
#' apis$ncbi_gene("TP53")             # needs the network
#' }
#' @export
bl_use <- function(name, session = NULL) {
  structure(list(), class = "bl_use", package = .bl_check_package_name(name), session = session)
}

#' A function of a package from bl_use(): `pgx$star_alleles`
#' @param x A package from bl_use().
#' @param name The function's name.
#' @return A function that calls the package's function with R values.
#' @export
`$.bl_use` <- function(x, name) {
  package <- attr(x, "package")
  given <- attr(x, "session")
  if (!name %in% .bl_use_functions(x)) {
    stop(sprintf("the BioLang package '%s' has no function named '%s'", package, name), call. = FALSE)
  }
  call_name <- sprintf("%s.%s", .bl_alias(package), name)
  function(...) {
    arguments <- list(...)
    named <- names(arguments)
    if (!is.null(named) && any(named != "")) {
      arguments <- c(unname(arguments[named == ""]), list(arguments[named != ""]))
    }
    session <- .bl_package_session(given, package)
    .bl_result(session_call(session$pointer, call_name, arguments))
  }
}

.bl_use_functions <- function(x) {
  package <- attr(x, "package")
  session <- .bl_package_session(attr(x, "session"), package)
  alias <- .bl_alias(package)
  unlist(.bl_result(session_eval(session$pointer,
    sprintf('%s |> keys() |> filter(|k| type(%s[k]) == "Function")', alias, alias))))
}

#' Completes a package's `$` to its function names
#' @param x A package from bl_use().
#' @param pattern The text typed so far, as a regular expression.
#' @return The function names that match.
#' @export
.DollarNames.bl_use <- function(x, pattern = "") {
  grep(pattern, .bl_use_functions(x), value = TRUE)
}

#' Prints a package from bl_use()
#' @param x A package from bl_use().
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_use <- function(x, ...) {
  cat(sprintf("<BioLang package %s>\n", attr(x, "package")))
  invisible(x)
}

#' Register a package bundle
#'
#' A bundle is a whole package as JSON: its name, version, the BioLang it
#' needs, the capabilities it declares, and its modules' sources. Once
#' registered, bl_use() and `import` find it by name, and its code runs with
#' only the capabilities it declares. Registering the same name again
#' replaces it. The shared session keeps its bundles if it is reopened.
#' @param bundle The bundle's JSON text, as one string or as lines.
#' @param session A session from bl_session(); by default the shared one.
#' @return The package's name.
#' @examples
#' bl_register_package('{"schema": 1, "name": "calc", "version": "0.1.0",
#'   "capabilities": [], "modules": {"calc": "fn twice(x) { x * 2 }"}}')
#' bl_use("calc")$twice(21)  # 42
#' @export
bl_register_package <- function(bundle, session = NULL) {
  text <- paste(bundle, collapse = "\n")
  shared <- is.null(session)
  if (shared) session <- bl_default_session()
  name <- .bl_result(session_register_package(.bl_pointer(session), text))
  if (shared) .bl_state$bundles[[name]] <- text
  # Registered again, the code is new: import it afresh.
  session$imported <- setdiff(session$imported, name)
  name
}

#' Completes `bl$apis$` to the package's function names
#' @param x `bl$apis`.
#' @param pattern The text typed so far, as a regular expression.
#' @return The function names that match.
#' @export
.DollarNames.bl_package <- function(x, pattern = "") {
  table <- .bl_package_table()
  functions <- c(table[["function"]][table$package == attr(x, "package")], "update", "version")
  grep(pattern, functions, value = TRUE)
}

#' Prints how many functions a bundled package has, and how to call one
#' @param x `bl$apis`.
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_package <- function(x, ...) {
  package <- attr(x, "package")
  cat(sprintf("The BioLang package %s's %d functions: bl$%s$name(...) calls one.\n",
    package, sum(.bl_package_table()$package == package), package))
  invisible(x)
}

#' Prints a session, and whether it is closed
#' @param x A session from bl_session().
#' @param ... Not used.
#' @return `x`, invisibly.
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

#' Prints a DNA sequence, cut to 60 letters
#' @param x A sequence from bl_dna() or BioLang.
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_dna <- function(x, ...) .bl_print_sequence(x, "DNA")

#' Prints an RNA sequence, cut to 60 letters
#' @param x A sequence from bl_rna() or BioLang.
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_rna <- function(x, ...) .bl_print_sequence(x, "RNA")

#' Prints a protein sequence, cut to 60 letters
#' @param x A sequence from bl_protein() or BioLang.
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_protein <- function(x, ...) .bl_print_sequence(x, "Protein")

#' Prints a set's values under "BioLang set:"
#' @param x A set from bl_as_set() or BioLang.
#' @param ... Passed to print() for the values.
#' @return `x`, invisibly.
#' @export
print.bl_set <- function(x, ...) {
  cat("BioLang set:\n")
  print(unclass(x), ...)
  invisible(x)
}

#' Prints a tuple's values under "BioLang tuple:"
#' @param x A tuple from bl_tuple() or BioLang.
#' @param ... Passed to print() for the values.
#' @return `x`, invisibly.
#' @export
print.bl_tuple <- function(x, ...) {
  cat("BioLang tuple:\n")
  print(unclass(x), ...)
  invisible(x)
}

#' A BioLang value with no R form, as text: its type and how BioLang shows it
#'
#' A stream, a range or a function comes back as a `bl_value`, which can be
#' passed back to BioLang but not read in R.
#' @param x A `bl_value`.
#' @param ... Not used.
#' @return A string such as "<BioLang Range> 1..4".
#' @export
format.bl_value <- function(x, ...) {
  described <- value_describe(x)
  sprintf("<BioLang %s> %s", described[1], described[2])
}

#' Prints a BioLang value with no R form, as format() gives it
#' @param x A `bl_value`.
#' @param ... Not used.
#' @return `x`, invisibly.
#' @export
print.bl_value <- function(x, ...) {
  cat(format(x), "\n", sep = "")
  invisible(x)
}
