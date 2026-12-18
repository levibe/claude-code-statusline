//! Rate limit visibility: each window is shown on a session's first use, at
//! 75% and above, and whenever usage is on pace to hit the limit before it
//! resets.

pub struct RateWindow {
    /// Percentage used, truncated to tenths for the pace comparison.
    pub used_tenths: i64,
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
    let percent = w.used_tenths / 10;
    // Codex can report consumption before it knows the reset time.
    let Some(reset) = w.resets_at else {
        return (first_usage || percent >= 75).then_some((percent, None));
    };
    let remaining = reset.saturating_sub(now).max(0);
    let elapsed = window_s - remaining;

    let show = first_usage
        || percent >= 75
        || elapsed <= 0
        || w.used_tenths.saturating_mul(window_s) >= 1000 * elapsed;
    show.then_some((percent, Some(remaining)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(used_tenths: i64, resets_in: i64) -> RateWindow {
        RateWindow {
            used_tenths,
            resets_at: Some(1000 + resets_in),
        }
    }

    #[test]
    fn pace() {
        // Halfway through the 5h window: 50% is on pace, 49.9% is not
        assert!(visible(&window(500, 9000), FIVE_HOUR_S, false, 1000).is_some());
        assert!(visible(&window(499, 9000), FIVE_HOUR_S, false, 1000).is_none());
        assert_eq!(
            visible(&window(807, 9000), FIVE_HOUR_S, false, 1000),
            Some((80, Some(9000)))
        );
        assert!(visible(&window(10, 9000), FIVE_HOUR_S, true, 1000).is_some());
    }

    #[test]
    fn no_reset_means_no_pace_or_countdown() {
        let mut w = window(749, 0);
        w.resets_at = None;
        assert_eq!(visible(&w, FIVE_HOUR_S, false, 1000), None);
        assert_eq!(visible(&w, FIVE_HOUR_S, true, 1000), Some((74, None)));
        w.used_tenths = 750;
        assert_eq!(visible(&w, FIVE_HOUR_S, false, 1000), Some((75, None)));
    }

    #[test]
    fn past_reset_clamps() {
        assert_eq!(
            visible(&window(800, -100), FIVE_HOUR_S, false, 1000),
            Some((80, Some(0)))
        );
    }
}
