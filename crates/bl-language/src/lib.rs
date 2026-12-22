//! Shared, filesystem-free language services used by the native LSP and WASM
//! notebook editors. Filesystem-aware definition and rename remain in bl-lsp.

use bl_core::value::Arity;
use bl_lexer::Lexer;
use bl_parser::Parser;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageDiagnostic {
    pub severity: &'static str,
    pub message: String,
    pub start: usize,
    pub end: usize,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageCompletion {
    pub label: String,
    pub kind: &'static str,
    pub detail: String,
    pub insert_text: String,
}

/// Diagnostics for a whole file: everything `diagnose` reports, plus names
/// nothing defines and calls with the wrong arguments. Not for a notebook
/// cell, which can use names other cells defined. `imports` gives the names
/// an `import "path"` without `as` brings in, or None when unknown.
pub fn diagnose_file(
    source: &str,
    imports: &dyn Fn(&str) -> Option<Vec<String>>,
) -> Vec<LanguageDiagnostic> {
    let mut found = diagnose(source);
    if found.iter().any(|item| item.severity == "error") {
        return found;
    }
    let Ok(tokens) = Lexer::new(source).tokenize() else {
        return found;
    };
    let Ok(parsed) = Parser::new(tokens).parse() else {
        return found;
    };
    found.extend(
        bl_runtime::resolve::check_names(&parsed.program, imports)
            .into_iter()
            .map(|finding| {
                let severity = match finding.severity {
                    bl_runtime::resolve::Severity::Error => "error",
                    bl_runtime::resolve::Severity::Warning => "warning",
                };
                diagnostic(
                    source,
                    severity,
                    finding.message,
                    finding.span.start,
                    finding.span.end,
                )
            }),
    );
    found.sort_by_key(|item| item.start);
    found
}

pub fn diagnose(source: &str) -> Vec<LanguageDiagnostic> {
    let tokens = match Lexer::new(source).tokenize() {
        Ok(tokens) => tokens,
        Err(error) => {
            let span = error.span.unwrap_or_default();
            return vec![diagnostic(
                source,
                "error",
                error.message.clone(),
                span.start,
                span.end,
            )];
        }
    };
    match Parser::new(tokens).parse() {
        Ok(result) => {
            let mut found = result
                .errors
                .iter()
                .map(|error| {
                    let span = error.span.unwrap_or_default();
                    diagnostic(source, "error", error.message.clone(), span.start, span.end)
                })
                .collect::<Vec<_>>();
            found.extend(
                bl_parser::lint::discarded_results(&result.program)
                    .into_iter()
                    .map(|warning| {
                        diagnostic(
                            source,
                            "warning",
                            warning.message,
                            warning.span.start,
                            warning.span.end,
                        )
                    }),
            );
            found
        }
        Err(error) => {
            let span = error.span.unwrap_or_default();
            vec![diagnostic(
                source,
                "error",
                error.message.clone(),
                span.start,
                span.end,
            )]
        }
    }
}

pub fn completions(prefix: &str) -> Vec<LanguageCompletion> {
    let wanted = prefix.to_ascii_lowercase();
    let matches = |name: &str| name.to_ascii_lowercase().starts_with(&wanted);
    let mut values = bl_runtime::builtins::all_builtin_arities()
        .into_iter()
        .filter(|(name, _)| matches(name))
        .filter_map(|(name, arity)| {
            let detail = match bl_runtime::aliases::canonical_name(&name) {
                // `ty` lists `type`, not `type` and `typeof` side by side.
                Some(canonical) if matches(canonical) => return None,
                Some(canonical) => format!("alias of {canonical}: {}", signature(&name, &arity)),
                None => signature(&name, &arity),
            };
            Some(LanguageCompletion {
                detail,
                insert_text: name.clone(),
                label: name,
                kind: "function",
            })
        })
        .collect::<Vec<_>>();
    for keyword in KEYWORDS {
        if keyword.starts_with(&wanted) {
            values.push(LanguageCompletion {
                label: (*keyword).into(),
                kind: "keyword",
                detail: "BioLang keyword".into(),
                insert_text: (*keyword).into(),
            });
        }
    }
    values.sort_by(|left, right| left.label.cmp(&right.label));
    values
}

pub fn builtin_signature(name: &str) -> Option<String> {
    bl_runtime::builtins::all_builtin_arities()
        .into_iter()
        .find(|(candidate, _)| candidate == name)
        .map(|(name, arity)| signature(&name, &arity))
}

fn signature(name: &str, arity: &Arity) -> String {
    let arguments = match arity {
        Arity::Exact(count) => numbered(1, *count, false),
        Arity::AtLeast(minimum) => {
            let mut values = numbered(1, *minimum, false);
            if values.is_empty() {
                values.push_str("...args");
            } else {
                values.push_str(", ...args");
            }
            values
        }
        Arity::Range(minimum, maximum) => {
            let required = numbered(1, *minimum, false);
            let optional = numbered(*minimum + 1, *maximum, true);
            [required, optional]
                .into_iter()
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        }
    };
    format!("{name}({arguments})")
}

fn numbered(start: usize, end: usize, optional: bool) -> String {
    if start > end {
        return String::new();
    }
    (start..=end)
        .map(|index| format!("arg{index}{}", if optional { "?" } else { "" }))
        .collect::<Vec<_>>()
        .join(", ")
}

fn diagnostic(
    source: &str,
    severity: &'static str,
    message: String,
    start: usize,
    end: usize,
) -> LanguageDiagnostic {
    let end = end.max(start.saturating_add(1));
    let (line, column) = line_column(source, start);
    let (end_line, end_column) = line_column(source, end);
    LanguageDiagnostic {
        severity,
        message,
        start,
        end,
        line,
        column,
        end_line,
        end_column,
    }
}

fn line_column(source: &str, char_offset: usize) -> (u32, u32) {
    let mut line = 0;
    let mut column = 0;
    for (index, character) in source.chars().enumerate() {
        if index >= char_offset {
            break;
        }
        if character == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    (line, column)
}

const KEYWORDS: &[&str] = &[
    "and", "as", "assert", "break", "const", "continue", "defer", "else", "enum", "false", "fn",
    "for", "from", "guard", "if", "impl", "import", "in", "let", "match", "nil", "not", "null",
    "or", "parallel", "return", "stage", "struct", "true", "try", "unless", "while", "with",
    "yield",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_file_reports_undefined_names_and_wrong_argument_counts() {
        let found = diagnose_file("let count = 1\nprintln(cuont)\nlen([1], 2)\n", &|_| None);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].severity, "error");
        assert_eq!((found[0].line, found[0].column), (1, 8));
        assert!(
            found[0].message.contains("did you mean 'count'?"),
            "{found:?}"
        );
        assert!(
            found[1].message.contains("len() takes 1 argument"),
            "{found:?}"
        );
    }

    #[test]
    fn a_single_cell_is_not_checked_for_names_defined_elsewhere() {
        // Notebook cells share state, so a cell can use a name another set.
        assert!(diagnose("println(from_an_earlier_cell)").is_empty());
    }

    #[test]
    fn a_file_that_does_not_parse_reports_only_the_parse_error() {
        let found = diagnose_file("let x = [1, 2\nprintln(nope)", &|_| None);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn reports_parse_locations() {
        let result = diagnose("let x = [1, 2");
        assert!(!result.is_empty());
        assert_eq!(result[0].severity, "error");
    }

    #[test]
    fn reports_parse_locations_after_non_ascii_text() {
        let result = diagnose("# ─── 濃度 ───\nlet x = [1, 2");
        assert!(!result.is_empty());
        assert_eq!(result[0].line, 1);
    }

    fn warnings(source: &str) -> Vec<LanguageDiagnostic> {
        diagnose(source)
            .into_iter()
            .filter(|d| d.severity == "warning")
            .collect()
    }

    #[test]
    fn warns_when_a_new_list_is_thrown_away() {
        // Lists never change in place: `push(xs, 2)` on its own line builds a
        // new list and drops it, and `xs` is still [1]. The trap every Python
        // and JavaScript user walks into.
        let found = warnings("let xs = [1]\npush(xs, 2)\nprintln(xs)");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, 1);
        assert!(found[0].message.contains("`push`"), "{}", found[0].message);
        assert!(
            found[0].message.contains("xs = push(xs, "),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn warns_inside_a_loop_body_and_for_the_pipe_form() {
        let in_loop = warnings("let acc = []\nfor x in [1, 2] {\n  push(acc, x)\n}\nprintln(acc)");
        assert_eq!(in_loop.len(), 1, "{in_loop:?}");
        let piped = warnings("let xs = [3, 1]\nxs |> sort()\nprintln(xs)");
        assert_eq!(piped.len(), 1, "{piped:?}");
        assert!(piped[0].message.contains("`sort`"), "{}", piped[0].message);
    }

    #[test]
    fn a_kept_result_is_not_warned_about() {
        for source in [
            // The last line of a script, REPL entry or notebook cell is shown.
            "let xs = [1]\npush(xs, 2)",
            // A function returns its last expression.
            "fn add(xs) {\n  push(xs, 1)\n}\nprintln(add([]))",
            "let xs = push([], 1)\nprintln(xs)",
            "let xs = []\nxs = push(xs, 1)\nprintln(xs)",
            // Calls made for their effect.
            "println(1)\nprintln(2)",
            "let xs = [1]\neach(xs, |x| println(x))\nprintln(xs)",
        ] {
            assert!(
                warnings(source).is_empty(),
                "{source:?}: {:?}",
                warnings(source)
            );
        }
    }

    #[test]
    fn an_alias_is_offered_only_when_its_canonical_name_is_not() {
        let labels = |prefix: &str| {
            completions(prefix)
                .into_iter()
                .map(|item| item.label)
                .collect::<Vec<_>>()
        };
        // Both match "ty": offer the name the docs teach, once.
        assert!(labels("ty").contains(&"type".to_string()));
        assert!(!labels("ty").contains(&"typeof".to_string()));
        assert!(!labels("nc").contains(&"ncols".to_string()));
        // Only the alias matches: offer it, and say what it stands for.
        let typeof_ = completions("typeo");
        assert_eq!(typeof_.len(), 1, "{typeof_:?}");
        assert!(
            typeof_[0].detail.contains("alias of type"),
            "{}",
            typeof_[0].detail
        );
        assert!(labels("csv").contains(&"csv".to_string()));
    }

    #[test]
    fn completes_builtins_and_keywords() {
        assert!(completions("mea").iter().any(|item| item.label == "mean"));
        assert!(completions("wh").iter().any(|item| item.label == "while"));
        assert!(builtin_signature("mean").is_some());
    }
}
