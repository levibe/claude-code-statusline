//! A fast, clean and customizable Claude Code statusline.
//!
//! Reads Claude Code's statusline payload on stdin and prints up to two lines:
//!   @name  ⌂ host  dir/  ⌥ branch  +N -N  ✦ model  ██▒░░ N%  ϟ N tpm  $N.NN
//!   #N reason  5h N% XhYm  7d N% XdYh  cache Nm  ✔ statusline N.N.N
//! Rate limits show on first use, when on pace, or at 75%+; the cache
//! countdown in its last 15 minutes and once cold; the binary's version for 15
//! minutes after it's installed or updates itself. Indicators without data are hidden.
//!
//! The Antigravity CLI pipes a payload of its own (antigravity.rs). With
//! --codex it runs as Codex's status line provider instead (codex.rs).

mod ansi;
mod antigravity;
mod claude;
mod codex;
mod context;
mod git;
mod host;
mod input;
mod limits;
mod pr;
mod render;
mod run;
mod session;
mod status;
mod tpm;
mod update;

use std::env;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

/// How long Git can hold up a redraw. Leaves a second to draw the rest before
/// Antigravity's 5-second limit; Claude Code has none, but shouldn't wait on
/// Git for the model and context.
const GIT_TIME: Duration = Duration::from_secs(4);

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some(pr::REFRESH_FLAG) {
        if let [_, cwd, branch, number, path] = args.as_slice() {
            // Nothing waits for this process, so a Git that hangs would
            // leave it running for good
            git::limit_runtime();
            pr::refresh(cwd, branch, number, path);
        }
        return ExitCode::SUCCESS;
    }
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
        Some(flag) if flag == update::BACKGROUND_FLAG => {
            let _ = update::run_and_record();
            return ExitCode::SUCCESS;
        }
        Some("--codex") => {
            return match args.get(1).map(String::as_str) {
                None => codex::serve(false),
                Some("--auto-update") if args.len() == 2 => codex::serve(true),
                _ => {
                    eprintln!("usage: {} --codex [--auto-update]", env!("CARGO_PKG_NAME"));
                    ExitCode::from(2)
                }
            };
        }
        Some(other) => {
            eprintln!(
                "unknown argument {other:?}\n\nusage: {} [--version | --update | --codex [--auto-update]]\n\
                 Reads the Claude Code or Antigravity payload on stdin, or with --codex\n\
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
    let truecolor = matches!(env::var("COLORTERM").as_deref(), Ok("truecolor" | "24bit"));
    let settings = Settings::from_env();
    let now = SystemTime::now();
    git::finish_within(GIT_TIME);
    let out = match antigravity::payload(&raw) {
        Some(payload) => antigravity::statusline(&payload, &settings, now, truecolor),
        None => claude::statusline(&raw, &settings, now, truecolor),
    };
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    drop(stdout);
    ExitCode::SUCCESS
}

/// Indicator names from an environment variable: CLAUDE_STATUSLINE_HIDE
/// (branch, diff, model, context, tpm, pr, limits, cache) or the opt-in
/// CLAUDE_STATUSLINE_SHOW (session, host, dir, cost). A comma-separated list; spaces are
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

#[derive(Default)]
struct Settings {
    hide: Names,
    show: Names,
    glyphs: render::Glyphs,
}

impl Settings {
    fn from_env() -> Self {
        // Codex passes MCP servers a short list of variables without
        // TERM_PROGRAM, so there Rex's default needs CLAUDE_STATUSLINE_ICONS.
        let rex = env::var("TERM_PROGRAM").as_deref() == Ok("rex");
        // Nerd Font icons when asked for, and by default in Rex, which ships
        // the font
        let nerd = match env::var("CLAUDE_STATUSLINE_ICONS").as_deref() {
            Ok("nerd") => true,
            Ok("plain") => false,
            _ => rex,
        };
        Self {
            hide: Names::from_env("CLAUDE_STATUSLINE_HIDE"),
            show: Names::from_env("CLAUDE_STATUSLINE_SHOW"),
            glyphs: render::Glyphs::pick(nerd, rex),
        }
    }

    fn opted_in(&self, name: &str) -> bool {
        self.show.has(name) && !self.hide.has(name)
    }
}
