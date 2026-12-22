//! Never wait for Git on the MCP reader. A cold workspace gets the non-Git
//! fields right away. Later reads use the last completed scan during a refresh.

use std::collections::HashMap;
use std::io;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::Names;
use crate::status::Repo;

const REFRESH: Duration = Duration::from_secs(5);
/// While Codex waits for you, scan as often as an idle Claude Code redraws:
/// a scan every few seconds adds up in a large repo.
const REFRESH_IDLE: Duration = Duration::from_secs(30);
const MAX_WORKSPACES: usize = 8;

#[derive(Default)]
pub(super) struct Repos(HashMap<String, Entry>);

struct Entry {
    repo: Repo,
    last_read: Instant,
    started: Option<Instant>,
    idle: bool,
    job: Option<JoinHandle<io::Result<Repo>>>,
}

impl Repos {
    pub(super) fn get(&mut self, cwd: &str, idle: bool, dir: bool, hide: &Names) -> Option<&Repo> {
        if !Repo::needed(cwd, hide) {
            return None;
        }
        let now = Instant::now();
        // Bound both retained results and workers, even if Git hangs.
        if self.0.len() >= MAX_WORKSPACES && !self.0.contains_key(cwd) {
            let oldest = self
                .0
                .iter()
                .filter(|(_, e)| e.job.as_ref().is_none_or(JoinHandle::is_finished))
                .min_by_key(|(_, e)| e.last_read)?
                .0
                .clone();
            self.0.remove(&oldest);
        }
        let entry = self.0.entry(cwd.to_owned()).or_insert_with(|| Entry {
            repo: Repo::default(),
            last_read: now,
            started: None,
            idle,
            job: None,
        });
        entry.last_read = now;
        // Codex just finished or started: scan again now, after any scan
        // under way, which may have missed the last edits
        if entry.idle != idle {
            entry.idle = idle;
            entry.started = None;
        }
        if let Some(job) = entry.job.take_if(|j| j.is_finished())
            // Without the branch the scan says nothing: keep the last one
            && let Ok(Ok(mut repo)) = job.join()
        {
            // Nor does a timed-out diff or commit count mean there are none
            if let (Some(old), Some(new)) = (&entry.repo.branch, &repo.branch)
                && old.name == new.name
                && old.detached == new.detached
            {
                repo.diff = repo.diff.or(entry.repo.diff);
                if repo.ahead_behind_failed {
                    repo.ahead_behind = entry.repo.ahead_behind;
                }
            }
            entry.repo = repo;
        }
        let refresh = if idle { REFRESH_IDLE } else { REFRESH };
        if entry.job.is_none()
            && entry
                .started
                .is_none_or(|t| now.duration_since(t) >= refresh)
        {
            entry.started = Some(now);
            let cwd = cwd.to_owned();
            let hide = hide.clone();
            entry.job = thread::Builder::new()
                .spawn(move || Repo::read(&cwd, dir.then_some(cwd.as_str()), &hide))
                .ok();
        }
        Some(&entry.repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn no_scan_when_all_git_indicators_are_hidden() {
        let mut cache = Repos::default();
        let hide = Names("branch,diff,pr".into());
        assert!(cache.get("/repo", false, false, &hide).is_none());
        assert!(cache.0.is_empty());
    }

    #[test]
    fn cold_scan_evicts_the_oldest_idle_workspace() {
        let mut cache = Repos::default();
        let now = Instant::now();
        for n in 0..MAX_WORKSPACES {
            cache.0.insert(
                n.to_string(),
                Entry {
                    repo: Repo::default(),
                    last_read: now - Duration::from_secs(n as u64),
                    started: Some(now),
                    idle: false,
                    job: None,
                },
            );
        }
        let busy = (MAX_WORKSPACES - 1).to_string();
        let (tx, rx) = mpsc::channel();
        cache.0.get_mut(&busy).unwrap().job = Some(thread::spawn(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
            Ok(Repo::default())
        }));
        let hide = Names("diff,pr".into());
        assert!(
            cache
                .get(".", false, false, &hide)
                .unwrap()
                .branch
                .is_none()
        );
        assert_eq!(cache.0.len(), MAX_WORKSPACES);
        assert!(!cache.0.contains_key(&(MAX_WORKSPACES - 2).to_string()));
        tx.send(()).unwrap();
        for key in [busy.as_str(), "."] {
            cache
                .0
                .remove(key)
                .unwrap()
                .job
                .unwrap()
                .join()
                .unwrap()
                .unwrap();
        }
    }

    #[test]
    fn refresh_serves_previous_result_and_reuses_completed_scan() {
        let branch = || crate::git::Branch {
            name: "feature".into(),
            detached: false,
            worktree: false,
            folder: None,
            project: None,
        };
        let mut cache = Repos::default();
        let hide = Names::default();
        let (tx, rx) = mpsc::channel();
        let job = thread::spawn(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
            Ok(Repo {
                branch: Some(branch()),
                ahead_behind: Some((2, 0)),
                ..Repo::default()
            })
        });
        cache.0.insert(
            "/repo".into(),
            Entry {
                repo: Repo {
                    branch: Some(branch()),
                    diff: Some(crate::git::Diff {
                        added: 7,
                        removed: 0,
                        capped: false,
                    }),
                    ahead_behind: Some((1, 0)),
                    ..Repo::default()
                },
                last_read: Instant::now(),
                started: Some(Instant::now()),
                idle: false,
                job: Some(job),
            },
        );
        assert_eq!(
            cache
                .get("/repo", false, false, &hide)
                .unwrap()
                .ahead_behind,
            Some((1, 0))
        );
        tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !cache.0["/repo"].job.as_ref().unwrap().is_finished() {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        for _ in 0..2 {
            assert_eq!(
                cache
                    .get("/repo", false, false, &hide)
                    .unwrap()
                    .ahead_behind,
                Some((2, 0))
            );
            assert!(cache.0["/repo"].job.is_none());
            assert_eq!(cache.0["/repo"].repo.diff.unwrap().added, 7);
        }
    }

    #[test]
    fn timed_out_git_keeps_the_last_result() {
        let repo = |name: &str, ahead_behind, failed| Repo {
            branch: Some(crate::git::Branch {
                name: name.into(),
                detached: false,
                worktree: false,
                folder: None,
                project: None,
            }),
            ahead_behind,
            ahead_behind_failed: failed,
            ..Repo::default()
        };
        // What one scan leaves behind, over a branch with 1 commit to push
        let after = |scan: io::Result<Repo>| {
            let mut cache = Repos::default();
            let job = thread::spawn(|| scan);
            while !job.is_finished() {
                thread::yield_now();
            }
            cache.0.insert(
                "/repo".into(),
                Entry {
                    repo: repo("feature", Some((1, 0)), false),
                    last_read: Instant::now(),
                    started: Some(Instant::now()),
                    idle: false,
                    job: Some(job),
                },
            );
            let hide = Names::default();
            let shown = cache.get("/repo", false, false, &hide).unwrap();
            let name = shown.branch.as_ref().map(|b| b.name.clone());
            (name.unwrap_or_default(), shown.ahead_behind)
        };
        let feature = |ahead_behind| ("feature".to_owned(), ahead_behind);
        let timed_out = io::Error::from(io::ErrorKind::TimedOut);
        assert_eq!(after(Err(timed_out)), feature(Some((1, 0))));
        assert_eq!(
            after(Ok(repo("feature", None, true))),
            feature(Some((1, 0)))
        );
        // Its upstream is gone, or it's another branch
        assert_eq!(after(Ok(repo("feature", None, false))), feature(None));
        assert_eq!(
            after(Ok(repo("other", None, true))),
            ("other".to_owned(), None)
        );
        // Not a repo any more
        assert_eq!(after(Ok(Repo::default())), (String::new(), None));
    }

    #[test]
    fn idle_scans_less_often_but_at_once_when_codex_stops() {
        // Whether a read starts a scan, `ago` seconds after the last one
        let scans = |ago, was_idle, idle| {
            let mut cache = Repos::default();
            let now = Instant::now();
            cache.0.insert(
                ".".into(),
                Entry {
                    repo: Repo::default(),
                    last_read: now,
                    started: Some(now - Duration::from_secs(ago)),
                    idle: was_idle,
                    job: None,
                },
            );
            cache.get(".", idle, false, &Names("diff,pr".into()));
            let job = cache.0.remove(".").unwrap().job;
            job.is_some_and(|j| j.join().is_ok())
        };
        assert!(!scans(4, false, false));
        assert!(scans(6, false, false));
        assert!(!scans(6, true, true));
        assert!(scans(31, true, true));
        assert!(scans(1, false, true));
        assert!(scans(1, true, false));
    }
}
