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
    match value {
        None | Some(Value::Nil) => Ok(default),
        Some(Value::Int(n)) if *n >= 0 => Ok(*n as usize),
        Some(Value::Float(f)) if *f >= 0.0 && f.fract() == 0.0 && *f < 9e15 => Ok(*f as usize),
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
