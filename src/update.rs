//! Self-update from GitHub Releases.
//!
//! At most once a day a statusline run starts a detached copy of itself to
//! look for a newer release. The parent doesn't wait: it has already printed
//! the statusline, and the child's stdio is closed, so Claude Code sees the
//! output as soon as the parent exits. The child downloads the binary for
//! this platform, checks it against the release's .sha256, runs it with
//! --version, and renames it over the running executable (resolving
//! symlinks), which leaves any statusline still running on the old inode
//! untouched.
//!
//! Debug builds never check. CLAUDE_STATUSLINE_NO_UPDATE=1 turns it off.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BACKGROUND_FLAG: &str = "--background-update";
const NAME: &str = env!("CARGO_PKG_NAME");
const LATEST_RELEASE: &str =
    "https://api.github.com/repos/levibe/claude-code-statusline/releases/latest";
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_BINARY_BYTES: u64 = 64 * 1024 * 1024;

pub enum Outcome {
    UpToDate,
    Updated { to: String },
}

/// The release asset built for this platform, e.g.
/// claude-code-statusline-macos-aarch64.
pub fn asset_name() -> String {
    format!("{NAME}-{}-{}", env::consts::OS, env::consts::ARCH)
}

pub fn disabled() -> bool {
    cfg!(debug_assertions)
        || env::var_os("CLAUDE_STATUSLINE_NO_UPDATE").is_some_and(|v| !v.is_empty())
}

/// Start a background update check if the last one was over a day ago.
/// The timestamp is written before spawning, so the many statusline runs
/// that follow within the same second don't each start their own.
pub fn maybe_spawn() {
    if disabled() {
        return;
    }
    let Some(dir) = cache_dir() else { return };
    let stamp = dir.join("last-update-check");
    let fresh = fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < CHECK_INTERVAL));
    if fresh || fs::create_dir_all(&dir).is_err() || fs::write(&stamp, b"").is_err() {
        return;
    }
    let Ok(exe) = env::current_exe() else { return };
    // Its own process group, so Claude Code killing the statusline's group
    // on exit doesn't cut a download short.
    let _ = Command::new(exe)
        .arg(BACKGROUND_FLAG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}

/// ~/Library/Caches/claude-code-statusline on macOS,
/// $XDG_CACHE_HOME/claude-code-statusline or ~/.cache/… elsewhere.
fn cache_dir() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join(NAME));
    }
    let home = PathBuf::from(env::var_os("HOME").filter(|v| !v.is_empty())?);
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Caches")
    } else {
        home.join(".cache")
    };
    Some(base.join(NAME))
}

pub fn run() -> Result<Outcome, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent(format!("{NAME}/{VERSION}"))
        .build()
        .into();
    let get = |url: &str, limit: u64| -> Result<Vec<u8>, String> {
        let mut request = agent.get(url);
        if url.starts_with("https://api.github.com/") {
            request = request.header("Accept", "application/vnd.github+json");
        }
        request
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(limit).read_to_vec())
            .map_err(|e| format!("{url}: {e}"))
    };

    let release: Value = serde_json::from_slice(&get(LATEST_RELEASE, 1024 * 1024)?)
        .map_err(|e| format!("release metadata: {e}"))?;
    let Some(plan) = plan(&release, VERSION, &asset_name())? else {
        return Ok(Outcome::UpToDate);
    };
    let binary = get(&plan.binary_url, MAX_BINARY_BYTES)?;
    let checksum = get(&plan.checksum_url, 4096)?;
    let exe = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| format!("locating the running binary: {e}"))?;
    install(&binary, &checksum, &plan.version, &exe)?;
    Ok(Outcome::Updated { to: plan.version })
}

struct Plan {
    version: String,
    binary_url: String,
    checksum_url: String,
}

/// What to download from a releases/latest response, or None when it's no
/// newer than `current`.
fn plan(release: &Value, current: &str, asset: &str) -> Result<Option<Plan>, String> {
    let tag = release["tag_name"]
        .as_str()
        .ok_or("release has no tag_name")?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if !is_newer(version, current) {
        return Ok(None);
    }
    let url = |name: &str| {
        release["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["name"] == name)
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| format!("release {tag} has no {name}"))
    };
    Ok(Some(Plan {
        version: version.to_owned(),
        binary_url: url(asset)?,
        checksum_url: url(&format!("{asset}.sha256"))?,
    }))
}

/// Check `binary` against `checksum` (a sha256sum line), stage it beside
/// `exe`, make sure it runs and reports `version`, then rename it over `exe`.
/// On any failure `exe` is untouched and the staged copy removed.
fn install(binary: &[u8], checksum: &[u8], version: &str, exe: &Path) -> Result<(), String> {
    let expected = String::from_utf8_lossy(checksum)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let actual = Sha256::digest(binary)
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
    if expected != actual {
        return Err("checksum mismatch".to_owned());
    }

    let dir = exe
        .parent()
        .ok_or("the running binary has no parent directory")?;
    let staged = dir.join(format!(".{NAME}.{}.new", std::process::id()));
    let swap = || -> Result<(), String> {
        fs::write(&staged, binary).map_err(|e| format!("writing {}: {e}", staged.display()))?;
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        let reported = Command::new(&staged)
            .arg("--version")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("running the new binary: {e}"))?;
        let reported = String::from_utf8_lossy(&reported.stdout);
        if reported.trim() != format!("{NAME} {version}") {
            return Err(format!(
                "the new binary reports {:?}, expected {version}",
                reported.trim()
            ));
        }
        fs::rename(&staged, exe).map_err(|e| format!("replacing {}: {e}", exe.display()))
    };
    swap().inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

/// Whether `candidate` (MAJOR.MINOR.PATCH) is a later release than
/// `current`. Anything else, a pre-release included, is never newer.
fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Option<[u64; 3]> {
        let mut parts = v.split('.').map(|p| p.parse::<u64>().ok());
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(version)
    };
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(is_newer("1.9.0", "1.8.0"));
        assert!(is_newer("1.10.0", "1.9.3"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.8.0", "1.8.0"));
        assert!(!is_newer("1.7.9", "1.8.0"));
        assert!(!is_newer("1.9.0-rc.1", "1.8.0"));
        assert!(!is_newer("1.9", "1.8.0"));
    }

    fn release(tag: &str) -> Value {
        serde_json::json!({
            "tag_name": tag,
            "assets": [
                { "name": "x-macos-aarch64", "browser_download_url": "https://d/bin" },
                { "name": "x-macos-aarch64.sha256", "browser_download_url": "https://d/sum" },
            ]
        })
    }

    #[test]
    fn plans_only_newer_releases_with_this_platforms_asset() {
        assert!(
            plan(&release("v1.8.0"), "1.8.0", "x-macos-aarch64")
                .unwrap()
                .is_none()
        );
        let p = plan(&release("v1.9.0"), "1.8.0", "x-macos-aarch64")
            .unwrap()
            .unwrap();
        assert_eq!(
            (p.version.as_str(), p.binary_url.as_str()),
            ("1.9.0", "https://d/bin")
        );
        assert_eq!(p.checksum_url, "https://d/sum");
        assert!(plan(&release("v1.9.0"), "1.8.0", "x-linux-x86_64").is_err());
        assert!(plan(&serde_json::json!({}), "1.8.0", "x").is_err());
    }

    /// A temp dir holding an "installed" binary; the stand-in new binary is a
    /// shell script that answers --version.
    fn fixture(name: &str) -> (PathBuf, PathBuf) {
        let dir = env::temp_dir().join(format!("{NAME}-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("statusline");
        fs::write(&exe, "old").unwrap();
        (dir, exe)
    }

    fn sha256_line(bytes: &[u8]) -> Vec<u8> {
        let hex: String = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!("{hex}  asset\n").into_bytes()
    }

    fn entries(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().count()
    }

    #[test]
    fn install_replaces_the_binary() {
        let (dir, exe) = fixture("ok");
        let new = format!("#!/bin/sh\necho {NAME} 9.9.9\n");
        install(new.as_bytes(), &sha256_line(new.as_bytes()), "9.9.9", &exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), new);
        assert_eq!(entries(&dir), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn install_rejects_a_bad_checksum_or_version() {
        let (dir, exe) = fixture("bad");
        let new = format!("#!/bin/sh\necho {NAME} 9.9.9\n");
        assert!(install(new.as_bytes(), &sha256_line(b"other"), "9.9.9", &exe).is_err());
        assert!(install(new.as_bytes(), &sha256_line(new.as_bytes()), "9.9.8", &exe).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert_eq!(entries(&dir), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn asset_names_match_the_release_workflow() {
        let name = asset_name();
        assert!(name.starts_with("claude-code-statusline-"));
        assert!(["macos", "linux"].iter().any(|os| name.contains(os)));
    }
}
