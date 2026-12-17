//! What the typed builtin methods (builtins_gen.rs) check their value with.

use crate::error::{Error, Result};
use crate::value::Value;

/// The value a call gave, as the Rust type its builtin promises: a value of
/// another type is an [`Error`] of kind `ReturnTypeError` naming the
/// builtin, the type it promised and the type it gave. The one conversion is
/// an Int where a Float was promised (the sum of Ints, say): it is widened.
pub(crate) fn returned<T: TryFrom<Value, Error = Error>>(
    builtin: &str,
    promised: &str,
    result: Result<Value>,
) -> Result<T> {
    let value = result?;
    let given = value.type_name().to_string();
    T::try_from(value).map_err(|_| {
        Error::new(
            "ReturnTypeError",
            format!("{builtin} returned {given}, not {promised}"),
        )
    })
}
