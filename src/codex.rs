//! Codex's status line, served over MCP on stdin and stdout.
//!
//! Codex doesn't run a command per redraw. It starts this server once, looks
//! for a tool whose metadata names a statusline resource, and reads that
//! resource about once a second, passing a snapshot of the displayed thread
//! in the request's `_meta`. Each read maps the snapshot onto the Payload
//! Claude Code's JSON fills, renders the usual lines, and turns their escape
//! codes into the UI tree Codex draws: text nodes with #RRGGBB colors, and
//! link nodes where the lines carry OSC 8 links.
//!
//! This process outlives each read, so it can measure throughput from the
//! thread's running token totals and refresh Git in the background.

mod repos;
mod ui;

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::input::{Payload, RateWindow, cost_cents, printable};
use crate::tpm::{self, WINDOW_MS};
use crate::{Details, Repo, Settings, render, run, update};

const URI: &str = "ui://claude-code-statusline/footer";
const TOOL: &str = "statusline";
const STATE_KEY: &str = "com.openai/codex-statusline-state";
pub(crate) const TEXT_LIMIT: usize = 16 * 1024;
pub(crate) const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Default)]
struct Server {
    settings: Settings,
    meters: Meters,
    repos: repos::Repos,
}

pub fn serve() -> ExitCode {
    // Emit RGB for ui::styled to translate into theme and literal colors.
    render::use_truecolor(true);
    render::use_rex(std::env::var("TERM_PROGRAM").as_deref() == Ok("rex"));
    // A refresh that never finishes would freeze that folder's Git details
    crate::git::set_timeout(GIT_TIMEOUT);
    // Keep local provider builds pinned. Only the Claude entry point checks
    // for releases. A running MCP server would need a restart to switch builds.
    let mut server = Server {
        settings: Settings::from_env(),
        ..Server::default()
    };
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
        // Pull request lookups run as detached copies of this binary
        run::reap();
    }
    ExitCode::SUCCESS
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
    let id = request.get("id")?.clone();
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Some(error(id, -32600, "Invalid request"));
    };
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
            let (payload, details) = snapshot(state, &server.settings, &mut server.meters, now);
            let empty = Repo::default();
            let repo = server
                .repos
                .get(&payload.cwd, &server.settings.hide)
                .unwrap_or(&empty);
            let lines = crate::statusline(&payload, &server.settings, repo, details, now);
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

/// The snapshot as a Payload. Codex has no prompt cache expiry to count down
/// and no pull request number to hint with, so those stay empty.
fn snapshot(
    state: &Value,
    settings: &Settings,
    meters: &mut Meters,
    now: SystemTime,
) -> (Payload, Details) {
    let at = |path: &[&str]| path.iter().try_fold(state, |v, key| v.get(key));
    let text = |path: &[&str]| at(path).and_then(Value::as_str);
    let number = |path: &[&str]| at(path).and_then(Value::as_f64);
    let context = |key| number(&["thread", "usage", "context", key]);

    let thread = text(&["thread", "id"]).unwrap_or_default();
    let used = context("used_percentage").or_else(|| {
        let size = context("context_window_size").filter(|&s| s > 0.0)?;
        Some(context("used_tokens")? * 100.0 / size)
    });
    let mut details = Details {
        codex: true,
        ..Details::default()
    };
    let total = at(&["thread", "usage", "total"]).filter(|v| v.is_object());
    if !settings.hide.has("tpm")
        && !thread.is_empty()
        && let Some(total) = total
    {
        let now_ms = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        details.tpm = meters.tpm(thread, work(total), now_ms);
    }
    if settings.opted_in("session") {
        // Bound the work before display-width truncation. A name can have
        // thousands of zero-width graphemes within the first nine columns.
        details.name = text(&["thread", "name"])
            .filter(|s| s.len() <= TEXT_LIMIT)
            .and_then(printable);
    }
    let mut model = text(&["thread", "model", "display_name"])
        .and_then(printable)
        .unwrap_or_else(|| "unknown".to_owned());
    if !settings.hide.has("model")
        && !settings.hide.has("reasoning")
        && let Some(level) = text(&["thread", "model", "reasoning_level"]).and_then(printable)
    {
        model.push(' ');
        model.push_str(&level);
    }
    if !settings.hide.has("fast") {
        details.speed = speed(&state["thread"]["model"]);
    }
    if settings.opted_in("cache-hit") {
        details.cache_hit = total.and_then(cache_hit);
    }
    if settings.opted_in("credits") {
        details.credits = number(&["thread", "usage", "cost", "total_credits"])
            .filter(|c| *c > 0.0)
            .map(credits);
    }
    let (five_hour, seven_day) = rate_windows(at(&["account", "rate_limits"]));

    let payload = Payload {
        cwd: text(&["thread", "workspace", "cwd"])
            .filter(|s| s.len() <= TEXT_LIMIT)
            .unwrap_or_default()
            .to_owned(),
        project_dir: String::new(),
        session_id: thread.to_owned(),
        transcript_path: String::new(),
        used: used.map(|u| u.floor() as i64),
        model,
        ctx_size: context("context_window_size").map_or(0, |s| s.floor() as i64),
        duration_ms: 0,
        cost_cents: cost_cents(number(&["thread", "usage", "cost", "total_cost_usd"])),
        five_hour,
        seven_day,
        cache_warm: false,
        cache_expires: None,
        pr_number: None,
    };
    (payload, details)
}

fn speed(model: &Value) -> Option<String> {
    let tier = model["service_tier_display_name"]
        .as_str()
        .or_else(|| model["service_tier"].as_str())?;
    match tier.to_ascii_lowercase().as_str() {
        "fast" | "priority" => Some("fast".to_owned()),
        "ultrafast" | "ultra fast" => Some("ultrafast".to_owned()),
        _ => None,
    }
}

fn cache_hit(total: &Value) -> Option<String> {
    let input = total["total_input_tokens"].as_u64()?;
    let read = total["cache_read_input_tokens"].as_u64()?;
    if input == 0 || read > input {
        return None;
    }
    let percent = u128::from(read) * 100 / u128::from(input);
    Some(format!("{percent}% cached"))
}

fn credits(value: f64) -> String {
    let amount = if value < 0.01 {
        "<0.01".to_owned()
    } else {
        format!("{value:.2}")
    };
    let amount = amount.trim_end_matches('0').trim_end_matches('.');
    let unit = if amount == "1" { "credit" } else { "credits" };
    format!("{amount} {unit}")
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
    let tenths = (pct * 10.0).floor() as i64;
    Some(RateWindow {
        pct: format!("{}.{}", tenths / 10, tenths % 10),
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
        while meter.samples.len() > 1 && meter.samples[0].0 < now_ms - WINDOW_MS {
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
        assert_eq!((five.pct.as_str(), five.resets_at), ("12.0", Some(100)));
        assert_eq!((seven.pct.as_str(), seven.resets_at), ("74.9", Some(500)));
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
        // Past five minutes, the first reads fall out of the window
        assert_eq!(m.tpm("t", 56_000, 400_000), 0);
        // A drop means the thread started over
        assert_eq!(m.tpm("t", 10, 401_000), 0);
        assert_eq!(m.tpm("t", 3010, 431_000), 3000);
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
        snapshot(
            &state,
            &server.settings,
            &mut server.meters,
            SystemTime::UNIX_EPOCH,
        );
        assert!(server.meters.0.is_empty());
    }

    #[test]
    fn git_labels_cannot_set_styles_or_reorder_text() {
        let settings = Settings {
            hide: crate::Names("pr".into()),
            ..Settings::default()
        };
        let mut repo = Repo {
            branch: Some(crate::git::Branch {
                name: "fix\u{202e}abc".into(),
                detached: false,
                worktree: false,
                pair: None,
                project: None,
            }),
            ..Repo::default()
        };
        let footer = |repo: &Repo| {
            let now = SystemTime::UNIX_EPOCH;
            let (p, details) = snapshot(&Value::Null, &settings, &mut Meters::default(), now);
            let lines = crate::statusline(&p, &settings, repo, details, now);
            ui::tree(&lines)["children"][0]["children"][0]["children"].clone()
        };
        assert_eq!(footer(&repo), json!(["⌥ fixabc"]));
        let b = repo.branch.as_mut().unwrap();
        b.worktree = true;
        b.pair = Some(("dir\x1b[0m".into(), b.name.clone()));
        assert_eq!(footer(&repo), json!(["⧉ dir[0m", " ", "fixabc"]));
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
        assert!(flat.contains("✦ gpt-6.2-sol"), "{flat}");
        assert!(flat.contains("██░░░ 42%"), "{flat}");
    }
}
