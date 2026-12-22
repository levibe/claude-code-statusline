//! Rate limit visibility: each window is shown on a session's first use, at
//! 75% and above, and whenever usage is on pace to hit the limit before it
//! resets.

use crate::input::RateWindow;

pub const FIVE_HOUR_S: i64 = 18_000;
pub const SEVEN_DAY_S: i64 = 604_800;

/// (whole percent, seconds to reset) when the window should be shown.
pub fn visible(w: &RateWindow, window_s: i64, first_usage: bool, now: i64) -> Option<(i64, i64)> {
    let (int, frac) = w.pct.split_once('.').unwrap_or((&w.pct, ""));
    let int: i64 = int.parse().unwrap_or(0);
    let tenth: i64 = frac.get(..1).and_then(|d| d.parse().ok()).unwrap_or(0);
    let pct_x10 = int.saturating_mul(10).saturating_add(tenth);
    let remaining = (w.resets_at - now).max(0);
    let elapsed = window_s - remaining;

    let show = first_usage
        || int >= 75
        || elapsed <= 0
        || pct_x10.saturating_mul(window_s) >= 1000 * elapsed;
    show.then_some((int, remaining))
}

/// The size `used` is measured against, which the payload only implies: the
/// autocompact window, or the model's with autocompact off. `tokens` are
/// `used` percent of it, rounded, so it lies in (tokens*200/(2*used+1),
/// tokens*200/(2*used-1)]. Take the roundest size in that range, the nearest
/// to tokens*100/used if several are as round. That's exact for the usual
/// sizes and within a few percent for others. Up to 10% the range is too wide
/// to settle on one.
pub fn percent_basis(used: i64, tokens: i64) -> Option<i64> {
    if !(11..=99).contains(&used) || !(1..1_000_000_000).contains(&tokens) {
        return None;
    }
    [100_000, 50_000, 10_000, 5_000, 1_000]
        .into_iter()
        .find_map(|step| {
            let largest = tokens * 200 / ((2 * used - 1) * step);
            match largest - tokens * 200 / ((2 * used + 1) * step) {
                0 => None,
                1 => Some(largest * step),
                _ => Some((tokens * 200 + used * step) / (2 * used * step) * step),
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_basis_from_usage() {
        // From Claude Code 2.1.355 on the default 400k window
        assert_eq!(percent_basis(12, 48_644), Some(400_000));
        assert_eq!(percent_basis(16, 65_061), Some(400_000));
        // Past 10%, the usual sizes always show and never as another
        for window in [200_000, 250_000, 400_000, 500_000, 1_000_000] {
            for tokens in (window * 21 / 200..window * 99 / 100).step_by(997) {
                let used = (tokens as f64 * 100.0 / window as f64).round() as i64;
                assert_eq!(percent_basis(used, tokens), Some(window), "{tokens}");
            }
        }
        // Others always show, close to the real size and closer as it fills
        for window in [155_000, 367_000, 425_000, 967_000] {
            for tokens in (window * 21 / 200..window * 99 / 100).step_by(997) {
                let used = (tokens as f64 * 100.0 / window as f64).round() as i64;
                let off = (percent_basis(used, tokens).unwrap() - window).abs();
                assert!(off * (used - 1) <= window, "{window} {tokens}");
            }
        }
        assert_eq!(percent_basis(90, 382_500), Some(425_000));
        // Too early to tell, over the window, or nothing to go on
        assert_eq!(percent_basis(10, 40_000), None);
        assert_eq!(percent_basis(120, 480_000), None);
        assert_eq!(percent_basis(0, 0), None);
        assert_eq!(percent_basis(50, i64::MAX), None);
    }

    fn window(pct: &str, resets_in: i64) -> RateWindow {
        RateWindow {
            pct: pct.to_owned(),
            resets_at: 1000 + resets_in,
        }
    }

    #[test]
    fn pace() {
        // Halfway through the 5h window: 50% is on pace, 49.9% is not
        assert!(visible(&window("50", 9000), FIVE_HOUR_S, false, 1000).is_some());
        assert!(visible(&window("49.9", 9000), FIVE_HOUR_S, false, 1000).is_none());
        assert_eq!(
            visible(&window("80.7", 9000), FIVE_HOUR_S, false, 1000),
            Some((80, 9000))
        );
        assert!(visible(&window("1", 9000), FIVE_HOUR_S, true, 1000).is_some());
    }

    #[test]
    fn past_reset_clamps() {
        assert_eq!(
            visible(&window("80", -100), FIVE_HOUR_S, false, 1000),
            Some((80, 0))
        );
    }
}
