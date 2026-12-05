//! `gc_content()`'s second argument, read in one place.
//!
//! The builtin is registered twice, once for the native build and once for
//! the build that has no file access, and both have to refuse the same
//! mistakes in the same words.

use crate::error::{BioLangError, Result};
use crate::value::Value;

/// GC content of `seq` under the option record a script passed, if it passed
/// one. `{ambiguous: "remove"}`, the default, is GC over the bases whose GC
/// state is known. `{ambiguous: "count"}` is G and C over the full length.
pub fn gc_content_with(seq: &str, options: Option<&Value>) -> Result<f64> {
    const EXPECTED: &str = "{ambiguous: \"remove\"} or {ambiguous: \"count\"}";
    let Some(options) = options else {
        return Ok(bio_core::seq_ops::gc_content(seq));
    };
    let Value::Record(fields) = options else {
        return Err(BioLangError::type_error(
            format!(
                "gc_content(): the second argument is {EXPECTED}, got {}",
                options.type_of()
            ),
            None,
        ));
    };
    let mut count_all = false;
    for (key, value) in fields.iter() {
        match (key.as_str(), value) {
            ("ambiguous", Value::Str(how)) if how == "remove" => count_all = false,
            ("ambiguous", Value::Str(how)) if how == "count" => count_all = true,
            ("ambiguous", other) => {
                return Err(BioLangError::type_error(
                    format!("gc_content(): ambiguous is \"remove\" or \"count\", got {other}"),
                    None,
                ))
            }
            (other, _) => {
                return Err(BioLangError::type_error(
                    format!(
                        "gc_content() has no option '{other}'. Its second argument is {EXPECTED}"
                    ),
                    None,
                ))
            }
        }
    }
    Ok(if count_all {
        bio_core::seq_ops::gc_content_of_length(seq)
    } else {
        bio_core::seq_ops::gc_content(seq)
    })
}
