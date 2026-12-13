//! Optional arguments of builtins: the default when one is left out or nil,
//! and an error when one is given that cannot be used. A builtin must never
//! fall back to its default for a value the caller did give.

use bl_core::error::{BioLangError, Result};
use bl_core::value::Value;

/// A whole number that is not negative, such as a count or a window. A Float
/// without a fraction counts as whole: R and JSON both write 4 as 4.0.
pub(crate) fn whole_or(
    value: Option<&Value>,
    default: usize,
    func: &str,
    name: &str,
) -> Result<usize> {
    let n = whole_u64_or(value, default as u64, func, name)?;
    // A usize has 32 bits in WebAssembly, where `as` would turn 4294967300 into 4.
    usize::try_from(n).map_err(|_| {
        BioLangError::type_error(format!("{func}(): {name} is too large, got {n}"), None)
    })
}

/// The same with all 64 bits, for a random seed: it has to mean the same
/// in WebAssembly as anywhere else.
pub(crate) fn whole_u64_or(
    value: Option<&Value>,
    default: u64,
    func: &str,
    name: &str,
) -> Result<u64> {
    match value {
        None | Some(Value::Nil) => Ok(default),
        Some(Value::Int(n)) if *n >= 0 => Ok(*n as u64),
        Some(Value::Float(f)) if *f >= 0.0 && f.fract() == 0.0 && *f < 9e15 => Ok(*f as u64),
        Some(Value::Int(n)) => Err(BioLangError::type_error(
            format!("{func}(): {name} must not be negative, got {n}"),
            None,
        )),
        Some(Value::Float(f)) => Err(BioLangError::type_error(
            format!("{func}(): {name} must be a whole number, got {f}"),
            None,
        )),
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{func}(): {name} must be a whole number, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// How many values to make, such as the draws of `rnorm()`, with room for a
/// list of them.
pub(crate) fn draws(value: &Value, func: &str) -> Result<usize> {
    let n = whole_or(Some(value), 0, func, "the number of values")?;
    bl_core::memory::ensure(
        n.saturating_mul(std::mem::size_of::<Value>()),
        &format!("{func}()"),
    )?;
    Ok(n)
}

/// A number, such as a threshold.
pub(crate) fn number_or(
    value: Option<&Value>,
    default: f64,
    func: &str,
    name: &str,
) -> Result<f64> {
    match value {
        None | Some(Value::Nil) => Ok(default),
        Some(Value::Int(n)) => Ok(*n as f64),
        Some(Value::Float(f)) => Ok(*f),
        Some(other) => Err(BioLangError::type_error(
            format!("{func}(): {name} must be a number, got {}", other.type_of()),
            None,
        )),
    }
}

/// True or false.
pub(crate) fn flag_or(
    value: Option<&Value>,
    default: bool,
    func: &str,
    name: &str,
) -> Result<bool> {
    match value {
        None | Some(Value::Nil) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{func}(): {name} must be true or false, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// A gene given by its name, or by a number such as an Entrez id.
pub(crate) fn gene_name(value: &Value, otherwise: &str) -> Result<String> {
    value
        .as_name()
        .map(|name| name.into_owned())
        .ok_or_else(|| BioLangError::type_error(otherwise.to_string(), None))
}
