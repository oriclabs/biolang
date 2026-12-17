//! Compiles the packages a release ships beside `bl` into the embedded
//! engine, as fallback modules (see `Engine::start`). Each package with a
//! `[lib]` entry is registered under its name, and every `.bl` file under
//! its `src/` under `<name>/src/<path>`, which is how packages import their
//! own files.
//!
//! The packages are found at BIOLANG_PACKAGES_DIR; else in this crate's own
//! packages/ folder, which scripts/package-crates.mjs fills before the crate
//! is packed for crates.io (it is not in the repository); else at
//! ../../packages, the repository's. When none exists, the engine is built
//! without them and cargo says so.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=BIOLANG_PACKAGES_DIR");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = env::var_os("BIOLANG_PACKAGES_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(manifest.join("packages")).filter(|dir| dir.is_dir()))
        .unwrap_or_else(|| manifest.join("../../packages"));
    let mut modules: Vec<(String, PathBuf)> = Vec::new();
    if dir.is_dir() {
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut packages: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.is_dir())
            .collect();
        packages.sort();
        for package in packages {
            let Some(entry) = library_entry(&package) else {
                continue;
            };
            let name = package.file_name().unwrap().to_string_lossy().into_owned();
            modules.push((name.clone(), package.join(&entry)));
            let mut files = Vec::new();
            collect_bl(&package.join("src"), &mut files);
            files.sort();
            for file in files {
                let relative = file.strip_prefix(&package).unwrap();
                let key = relative.with_extension("");
                let key = key.to_string_lossy().replace('\\', "/");
                modules.push((format!("{name}/{key}"), file));
            }
        }
    } else {
        println!(
            "cargo:warning=no packages at {}: the embedded engine will not carry them (set BIOLANG_PACKAGES_DIR)",
            dir.display()
        );
    }

    let mut code = String::from("pub(crate) static BUNDLED_PACKAGES: &[(&str, &str)] = &[\n");
    for (key, file) in &modules {
        let path = file.canonicalize().unwrap();
        writeln!(
            code,
            "    ({key:?}, include_str!({:?})),",
            path.to_string_lossy()
        )
        .unwrap();
    }
    code.push_str("];\n");
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("bundled_packages.rs");
    fs::write(out, code).unwrap();
}

/// The `[lib] entry` of a package's biolang.toml, if it has one.
fn library_entry(package: &Path) -> Option<String> {
    let manifest = fs::read_to_string(package.join("biolang.toml")).ok()?;
    let mut in_lib = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_lib = line == "[lib]";
        } else if in_lib {
            if let Some(value) = line.strip_prefix("entry") {
                let value = value.trim_start().strip_prefix('=')?.trim();
                return Some(value.trim_matches('"').to_string());
            }
        }
    }
    None
}

fn collect_bl(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_bl(&path, files);
        } else if path.extension().is_some_and(|e| e == "bl") {
            files.push(path);
        }
    }
}
