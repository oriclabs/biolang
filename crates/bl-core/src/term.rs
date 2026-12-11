//! When BioLang's own messages may use colour and live progress lines.
//!
//! Colour marks what `bl` says about a run: errors, warnings, pass and fail,
//! timings. It is never applied to what a script prints, which is data. It is
//! on only for a person at a terminal: escape codes in a log file, a CI
//! transcript or another program's input are noise. `--color always|never`
//! overrides the guess, and so do the `NO_COLOR` and `FORCE_COLOR`
//! conventions.

use std::io::IsTerminal;
use std::sync::atomic::{AtomicU8, Ordering};

/// What the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorChoice {
    /// Colour on a terminal, unless `NO_COLOR` is set or `FORCE_COLOR` is.
    Auto,
    Always,
    Never,
}

static CHOICE: AtomicU8 = AtomicU8::new(0);

/// Set once by the command line, before anything prints.
pub fn set_color_choice(choice: ColorChoice) {
    let value = match choice {
        ColorChoice::Auto => 0,
        ColorChoice::Always => 1,
        ColorChoice::Never => 2,
    };
    CHOICE.store(value, Ordering::Relaxed);
}

pub fn color_choice() -> ColorChoice {
    match CHOICE.load(Ordering::Relaxed) {
        1 => ColorChoice::Always,
        2 => ColorChoice::Never,
        _ => ColorChoice::Auto,
    }
}

/// The decision itself, with every input given, so it can be tested.
pub fn decide(choice: ColorChoice, is_terminal: bool, no_color: bool, force_color: bool) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto if force_color => true,
        ColorChoice::Auto => is_terminal && !no_color,
    }
}

fn env_set(name: &str) -> bool {
    counts_as_set(std::env::var_os(name))
}

/// Whether an environment variable's value turns its convention on. As
/// no-color.org specifies for `NO_COLOR`, any value but an empty one does.
fn counts_as_set(value: Option<std::ffi::OsString>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

fn color_for(is_terminal: bool) -> bool {
    decide(
        color_choice(),
        is_terminal,
        env_set("NO_COLOR"),
        env_set("FORCE_COLOR"),
    )
}

/// May messages on stderr be coloured?
pub fn stderr_color() -> bool {
    color_for(std::io::stderr().is_terminal())
}

/// May messages on stdout be coloured?
pub fn stdout_color() -> bool {
    color_for(std::io::stdout().is_terminal())
}

/// May a progress line be redrawn in place on stderr? Only a terminal can
/// show it; anywhere else every redraw becomes another line of noise.
pub fn live_progress() -> bool {
    std::io::stderr().is_terminal()
}

/// `text` wrapped in an SGR code when `on`.
pub fn paint(on: bool, code: &str, text: &str) -> String {
    if on {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// `text` without its SGR escape sequences (`ESC [ ... m`).
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A formatted error for stderr: the `Kind:` label of each error in bold red
/// and the caret under the source in red, when stderr may be coloured.
pub fn style_error(text: &str) -> String {
    if !stderr_color() {
        return text.to_string();
    }
    style_error_lines(text)
}

fn style_error_lines(text: &str) -> String {
    text.lines()
        .map(|line| {
            let is_caret = line.starts_with("  | ") && line[4..].trim_start() == "^";
            if is_caret {
                let indent = &line[4..line.len() - 1];
                return format!("  | {indent}{}", paint(true, RED, "^"));
            }
            // "NameError: ..." / "Error: ..." at the start of a line.
            if let Some((kind, rest)) = line.split_once(": ") {
                let looks_like_kind = !kind.is_empty()
                    && !kind.starts_with(' ')
                    && kind.chars().all(|c| c.is_ascii_alphanumeric())
                    && kind.ends_with("Error");
                if looks_like_kind {
                    return format!("{}: {rest}", paint(true, "1;31", kind));
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A table as `Value`'s Display draws it, lightly styled for stdout: the
/// header bold; the size line, type row, rules, column bars and "more rows"
/// note dim; missing values grey. The text itself is unchanged, so with the
/// codes removed it is exactly what a pipe receives.
pub fn style_table(text: &str) -> String {
    if !stdout_color() {
        return text.to_string();
    }
    style_table_lines(text)
}

fn style_table_lines(text: &str) -> String {
    let missing = |cell: &str| matches!(cell.trim(), "nil" | "NA" | "NaN");
    let mut out = Vec::new();
    // 0: size line, 1: header, 2: types, 3: rule, then data.
    for (index, line) in text.lines().enumerate() {
        let styled = match index {
            0 if line.starts_with("Table:") => paint(true, DIM, line),
            1 => paint(true, BOLD, line),
            2 | 3 => paint(true, DIM, line),
            _ if line.starts_with(" # ") => paint(true, DIM, line),
            _ => line
                .split(" | ")
                .map(|cell| {
                    if missing(cell) {
                        let start = cell.len() - cell.trim_start().len();
                        let end = cell.trim_end().len();
                        format!(
                            "{}{}{}",
                            &cell[..start],
                            paint(true, GREY, &cell[start..end]),
                            &cell[end..]
                        )
                    } else {
                        cell.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(&paint(true, DIM, " | ")),
        };
        out.push(styled);
    }
    let mut joined = out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

/// Coloured for stderr, if stderr may be.
pub fn err(code: &str, text: &str) -> String {
    paint(stderr_color(), code, text)
}

/// Coloured for stdout, if stdout may be.
pub fn out(code: &str, text: &str) -> String {
    paint(stdout_color(), code, text)
}

pub const DIM: &str = "2";
pub const BOLD: &str = "1";
pub const RED: &str = "31";
pub const GREEN: &str = "32";
pub const YELLOW: &str = "33";
pub const CYAN: &str = "36";
pub const GREY: &str = "90";

/// `Warning:` in yellow, for the runtime's own warnings on stderr.
pub fn warning_label() -> String {
    err(YELLOW, "Warning:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_colours_only_a_terminal_without_no_color() {
        assert!(decide(ColorChoice::Auto, true, false, false));
        assert!(!decide(ColorChoice::Auto, false, false, false));
        assert!(!decide(ColorChoice::Auto, true, true, false));
    }

    #[test]
    fn no_color_counts_with_any_value_but_an_empty_one() {
        assert!(counts_as_set(Some("1".into())));
        assert!(counts_as_set(Some("false".into())));
        assert!(!counts_as_set(Some("".into())));
        assert!(!counts_as_set(None));
    }

    #[test]
    fn force_color_wins_over_a_pipe_and_the_flag_wins_over_both() {
        assert!(decide(ColorChoice::Auto, false, false, true));
        assert!(!decide(ColorChoice::Never, true, false, true));
        assert!(decide(ColorChoice::Always, false, true, false));
    }

    #[test]
    fn paint_leaves_text_alone_when_off() {
        assert_eq!(paint(false, RED, "x"), "x");
        assert_eq!(paint(true, RED, "x"), "\x1b[31mx\x1b[0m");
    }

    #[test]
    fn an_error_gets_a_red_kind_and_caret_and_nothing_else_changes() {
        let text = "NameError: undefined variable 'x'\n  at line 1, column 9\n  | println(x)\n  |         ^";
        let styled = style_error_lines(text);
        assert!(
            styled.starts_with("\x1b[1;31mNameError\x1b[0m: undefined"),
            "{styled:?}"
        );
        assert!(
            styled.ends_with("  |         \x1b[31m^\x1b[0m"),
            "{styled:?}"
        );
        assert_eq!(strip_ansi(&styled), text);
    }

    #[test]
    fn a_printed_table_gets_a_bold_header_and_quiet_scaffolding() {
        let text = "Table: 2 rows x 2 cols\n gene | score\n <str> | <float>\n------+------\n TP53 | 1.5\n BRCA1 | nil\n # 3 more rows";
        let styled = style_table_lines(text);
        let lines: Vec<&str> = styled.lines().collect();
        assert!(lines[0].starts_with("\x1b[2m"), "{styled:?}");
        assert!(lines[1].starts_with("\x1b[1m"), "{styled:?}");
        assert!(lines[2].starts_with("\x1b[2m"), "{styled:?}");
        assert!(lines[5].contains("\x1b[90mnil\x1b[0m"), "{styled:?}");
        assert!(!lines[4].contains("\x1b[90m"), "{styled:?}");
        assert!(lines[6].starts_with("\x1b[2m"), "{styled:?}");
        assert_eq!(strip_ansi(&styled), text);
    }

    #[test]
    fn strip_ansi_removes_only_escape_sequences() {
        assert_eq!(
            strip_ansi("\x1b[1;4mTitle\x1b[0m and `x` [y]"),
            "Title and `x` [y]"
        );
    }
}
