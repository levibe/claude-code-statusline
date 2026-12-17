//! Rate limit visibility: each window is shown on a session's first use, at
//! 75% and above, and whenever usage is on pace to hit the limit before it
//! resets.

pub struct RateWindow {
    /// `used_percentage` as written in the payload (digits and at most one
    /// dot), kept as text so its first decimal can be read without float
    /// rounding (2.3 * 10 is 22.999… in binary).
    pub pct: String,
    /// Reset time, epoch seconds.
    pub resets_at: Option<i64>,
}

pub const FIVE_HOUR_S: i64 = 18_000;
pub const SEVEN_DAY_S: i64 = 604_800;

/// (whole percent, seconds to reset) when the window should be shown.
pub fn visible(
    w: &RateWindow,
    window_s: i64,
    first_usage: bool,
    now: i64,
) -> Option<(i64, Option<i64>)> {
    let (int, frac) = w.pct.split_once('.').unwrap_or((&w.pct, ""));
    let int: i64 = int.parse().unwrap_or(0);
    let tenth: i64 = frac.get(..1).and_then(|d| d.parse().ok()).unwrap_or(0);
    let pct_x10 = int.saturating_mul(10).saturating_add(tenth);
    // Codex can report consumption before it knows the reset time.
    let Some(reset) = w.resets_at else {
        return (first_usage || int >= 75).then_some((int, None));
    };
    let remaining = reset.saturating_sub(now).max(0);
    let elapsed = window_s - remaining;

    let show = first_usage
        || int >= 75
        || elapsed <= 0
        || pct_x10.saturating_mul(window_s) >= 1000 * elapsed;
    show.then_some((int, Some(remaining)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(pct: &str, resets_in: i64) -> RateWindow {
        RateWindow {
            pct: pct.to_owned(),
            resets_at: Some(1000 + resets_in),
        }
    }

    #[test]
    fn pace() {
        // Halfway through the 5h window: 50% is on pace, 49.9% is not
        assert!(visible(&window("50", 9000), FIVE_HOUR_S, false, 1000).is_some());
        assert!(visible(&window("49.9", 9000), FIVE_HOUR_S, false, 1000).is_none());
        assert_eq!(
            visible(&window("80.7", 9000), FIVE_HOUR_S, false, 1000),
            Some((80, Some(9000)))
        );
        assert!(visible(&window("1", 9000), FIVE_HOUR_S, true, 1000).is_some());
    }

    #[test]
    fn no_reset_means_no_pace_or_countdown() {
        let mut w = window("74.9", 0);
        w.resets_at = None;
        assert_eq!(visible(&w, FIVE_HOUR_S, false, 1000), None);
        assert_eq!(visible(&w, FIVE_HOUR_S, true, 1000), Some((74, None)));
        w.pct = "75".to_owned();
        assert_eq!(visible(&w, FIVE_HOUR_S, false, 1000), Some((75, None)));
    }

    #[test]
    fn past_reset_clamps() {
        assert_eq!(
            visible(&window("80", -100), FIVE_HOUR_S, false, 1000),
            Some((80, Some(0)))
        );
    }
}
