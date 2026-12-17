//! What went wrong in a call.

use std::fmt;

use crate::value::Value;

/// What [`Result`](crate::Result)s carry.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// An error from BioLang, with its kind as the engine names it.
///
/// The kinds are the engine's: `NameError`, `TypeError`, `IOError`,
/// `MemoryError`, `Interrupted`, `RecursionLimit`... and, from this crate,
/// `ArgumentError` for a value BioLang cannot take (a DNA sequence with a
/// letter that is not a base, a table whose rows are not as long as its
/// columns) and `ReturnTypeError` for a typed method whose builtin gave a
/// value of another type.
///
/// ```
/// let bl = biolang::Session::new().unwrap();
/// let error = bl.eval("undefined_thing + 1").unwrap_err();
/// assert_eq!(error.kind, "NameError");
/// assert!(error.message.contains("undefined_thing"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Error {
    /// The kind: `NameError`, `TypeError`, `ArgumentError`...
    pub kind: String,
    /// What went wrong. An error from [`Session::eval`](crate::Session::eval)
    /// points into the source.
    pub message: String,
}

impl Error {
    /// An error of this kind.
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Error {
        Error {
            kind: kind.into(),
            message: message.into(),
        }
    }

    /// Whether the call was interrupted ([`Session::interrupt`](crate::Session::interrupt)).
    pub fn is_interrupted(&self) -> bool {
        self.kind == "Interrupted"
    }

    pub(crate) fn argument(message: impl Into<String>) -> Error {
        Error::new("ArgumentError", message)
    }

    /// A value converted to a Rust type it is not.
    pub(crate) fn wrong_type(want: &str, value: &Value) -> Error {
        Error::new(
            "TypeError",
            format!("expected a {want}, got a {}", value.type_name()),
        )
    }
}

impl From<bl_embed::Failure> for Error {
    fn from(failure: bl_embed::Failure) -> Error {
        Error::new(failure.kind, failure.message)
    }
}

/// The kind and the message. A message from `eval` already starts with its
/// kind and points into the source, so the kind is not written twice.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.message.starts_with(&format!("{}:", self.kind)) {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.kind, self.message)
        }
    }
}

impl std::error::Error for Error {}
