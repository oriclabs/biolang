use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_REPO_OWNER: &str = "oriclabs";
const GITHUB_REPO_NAME: &str = "biolang";
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60); // 24 hours
/// Answers the daily check with the latest release, and counts it: one more
/// for this version, OS, processor and CI flag on today's date, nothing else.
/// See https://biolang.dev/privacy.html#bl.
const UPDATE_CHECK_URL: &str = "https://biolang.dev/api/bl/latest";

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(serde::Serialize, Deserialize, Default)]
struct UpdateCache {
    last_check: u64,
    latest_version: String,
    download_url: String,
    release_url: String,
}

fn config_dir() -> Option<PathBuf> {
    dirs_path().inspect(|d| {
        let _ = fs::create_dir_all(d);
    })
}

fn dirs_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var("USERPROFILE")
            .ok()
            .map(|h| PathBuf::from(h).join(".biolang"))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".biolang"))
    }
}

fn cache_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("update-check.json"))
}

fn read_cache() -> Option<UpdateCache> {
    let path = cache_path()?;
    let data = fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

fn write_cache(cache: &UpdateCache) {
    if let Some(path) = cache_path() {
        if let Ok(data) = serde_json::to_string_pretty(cache) {
            let _ = fs::write(path, data);
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn is_update_disabled() -> bool {
    std::env::var("BIOLANG_NO_UPDATE_CHECK")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Whether an environment flag is on: set to anything but an empty string,
/// "0" or "false". DO_NOT_TRACK (consoledonottrack.com) and the CI variables
/// below are read this way.
fn flag_is_set(value: Option<&str>) -> bool {
    match value.map(str::trim) {
        None | Some("") | Some("0") => false,
        Some(v) => !v.eq_ignore_ascii_case("false"),
    }
}

/// Whether a CI service is running bl, so those runs can be told apart from
/// people's machines in the counts.
fn running_on_ci() -> bool {
    [
        "CI",
        "GITHUB_ACTIONS",
        "GITLAB_CI",
        "TF_BUILD",
        "BUILDKITE",
        "JENKINS_URL",
    ]
    .iter()
    .any(|name| flag_is_set(std::env::var(name).ok().as_deref()))
}

/// The address of the daily check. It carries only what the counts are
/// made of; the version, OS and processor come from the build itself.
fn update_check_url(ci: bool) -> String {
    format!(
        "{UPDATE_CHECK_URL}?v={CURRENT_VERSION}&os={}&arch={}&ci={}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        u8::from(ci)
    )
}

fn parse_semver(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.strip_prefix('v').unwrap_or(s);
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ))
}

fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

fn platform_asset_name() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "biolang-linux-x86_64.tar.gz"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "biolang-linux-aarch64.tar.gz"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "biolang-macos-x86_64.tar.gz"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "biolang-macos-aarch64.tar.gz"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "biolang-windows-x86_64.zip"
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    {
        ""
    }
}

/// The file in every release that lists each archive's SHA-256.
const CHECKSUMS_ASSET: &str = "checksums.sha256";

/// The release key's signature of [`CHECKSUMS_ASSET`]: `{"keyId", "tag",
/// "ed25519"}` (scripts/release/sign-checksums.mjs). With it, a release whose
/// archives were replaced together with their checksums is refused, as only
/// the key in the release workflow's secret can sign. What is signed is
/// [`signed_message`], which names the tag, so an older release's files and
/// signature cannot be passed off as a newer release.
const SIGNATURE_ASSET: &str = "checksums.sha256.sig";

/// The keys built into bl that may sign a release's checksums.
fn release_keys() -> Vec<bl_runtime::registry_signature::TrustedKey> {
    bl_runtime::registry_signature::parse_keys(include_str!("release-keys.txt"))
}

/// A release's [`SIGNATURE_ASSET`].
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseSignature {
    key_id: String,
    tag: String,
    ed25519: String,
}

/// The bytes the release key signs: `biolang-release <tag>`, a newline, then
/// checksums.sha256 as published.
fn signed_message(tag: &str, checksums: &[u8]) -> Vec<u8> {
    let mut message = format!("biolang-release {tag}\n").into_bytes();
    message.extend_from_slice(checksums);
    message
}

/// Check `checksums` against `signature`, the [`SIGNATURE_ASSET`] of the
/// release tagged `tag`, before anything in it is trusted.
fn verify_checksums_signature(
    checksums: &[u8],
    signature: &[u8],
    tag: &str,
    keys: &[bl_runtime::registry_signature::TrustedKey],
) -> Result<(), String> {
    let signature: ReleaseSignature = serde_json::from_slice(signature)
        .map_err(|_| format!("{SIGNATURE_ASSET} is not a signature this bl can read"))?;
    if signature.tag != tag {
        return Err(format!(
            "{SIGNATURE_ASSET} was made for release {}, not {tag}: these are another \
             release's files",
            signature.tag
        ));
    }
    let Some(key) = keys.iter().find(|key| key.id == signature.key_id) else {
        return Err(format!(
            "{CHECKSUMS_ASSET} is signed with key {}, which this bl does not know: \
             either the release was signed with a newer key (install it manually), \
             or the signature is not BioLang's",
            signature.key_id
        ));
    };
    let message = signed_message(tag, checksums);
    if bl_runtime::registry_signature::ed25519_verifies(key, &message, &signature.ed25519) {
        Ok(())
    } else {
        Err(format!(
            "the signature of {CHECKSUMS_ASSET} does not match it: the file was changed \
             after the release was signed"
        ))
    }
}

/// The digest `checksums` records for `asset`, in lower case.
///
/// The file is `sha256sum` output: a digest, whitespace, then the file name,
/// which binary mode prefixes with `*`.
fn recorded_checksum(checksums: &str, asset: &str) -> Option<String> {
    checksums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let digest = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        let well_formed = digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit());
        (name == asset && well_formed).then(|| digest.to_ascii_lowercase())
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Check a downloaded archive against the release's checksum file, whose
/// signature [`verify_checksums_signature`] has checked first.
fn verify_download(body: &[u8], checksums: &str, asset: &str) -> Result<(), String> {
    let expected = recorded_checksum(checksums, asset)
        .ok_or_else(|| format!("{CHECKSUMS_ASSET} has no entry for '{asset}'"))?;
    let actual = sha256_hex(body);
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "checksum mismatch for '{asset}': expected {expected}, downloaded {actual}"
        ))
    }
}

/// Where an archive member may be written under `root`, or `None` when its
/// name would land outside it (an absolute path, or one that climbs with `..`).
#[cfg(any(windows, test))]
fn member_path(root: &std::path::Path, member: &str) -> Option<PathBuf> {
    use std::path::Component;
    let member = std::path::Path::new(member);
    let mut path = root.to_path_buf();
    let mut depth = 0usize;
    for component in member.components() {
        match component {
            Component::Normal(part) => {
                path.push(part);
                depth += 1;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    (depth > 0).then_some(path)
}

/// What `refresh_companions` did.
#[derive(Debug, Default)]
struct CompanionReport {
    /// Names brought up to date, in the order they were handled.
    updated: Vec<String>,
    /// Things that could not be replaced. The upgrade of `bl` itself stands.
    warnings: Vec<String>,
}

/// The programs a release ships beside `bl`.
const COMPANION_PROGRAMS: [&str; 2] = ["bl-lsp", "bl-convert"];

/// Bring the rest of an installation up to the release `bl` was just upgraded
/// to: the companion programs and the bundled `packages` folder.
///
/// Only what is already installed is replaced. Someone who installed `bl`
/// alone does not get programs they never asked for, and a `packages` folder
/// is not created where there was none. Files in `packages` that the release
/// does not ship are left alone.
fn refresh_companions(release: &std::path::Path, install: &std::path::Path) -> CompanionReport {
    let mut report = CompanionReport::default();
    for program in COMPANION_PROGRAMS {
        let name = format!("{program}{}", std::env::consts::EXE_SUFFIX);
        let source = release.join(&name);
        let target = install.join(&name);
        if !source.is_file() || !target.is_file() {
            continue;
        }
        match replace_file(&source, &target) {
            Ok(()) => report.updated.push(name),
            Err(error) => report
                .warnings
                .push(format!("{name} was not updated: {error}")),
        }
    }
    let source = release.join("packages");
    let target = install.join("packages");
    if source.is_dir() && target.is_dir() {
        match copy_tree(&source, &target) {
            Ok(()) => report.updated.push("packages".to_string()),
            Err(error) => report
                .warnings
                .push(format!("packages were not updated: {error}")),
        }
    }
    report
}

/// Replace `bundled`, the folder under `~/.biolang` that holds the packages a
/// release ships, with the ones in `release`. Returns whether there were any.
///
/// The folder belongs to the installer and is replaced whole, so a package
/// dropped from a release does not linger. The new copy is completed beside it
/// before the old one is removed; a failed copy leaves the old one in place.
fn refresh_bundled_packages(
    release: &std::path::Path,
    bundled: &std::path::Path,
) -> Result<bool, String> {
    let source = release.join("packages");
    if !source.is_dir() {
        return Ok(false);
    }
    let mut staging = bundled.as_os_str().to_owned();
    staging.push(".new");
    let staging = PathBuf::from(staging);
    let _ = fs::remove_dir_all(&staging);
    if let Err(error) = copy_tree(&source, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    if bundled.exists() {
        fs::remove_dir_all(bundled).map_err(|e| e.to_string())?;
    }
    fs::rename(&staging, bundled).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Put `source` where `target` is. The old file is moved aside first, because
/// Windows will not overwrite a program that is running, and is put back if
/// the copy fails.
fn replace_file(source: &std::path::Path, target: &std::path::Path) -> Result<(), String> {
    let mut aside = target.as_os_str().to_owned();
    aside.push(".old");
    let aside = PathBuf::from(aside);
    let _ = fs::remove_file(&aside);
    fs::rename(target, &aside).map_err(|e| e.to_string())?;
    if let Err(error) = fs::copy(source, target) {
        let _ = fs::rename(&aside, target);
        return Err(error.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(target, fs::Permissions::from_mode(0o755));
    }
    // A program still running cannot be deleted on Windows; the stale copy is
    // then removed by the next upgrade.
    let _ = fs::remove_file(&aside);
    Ok(())
}

/// Copy every file under `source` to the same place under `target`,
/// overwriting what is there and leaving everything else.
fn copy_tree(source: &std::path::Path, target: &std::path::Path) -> Result<(), String> {
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        if from.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        }
    }
    Ok(())
}

/// The agent for release checks and downloads: the proxy and certificates
/// every other request uses (`bl_apis::net`).
fn agent() -> &'static bl_apis::net::Agent {
    static AGENT: std::sync::OnceLock<bl_apis::net::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| bl_apis::net::agent(|builder| builder))
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let resp = agent()
        .get(url)
        .set("User-Agent", &format!("biolang-cli/{CURRENT_VERSION}"))
        .timeout(Duration::from_secs(120))
        .call()
        .map_err(|error| format!("cannot download {url}: {error}"))?;
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut body)
        .map_err(|error| format!("the download of {url} was cut short: {error}"))?;
    Ok(body)
}

fn fetch_latest_release() -> Result<GitHubRelease, String> {
    fetch_release_from(&format!(
        "https://api.github.com/repos/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}/releases/latest"
    ))
}

/// The daily background check: asks biolang.dev, which counts it, unless
/// DO_NOT_TRACK is set; asks GitHub when that is set or biolang.dev fails.
fn fetch_latest_release_for_daily_check() -> Result<GitHubRelease, String> {
    if !flag_is_set(std::env::var("DO_NOT_TRACK").ok().as_deref()) {
        if let Ok(release) = fetch_release_from(&update_check_url(running_on_ci())) {
            return Ok(release);
        }
    }
    fetch_latest_release()
}

fn fetch_release_from(url: &str) -> Result<GitHubRelease, String> {
    let resp = agent()
        .get(url)
        .set("User-Agent", &format!("biolang-cli/{CURRENT_VERSION}"))
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(5))
        .call()
        .map_err(|e| format!("network error: {e}"))?;

    let body = resp.into_string().map_err(|e| format!("read error: {e}"))?;
    serde_json::from_str::<GitHubRelease>(&body).map_err(|e| format!("parse error: {e}"))
}

/// Spawn a background thread to check for updates.
/// Prints a one-line warning to stderr if a newer version is available.
/// Does nothing if:
/// - BIOLANG_NO_UPDATE_CHECK=1
/// - Last check was within 24 hours
/// - Network is unavailable
pub fn check_for_updates_background() {
    if is_update_disabled() {
        return;
    }

    // Check cache first (no network needed)
    if let Some(cache) = read_cache() {
        let elapsed = now_secs().saturating_sub(cache.last_check);
        if elapsed < CHECK_INTERVAL.as_secs() {
            // Cache is fresh — show warning if we already know about a newer version
            if !cache.latest_version.is_empty() && is_newer(&cache.latest_version, CURRENT_VERSION)
            {
                print_update_warning(&cache.latest_version);
            }
            return;
        }
    }

    // Cache is stale or missing — check in background
    std::thread::spawn(|| {
        if let Ok(release) = fetch_latest_release_for_daily_check() {
            let version = release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name)
                .to_string();

            let download_url = release
                .assets
                .iter()
                .find(|a| a.name == platform_asset_name())
                .map(|a| a.browser_download_url.clone())
                .unwrap_or_default();

            let cache = UpdateCache {
                last_check: now_secs(),
                latest_version: version.clone(),
                download_url,
                release_url: release.html_url,
            };
            write_cache(&cache);

            if is_newer(&version, CURRENT_VERSION) {
                print_update_warning(&version);
            }
        } else {
            // Network failed — update timestamp so we don't retry immediately
            let cache = UpdateCache {
                last_check: now_secs(),
                ..read_cache().unwrap_or_default()
            };
            write_cache(&cache);
        }
    });
}

fn print_update_warning(latest: &str) {
    eprintln!(
        "{}",
        bl_core::term::err(
            bl_core::term::YELLOW,
            &format!("A new version of BioLang is available: v{latest} (current: v{CURRENT_VERSION}). Run 'bl upgrade' to update.")
        )
    );
}

/// Show version info and check for updates (blocking).
pub fn cmd_version() {
    println!("BioLang v{CURRENT_VERSION}");
    println!();

    if is_update_disabled() {
        println!("Update checking is disabled (BIOLANG_NO_UPDATE_CHECK=1).");
        return;
    }

    eprint!("Checking for updates... ");
    match fetch_latest_release() {
        Ok(release) => {
            let version = release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name)
                .to_string();

            let download_url = release
                .assets
                .iter()
                .find(|a| a.name == platform_asset_name())
                .map(|a| a.browser_download_url.clone())
                .unwrap_or_default();

            let cache = UpdateCache {
                last_check: now_secs(),
                latest_version: version.clone(),
                download_url,
                release_url: release.html_url,
            };
            write_cache(&cache);

            if is_newer(&version, CURRENT_VERSION) {
                eprintln!("v{version} available!");
                println!("Run 'bl upgrade' to update.");
                println!("Release: {}", cache.release_url);
            } else {
                eprintln!("up to date.");
            }
        }
        Err(e) => {
            eprintln!("failed ({e})");
        }
    }
}

/// Download the latest release and replace the current binary.
pub fn cmd_upgrade() {
    println!("BioLang v{CURRENT_VERSION}");
    println!();

    eprint!("Checking for latest release... ");
    let release = match fetch_latest_release() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("failed");
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    };

    let latest = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name)
        .to_string();

    if !is_newer(&latest, CURRENT_VERSION) {
        eprintln!("already up to date (v{CURRENT_VERSION}).");
        return;
    }

    let asset_name = platform_asset_name();
    if asset_name.is_empty() {
        eprintln!();
        eprintln!("Error: no pre-built binary available for this platform.");
        eprintln!("Build from source: cargo install --path crates/bl-cli");
        std::process::exit(1);
    }

    let asset = match release.assets.iter().find(|a| a.name == asset_name) {
        Some(a) => a,
        None => {
            eprintln!();
            eprintln!("Error: release v{latest} has no asset '{asset_name}'");
            eprintln!("Download manually: {}", release.html_url);
            std::process::exit(1);
        }
    };

    eprintln!("v{latest} found.");

    // The signed list of digests is fetched and checked first, so a release
    // that is unsigned or tampered with fails before the archive is
    // downloaded. Nothing is unpacked, let alone installed, until the archive
    // matches the digest that list gives it.
    let Some(checksums_asset) = release.assets.iter().find(|a| a.name == CHECKSUMS_ASSET) else {
        eprintln!("Error: release v{latest} has no {CHECKSUMS_ASSET}, so the download cannot be verified.");
        eprintln!("Install manually from: {}", release.html_url);
        std::process::exit(1);
    };
    let Some(signature_asset) = release.assets.iter().find(|a| a.name == SIGNATURE_ASSET) else {
        eprintln!("Error: release v{latest} has no {SIGNATURE_ASSET}, so its checksums cannot be trusted.");
        eprintln!(
            "Nothing was installed. Install manually from: {}",
            release.html_url
        );
        std::process::exit(1);
    };
    eprintln!("Verifying the release's signature...");
    let checksums = download(&checksums_asset.browser_download_url).and_then(|checksums| {
        let signature = download(&signature_asset.browser_download_url)?;
        verify_checksums_signature(&checksums, &signature, &release.tag_name, &release_keys())?;
        Ok(checksums)
    });
    let checksums = checksums.unwrap_or_else(|error| {
        eprintln!("Error: {error}");
        eprintln!(
            "Nothing was installed. Install manually from: {}",
            release.html_url
        );
        std::process::exit(1);
    });

    eprintln!("Downloading {}...", asset.name);
    let body = download(&asset.browser_download_url).unwrap_or_else(|error| {
        eprintln!("Error: {error}");
        std::process::exit(1);
    });
    eprintln!("Verifying the checksum...");
    if let Err(error) = verify_download(&body, &String::from_utf8_lossy(&checksums), &asset.name) {
        eprintln!("Error: {error}");
        eprintln!(
            "Nothing was installed. Install manually from: {}",
            release.html_url
        );
        std::process::exit(1);
    }

    let current_exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Error finding current executable: {e}");
            std::process::exit(1);
        }
    };

    // Extract to a temp directory
    let tmp_dir = std::env::temp_dir().join(format!("biolang-upgrade-{latest}"));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap_or_else(|e| {
        eprintln!("Error creating temp dir: {e}");
        std::process::exit(1);
    });

    eprintln!("Extracting...");

    #[cfg(unix)]
    {
        use std::process::Command;

        let archive_path = tmp_dir.join(&asset.name);
        fs::write(&archive_path, &body).unwrap_or_else(|e| {
            eprintln!("Error writing archive: {e}");
            std::process::exit(1);
        });

        let status = Command::new("tar")
            .args([
                "xzf",
                &archive_path.to_string_lossy(),
                "-C",
                &tmp_dir.to_string_lossy(),
            ])
            .status();

        match status {
            Ok(s) if s.success() => {}
            _ => {
                eprintln!("Error extracting archive. Install manually from:");
                eprintln!("{}", release.html_url);
                let _ = fs::remove_dir_all(&tmp_dir);
                std::process::exit(1);
            }
        }
    }

    #[cfg(windows)]
    {
        let cursor = std::io::Cursor::new(&body);
        let mut archive = zip::ZipArchive::new(cursor).unwrap_or_else(|e| {
            eprintln!("Error opening zip: {e}");
            let _ = fs::remove_dir_all(&tmp_dir);
            std::process::exit(1);
        });

        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap_or_else(|e| {
                eprintln!("Error reading the archive: {e}");
                let _ = fs::remove_dir_all(&tmp_dir);
                std::process::exit(1);
            });
            // An archive names its own members; one that points outside the
            // extraction folder is refused rather than followed.
            let Some(outpath) = member_path(&tmp_dir, file.name()) else {
                eprintln!(
                    "Error: the archive contains an unsafe path: {}",
                    file.name()
                );
                let _ = fs::remove_dir_all(&tmp_dir);
                std::process::exit(1);
            };
            if file.is_dir() {
                fs::create_dir_all(&outpath).ok();
            } else {
                if let Some(parent) = outpath.parent() {
                    fs::create_dir_all(parent).ok();
                }
                let mut outfile = fs::File::create(&outpath).unwrap_or_else(|e| {
                    eprintln!("Error creating {}: {e}", outpath.display());
                    std::process::exit(1);
                });
                std::io::copy(&mut file, &mut outfile).unwrap_or_else(|e| {
                    eprintln!("Error writing {}: {e}", outpath.display());
                    std::process::exit(1);
                });
            }
        }
    }

    // Find the new binary — check top-level and subdirectories
    let bin_name = if cfg!(windows) { "bl.exe" } else { "bl" };
    let new_binary = tmp_dir.join(bin_name);
    let new_binary = if new_binary.exists() {
        new_binary
    } else {
        // Search subdirectories (archives often nest in a folder)
        let mut found = None;
        if let Ok(entries) = fs::read_dir(&tmp_dir) {
            for entry in entries.flatten() {
                let candidate = entry.path().join(bin_name);
                if candidate.exists() {
                    found = Some(candidate);
                    break;
                }
            }
        }
        match found {
            Some(p) => p,
            None => {
                eprintln!("Error: '{bin_name}' not found in archive.");
                eprintln!("Contents:");
                fn list_dir(dir: &std::path::Path, indent: &str) {
                    if let Ok(entries) = fs::read_dir(dir) {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            eprintln!("{}{}", indent, entry.file_name().to_string_lossy());
                            if p.is_dir() {
                                list_dir(&p, &format!("{indent}  "));
                            }
                        }
                    }
                }
                list_dir(&tmp_dir, "  ");
                let _ = fs::remove_dir_all(&tmp_dir);
                std::process::exit(1);
            }
        }
    };

    // Replace the current binary
    let backup = current_exe.with_extension("old");
    eprintln!("Replacing {}...", current_exe.display());

    // On Windows, rename the running exe first (can't overwrite in-use binary)
    if let Err(e) = fs::rename(&current_exe, &backup) {
        eprintln!("Error backing up current binary: {e}");
        eprintln!("Try running as administrator, or manually replace:");
        eprintln!("  {} -> {}", new_binary.display(), current_exe.display());
        let _ = fs::remove_dir_all(&tmp_dir);
        std::process::exit(1);
    }

    if let Err(e) = fs::copy(&new_binary, &current_exe) {
        // Restore backup
        let _ = fs::rename(&backup, &current_exe);
        eprintln!("Error installing new binary: {e}");
        let _ = fs::remove_dir_all(&tmp_dir);
        std::process::exit(1);
    }

    // Set executable permission on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&current_exe, fs::Permissions::from_mode(0o755));
    }

    // The release also carries the programs and packages that sit beside bl.
    let companions = match (new_binary.parent(), current_exe.parent()) {
        (Some(release_dir), Some(install_dir)) => refresh_companions(release_dir, install_dir),
        _ => CompanionReport::default(),
    };
    let mut companions = companions;
    if let (Some(release_dir), Some(home)) = (new_binary.parent(), dirs_path()) {
        match refresh_bundled_packages(release_dir, &home.join("bundled-packages")) {
            Ok(true) => companions.updated.push("bundled packages".to_string()),
            Ok(false) => {}
            Err(error) => companions
                .warnings
                .push(format!("bundled packages were not updated: {error}")),
        }
    }
    if !companions.updated.is_empty() {
        eprintln!("Also updated: {}", companions.updated.join(", "));
    }
    for warning in &companions.warnings {
        eprintln!("{} {warning}", bl_core::term::warning_label());
    }

    // Clean up
    let _ = fs::remove_file(&backup);
    let _ = fs::remove_dir_all(&tmp_dir);

    // Update cache
    let cache = UpdateCache {
        last_check: now_secs(),
        latest_version: latest.clone(),
        download_url: asset.browser_download_url.clone(),
        release_url: release.html_url.clone(),
    };
    write_cache(&cache);

    eprintln!(
        "{}",
        bl_core::term::err(
            bl_core::term::GREEN,
            &format!("Upgraded to BioLang v{latest}!")
        )
    );
    eprintln!("Release notes: {}", release.html_url);
    eprintln!();
    eprintln!("Please restart your terminal for the new version to take effect.");
    eprintln!("Run 'bl version' to verify.");
}

#[cfg(test)]
mod verification_tests {
    use super::*;

    fn signed(
        tag: &str,
        checksums: &[u8],
    ) -> (Vec<u8>, bl_runtime::registry_signature::TrustedKey) {
        use base64::Engine;
        use ring::signature::KeyPair;
        let rng = ring::rand::SystemRandom::new();
        let document = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(document.as_ref()).unwrap();
        let public = pair.public_key().as_ref().to_vec();
        let key = bl_runtime::registry_signature::TrustedKey {
            id: bl_runtime::registry_signature::key_id(&public),
            public,
        };
        let signature = serde_json::json!({
            "keyId": key.id,
            "tag": tag,
            "ed25519": base64::engine::general_purpose::STANDARD
                .encode(pair.sign(&signed_message(tag, checksums)).as_ref()),
        });
        (serde_json::to_vec(&signature).unwrap(), key)
    }

    #[test]
    fn a_release_is_trusted_only_with_its_checksums_signed_by_a_known_key() {
        let checksums = b"abc  biolang-linux-x86_64.tar.gz\n";
        let (signature, key) = signed("v1.10.0", checksums);
        let keys = [key];
        assert!(verify_checksums_signature(checksums, &signature, "v1.10.0", &keys).is_ok());

        // Checksums replaced after signing: refused.
        let changed = b"abd  biolang-linux-x86_64.tar.gz\n";
        let error = verify_checksums_signature(changed, &signature, "v1.10.0", &keys).unwrap_err();
        assert!(error.contains("does not match"), "{error}");

        // An older release's files and signature, served as a newer release.
        let error =
            verify_checksums_signature(checksums, &signature, "v1.11.0", &keys).unwrap_err();
        assert!(error.contains("made for release v1.10.0"), "{error}");

        // The tag in the file changed to match: the signature no longer does.
        let relabelled = String::from_utf8(signature.clone())
            .unwrap()
            .replace("v1.10.0", "v1.11.0");
        let error = verify_checksums_signature(checksums, relabelled.as_bytes(), "v1.11.0", &keys)
            .unwrap_err();
        assert!(error.contains("does not match"), "{error}");

        // Signed by a key bl does not carry: refused.
        let (other_signature, _) = signed("v1.10.0", checksums);
        let error =
            verify_checksums_signature(checksums, &other_signature, "v1.10.0", &keys).unwrap_err();
        assert!(error.contains("does not know"), "{error}");

        let error =
            verify_checksums_signature(checksums, b"not json", "v1.10.0", &keys).unwrap_err();
        assert!(error.contains("not a signature"), "{error}");
    }

    /// A signature made by scripts/release/sign-checksums.mjs, with a key made
    /// for this test only: the script and bl agree on what is signed.
    #[test]
    fn a_signature_from_the_release_script_verifies() {
        let keys = bl_runtime::registry_signature::parse_keys(
            "29684908369a7d4c pYEreARA+iZR9o0KzlBniUvVENX6Zp3DZTASviSr8Ag=",
        );
        let signature = r#"{"keyId":"29684908369a7d4c","tag":"v9.9.9","ed25519":"Mrc1XG9dm4OOSRXO3xsRaK/rsnBPsIj2bOKrhXDGKqO0vOx26Ln9AgreqQlikVhgUUrd1i2JRjd2b5ZA4ru0AQ=="}"#;
        let checksums = b"abc  biolang-linux-x86_64.tar.gz\n";
        verify_checksums_signature(checksums, signature.as_bytes(), "v9.9.9", &keys).unwrap();
    }

    #[test]
    fn bl_carries_the_release_key() {
        let keys = release_keys();
        assert!(
            keys.iter().any(|key| key.id == "b08f12151c54dcab"),
            "{:?}",
            keys.iter().map(|k| &k.id).collect::<Vec<_>>()
        );
        for key in &keys {
            assert_eq!(key.id, bl_runtime::registry_signature::key_id(&key.public));
        }
    }

    #[test]
    fn flags_are_on_for_any_value_that_means_yes() {
        for yes in ["1", "true", "TRUE", "yes", " 1 "] {
            assert!(flag_is_set(Some(yes)), "{yes:?}");
        }
        for no in [
            None,
            Some(""),
            Some("0"),
            Some("false"),
            Some("False"),
            Some("  "),
        ] {
            assert!(!flag_is_set(no), "{no:?}");
        }
    }

    #[test]
    fn the_daily_check_sends_only_version_os_processor_and_ci() {
        let url = update_check_url(true);
        let (base, query) = url.split_once('?').unwrap();
        assert_eq!(base, "https://biolang.dev/api/bl/latest");
        let names: Vec<&str> = query
            .split('&')
            .map(|kv| kv.split('=').next().unwrap())
            .collect();
        assert_eq!(names, ["v", "os", "arch", "ci"]);
        assert!(query.contains(&format!("v={CURRENT_VERSION}")));
        assert!(query.ends_with("&ci=1"));
        assert!(update_check_url(false).ends_with("&ci=0"));
        // The endpoint counts these OS and processor names; anything else
        // lands in "other" (biolang-website functions/api/bl/latest.js).
        assert!(["linux", "macos", "windows", "freebsd"].contains(&std::env::consts::OS));
        assert!(["x86_64", "aarch64", "arm", "x86"].contains(&std::env::consts::ARCH));
    }

    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn finds_the_digest_recorded_for_an_asset() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let checksums = format!(
            "{EMPTY_SHA256}  biolang-linux-x86_64.tar.gz\n{abc} *biolang-windows-x86_64.zip\n"
        );
        assert_eq!(
            recorded_checksum(&checksums, "biolang-windows-x86_64.zip").as_deref(),
            Some(abc)
        );
        assert_eq!(
            recorded_checksum(&checksums, "biolang-linux-x86_64.tar.gz").as_deref(),
            Some(EMPTY_SHA256)
        );
        assert_eq!(
            recorded_checksum(&checksums, "biolang-macos-aarch64.tar.gz"),
            None
        );
    }

    #[test]
    fn a_line_that_is_not_a_digest_is_not_a_checksum() {
        assert_eq!(recorded_checksum("deadbeef  bl.zip\n", "bl.zip"), None);
        assert_eq!(recorded_checksum("bl.zip\n", "bl.zip"), None);
    }

    #[test]
    fn a_matching_download_is_accepted() {
        let checksums = format!("{}  bl.zip\n", sha256_hex(b"archive bytes"));
        assert_eq!(
            verify_download(b"archive bytes", &checksums, "bl.zip"),
            Ok(())
        );
        assert_eq!(sha256_hex(b""), EMPTY_SHA256);
    }

    #[test]
    fn an_altered_download_is_refused() {
        let checksums = format!("{}  bl.zip\n", sha256_hex(b"archive bytes"));
        let error = verify_download(b"archive bytez", &checksums, "bl.zip").unwrap_err();
        assert!(error.contains("checksum mismatch"), "{error}");
    }

    #[test]
    fn a_download_with_no_recorded_digest_is_refused() {
        let checksums = format!("{}  other.zip\n", sha256_hex(b"archive bytes"));
        let error = verify_download(b"archive bytes", &checksums, "bl.zip").unwrap_err();
        assert!(error.contains("no entry"), "{error}");
    }

    #[test]
    fn archive_members_stay_inside_the_extraction_folder() {
        let root = std::path::Path::new("extract");
        assert_eq!(member_path(root, "bl.exe"), Some(root.join("bl.exe")));
        assert_eq!(
            member_path(root, "biolang/packages/stats.bl"),
            Some(root.join("biolang").join("packages").join("stats.bl"))
        );
        assert_eq!(member_path(root, "./bl.exe"), Some(root.join("bl.exe")));
        assert_eq!(member_path(root, "../bl.exe"), None);
        assert_eq!(member_path(root, "biolang/../../bl.exe"), None);
        assert_eq!(member_path(root, "/etc/passwd"), None);
        assert_eq!(member_path(root, ""), None);
        #[cfg(windows)]
        {
            assert_eq!(member_path(root, r"C:\Windows\System32\evil.dll"), None);
            assert_eq!(member_path(root, r"..\..\evil.exe"), None);
        }
    }
}

#[cfg(test)]
mod companion_tests {
    use super::*;

    fn exe(name: &str) -> String {
        format!("{name}{}", std::env::consts::EXE_SUFFIX)
    }

    #[test]
    fn installed_companions_are_replaced_with_the_release_copies() {
        let release = tempfile::tempdir().unwrap();
        let install = tempfile::tempdir().unwrap();
        for name in ["bl-lsp", "bl-convert"] {
            fs::write(release.path().join(exe(name)), "new").unwrap();
            fs::write(install.path().join(exe(name)), "old").unwrap();
        }

        let report = refresh_companions(release.path(), install.path());

        assert_eq!(report.updated, vec![exe("bl-lsp"), exe("bl-convert")]);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        for name in ["bl-lsp", "bl-convert"] {
            assert_eq!(
                fs::read_to_string(install.path().join(exe(name))).unwrap(),
                "new"
            );
        }
    }

    #[test]
    fn a_companion_that_was_never_installed_is_not_added() {
        let release = tempfile::tempdir().unwrap();
        let install = tempfile::tempdir().unwrap();
        fs::write(release.path().join(exe("bl-convert")), "new").unwrap();

        let report = refresh_companions(release.path(), install.path());

        assert!(report.updated.is_empty());
        assert!(!install.path().join(exe("bl-convert")).exists());
    }

    #[test]
    fn installed_packages_are_refreshed_and_added_files_are_kept() {
        let release = tempfile::tempdir().unwrap();
        let install = tempfile::tempdir().unwrap();
        fs::create_dir_all(release.path().join("packages/qpcr/src")).unwrap();
        fs::write(release.path().join("packages/qpcr/src/mod.bl"), "new").unwrap();
        fs::create_dir_all(install.path().join("packages/qpcr/src")).unwrap();
        fs::write(install.path().join("packages/qpcr/src/mod.bl"), "old").unwrap();
        fs::create_dir_all(install.path().join("packages/mine")).unwrap();
        fs::write(install.path().join("packages/mine/mod.bl"), "kept").unwrap();

        let report = refresh_companions(release.path(), install.path());

        assert_eq!(report.updated, vec!["packages".to_string()]);
        assert_eq!(
            fs::read_to_string(install.path().join("packages/qpcr/src/mod.bl")).unwrap(),
            "new"
        );
        assert_eq!(
            fs::read_to_string(install.path().join("packages/mine/mod.bl")).unwrap(),
            "kept"
        );
    }

    #[test]
    fn bundled_packages_are_replaced_whole() {
        let release = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let bundled = home.path().join("bundled-packages");
        fs::create_dir_all(release.path().join("packages/qpcr")).unwrap();
        fs::write(release.path().join("packages/qpcr/mod.bl"), "new").unwrap();
        fs::create_dir_all(bundled.join("qpcr")).unwrap();
        fs::write(bundled.join("qpcr/mod.bl"), "old").unwrap();
        fs::create_dir_all(bundled.join("dropped")).unwrap();
        fs::write(bundled.join("dropped/mod.bl"), "stale").unwrap();

        assert_eq!(refresh_bundled_packages(release.path(), &bundled), Ok(true));

        assert_eq!(
            fs::read_to_string(bundled.join("qpcr/mod.bl")).unwrap(),
            "new"
        );
        assert!(!bundled.join("dropped").exists());
        assert!(!home.path().join("bundled-packages.new").exists());
    }

    #[test]
    fn bundled_packages_are_created_on_first_upgrade() {
        let release = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let bundled = home.path().join("bundled-packages");
        fs::create_dir_all(release.path().join("packages/qpcr")).unwrap();
        fs::write(release.path().join("packages/qpcr/mod.bl"), "new").unwrap();

        assert_eq!(refresh_bundled_packages(release.path(), &bundled), Ok(true));

        assert_eq!(
            fs::read_to_string(bundled.join("qpcr/mod.bl")).unwrap(),
            "new"
        );
    }

    #[test]
    fn a_release_without_packages_leaves_the_bundled_ones_alone() {
        let release = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let bundled = home.path().join("bundled-packages");
        fs::create_dir_all(bundled.join("qpcr")).unwrap();
        fs::write(bundled.join("qpcr/mod.bl"), "old").unwrap();

        assert_eq!(
            refresh_bundled_packages(release.path(), &bundled),
            Ok(false)
        );

        assert_eq!(
            fs::read_to_string(bundled.join("qpcr/mod.bl")).unwrap(),
            "old"
        );
    }

    #[test]
    fn packages_are_not_created_where_none_were_installed() {
        let release = tempfile::tempdir().unwrap();
        let install = tempfile::tempdir().unwrap();
        fs::create_dir_all(release.path().join("packages/qpcr")).unwrap();
        fs::write(release.path().join("packages/qpcr/mod.bl"), "new").unwrap();

        let report = refresh_companions(release.path(), install.path());

        assert!(report.updated.is_empty());
        assert!(!install.path().join("packages").exists());
    }
}
