//! Hints attached to errors.
//!
//! `BioLangError` has carried a `suggestions` list and printed it as `hint:`
//! lines since the beginning, but only four places in the runtime ever filled
//! it in — all of them "did you mean". Error text is the most-read
//! documentation any language has, and for someone learning it *is* the
//! teaching, so the gap mattered more than its size suggested.
//!
//! Hints are derived centrally from the kind and message rather than added at
//! every raise site. One place is testable, covers errors raised inside
//! packages as well as the core, and cannot drift out of sync with itself.

use crate::error::ErrorKind;

/// A hint plus the Help Center topic that explains the underlying idea.
pub struct Hint {
    pub text: String,
    /// Help entry id, so a front end can offer "learn more" rather than
    /// leaving the reader to guess what to search for.
    pub topic: Option<&'static str>,
}

impl Hint {
    fn new(text: impl Into<String>, topic: Option<&'static str>) -> Self {
        Self {
            text: text.into(),
            topic,
        }
    }
}

/// Pull `name` out of a message of the form `... 'name' ...`.
fn quoted(message: &str) -> Option<&str> {
    let start = message.find('\'')? + 1;
    let rest = &message[start..];
    let end = rest.find('\'')?;
    Some(&rest[..end])
}

/// Parse the two integers out of "index N out of bounds (len L)", which may
/// start with what was indexed ("row index N ...").
fn index_and_length(message: &str) -> Option<(i64, i64)> {
    let mut words = message.split_whitespace();
    words.find(|word| *word == "index")?;
    let index = words
        .next()?
        .trim_matches(|c: char| !c.is_ascii_digit() && c != '-')
        .parse()
        .ok()?;
    let length = message
        .rsplit_once("len ")?
        .1
        .trim_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    Some((index, length))
}

/// Suggestions for an error, or an empty list when nothing useful can be said.
///
/// Deliberately conservative: a wrong hint sends someone down a blind alley and
/// costs more than the silence it replaced.
/// How many edits away a name may be and still be offered as "did you
/// mean". About a third of the name and at least two, so a swapped pair of
/// letters (`lne` for `len`) is still caught, but never most of a very short
/// name: a one-letter name gets no suggestion (every other one-letter name is
/// one edit away, so `y` used to be offered `r`), and a two-letter name allows
/// one edit.
pub fn suggestion_limit(name: &str) -> usize {
    match name.chars().count() {
        0 | 1 => 0,
        2 => 1,
        n => (n / 3).max(2),
    }
}

pub fn suggest(kind: &ErrorKind, message: &str) -> Vec<Hint> {
    let lower = message.to_lowercase();

    match kind {
        ErrorKind::IndexOutOfBounds => {
            let mut hints = Vec::new();
            if let Some((index, length)) = index_and_length(message) {
                if length == 0 {
                    hints.push(Hint::new(
                        "the collection is empty, so no index is valid — check whether the step before it returned anything",
                        Some("collections"),
                    ));
                } else if index < 0 {
                    hints.push(Hint::new(
                        format!(
                            "a negative index counts from the end, so for a {length}-item collection the valid ones are -1 to -{length}"
                        ),
                        Some("collections"),
                    ));
                } else if index == length {
                    // The classic off-by-one, and worth naming as such.
                    hints.push(Hint::new(
                        format!(
                            "indices start at 0, so the last item of a {length}-item collection is at index {}",
                            length - 1
                        ),
                        Some("collections"),
                    ));
                } else {
                    hints.push(Hint::new(
                        format!("valid indices are 0 to {}", length - 1),
                        Some("collections"),
                    ));
                }
            }
            hints
        }

        // Not for a matrix or a text that is simply too large to build.
        ErrorKind::MemoryError if lower.contains(" needs about ") && !lower.contains("file") => {
            Vec::new()
        }

        ErrorKind::MemoryError => vec![Hint::new(
            "go through a large file as a stream, which holds one record at a time: \
             `fastq(path) |> filter(...) |> reduce(...)`, or take part of it with `take(n)`",
            Some("streams"),
        )],

        ErrorKind::ArityError => {
            let mut hints = Vec::new();
            // "f() is missing an argument for 'x'" is about f, not x.
            let missing = message
                .split_once("() is missing an argument")
                .map(|(name, _)| name);
            if let Some(name) = missing
                .or_else(|| quoted(message))
                .or_else(|| message.split('(').next())
            {
                let name = name.trim();
                if !name.is_empty() {
                    hints.push(Hint::new(
                        format!("check the signature with `help {name}`, or hover the name in the editor"),
                        Some("functions"),
                    ));
                }
            }
            if lower.contains("got 0") {
                hints.push(Hint::new(
                    "a function called with no arguments still needs its required ones",
                    Some("functions"),
                ));
            }
            hints
        }

        ErrorKind::NameError => {
            let mut hints = Vec::new();
            // A "did you mean" is already attached where one exists; this is
            // for the case where nothing was close enough.
            if lower.contains("undefined variable") {
                hints.push(Hint::new(
                    "declare it with `let` before use, or check the spelling",
                    Some("variables"),
                ));
                if let Some(name) = quoted(message) {
                    if name.contains('.') {
                        hints.push(Hint::new(
                            "for a package function, import the package first: `import \"name\" as alias`",
                            Some("packages"),
                        ));
                    }
                }
            }
            hints
        }

        ErrorKind::IOError => {
            let mut hints = Vec::new();
            // A web request that failed is an IOError too, and a 404 body
            // says "not found"; advice about file paths would be noise there,
            // as it is for a package the BioLang Registry does not have.
            let web_request = lower.contains("http://")
                || lower.contains("https://")
                || lower.contains("in the registry");
            if !web_request
                && (lower.contains("cannot open")
                    || lower.contains("not found")
                    || lower.contains("no such file"))
            {
                hints.push(Hint::new(
                    "relative paths resolve from the folder you ran from, not from the file's own folder",
                    Some("file-io"),
                ));
                if let Some(path) = quoted(message) {
                    if !path.contains('/') && !path.contains('\\') {
                        hints.push(Hint::new(
                            format!("if {path} lives in a subfolder, include it: \"data/{path}\""),
                            Some("file-io"),
                        ));
                    }
                }
            }
            hints
        }

        ErrorKind::TypeError => {
            let mut hints = Vec::new();
            // Only where a stream was given: a message that lists Stream among
            // the things a function takes is about some other value.
            if lower.contains("got stream") {
                // The single most common surprise for anyone new to the
                // pipe-first style.
                hints.push(Hint::new(
                    "a stream is consumed lazily — add `|> collect()` to turn it into a list first",
                    Some("streams"),
                ));
            }
            if lower.contains("requires table") {
                hints.push(Hint::new(
                    "build a table from records with `|> table()` before using table verbs",
                    Some("tables"),
                ));
            }
            hints
        }

        ErrorKind::DivisionByZero => vec![Hint::new(
            "guard the denominator, or use a conditional to handle the empty case",
            None,
        )],

        ErrorKind::UnterminatedString => vec![Hint::new(
            "add the closing quote; a `\"` inside a string needs to be written as `\\\"`",
            Some("strings"),
        )],

        // Only when the assert had no message: with one, the script has
        // already said what was expected.
        ErrorKind::AssertionFailed
            if lower.starts_with("assertion failed: expression evaluated to") =>
        {
            vec![Hint::new(
                "add a message to say what was expected: `assert condition, \"why\"`",
                Some("testing"),
            )]
        }

        // The module was found and loaded; only the name is wrong, so
        // installing anything would not help.
        ErrorKind::ImportError if lower.contains("not found in module") => vec![Hint::new(
            "the module loaded but defines nothing by that name: check the spelling against the names it defines",
            Some("packages"),
        )],

        ErrorKind::ImportError => vec![Hint::new(
            "install dependencies with `bl install`, and check the name against biolang.toml",
            Some("packages"),
        )],

        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn short_names_get_few_or_no_suggestions() {
        assert_eq!(suggestion_limit("y"), 0);
        assert_eq!(suggestion_limit("xs"), 1);
        assert_eq!(suggestion_limit("lne"), 2);
        assert_eq!(suggestion_limit("filter"), 2);
        assert_eq!(suggestion_limit("read_fastq_file"), 5);
    }

    use super::*;

    fn texts(kind: ErrorKind, message: &str) -> Vec<String> {
        suggest(&kind, message)
            .into_iter()
            .map(|hint| hint.text)
            .collect()
    }

    #[test]
    fn an_off_by_one_index_names_the_last_valid_index() {
        let hints = texts(ErrorKind::IndexOutOfBounds, "index 3 out of bounds (len 3)");
        assert!(hints[0].contains("indices start at 0"), "{hints:?}");
        assert!(hints[0].contains("index 2"), "{hints:?}");
    }

    #[test]
    fn an_index_far_past_the_end_states_the_valid_range() {
        let hints = texts(ErrorKind::IndexOutOfBounds, "index 9 out of bounds (len 3)");
        assert!(hints[0].contains("0 to 2"), "{hints:?}");
    }

    #[test]
    fn a_negative_index_past_the_start_explains_counting_from_the_end() {
        let hints = texts(
            ErrorKind::IndexOutOfBounds,
            "index -5 out of bounds (len 2)",
        );
        assert!(hints[0].contains("-1 to -2"), "{hints:?}");
    }

    #[test]
    fn the_stream_hint_is_for_a_stream() {
        let hint = |message| {
            texts(ErrorKind::TypeError, message)
                .iter()
                .any(|h| h.contains("collect()"))
        };
        assert!(hint("len() requires List, got Stream"));
        assert!(!hint("reduce() requires List, Table or Stream, got Int"));
    }

    #[test]
    fn a_missing_name_in_a_loaded_module_does_not_suggest_installing() {
        let hints = texts(
            ErrorKind::ImportError,
            "name 'nope' not found in module 'lib/qc.bl'",
        );
        assert!(hints[0].contains("spelling"), "{hints:?}");
        assert!(!hints[0].contains("bl install"), "{hints:?}");
    }

    #[test]
    fn a_row_index_is_read_after_the_word_index() {
        let hints = texts(
            ErrorKind::IndexOutOfBounds,
            "row index 7 out of bounds (len 3)",
        );
        assert!(hints[0].contains("0 to 2"), "{hints:?}");
    }

    #[test]
    fn an_empty_collection_points_at_the_step_before() {
        let hints = texts(ErrorKind::IndexOutOfBounds, "index 0 out of bounds (len 0)");
        assert!(hints[0].contains("empty"), "{hints:?}");
    }

    #[test]
    fn an_arity_error_points_at_the_signature() {
        let hints = texts(
            ErrorKind::ArityError,
            "reverse_complement() expected 1 arguments, got 0",
        );
        assert!(
            hints
                .iter()
                .any(|hint| hint.contains("help reverse_complement")),
            "{hints:?}"
        );
    }

    #[test]
    fn a_missing_file_explains_relative_paths() {
        let hints = texts(
            ErrorKind::IOError,
            "csv: cannot open 'counts.csv': The system cannot find the file specified.",
        );
        assert!(hints[0].contains("relative paths"), "{hints:?}");
        assert!(
            hints.iter().any(|hint| hint.contains("data/counts.csv")),
            "{hints:?}"
        );
    }

    #[test]
    fn a_path_that_already_has_a_folder_does_not_get_the_subfolder_hint() {
        let hints = texts(ErrorKind::IOError, "cannot open 'data/counts.csv': missing");
        assert_eq!(hints.len(), 1, "{hints:?}");
    }

    #[test]
    fn a_stream_type_error_recommends_collect() {
        let hints = texts(ErrorKind::TypeError, "expected List, got Stream");
        assert!(hints[0].contains("collect()"), "{hints:?}");
    }

    #[test]
    fn an_undefined_variable_says_how_to_declare_one() {
        let hints = texts(ErrorKind::NameError, "undefined variable 'counts'");
        assert!(hints[0].contains("let"), "{hints:?}");
    }

    #[test]
    fn a_qualified_undefined_name_mentions_the_import() {
        let hints = texts(ErrorKind::NameError, "undefined variable 'sc.summary'");
        assert!(
            hints.iter().any(|hint| hint.contains("import")),
            "{hints:?}"
        );
    }

    #[test]
    fn hints_carry_a_help_topic_where_one_applies() {
        let hints = suggest(
            &ErrorKind::IndexOutOfBounds,
            "index 9 out of bounds (len 3)",
        );
        assert_eq!(hints[0].topic, Some("collections"));
    }

    #[test]
    fn kinds_with_nothing_useful_to_add_stay_silent() {
        // A wrong hint costs more than the silence it replaces.
        assert!(texts(ErrorKind::Return, "return").is_empty());
        assert!(texts(ErrorKind::Break, "break").is_empty());
    }

    #[test]
    fn a_failed_web_request_gets_no_advice_about_file_paths() {
        let hints = texts(
            ErrorKind::IOError,
            "HTTP 404 from https://rest.uniprot.org/uniprotkb/X.json: {\"messages\":[\"Resource not found\"]}",
        );
        assert!(
            hints.iter().all(|hint| !hint.contains("relative paths")),
            "{hints:?}"
        );
    }

    #[test]
    fn a_package_the_registry_lacks_gets_no_advice_about_file_paths() {
        let hints = texts(
            ErrorKind::IOError,
            "package 'oriclabs/nothing' was not found in the registry",
        );
        assert!(
            hints.iter().all(|hint| !hint.contains("relative paths")),
            "{hints:?}"
        );
    }

    #[test]
    fn a_missing_file_still_gets_advice_about_relative_paths() {
        let hints = texts(ErrorKind::IOError, "cannot open 'reads.fastq': not found");
        assert!(
            hints.iter().any(|hint| hint.contains("relative paths")),
            "{hints:?}"
        );
    }
}
