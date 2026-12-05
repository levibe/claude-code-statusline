//! The branch's pull request and its CI state, from `gh`.
//!
//! `gh pr view` takes about a second, so a run never waits for it: it reads
//! the last result from a cache file and, when that's stale, starts a
//! detached copy of itself to refresh it. The PR is the one in Claude Code's
//! payload when it's this branch's (Claude Code keeps a session's PR after a
//! branch switch), else whatever `gh` finds for the branch, which includes a
//! merged PR once the payload drops it.

use std::env;
use std::fs::{self, File};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

pub const BACKGROUND_FLAG: &str = "--background-pr";
/// Cache key for the PR number the refresh was asked about (null for the
/// branch's own), next to gh's fields.
const ASKED: &str = "asked";
const FIELDS: &str =
    "number,url,state,headRefName,isDraft,mergeable,reviewDecision,statusCheckRollup";
/// Refresh sooner while something is still settling.
const TTL_SETTLED: Duration = Duration::from_secs(60);
const TTL_PENDING: Duration = Duration::from_secs(20);

pub enum Tone {
    Running,
    Failed,
    Attention,
    Ready,
    Merged,
    Draft,
}

pub struct Status {
    pub number: i64,
    pub tone: Tone,
    pub reason: String,
    pub link: String,
}

/// The PR status for `branch` in `cwd`, from the cache; starts a refresh in
/// the background when the cache is stale or about a different PR.
pub fn status(cwd: &str, branch: &str, payload_pr: Option<i64>) -> Option<Status> {
    let path = cache_path(cwd, branch)?;
    let cached = fs::read(&path).ok();
    let json: Value = cached
        .as_deref()
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or(Value::Null);
    let status = parse(&json);

    let age = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    let ttl = match status {
        Some(Status {
            tone: Tone::Running,
            ..
        }) => TTL_PENDING,
        _ => TTL_SETTLED,
    };
    // The cache records which PR it was asked about; when the payload names
    // another, refresh at once, but not again while that's in flight
    let asked = json.get(ASKED).and_then(Value::as_i64);
    let new_question = payload_pr != asked;
    if age.is_none_or(|a| a >= ttl || (new_question && a >= Duration::from_secs(5))) {
        spawn_refresh(cwd, branch, payload_pr, &path);
    }
    let other_pr = matches!((payload_pr, &status), (Some(n), Some(s)) if s.number != n);
    // Merged and closed PRs drop out of the payload, so a cached open PR
    // that isn't the payload's is stale
    status.filter(|s| !other_pr || matches!(s.tone, Tone::Merged))
}

/// Run by the detached child: look the PR up and write the cache.
pub fn refresh(cwd: &str, branch: &str, number: &str, path: &str) {
    let asked: Option<i64> = number.parse().ok();
    let mut found = view(cwd, number);
    // The payload's PR can be another branch's; ask gh about this branch's
    let head = |v: &Value| {
        v.get("headRefName")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if asked.is_some() && matches!(&found, Ok(v) if head(v).as_deref() != Some(branch)) {
        found = view(cwd, "");
    }
    let mut body = match found {
        Ok(v) => v,
        Err(Lookup::NoPr) => Value::Object(Default::default()),
        Err(Lookup::Failed) => {
            // A failed lookup (network, auth) keeps the last answer to the
            // same question; the claim already pushed the next try a TTL out
            let kept = fs::read(path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .is_some_and(|v| v.get(ASKED).and_then(Value::as_i64) == asked);
            if kept {
                return;
            }
            Value::Object(Default::default())
        }
    };
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    obj.insert(ASKED.to_owned(), asked.into());
    let tmp = format!("{path}.tmp{}", std::process::id());
    if fs::write(&tmp, body.to_string()).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

enum Lookup {
    /// gh answered: the branch has no PR
    NoPr,
    /// No gh, no network, no access, or an answer that isn't JSON
    Failed,
}

fn view(cwd: &str, number: &str) -> Result<Value, Lookup> {
    let mut cmd = Command::new("gh");
    cmd.args(["pr", "view"]);
    if !number.is_empty() {
        cmd.arg(number);
    }
    let out = cmd
        .args(["--json", FIELDS])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| Lookup::Failed)?;
    if !out.status.success() {
        let no_pr = String::from_utf8_lossy(&out.stderr).contains("no pull requests found");
        return Err(if no_pr { Lookup::NoPr } else { Lookup::Failed });
    }
    serde_json::from_slice(&out.stdout).map_err(|_| Lookup::Failed)
}

fn spawn_refresh(cwd: &str, branch: &str, payload_pr: Option<i64>, path: &Path) {
    // Claim the refresh by touching the cache, so the runs that follow find
    // it fresh and don't start their own
    let claimed = File::options()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|f| f.set_modified(SystemTime::now()));
    if claimed.is_err() {
        return;
    }
    let Ok(exe) = env::current_exe() else { return };
    let _ = Command::new(exe)
        .arg(BACKGROUND_FLAG)
        .arg(cwd)
        .arg(branch)
        .arg(payload_pr.map(|n| n.to_string()).unwrap_or_default())
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}

fn cache_path(cwd: &str, branch: &str) -> Option<PathBuf> {
    let dir = crate::update::cache_dir()?.join("pr");
    fs::create_dir_all(&dir).ok()?;
    let mut h = Sha256::new();
    h.update(cwd.as_bytes());
    h.update([0]);
    h.update(branch.as_bytes());
    let key: String = h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Some(dir.join(key))
}

fn parse(pr: &Value) -> Option<Status> {
    let number = pr.get("number")?.as_i64()?;
    let url = pr.get("url")?.as_str()?.to_owned();
    let field = |k: &str| pr.get(k).and_then(Value::as_str).unwrap_or("");
    let status = |tone, reason: &str, link: &str| {
        Some(Status {
            number,
            tone,
            reason: reason.to_owned(),
            link: link.to_owned(),
        })
    };
    let checks_url = format!("{url}/checks");

    match field("state") {
        "MERGED" => return status(Tone::Merged, "merged", &url),
        "OPEN" => {}
        _ => return None,
    }

    // CheckRun has status/conclusion, a commit StatusContext has state
    let (mut total, mut pending) = (0, 0);
    let mut failed: Vec<(&str, &str)> = Vec::new();
    for c in pr
        .get("statusCheckRollup")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("");
        total += 1;
        let (name, link) = if s("__typename") == "StatusContext" {
            (s("context"), s("targetUrl"))
        } else {
            (s("name"), s("detailsUrl"))
        };
        let state = if s("__typename") == "StatusContext" {
            s("state")
        } else {
            ""
        };
        if matches!(state, "PENDING" | "EXPECTED")
            || (state.is_empty() && s("status") != "COMPLETED")
        {
            pending += 1;
        } else if matches!(state, "FAILURE" | "ERROR")
            || matches!(
                s("conclusion"),
                "FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED"
            )
        {
            failed.push((name, link));
        }
    }

    match failed.as_slice() {
        [] => {}
        [(name, link)] => {
            let name = crate::render::middle_truncate(name);
            let link = if link.is_empty() { &checks_url } else { *link };
            return status(Tone::Failed, &format!("{name} failed"), link);
        }
        many => {
            return status(
                Tone::Failed,
                &format!("{} checks failed", many.len()),
                &checks_url,
            );
        }
    }
    if field("mergeable") == "CONFLICTING" {
        return status(Tone::Attention, "merge conflict", &url);
    }
    if field("reviewDecision") == "CHANGES_REQUESTED" {
        return status(Tone::Attention, "changes requested", &url);
    }
    if pending > 0 {
        let reason = format!("checks running {}/{total}", total - pending);
        return status(Tone::Running, &reason, &checks_url);
    }
    if pr.get("isDraft").and_then(Value::as_bool) == Some(true) {
        return status(Tone::Draft, "draft", &url);
    }
    if field("reviewDecision") == "REVIEW_REQUIRED" {
        return status(Tone::Running, "awaiting review", &url);
    }
    status(Tone::Ready, "ready to merge", &url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reason(v: Value) -> Option<String> {
        parse(&v).map(|s| s.reason)
    }

    #[test]
    fn states() {
        let base = |extra: Value| {
            let mut v = json!({"number": 57, "url": "https://github.com/o/r/pull/57", "state": "OPEN", "mergeable": "MERGEABLE", "statusCheckRollup": []});
            v.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            v
        };
        assert_eq!(reason(json!({})), None);
        assert_eq!(reason(base(json!({"state": "CLOSED"}))), None);
        assert_eq!(reason(base(json!({"state": "MERGED"}))).unwrap(), "merged");
        assert_eq!(reason(base(json!({}))).unwrap(), "ready to merge");
        assert_eq!(
            reason(base(json!({"mergeable": "CONFLICTING"}))).unwrap(),
            "merge conflict"
        );
        let checks = json!({"statusCheckRollup": [
            {"__typename": "CheckRun", "name": "test (ubuntu)", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://x/run/1"},
            {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "CANCELLED"},
            {"__typename": "StatusContext", "context": "CodeRabbit", "state": "PENDING"},
        ]});
        let s = parse(&base(checks)).unwrap();
        assert_eq!(s.reason, "test (ubuntu) failed");
        assert_eq!(s.link, "https://x/run/1");
        let running = json!({"statusCheckRollup": [
            {"__typename": "CheckRun", "name": "a", "status": "IN_PROGRESS"},
            {"__typename": "CheckRun", "name": "b", "status": "COMPLETED", "conclusion": "SKIPPED"},
        ]});
        assert_eq!(reason(base(running)).unwrap(), "checks running 1/2");
    }
}
