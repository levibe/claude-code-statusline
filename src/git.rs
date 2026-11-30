//! Branch, worktree, and uncommitted diff, read with the git CLI.
//!
//! Every call passes --no-optional-locks so a statusline refresh never
//! contends for the index lock with the user's own git commands. Calls that
//! don't depend on each other run at once, so a refresh waits for the
//! slowest one rather than their sum.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

/// Untracked text lines are counted up to this many, then shown with a ⚠.
const UNTRACKED_LINE_CAP: u64 = 10_000;
/// Bytes inspected for a NUL when deciding whether a file is binary (git's
/// own heuristic, so untracked files are judged the way tracked ones are).
const BINARY_SNIFF_BYTES: u64 = 8000;

fn git_raw(cwd: &str, args: &[&str]) -> Option<(bool, Vec<u8>)> {
    let out = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some((out.status.success(), out.stdout))
}

/// stdout with trailing newlines removed, whatever the exit status (like a
/// shell `$(…)`): `rev-parse --abbrev-ref HEAD` in an empty repo fails but
/// still prints HEAD.
fn git(cwd: &str, args: &[&str]) -> String {
    let stdout = git_raw(cwd, args).map(|(_, out)| out).unwrap_or_default();
    String::from_utf8_lossy(&stdout)
        .trim_end_matches('\n')
        .to_owned()
}

pub struct Branch {
    pub name: String,
    /// cwd is in a linked worktree rather than the main checkout.
    pub worktree: bool,
    /// (worktree folder, branch), both middle-truncated, when the folder name
    /// says something the branch doesn't.
    pub pair: Option<(String, String)>,
}

/// The current branch, a short SHA on detached HEAD, or the symbolic ref in a
/// repo with no commits. None outside a repo.
pub fn branch(cwd: &str, detect_worktree: bool) -> Option<Branch> {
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
        let branch = name(cwd)?;
        let paths = paths.and_then(|h| h.join().ok());
        Some(with_worktree(branch, paths.as_deref()))
    })
}

fn name(cwd: &str) -> Option<Branch> {
    let mut name = git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"]);
    if name == "HEAD" {
        name = git(cwd, &["rev-parse", "--short", "HEAD"]);
    }
    if name.is_empty() {
        name = git(cwd, &["symbolic-ref", "--short", "HEAD"]);
    }
    if name.is_empty() {
        return None;
    }
    Some(Branch {
        name,
        worktree: false,
        pair: None,
    })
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
        branch.pair = Some((middle_truncate(folder), middle_truncate(&branch.name)));
    }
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
    let repo = common_dir.strip_suffix("/.git").unwrap_or(common_dir);
    let repo = repo.rsplit('/').next().unwrap_or(repo);
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    folder == flat
        || folder == branch.strip_prefix("worktree-").unwrap_or(branch)
        || folder == format!("{repo}-{flat}")
}

/// Past 19 characters, keep 9 per side around an ellipsis, so a full ticket
/// id (PRO-14555) survives the cut and so does a collision suffix.
pub fn middle_truncate(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 20 {
        return s.to_owned();
    }
    let head: String = chars[..9].iter().collect();
    let tail: String = chars[chars.len() - 9..].iter().collect();
    format!("{head}…{tail}")
}

#[derive(Default)]
pub struct Diff {
    pub added: u64,
    pub removed: u64,
    /// Untracked lines hit UNTRACKED_LINE_CAP; `added` is a lower bound.
    pub capped: bool,
}

/// Uncommitted changes against HEAD plus untracked files. A binary file
/// counts as one line added or removed.
pub fn diff(cwd: &str) -> Diff {
    // Against HEAD, so in a repo with no commits these fail and print
    // nothing; the -- keeps git from reading HEAD as a path when it isn't a
    // revision. Binary files show in --numstat as "-".
    let binary = |filter: &str| {
        git(cwd, &["diff", filter, "--numstat", "HEAD", "--"])
            .lines()
            .filter(|l| l.starts_with('-'))
            .count() as u64
    };
    let (stat, binary_added, binary_removed, listing) = thread::scope(|s| {
        let stat = s.spawn(|| git(cwd, &["diff", "--shortstat", "HEAD", "--"]));
        let added = s.spawn(|| binary("--diff-filter=AM"));
        let removed = s.spawn(|| binary("--diff-filter=D"));
        let listing = git_raw(cwd, &["ls-files", "--others", "--exclude-standard", "-z"])
            .map(|(_, out)| out)
            .unwrap_or_default();
        (
            stat.join().unwrap_or_default(),
            added.join().unwrap_or(0),
            removed.join().unwrap_or(0),
            listing,
        )
    });
    let (added, removed) = parse_shortstat(&stat);
    let mut d = Diff {
        added: added + binary_added,
        removed: removed + binary_removed,
        capped: false,
    };
    let mut lines = 0;
    for rel in listing.split(|&b| b == 0).filter(|p| !p.is_empty()) {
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
    d
}

/// Lines in a text file, counting an unterminated last line, and stopping
/// once past `budget`. None for a binary, empty, or unreadable file.
fn count_text_lines(path: &Path, budget: u64) -> Option<u64> {
    // Only regular files (through a symlink, as grep reads them): opening a
    // FIFO would block until a writer appears
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut file = File::open(path).ok()?;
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
    fn shortstat() {
        assert_eq!(
            parse_shortstat(" 2 files changed, 12 insertions(+), 3 deletions(-)"),
            (12, 3)
        );
        assert_eq!(parse_shortstat(" 1 file changed, 1 deletion(-)"), (0, 1));
        assert_eq!(parse_shortstat(""), (0, 0));
    }

    #[test]
    fn truncation() {
        assert_eq!(middle_truncate("short"), "short");
        assert_eq!(
            middle_truncate("1234567890123456789"),
            "1234567890123456789"
        );
        assert_eq!(
            middle_truncate("PRO-14555-some-long-name"),
            "PRO-14555…long-name"
        );
        assert_eq!(middle_truncate("ééééééééééééééééééééé").chars().count(), 19);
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
}
