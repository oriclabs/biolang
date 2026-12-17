//! Packages an installer puts under `~/.biolang/bundled-packages` must be
//! importable, and must lose to a package the user installed.
//!
//! The install scripts put `bl` on the PATH and nothing beside it, so the
//! packages a release ships never reached a script install. They cannot go in
//! `~/.biolang/packages`: that is where `bl install` puts what the user chose,
//! and refreshing the shipped copies on upgrade would overwrite it. They get a
//! folder of their own, searched after the user's.
//!
//! One test, because it points the home directory somewhere else and the
//! environment is shared by every test in the process.

use bl_core::value::Value;
use std::fs;
use std::path::Path;

fn write_package(root: &Path, name: &str, label: &str) {
    let src = root.join(name).join("src");
    fs::create_dir_all(&src).expect("package source directory");
    fs::write(
        root.join(name).join("biolang.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.0.1\"\n\n[lib]\nentry = \"src/mod.bl\"\n"
        ),
    )
    .expect("manifest");
    fs::write(
        src.join("mod.bl"),
        format!("fn marker() {{\n    \"{label}\"\n}}\n"),
    )
    .expect("module");
}

fn marker_of(name: &str) -> Result<Value, String> {
    let source = format!("import \"{name}\" as pkg\nlet found = pkg.marker()\nfound\n");
    let tokens = bl_lexer::Lexer::new(&source)
        .tokenize()
        .map_err(|error| error.into_info().message)?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|error| error.into_info().message)?;
    if parsed.has_errors() {
        return Err(parsed.errors[0].message.clone());
    }
    bl_runtime::interpreter::Interpreter::new()
        .run(&parsed.program)
        .map_err(|error| error.into_info().message)
}

#[test]
fn installer_packages_are_importable_and_lose_to_installed_ones() {
    let home = tempfile::tempdir().expect("home");
    std::env::set_var("HOME", home.path());
    std::env::set_var("USERPROFILE", home.path());
    let bundled = home.path().join(".biolang").join("bundled-packages");
    let installed = home.path().join(".biolang").join("packages");

    write_package(&bundled, "home_probe_shipped", "SHIPPED");
    assert_eq!(
        marker_of("home_probe_shipped"),
        Ok(Value::Str("SHIPPED".into())),
        "a package the installer placed should resolve with no further step"
    );

    write_package(&bundled, "home_probe_both", "SHIPPED");
    write_package(&installed, "home_probe_both", "INSTALLED");
    assert_eq!(
        marker_of("home_probe_both"),
        Ok(Value::Str("INSTALLED".into())),
        "what the user installed must win over the shipped copy"
    );
}
