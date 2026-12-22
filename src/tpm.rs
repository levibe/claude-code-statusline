//! Tokens per minute: a sliding window over the session transcript.
//!
//! The bolt measures work, not cost. Every assistant line in the transcript
//! carries a timestamp and the API's usage block, and the sum of fresh input,
//! cache writes, and cache reads is the size of the context that call saw.
//! A message's work is how much that context grew over the previous message
//! in the same file (the new tool results and user text) plus its output.
//! The previous output is part of that growth, since it joins the context for
//! the next call, so it is subtracted rather than counted twice. Re-reading
//! existing context, or rewriting it to cache after the cache went cold,
//! moves tokens between usage columns without growing the context, so it
//! doesn't register; line 2 already shows the cache going cold. A shrink
//! (compaction) counts as zero, and the first message in a file has nothing
//! to diff against, so only its output counts. Claude Code also writes
//! synthetic assistant entries after API errors, with an id and timestamp but
//! no usage; anything with no input context is dropped so it can't become a
//! zero baseline that makes the next real response look like all new work.
//! Streaming repeats a message id once per content block with a growing
//! output count, so each id is taken at its largest output. Subagent
//! transcripts are summed the same way.
//!
//! The window is capped at the session's own lifetime (total_duration_ms,
//! which restarts from zero on resume even though cost carries over), so a
//! resumed session doesn't inherit pre-resume messages and a fresh one gets a
//! real rate from its first response, with a one-minute floor so that first
//! response isn't divided by a handful of seconds. The floor widens the
//! divisor only, never the lookback, so a session resumed seconds ago still
//! sees nothing from the previous process. Only files modified inside the
//! window are read, and only their last 16MB.
//!
//! The cutoff is a UTC ISO-8601 string compared lexically against the
//! transcript's timestamps, which are always UTC with a Z suffix.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

pub const WINDOW_MS: i64 = 300_000;
/// Floor on the divisor: never divide a single early response by a few seconds.
const WINDOW_MIN_MS: i64 = 60_000;
/// Bytes read from the end of each transcript file. A busy five minutes can
/// write several MB.
const TAIL_BYTES: u64 = 16 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

pub fn tokens_per_minute(transcript_path: &str, duration_ms: i64, now: SystemTime) -> i64 {
    if transcript_path.is_empty() || duration_ms <= 0 {
        return 0;
    }
    let lookback_ms = duration_ms.min(WINDOW_MS);
    let now_s = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let cutoff = SystemTime::UNIX_EPOCH
        + Duration::from_secs(now_s.saturating_sub((lookback_ms / 1000) as u64));
    // .000Z keeps a fractional timestamp in the cutoff second from sorting below it
    let cutoff = humantime::format_rfc3339_millis(cutoff).to_string();

    let tokens: i64 = window_files(transcript_path, now)
        .iter()
        .filter_map(|f| read_tail(f))
        .map(|tail| work_since(&tail, &cutoff))
        .sum();
    rate(tokens, lookback_ms)
}

pub fn rate(tokens: i64, duration_ms: i64) -> i64 {
    tokens.max(0).saturating_mul(60_000) / duration_ms.clamp(WINDOW_MIN_MS, WINDOW_MS)
}

/// The transcript and its subagent transcripts, if modified within the window
/// (plus a minute of slack; the timestamp cutoff enforces the exact edge).
fn window_files(transcript_path: &str, now: SystemTime) -> Vec<PathBuf> {
    let since = now - Duration::from_millis((WINDOW_MS + 60_000) as u64);
    let subagents = Path::new(
        transcript_path
            .strip_suffix(".jsonl")
            .unwrap_or(transcript_path),
    )
    .join("subagents");
    let children = fs::read_dir(subagents)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()));
    std::iter::once(PathBuf::from(transcript_path))
        .chain(children)
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .filter(|p| {
            fs::metadata(p).is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t > since))
        })
        .collect()
}

fn read_tail(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size > TAIL_BYTES {
        // Start on a whole-MiB boundary, as statusline.sh's dd does; the
        // partial first line fails to parse and drops out
        file.seek(SeekFrom::Start((size - TAIL_BYTES) / MIB * MIB))
            .ok()?;
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    Some(buf)
}

struct Message {
    ts: String,
    ctx: i64,
    out: i64,
}

/// Tokens of work in one transcript's messages at or after `cutoff`.
fn work_since(transcript: &[u8], cutoff: &str) -> i64 {
    let marker = memchr::memmem::Finder::new(br#""type":"assistant""#);
    let mut by_id: HashMap<String, Message> = HashMap::new();
    for line in transcript.split(|&b| b == b'\n') {
        if marker.find(line).is_none() {
            continue;
        }
        let Some((id, msg)) = parse_message(line) else {
            continue;
        };
        match by_id.get(&id) {
            Some(seen) if seen.out > msg.out => {}
            _ => {
                by_id.insert(id, msg);
            }
        }
    }

    let mut messages: Vec<(String, Message)> = by_id.into_iter().collect();
    messages.sort_by(|(a_id, a), (b_id, b)| a.ts.cmp(&b.ts).then_with(|| a_id.cmp(b_id)));
    let mut total = 0;
    let mut prev: Option<&Message> = None;
    for (_, m) in &messages {
        if m.ts.as_str() >= cutoff {
            let growth = prev.map_or(0, |p| (m.ctx - p.ctx - p.out).max(0));
            total += m.out + growth;
        }
        prev = Some(m);
    }
    total
}

fn parse_message(line: &[u8]) -> Option<(String, Message)> {
    let v: Value = serde_json::from_slice(line).ok()?;
    if v.get("type")?.as_str()? != "assistant" {
        return None;
    }
    let ts = v.get("timestamp")?.as_str()?;
    if !is_utc_timestamp(ts) {
        return None;
    }
    let message = v.get("message")?;
    // Keyed by the id's JSON text, so a numeric 1 and a string "1" stay
    // separate messages, as they do in statusline.sh's jq
    let id = match message.get("id")? {
        Value::Null => return None,
        id => id.to_string(),
    };
    let usage = message.get("usage");
    let tokens = |key: &str| {
        usage
            .and_then(|u| u.get(key))
            .and_then(|n| n.as_i64().or_else(|| n.as_f64().map(|f| f.floor() as i64)))
            .unwrap_or(0)
    };
    let ctx = tokens("input_tokens")
        + tokens("cache_creation_input_tokens")
        + tokens("cache_read_input_tokens");
    if ctx <= 0 {
        return None;
    }
    Some((
        id,
        Message {
            ts: ts.to_owned(),
            ctx,
            out: tokens("output_tokens"),
        },
    ))
}

/// YYYY-MM-DDT…Z
fn is_utc_timestamp(ts: &str) -> bool {
    let b = ts.as_bytes();
    b.len() >= 12
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
        && b[10] == b'T'
        && b[b.len() - 1] == b'Z'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ts: &str, id: &str, input: i64, cc: i64, cr: i64, out: i64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","message":{{"id":"{id}","usage":{{"input_tokens":{input},"cache_creation_input_tokens":{cc},"cache_read_input_tokens":{cr},"output_tokens":{out}}}}}}}"#
        )
    }

    #[test]
    fn growth_plus_output() {
        let t = [
            line("2026-01-01T00:00:00.000Z", "a", 0, 0, 1000, 0),
            line("2026-01-01T00:00:10.000Z", "b", 0, 500, 1000, 100),
        ]
        .join("\n");
        assert_eq!(work_since(t.as_bytes(), "2026-01-01T00:00:00.000Z"), 600);
    }

    #[test]
    fn baseline_before_cutoff_still_diffs() {
        let t = [
            line("2026-01-01T00:00:00.000Z", "a", 0, 0, 1000, 50),
            line("2026-01-01T00:10:00.000Z", "b", 0, 0, 1300, 100),
        ]
        .join("\n");
        assert_eq!(work_since(t.as_bytes(), "2026-01-01T00:05:00.000Z"), 350);
    }

    #[test]
    fn streaming_takes_largest_output_and_skips_empty_usage() {
        let t = [
            line("2026-01-01T00:00:00.000Z", "a", 0, 0, 1000, 10),
            line("2026-01-01T00:00:00.000Z", "a", 0, 0, 1000, 90),
            line("2026-01-01T00:00:05.000Z", "err", 0, 0, 0, 0),
            line("2026-01-01T00:00:10.000Z", "b", 0, 0, 1090, 5),
        ]
        .join("\n");
        assert_eq!(work_since(t.as_bytes(), "2026-01-01T00:00:00.000Z"), 95);
    }

    #[test]
    fn numeric_and_string_ids_stay_separate() {
        let t = [
            r#"{"type":"assistant","timestamp":"2026-01-01T00:00:00.000Z","message":{"id":1,"usage":{"cache_read_input_tokens":1000,"output_tokens":10}}}"#,
            r#"{"type":"assistant","timestamp":"2026-01-01T00:00:01.000Z","message":{"id":"1","usage":{"cache_read_input_tokens":1010,"output_tokens":20}}}"#,
        ]
        .join("\n");
        assert_eq!(work_since(t.as_bytes(), "2026-01-01T00:00:00.000Z"), 30);
    }

    #[test]
    fn timestamps() {
        assert!(is_utc_timestamp("2026-01-01T00:00:00.000Z"));
        assert!(!is_utc_timestamp("2026-01-01 00:00:00"));
        assert!(!is_utc_timestamp("2026-01-01T00:00:00+01:00"));
    }
}
