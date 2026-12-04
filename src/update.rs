//! Self-update from GitHub Releases.
//!
//! At most once a day (an hour after a check that couldn't reach GitHub or
//! ran before a new release's binaries were attached) a statusline run starts
//! a detached copy of itself to look for a newer release. The parent doesn't
//! wait, and the child's stdio is /dev/null, so Claude Code sees the output
//! as soon as the parent exits. The child downloads the binary for this
//! platform, checks it against the release's .sha256, flushes it to disk,
//! runs it with --version, and renames it over the running executable
//! (resolving symlinks), which leaves any statusline still running on the old
//! inode untouched.
//!
//! Debug builds never check on their own (--update still runs); release
//! builds do, including ones built locally. CLAUDE_STATUSLINE_NO_UPDATE=1
//! turns it off.

use std::env;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BACKGROUND_FLAG: &str = "--background-update";
const NAME: &str = env!("CARGO_PKG_NAME");
const LATEST_RELEASE: &str =
    "https://api.github.com/repos/levibe/claude-code-statusline/releases/latest";
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// Stamp contents after a check that completed, or failed in a way another
/// try within the hour wouldn't fix; anything else (a check in flight, or
/// one that hit a Failure::Retry) retries after RETRY_INTERVAL.
const CHECKED: &[u8] = b"ok";
const VERSION_CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the statusline mentions a newly installed binary.
const UPDATED_NOTE_FOR: Duration = Duration::from_secs(15 * 60);
const MAX_BINARY_BYTES: u64 = 64 * 1024 * 1024;

pub enum Outcome {
    UpToDate,
    Updated { to: String },
}

/// A failed check: Retry when the next try could succeed within the hour (the
/// network, a release whose binaries aren't attached yet), Later when it
/// couldn't (nowhere to write the binary, a download that doesn't check out),
/// so a broken install doesn't download a release every hour.
pub enum Failure {
    Retry(String),
    Later(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Retry(e) | Failure::Later(e) => f.write_str(e),
        }
    }
}

/// The release asset built for this platform, e.g.
/// claude-code-statusline-macos-aarch64.
fn asset_name() -> String {
    format!("{NAME}-{}-{}", env::consts::OS, env::consts::ARCH)
}

fn disabled() -> bool {
    cfg!(debug_assertions) || env::var("CLAUDE_STATUSLINE_NO_UPDATE").is_ok_and(|v| opts_out(&v))
}

/// Any value but empty, 0, false, or no.
fn opts_out(value: &str) -> bool {
    !matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "" | "0" | "false" | "no"
    )
}

/// Start a background update check if the last completed one was over a
/// day ago, or the last attempt over an hour ago.
pub fn maybe_spawn() {
    if disabled() {
        return;
    }
    let Some(stamp) = stamp_path() else { return };
    if !claim(&stamp) {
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

/// Whether a check is due and this run should start it. The stamp is
/// rewritten to "pending" first, so later runs find it fresh, and that
/// happens under an exclusive lock on a file beside it, so runs in the same
/// instant can't both claim: the others find the lock held, or take it
/// afterwards and find the stamp already rewritten. The lock goes when this
/// returns, or with the process, so a crash can't leave it stuck.
fn claim(stamp: &Path) -> bool {
    // The common case, without touching the lock
    if is_fresh(stamp) {
        return false;
    }
    let Some(dir) = stamp.parent() else {
        return false;
    };
    let Ok(lock) = fs::create_dir_all(dir).and_then(|()| {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(stamp.with_extension("lock"))
    }) else {
        return false;
    };
    // A filesystem without locks claims unlocked, as a best effort
    if let Err(TryLockError::WouldBlock) = lock.try_lock() {
        return false;
    }
    !is_fresh(stamp) && fs::write(stamp, b"pending").is_ok()
}

/// Whether the stamp is younger than its interval: a day after a check that
/// completed, an hour otherwise.
fn is_fresh(stamp: &Path) -> bool {
    let interval = match fs::read(stamp) {
        Ok(contents) if contents == CHECKED => CHECK_INTERVAL,
        _ => RETRY_INTERVAL,
    };
    fs::metadata(stamp)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < interval))
}

/// Run a check and, unless it's worth retrying within the hour, push the
/// next one out a full day.
pub fn run_and_record() -> Result<Outcome, Failure> {
    let result = run();
    if let Some(stamp) = stamp_path() {
        record(&result, &stamp);
    }
    result
}

/// Mark the check done in `stamp`, unless it's worth retrying within the
/// hour, in which case the stamp keeps the "pending" its claim wrote.
fn record(result: &Result<Outcome, Failure>, stamp: &Path) {
    if !matches!(result, Err(Failure::Retry(_))) {
        let _ = fs::create_dir_all(stamp.parent().unwrap_or(stamp));
        let _ = fs::write(stamp, CHECKED);
    }
}

/// This binary's version while it's newly installed: its file was written in
/// the last UPDATED_NOTE_FOR, as it is when the updater or install.sh renames
/// a fresh download into place. Release builds only, so a debug build doesn't
/// announce itself after every compile.
pub fn recent_update() -> Option<&'static str> {
    if cfg!(debug_assertions) {
        return None;
    }
    is_new(&env::current_exe().ok()?).then_some(VERSION)
}

fn is_new(file: &Path) -> bool {
    fs::metadata(file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < UPDATED_NOTE_FOR))
}

fn stamp_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("last-update-check"))
}

/// $XDG_CACHE_HOME/claude-code-statusline when that's an absolute path,
/// otherwise ~/Library/Caches/… on macOS and ~/.cache/… elsewhere.
pub fn cache_dir() -> Option<PathBuf> {
    // A relative value is ignored, as the XDG spec says; it would otherwise
    // resolve against each session's project folder
    if let Some(xdg) = env::var_os("XDG_CACHE_HOME").filter(|v| Path::new(v).is_absolute()) {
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

fn run() -> Result<Outcome, Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent(format!("{NAME}/{VERSION}"))
        .build()
        .into();
    let get = |url: &str, limit: u64| -> Result<Vec<u8>, Failure> {
        let mut request = agent.get(url);
        if url.starts_with("https://api.github.com/") {
            request = request.header("Accept", "application/vnd.github+json");
        }
        request
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(limit).read_to_vec())
            .map_err(|e| {
                let message = format!("{url}: {e}");
                // Oversized now means oversized in an hour
                match e {
                    ureq::Error::BodyExceedsLimit(_) => Failure::Later(message),
                    _ => Failure::Retry(message),
                }
            })
    };

    let release: Value = serde_json::from_slice(&get(LATEST_RELEASE, 1024 * 1024)?)
        .map_err(|e| Failure::Retry(format!("release metadata: {e}")))?;
    let Some(plan) = plan(&release, VERSION, &asset_name()).map_err(Failure::Retry)? else {
        return Ok(Outcome::UpToDate);
    };
    let exe = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| Failure::Later(format!("locating the running binary: {e}")))?;
    check_writable(&exe).map_err(Failure::Later)?;
    let binary = get(&plan.binary_url, MAX_BINARY_BYTES)?;
    let checksum = get(&plan.checksum_url, 4096)?;
    install(&binary, &checksum, &plan.version, &exe).map_err(Failure::Later)?;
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

/// Where a new binary is written before it replaces `exe`.
fn staging_path(exe: &Path) -> Result<PathBuf, String> {
    let dir = exe
        .parent()
        .ok_or("the running binary has no parent directory")?;
    Ok(dir.join(format!(".{NAME}.{}.new", std::process::id())))
}

/// Fails when the folder holding `exe` can't take the staged copy, so a
/// release isn't downloaded only to be thrown away.
fn check_writable(exe: &Path) -> Result<(), String> {
    let staged = staging_path(exe)?;
    File::create(&staged).map_err(|e| format!("writing {}: {e}", staged.display()))?;
    let _ = fs::remove_file(&staged);
    Ok(())
}

/// Check `binary` against `checksum` (a sha256sum line), stage it beside
/// `exe` with `exe`'s permissions, flush it to disk, make sure it runs and
/// reports `version`, then rename it over `exe`. On any failure `exe` is
/// untouched and the staged copy removed.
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

    let staged = staging_path(exe)?;
    let swap = || -> Result<(), String> {
        let mode = fs::metadata(exe).map_or(0o755, |m| m.permissions().mode() & 0o7777);
        // Flushed before the rename, so a crash can't leave a truncated
        // binary in place that would be unable to update itself
        let write = || -> std::io::Result<()> {
            let mut file = File::create(&staged)?;
            file.write_all(binary)?;
            file.sync_all()
        };
        write().map_err(|e| format!("writing {}: {e}", staged.display()))?;
        fs::set_permissions(&staged, fs::Permissions::from_mode(mode))
            .map_err(|e| e.to_string())?;
        let reported = reported_version(&staged, VERSION_CHECK_TIMEOUT)?;
        if reported != format!("{NAME} {version}") {
            return Err(format!(
                "the new binary reports {reported:?}, expected {version}"
            ));
        }
        fs::rename(&staged, exe).map_err(|e| format!("replacing {}: {e}", exe.display()))?;
        // Make the rename itself durable
        if let Some(dir) = exe.parent() {
            let _ = File::open(dir).and_then(|d| d.sync_all());
        }
        Ok(())
    };
    swap().inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

/// `path --version`, trimmed. A binary that hasn't answered within
/// `timeout` is killed, so a broken release can't leave the
/// updater hanging.
fn reported_version(path: &Path, timeout: Duration) -> Result<String, String> {
    let mut child = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("running the new binary: {e}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("the new binary's --version {status}")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the new binary didn't answer --version".to_owned());
            }
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    Ok(out.trim().to_owned())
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

    #[test]
    fn opt_out_values() {
        assert!(opts_out("1") && opts_out("true") && opts_out("yes"));
        assert!(!opts_out("") && !opts_out("0") && !opts_out("False") && !opts_out("no"));
    }

    /// The install tests run scripts they've just written. Run concurrently,
    /// one thread's fork can inherit the other's open write handle, and exec
    /// then fails with ETXTBSY on Linux.
    static SPAWNS: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
        let _serial = SPAWNS.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, exe) = fixture("ok");
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o750)).unwrap();
        let new = format!("#!/bin/sh\necho {NAME} 9.9.9\n");
        install(new.as_bytes(), &sha256_line(new.as_bytes()), "9.9.9", &exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), new);
        assert_eq!(
            fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert_eq!(entries(&dir), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn install_rejects_a_bad_checksum_or_version() {
        let _serial = SPAWNS.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, exe) = fixture("bad");
        let new = format!("#!/bin/sh\necho {NAME} 9.9.9\n");
        assert!(install(new.as_bytes(), &sha256_line(b"other"), "9.9.9", &exe).is_err());
        assert!(install(new.as_bytes(), &sha256_line(new.as_bytes()), "9.9.8", &exe).is_err());
        let failing = format!("#!/bin/sh\necho {NAME} 9.9.9\nexit 1\n");
        assert!(
            install(
                failing.as_bytes(),
                &sha256_line(failing.as_bytes()),
                "9.9.9",
                &exe
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert_eq!(entries(&dir), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_read_only_folder_is_caught_before_downloading() {
        let (dir, exe) = fixture("ro");
        assert!(check_writable(&exe).is_ok());
        assert_eq!(entries(&dir), 1);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = check_writable(&exe);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        // root ignores the mode, so only a refusal is checked
        if let Err(e) = result {
            assert!(e.contains("writing"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_one_of_many_simultaneous_runs_claims_a_check() {
        let (dir, _) = fixture("claim");
        let stamp = dir.join("last-update-check");
        let racers = 16;
        let start = std::sync::Barrier::new(racers);
        let claims = std::thread::scope(|s| {
            let handles: Vec<_> = (0..racers)
                .map(|_| {
                    s.spawn(|| {
                        start.wait();
                        claim(&stamp)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|&claimed| claimed)
                .count()
        });
        assert_eq!(claims, 1);
        assert_eq!(fs::read(&stamp).unwrap(), b"pending");
        // Fresh now, so no one claims until it ages out
        assert!(!claim(&stamp));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_held_lock_defers_the_claim() {
        let (dir, _) = fixture("held");
        let stamp = dir.join("last-update-check");
        let held = File::create(stamp.with_extension("lock")).unwrap();
        held.lock().unwrap();
        assert!(!claim(&stamp));
        held.unlock().unwrap();
        assert!(claim(&stamp));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stamp_is_fresh_for_a_day_after_a_check_and_an_hour_otherwise() {
        let (dir, _) = fixture("fresh");
        let stamp = dir.join("last-update-check");
        let aged = |contents: &[u8], hours: u64| {
            fs::write(&stamp, contents).unwrap();
            File::options()
                .write(true)
                .open(&stamp)
                .unwrap()
                .set_modified(std::time::SystemTime::now() - Duration::from_secs(hours * 3600))
                .unwrap();
            is_fresh(&stamp)
        };
        assert!(aged(CHECKED, 2));
        assert!(!aged(CHECKED, 25));
        assert!(!aged(b"pending", 2));
        assert!(!is_fresh(&dir.join("missing")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_retryable_failure_leaves_the_stamp_pending() {
        let (dir, _) = fixture("record");
        let stamp = dir.join("last-update-check");
        let after = |result: Result<Outcome, Failure>| {
            fs::write(&stamp, b"pending").unwrap();
            record(&result, &stamp);
            fs::read(&stamp).unwrap()
        };
        assert_eq!(after(Err(Failure::Retry("net".into()))), b"pending");
        assert_eq!(after(Err(Failure::Later("ro".into()))), CHECKED);
        assert_eq!(after(Ok(Outcome::UpToDate)), CHECKED);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_binary_is_new_for_fifteen_minutes_after_its_file_is_written() {
        let (dir, exe) = fixture("new");
        assert!(is_new(&exe));
        // Seconds either side of the cutoff; the test runs in well under 5s
        let age = |secs: u64| {
            File::options()
                .write(true)
                .open(&exe)
                .unwrap()
                .set_modified(std::time::SystemTime::now() - Duration::from_secs(secs))
                .unwrap();
        };
        age(15 * 60 - 5);
        assert!(is_new(&exe));
        age(15 * 60 + 5);
        assert!(!is_new(&exe));
        assert!(!is_new(&dir.join("missing")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_hung_binary_times_out() {
        let _serial = SPAWNS.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, _) = fixture("hang");
        let script = dir.join("hang");
        fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let started = Instant::now();
        assert!(reported_version(&script, Duration::from_millis(200)).is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn asset_names_match_the_release_workflow() {
        let name = asset_name();
        assert!(name.starts_with("claude-code-statusline-"));
        assert!(["macos", "linux"].iter().any(|os| name.contains(os)));
    }
}
