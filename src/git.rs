//! Branch, worktree, and uncommitted diff, read with the git CLI.
//!
//! Every call passes --no-optional-locks so a statusline refresh never
//! contends for the index lock with the user's own git commands. Calls that
//! don't depend on each other run at once, so a refresh waits for the
//! slowest one rather than their sum.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Result};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use crate::run;

/// How long one git command may run, once set. A Claude Code run that hangs
/// on git is replaced by the next run, but the Codex server refreshes each
/// folder from one background job at a time, so a git that never returns
/// would freeze that folder's branch and diff until Codex restarts.
static TIMEOUT: OnceLock<Duration> = OnceLock::new();

pub fn limit_runtime() {
    let _ = TIMEOUT.set(Duration::from_secs(10));
}

/// When every git command must be done by, once set: Antigravity kills a run
/// after 5 seconds, and gives up on the command after 30 in a row. Git stays
/// in the statusline's process group, so a cancelled run takes it along.
static DEADLINE: OnceLock<Instant> = OnceLock::new();

pub fn finish_within(limit: Duration) {
    let _ = DEADLINE.set(Instant::now() + limit);
}

/// Untracked text lines are counted up to this many, then shown as a floor.
const UNTRACKED_LINE_CAP: u64 = 10_000;
/// Bytes inspected for a NUL when deciding whether a file is binary (git's
/// own heuristic, so untracked files are judged the way tracked ones are).
const BINARY_SNIFF_BYTES: u64 = 8000;

/// Keep empty output distinct from a command that couldn't finish.
fn git_stdout(cwd: &str, args: &[&str]) -> Result<Vec<u8>> {
    git_stdout_within(cwd, args, TIMEOUT.get().copied())
}

fn git_stdout_within(cwd: &str, args: &[&str], limit: Option<Duration>) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    match (DEADLINE.get(), limit) {
        (Some(d), _) => {
            run::output_in_our_group(&mut cmd, d.saturating_duration_since(Instant::now()))
        }
        (None, Some(limit)) => run::output_within(&mut cmd, limit),
        (None, None) => cmd.output(),
    }
    .map(|out| out.stdout)
}

/// stdout with trailing newlines removed, whatever the exit status (like a
/// shell `$(…)`): `rev-parse --abbrev-ref HEAD` in an empty repo fails but
/// still prints HEAD. An error means git couldn't finish.
fn git(cwd: &str, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&git_stdout(cwd, args)?)
        .trim_end_matches('\n')
        .to_owned())
}

pub struct Branch {
    pub name: String,
    /// HEAD isn't on a branch; `name` is the commit's short SHA.
    pub detached: bool,
    /// cwd is in a linked worktree rather than the main checkout.
    pub worktree: bool,
    /// Worktree folder when its name adds something to the branch name.
    pub folder: Option<String>,
    /// In a linked worktree, where its main checkout is.
    pub project: Option<Project>,
}

/// A linked worktree's main checkout, which `dir` shows in place of the
/// worktree's folder (the branch already names that one) when Claude Code
/// started inside the worktree.
pub struct Project {
    /// The main checkout's path, or a bare repo's with `.git` dropped.
    pub checkout: String,
    /// The worktree's root.
    pub worktree_root: String,
}

impl Project {
    /// `path` is the worktree root or inside it.
    pub fn contains(&self, path: &str) -> bool {
        let path = path.trim_end_matches('/');
        path == self.worktree_root
            || path
                .strip_prefix(self.worktree_root.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    }
}

/// The current branch, a short SHA on detached HEAD, or the symbolic ref in a
/// repo with no commits. None outside a repo, an error if git couldn't finish.
pub fn branch(cwd: &str, detect_worktree: bool) -> Result<Option<Branch>> {
    thread::scope(|s| {
        // In a linked worktree the per-worktree git dir (.git/worktrees/<name>)
        // differs from the shared common dir (.git); in the main checkout they
        // match. --path-format=absolute puts both in the same form, which from
        // a subdirectory of the main checkout they otherwise aren't. Started
        // before the branch is known, alongside its lookup.
        let paths = detect_worktree.then(|| {
            s.spawn(|| {
                git(
                    cwd,
                    &[
                        "rev-parse",
                        "--path-format=absolute",
                        "--git-dir",
                        "--git-common-dir",
                        "--show-toplevel",
                    ],
                )
            })
        });
        let Some(branch) = name(cwd)? else {
            return Ok(None);
        };
        let paths = match paths.map(|h| h.join().unwrap()).transpose() {
            // A one-shot run shows the branch it has. Codex keeps its last
            // full result instead, so there it stays an error.
            Err(_) if DEADLINE.get().is_some() => None,
            paths => paths?,
        };
        Ok(Some(with_worktree(branch, paths.as_deref())))
    })
}

/// Commits ahead of and behind the upstream branch, as of the last fetch.
/// None without an upstream, an error if git couldn't finish.
pub fn ahead_behind(cwd: &str) -> Result<Option<(u64, u64)>> {
    let out = git(
        cwd,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
    )?;
    Ok(out
        .split_once('\t')
        .and_then(|(ahead, behind)| Some((ahead.parse().ok()?, behind.parse().ok()?))))
}

fn name(cwd: &str) -> Result<Option<Branch>> {
    let mut name = git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let detached = name == "HEAD";
    if detached {
        name = git(cwd, &["rev-parse", "--short", "HEAD"])?;
    }
    if name.is_empty() {
        name = git(cwd, &["symbolic-ref", "--short", "HEAD"])?;
    }
    if name.is_empty() {
        return Ok(None);
    }
    Ok(Some(Branch {
        name,
        detached,
        worktree: false,
        folder: None,
        project: None,
    }))
}

/// Mark `branch` as a linked worktree from the rev-parse `paths` (git dir,
/// common dir, toplevel), when given.
fn with_worktree(mut branch: Branch, paths: Option<&str>) -> Branch {
    let Some(paths) = paths else {
        return branch;
    };
    let mut lines = paths.lines();
    let (git_dir, common_dir, toplevel) = (
        lines.next().unwrap_or(""),
        lines.next().unwrap_or(""),
        lines.next().unwrap_or(""),
    );
    // Git before 2.31 doesn't know --path-format and echoes it back, which
    // would shift every path by a line
    if git_dir.is_empty() || git_dir.starts_with("--") || git_dir == common_dir {
        return branch;
    }
    branch.worktree = true;
    // The worktree root's folder name, not the git dir's basename: that one
    // goes stale after `git worktree move` and gains suffixes on collisions.
    let folder = toplevel.rsplit('/').next().unwrap_or("");
    if !folder.is_empty() && !folder_matches_branch(folder, &branch.name, common_dir) {
        branch.folder = Some(folder.to_owned());
    }
    let checkout = repo_path(common_dir);
    branch.project = (!repo_name(common_dir).is_empty() && !toplevel.is_empty()).then(|| Project {
        checkout: checkout.to_owned(),
        worktree_root: toplevel.to_owned(),
    });
    branch
}

/// Folder spellings that carry nothing the branch doesn't:
///   - the branch with slashes flattened (fix/tpm -> fix-tpm)
///   - Claude Code's .claude/worktrees/<name> on branch worktree-<name>
///   - a sibling folder prefixed with the repo name (myrepo-fix-tpm)
///
/// A collision suffix (fix-tpm-2) deliberately doesn't match: it's what tells
/// two worktrees on the same branch apart.
fn folder_matches_branch(folder: &str, branch: &str, common_dir: &str) -> bool {
    let flat = branch.replace('/', "-");
    folder == flat
        || folder == branch.strip_prefix("worktree-").unwrap_or(branch)
        || folder == format!("{}-{flat}", repo_name(common_dir))
}

/// The main checkout's folder name, from the common dir it owns.
fn repo_name(common_dir: &str) -> &str {
    let path = repo_path(common_dir);
    path.rsplit('/').next().unwrap_or(path)
}

/// The main checkout's path, from the common dir it owns: /work/app for
/// /work/app/.git, for a bare /work/app.git, and for a bare repo in a hidden
/// folder beside its worktrees (/work/app/.bare). Only a bare repo loses
/// `.git`, so a checkout in /work/app.git keeps its folder's name.
fn repo_path(common_dir: &str) -> &str {
    if let Some(checkout) = common_dir.strip_suffix("/.git") {
        return checkout;
    }
    match common_dir.rsplit_once('/') {
        // At the root (/.bare) that leaves no name, and `dir` falls back
        Some((parent, name)) if name.starts_with('.') => parent,
        _ => common_dir.strip_suffix(".git").unwrap_or(common_dir),
    }
}

#[derive(Clone, Copy)]
pub struct Diff {
    pub added: u64,
    pub removed: u64,
    /// Untracked lines hit UNTRACKED_LINE_CAP; `added` is a lower bound.
    pub capped: bool,
}

/// Uncommitted changes against HEAD plus untracked files. A binary file
/// counts as one line added or removed. Discard partial counts on timeout.
pub fn diff(cwd: &str) -> Option<Diff> {
    // Against HEAD, so in a repo with no commits these fail and print
    // nothing; the -- keeps git from reading HEAD as a path when it isn't a
    // revision. Binary files show in --numstat as "-".
    let binary = |filter: &str| -> Result<u64> {
        let out = git_stdout(cwd, &["diff", filter, "--numstat", "HEAD", "--"])?;
        Ok(out
            .split(|&b| b == b'\n')
            .filter(|l| l.starts_with(b"-"))
            .count() as u64)
    };
    let (stat, binary_added, binary_removed, listing) = thread::scope(|s| {
        let stat = s.spawn(|| git_stdout(cwd, &["diff", "--shortstat", "HEAD", "--"]));
        let added = s.spawn(|| binary("--diff-filter=AM"));
        let removed = s.spawn(|| binary("--diff-filter=D"));
        let listing = git_stdout(cwd, &["ls-files", "--others", "--exclude-standard", "-z"]);
        Some((
            stat.join().unwrap().ok()?,
            added.join().unwrap().ok()?,
            removed.join().unwrap().ok()?,
            listing.ok()?,
        ))
    })?;
    let (added, removed) = parse_shortstat(&String::from_utf8_lossy(&stat));
    let mut d = Diff {
        added: added + binary_added,
        removed: removed + binary_removed,
        capped: false,
    };
    add_untracked(&mut d, cwd, &listing, DEADLINE.get().copied())?;
    Some(d)
}

/// Count the untracked files in `listing` into `d`. None past the deadline:
/// a partial count would look like the real one.
fn add_untracked(d: &mut Diff, cwd: &str, listing: &[u8], deadline: Option<Instant>) -> Option<()> {
    let mut lines = 0;
    for rel in listing.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return None;
        }
        let path = Path::new(cwd).join(OsStr::from_bytes(rel));
        // An empty or unreadable file has no text lines to count, so it
        // counts as one, the same as a binary file
        match count_text_lines(&path, (UNTRACKED_LINE_CAP + 1).saturating_sub(lines)) {
            Some(n) => lines += n,
            None => d.added += 1,
        }
    }
    if lines > UNTRACKED_LINE_CAP {
        d.capped = true;
        lines = UNTRACKED_LINE_CAP;
    }
    d.added += lines;
    Some(())
}

/// Lines in a text file, counting an unterminated last line, and stopping
/// once past `budget`. None for a binary, empty, or unreadable file.
fn count_text_lines(path: &Path, budget: u64) -> Option<u64> {
    // Only regular files (through a symlink, as grep reads them): opening a
    // FIFO would block until a writer appears
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    // A file can be replaced by a FIFO between metadata and open.
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut head = Vec::new();
    file.by_ref()
        .take(BINARY_SNIFF_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    if head.is_empty() || head.contains(&0) {
        return None;
    }
    let mut newlines = memchr::memchr_iter(b'\n', &head).count() as u64;
    let mut last = *head.last()?;
    let mut buf = [0u8; 64 * 1024];
    while newlines <= budget {
        let n = match file.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        newlines += memchr::memchr_iter(b'\n', &buf[..n]).count() as u64;
        last = buf[n - 1];
    }
    Some(newlines + u64::from(last != b'\n'))
}

fn parse_shortstat(stat: &str) -> (u64, u64) {
    let count = |word: &str| {
        stat.split(',')
            .find(|part| part.contains(word))
            .and_then(|part| part.split_whitespace().next()?.parse().ok())
            .unwrap_or(0)
    };
    (count("insertion"), count("deletion"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hung_git_gives_up_at_the_timeout() {
        // A shell alias stands in for a git that never returns
        let started = std::time::Instant::now();
        let out = git_stdout_within(
            ".",
            &["-c", "alias.hang=!sleep 5; echo late", "hang"],
            Some(Duration::from_millis(300)),
        );
        assert_eq!(out.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(3));
        // Within the limit, output arrives as usual
        let out = git_stdout_within(
            ".",
            &["-c", "alias.quick=!echo done", "quick"],
            Some(Duration::from_secs(5)),
        );
        assert_eq!(out.unwrap(), b"done\n");
    }

    #[test]
    fn shortstat() {
        assert_eq!(
            parse_shortstat(" 2 files changed, 12 insertions(+), 3 deletions(-)"),
            (12, 3)
        );
        assert_eq!(parse_shortstat(" 1 file changed, 1 deletion(-)"), (0, 1));
        assert_eq!(parse_shortstat(""), (0, 0));
    }

    #[test]
    fn repo_names() {
        assert_eq!(repo_name("/work/app/.git"), "app");
        assert_eq!(repo_name("/work/app.git"), "app");
        assert_eq!(repo_name("/work/app.git/.git"), "app.git");
        assert_eq!(repo_name("/work/app/.bare"), "app");
        assert_eq!(repo_name("/work/.cache/app.git"), "app");
        assert_eq!(repo_name("/.bare"), "");
        assert_eq!(repo_path("/work/app.git"), "/work/app");
    }

    #[test]
    fn project_contains() {
        let p = Project {
            checkout: "/work/app".into(),
            worktree_root: "/work/app/.worktrees/fix".into(),
        };
        assert!(p.contains("/work/app/.worktrees/fix"));
        assert!(p.contains("/work/app/.worktrees/fix/"));
        assert!(p.contains("/work/app/.worktrees/fix/src"));
        assert!(!p.contains("/work/app/.worktrees/fix2"));
        assert!(!p.contains("/work/app"));
    }

    #[test]
    fn folder_spellings() {
        assert!(folder_matches_branch(
            "fix-tpm",
            "fix/tpm",
            "/r/myrepo/.git"
        ));
        assert!(folder_matches_branch(
            "foo",
            "worktree-foo",
            "/r/myrepo/.git"
        ));
        assert!(folder_matches_branch(
            "myrepo-fix-tpm",
            "fix/tpm",
            "/r/myrepo/.git"
        ));
        assert!(!folder_matches_branch(
            "fix-tpm-2",
            "fix/tpm",
            "/r/myrepo/.git"
        ));
    }

    #[test]
    fn untracked_count_stops_at_the_deadline() {
        let count = |deadline| {
            let mut d = Diff {
                added: 1,
                removed: 0,
                capped: false,
            };
            add_untracked(&mut d, "/nonexistent", b"a\0b\0", deadline).map(|()| d.added)
        };
        assert_eq!(count(None), Some(3));
        assert_eq!(count(Some(Instant::now())), None);
    }
}
