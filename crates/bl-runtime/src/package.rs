use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Package manifest (`biolang.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub package: PackageInfo,
    #[serde(default)]
    pub dependencies: HashMap<String, Dependency>,
    #[serde(default)]
    pub lib: Option<LibraryInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageInfo {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: Option<String>,
    /// The BioLang versions the package works with, such as ">=1.10.0".
    /// Checked when the package is installed and when it is imported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biolang: Option<String>,
    /// What the package's code may do, spelled as `--allow` spells it:
    /// `[]` for a package that only computes, `["net-read", "env"]` for one
    /// that calls web services with API keys. Its code runs with no more,
    /// whatever the importing script may do. A manifest without the field
    /// (packages made before 1.10) is not limited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryInfo {
    pub entry: String,
}

/// A dependency — either a version string or a table with path/git.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dependency {
    Version(String),
    Detailed(DetailedDep),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetailedDep {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub git: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
}

/// Global package directory.
pub fn packages_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".biolang")
        .join("packages")
}

/// Read a manifest from a directory.
pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("biolang.toml");
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    toml::from_str(&content).map_err(|e| format!("Invalid manifest {}: {e}", path.display()))
}

/// What a manifest's `[package]` says about where its code may run and what
/// it may do: an error when this BioLang is outside the versions it names or
/// it declares a capability that does not exist; the limit its code runs
/// under, or `None` when it declares none.
pub fn package_limit(
    info: &PackageInfo,
) -> Result<Option<std::sync::Arc<bl_core::value::PackageLimit>>, String> {
    if let Some(wanted) = &info.biolang {
        let ours = env!("CARGO_PKG_VERSION");
        if !version_satisfies(ours, wanted)? {
            return Err(format!(
                "the {} package {} needs BioLang {wanted}, and this is BioLang {ours}. Upgrade \
                 BioLang, or install a version of the package made for it.",
                info.name, info.version
            ));
        }
    }
    let Some(declared) = &info.capabilities else {
        return Ok(None);
    };
    for name in declared {
        if crate::policy::Capability::parse(name).is_none() {
            return Err(format!(
                "the {} package's biolang.toml declares the capability '{name}', which does not \
                 exist. Use: subprocess, env, net-read, net-write, fs-read, fs-write, plugin.",
                info.name
            ));
        }
    }
    Ok(Some(std::sync::Arc::new(bl_core::value::PackageLimit {
        package: info.name.clone(),
        capabilities: declared.clone(),
        root: None,
    })))
}

/// Whether `version` meets `requirement`: comparisons such as ">=1.10.0" or
/// ">=1.10, <2", joined by commas; a bare version means at least that one.
pub fn version_satisfies(version: &str, requirement: &str) -> Result<bool, String> {
    let have = version_numbers(version);
    for part in requirement
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let (op, rest) = ["^>=", ">=", "<=", "==", ">", "<", "=", "^"]
            .iter()
            .find_map(|op| part.strip_prefix(op).map(|rest| (*op, rest.trim())))
            .unwrap_or((">=", part));
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(format!(
                "'{requirement}' is not a version requirement such as \">=1.10.0\""
            ));
        }
        let want = version_numbers(rest);
        let ok = match op {
            ">=" | "^>=" => have >= want,
            ">" => have > want,
            "<=" => have <= want,
            "<" => have < want,
            "=" | "==" => have == want,
            // ^1.10: at least 1.10 and below 2.
            _ => have >= want && have.first() == want.first(),
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// "1.10.2" as three numbers; missing parts count as 0, and anything after a
/// '-' or '+' is left out.
fn version_numbers(version: &str) -> [u64; 3] {
    let core = version.split(['-', '+']).next().unwrap_or("");
    let mut parts = core
        .split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0));
    [
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    ]
}

/// Initialize a new package in the given directory.
pub fn init_package(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let manifest = Manifest {
        package: PackageInfo {
            name: name.to_string(),
            version: "0.1.0".to_string(),
            description: None,
            authors: Vec::new(),
            license: None,
            biolang: None,
            capabilities: None,
        },
        dependencies: HashMap::new(),
        lib: None,
    };

    let toml_str = toml::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;

    let path = dir.join("biolang.toml");
    // A manifest that is already there is someone's project: its name,
    // version and dependencies are not ours to replace with defaults.
    if path.exists() {
        return Err(format!(
            "{} already exists, so this folder is already a BioLang project. Nothing was changed.",
            path.display()
        ));
    }
    std::fs::write(&path, toml_str).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;

    // Create main.bl
    let main_path = dir.join("main.bl");
    if !main_path.exists() {
        std::fs::write(
            &main_path,
            "# BioLang project\nprintln(\"Hello from BioLang!\")\n",
        )
        .map_err(|e| format!("Cannot write main.bl: {e}"))?;
    }

    Ok(path)
}

/// A package name becomes a folder under the packages directory, and the
/// folder already there is removed first. A name from a manifest is whatever
/// its author wrote, so it must be a single plain folder name.
pub fn validate_package_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let plain = chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        && !name.contains("..")
        && name.len() <= 100;
    if plain {
        Ok(())
    } else {
        Err(format!(
            "'{name}' is not a valid package name: use letters, digits, '.', '_' and '-', starting with a letter or digit"
        ))
    }
}

/// A git source must be an address. Given a value that starts with `-`, git
/// reads it as an option, and some of git's own transports run a command.
pub fn validate_git_source(url: &str, branch: Option<&str>) -> Result<(), String> {
    let scp_like = url.starts_with("git@") && url.contains(':');
    if !(url.starts_with("https://") || url.starts_with("ssh://") || scp_like) {
        return Err(format!(
            "'{url}' is not an accepted git address: use https://, ssh:// or git@host:path"
        ));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "'{url}' is not an accepted git address: it contains spaces"
        ));
    }
    // The host comes straight after the scheme or the user name, and ssh
    // reads a host that begins with `-` as one of its own options.
    if url.contains("://-") || url.contains("@-") {
        return Err(format!(
            "'{url}' is not an accepted git address: a host cannot begin with '-'"
        ));
    }
    if let Some(branch) = branch {
        if branch.is_empty()
            || branch.starts_with('-')
            || branch.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(format!("'{branch}' is not a valid branch or tag name"));
        }
    }
    Ok(())
}

/// Install a dependency by path.
pub fn install_path_dep(name: &str, source_path: &Path) -> Result<PathBuf, String> {
    validate_package_name(name)?;
    let target = packages_dir().join(name);
    if target.exists() {
        std::fs::remove_dir_all(&target)
            .map_err(|e| format!("Cannot remove existing {}: {e}", target.display()))?;
    }

    copy_dir_recursive(source_path, &target).map_err(|e| format!("Cannot copy package: {e}"))?;

    Ok(target)
}

/// Install a dependency by git URL.
pub fn install_git_dep(name: &str, url: &str, branch: Option<&str>) -> Result<PathBuf, String> {
    validate_package_name(name)?;
    validate_git_source(url, branch)?;
    let target = packages_dir().join(name);
    let parent = target
        .parent()
        .ok_or_else(|| format!("Cannot resolve package directory for {name}"))?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    let staging = tempfile::Builder::new()
        .prefix(&format!(".{name}-install-"))
        .tempdir_in(parent)
        .map_err(|e| format!("Cannot create package staging directory: {e}"))?;
    let checkout = staging.path().join("checkout");

    let mut cmd = std::process::Command::new("git");
    cmd.arg("clone").arg("--depth").arg("1");
    if let Some(b) = branch {
        cmd.arg("--branch").arg(b);
    }
    // `--` ends the options, and the allow-list keeps git to transports
    // that only talk to a server.
    cmd.env("GIT_ALLOW_PROTOCOL", "https:ssh");
    cmd.arg("--").arg(url).arg(&checkout);

    let output = cmd.output().map_err(|e| format!("git clone failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git clone failed: {stderr}"));
    }

    let source = package_source_in_checkout(&checkout, name)?;
    let manifest = read_manifest(&source)?;
    if manifest.package.name != name {
        return Err(format!(
            "Package manifest names '{}' but it was installed as '{name}'",
            manifest.package.name
        ));
    }

    // Copy and validate before replacing an existing install. A network error,
    // an invalid repository, or a malformed package therefore leaves the
    // user's working version untouched.
    let prepared = staging.path().join("prepared");
    copy_dir_recursive(&source, &prepared)
        .map_err(|e| format!("Cannot prepare package '{name}': {e}"))?;
    resolve_library_entry(&prepared)?;

    let backup = staging.path().join("previous");
    let had_previous = target.exists();
    if had_previous {
        std::fs::rename(&target, &backup)
            .map_err(|e| format!("Cannot prepare to replace {}: {e}", target.display()))?;
    }
    if let Err(error) = std::fs::rename(&prepared, &target) {
        if had_previous {
            let _ = std::fs::rename(&backup, &target);
        }
        return Err(format!(
            "Cannot activate package at {}: {error}",
            target.display()
        ));
    }
    Ok(target)
}

/// Built-in package sources used by `bl install <name>` when `<name>` is not
/// a local path. Releases bundle these packages, but source or Cargo installs
/// can fetch them without requiring BIOLANG_PATH.
pub fn registry_git_url(name: &str) -> Option<&'static str> {
    match name {
        "statistics" | "rstats" => Some("https://github.com/oriclabs/biolang.git"),
        _ => None,
    }
}

fn package_source_in_checkout(checkout: &Path, name: &str) -> Result<PathBuf, String> {
    if checkout.join("biolang.toml").is_file() {
        return Ok(checkout.to_path_buf());
    }
    let monorepo_package = checkout.join("packages").join(name);
    if monorepo_package.join("biolang.toml").is_file() {
        return Ok(monorepo_package);
    }
    Err(format!(
        "Git repository does not contain biolang.toml at its root or packages/{name}/biolang.toml"
    ))
}

/// Resolve a package name to its install path.
pub fn resolve_package(name: &str) -> Option<PathBuf> {
    let path = packages_dir().join(name);
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

/// Resolve the explicit `[lib].entry` declared by a package manifest.
///
/// The canonical-path check prevents a package from using `..` or an absolute
/// path to make its public entrypoint escape the package directory.
pub fn resolve_library_entry(dir: &Path) -> Result<Option<PathBuf>, String> {
    if !dir.join("biolang.toml").is_file() {
        return Ok(None);
    }

    let manifest = read_manifest(dir)?;
    let Some(lib) = manifest.lib else {
        return Ok(None);
    };

    let package_root = dir
        .canonicalize()
        .map_err(|e| format!("Cannot resolve package directory {}: {e}", dir.display()))?;
    let entry = dir.join(&lib.entry).canonicalize().map_err(|e| {
        format!(
            "Cannot resolve library entry '{}' for package '{}': {e}",
            lib.entry, manifest.package.name
        )
    })?;

    if !entry.starts_with(&package_root) {
        return Err(format!(
            "Library entry '{}' for package '{}' escapes the package directory",
            lib.entry, manifest.package.name
        ));
    }
    if !entry.is_file() {
        return Err(format!(
            "Library entry '{}' for package '{}' is not a file",
            lib.entry, manifest.package.name
        ));
    }

    Ok(Some(entry))
}

/// List installed packages.
pub fn list_packages() -> Vec<(String, Option<Manifest>)> {
    let dir = packages_dir();
    if !dir.exists() {
        return Vec::new();
    }

    let mut packages = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                let manifest = read_manifest(&entry.path()).ok();
                packages.push((name, manifest));
            }
        }
    }
    packages.sort_by(|a, b| a.0.cmp(&b.0));
    packages
}

/// List files bundled under a package's `examples` directory.
pub fn list_examples(package_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let root = package_dir.join("examples");
    if !root.is_dir() {
        return Err(format!(
            "Package at {} does not contain an examples directory",
            package_dir.display()
        ));
    }
    let mut examples = Vec::new();
    collect_relative_files(&root, &root, &mut examples)
        .map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    examples.sort();
    if examples.is_empty() {
        return Err(format!("Package examples are empty at {}", root.display()));
    }
    Ok(examples)
}

/// Copy a package's complete example set to a new or empty working directory.
pub fn copy_examples(package_dir: &Path, destination: &Path) -> Result<PathBuf, String> {
    let source = package_dir.join("examples");
    list_examples(package_dir)?;
    if destination.exists() {
        if !destination.is_dir() {
            return Err(format!(
                "Example destination is not a directory: {}",
                destination.display()
            ));
        }
        let mut entries = std::fs::read_dir(destination)
            .map_err(|error| format!("Cannot read {}: {error}", destination.display()))?;
        if entries.next().is_some() {
            return Err(format!(
                "Example destination must be new or empty: {}",
                destination.display()
            ));
        }
    }
    copy_dir_recursive(&source, destination)
        .map_err(|error| format!("Cannot copy package examples: {error}"))?;
    destination
        .canonicalize()
        .or_else(|_| std::path::absolute(destination))
        .map_err(|error| format!("Cannot resolve {}: {error}", destination.display()))
}

fn collect_relative_files(
    root: &Path,
    directory: &Path,
    files: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            collect_relative_files(root, &entry.path(), files)?;
        } else {
            let path = entry.path();
            files.push(path.strip_prefix(root).unwrap_or(&path).to_path_buf());
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        if entry.file_name() == ".git" {
            continue;
        }
        let ty = entry.file_type()?;
        let dest_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dest_path)?;
        } else {
            std::fs::copy(entry.path(), &dest_path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        copy_dir_recursive, copy_examples, install_path_dep, list_examples,
        package_source_in_checkout, registry_git_url, validate_git_source, validate_package_name,
    };
    use std::path::PathBuf;

    #[test]
    fn lists_and_copies_nested_package_examples() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("demo");
        let examples = package.join("examples");
        std::fs::create_dir_all(examples.join("data")).unwrap();
        std::fs::write(examples.join("quickstart.bl"), "println(\"ok\")\n").unwrap();
        std::fs::write(examples.join("data").join("input.tsv"), "gene\tcount\n").unwrap();

        assert_eq!(
            list_examples(&package).unwrap(),
            vec![
                PathBuf::from("data").join("input.tsv"),
                PathBuf::from("quickstart.bl"),
            ]
        );

        let destination = temp.path().join("working-examples");
        copy_examples(&package, &destination).unwrap();
        assert!(destination.join("quickstart.bl").is_file());
        assert!(destination.join("data").join("input.tsv").is_file());
    }

    #[test]
    fn package_copy_excludes_git_metadata_at_any_depth() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        std::fs::create_dir_all(source.join(".git").join("objects")).unwrap();
        std::fs::create_dir_all(source.join("nested").join(".git")).unwrap();
        std::fs::write(source.join("biolang.toml"), "[package]\nname='demo'\n").unwrap();
        std::fs::write(source.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(
            source.join("nested").join(".git").join("HEAD"),
            "metadata\n",
        )
        .unwrap();

        copy_dir_recursive(&source, &destination).unwrap();

        assert!(destination.join("biolang.toml").is_file());
        assert!(!destination.join(".git").exists());
        assert!(!destination.join("nested").join(".git").exists());
    }

    #[test]
    fn refuses_to_merge_examples_into_a_nonempty_directory() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("demo");
        std::fs::create_dir_all(package.join("examples")).unwrap();
        std::fs::write(package.join("examples").join("quickstart.bl"), "").unwrap();
        let destination = temp.path().join("existing");
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::write(destination.join("keep.txt"), "keep").unwrap();

        let error = copy_examples(&package, &destination).unwrap_err();
        assert!(error.contains("new or empty"));
        assert_eq!(
            std::fs::read_to_string(destination.join("keep.txt")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn resolves_named_registry_and_monorepo_package_without_network() {
        assert_eq!(
            registry_git_url("statistics"),
            Some("https://github.com/oriclabs/biolang.git")
        );
        assert_eq!(
            registry_git_url("rstats"),
            Some("https://github.com/oriclabs/biolang.git")
        );
        assert_eq!(registry_git_url("unknown"), None);

        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("packages").join("statistics");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("biolang.toml"),
            "[package]\nname='statistics'\nversion='0.1.0'\n",
        )
        .unwrap();
        assert_eq!(
            package_source_in_checkout(temp.path(), "statistics").unwrap(),
            package
        );
    }

    #[test]
    fn a_package_name_cannot_leave_the_packages_folder() {
        for name in [
            "../../Documents",
            "..",
            "/etc",
            r"C:\Users",
            "a/b",
            r"a\b",
            "",
            ".hidden",
            "-rf",
        ] {
            assert!(
                validate_package_name(name).is_err(),
                "{name:?} was accepted"
            );
        }
        for name in ["statistics", "bio-utils", "my_pkg.v2"] {
            assert!(validate_package_name(name).is_ok(), "{name:?} was refused");
        }
    }

    #[test]
    fn installing_by_path_refuses_a_name_that_escapes() {
        let source = tempfile::tempdir().unwrap();
        let error = install_path_dep("../outside", source.path()).unwrap_err();
        assert!(error.contains("package name"), "{error}");
    }

    #[test]
    fn a_git_source_must_be_an_address_not_an_option_or_a_command() {
        for url in [
            "--upload-pack=touch /tmp/x",
            "-c core.sshCommand=x",
            "ext::sh -c id",
            "file:///etc",
            "http://example.com/repo.git",
            "",
        ] {
            assert!(
                validate_git_source(url, None).is_err(),
                "{url:?} was accepted"
            );
        }
        for url in [
            "https://github.com/oriclabs/biolang-statistics.git",
            "ssh://git@github.com/oriclabs/x.git",
            "git@github.com:oriclabs/x.git",
        ] {
            assert!(
                validate_git_source(url, None).is_ok(),
                "{url:?} was refused"
            );
        }
        assert!(validate_git_source("https://github.com/a/b.git", Some("--orphan")).is_err());
        assert!(validate_git_source("https://github.com/a/b.git", Some("v1.2")).is_ok());
    }

    #[test]
    fn a_git_host_cannot_be_an_option_and_a_branch_cannot_hide_control_characters() {
        for url in [
            "git@-oProxyCommand=id:repo",
            "ssh://-oProxyCommand=id/repo",
            "ssh://git@-oProxyCommand=id/repo",
            "https://-evil/repo.git",
        ] {
            assert!(
                validate_git_source(url, None).is_err(),
                "{url:?} was accepted"
            );
        }
        assert!(validate_git_source("https://github.com/a/b.git", Some("v1\u{7}")).is_err());
        assert!(validate_git_source("https://github.com/a/b.git", Some("v1\u{0}x")).is_err());
        assert!(validate_git_source("git@github.com:oriclabs/x.git", Some("release-1.7")).is_ok());
    }
}
