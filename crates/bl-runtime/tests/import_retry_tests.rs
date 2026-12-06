//! A module that failed to load must be loadable again once it is fixed.
//! A session (the REPL, the Workbench) outlives the mistake.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn program(source: &str) -> bl_core::ast::Program {
    let tokens = Lexer::new(source).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(!parsed.has_errors(), "{:?}", parsed.errors);
    parsed.program
}

/// A module file in a folder that is removed when the test ends.
fn module_path(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    (dir, path)
}

fn import_and_call(
    interpreter: &mut Interpreter,
    path: &std::path::Path,
) -> bl_core::error::Result<Value> {
    let path = path
        .to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/");
    interpreter.run(&program(&format!("import \"{path}\" as m\nm.answer()\n")))
}

#[test]
fn a_module_with_a_syntax_error_can_be_imported_again_once_fixed() {
    let (_dir, path) = module_path("syntax.bl");
    let mut interpreter = Interpreter::new();

    std::fs::write(&path, "fn answer( {").unwrap();
    let first = import_and_call(&mut interpreter, &path).unwrap_err();
    assert!(!first.message.contains("circular"), "{}", first.message);

    std::fs::write(&path, "fn answer() { 42 }").unwrap();
    let second = import_and_call(&mut interpreter, &path);
    assert_eq!(second.unwrap(), Value::Int(42));
}

#[test]
fn a_module_that_could_not_be_lexed_can_be_imported_again_once_fixed() {
    let (_dir, path) = module_path("lex.bl");
    let mut interpreter = Interpreter::new();

    std::fs::write(&path, "fn answer() { \"unterminated }").unwrap();
    assert!(import_and_call(&mut interpreter, &path).is_err());

    std::fs::write(&path, "fn answer() { 42 }").unwrap();
    assert_eq!(
        import_and_call(&mut interpreter, &path).unwrap(),
        Value::Int(42)
    );
}

#[test]
fn a_module_that_failed_while_running_can_be_imported_again_once_fixed() {
    let (_dir, path) = module_path("runtime.bl");
    let mut interpreter = Interpreter::new();

    std::fs::write(&path, "let broken = no_such_name\nfn answer() { 1 }").unwrap();
    assert!(import_and_call(&mut interpreter, &path).is_err());

    std::fs::write(&path, "fn answer() { 42 }").unwrap();
    assert_eq!(
        import_and_call(&mut interpreter, &path).unwrap(),
        Value::Int(42)
    );
}
