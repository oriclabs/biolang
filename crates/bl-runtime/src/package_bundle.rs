//! A package handed to the engine whole, for hosts without a packages folder:
//! the browser, phones, and any app that ships its packages inside itself.
//!
//! ```json
//! {
//!   "schema": 1,
//!   "name": "pgx",
//!   "version": "0.3.0",
//!   "biolang": ">=1.10.0",
//!   "capabilities": [],
//!   "modules": { "pgx": "<src/mod.bl>", "pgx/src/alleles": "<src/alleles.bl>" }
//! }
//! ```
//!
//! The same fields as a package's biolang.toml, and its modules by import
//! key. A registered package is imported as one on disk would be
//! (`import "pgx"`), and its code runs within the capabilities it declares.
//! The host decides which bundles it trusts, as it decides which scripts to
//! run; a bundle from the registry is the package the registry signed.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A package bundle as JSON gives it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageBundle {
    pub schema: u32,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub biolang: Option<String>,
    /// As in biolang.toml; absent means not limited, as there.
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
    /// Import key to source. The package's entry is the key that is its name.
    pub modules: BTreeMap<String, String>,
    /// Left to the host: what the registry says about the bundle (its
    /// signature, its title). The engine does not read these.
    #[serde(default)]
    pub registry: Option<serde_json::Value>,
}

/// Read and check a bundle: its JSON, its name and module keys, the BioLang
/// it is for, and the capabilities it declares. Returns the bundle and the
/// limit its code runs under.
pub fn read_bundle(
    json: &str,
) -> Result<(PackageBundle, Option<Arc<bl_core::value::PackageLimit>>), String> {
    let bundle: PackageBundle =
        serde_json::from_str(json).map_err(|error| format!("not a package bundle: {error}"))?;
    if bundle.schema != 1 {
        return Err(format!(
            "package bundle schema {} is newer than this BioLang reads (1); upgrade BioLang",
            bundle.schema
        ));
    }
    let name = &bundle.name;
    let valid_name = !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if !valid_name {
        return Err(format!(
            "'{name}' is not a package name: lowercase letters, digits, '_' and '-', \
             starting with a letter"
        ));
    }
    if !bundle.modules.contains_key(name) {
        return Err(format!(
            "the {name} bundle has no module \"{name}\", the package's entry"
        ));
    }
    if let Some(key) = bundle.modules.keys().find(|key| {
        !(*key == name
            || key
                .strip_prefix(name.as_str())
                .is_some_and(|rest| rest.starts_with('/')))
            || key.contains("..")
            || key.contains('\\')
    }) {
        return Err(format!(
            "the {name} bundle's module \"{key}\" is not inside the package: every key is \
             \"{name}\" or starts with \"{name}/\""
        ));
    }
    if let Some(wanted) = &bundle.biolang {
        let ours = env!("CARGO_PKG_VERSION");
        if !version_satisfies(ours, wanted)? {
            return Err(format!(
                "the {name} package {} needs BioLang {wanted}, and this is BioLang {ours}",
                bundle.version
            ));
        }
    }
    let limit = match &bundle.capabilities {
        None => None,
        Some(declared) => {
            if let Some(unknown) = declared
                .iter()
                .find(|c| crate::policy::Capability::parse(c).is_none())
            {
                return Err(format!(
                    "the {name} bundle declares the capability '{unknown}', which does not \
                     exist. Use: subprocess, env, net-read, net-write, fs-read, fs-write, plugin."
                ));
            }
            Some(Arc::new(bl_core::value::PackageLimit {
                package: name.clone(),
                capabilities: declared.clone(),
                root: None,
            }))
        }
    };
    Ok((bundle, limit))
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
