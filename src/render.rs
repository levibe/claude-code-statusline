//! Segment formatting and colors.
//!
//! Line 1: ⌂ name  dir/  ⌥ branch  +N -N  ✦ model  ██▒░░ N%  ϟ N tpm  $N.NN
//! Line 2: 5h N% XhYm  7d N% XdYh  cache Nm  ✔ statusline N.N.N

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::git::{Branch, Diff};

const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[38;5;247m";
const RED: &str = "\x1b[38;5;203m";
const ORANGE: &str = "\x1b[38;5;208m";
const YELLOW: &str = "\x1b[38;5;220m";
const GREEN: &str = "\x1b[38;5;114m";
const WHITE: &str = "\x1b[38;5;255m";
const LIGHT: &str = "\x1b[38;5;252m";
const COUNTDOWN: &str = "\x1b[2;38;5;249m";
pub const SEP: &str = "  ";

/// Show the prompt cache countdown at or below this many seconds left.
const CACHE_SHOW_S: i64 = 900;

/// Past 19 terminal columns, keep up to 9 columns per side around an
/// ellipsis, so a full ticket id (PRO-14555) survives the cut and so does a
/// collision suffix. Columns, not characters: CJK and most emoji take two, as
/// unicode-width counts them (terminals disagree on a few emoji). The cut falls
/// between grapheme clusters, so an accent stays on its letter and an emoji
/// sequence stays whole.
pub fn middle_truncate(s: &str) -> String {
    const MAX: usize = 19;
    const SIDE: usize = 9;
    if s.width() <= MAX {
        return s.to_owned();
    }
    let graphemes: Vec<&str> = s.graphemes(true).collect();
    // Each side is measured as a whole, since some pairs (Arabic lam-alef)
    // are narrower together than apart
    let fits = |side: &[&str]| side.concat().width() <= SIDE;
    let head = (0..=graphemes.len())
        .take_while(|&i| fits(&graphemes[..i]))
        .last()
        .unwrap_or(0);
    let tail = (head..=graphemes.len())
        .rev()
        .take_while(|&i| fits(&graphemes[i..]))
        .last()
        .unwrap_or(graphemes.len());
    format!(
        "{}…{}",
        graphemes[..head].concat(),
        graphemes[tail..].concat()
    )
}

/// The session's name, dim, so it labels the terminal without competing with
/// the branch.
pub fn session_name(name: &str) -> String {
    format!("{DIM}⌂ {}{RESET}", middle_truncate(name))
}

/// The project's folder name, dim like the session name, with a trailing
/// slash as `ls -F` marks folders. Truncated first, so the slash always shows.
pub fn dir(name: &str) -> String {
    format!("{DIM}{}/{RESET}", middle_truncate(name))
}

/// Commits not pushed (↑) and not pulled (↓), dim, joined to the branch.
pub fn ahead_behind(ahead: u64, behind: u64) -> Option<String> {
    let parts: Vec<String> = [("↑", ahead), ("↓", behind)]
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(g, n)| format!("{g}{n}"))
        .collect();
    (!parts.is_empty()).then(|| format!(" {DIM}{}{RESET}", parts.join(" ")))
}

/// The PR number and where it stands, colored by state and linked to where
/// you'd go next (OSC 8, as Claude Code's statusline docs write it).
pub fn pr(s: &crate::pr::Status) -> String {
    use crate::pr::State;
    let (color, reason) = match &s.state {
        State::CheckFailed(name) => (RED, format!("{} failed", middle_truncate(name))),
        State::ChecksFailed(n) => (RED, format!("{n} checks failed")),
        State::Conflict => (ORANGE, "merge conflict".to_owned()),
        State::ChangesRequested => (ORANGE, "changes requested".to_owned()),
        State::Running { done, total } => (YELLOW, format!("checks running {done}/{total}")),
        State::AwaitingReview => (YELLOW, "awaiting review".to_owned()),
        State::Draft => (DIM, "draft".to_owned()),
        State::Open => (DIM, "open".to_owned()),
        State::Ready => (GREEN, "ready to merge".to_owned()),
        State::Merged => ("\x1b[38;5;140m", "merged".to_owned()), // GitHub's merged purple
    };
    format!(
        "\x1b]8;;{}\x07{color}#{} {reason}{RESET}\x1b]8;;\x07",
        s.link, s.number
    )
}

pub fn branch(b: &Branch) -> String {
    let (glyph, color) = if b.worktree {
        ("⧉", "\x1b[38;5;182m") // a parallel copy of the repo, in light mauve
    } else {
        ("⌥", "\x1b[38;5;116m") // main checkout, cyan
    };
    match &b.pair {
        // Worktree folder leads; the branch trails dimmed
        Some((folder, branch)) => format!("{color}{glyph} {folder}{RESET} {DIM}{branch}{RESET}"),
        None => format!("{color}{glyph} {}{RESET}", b.name),
    }
}

pub fn diff(d: &Diff) -> Option<String> {
    let mut s = String::new();
    if d.capped {
        s += &format!("{YELLOW}⚠ +{}{RESET}", d.added);
    } else if d.added > 0 {
        s += &format!("{GREEN}+{}{RESET}", d.added);
    }
    if d.removed > 0 {
        if d.added > 0 {
            s.push(' ');
        }
        s += &format!("{RED}-{}{RESET}", d.removed);
    }
    (!s.is_empty()).then_some(s)
}

pub fn model(name: &str, ctx_size: i64) -> String {
    let one_m = if ctx_size >= 1_000_000 {
        format!(" {LIGHT}1M{RESET}")
    } else {
        String::new()
    };
    format!("{LIGHT}✦ {name}{RESET}{one_m}")
}

/// A 5-character bar in 4 shades (░▒▓█), 20 visual steps.
pub fn context(used: i64) -> String {
    let bar: String = (0..5)
        .map(|i| match used.saturating_sub(i * 20) {
            r if r >= 20 => '█',
            r if r >= 13 => '▓',
            r if r >= 7 => '▒',
            _ => '░',
        })
        .collect();
    let color = match used {
        90.. => RED, // compaction imminent or past
        75.. => ORANGE,
        50.. => YELLOW,
        35.. => "\x1b[38;5;148m", // yellow-green
        _ => DIM,
    };
    format!("{color}{bar} {used}%{RESET}")
}

/// The version the binary just updated itself to, in the soft green of
/// Claude Code's own "Update installed".
pub fn updated(version: &str) -> String {
    format!("{GREEN}✔ statusline {version}{RESET}")
}

pub fn tpm(tpm: i64) -> Option<String> {
    if tpm <= 0 {
        return None;
    }
    let display = match tpm {
        100_000_000.. => format!("{}M", tpm / 1_000_000),
        1_000_000.. => format!("{}.{}M", tpm / 1_000_000, tpm % 1_000_000 / 100_000),
        100_000.. => format!("{}k", tpm / 1000),
        1000.. => format!("{}.{}k", tpm / 1000, tpm % 1000 / 100),
        _ => tpm.to_string(),
    };
    let bolt_color = match tpm {
        1_000_000.. => "\x1b[38;5;198m", // hot pink: ludicrous, likely a measurement glitch
        20_000.. => "\x1b[38;5;57m",     // deep violet
        10_000.. => RED,
        5000.. => ORANGE,
        1000.. => YELLOW,
        _ => "",
    };
    let bolt = if bolt_color.is_empty() {
        "ϟ".to_owned()
    } else {
        format!("{bolt_color}ϟ{DIM}")
    };
    Some(format!("{DIM}{bolt} {display} tpm{RESET}"))
}

/// Session cost, dim: dollars and cents under $1000, then rounded to the
/// nearest dollar. None at zero cents.
pub fn cost(cents: i64) -> Option<String> {
    match cents {
        ..=0 => None,
        100_000.. => Some(format!("{DIM}${}{RESET}", (cents + 50) / 100)),
        _ => Some(format!("{DIM}${}.{:02}{RESET}", cents / 100, cents % 100)),
    }
}

fn fmt_countdown(s: i64) -> String {
    match s {
        86_400.. => format!("{}d {}h", s / 86_400, s % 86_400 / 3600),
        3600.. => format!("{}h {}m", s / 3600, s % 3600 / 60),
        60.. => format!("{}m", s / 60),
        _ => format!("{s}s"),
    }
}

fn usage_color(pct: i64) -> &'static str {
    match pct {
        90.. => RED,
        75.. => ORANGE,
        50.. => YELLOW,
        _ => DIM,
    }
}

pub fn rate_window(label: &str, pct: i64, remaining: i64) -> String {
    let value_color = if pct >= 50 { usage_color(pct) } else { WHITE };
    format!(
        "{}{label} {value_color}{pct}%{RESET} {COUNTDOWN}{}{RESET}",
        usage_color(pct),
        fmt_countdown(remaining)
    )
}

/// The prompt cache countdown, or `cache cold`. Warmth comes from expires_at
/// against the clock rather than the `warm` flag: Claude Code re-runs the
/// statusline the moment a warm cache reaches expires_at, but the payload it
/// hands over may still say warm. None while comfortably warm.
pub fn cache(warm: bool, expires_at: i64, now: i64) -> Option<String> {
    let left = expires_at - now;
    if !warm || left <= 0 {
        return Some(format!("\x1b[38;5;63mcache cold{RESET}")); // blue
    }
    if left > CACHE_SHOW_S {
        return None;
    }
    let color = match left {
        ..300 => RED,
        300..600 => ORANGE,
        _ => YELLOW,
    };
    // A refresh tick can't support second precision
    let countdown = if left < 60 {
        "<1m".to_owned()
    } else {
        fmt_countdown(left)
    };
    Some(format!("{color}cache {countdown}{RESET}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation() {
        assert_eq!(middle_truncate("short"), "short");
        assert_eq!(
            middle_truncate("1234567890123456789"),
            "1234567890123456789"
        );
        assert_eq!(
            middle_truncate("PRO-14555-some-long-name"),
            "PRO-14555…long-name"
        );
        assert_eq!(middle_truncate("ééééééééééééééééééééé").chars().count(), 19);
    }

    #[test]
    fn truncation_counts_columns() {
        // 11 CJK characters are 22 columns: 4 per side (8 columns) fit
        assert_eq!(
            middle_truncate("日本語のブランチ名です"),
            "日本語の…チ名です"
        );
        assert_eq!(middle_truncate("日本語のブランチ名"), "日本語のブランチ名");
        // Mixed: ASCII head, wide tail
        assert_eq!(middle_truncate("feature-日本語の説明"), "feature-…語の説明");
    }

    #[test]
    fn truncation_keeps_graphemes_whole() {
        // e + combining acute is one column; the cut never splits the pair
        let accented = "e\u{301}".repeat(25);
        let out = middle_truncate(&accented);
        assert_eq!(
            out,
            format!("{}…{}", "e\u{301}".repeat(9), "e\u{301}".repeat(9))
        );
        // A ZWJ emoji sequence stays whole on either side of the cut
        // Lam-alef pairs are one column each; measuring per grapheme would
        // count two and keep half as many
        let pairs = "\u{644}\u{627}";
        assert_eq!(
            middle_truncate(&pairs.repeat(25)),
            format!("{}…{}", pairs.repeat(9), pairs.repeat(9))
        );
        assert_eq!(
            middle_truncate("ab👩\u{200D}💻cdefghijklmnopqrstuvwxyz"),
            "ab👩\u{200D}💻cdefg…rstuvwxyz"
        );
    }

    #[test]
    fn cost_display() {
        let plain = |c| cost(c).map(|s| s.replace(DIM, "").replace(RESET, ""));
        assert_eq!(cost(0), None);
        assert_eq!(plain(5).unwrap(), "$0.05");
        assert_eq!(plain(9999).unwrap(), "$99.99");
        assert_eq!(plain(99_999).unwrap(), "$999.99");
        assert_eq!(plain(100_000).unwrap(), "$1000");
        assert_eq!(plain(123_449).unwrap(), "$1234");
        assert_eq!(plain(123_450).unwrap(), "$1235");
    }

    #[test]
    fn countdowns() {
        assert_eq!(fmt_countdown(0), "0s");
        assert_eq!(fmt_countdown(59), "59s");
        assert_eq!(fmt_countdown(125), "2m");
        assert_eq!(fmt_countdown(3725), "1h 2m");
        assert_eq!(fmt_countdown(90_000), "1d 1h");
    }

    #[test]
    fn cache_shows_from_15m() {
        assert_eq!(cache(true, 901, 0), None);
        assert!(cache(true, 900, 0).unwrap().contains("cache 15m"));
    }

    #[test]
    fn cache_tiers() {
        assert!(cache(true, 600, 0).unwrap().starts_with(YELLOW));
        assert!(cache(true, 599, 0).unwrap().starts_with(ORANGE));
        assert!(cache(true, 300, 0).unwrap().starts_with(ORANGE));
        assert!(cache(true, 299, 0).unwrap().starts_with(RED));
    }

    #[test]
    fn tpm_display() {
        let plain = |n| tpm(n).map(|s| s.replace(DIM, "").replace(RESET, ""));
        assert_eq!(tpm(0), None);
        assert!(plain(999).unwrap().ends_with("999 tpm"));
        assert!(plain(12_345).unwrap().ends_with("12.3k tpm"));
        assert!(plain(123_456).unwrap().ends_with("123k tpm"));
        assert!(plain(2_500_000).unwrap().ends_with("2.5M tpm"));
    }

    #[test]
    fn context_bar_floor() {
        assert_eq!(context(i64::MIN).matches('░').count(), 5);
    }

    #[test]
    fn bar() {
        assert!(context(0).contains("░░░░░ 0%"));
        assert!(context(50).contains("██▒░░ 50%"));
        assert!(context(100).contains("█████ 100%"));
    }
}
