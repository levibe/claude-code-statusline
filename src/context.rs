//! Context usage, scaled so 100% is where the app compacts by itself.
//!
//! Claude Code measures used_percentage against the autocompact window, but
//! compacts RESERVE tokens before that window fills (a 400k window compacts at
//! 367k, 1M at 967k), so the percentage as sent tops out around 92% on a 400k
//! window. The payload doesn't carry the window's size; it's worked out from
//! the token count and the percentage.
//!
//! Codex compacts at 90% of the model's window, but reports 95% of it as the
//! window's size, so compaction is at 18/19 of that size. It can't be turned
//! off, only moved earlier by the settings in CodexLimits, which the state it
//! sends leaves out, so they're read from Codex's config.

use std::env;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::session::config_dir;

/// Tokens Claude Code keeps free below the window. Observed, not documented.
const RESERVE: i64 = 33_000;
/// Claude Code's smallest window is 100k; the slack is for used_percentage
/// being rounded. Anything under this isn't a real window.
const MIN_WINDOW: i64 = 90_000;
/// Below this, a whole-number percentage is too coarse to work the window out
/// from, and scaling would move it by a few points at most.
const MIN_USED: i64 = 10;
/// Keeps a malformed token count from overflowing.
const MAX_TOKENS: i64 = 999_999_999_999;

/// `used` (0-100, as sent) as a percentage of the autocompact point. With
/// autocompact off nothing compacts and Claude Code measures against the full
/// context window, so it's returned as is. `start` is the directory Claude
/// Code was started in.
pub fn claude(used: i64, tokens: i64, start: &str) -> i64 {
    let scaled = scale(used, tokens);
    if scaled == used || autocompact_off(start) {
        used
    } else {
        scaled
    }
}

/// The settings that make Codex compact earlier than it would by default.
#[derive(Clone, Copy, Default)]
pub struct CodexLimits {
    /// model_auto_compact_token_limit
    tokens: Option<f64>,
    /// model_post_turn_compact_threshold_percent: compacts after a turn that
    /// ends past this percentage of the reported size
    post_turn_percent: Option<f64>,
}

/// Codex's context as a percentage of the lowest point it compacts at. The
/// token count is exact; the percentage, which leaves out Codex's first 12k
/// tokens, stands in when there's no count. None without either.
pub fn codex(
    percent: Option<f64>,
    tokens: Option<f64>,
    size: Option<f64>,
    limits: CodexLimits,
) -> Option<i64> {
    let shown = match size.filter(|&s| s > 0.0) {
        Some(size) => {
            let tokens = tokens.or_else(|| Some(percent? * size / 100.0))?;
            let post_turn = limits.post_turn_percent.map(|p| size * p / 100.0);
            let point = [limits.tokens, post_turn]
                .into_iter()
                .flatten()
                .fold(size * 18.0 / 19.0, f64::min);
            tokens * 100.0 / point
        }
        None => percent? * 19.0 / 18.0,
    };
    // The nudge keeps rounding error from showing the exact point as 99
    Some((shown + 1e-9).floor().clamp(0.0, 100.0) as i64)
}

/// The limits Codex runs with, from its user config and the selected
/// profile's, which wins. Managed, project and command-line
/// settings aren't read.
pub fn codex_limits(home: &Path, profile: Option<&str>) -> CodexLimits {
    let mut limit = None;
    let mut post_turn = None;
    let mut scope = None;
    let profile = profile.map(|name| format!("{name}.config.toml"));
    for file in [Some("config.toml"), profile.as_deref()]
        .into_iter()
        .flatten()
    {
        let Some(config) = fs::read_to_string(home.join(file))
            .ok()
            .and_then(|text| text.parse::<toml::Table>().ok())
        else {
            continue;
        };
        if let Some(n) = config
            .get("model_auto_compact_token_limit")
            .and_then(toml::Value::as_integer)
        {
            limit = Some(n);
        }
        if let Some(n) = config
            .get("model_post_turn_compact_threshold_percent")
            .and_then(toml::Value::as_integer)
        {
            post_turn = Some(n);
        }
        if let Some(s) = config
            .get("model_auto_compact_token_limit_scope")
            .and_then(toml::Value::as_str)
        {
            scope = Some(s.to_owned());
        }
    }
    // The other scope counts only tokens after a prefix whose size Codex
    // doesn't send
    if scope.is_some_and(|s| s != "total") {
        limit = None;
    }
    // Zero turns the turn-end one off
    let positive = |n: Option<i64>| n.filter(|&n| n > 0).map(|n| n as f64);
    CodexLimits {
        tokens: positive(limit),
        post_turn_percent: positive(post_turn),
    }
}

/// Returned as is when the token count is missing or doesn't fit `used`.
fn scale(used: i64, tokens: i64) -> i64 {
    if used < MIN_USED || !(1..=MAX_TOKENS).contains(&tokens) {
        return used;
    }
    let window = window(used, tokens);
    if window < MIN_WINDOW {
        return used;
    }
    (tokens * 100 / (window - RESERVE)).min(100)
}

/// The autocompact window `used` is a percentage of. That percentage is
/// rounded, so the estimate drifts as tokens grow and the result could go
/// down; a round size within the rounding is taken as the real one.
fn window(used: i64, tokens: i64) -> i64 {
    let estimate = tokens * 100 / used;
    [500_000, 100_000, 50_000, 10_000]
        .into_iter()
        .map(|step| (estimate + step / 2) / step * step)
        .find(|w| (w * used - tokens * 100).abs() <= *w)
        .unwrap_or(estimate)
}

fn autocompact_off(start: &str) -> bool {
    let set = |var| {
        env::var(var)
            .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
    };
    if set("DISABLE_AUTO_COMPACT") || set("DISABLE_COMPACT") {
        return true;
    }
    // Highest precedence first; the first file with the key decides
    let project = (!start.is_empty()).then(|| Path::new(start).join(".claude"));
    [
        project.as_ref().map(|d| d.join("settings.local.json")),
        project.as_ref().map(|d| d.join("settings.json")),
        config_dir().map(|d| d.join("settings.json")),
    ]
    .into_iter()
    .flatten()
    .find_map(|path| {
        let settings: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        settings.get("autoCompactEnabled")?.as_bool()
    })
    .is_some_and(|enabled| !enabled)
}

#[cfg(test)]
mod tests {
    use super::{CodexLimits, codex, scale};

    #[test]
    fn reaches_100_where_claude_code_compacts() {
        // 400k window, compacts at 367k
        assert_eq!(scale(89, 356_000), 97);
        assert_eq!(scale(90, 362_000), 98);
        assert_eq!(scale(92, 367_000), 100);
        // 1M window, compacts at 967k
        assert_eq!(scale(50, 500_000), 51);
        assert_eq!(scale(97, 967_000), 100);
        // Past the point
        assert_eq!(scale(100, 400_000), 100);
    }

    #[test]
    fn never_drops_as_the_context_grows() {
        for window in [
            100_000, 150_000, 200_000, 300_000, 400_000, 500_000, 1_000_000,
        ] {
            // used_percentage rounded down, then to the nearest
            for half in [0, window / 2] {
                let mut last = 0;
                for tokens in (window / 100..=window).step_by(100) {
                    let shown = scale((tokens * 100 + half) / window, tokens);
                    assert!(shown >= last, "{window} {tokens}: {last} to {shown}");
                    last = shown;
                }
                assert_eq!(last, 100);
            }
        }
    }

    #[test]
    fn unchanged_without_a_usable_token_count() {
        assert_eq!(scale(0, 5_000), 0);
        assert_eq!(scale(9, 18_000), 9);
        assert_eq!(scale(50, 0), 50);
        assert_eq!(scale(50, -1), 50);
        assert_eq!(scale(50, 5_000), 50);
        assert_eq!(scale(50, i64::MAX), 50);
    }

    #[test]
    fn codex_reaches_100_where_it_compacts() {
        // A 272k model, reported as 258.4k, compacts at 244.8k
        let at = |tokens| {
            codex(
                Some(1.0),
                Some(tokens),
                Some(258_400.0),
                CodexLimits::default(),
            )
        };
        assert_eq!(at(244_799.0), Some(99));
        assert_eq!(at(244_800.0), Some(100));
        assert_eq!(at(258_400.0), Some(100));
        assert_eq!(at(0.0), Some(0));
        // An 872k one, reported as 828.4k, at 784.8k
        assert_eq!(
            codex(
                None,
                Some(784_800.0),
                Some(828_400.0),
                CodexLimits::default()
            ),
            Some(100)
        );
    }

    #[test]
    fn codex_without_a_token_count_or_a_size() {
        assert_eq!(
            codex(Some(90.0), None, Some(258_400.0), CodexLimits::default()),
            Some(95)
        );
        assert_eq!(
            codex(Some(90.0), Some(5.0), None, CodexLimits::default()),
            Some(95)
        );
        assert_eq!(
            codex(None, Some(5.0), Some(0.0), CodexLimits::default()),
            None
        );
        assert_eq!(codex(None, None, None, CodexLimits::default()), None);
    }

    #[test]
    fn codex_compacts_at_a_lower_limit_only() {
        let limits = |tokens| CodexLimits {
            tokens: Some(tokens),
            ..CodexLimits::default()
        };
        let at = |tokens, limit| codex(None, Some(tokens), Some(258_400.0), limits(limit));
        assert_eq!(at(100_000.0, 200_000.0), Some(50));
        assert_eq!(at(200_000.0, 200_000.0), Some(100));
        // Codex caps the limit at 90% of the model's window
        assert_eq!(at(244_799.0, 900_000.0), Some(99));
    }
}
