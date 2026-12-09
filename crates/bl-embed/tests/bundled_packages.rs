//! An embedded engine carries the packages a release ships beside `bl`, so
//! `import "statistics"` works in Python, R, .NET, Go, Dart and phone apps,
//! where there is no `packages/` folder. A package on disk still wins.
//!
//! One test, because it changes the process's working directory: to a
//! folder with no `packages/` above it, so the repository's own copies are
//! out of reach.

use std::fs;
use std::path::{Path, PathBuf};

use bl_embed::{eval_source, Engine};

fn library_packages(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(root)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let manifest = fs::read_to_string(path.join("biolang.toml")).ok()?;
            manifest
                .contains("[lib]")
                .then(|| path.file_name()?.to_str().map(str::to_string))
                .flatten()
        })
        .collect();
    names.sort();
    names
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bl-embed-packages-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("work")).unwrap();
    dir
}

#[test]
fn bundled_packages_import_and_a_package_on_disk_wins() {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    let names = library_packages(&packages);
    assert!(names.len() > 30, "found only {names:?}");

    let scratch = scratch_dir();
    std::env::set_current_dir(scratch.join("work")).unwrap();
    std::env::remove_var("BIOLANG_PATH");

    let engine = Engine::start().unwrap();
    let mut failed = Vec::new();
    for name in &names {
        let source = format!("import \"{name}\" as m\n1");
        if let Err(error) = engine.run(move |i| eval_source(i, &source)).unwrap() {
            failed.push(format!("{name}: {}: {}", error.kind, error.message));
        }
    }
    assert!(
        failed.is_empty(),
        "packages that did not import:\n{}",
        failed.join("\n")
    );

    // A function that goes through the package's own files
    // (statistics/src/correction) runs too.
    let adjusted = engine
        .run(|i| {
            eval_source(
                i,
                "import \"statistics\" as stat\nstat.bonferroni([0.01, 0.02])",
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(adjusted.to_string(), "[0.02, 0.04]");

    // A package of the same name on disk is the one the user chose.
    let mine = scratch.join("work/packages/statistics");
    fs::create_dir_all(mine.join("src")).unwrap();
    fs::write(
        mine.join("biolang.toml"),
        "[package]\nname = \"statistics\"\nversion = \"0.0.1\"\n\n[lib]\nentry = \"src/mod.bl\"\n",
    )
    .unwrap();
    fs::write(mine.join("src/mod.bl"), "fn which() { \"disk\" }\n").unwrap();
    let fresh = Engine::start().unwrap();
    let which = fresh
        .run(|i| eval_source(i, "import \"statistics\" as s\ns.which()"))
        .unwrap()
        .unwrap();
    assert_eq!(which.to_string(), "disk");

    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = fs::remove_dir_all(&scratch);
}
