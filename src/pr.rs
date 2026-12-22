//! The branch's pull request and its CI state, from `gh`.
//!
//! `gh pr view` takes about a second, so a run never waits for it: it reads
//! the last result from a cache file and, when that's stale, starts a
//! detached copy of itself to refresh it. The PR is the one in Claude Code's
//! payload when it's this branch's (Claude Code keeps a session's PR after a
//! branch switch), else whatever `gh` finds for the branch, which includes a
//! merged PR once the payload drops it.
//!
//! It asks with gh's active account, then with the other accounts signed in
//! to gh, and remembers the one that could see the repo. A token that can't
//! read checks (a fine-grained one without Checks access) gets the PR
//! without them.

use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The app asking. Each keeps its own cache, since they disagree about which
/// PR to look up, and its own refresh flag, since only Codex bounds Git.
#[derive(Clone, Copy, PartialEq)]
pub enum Host {
    Claude,
    Codex,
}

impl Host {
    /// The empty namespace preserves the original on-disk cache keys.
    fn namespace(self) -> &'static str {
        match self {
            Host::Claude => "",
            Host::Codex => "codex",
        }
    }

    pub fn refresh_flag(self) -> &'static str {
        match self {
            Host::Claude => "--background-pr",
            Host::Codex => "--background-codex-pr",
        }
    }

    pub fn from_refresh_flag(flag: &str) -> Option<Self> {
        [Host::Claude, Host::Codex]
            .into_iter()
            .find(|host| host.refresh_flag() == flag)
    }
}

pub struct Request {
    pub number: Option<i64>,
    pub host: Host,
}

/// The failed check's label when its name can't be shown.
pub const UNNAMED_CHECK: &str = "a check";

/// Cache key for the PR number the refresh was asked about (null for the
/// branch's own), next to gh's fields.
const ASKED: &str = "asked";
/// Cache key for the gh account that answered, when it isn't the active one.
const ACCOUNT: &str = "account";
/// mergeStateStatus is GitHub's own verdict on whether the PR can merge,
/// which the checks alone can't give (a cancelled required check).
const FIELDS: &str = "number,url,state,headRefName,isDraft,mergeable,reviewDecision,mergeStateStatus,statusCheckRollup";
/// For a token that can't read checks.
const FIELDS_NO_CHECKS: &str =
    "number,url,state,headRefName,isDraft,mergeable,reviewDecision,mergeStateStatus";
const TTL_SETTLED: Duration = Duration::from_secs(60);
/// Refresh sooner while checks run.
const TTL_PENDING: Duration = Duration::from_secs(20);
/// A gh call that hangs (a half-open network) is killed after this.
const GH_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the PR stands, most pressing first.
#[derive(Debug, PartialEq)]
pub enum State {
    /// One check failed: its name, made safe to print
    CheckFailed(String),
    ChecksFailed(usize),
    Conflict,
    ChangesRequested,
    Running {
        done: usize,
        total: usize,
    },
    Draft,
    AwaitingReview,
    /// Open, with checks gh couldn't read and nothing else to report
    Open,
    Ready,
    Merged,
}

pub struct Status {
    pub number: i64,
    pub state: State,
    /// Where you'd go next: the failing check, the checks, or the PR
    pub link: String,
}

/// The PR status for `branch` in `cwd`, from the cache; starts a refresh in
/// the background when the cache is stale or about a different PR.
pub fn status(cwd: &str, branch: &str, lookup: Request) -> Option<Status> {
    let payload_pr = lookup.number;
    let path = crate::update::cache_dir()?.join("pr").join(cache_key(
        cwd,
        branch,
        lookup.host.namespace(),
    ));
    let cache = read_cache(&path);
    let status = parse(&cache);

    let age = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    let running = matches!(
        status,
        Some(Status {
            state: State::Running { .. },
            ..
        })
    );
    let ttl = if running { TTL_PENDING } else { TTL_SETTLED };
    // The cache records which PR it was asked about; when the payload names
    // another, refresh at once, but not again while that's in flight
    let new_question = payload_pr != asked(&cache);
    if age.is_none_or(|a| a >= ttl || (new_question && a >= Duration::from_secs(5))) {
        spawn_refresh(cwd, branch, lookup, &path);
    }
    // Until that refresh answers, a cached open PR other than the payload's
    // is stale (merged and closed PRs drop out of the payload). An answer to
    // the payload's question stands, even when it's this branch's own PR
    // rather than the payload's
    let other_pr =
        new_question && matches!((payload_pr, &status), (Some(n), Some(s)) if s.number != n);
    status.filter(|s| !other_pr || s.state == State::Merged)
}

/// Run by the detached child: look the PR up and write the cache.
pub fn refresh(cwd: &str, branch: &str, number: &str, path: &str) {
    let path = Path::new(path);
    let asked_now: Option<i64> = number.parse().ok();
    let last = read_cache(path);
    // A PR's branch never changes: once the payload's PR has turned out to be
    // another branch's, ask about this branch's straight away
    let known_other = asked(&last) == asked_now
        && last
            .get("number")
            .and_then(Value::as_i64)
            .is_some_and(|n| Some(n) != asked_now);
    let number = asked_now.filter(|_| !known_other);

    // The account that answered last time, then gh's active one (None),
    // then the others; gh is asked for those only if it comes to that
    let remembered = last.get(ACCOUNT).and_then(Value::as_str).map(str::to_owned);
    let others = std::iter::once_with(other_accounts)
        .flatten()
        .filter(|a| Some(a) != remembered.as_ref())
        .map(Some);
    let candidates = remembered
        .iter()
        .cloned()
        .map(Some)
        .chain([None])
        .chain(others)
        .filter_map(|account| match account {
            None => Some((None, None)),
            Some(login) => token(&login).map(|t| (Some(login), Some(t))),
        });
    let mut answer = (Err(Lookup::Failed), None);
    for (account, token) in candidates {
        answer = (find(cwd, branch, number, token.as_deref()), account);
        if !matches!(answer.0, Err(Lookup::NoAccess)) {
            break;
        }
    }

    // gh answered for whatever is checked out; if that's no longer
    // `branch`, the answer isn't this cache's
    if crate::git::branch(cwd, false)
        .ok()
        .flatten()
        .is_none_or(|b| b.name != branch)
    {
        return;
    }

    let (found, account) = answer;
    // Remember the account only when it could see the repo
    let account = account.filter(|_| matches!(found, Ok(_) | Err(Lookup::NoPr)));
    let mut body = match found {
        Ok(v) => v,
        // A failed lookup (network, auth) keeps the last answer to the same
        // question; the claim already pushed the next try a TTL out
        Err(e) if !matches!(e, Lookup::NoPr) && !last.is_null() && asked(&last) == asked_now => {
            return;
        }
        Err(_) => json!({}),
    };
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    obj.insert(ASKED.to_owned(), asked_now.into());
    if let Some(account) = account {
        obj.insert(ACCOUNT.to_owned(), account.into());
    }
    crate::session::write_state(path, &body.to_string());
}

/// The cache's JSON, or null when it's missing, empty, or garbled.
fn read_cache(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

fn asked(cache: &Value) -> Option<i64> {
    cache.get(ASKED).and_then(Value::as_i64)
}

enum Lookup {
    /// gh answered: the branch has no PR
    NoPr,
    /// The account can't see the repo
    NoAccess,
    /// The token can't read the PR's checks
    NoChecks,
    /// No gh, no network, or an answer that isn't JSON
    Failed,
}

/// PR `number` when it's this branch's (the payload's can be another
/// branch's, or another repo's), else the one gh finds for the checkout.
/// gh finds that one through the branch's upstream, which can be named
/// differently, so the branch isn't passed to it by name.
fn find(
    cwd: &str,
    branch: &str,
    number: Option<i64>,
    token: Option<&str>,
) -> Result<Value, Lookup> {
    let head = |v: &Value| v.get("headRefName").and_then(Value::as_str) == Some(branch);
    match lookup(cwd, number, token) {
        Ok(v) if number.is_some() && !head(&v) => lookup(cwd, None, token),
        Err(Lookup::NoPr) if number.is_some() => lookup(cwd, None, token),
        found => found,
    }
}

fn lookup(cwd: &str, number: Option<i64>, token: Option<&str>) -> Result<Value, Lookup> {
    match view(cwd, number, token, FIELDS) {
        Err(Lookup::NoChecks) => view(cwd, number, token, FIELDS_NO_CHECKS),
        found => found,
    }
}

fn view(
    cwd: &str,
    number: Option<i64>,
    token: Option<&str>,
    fields: &str,
) -> Result<Value, Lookup> {
    let mut cmd = Command::new("gh");
    cmd.args(["pr", "view"]);
    if let Some(n) = number {
        cmd.arg(n.to_string());
    }
    if let Some(token) = token {
        cmd.env("GH_TOKEN", token);
    }
    cmd.args(["--json", fields]).current_dir(cwd);
    let out = crate::run::output_within(&mut cmd, GH_TIMEOUT).map_err(|_| Lookup::Failed)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(
            if err.contains("no pull requests found")
                || err.contains("Could not resolve to a PullRequest")
            {
                Lookup::NoPr
            } else if err.contains("Could not resolve to a Repository") || err.contains("HTTP 401")
            {
                // Can't see the repo, or the token expired: try the next account
                Lookup::NoAccess
            } else if err.contains("Resource not accessible") && err.contains("statusCheckRollup") {
                Lookup::NoChecks
            } else {
                Lookup::Failed
            },
        );
    }
    serde_json::from_slice(&out.stdout).map_err(|_| Lookup::Failed)
}

/// The accounts signed in to gh for github.com, other than the active one.
fn other_accounts() -> Vec<String> {
    let Ok(out) = crate::run::output_within(
        Command::new("gh").args(["auth", "status", "--json", "hosts"]),
        GH_TIMEOUT,
    ) else {
        return Vec::new();
    };
    let status: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    status
        .pointer("/hosts/github.com")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|a| a.get("active").and_then(Value::as_bool) != Some(true))
        .filter(|a| a.get("state").and_then(Value::as_str) == Some("success"))
        .filter_map(|a| a.get("login")?.as_str().map(str::to_owned))
        .collect()
}

fn token(login: &str) -> Option<String> {
    let out = crate::run::output_within(
        Command::new("gh").args(["auth", "token", "--hostname", "github.com", "--user", login]),
        GH_TIMEOUT,
    )
    .ok()?;
    let token = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !token.is_empty()).then_some(token)
}

fn spawn_refresh(cwd: &str, branch: &str, lookup: Request, path: &Path) {
    // Claim the refresh by touching the cache, so the runs that follow find
    // it fresh and don't start their own
    let claimed = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| File::options().create(true).append(true).open(path))
        .and_then(|f| f.set_modified(SystemTime::now()));
    let (Ok(()), Some(path)) = (claimed, path.to_str()) else {
        return;
    };
    let number = lookup.number.map(|n| n.to_string()).unwrap_or_default();
    crate::run::spawn_self([lookup.host.refresh_flag(), cwd, branch, &number, path]);
}

fn cache_key(cwd: &str, branch: &str, namespace: &str) -> String {
    let mut h = Sha256::new();
    h.update(cwd.as_bytes());
    h.update([0]);
    h.update(branch.as_bytes());
    if !namespace.is_empty() {
        h.update([0]);
        h.update(namespace.as_bytes());
    }
    crate::input::hex(&h.finalize()[..8])
}

fn parse(pr: &Value) -> Option<Status> {
    let number = pr.get("number")?.as_i64()?;
    let url = pr.get("url")?.as_str().filter(|u| is_link(u))?.to_owned();
    let field = |k: &str| pr.get(k).and_then(Value::as_str).unwrap_or("");
    let checks_url = format!("{url}/checks");
    let status = |state, link: &str| {
        Some(Status {
            number,
            state,
            link: link.to_owned(),
        })
    };

    match field("state") {
        "MERGED" => return status(State::Merged, &url),
        "OPEN" => {}
        _ => return None,
    }

    // CheckRun has status/conclusion, a commit StatusContext has state.
    // No statusCheckRollup at all means the token couldn't read the checks
    let checks = pr.get("statusCheckRollup").and_then(Value::as_array);
    let (mut total, mut pending) = (0, 0);
    let mut failed: Vec<(&str, &str)> = Vec::new();
    for c in checks.into_iter().flatten() {
        let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("");
        total += 1;
        let (name, link, state) = if s("__typename") == "StatusContext" {
            (s("context"), s("targetUrl"), s("state"))
        } else {
            (s("name"), s("detailsUrl"), "")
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
            // Check names and links are text anyone with a workflow can set
            let name = crate::input::printable(name).unwrap_or_else(|| UNNAMED_CHECK.to_owned());
            let link = if is_link(link) { *link } else { &checks_url };
            return status(State::CheckFailed(name), link);
        }
        many => return status(State::ChecksFailed(many.len()), &checks_url),
    }
    if field("mergeable") == "CONFLICTING" {
        return status(State::Conflict, &url);
    }
    if field("reviewDecision") == "CHANGES_REQUESTED" {
        return status(State::ChangesRequested, &url);
    }
    if pending > 0 {
        let done = total - pending;
        return status(State::Running { done, total }, &checks_url);
    }
    if pr.get("isDraft").and_then(Value::as_bool) == Some(true) {
        return status(State::Draft, &url);
    }
    if field("reviewDecision") == "REVIEW_REQUIRED" {
        return status(State::AwaitingReview, &url);
    }
    // Ready only when GitHub says it can merge: the checks can't say whether
    // one that was cancelled or never ran was required
    if !matches!(field("mergeStateStatus"), "CLEAN" | "HAS_HOOKS") {
        return status(State::Open, &url);
    }
    status(State::Ready, &url)
}

/// A web link safe to put in an OSC 8 hyperlink: nothing that could end the
/// escape sequence or start another.
fn is_link(s: &str) -> bool {
    s.starts_with("https://") && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/o/r/pull/57";

    #[test]
    fn codex_has_its_own_cache() {
        let claude = cache_key("/r", "main", "");
        let codex = cache_key("/r", "main", "codex");
        assert_ne!(claude, codex);
        // Claude Code's cache keeps the name it had before Codex support
        assert_eq!(claude, crate::input::hex(&Sha256::digest(b"/r\0main")[..8]));
    }

    fn merge(mut base: Value, extra: Value) -> Value {
        if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), extra) {
            base.extend(extra);
        }
        base
    }

    /// An open, mergeable PR #57 with `extra` merged in.
    fn pr(extra: Value) -> Value {
        let base = json!({"number": 57, "url": URL, "state": "OPEN", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN"});
        merge(base, extra)
    }

    fn state(v: Value) -> Option<State> {
        parse(&v).map(|s| s.state)
    }

    fn with_checks(checks: Value) -> Value {
        pr(json!({ "statusCheckRollup": checks }))
    }

    #[test]
    fn states() {
        assert_eq!(state(json!({})), None);
        assert_eq!(state(pr(json!({"state": "CLOSED"}))), None);
        assert_eq!(state(pr(json!({"state": "MERGED"}))), Some(State::Merged));
        assert_eq!(state(with_checks(json!([]))), Some(State::Ready));
        assert_eq!(
            state(pr(
                json!({"mergeable": "CONFLICTING", "statusCheckRollup": []})
            )),
            Some(State::Conflict)
        );
        let s = parse(&with_checks(json!([
            {"__typename": "CheckRun", "name": "test (ubuntu)", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://x/run/1"},
            {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "CANCELLED"},
            {"__typename": "StatusContext", "context": "CodeRabbit", "state": "PENDING"},
        ])))
        .unwrap();
        assert_eq!(s.state, State::CheckFailed("test (ubuntu)".to_owned()));
        assert_eq!(s.link, "https://x/run/1");
        let running = with_checks(json!([
            {"__typename": "CheckRun", "name": "a", "status": "IN_PROGRESS"},
            {"__typename": "CheckRun", "name": "b", "status": "COMPLETED", "conclusion": "SKIPPED"},
        ]));
        assert_eq!(state(running), Some(State::Running { done: 1, total: 2 }));
        // All checks passed but GitHub won't merge it (a cancelled required check)
        let cancelled = pr(json!({"mergeStateStatus": "BLOCKED", "statusCheckRollup": [
            {"__typename": "CheckRun", "name": "a", "status": "COMPLETED", "conclusion": "CANCELLED"},
        ]}));
        assert_eq!(state(cancelled), Some(State::Open));
    }

    #[test]
    fn untrusted_text() {
        // Check names and links come from workflows anyone can write
        let failed = |name: &str, url: &str| {
            parse(&with_checks(json!([
                {"__typename": "CheckRun", "name": name, "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": url},
            ])))
            .unwrap()
        };
        let s = failed("te\x1b]8;;x\x07st", "https://x/run/1\x07");
        assert_eq!(s.state, State::CheckFailed("te]8;;xst".to_owned()));
        assert_eq!(s.link, format!("{URL}/checks"));
        assert_eq!(
            failed("\x1b", "").state,
            State::CheckFailed("a check".to_owned())
        );
        assert!(parse(&pr(json!({"url": "https://x\x1b"}))).is_none());
    }

    #[test]
    fn without_checks() {
        // What a token without Checks access gets: no statusCheckRollup
        let pr = |extra: Value| merge(pr(json!({"mergeStateStatus": "BLOCKED"})), extra);
        assert_eq!(state(pr(json!({}))), Some(State::Open));
        assert_eq!(
            state(pr(json!({"mergeStateStatus": "UNSTABLE"}))),
            Some(State::Open)
        );
        assert_eq!(
            state(pr(json!({"mergeStateStatus": "CLEAN"}))),
            Some(State::Ready)
        );
        assert_eq!(state(pr(json!({"isDraft": true}))), Some(State::Draft));
        assert_eq!(
            state(pr(json!({"reviewDecision": "REVIEW_REQUIRED"}))),
            Some(State::AwaitingReview)
        );
        assert_eq!(
            state(pr(json!({"mergeable": "CONFLICTING"}))),
            Some(State::Conflict)
        );
    }
}
