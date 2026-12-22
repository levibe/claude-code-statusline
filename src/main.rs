//! A fast, clean and customizable Claude Code statusline.
//!
//! Reads Claude Code's statusline payload on stdin and prints up to two lines:
//!   @name  ⌂ host  dir/  ⌥ branch  +N -N  ✦ model  ██▒░░ N%  ϟ N tpm  $N.NN
//!   #N reason  5h N% XhYm  7d N% XdYh  cache Nm  ✔ statusline N.N.N
//! Rate limits show on first use, when on pace, or at 75%+; the cache
//! countdown in its last 15 minutes and once cold; the binary's version for 15
//! minutes after it's installed or updates itself. Indicators without data are hidden.

mod git;
mod host;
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
        Some(flag) if flag == pr::BACKGROUND_FLAG => {
            if let [_, cwd, branch, number, path] = args.as_slice() {
                pr::refresh(cwd, branch, number, path);
            }
            return ExitCode::SUCCESS;
        }
        Some(flag) if flag == update::BACKGROUND_FLAG => {
            let _ = update::run_and_record();
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!(
                "unknown argument {other:?}\n\nusage: {} [--version | --update]\n\
                 Reads the Claude Code statusline payload on stdin.",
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
    let out = statusline(&Payload::parse(&raw), SystemTime::now());
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    drop(stdout);
    ExitCode::SUCCESS
}

/// Indicator names from an environment variable: CLAUDE_STATUSLINE_HIDE
/// (branch, diff, model, context, tpm, pr, limits, cache) or the opt-in
/// CLAUDE_STATUSLINE_SHOW (session, host, dir, window, cost). A comma-separated list; spaces are
/// tolerated and unknown names ignored. A hidden indicator also skips the work
/// behind it.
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

fn statusline(p: &Payload, now: SystemTime) -> String {
    render::use_truecolor(matches!(
        env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    ));
    let rex = env::var("TERM_PROGRAM").as_deref() == Ok("rex");
    // Nerd Font icons when asked for, and by default in Rex, which ships the
    // font
    let nerd = match env::var("CLAUDE_STATUSLINE_ICONS").as_deref() {
        Ok("nerd") => true,
        Ok("plain") => false,
        _ => rex,
    };
    render::use_glyphs(nerd, rex);
    let hide = Names::from_env("CLAUDE_STATUSLINE_HIDE");
    let show = Names::from_env("CLAUDE_STATUSLINE_SHOW");
    let now_s = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let sid = session::safe_id(&p.session_id);
    let has_cwd = !p.cwd.is_empty();

    // The transcript scan, the git diff, and the upstream count are
    // independent of each other and of the branch lookup, so they run
    // alongside it.
    let (branch, diff, tpm, ahead_behind) = thread::scope(|s| {
        let tpm = (!hide.has("tpm"))
            .then(|| s.spawn(|| tpm::tokens_per_minute(&p.transcript_path, p.duration_ms, now)));
        let diff = (has_cwd && !hide.has("diff")).then(|| s.spawn(|| git::diff(&p.cwd)));
        let ahead_behind =
            (has_cwd && !hide.has("branch")).then(|| s.spawn(|| git::ahead_behind(&p.cwd)));
        let branch = (has_cwd && ["branch", "diff", "pr"].iter().any(|n| !hide.has(n)))
            .then(|| git::branch(&p.cwd, !hide.has("branch")))
            .flatten();
        (
            branch,
            diff.and_then(|h| h.join().ok()),
            tpm.and_then(|h| h.join().ok()).unwrap_or(0),
            ahead_behind.and_then(|h| h.join().ok()).flatten(),
        )
    });

    let model = session::resolve_model(&sid, &p.model, p.duration_ms);
    // Claude Code measures used_percentage against the autocompact window;
    // the clamp keeps a malformed payload from widening line 1
    let used = p.used.clamp(0, 100);

    // ─── Line 1: name, host, dir, branch, diff, model, context, tpm, cost ───
    let mut line1 = Vec::new();
    if show.has("session")
        && !hide.has("session")
        && let Some(name) = session::name(&p.session_id)
    {
        line1.push(render::session_name(&name));
    }
    if show.has("host")
        && !hide.has("host")
        && let Some(name) = host::name()
    {
        line1.push(render::host(&name));
    }
    // The project's folder: where Claude Code started, or when it started in
    // a linked worktree the main checkout, since the branch names the worktree
    let start = if p.project_dir.is_empty() {
        &p.cwd
    } else {
        &p.project_dir
    };
    if show.has("dir")
        && !hide.has("dir")
        && let Some(name) = dir_name(start, branch.as_ref())
    {
        line1.push(render::dir(&name));
    }
    if let Some(b) = &branch {
        if !hide.has("branch") {
            let marks =
                ahead_behind.and_then(|(ahead, behind)| render::ahead_behind(ahead, behind));
            line1.push(render::branch(b) + &marks.unwrap_or_default());
        }
        // The diff ran alongside the branch lookup; it shows only in a repo
        if let Some(d) = diff.as_ref().and_then(render::diff) {
            line1.push(d);
        }
    }
    if !hide.has("model") {
        line1.push(render::model(&model));
    }
    if !hide.has("context") {
        let window = (show.has("window") && !hide.has("window"))
            .then(|| limits::percent_basis(p.used, p.context_tokens))
            .flatten();
        line1.push(render::context(used, window));
    }
    line1.extend(render::tpm(tpm));
    if show.has("cost") && !hide.has("cost") {
        line1.extend(render::cost(p.cost_cents));
    }

    // ─── Line 2: pull request, rate limits, prompt cache ───
    let mut line2 = Vec::new();
    if !hide.has("pr")
        && let Some(b) = branch.as_ref().filter(|b| !b.detached)
        && let Some(status) = pr::status(&p.cwd, &b.name, p.pr_number)
    {
        line2.push(render::pr(&status));
    }
    if !hide.has("limits") && (p.five_hour.is_some() || p.seven_day.is_some()) {
        let usage = session::UsageState::load(&sid, now_s);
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
    // Binary only: statusline.sh doesn't update itself
    // A system notice, not an indicator: CLAUDE_STATUSLINE_HIDE doesn't list it
    if let Some(version) = update::recent_update() {
        line2.push(render::updated(version));
    }

    let line1 = line1.join(render::SEP);
    let line2 = line2.join(render::SEP);
    match (line1.is_empty(), line2.is_empty()) {
        (_, true) => line1,
        (true, false) => line2,
        (false, false) => format!("{line1}\n{line2}"),
    }
}
