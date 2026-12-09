use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

/// Parse source text and return LSP diagnostics: parse errors, and warnings
/// such as a copy-returning call whose result is thrown away.
pub fn diagnose(source: &str) -> Vec<Diagnostic> {
    bl_language::diagnose(source)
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
        let found = diagnose("let xs = [1]\npush(xs, 2)\nprintln(xs)");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].severity, Some(DiagnosticSeverity::WARNING));
        let broken = diagnose("let = 1");
        assert_eq!(broken[0].severity, Some(DiagnosticSeverity::ERROR));
    }
}
