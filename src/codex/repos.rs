//! Never wait for Git on the MCP reader. A cold workspace gets the non-Git
//! fields right away. Later reads use the last completed scan during a refresh.

use std::collections::HashMap;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::Names;
use crate::status::Repo;

const REFRESH: Duration = Duration::from_secs(5);
const MAX_WORKSPACES: usize = 8;

#[derive(Default)]
pub(super) struct Repos(HashMap<String, Entry>);

struct Entry {
    repo: Repo,
    last_read: Instant,
    started: Option<Instant>,
    job: Option<JoinHandle<Repo>>,
}

impl Repos {
    pub(super) fn get(&mut self, cwd: &str, dir: bool, hide: &Names) -> Option<&Repo> {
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
            job: None,
        });
        entry.last_read = now;
        if let Some(job) = entry.job.take_if(|j| j.is_finished())
            && let Ok(mut repo) = job.join()
        {
            // A timed-out scan says nothing about whether the tree is clean.
            if repo.diff.is_none()
                && let (Some(old), Some(new)) = (&entry.repo.branch, &repo.branch)
                && old.name == new.name
                && old.detached == new.detached
            {
                repo.diff = entry.repo.diff;
            }
            entry.repo = repo;
        }
        if entry.job.is_none()
            && entry
                .started
                .is_none_or(|t| now.duration_since(t) >= REFRESH)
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
        assert!(cache.get("/repo", false, &hide).is_none());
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
                    job: None,
                },
            );
        }
        let busy = (MAX_WORKSPACES - 1).to_string();
        let (tx, rx) = mpsc::channel();
        cache.0.get_mut(&busy).unwrap().job = Some(thread::spawn(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
            Repo::default()
        }));
        let hide = Names("diff,pr".into());
        assert!(cache.get(".", false, &hide).unwrap().branch.is_none());
        assert_eq!(cache.0.len(), MAX_WORKSPACES);
        assert!(!cache.0.contains_key(&(MAX_WORKSPACES - 2).to_string()));
        tx.send(()).unwrap();
        for key in [busy.as_str(), "."] {
            cache.0.remove(key).unwrap().job.unwrap().join().unwrap();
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
            Repo {
                branch: Some(branch()),
                ahead_behind: Some((2, 0)),
                ..Repo::default()
            }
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
                job: Some(job),
            },
        );
        assert_eq!(
            cache.get("/repo", false, &hide).unwrap().ahead_behind,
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
                cache.get("/repo", false, &hide).unwrap().ahead_behind,
                Some((2, 0))
            );
            assert!(cache.0["/repo"].job.is_none());
            assert_eq!(cache.0["/repo"].repo.diff.unwrap().added, 7);
        }
    }
}
