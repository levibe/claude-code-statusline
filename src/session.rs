//! Per-session state in /tmp, in the same files and format as statusline.sh
//! so switching between the two mid-session keeps the cached model and the
//! rate limit first-use window.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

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
