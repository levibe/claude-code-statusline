//! The JSON payload Claude Code pipes to the statusline on stdin.
//!
//! Every field is optional and validated on its own: a missing or malformed
//! field falls back to a default (or hides its indicator) without affecting
//! the others, and input that isn't JSON at all yields an all-default payload.

use serde_json::Value;

pub struct RateWindow {
    /// `used_percentage` as written in the payload (digits and at most one
    /// dot), kept as text so its first decimal can be read without float
    /// rounding (2.3 * 10 is 22.999… in binary).
    pub pct: String,
    /// Reset time, epoch seconds.
    pub resets_at: Option<i64>,
}

pub struct Payload {
    pub cwd: String,
    /// The directory Claude Code was started in, which stays put as `cwd`
    /// moves around inside the project.
    pub project_dir: String,
    pub session_id: String,
    pub transcript_path: String,
    /// Context usage percentage as Claude Code sends it.
    pub used: Option<i64>,
    /// Validated model name, or "unknown".
    pub model: String,
    pub ctx_size: i64,
    pub duration_ms: i64,
    /// Session cost in US cents, rounded; 0 when missing, not a positive
    /// number, under half a cent, or a billion dollars or more.
    pub cost_cents: i64,
    pub five_hour: Option<RateWindow>,
    pub seven_day: Option<RateWindow>,
    pub cache_warm: bool,
    /// Prompt cache expiry, epoch seconds; None when the last response
    /// reported no cache tokens.
    pub cache_expires: Option<i64>,
    /// The open PR Claude Code found for the branch (its footer badge's).
    pub pr_number: Option<i64>,
}

pub fn cost_cents(usd: Option<f64>) -> i64 {
    usd.filter(|&usd| usd > 0.0 && usd < 1e9)
        .map_or(0, |usd| (usd * 100.0 + 0.5).floor() as i64)
}

impl Payload {
    pub fn parse(raw: &[u8]) -> Self {
        let root: Value = serde_json::from_slice(raw).unwrap_or(Value::Null);
        let at = |path: &[&str]| path.iter().try_fold(&root, |v, key| v.get(key));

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
            used: Some(floor(at(&["context_window", "used_percentage"]))),
            model,
            ctx_size: floor(at(&["context_window", "context_window_size"])),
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
    Some(RateWindow {
        pct,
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

/// The folder name `dir` shows: `~` at home, otherwise the last component
/// of `path`. None for `/`, an empty path, or a name with nothing visible.
/// Trailing slashes on either side don't stop home from matching.
pub fn folder(path: &str, home: &str) -> Option<String> {
    let home = home.trim_end_matches('/');
    if !home.is_empty() && path.trim_end_matches('/') == home {
        return Some("~".to_owned());
    }
    printable(path.split('/').rfind(|c| !c.is_empty()).unwrap_or(""))
}

/// A name made safe to print: control, zero-width, and bidi characters are
/// dropped so it can't move the cursor, recolor the line, or reverse what
/// follows. None when nothing visible is left.
pub fn printable(s: &str) -> Option<String> {
    let s: String = s
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible_format(c))
        .collect();
    (!s.trim().is_empty()).then_some(s)
}

/// Zero-width, bidi, and line-separator characters, which `is_control` lets
/// through. The zero-width joiner (U+200D) stays: emoji sequences need it.
/// statusline.sh drops the same set.
pub(crate) fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'
            | '\u{200C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// A number made only of ASCII digits, as statusline.sh's `case *[!0-9]*`
/// accepts; None for anything else, or one too large for i64.
pub fn parse_digits(s: &str) -> Option<i64> {
    is_digits(s).then(|| s.parse().ok()).flatten()
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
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
        assert_eq!(p.used, Some(0));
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
        assert_eq!(five.pct, "80.5");
        assert_eq!(five.resets_at, Some(1_700_000_000));
        assert!(p.seven_day.is_none());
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

    #[test]
    fn folder_names() {
        assert_eq!(folder("/work/app", "/home/me").as_deref(), Some("app"));
        assert_eq!(folder("/work/app//", "/home/me").as_deref(), Some("app"));
        assert_eq!(folder("/home/me", "/home/me").as_deref(), Some("~"));
        assert_eq!(folder("/home/me/", "/home/me").as_deref(), Some("~"));
        assert_eq!(folder("/home/me", "/home/me/").as_deref(), Some("~"));
        assert_eq!(folder("/home/me/src", "/home/me").as_deref(), Some("src"));
        assert_eq!(folder("/home/me", "").as_deref(), Some("me"));
        assert_eq!(folder("/", "/home/me"), None);
        assert_eq!(folder("", ""), None);
        assert_eq!(folder("/work/a\u{1b}[31mb", "").as_deref(), Some("a[31mb"));
        // A control character after the last slash is all that's left
        assert_eq!(folder("/work/app/\n", ""), None);
    }
}
