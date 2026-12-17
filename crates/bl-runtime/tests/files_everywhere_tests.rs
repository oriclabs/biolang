//! The calls in fixtures/files/steps.txt, which the JavaScript package runs too
//! (npm/tests/files-everywhere.integration.test.mjs). Here their answers come
//! from the native build.
#![cfg(feature = "native")]

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;
use std::path::Path;

fn run(interpreter: &mut Interpreter, code: &str) -> Result<Value, String> {
    let tokens = Lexer::new(code).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    interpreter
        .run(&program.program)
        .map_err(|e| e.into_info().message)
}

#[test]
fn files_are_read_and_written_as_in_the_javascript_package() {
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = crate_folder.join("tests/fixtures/files");
    let repository = crate_folder.join("../..");
    let folder = tempfile::tempdir().unwrap();
    let files = std::fs::read_to_string(fixtures.join("files.txt")).unwrap();
    for (name, from) in files.lines().filter_map(|line| line.split_once(' ')) {
        std::fs::copy(repository.join(from), folder.path().join(name)).unwrap();
    }

    let steps = std::fs::read_to_string(fixtures.join("steps.txt")).unwrap();
    // The only test in this program, so no other sees the change.
    std::env::set_current_dir(folder.path()).unwrap();
    let mut interpreter = Interpreter::new();
    let mut found = String::new();
    for line in steps.lines().filter(|line| !line.starts_with("= ")) {
        found += line;
        found.push('\n');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with("let ") {
            run(&mut interpreter, line).unwrap_or_else(|error| panic!("{line}: {error}"));
            continue;
        }
        let answer = match run(&mut interpreter, &format!("str({line})")) {
            Ok(value) => value.to_string(),
            Err(error) => format!("error: {error}"),
        };
        let answer = answer.replace('\\', "\\\\").replace('\n', "\\n");
        found += &format!("= {answer}\n");
    }
    std::env::set_current_dir(crate_folder).unwrap();

    if std::env::var_os("UPDATE_FILES_EVERYWHERE").is_some() {
        std::fs::write(fixtures.join("steps.txt"), found).unwrap();
    } else {
        assert_eq!(found, steps);
    }
}
