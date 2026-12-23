//! Segment formatting and colors.
//!
//! Line 1: @name  ⌂ host  dir/  ⌥ branch  +N -N  ✦ model  ██▒░░ N%  ϟ N tpm  $N.NN
//! Line 2: 5h N% XhYm  7d N% XdYh  cache Nm  ✔ statusline N.N.N

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::git::Diff;
use crate::status::{BranchLabel, StatusSnapshot};

const DIM: Fg = Fg::new(247);
const RED: Fg = Fg::rgb(203, (255, 79, 75));
const ORANGE: Fg = Fg::new(208);
const YELLOW: Fg = Fg::rgb(220, (247, 220, 59));
const YELLOW_GREEN: Fg = Fg::rgb(148, (178, 212, 78));
const GREEN: Fg = Fg::rgb(114, (118, 219, 120));
const WHITE: Fg = Fg::new(255);
const LIGHT: Fg = Fg::new(252);
const CYAN: Fg = Fg::new(116);
const BLUE: Fg = Fg::rgb(63, (91, 139, 255));
const VIOLET: Fg = Fg::rgb(57, (104, 65, 255));
const PURPLE: Fg = Fg::rgb(140, (167, 147, 244));
const COUNTDOWN: Fg = Fg::faint(249, (194, 194, 194));

/// Line 1's glyphs. `folder` leads the folder's name and `folder_mark`
/// follows it; `folder` and `model` carry their own space before the name.
#[derive(Clone, Copy)]
pub struct Glyphs {
    host: &'static str,
    folder: &'static str,
    folder_mark: &'static str,
    main: &'static str,
    worktree: &'static str,
    model: &'static str,
    tpm: &'static str,
}

impl Glyphs {
    /// Nerd Font icons, or plain text symbols fitted to Rex.
    pub fn pick(nerd: bool, rex: bool) -> Self {
        match (nerd, rex) {
            (true, _) => NERD,
            (false, true) => PLAIN_REX,
            (false, false) => PLAIN,
        }
    }
}

impl Default for Glyphs {
    fn default() -> Self {
        PLAIN
    }
}

const PLAIN: Glyphs = Glyphs {
    host: "⌂",
    folder: "",
    folder_mark: "/", // as ls -F marks folders
    main: "⌥",
    worktree: "⧉",
    model: "✦ ",
    tpm: "ϟ",
};

/// Temporary: Rex draws ⧉ (missing from Menlo and SF Mono) from a fallback
/// font, wider than its cell, over the space that follows. Remove (here and in
/// statusline.sh) once Rex fits it to the cell.
const PLAIN_REX: Glyphs = Glyphs {
    worktree: "⧉ ",
    ..PLAIN
};

/// Material Design icons, which need Nerd Fonts 3.0 or later.
const NERD: Glyphs = Glyphs {
    host: if cfg!(target_os = "macos") {
        "\u{F0035}" // md-apple
    } else if cfg!(target_os = "linux") {
        "\u{F033D}" // md-linux
    } else if cfg!(windows) {
        "\u{F05B3}" // md-microsoft_windows
    } else {
        "\u{F0379}" // md-monitor
    },
    folder: "\u{F0256} ", // md-folder_outline
    folder_mark: "",
    main: "\u{F062C}",     // md-source_branch
    worktree: "\u{F0328}", // md-layers
    // md-star_four_points, then a no-break space: Rex draws an icon followed
    // by a plain space across two cells, and this square one would then touch
    // the name. One cell keeps it smaller, with a gap like the other icons'.
    model: "\u{F0AE2}\u{A0}",
    tpm: "\u{F140B}", // md-lightning_bolt
};

pub type Rows = [Vec<Field>; 2];

/// One field wraps as a unit. Adjacent spans can have different colors,
/// e.g. the additions and deletions in a diff. A link covers the whole field.
#[derive(Debug, PartialEq, Default)]
pub struct Field {
    pub spans: Vec<Span>,
    pub link: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub fg: Option<Fg>,
}

impl Field {
    #[cfg(test)]
    pub fn plain(text: impl Into<String>) -> Self {
        let mut field = Self::default();
        field.push(None, text);
        field
    }

    pub fn colored(fg: Fg, text: impl Into<String>) -> Self {
        let mut field = Self::default();
        field.push(Some(fg), text);
        field
    }

    fn push(&mut self, fg: Option<Fg>, text: impl Into<String>) {
        self.spans.push(Span {
            text: text.into(),
            fg,
        });
    }

    fn append(&mut self, fg: Fg, text: impl Into<String>) {
        if !self.spans.is_empty() {
            self.push(None, " ");
        }
        self.push(Some(fg), text);
    }

    pub fn linked(mut self, url: &str) -> Self {
        self.link = Some(url.to_owned());
        self
    }
}

/// A foreground color from the xterm 256-color palette. Truecolor terminals
/// and Codex get that entry's standard RGB, or its own `rgb`: terminal themes
/// may restyle the palette (Rex softens every entry, so yellow and orange
/// nearly meet), but they leave RGB alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fg {
    pub index: u8,
    rgb: Option<(u8, u8, u8)>,
    pub faint: bool,
}

impl Fg {
    pub const fn new(index: u8) -> Self {
        Fg {
            index,
            rgb: None,
            faint: false,
        }
    }

    /// A color between palette entries; `index` stands in without truecolor.
    const fn rgb(index: u8, rgb: (u8, u8, u8)) -> Self {
        Fg {
            index,
            rgb: Some(rgb),
            faint: false,
        }
    }

    pub const fn faint(index: u8, rgb: (u8, u8, u8)) -> Self {
        Fg {
            index,
            rgb: Some(rgb),
            faint: true,
        }
    }

    pub fn to_rgb(self) -> Option<(u8, u8, u8)> {
        self.rgb.or_else(|| xterm_rgb(self.index))
    }
}

/// The standard RGB of a 256-color index: the 6×6×6 cube, then the gray
/// ramp. None for 0–15, which have no standard value.
fn xterm_rgb(index: u8) -> Option<(u8, u8, u8)> {
    match index {
        0..16 => None,
        232.. => {
            let v = 8 + 10 * (index - 232);
            Some((v, v, v))
        }
        _ => {
            let level = |c: u8| if c == 0 { 0 } else { 55 + 40 * c };
            let i = index - 16;
            Some((level(i / 36), level(i / 6 % 6), level(i % 6)))
        }
    }
}

/// Show the prompt cache countdown at or below this many seconds left.
const CACHE_SHOW_S: i64 = 900;

/// Past 19 terminal columns, keep up to 9 columns per side around an
/// ellipsis, so a full ticket id (PRO-14555) survives the cut and so does a
/// collision suffix. Columns, not characters: CJK and most emoji take two, as
/// unicode-width counts them (terminals disagree on a few emoji). The cut falls
/// between grapheme clusters, so an accent stays on its letter and an emoji
/// sequence stays whole.
fn middle_truncate(s: &str) -> String {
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

/// Pure layout. No file access, refreshes, clock reads or output encoding.
pub fn fields(status: &StatusSnapshot, g: &Glyphs) -> Rows {
    let mut first = Vec::new();
    let mut second = Vec::new();

    // Marked with @, as Claude Code marks sessions
    if let Some(name) = &status.name {
        first.push(Field::colored(DIM, format!("@{}", middle_truncate(name))));
    }
    // The house the session lives in, or with Nerd Font icons its OS's logo
    if let Some(host) = &status.host {
        first.push(Field::colored(
            DIM,
            format!("{} {}", g.host, middle_truncate(host)),
        ));
    }
    // Truncated first, so the folder mark always shows
    if let Some(dir) = &status.dir {
        first.push(Field::colored(
            DIM,
            format!("{}{}{}", g.folder, middle_truncate(dir), g.folder_mark),
        ));
    }
    if let Some(label) = &status.branch {
        first.push(branch(label, g));
    }
    first.extend(status.diff.as_ref().and_then(diff));
    first.extend(model(g, status));
    if let Some(used) = status.context {
        // The clamp keeps a malformed payload from widening line 1
        first.push(context(used.clamp(0, 100)));
    }
    first.extend(tpm(g, status.tpm));
    first.extend(cost(status.cost_cents));

    second.extend(status.pr.as_ref().map(pr));
    for limit in &status.limits {
        second.push(rate_window(limit.label, limit.percent, limit.remaining));
    }
    if let Some(c) = &status.cache {
        second.extend(cache(c.warm, c.remaining));
    }
    // A notice rather than an indicator, so CLAUDE_STATUSLINE_HIDE leaves it
    if let Some(version) = status.update {
        second.push(Field::colored(GREEN, format!("✔ statusline {version}")));
    }
    [first, second]
}

fn pr(s: &crate::pr::Status) -> Field {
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
        State::Merged => (PURPLE, "merged".to_owned()), // purple as on GitHub
    };
    Field::colored(color, format!("#{} {reason}", s.number)).linked(&s.link)
}

fn branch(b: &BranchLabel, g: &Glyphs) -> Field {
    let (glyph, color) = if b.worktree {
        (g.worktree, Fg::new(182)) // a parallel copy of the repo, light mauve
    } else {
        (g.main, CYAN) // main checkout
    };
    let mut field = if let Some(folder) = &b.folder {
        let mut pair = Field::colored(color, format!("{glyph} {}", middle_truncate(folder)));
        pair.append(DIM, middle_truncate(&b.name));
        pair
    } else {
        Field::colored(color, format!("{glyph} {}", b.name))
    };
    if let Some((ahead, behind)) = b.ahead_behind {
        let parts: Vec<String> = [("↑", ahead), ("↓", behind)]
            .iter()
            .filter(|(_, n)| *n > 0)
            .map(|(g, n)| format!("{g}{n}"))
            .collect();
        if !parts.is_empty() {
            field.append(DIM, parts.join(" "));
        }
    }
    field
}

fn diff(d: &Diff) -> Option<Field> {
    let mut field = Field::default();
    if d.capped {
        field.append(GREEN, format!("+{}k+", d.added / 1000));
    } else if d.added > 0 {
        field.append(GREEN, format!("+{}", d.added));
    }
    if d.removed > 0 {
        field.append(RED, format!("-{}", d.removed));
    }
    (!field.spans.is_empty()).then_some(field)
}

/// The model, then its effort level and fast mode: gpt-5.5 High Fast. The
/// level is dim, so it doesn't read as part of the name.
fn model(g: &Glyphs, status: &StatusSnapshot) -> Option<Field> {
    let name = status.model.as_ref();
    let parts = [
        name.map(|name| (LIGHT, format!("{}{name}", g.model))),
        status
            .effort
            .as_deref()
            .map(|level| (DIM, capitalize(level))),
        status.speed.map(|speed| (CYAN, capitalize(speed))),
    ];
    let mut field = Field::default();
    for (color, text) in parts.into_iter().flatten() {
        field.append(color, text);
    }
    (!field.spans.is_empty()).then_some(field)
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A 5-character bar in 4 shades (░▒▓█), 20 visual steps.
fn context(used: i64) -> Field {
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
        35.. => YELLOW_GREEN,
        _ => DIM,
    };
    Field::colored(color, format!("{bar} {used}%"))
}

fn tpm(g: &Glyphs, tpm: i64) -> Option<Field> {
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
        1_000_000.. => Some(Fg::new(198)), // hot pink: ludicrous, likely a measurement glitch
        20_000.. => Some(VIOLET),
        10_000.. => Some(RED),
        5000.. => Some(ORANGE),
        1000.. => Some(YELLOW),
        _ => None,
    };
    Some(match bolt_color {
        Some(color) => {
            // Match the shell's initial dim style even when the bolt overrides it.
            let mut field = Field::colored(DIM, "");
            field.push(Some(color), g.tpm);
            field.push(Some(DIM), format!(" {display} tpm"));
            field
        }
        None => Field::colored(DIM, format!("{} {display} tpm", g.tpm)),
    })
}

/// Session cost, dim: dollars and cents under $1000, then rounded to the
/// nearest dollar. None at zero cents.
fn cost(cents: i64) -> Option<Field> {
    match cents {
        ..=0 => None,
        100_000.. => Some(Field::colored(DIM, format!("${}", (cents + 50) / 100))),
        _ => Some(Field::colored(
            DIM,
            format!("${}.{:02}", cents / 100, cents % 100),
        )),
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

fn usage_color(pct: i64) -> Fg {
    match pct {
        90.. => RED,
        75.. => ORANGE,
        50.. => YELLOW,
        _ => DIM,
    }
}

fn rate_window(label: &str, pct: i64, remaining: Option<i64>) -> Field {
    let value_color = if pct >= 50 { usage_color(pct) } else { WHITE };
    let mut field = Field::colored(usage_color(pct), format!("{label} "));
    field.push(Some(value_color), format!("{pct}%"));
    if let Some(seconds) = remaining {
        field.append(COUNTDOWN, fmt_countdown(seconds));
    }
    field
}

/// The prompt cache countdown, or `cache cold`. Warmth comes from the time
/// left as well as the `warm` flag: Claude Code re-runs the statusline the
/// moment a warm cache expires, but the payload may still say warm. None
/// while comfortably warm.
fn cache(warm: bool, left: i64) -> Option<Field> {
    if !warm || left <= 0 {
        return Some(Field::colored(BLUE, "cache cold"));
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
    Some(Field::colored(color, format!("cache {countdown}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(field: Field) -> String {
        field.spans.into_iter().map(|span| span.text).collect()
    }

    #[test]
    fn layout_keeps_multicolor_fields_and_links_together() {
        let url = "https://github.com/o/r/pull/7";
        let snapshot = StatusSnapshot {
            diff: Some(Diff {
                added: 3,
                removed: 2,
                capped: false,
            }),
            model: Some("test".into()),
            context: Some(75),
            pr: Some(crate::pr::Status {
                number: 7,
                state: crate::pr::State::Ready,
                link: url.into(),
            }),
            ..StatusSnapshot::default()
        };
        let [first, second] = fields(&snapshot, &PLAIN);
        let mut changes = Field::colored(GREEN, "+3");
        changes.append(RED, "-2");
        assert_eq!(
            first,
            [
                changes,
                Field::colored(LIGHT, "✦ test"),
                Field::colored(ORANGE, "███▓░ 75%"),
            ]
        );
        assert_eq!(
            second,
            [Field::colored(GREEN, "#7 ready to merge").linked(url)]
        );
    }

    #[test]
    fn effort_is_dim_and_fast_mode_cyan() {
        let status = StatusSnapshot {
            model: Some("gpt".into()),
            effort: Some("high".into()),
            speed: Some("fast"),
            ..StatusSnapshot::default()
        };
        let mut field = Field::colored(LIGHT, "✦ gpt");
        field.append(DIM, "High");
        field.append(CYAN, "Fast");
        assert_eq!(model(&PLAIN, &status), Some(field));
    }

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
        let plain = |c| cost(c).map(text);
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
        assert_eq!(cache(true, 901), None);
        assert!(text(cache(true, 900).unwrap()).contains("cache 15m"));
    }

    #[test]
    fn cache_tiers() {
        for (seconds, fg) in [(600, YELLOW), (599, ORANGE), (300, ORANGE), (299, RED)] {
            assert_eq!(cache(true, seconds).unwrap().spans[0].fg, Some(fg));
        }
    }

    #[test]
    fn tpm_display() {
        let plain = |n| tpm(&PLAIN, n).map(text);
        assert_eq!(tpm(&PLAIN, 0), None);
        assert!(plain(999).unwrap().ends_with("999 tpm"));
        assert!(plain(12_345).unwrap().ends_with("12.3k tpm"));
        assert!(plain(123_456).unwrap().ends_with("123k tpm"));
        assert!(plain(2_500_000).unwrap().ends_with("2.5M tpm"));
    }

    #[test]
    fn context_bar_floor() {
        assert_eq!(text(context(i64::MIN)).matches('░').count(), 5);
    }

    #[test]
    fn xterm_palette() {
        assert_eq!(xterm_rgb(15), None);
        assert_eq!(xterm_rgb(16), Some((0, 0, 0)));
        assert_eq!(xterm_rgb(116), Some((135, 215, 215)));
        assert_eq!(xterm_rgb(231), Some((255, 255, 255)));
        assert_eq!(xterm_rgb(232), Some((8, 8, 8)));
        assert_eq!(xterm_rgb(255), Some((238, 238, 238)));
    }

    #[test]
    fn bar() {
        assert!(text(context(0)).contains("░░░░░ 0%"));
        assert!(text(context(50)).contains("██▒░░ 50%"));
        assert!(text(context(100)).contains("█████ 100%"));
    }
}
