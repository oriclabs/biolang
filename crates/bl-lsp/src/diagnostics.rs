use std::path::Path;

use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

/// Parse source text and return LSP diagnostics: parse errors, names nothing
/// defines, calls with the wrong arguments, and warnings such as a
/// copy-returning call whose result is thrown away. `path` is where the file
/// lives, so its imports can be read from disk; without it, a file with an
/// `import` is not checked for undefined names.
pub fn diagnose(source: &str, path: Option<&Path>) -> Vec<Diagnostic> {
    let resolver = bl_runtime::resolve::ImportResolver::new();
    let exports = |import_path: &str| match path {
        Some(path) => resolver.exports(import_path, Some(path)),
        None => None,
    };
    bl_language::diagnose_file(source, &exports)
        .into_iter()
        .map(|item| Diagnostic {
            range: Range::new(
                Position::new(item.line, item.column),
                Position::new(item.end_line, item.end_column),
            ),
            severity: Some(if item.severity == "warning" {
                DiagnosticSeverity::WARNING
            } else {
                DiagnosticSeverity::ERROR
            }),
            source: Some("biolang".into()),
            message: item.message,
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thrown_away_result_is_a_warning_and_a_parse_error_an_error() {
        let found = diagnose("let xs = [1]\npush(xs, 2)\nprintln(xs)", None);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].severity, Some(DiagnosticSeverity::WARNING));
        let broken = diagnose("let = 1", None);
        assert_eq!(broken[0].severity, Some(DiagnosticSeverity::ERROR));
    }

    #[test]
    fn a_name_from_a_module_beside_the_file_is_known() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("helpers.bl"), "fn tidy(x) { x }\n").unwrap();
        let file = directory.path().join("main.bl");
        let found = diagnose("import \"helpers\"\ntidy(1)\ntidyy(1)\n", Some(&file));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].severity, Some(DiagnosticSeverity::ERROR));
        assert!(
            found[0].message.contains("'tidyy' is not defined"),
            "{found:?}"
        );
    }
}
