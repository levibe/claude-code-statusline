//! The JSON payload the Antigravity CLI (`agy`) pipes to the statusline.
//!
//! It runs a command as Claude Code does, and the payload names its sender,
//! so one command line serves both. Many fields share Claude Code's names but
//! not all of its meanings. As in claude.rs, a missing or malformed field
//! only hides its own indicator.
//!
//! The payload also carries the account's email address: never store or show it.

use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::input::{at, cost_cents, printable};
use crate::limits::RateWindow;
use crate::session::UsageState;
use crate::status::{Repo, StatusSnapshot, seconds};
use crate::{Settings, ansi, git, host, pr, render, tpm, update};

/// Leaves a second to draw the rest before Antigravity's 5-second limit.
const GIT_TIME: Duration = Duration::from_secs(4);

/// The payload, if Antigravity sent it.
pub fn payload(raw: &[u8]) -> Option<Value> {
    serde_json::from_slice(raw)
        .ok()
        .filter(|root: &Value| root["product"] == "antigravity")
}

pub fn statusline(
    payload: &Value,
    settings: &Settings,
    now: SystemTime,
    truecolor: bool,
) -> String {
    git::finish_within(GIT_TIME);
    let snapshot = snapshot(payload, settings, now);
    ansi::encode(&render::fields(&snapshot, &settings.glyphs), truecolor)
}

fn snapshot(root: &Value, settings: &Settings, now: SystemTime) -> StatusSnapshot {
    let text = |path: &[&str]| {
        at(root, path)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    let number = |path: &[&str]| at(root, path).and_then(Value::as_f64);

    let cwd = text(&["workspace", "current_dir"])
        .or_else(|| text(&["cwd"]))
        .unwrap_or_default();
    let start = text(&["workspace", "project_dir"]).unwrap_or(cwd);
    let transcript = text(&["transcript_path"]).unwrap_or_default();
    let (repo, tpm) = thread::scope(|s| {
        let tpm = (!settings.hide.has("tpm"))
            .then(|| s.spawn(|| tpm::antigravity_tokens_per_minute(transcript, now)));
        let repo = Repo::read(
            cwd,
            settings.opted_in("dir").then_some(start),
            &settings.hide,
        )
        .unwrap_or_default();
        (repo, tpm.and_then(|h| h.join().ok()).unwrap_or(0))
    });

    let model = text(&["model", "display_name"]).unwrap_or_default();
    let effort = text(&["model", "effort"]);
    let mut status = StatusSnapshot {
        name: settings
            .opted_in("session")
            .then(|| text(&["conversation_title"]).and_then(printable))
            .flatten(),
        host: settings.opted_in("host").then(host::name).flatten(),
        model: printable(model_name(model, effort)),
        effort: effort.and_then(printable),
        // Already measured against autocompact, and not capped at 100
        context: number(&["context_window", "used_percentage"])
            .map(|used| used.floor().clamp(0.0, 100.0) as i64),
        tpm,
        cost_cents: cost_cents(number(&["cost", "total_usd"])),
        update: update::recent_update(update::notice_until(), now),
        ..StatusSnapshot::default()
    };
    status.collect_repo(
        &repo,
        settings,
        cwd,
        start,
        pr::Request {
            number: None,
            cache: "antigravity",
        },
    );
    let (five_hour, weekly) = rate_windows(&root["quota"], model, now);
    // The id is empty until the first message
    let usage = UsageState::until_started(text(&["session_id"]).is_some());
    status.collect_limits(settings, usage, five_hour, weekly, now);
    status.keep_visible(settings);
    status
}

/// "Gemini Carbon (Low)" without the effort, which is its own indicator.
/// Anything else in parentheses stays: "Orchestrator (Neon)" names a model.
fn model_name<'a>(name: &'a str, effort: Option<&str>) -> &'a str {
    name.strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .filter(|(_, suffix)| effort.is_some_and(|e| e.eq_ignore_ascii_case(suffix)))
        .map_or(name, |(model, _)| model)
}

/// The 5-hour and weekly limits the model draws on. Claude and GPT models
/// share one pair ("3p", third party) and Google's own share the other. None
/// for Orchestrator, which can plan with one and build with the other.
fn rate_windows(
    quota: &Value,
    model: &str,
    now: SystemTime,
) -> (Option<RateWindow>, Option<RateWindow>) {
    let (five_hour, weekly) = if model.starts_with("Gemini") {
        ("gemini-5h", "gemini-weekly")
    } else if model.starts_with("Claude") || model.starts_with("GPT") {
        ("3p-5h", "3p-weekly")
    } else {
        return (None, None);
    };
    (
        rate_window(&quota[five_hour], now),
        rate_window(&quota[weekly], now),
    )
}

fn rate_window(bucket: &Value, now: SystemTime) -> Option<RateWindow> {
    if bucket["disabled"] == true {
        return None;
    }
    // Antigravity leaves this out when it doesn't know, which isn't 0 left
    let used = 1.0 - bucket["remaining_fraction"].as_f64()?.clamp(0.0, 1.0);
    let resets_at = bucket["reset_time"]
        .as_str()
        .and_then(|t| humantime::parse_rfc3339(t).ok())
        .map(seconds)
        .or_else(|| Some(seconds(now).saturating_add(bucket["reset_in_seconds"].as_i64()?)));
    Some(RateWindow {
        // The nudge keeps 1 - 0.9 from reading as 9.9% used
        used_tenths: (used * 1000.0 + 1e-6).floor() as i64,
        // Missing until the limit is first used
        resets_at,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::*;

    #[test]
    fn only_antigravity_payloads() {
        assert!(payload(br#"{"product":"antigravity"}"#).is_some());
        assert!(payload(br#"{"product":"other"}"#).is_none());
        assert!(payload(br#"{"model":{"display_name":"Fable 5"}}"#).is_none());
        assert!(payload(br#"["antigravity"]"#).is_none());
        assert!(payload(b"not json").is_none());
    }

    #[test]
    fn model_names_drop_only_the_effort() {
        let name = |n| model_name(n, Some("xhigh"));
        assert_eq!(name("Gemini Carbon (XHigh)"), "Gemini Carbon");
        assert_eq!(name("Claude Opus 5.5 (XHigh)"), "Claude Opus 5.5");
        assert_eq!(name("Orchestrator (Neon)"), "Orchestrator (Neon)");
        assert_eq!(name("Gemini Carbon"), "Gemini Carbon");
        assert_eq!(
            model_name("Gemini Carbon (Low)", None),
            "Gemini Carbon (Low)"
        );
    }

    #[test]
    fn limits_follow_the_model() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let quota = json!({
            "gemini-5h": {"remaining_fraction": 0.9},
            "3p-5h": {"remaining_fraction": 0.2},
        });
        let used = |model| rate_windows(&quota, model, now).0.unwrap().used_tenths;
        assert_eq!(used("Gemini Carbon (Low)"), 100);
        assert_eq!(used("Claude Opus 5.5 (High)"), 800);
        assert_eq!(used("GPT-OSS 120B (Medium)"), 800);
        assert!(rate_windows(&quota, "Gemini Carbon", now).1.is_none());
        assert!(rate_windows(&quota, "Orchestrator (Neon)", now).0.is_none());
        assert!(rate_windows(&quota, "", now).0.is_none());
    }

    #[test]
    fn quota_buckets() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let window = |bucket: Value| rate_window(&bucket, now);
        let reset = |bucket: Value| window(bucket).unwrap().resets_at;
        assert_eq!(
            reset(
                json!({"remaining_fraction": 1, "reset_time": "1970-01-01T01:00:00Z", "reset_in_seconds": 5})
            ),
            Some(3600)
        );
        assert_eq!(
            reset(json!({"remaining_fraction": 1, "reset_in_seconds": 60})),
            Some(1060)
        );
        assert_eq!(reset(json!({"remaining_fraction": 1})), None);
        assert!(window(json!({"remaining_amount": 3})).is_none());
        assert!(window(json!({"remaining_fraction": 0.5, "disabled": true})).is_none());
        assert!(window(Value::Null).is_none());
    }
}
