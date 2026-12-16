//! A fast, clean and customizable Claude Code statusline.
//!
//! Reads Claude Code's statusline payload on stdin and prints up to two lines:
//!   ⌂ name  dir/  ⌥ branch  +N -N  ✦ model  ██▒░░ N%  ϟ N tpm  $N.NN
//!   #N reason  5h N% XhYm  7d N% XdYh  cache Nm  ✔ statusline N.N.N
//! Rate limits show on first use, when on pace, or at 75%+; the cache
//! countdown in its last 15 minutes and once cold; the binary's version for 15
//! minutes after it's installed or updates itself. Indicators without data are hidden.
//!
//! With --codex it runs as Codex's status line provider instead (codex.rs).

mod codex;
mod git;
mod input;
mod limits;
mod pr;
mod render;
mod run;
mod session;
mod tpm;
mod update;

use std::env;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::thread;
use std::time::SystemTime;

use input::Payload;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => {}
        Some("--version" | "-V") => {
            println!("{} {}", env!("CARGO_PKG_NAME"), update::VERSION);
            return ExitCode::SUCCESS;
        }
        Some("--update") => {
            return match update::run_and_record() {
                Ok(update::Outcome::UpToDate) => {
                    println!(
                        "{} {} is up to date",
                        env!("CARGO_PKG_NAME"),
                        update::VERSION
                    );
                    ExitCode::SUCCESS
                }
                Ok(update::Outcome::Updated { to }) => {
                    println!(
                        "Updated {} {} to {to}",
                        env!("CARGO_PKG_NAME"),
                        update::VERSION
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("update failed: {e}");
                    ExitCode::FAILURE
                }
            };
        }
        Some(flag @ (pr::BACKGROUND_FLAG | pr::CODEX_BACKGROUND_FLAG)) => {
            if let [_, cwd, branch, number, path] = args.as_slice() {
                // This process verifies the branch after gh returns. It
                // doesn't inherit the server's Git timeout across exec.
                if flag == pr::CODEX_BACKGROUND_FLAG {
                    git::set_timeout(codex::GIT_TIMEOUT);
                }
                pr::refresh(cwd, branch, number, path);
            }
            return ExitCode::SUCCESS;
        }
        Some(flag) if flag == update::BACKGROUND_FLAG => {
            let _ = update::run_and_record();
            return ExitCode::SUCCESS;
        }
        Some("--codex") => return codex::serve(),
        Some(other) => {
            eprintln!(
                "unknown argument {other:?}\n\nusage: {} [--version | --update | --codex]\n\
                 Reads the Claude Code statusline payload on stdin, or with --codex\n\
                 serves Codex's status line over MCP.",
                env!("CARGO_PKG_NAME")
            );
            return ExitCode::from(2);
        }
    }

    // Before rendering, so a release that panics or hangs on some payload can
    // still fetch the release that fixes it
    update::maybe_spawn();

    let mut raw = Vec::new();
    let _ = io::stdin().read_to_end(&mut raw);
    render::use_truecolor(matches!(
        env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    ));
    render::use_rex(env::var("TERM_PROGRAM").as_deref() == Ok("rex"));
    let out = claude(Payload::parse(&raw), SystemTime::now());
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    drop(stdout);
    ExitCode::SUCCESS
}

/// Indicator names from an environment variable: CLAUDE_STATUSLINE_HIDE
/// (branch, diff, model, context, tpm, pr, limits, cache) or the opt-in
/// CLAUDE_STATUSLINE_SHOW (session, dir, cost). A comma-separated list; spaces are
/// tolerated and unknown names ignored. A hidden indicator also skips the work
/// behind it.
#[derive(Clone, Default)]
struct Names(String);

impl Names {
    fn from_env(var: &str) -> Self {
        Names(
            // As statusline.sh reads it: spaces dropped, then trailing
            // newlines (its $(…)), lossy for bytes that aren't UTF-8
            env::var_os(var)
                .unwrap_or_default()
                .to_string_lossy()
                .replace(' ', "")
                .trim_end_matches('\n')
                .to_owned(),
        )
    }

    fn has(&self, name: &str) -> bool {
        self.0.split(',').any(|n| n == name)
    }
}

/// The folder `dir` names, given where Claude Code started. Git reports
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

#[derive(Default)]
struct Settings {
    hide: Names,
    show: Names,
}

impl Settings {
    fn from_env() -> Self {
        Self {
            hide: Names::from_env("CLAUDE_STATUSLINE_HIDE"),
            show: Names::from_env("CLAUDE_STATUSLINE_SHOW"),
        }
    }

    fn opted_in(&self, name: &str) -> bool {
        self.show.has(name) && !self.hide.has(name)
    }
}

/// All the Git commands for one refresh. Codex runs these in the background.
#[derive(Default)]
struct Repo {
    branch: Option<git::Branch>,
    diff: Option<git::Diff>,
    ahead_behind: Option<(u64, u64)>,
}

impl Repo {
    fn needed(cwd: &str, hide: &Names) -> bool {
        !cwd.is_empty() && ["branch", "diff", "pr"].iter().any(|n| !hide.has(n))
    }

    fn read(cwd: &str, hide: &Names) -> Self {
        if !Self::needed(cwd, hide) {
            return Self::default();
        }
        thread::scope(|s| {
            let diff = (!hide.has("diff")).then(|| s.spawn(|| git::diff(cwd)));
            let ahead = (!hide.has("branch")).then(|| s.spawn(|| git::ahead_behind(cwd)));
            Self {
                branch: git::branch(cwd, !hide.has("branch")),
                diff: diff.and_then(|h| h.join().ok()),
                ahead_behind: ahead.and_then(|h| h.join().ok()).flatten(),
            }
        })
    }
}

/// Values resolved separately by each host before rendering.
#[derive(Default)]
struct Details {
    codex: bool,
    name: Option<String>,
    tpm: i64,
    speed: Option<String>,
    cache_hit: Option<String>,
    credits: Option<String>,
}

fn claude(mut p: Payload, now: SystemTime) -> String {
    let settings = Settings::from_env();
    let (repo, tpm) = thread::scope(|s| {
        let tpm = (!settings.hide.has("tpm"))
            .then(|| s.spawn(|| tpm::tokens_per_minute(&p.transcript_path, p.duration_ms, now)));
        let repo = Repo::read(&p.cwd, &settings.hide);
        (repo, tpm.and_then(|h| h.join().ok()).unwrap_or(0))
    });
    (p.model, p.ctx_size) = session::resolve_model(
        &session::safe_id(&p.session_id),
        &p.model,
        p.ctx_size,
        p.duration_ms,
    );
    let details = Details {
        name: settings
            .opted_in("session")
            .then(|| session::name(&p.session_id))
            .flatten(),
        tpm,
        ..Details::default()
    };
    statusline(&p, &settings, &repo, details, now)
        .into_iter()
        .filter(|row| !row.is_empty())
        .map(|row| row.join(render::SEP))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Keep each field separate so a narrow Codex footer can wrap between them.
fn statusline(
    p: &Payload,
    settings: &Settings,
    repo: &Repo,
    details: Details,
    now: SystemTime,
) -> [Vec<String>; 2] {
    let hide = &settings.hide;
    let now_s = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let branch = repo.branch.as_ref();
    let mut line1 = Vec::new();
    if let Some(name) = details.name {
        line1.push(render::session_name(&name));
    }
    // The project's folder: where Claude Code started, or when it started in
    // a linked worktree the main checkout, since the branch names the worktree
    let start = if p.project_dir.is_empty() {
        &p.cwd
    } else {
        &p.project_dir
    };
    if settings.opted_in("dir")
        && let Some(name) = dir_name(start, branch)
    {
        line1.push(render::dir(&name));
    }
    if let Some(b) = branch {
        if !hide.has("branch") {
            let marks = repo
                .ahead_behind
                .and_then(|(ahead, behind)| render::ahead_behind(ahead, behind));
            line1.push(render::branch(b, details.codex) + &marks.unwrap_or_default());
        }
        // The diff ran alongside the branch lookup; it shows only in a repo
        if let Some(d) = repo.diff.as_ref().and_then(render::diff) {
            line1.push(d);
        }
    }
    if !hide.has("model") {
        line1.push(render::model(&p.model, p.ctx_size));
    }
    line1.extend(details.speed);
    if !hide.has("context")
        && let Some(used) = p.used
    {
        line1.push(render::context(used.clamp(0, 100)));
    }
    line1.extend(details.cache_hit);
    line1.extend(render::tpm(details.tpm));
    if settings.opted_in("cost") {
        line1.extend(render::cost(p.cost_cents));
    }

    // ─── Line 2: pull request, rate limits, prompt cache ───
    let mut line2 = Vec::new();
    if !hide.has("pr")
        && let Some(b) = branch.filter(|b| !b.detached)
        && let Some(status) = pr::status(&p.cwd, &b.name, p.pr_number, details.codex)
    {
        line2.push(render::pr(&status, details.codex));
    }
    if !hide.has("limits") && (p.five_hour.is_some() || p.seven_day.is_some()) {
        let usage = session::UsageState::load(&session::safe_id(&p.session_id), now_s);
        let before = line2.len();
        let windows = [
            ("5h", &p.five_hour, limits::FIVE_HOUR_S),
            ("7d", &p.seven_day, limits::SEVEN_DAY_S),
        ];
        for (label, window, length) in windows {
            if let Some((pct, remaining)) = window
                .as_ref()
                .and_then(|w| limits::visible(w, length, usage.first_usage, now_s))
            {
                line2.push(render::rate_window(label, pct, remaining));
            }
        }
        if line2.len() > before {
            usage.record_shown(now_s);
        }
    }
    if !hide.has("cache")
        && let Some(expires) = p.cache_expires
    {
        line2.extend(render::cache(p.cache_warm, expires, now_s));
    }
    line2.extend(details.credits);
    // Binary only: statusline.sh doesn't update itself
    // A system notice, not an indicator: CLAUDE_STATUSLINE_HIDE doesn't list it
    if let Some(version) = update::recent_update() {
        line2.push(render::updated(version));
    }

    [line1, line2]
}
