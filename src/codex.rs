//! Codex's status line, served over MCP on stdin and stdout.
//!
//! Codex doesn't run a command per redraw. It starts this server once, looks
//! for a tool whose metadata names a statusline resource, and reads that
//! resource about once a second, passing a snapshot of the displayed thread
//! in the request's `_meta`. Map that state to a shared status snapshot,
//! then encode the styled fields directly as UI elements.
//!
//! This process outlives each read, so it can measure throughput from the
//! thread's running token totals and refresh Git in the background.

mod repos;
mod ui;

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::context::{self, CodexLimits};
use crate::input::{cost_cents, printable};
use crate::limits::RateWindow;
use crate::status::{Repo, StatusSnapshot};
use crate::tpm::{self, WINDOW_MS};
use crate::{Settings, pr, render, run, update};

const URI: &str = "ui://claude-code-statusline/footer";
const TOOL: &str = "statusline";
const STATE_KEY: &str = "com.openai/codex-statusline-state";
const TEXT_LIMIT: usize = 16 * 1024;
pub(crate) const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Default)]
struct Server {
    settings: Settings,
    /// Read once: the machine's name doesn't change within a session
    host: Option<String>,
    notice_until: Option<SystemTime>,
    meters: Meters,
    repos: repos::Repos,
    /// Codex's config directory
    home: Option<PathBuf>,
    /// The compaction limits in it, read once, as Codex reads them: at startup
    compact_limits: Option<CodexLimits>,
}

pub fn serve(auto_update: bool) -> ExitCode {
    // A refresh that never finishes would freeze that folder's Git details
    crate::git::set_timeout(GIT_TIMEOUT);
    let settings = Settings::from_env();
    let mut server = Server {
        host: settings.opted_in("host").then(crate::host::name).flatten(),
        settings,
        // An update on disk belongs to the next process. Don't announce the
        // old version again when the binary is replaced during this session.
        notice_until: update::notice_until(),
        home: home(),
        ..Server::default()
    };
    if auto_update {
        update::maybe_spawn();
    }
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if let Some(reply) = handle(&line, &mut server, SystemTime::now())
            && writeln!(stdout, "{reply}")
                .and_then(|()| stdout.flush())
                .is_err()
        {
            break;
        }
        // PR lookups and the optional startup update run as detached copies.
        run::reap();
    }
    ExitCode::SUCCESS
}

/// Codex's config directory, `${CODEX_HOME:-~/.codex}`. Codex doesn't pass
/// CODEX_HOME on unless it's in the server's own `env`.
fn home() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    var("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".codex")))
}

/// The reply to one line of newline-delimited JSON-RPC; None for a
/// notification, which gets no reply.
fn handle(line: &str, server: &mut Server, now: SystemTime) -> Option<Value> {
    if line.trim().is_empty() {
        return None;
    }
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "Parse error"));
    };
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Some(error(request["id"].clone(), -32600, "Invalid request"));
    };
    let id = request.get("id")?.clone();
    let params = request.get("params").unwrap_or(&Value::Null);
    Some(match respond(method, params, server, now) {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => error(id, code, message),
    })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn respond(
    method: &str,
    params: &Value,
    server: &mut Server,
    now: SystemTime,
) -> Result<Value, (i64, &'static str)> {
    let named = |key: &str, value: &str| params.get(key).and_then(Value::as_str) == Some(value);
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {}, "resources": {} },
            "serverInfo": { "name": env!("CARGO_PKG_NAME"), "version": update::VERSION },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": [{
            "name": TOOL,
            // The label in Codex's /statusline picker
            "title": env!("CARGO_PKG_NAME"),
            "description": "Show branch, diff, model, context, throughput, pull request, and rate limits in the Codex footer.",
            "inputSchema": { "type": "object", "properties": {} },
            "_meta": { "openai/ui": { "entrypoints": [{ "type": "statusline", "resourceUri": URI }] } },
        }] })),
        "tools/call" if named("name", TOOL) => Ok(json!({
            "content": [{ "type": "text", "text": format!("The statusline resource is {URI}.") }],
        })),
        "tools/call" => Err((-32602, "Unknown tool name")),
        "resources/list" => Ok(json!({
            "resources": [{ "name": "footer", "uri": URI, "mimeType": "application/json" }],
        })),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
        "resources/read" if named("uri", URI) => {
            let state = params
                .get("_meta")
                .and_then(|m| m.get(STATE_KEY))
                .unwrap_or(&Value::Null);
            let status = snapshot(state, server, now);
            let lines = render::fields(&status, &server.settings.glyphs);
            Ok(json!({ "contents": [{
                "uri": URI,
                "mimeType": "application/json",
                "text": ui::tree(&lines).to_string(),
            }] }))
        }
        "resources/read" => Err((-32602, "Unknown resource URI")),
        _ => Err((-32601, "Method not found")),
    }
}

/// Normalize the displayed thread. Leave unavailable indicators absent.
fn snapshot(state: &Value, server: &mut Server, now: SystemTime) -> StatusSnapshot {
    let settings = &server.settings;
    let at = |path: &[&str]| crate::input::at(state, path);
    let text = |path: &[&str]| at(path).and_then(Value::as_str);
    let number = |path: &[&str]| at(path).and_then(Value::as_f64);
    let usage = |key| number(&["thread", "usage", "context", key]);

    let thread = text(&["thread", "id"]).unwrap_or_default();
    let limits = *server.compact_limits.get_or_insert_with(|| {
        server
            .home
            .as_deref()
            .map_or_else(CodexLimits::default, |home| {
                context::codex_limits(home, text(&["config", "profile"]))
            })
    });
    let used = context::codex(
        usage("used_percentage"),
        usage("used_tokens"),
        usage("context_window_size"),
        limits,
    );
    let mut status = StatusSnapshot {
        context: used,
        host: server.host.clone(),
        cost_cents: cost_cents(number(&["thread", "usage", "cost", "total_cost_usd"])),
        update: update::recent_update(server.notice_until, now),
        ..StatusSnapshot::default()
    };
    let total = at(&["thread", "usage", "total"]).filter(|v| v.is_object());
    if !settings.hide.has("tpm")
        && !thread.is_empty()
        && let Some(total) = total
    {
        status.tpm = server
            .meters
            .tpm(thread, work(total), crate::status::millis(now));
    }
    if settings.opted_in("session") {
        // Bound the work before display-width truncation. A name can have
        // thousands of zero-width graphemes within the first nine columns.
        status.name = text(&["thread", "name"])
            .filter(|s| s.len() <= TEXT_LIMIT)
            .and_then(printable);
    }
    status.model = text(&["thread", "model", "display_name"])
        .and_then(printable)
        .map(model_name)
        .or_else(|| Some("unknown".to_owned()));
    if settings.opted_in("effort") {
        status.effort = text(&["thread", "model", "reasoning_level"]).and_then(printable);
        status.speed = speed(&state["thread"]["model"]);
    }
    let (five_hour, seven_day) = rate_windows(at(&["account", "rate_limits"]));

    status.collect_limits(settings, thread, five_hour, seven_day, now);
    let cwd = state["thread"]["workspace"]["cwd"]
        .as_str()
        .filter(|s| s.len() <= TEXT_LIMIT)
        .unwrap_or_default();
    let empty = Repo::default();
    let repo = server
        .repos
        .get(cwd, settings.opted_in("dir"), &settings.hide)
        .unwrap_or(&empty);
    status.collect_repo(
        repo,
        settings,
        cwd,
        cwd,
        pr::Request {
            number: None,
            host: pr::Host::Codex,
        },
    );
    prepare_labels(&mut status);
    status.keep_visible(settings);
    status
}

/// Bound expensive truncation and clean display labels after the PR lookup,
/// which needs the original Git ref.
fn prepare_labels(status: &mut StatusSnapshot) {
    if let Some(pr::Status {
        state: pr::State::CheckFailed(name),
        ..
    }) = &mut status.pr
        && name.len() > TEXT_LIMIT
    {
        *name = pr::UNNAMED_CHECK.to_owned();
    }
    if let Some(branch) = &mut status.branch {
        branch.name = printable(&branch.name).unwrap_or_default();
        branch.folder = branch.folder.as_deref().and_then(printable);
    }
}

/// GPT-6.3-Astra as GPT-6.3 Astra, the way Codex's usage report writes it.
/// Other names stay as they are: a custom model's hyphens are its own.
fn model_name(name: String) -> String {
    match name.split_at_checked(4) {
        Some((gpt, rest))
            if gpt.eq_ignore_ascii_case("gpt-")
                && rest.starts_with(|c: char| c.is_ascii_digit()) =>
        {
            format!("{gpt}{}", rest.replace('-', " "))
        }
        _ => name,
    }
}

fn speed(model: &Value) -> Option<&'static str> {
    let tier = model["service_tier_display_name"]
        .as_str()
        .or_else(|| model["service_tier"].as_str())?;
    match tier.to_ascii_lowercase().as_str() {
        "fast" | "priority" => Some("fast"),
        "ultrafast" | "ultra fast" => Some("ultrafast"),
        _ => None,
    }
}

/// Only the Codex allowance. Other products can have windows of the same length.
fn rate_windows(limits: Option<&Value>) -> (Option<RateWindow>, Option<RateWindow>) {
    let snapshots = limits
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let Some(snapshot) = snapshots
        .iter()
        .find(|s| s.get("limit_id").and_then(Value::as_str) == Some("codex"))
    else {
        return (None, None);
    };
    let (mut five_hour, mut seven_day) = (None, None);
    for key in ["primary_limit", "secondary_limit"] {
        let Some(window) = snapshot.get(key) else {
            continue;
        };
        match window.get("window_minutes").and_then(Value::as_i64) {
            Some(300) => five_hour = rate_window(window),
            Some(10_080) => seven_day = rate_window(window),
            _ => {}
        }
    }
    (five_hour, seven_day)
}

fn rate_window(window: &Value) -> Option<RateWindow> {
    let pct = window.get("used_percent")?.as_f64()?.max(0.0);
    // Cut to a tenth rather than rounded, so 74.96% doesn't reach 75%
    Some(RateWindow {
        used_tenths: (pct * 10.0).floor() as i64,
        resets_at: window.get("resets_at").and_then(Value::as_i64),
    })
}

/// Cumulative uncached input plus output. A cache miss can include old
/// context here. The snapshot lacks the per-message data tpm.rs uses.
fn work(total: &Value) -> i64 {
    let count = |key| total.get(key).and_then(Value::as_i64).unwrap_or(0).max(0);
    (count("total_input_tokens") - count("cache_read_input_tokens"))
        .max(0)
        .saturating_add(count("output_tokens"))
}

/// Each thread's work totals over the last five minutes, one per read.
#[derive(Default)]
struct Meters(HashMap<String, Meter>);

struct Meter {
    /// When this process started watching the thread
    since_ms: i64,
    /// (time, work total) per read, oldest first
    samples: VecDeque<(i64, i64)>,
}

impl Meters {
    /// Tokens per minute over the last five minutes this process has watched
    /// the thread, with a one-minute floor on the divisor, as tpm.rs divides.
    fn tpm(&mut self, thread: &str, work: i64, now_ms: i64) -> i64 {
        // Forget threads Codex stopped showing
        self.0.retain(|_, m| {
            m.samples
                .back()
                .is_some_and(|&(t, _)| now_ms - t < WINDOW_MS)
        });
        let fresh = || Meter {
            since_ms: now_ms,
            samples: VecDeque::new(),
        };
        let meter = self.0.entry(thread.to_owned()).or_insert_with(fresh);
        // Totals only grow within a thread; a drop means it started over
        if meter.samples.back().is_some_and(|&(_, w)| work < w) {
            *meter = fresh();
        }
        meter.samples.push_back((now_ms, work));
        // Keep the last total at or before the cutoff. The first read after
        // it already includes work done inside the window.
        while meter.samples.len() > 1 && meter.samples[1].0 <= now_ms - WINDOW_MS {
            meter.samples.pop_front();
        }
        tpm::rate(work - meter.samples[0].1, now_ms - meter.since_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_by_length() {
        let limits = json!([
            { "limit_id": "other", "primary_limit": { "used_percent": 99, "window_minutes": 300, "resets_at": 1 } },
            { "limit_id": "codex",
              "primary_limit": { "used_percent": 74.96, "window_minutes": 10080, "resets_at": 500 },
              "secondary_limit": { "used_percent": 12, "window_minutes": 300, "resets_at": 100 } },
        ]);
        let (five, seven) = rate_windows(Some(&limits));
        let (five, seven) = (five.unwrap(), seven.unwrap());
        assert_eq!((five.used_tenths, five.resets_at), (120, Some(100)));
        assert_eq!((seven.used_tenths, seven.resets_at), (749, Some(500)));
        assert!(rate_windows(Some(&json!([]))).0.is_none());
    }

    #[test]
    fn throughput() {
        let mut m = Meters::default();
        // The first read is the baseline: a resumed thread's past work doesn't count
        assert_eq!(m.tpm("t", 50_000, 0), 0);
        // Under a minute watched, the divisor is a minute
        assert_eq!(m.tpm("t", 53_000, 30_000), 3000);
        // Two minutes watched: 6000 over two minutes
        assert_eq!(m.tpm("t", 56_000, 120_000), 3000);
        // The 30s total is the baseline at 100s. The 120s delta still counts.
        assert_eq!(m.tpm("t", 56_000, 400_000), 600);
        assert_eq!(m.tpm("t", 56_000, 420_000), 0);
        // A drop means the thread started over
        assert_eq!(m.tpm("t", 10, 421_000), 0);
        assert_eq!(m.tpm("t", 3010, 451_000), 3000);
    }

    #[test]
    fn work_skips_cache_reads() {
        let total = json!({ "total_input_tokens": 10_000, "cache_read_input_tokens": 9000, "output_tokens": 500 });
        assert_eq!(work(&total), 1500);
    }

    #[test]
    fn hidden_tpm_skips_meter_updates() {
        let mut server = Server::default();
        server.settings.hide = crate::Names("tpm".into());
        let state = json!({"thread":{"id":"test", "usage":{"total":{"output_tokens":1}}}});
        snapshot(&state, &mut server, SystemTime::UNIX_EPOCH);
        assert!(server.meters.0.is_empty());
    }

    #[test]
    fn git_labels_cannot_set_styles_or_reorder_text() {
        let mut status = StatusSnapshot {
            branch: Some(crate::status::BranchLabel {
                name: "fix\u{202e}abc".into(),
                worktree: true,
                folder: Some("dir\x1b[0m".into()),
                ahead_behind: None,
            }),
            ..StatusSnapshot::default()
        };
        prepare_labels(&mut status);
        let rows = render::fields(&status, &render::Glyphs::default());
        let labels = &rows[0][0].spans;
        assert_eq!(labels[0].text, "⧉ dir[0m");
        assert_eq!(labels[2].text, "fixabc");
    }

    #[test]
    fn protocol() {
        let mut m = Server::default();
        let now = SystemTime::UNIX_EPOCH;
        let reply = |m: &mut Server, line: &str| handle(line, m, now);
        assert_eq!(
            reply(
                &mut m,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            ),
            None
        );
        let tools = reply(&mut m, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).unwrap();
        assert_eq!(
            tools["result"]["tools"][0]["_meta"]["openai/ui"]["entrypoints"][0],
            json!({ "type": "statusline", "resourceUri": URI })
        );
        let missing = reply(&mut m, r#"{"jsonrpc":"2.0","id":2,"method":"nope"}"#).unwrap();
        assert_eq!(missing["error"]["code"], -32601);
        assert_eq!(reply(&mut m, "{").unwrap()["error"]["code"], -32700);
        assert_eq!(
            reply(&mut m, "{}"),
            Some(error(Value::Null, -32600, "Invalid request"))
        );
    }

    #[test]
    fn read_renders_the_snapshot() {
        let mut m = Server::default();
        let request = json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {
            "uri": URI,
            "_meta": { STATE_KEY: { "thread": {
                "id": "t", "name": null,
                "model": { "display_name": "gpt-6.2-sol", "provider": "openai" },
                "workspace": { "cwd": "" },
                "usage": { "context": { "used_percentage": 42.7, "context_window_size": 400000 } },
            } } },
        } });
        let reply = handle(&request.to_string(), &mut m, SystemTime::UNIX_EPOCH).unwrap();
        let text = reply["result"]["contents"][0]["text"].as_str().unwrap();
        let tree: Value = serde_json::from_str(text).unwrap();
        let flat = tree.to_string();
        assert!(flat.contains("✦ gpt-6.2 sol"), "{flat}");
        assert!(flat.contains("██░░░ 45%"), "{flat}");
    }
}
