# The routines src/rust/src/lib.rs registers through extendr. Written by
# hand in the form rextendr::document() writes; keep the two in step.

#' @useDynLib biolang, .registration = TRUE
NULL

session_open <- function() .Call(wrap__session_open)

session_close <- function(session) .Call(wrap__session_close, session)

session_is_open <- function(session) .Call(wrap__session_is_open, session)

session_eval <- function(session, source) .Call(wrap__session_eval, session, source)

session_call <- function(session, function_name, arguments) .Call(wrap__session_call, session, function_name, arguments)

session_register_package <- function(session, bundle) .Call(wrap__session_register_package, session, bundle)

session_get <- function(session, name) .Call(wrap__session_get, session, name)

session_assign <- function(session, name, value) .Call(wrap__session_assign, session, name, value)

value_describe <- function(value) .Call(wrap__value_describe, value)

engine_version <- function() .Call(wrap__engine_version)

builtin_names <- function() .Call(wrap__builtin_names)

prepare <- function() .Call(wrap__prepare)
