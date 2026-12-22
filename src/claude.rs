//! The JSON payload Claude Code pipes to the statusline on stdin.
//!
//! Every field is optional and validated on its own: a missing or malformed
//! field falls back to a default (or hides its indicator) without affecting
//! the others, and input that isn't JSON at all yields an all-default payload.

use std::thread;
use std::time::SystemTime;

use serde_json::Value;

use crate::input::{cost_cents, is_digits, parse_digits};
use crate::limits::RateWindow;
use crate::status::{PromptCache, Repo, StatusSnapshot, seconds};
use crate::{Settings, ansi, context, host, pr, render, session, tpm};

struct Payload {
    cwd: String,
    /// The directory Claude Code was started in, which stays put as `cwd`
    /// moves around inside the project.
    project_dir: String,
    session_id: String,
    transcript_path: String,
    /// Context usage percentage as Claude Code sends it, measured against the
    /// autocompact window.
    used: i64,
    /// Tokens in the context, which `used` is a percentage of a window of.
    used_tokens: i64,
    /// Validated model name, or "unknown".
    model: String,
    /// Reasoning effort, such as "high"; None when the model has no levels.
    effort: Option<String>,
    fast: bool,
    duration_ms: i64,
    /// Session cost in US cents, rounded; 0 when missing, not a positive
    /// number, under half a cent, or a billion dollars or more.
    cost_cents: i64,
    five_hour: Option<RateWindow>,
    seven_day: Option<RateWindow>,
    cache_warm: bool,
    /// Prompt cache expiry, epoch seconds; None when the last response
    /// reported no cache tokens.
    cache_expires: Option<i64>,
    /// The open PR Claude Code found for the branch (its footer badge's).
    pr_number: Option<i64>,
}

impl Payload {
    fn parse(raw: &[u8]) -> Self {
        let root: Value = serde_json::from_slice(raw).unwrap_or(Value::Null);
        let at = |path: &[&str]| crate::input::at(&root, path);

        let model = at(&["model", "display_name"])
            .and_then(Value::as_str)
            // jq's regex can't strip across a newline, so statusline.sh
            // rejects any name with one
            .filter(|m| !m.contains('\n'))
            .map(strip_parenthetical)
            .filter(|m| is_model_name(m))
            .unwrap_or_else(|| "unknown".to_owned());

        Payload {
            cwd: text(at(&["cwd"])),
            project_dir: text(at(&["workspace", "project_dir"])),
            session_id: text(at(&["session_id"])),
            transcript_path: text(at(&["transcript_path"])),
            used: floor(at(&["context_window", "used_percentage"])),
            used_tokens: floor(at(&["context_window", "total_input_tokens"])),
            model,
            effort: at(&["effort", "level"])
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
                .map(str::to_owned),
            fast: at(&["fast_mode"]) == Some(&Value::Bool(true)),
            duration_ms: floor(at(&["cost", "total_duration_ms"])),
            // Rounded to the cent, as statusline.sh rounds it in jq: floor
            // alone would show 0.29 (28.999… cents in binary) as $0.28
            cost_cents: cost_cents(at(&["cost", "total_cost_usd"]).and_then(Value::as_f64)),
            five_hour: rate_window(at(&["rate_limits", "five_hour"])),
            seven_day: rate_window(at(&["rate_limits", "seven_day"])),
            cache_warm: match at(&["prompt_cache", "warm"]) {
                Some(Value::Bool(warm)) => *warm,
                Some(Value::String(s)) => s == "true",
                _ => false,
            },
            cache_expires: at(&["prompt_cache", "expires_at"])
                .and_then(Value::as_f64)
                .map(|f| f.floor() as i64)
                .filter(|&s| s > 0),
            pr_number: at(&["pr", "number"])
                .and_then(Value::as_i64)
                .filter(|&n| n > 0),
        }
    }
}

/// A string or number as text; anything else is empty, as in statusline.sh's
/// jq `str`.
fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn floor(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_f64).map_or(0, |f| f.floor() as i64)
}

fn rate_window(v: Option<&Value>) -> Option<RateWindow> {
    let pct = text(v?.get("used_percentage"));
    let reset = text(v?.get("resets_at"));
    let pct_ok = !pct.is_empty()
        && pct.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && pct.bytes().filter(|&b| b == b'.').count() <= 1;
    if !pct_ok {
        return None;
    }
    // Match the shell's first decimal digit without rounding string inputs.
    let (whole, fraction) = pct.split_once('.').unwrap_or((&pct, ""));
    let whole = whole.parse::<i64>().unwrap_or(0);
    let tenth = fraction.bytes().next().map_or(0, |b| i64::from(b - b'0'));
    Some(RateWindow {
        used_tenths: whole.saturating_mul(10).saturating_add(tenth),
        resets_at: Some(parse_digits(&reset)?),
    })
}

/// Drop a parenthetical suffix such as " (1M context)".
fn strip_parenthetical(name: &str) -> String {
    match (name.find('('), name.rfind(')')) {
        (Some(open), Some(close)) if close > open => {
            let head = name[..open].trim_end_matches(' ');
            format!("{head}{}", &name[close + 1..])
        }
        _ => name.to_owned(),
    }
}

/// "Name N" or "Name N.N" (e.g. "Fable 5", "Opus 4.6"). Claude Code sometimes
/// hands over garbled names ("Op.6"); those are treated as unknown so they
/// don't pollute the per-session model cache.
fn is_model_name(s: &str) -> bool {
    let Some((name, version)) = s.split_once(' ') else {
        return false;
    };
    let mut chars = name.chars();
    let name_ok = chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && !chars.as_str().is_empty()
        && chars.all(|c| c.is_ascii_lowercase());
    let version_ok = match version.split_once('.') {
        Some((major, minor)) => is_digits(major) && is_digits(minor),
        None => is_digits(version),
    };
    name_ok && version_ok
}

pub fn statusline(raw: &[u8], settings: &Settings, now: SystemTime, truecolor: bool) -> String {
    let snapshot = snapshot(Payload::parse(raw), settings, now);
    ansi::encode(&render::fields(&snapshot, &settings.glyphs), truecolor)
}

fn snapshot(p: Payload, settings: &Settings, now: SystemTime) -> StatusSnapshot {
    let start = if p.project_dir.is_empty() {
        &p.cwd
    } else {
        &p.project_dir
    };
    let (repo, tpm) = thread::scope(|s| {
        let tpm = (!settings.hide.has("tpm"))
            .then(|| s.spawn(|| tpm::tokens_per_minute(&p.transcript_path, p.duration_ms, now)));
        let repo = Repo::read(
            &p.cwd,
            settings.opted_in("dir").then_some(start.as_str()),
            &settings.hide,
        )
        .unwrap_or_default();
        (repo, tpm.and_then(|h| h.join().ok()).unwrap_or(0))
    });
    let model = session::resolve_model(&session::safe_id(&p.session_id), &p.model, p.duration_ms);
    let mut status = StatusSnapshot {
        name: settings
            .opted_in("session")
            .then(|| session::name(&p.session_id))
            .flatten(),
        host: settings.opted_in("host").then(host::name).flatten(),
        model: Some(model),
        effort: p.effort,
        speed: p.fast.then_some("fast"),
        context: (!settings.hide.has("context"))
            .then(|| context::claude(p.used.clamp(0, 100), p.used_tokens, start)),
        tpm,
        cost_cents: p.cost_cents,
        cache: p.cache_expires.map(|expires| PromptCache {
            warm: p.cache_warm,
            remaining: expires.saturating_sub(seconds(now)),
        }),
        update: crate::update::recent_update(crate::update::notice_until(), now),
        ..StatusSnapshot::default()
    };
    status.collect_repo(
        &repo,
        settings,
        &p.cwd,
        start,
        pr::Request {
            number: p.pr_number,
            cache: "",
        },
    );
    let usage = session::UsageState::load(&session::safe_id(&p.session_id), seconds(now));
    status.collect_limits(settings, usage, p.five_hour, p.seven_day, now);
    status.keep_visible(settings);
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_names() {
        assert!(is_model_name("Opus 4.6"));
        assert!(is_model_name("Fable 5"));
        assert!(!is_model_name("Op.6"));
        assert!(!is_model_name("O 4"));
        assert!(!is_model_name("Opus 4.6.1"));
        assert!(!is_model_name("Opus"));
    }

    #[test]
    fn strips_parenthetical() {
        assert_eq!(strip_parenthetical("Opus 4.6 (1M context)"), "Opus 4.6");
        assert_eq!(strip_parenthetical("Opus 4.6"), "Opus 4.6");
        assert_eq!(strip_parenthetical("Opus (x"), "Opus (x");
    }

    #[test]
    fn a_newline_anywhere_in_the_model_is_unknown() {
        let p = Payload::parse(br#"{"model":{"display_name":"Opus 4.6 (a\nb)"}}"#);
        assert_eq!(p.model, "unknown");
    }

    #[test]
    fn garbage_input_defaults() {
        let p = Payload::parse(b"not json");
        assert_eq!(p.model, "unknown");
        assert_eq!(p.used, 0);
        assert!(p.five_hour.is_none());
    }

    #[test]
    fn text_fields_take_strings_and_numbers_only() {
        let p = Payload::parse(br#"{"session_id":true,"cwd":7,"transcript_path":["a"]}"#);
        assert_eq!(p.session_id, "");
        assert_eq!(p.cwd, "7");
        assert_eq!(p.transcript_path, "");
    }

    #[test]
    fn rate_window_needs_valid_pct_and_reset() {
        let p = Payload::parse(
            br#"{"rate_limits":{"five_hour":{"used_percentage":80.5,"resets_at":1700000000},
                "seven_day":{"used_percentage":10,"resets_at":"soon"}}}"#,
        );
        let five = p.five_hour.unwrap();
        assert_eq!(five.used_tenths, 805);
        assert_eq!(five.resets_at, Some(1_700_000_000));
        assert!(p.seven_day.is_none());
    }

    #[test]
    fn percentage_keeps_only_the_first_decimal() {
        let value = serde_json::json!({"used_percentage":"074.99999999999999999","resets_at":123});
        assert_eq!(rate_window(Some(&value)).unwrap().used_tenths, 749);
    }

    #[test]
    fn cost_rounds_to_the_cent() {
        let cents = |json: &str| Payload::parse(json.as_bytes()).cost_cents;
        assert_eq!(cents(r#"{"cost":{"total_cost_usd":0.29}}"#), 29);
        assert_eq!(cents(r#"{"cost":{"total_cost_usd":1.235}}"#), 124);
        assert_eq!(cents(r#"{"cost":{"total_cost_usd":0.004}}"#), 0);
        assert_eq!(cents(r#"{"cost":{"total_cost_usd":-3}}"#), 0);
        assert_eq!(cents(r#"{"cost":{"total_cost_usd":"1.50"}}"#), 0);
        assert_eq!(cents(r#"{"cost":{"total_cost_usd":1e300}}"#), 0);
    }
}
