//! Checks that read the syntax tree without running anything.
//!
//! Lists and records never change in place: `push(xs, 2)` builds a new list
//! and leaves `xs` as it was. Written on a line of its own, the way Python's
//! `xs.append(2)` or JavaScript's `xs.push(2)` is, the new list is dropped and
//! the script carries on with the old one, with no error to say why. This
//! module finds those calls so editors, `bl check` and `bl run` can say so.

use bl_core::ast::{Expr, Program, Stmt};
use bl_core::span::{Span, Spanned};

/// Builtins that return a changed copy and leave their arguments alone, with
/// what they return. Only the ones that read like an in-place change: `map`
/// and `each` are left out because they are called for their effect too.
const RETURNS_A_COPY: &[(&str, &str)] = &[
    ("push", "a new list"),
    ("pop", "a new list"),
    ("sort", "a new list"),
    ("sort_by", "a new list"),
    ("reverse", "a new list"),
    ("concat", "a new list"),
    ("unique", "a new list"),
    ("merge", "a new record"),
];

/// A call whose result is thrown away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscardedResult {
    pub message: String,
    pub span: Span,
}

/// Every call to a copy-returning builtin whose result nothing uses.
///
/// The last statement of the program, of a function body and of an `if`,
/// `try` or `do` block is that block's value (a REPL line and a notebook cell
/// show it; a function returns it), so it is not reported. A loop body's value
/// is never used, so its last statement is.
pub fn discarded_results(program: &Program) -> Vec<DiscardedResult> {
    let mut found = Vec::new();
    statements(&program.stmts, true, &mut found);
    found
}

fn statements(stmts: &[Spanned<Stmt>], last_is_kept: bool, found: &mut Vec<DiscardedResult>) {
    let count = stmts.len();
    for (index, stmt) in stmts.iter().enumerate() {
        let kept = last_is_kept && index + 1 == count;
        match &stmt.node {
            Stmt::Expr(expr) => {
                if !kept {
                    if let Some(warning) = discarded(expr) {
                        found.push(warning);
                    }
                }
                expression(expr, found);
            }
            Stmt::Let { value, .. } | Stmt::Assign { value, .. } | Stmt::Const { value, .. } => {
                expression(value, found)
            }
            Stmt::Return(Some(value)) => expression(value, found),
            Stmt::Fn { body, .. } => statements(body, true, found),
            Stmt::For {
                body, else_body, ..
            } => {
                statements(body, false, found);
                if let Some(else_body) = else_body {
                    statements(else_body, false, found);
                }
            }
            Stmt::While { body, .. } | Stmt::ParallelFor { body, .. } => {
                statements(body, false, found)
            }
            _ => {}
        }
    }
}

/// Look inside an expression for blocks that hold statements of their own.
fn expression(expr: &Spanned<Expr>, found: &mut Vec<DiscardedResult>) {
    match &expr.node {
        Expr::Call { callee, args } => {
            expression(callee, found);
            for arg in args {
                expression(&arg.value, found);
            }
        }
        Expr::Pipe { left, right } => {
            expression(left, found);
            expression(right, found);
        }
        Expr::Lambda { body, .. } => expression(body, found),
        Expr::Block(body) | Expr::DoBlock { body, .. } => statements(body, true, found),
        Expr::If {
            condition,
            then_body,
            else_body,
        } => {
            expression(condition, found);
            statements(then_body, true, found);
            if let Some(else_body) = else_body {
                statements(else_body, true, found);
            }
        }
        Expr::TryCatch {
            body, catch_body, ..
        } => {
            statements(body, true, found);
            statements(catch_body, true, found);
        }
        _ => {}
    }
}

/// The warning for a statement that is a copy-returning call, if it is one.
fn discarded(expr: &Spanned<Expr>) -> Option<DiscardedResult> {
    // `push(xs, 2)`, or `xs |> push(2)` where the pipe supplies `xs`.
    let (name, subject, more_args) = match &expr.node {
        Expr::Call { callee, args } => {
            let subject = args
                .first()
                .filter(|arg| !arg.spread && arg.name.is_none())
                .and_then(|arg| ident(&arg.value));
            (ident(callee)?, subject, args.len() > 1)
        }
        Expr::Pipe { left, right } => match &right.node {
            Expr::Call { callee, args } => (ident(callee)?, ident(left), !args.is_empty()),
            _ => return None,
        },
        _ => return None,
    };
    let (_, what) = RETURNS_A_COPY
        .iter()
        .find(|(candidate, _)| *candidate == name)?;
    let message = match subject {
        Some(subject) => {
            let rest = if more_args { ", ..." } else { "" };
            format!(
                "`{name}` returns {what} and does not change `{subject}`, so this result is thrown away. \
                 Write `{subject} = {name}({subject}{rest})` to keep it."
            )
        }
        None => format!(
            "`{name}` returns {what} and changes nothing in place, so this result is thrown away. \
             Assign it to a variable to keep it."
        ),
    };
    Some(DiscardedResult {
        message,
        span: expr.span,
    })
}

/// Each thrown-away result in `source` as `line N: message`, lines counted
/// from 1. Empty when the source does not lex or parse: the run or check
/// reports that error itself.
pub fn discarded_result_lines(source: &str) -> Vec<String> {
    let Ok(tokens) = bl_lexer::Lexer::new(source).tokenize() else {
        return Vec::new();
    };
    let Ok(parsed) = crate::Parser::new(tokens).parse() else {
        return Vec::new();
    };
    discarded_results(&parsed.program)
        .into_iter()
        .map(|warning| {
            // Spans count characters, not bytes.
            let line = 1 + source
                .chars()
                .take(warning.span.start)
                .filter(|character| *character == '\n')
                .count();
            format!("line {line}: {}", warning.message)
        })
        .collect()
}

fn ident(expr: &Spanned<Expr>) -> Option<&str> {
    match &expr.node {
        Expr::Ident(name) => Some(name),
        _ => None,
    }
}
