//! Per-session state in /tmp, in the same files and format as statusline.sh
//! so switching between the two mid-session keeps the cached model and the
//! rate limit first-use window.

use std::collections::hash_map::RandomState;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::input::parse_digits;

const MODEL_STATE_PREFIX: &str = "claude-code-statusline-model";
const USAGE_STATE_PREFIX: &str = "claude-code-statusline-usage";
/// Seconds to show rate limits after a session's first invocation.
const USAGE_FIRST_WINDOW_S: i64 = 5;

/// The session id reduced to characters safe in a file name.
pub fn safe_id(session_id: &str) -> String {
    session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn state_path(prefix: &str, safe_id: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/{prefix}-{safe_id}"))
}

/// Write through a fresh, private temp file and a rename, as statusline.sh
/// does with mktemp: a concurrent run never reads the file half-written, a
/// link planted at the path is replaced, not followed, and the temp name
/// can't be guessed and planted in advance.
fn write_state(path: &Path, contents: &str) {
    let suffix = RandomState::new().build_hasher().finish();
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{suffix:016x}"));
    let tmp = PathBuf::from(tmp);
    let Ok(mut file) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
    else {
        return;
    };
    if file
        .write_all(contents.as_bytes())
        .and_then(|()| fs::rename(&tmp, path))
        .is_err()
    {
        let _ = fs::remove_file(&tmp);
    }
}

/// Per-session model cache: keeps a model change made in another session
/// from showing here before this session has new activity.
///
/// The file holds three lines: model, context_window_size, and duration_ms
/// when that model was recorded. The cached model is replaced only when
/// duration_ms has grown (this session processed a real turn) or gone
/// backwards (the session restarted). Returns the model and context size to
/// display.
pub fn resolve_model(safe_id: &str, model: &str, ctx_size: i64, duration_ms: i64) -> (String, i64) {
    let live = (model.to_owned(), ctx_size);
    if safe_id.is_empty() {
        return live;
    }
    let path = state_path(MODEL_STATE_PREFIX, safe_id);
    let known = model != "unknown";
    let record = || {
        if known {
            write_state(&path, &format!("{model}\n{ctx_size}\n{duration_ms}\n"));
        }
    };
    if !path.is_file() {
        // First invocation for this session; never cache an unknown model
        record();
        return live;
    }

    let contents = fs::read_to_string(&path).unwrap_or_default();
    let mut lines = contents.split('\n');
    let cached_model = lines.next().unwrap_or("");
    let mut cached_ctx = lines.next().unwrap_or("");
    let mut cached_duration = lines.next().unwrap_or("");
    // Legacy two-line cache: line 2 was duration_ms
    if !cached_ctx.is_empty() && cached_duration.is_empty() {
        cached_duration = cached_ctx;
        cached_ctx = "0";
    }
    let number = |s: &str| parse_digits(s).unwrap_or(0);
    let (cached_ctx, cached_duration) = (number(cached_ctx), number(cached_duration));

    if duration_ms < cached_duration || (duration_ms > cached_duration && known) {
        record();
        live
    } else if !cached_model.is_empty() {
        (cached_model.to_owned(), cached_ctx)
    } else {
        live
    }
}

/// Rate limit first-use state: the file's first line is the epoch second the
/// limits first rendered, and they stay visible for USAGE_FIRST_WINDOW_S
/// after that. Without a session id every invocation counts as the first.
pub struct UsageState {
    /// Where to record the first render: set only when there's a session id
    /// and no state file yet.
    create_at: Option<PathBuf>,
    pub first_usage: bool,
}

impl UsageState {
    pub fn load(safe_id: &str, now: i64) -> Self {
        if safe_id.is_empty() {
            return UsageState {
                create_at: None,
                first_usage: true,
            };
        }
        let path = state_path(USAGE_STATE_PREFIX, safe_id);
        if !path.is_file() {
            return UsageState {
                create_at: Some(path),
                first_usage: true,
            };
        }
        let created = fs::read_to_string(&path)
            .ok()
            // split, not lines(): a \r stays, as it does for sed and case
            .and_then(|s| parse_digits(s.split('\n').next()?));
        UsageState {
            create_at: None,
            first_usage: created.is_some_and(|c| now - c < USAGE_FIRST_WINDOW_S),
        }
    }

    /// Start the first-use window. Deferred until a window actually renders,
    /// so partial data doesn't burn the grace period.
    pub fn record_shown(&self, now: i64) {
        if let Some(path) = &self.create_at {
            write_state(path, &format!("{now}\n"));
        }
    }
}

/// The session's name from Claude Code's session registry, one
/// `<pid>.json` per process in `${CLAUDE_CONFIG_DIR:-~/.claude}/sessions`.
/// The statusline payload only carries a name the user set or the AI
/// generated, not the default one peer messaging uses, and /rename changes
/// it, so it's read on every run. A crashed pid's leftover record can share
/// the id with a resumed one, so the newest numeric updatedAt wins, and on a
/// tie the last file in byte order (as statusline.sh sorts them).
/// Control, zero-width, and bidi characters are dropped so a name can't move
/// the cursor, recolor the line, or reverse what follows.
pub fn name(session_id: &str) -> Option<String> {
    if session_id.is_empty() {
        return None;
    }
    let config = env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| Path::new(&h).join(".claude"))
        })?;
    let mut paths: Vec<PathBuf> = fs::read_dir(config.join("sessions"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    let mut newest: Option<(f64, Value)> = None;
    for path in paths {
        // *.json as the script's glob matches it: no dotfiles
        let hidden = path
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."));
        if hidden || path.extension() != Some(OsStr::new("json")) {
            continue;
        }
        // Only records that mention the id are parsed. Lossy, as jq reads a
        // stray non-UTF-8 byte in statusline.sh
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if !text.contains(session_id) {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if record.get("sessionId").and_then(Value::as_str) != Some(session_id) {
            continue;
        }
        let updated = record
            .get("updatedAt")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NEG_INFINITY);
        if newest.as_ref().is_none_or(|(t, _)| updated >= *t) {
            newest = Some((updated, record));
        }
    }
    let name: String = newest?
        .1
        .get("name")?
        .as_str()?
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible_format(c))
        .collect();
    (!name.trim().is_empty()).then_some(name)
}

/// Zero-width, bidi, and line-separator characters, which `is_control` lets
/// through. The zero-width joiner (U+200D) stays: emoji sequences need it.
/// statusline.sh drops the same set.
fn is_invisible_format(c: char) -> bool {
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
