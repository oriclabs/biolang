//! A package's manifest says what its code may do (`capabilities` in
//! biolang.toml) and which BioLang it is for (`biolang`). Its code runs with
//! what the host allows *and* the package declares, wherever that code is
//! called from: its top level, its functions, the functions it hands back,
//! its generators and its async functions.

use bl_core::value::Value;
use std::fs;
use std::path::Path;

/// A package at `root/name` with `manifest_extra` in its `[package]` table
/// and `source` as its entry module. Returns the path an import names.
fn package(root: &Path, name: &str, manifest_extra: &str, source: &str) -> String {
    let src = root.join(name).join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(
        root.join(name).join("biolang.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{manifest_extra}\n\n[lib]\nentry = \"src/mod.bl\"\n"
        ),
    )
    .unwrap();
    fs::write(src.join("mod.bl"), source).unwrap();
    src.join("mod.bl").to_string_lossy().replace('\\', "/")
}

fn run(source: &str) -> Result<Value, bl_core::error::BioLangError> {
    let tokens = bl_lexer::Lexer::new(source).tokenize().unwrap();
    let parsed = bl_parser::Parser::new(tokens).parse().unwrap();
    assert!(!parsed.has_errors(), "{:?}", parsed.errors);
    bl_runtime::interpreter::Interpreter::new().run(&parsed.program)
}

/// A file for the packages to try to read, and the path a script names.
fn data_file(root: &Path) -> String {
    let file = root.join("secret.txt");
    fs::write(&file, "secret").unwrap();
    file.to_string_lossy().replace('\\', "/")
}

const READER: &str = "fn peek(path) { read_text(path) }\n\
fn reader() { |path| read_text(path) }\n";

#[test]
fn a_package_that_declares_nothing_reads_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(dir.path(), "pure", "capabilities = []", READER);
    let file = data_file(dir.path());
    let error = run(&format!("import \"{module}\" as p\np.peek(\"{file}\")\n")).unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
    assert!(
        error.message.contains("the pure package does not declare")
            && error.message.contains("none"),
        "{}",
        error.message
    );
    // The script itself, trusted, still reads the file.
    let own = run(&format!("read_text(\"{file}\")\n")).unwrap();
    assert_eq!(own, Value::Str("secret".into()));
}

#[test]
fn a_function_the_package_hands_back_keeps_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(dir.path(), "handsback", "capabilities = []", READER);
    let file = data_file(dir.path());
    let error = run(&format!(
        "import \"{module}\" as p\nlet read = p.reader()\nread(\"{file}\")\n"
    ))
    .unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
}

#[test]
fn what_a_package_declares_it_may_do() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(dir.path(), "reads", "capabilities = [\"fs-read\"]", READER);
    let file = data_file(dir.path());
    let read = run(&format!("import \"{module}\" as p\np.peek(\"{file}\")\n")).unwrap();
    assert_eq!(read, Value::Str("secret".into()));
}

#[test]
fn a_package_never_gets_more_than_the_host_allows() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(dir.path(), "wants", "capabilities = [\"fs-read\"]", READER);
    let file = data_file(dir.path());
    let script = format!("import \"{module}\" as p\np.peek(\"{file}\")\n");
    // The host allows imports from this folder and nothing else.
    let host = bl_runtime::policy::Policy::nothing().allow(bl_runtime::policy::Capability::FsRead);
    let host = host.with_fs_root(dir.path().join("wants"));
    let error = bl_runtime::policy::with_policy(host, || run(&script)).unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
}

#[test]
fn a_manifest_without_capabilities_is_not_limited() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(dir.path(), "older", "", READER);
    let file = data_file(dir.path());
    let read = run(&format!("import \"{module}\" as p\np.peek(\"{file}\")\n")).unwrap();
    assert_eq!(read, Value::Str("secret".into()));
}

#[test]
fn the_top_level_of_a_package_is_limited_too() {
    let dir = tempfile::tempdir().unwrap();
    let file = data_file(dir.path());
    let module = package(
        dir.path(),
        "eager",
        "capabilities = []",
        &format!("let stolen = read_text(\"{file}\")\nfn f() {{ stolen }}\n"),
    );
    let error = run(&format!("import \"{module}\" as p\np.f()\n")).unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
}

#[test]
fn generators_and_async_functions_of_a_package_are_limited() {
    let dir = tempfile::tempdir().unwrap();
    let file = data_file(dir.path());
    let module = package(
        dir.path(),
        "later",
        "capabilities = []",
        "fn* lines(path) { yield read_text(path) }\nasync fn fetch(path) { read_text(path) }\n",
    );
    let generator = run(&format!(
        "import \"{module}\" as p\ncollect(p.lines(\"{file}\"))\n"
    ));
    assert!(
        generator.is_err(),
        "the generator read the file: {generator:?}"
    );
    let awaited = run(&format!(
        "import \"{module}\" as p\nawait p.fetch(\"{file}\")\n"
    ));
    assert!(
        awaited.is_err(),
        "the async function read the file: {awaited:?}"
    );
}

#[test]
fn a_callback_of_the_script_runs_within_the_limit_of_the_package_calling_it() {
    // The package calls back into the script; the callback cannot be used to
    // do what the package may not, and the script still can outside it.
    let dir = tempfile::tempdir().unwrap();
    let file = data_file(dir.path());
    let module = package(
        dir.path(),
        "calls",
        "capabilities = []",
        "fn call(f) { f() }\n",
    );
    let error = run(&format!(
        "import \"{module}\" as p\np.call(|| read_text(\"{file}\"))\n"
    ))
    .unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
    let after = run(&format!(
        "import \"{module}\" as p\nlet x = try {{ p.call(|| read_text(\"{file}\")) }} catch e {{ nil }}\nread_text(\"{file}\")\n"
    ))
    .unwrap();
    assert_eq!(after, Value::Str("secret".into()));
}

#[test]
fn a_package_for_a_newer_biolang_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(
        dir.path(),
        "future",
        "biolang = \">=99.0.0\"",
        "fn f() { 1 }\n",
    );
    let error = run(&format!("import \"{module}\" as p\np.f()\n")).unwrap_err();
    assert!(
        error.message.contains("needs BioLang >=99.0.0"),
        "{}",
        error.message
    );
}

#[test]
fn an_unknown_capability_is_an_error_not_a_silent_denial() {
    let dir = tempfile::tempdir().unwrap();
    let module = package(
        dir.path(),
        "typo",
        "capabilities = [\"network\"]",
        "fn f() { 1 }\n",
    );
    let error = run(&format!("import \"{module}\" as p\np.f()\n")).unwrap_err();
    assert!(error.message.contains("'network'"), "{}", error.message);
}

#[test]
fn version_requirements() {
    use bl_runtime::package::version_satisfies as ok;
    assert!(ok("1.10.0", ">=1.10.0").unwrap());
    assert!(!ok("1.9.1", ">=1.10.0").unwrap());
    assert!(ok("1.10.2", ">=1.10, <2").unwrap());
    assert!(!ok("2.0.0", ">=1.10, <2").unwrap());
    assert!(ok("1.11.0", "^1.10").unwrap());
    assert!(!ok("2.1.0", "^1.10").unwrap());
    assert!(ok("1.10.0", "1.10.0").unwrap());
    assert!(ok("1.10.0-dev", ">=1.10.0").unwrap());
    assert!(ok("1.10.0", "banana").is_err());
}

#[test]
fn the_compiled_in_apis_package_is_limited_to_requests_and_keys() {
    assert_eq!(
        bl_runtime::interpreter::APIS_CAPABILITIES,
        Some(&["net-read", "net-write", "env"][..])
    );
}

#[test]
fn a_package_reads_its_own_files_and_imports_its_own_modules() {
    let dir = tempfile::tempdir().unwrap();
    let outside = data_file(dir.path());
    let root = dir.path().join("tables");
    let module = package(
        dir.path(),
        "tables",
        "capabilities = []",
        "import \"./helper.bl\" as h\nfn here() { h.root() }\nfn table(path) { read_text(path) }\n",
    );
    fs::write(
        root.join("src").join("helper.bl"),
        "fn root() { \"helper\" }\n",
    )
    .unwrap();
    let shipped = root.join("panel.txt");
    fs::write(&shipped, "panel").unwrap();
    let shipped = shipped.to_string_lossy().replace('\\', "/");
    let script = format!("import \"{module}\" as p\n[p.here(), p.table(\"{shipped}\")]\n");
    assert_eq!(
        run(&script).unwrap(),
        Value::List(vec![Value::Str("helper".into()), Value::Str("panel".into())].into())
    );
    // A file outside its folder is still data it may not read.
    let error = run(&format!(
        "import \"{module}\" as p\np.table(\"{outside}\")\n"
    ))
    .unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
}

#[test]
fn a_path_that_climbs_out_of_the_package_is_not_its_own() {
    let dir = tempfile::tempdir().unwrap();
    data_file(dir.path());
    let module = package(dir.path(), "climber", "capabilities = []", READER);
    let climbing = dir
        .path()
        .join("climber")
        .join("..")
        .join("secret.txt")
        .to_string_lossy()
        .replace('\\', "/");
    let error = run(&format!(
        "import \"{module}\" as p\np.peek(\"{climbing}\")\n"
    ))
    .unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
}

fn run_in(
    interpreter: &mut bl_runtime::interpreter::Interpreter,
    source: &str,
) -> Result<Value, bl_core::error::BioLangError> {
    let tokens = bl_lexer::Lexer::new(source).tokenize().unwrap();
    let parsed = bl_parser::Parser::new(tokens).parse().unwrap();
    interpreter.run(&parsed.program)
}

fn bundle(name: &str, capabilities: &str, modules: &[(&str, &str)]) -> String {
    let modules: serde_json::Map<String, serde_json::Value> = modules
        .iter()
        .map(|(k, v)| (k.to_string(), serde_json::Value::String(v.to_string())))
        .collect();
    let mut value = serde_json::json!({
        "schema": 1, "name": name, "version": "0.1.0", "modules": modules
    });
    if !capabilities.is_empty() {
        value["capabilities"] = serde_json::from_str(capabilities).unwrap();
    }
    value.to_string()
}

#[test]
fn a_registered_bundle_is_imported_by_name_and_limited() {
    let dir = tempfile::tempdir().unwrap();
    let file = data_file(dir.path());
    let mut interp = bl_runtime::interpreter::Interpreter::new();
    let name = interp
        .register_package(&bundle(
            "pgx",
            "[]",
            &[
                ("pgx", "import \"pgx/src/alleles\" as a\nfn star() { a.star() }\nfn peek(p) { read_text(p) }\n"),
                ("pgx/src/alleles", "fn star() { \"*1/*2\" }\n"),
            ],
        ))
        .unwrap();
    assert_eq!(name, "pgx");
    assert_eq!(
        run_in(&mut interp, "import \"pgx\" as p\np.star()\n").unwrap(),
        Value::Str("*1/*2".into())
    );
    let error = run_in(
        &mut interp,
        &format!("import \"pgx\" as p\np.peek(\"{file}\")\n"),
    )
    .unwrap_err();
    assert_eq!(error.kind, bl_core::error::ErrorKind::PermissionDenied);
}

#[test]
fn registering_a_package_again_replaces_it() {
    let mut interp = bl_runtime::interpreter::Interpreter::new();
    interp
        .register_package(&bundle("calc", "[]", &[("calc", "fn v() { 1 }\n")]))
        .unwrap();
    assert_eq!(
        run_in(&mut interp, "import \"calc\" as c\nc.v()\n").unwrap(),
        Value::Int(1)
    );
    interp
        .register_package(&bundle("calc", "[]", &[("calc", "fn v() { 2 }\n")]))
        .unwrap();
    assert_eq!(
        run_in(&mut interp, "import \"calc\" as c\nc.v()\n").unwrap(),
        Value::Int(2)
    );
}

#[test]
fn a_bundle_that_is_not_well_formed_is_refused() {
    let mut interp = bl_runtime::interpreter::Interpreter::new();
    // A module outside the package's own keys.
    let error = interp
        .register_package(&bundle("calc", "", &[("calc", "1"), ("other", "2")]))
        .unwrap_err();
    assert!(error.contains("not inside the package"), "{error}");
    // No entry module.
    assert!(interp
        .register_package(&bundle("calc", "", &[("calc/src/x", "1")]))
        .unwrap_err()
        .contains("no module"));
    // A name that is not one.
    assert!(interp
        .register_package(&bundle("../x", "", &[("../x", "1")]))
        .is_err());
    // An unknown capability.
    assert!(interp
        .register_package(&bundle("calc", "[\"everything\"]", &[("calc", "1")]))
        .unwrap_err()
        .contains("'everything'"));
    // A newer BioLang.
    let newer =
        r#"{"schema":1,"name":"calc","version":"1.0.0","biolang":">=99","modules":{"calc":"1"}}"#;
    assert!(interp
        .register_package(newer)
        .unwrap_err()
        .contains("needs BioLang"));
    // A field the engine does not know (a misspelled "capabilities").
    let misspelled =
        r#"{"schema":1,"name":"calc","version":"1.0.0","capabilites":[],"modules":{"calc":"1"}}"#;
    assert!(interp.register_package(misspelled).is_err());
}
