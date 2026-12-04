//! `bl-lsp` speaks a protocol on stdin, so a person who runs it by hand to
//! see what it is gets silence. The two flags everyone tries should answer.

use std::process::{Command, Stdio};

fn run(flag: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_bl-lsp"))
        .arg(flag)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn version_flag_prints_the_version() {
    assert!(run("--version").contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_flag_says_what_the_program_is_for() {
    let help = run("--help");
    assert!(help.contains("language server"), "{help}");
    assert!(help.contains("stdin"), "{help}");
}
