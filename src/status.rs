//! Resolve workspace and session data before laying out the footer.
//! The two hosts choose when to refresh Git and how to measure throughput.

use std::env;
use std::thread;
use std::time::SystemTime;

use crate::limits::RateWindow;
use crate::{Names, Settings, git, input, limits, pr, session};

#[derive(Default)]
pub struct StatusSnapshot {
    pub name: Option<String>,
    pub host: Option<String>,
    pub dir: Option<String>,
    pub branch: Option<BranchLabel>,
    pub diff: Option<git::Diff>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub speed: Option<&'static str>,
    pub context: Option<i64>,
    pub tpm: i64,
    pub cost_cents: i64,
    pub pr: Option<pr::Status>,
    pub limits: Vec<VisibleLimit>,
    pub cache: Option<PromptCache>,
    pub update: Option<&'static str>,
}

pub struct BranchLabel {
    pub worktree: bool,
    pub name: String,
    pub folder: Option<String>,
    pub ahead_behind: Option<(u64, u64)>,
}

pub struct VisibleLimit {
    pub label: &'static str,
    pub percent: i64,
    pub remaining: Option<i64>,
}

pub struct PromptCache {
    pub warm: bool,
    pub remaining: i64,
}

pub fn seconds(now: SystemTime) -> i64 {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub fn millis(now: SystemTime) -> i64 {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl StatusSnapshot {
    /// Drop what settings hide that the hosts collect anyway, so the layout
    /// draws whatever is left.
    pub fn keep_visible(&mut self, settings: &Settings) {
        let hide = &settings.hide;
        if hide.has("model") {
            self.model = None;
        }
        if hide.has("context") {
            self.context = None;
        }
        if hide.has("cache") {
            self.cache = None;
        }
        if !settings.opted_in("effort") {
            self.effort = None;
        }
        if !settings.opted_in("fast") {
            self.speed = None;
        }
        if !settings.opted_in("cost") {
            self.cost_cents = 0;
        }
    }

    pub fn collect_repo(
        &mut self,
        repo: &Repo,
        settings: &Settings,
        cwd: &str,
        start: &str,
        lookup: pr::Request,
    ) {
        if settings.opted_in("dir") {
            // Until a scan finishes, the name the path alone gives
            self.dir = repo.dir.clone().or_else(|| dir_name(start, None));
        }
        let Some(b) = &repo.branch else { return };
        if !settings.hide.has("branch") {
            self.branch = Some(BranchLabel {
                worktree: b.worktree,
                name: b.name.clone(),
                folder: b.folder.clone(),
                ahead_behind: repo.ahead_behind,
            });
        }
        self.diff = repo.diff;
        if !settings.hide.has("pr") && !b.detached {
            self.pr = pr::status(cwd, &b.name, lookup);
        }
    }

    pub fn collect_limits(
        &mut self,
        settings: &Settings,
        session_id: &str,
        five_hour: Option<RateWindow>,
        seven_day: Option<RateWindow>,
        now: SystemTime,
    ) {
        if settings.hide.has("limits") || (five_hour.is_none() && seven_day.is_none()) {
            return;
        }
        let now = seconds(now);
        let usage = session::UsageState::load(&session::safe_id(session_id), now);
        for (label, window, length) in [
            ("5h", five_hour, limits::FIVE_HOUR_S),
            ("7d", seven_day, limits::SEVEN_DAY_S),
        ] {
            if let Some((percent, remaining)) = window
                .as_ref()
                .and_then(|w| limits::visible(w, length, usage.first_usage, now))
            {
                self.limits.push(VisibleLimit {
                    label,
                    percent,
                    remaining,
                });
            }
        }
        if !self.limits.is_empty() {
            usage.record_shown(now);
        }
    }
}

/// The folder `dir` names, given the starting directory. Git reports
/// physical paths, so the start and home are resolved before comparing.
fn dir_name(start: &str, branch: Option<&git::Branch>) -> Option<String> {
    let home = env::var("HOME").unwrap_or_default();
    let physical = |p: &str| {
        std::fs::canonicalize(p)
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned))
            .unwrap_or_else(|| p.to_owned())
    };
    match branch.and_then(|b| b.project.as_ref()) {
        Some(project) if project.contains(&physical(start)) => {
            input::folder(&project.checkout, &physical(&home))
        }
        _ => input::folder(start, &home),
    }
}

/// All the Git and filesystem work for one refresh, any of which can stall
/// on a network mount. Codex runs it in the background.
#[derive(Default)]
pub struct Repo {
    /// What `dir` shows, when asked for.
    pub dir: Option<String>,
    pub branch: Option<git::Branch>,
    pub diff: Option<git::Diff>,
    pub ahead_behind: Option<(u64, u64)>,
    /// Git couldn't finish counting, so `ahead_behind` says nothing.
    pub ahead_behind_failed: bool,
}

impl Repo {
    pub fn needed(cwd: &str, hide: &Names) -> bool {
        !cwd.is_empty() && ["branch", "diff", "pr"].iter().any(|n| !hide.has(n))
    }

    /// `start` is the folder `dir` names, or None when it's off. An error
    /// means git couldn't finish finding the branch.
    pub fn read(cwd: &str, start: Option<&str>, hide: &Names) -> std::io::Result<Self> {
        if !Self::needed(cwd, hide) {
            return Ok(Self::default());
        }
        thread::scope(|s| {
            let diff = (!hide.has("diff")).then(|| s.spawn(|| git::diff(cwd)));
            let ahead = (!hide.has("branch")).then(|| s.spawn(|| git::ahead_behind(cwd)));
            let branch = git::branch(cwd, !hide.has("branch"))?;
            let ahead = ahead.map(|h| h.join().unwrap()).transpose();
            Ok(Self {
                dir: start.and_then(|s| dir_name(s, branch.as_ref())),
                branch,
                diff: diff.and_then(|h| h.join().ok()).flatten(),
                ahead_behind_failed: ahead.is_err(),
                ahead_behind: ahead.ok().flatten().flatten(),
            })
        })
    }
}
