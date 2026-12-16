//! How long ago something happened, in its largest whole unit.

use std::time::SystemTime;

use gpui::SharedString;

/// How long before `now` something happened, as the palette and the notice list print it:
/// `4m`, `2h`, `3d`, `5w`. Nothing for a time after `now`.
pub(crate) fn age(now: SystemTime, time: SystemTime) -> SharedString {
    let Ok(seconds) = now.duration_since(time).map(|age| age.as_secs()) else {
        return SharedString::default();
    };
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    const WEEK: u64 = 7 * DAY;
    let text = match seconds {
        s if s < HOUR => format!("{}m", (s / MINUTE).max(1)),
        s if s < DAY => format!("{}h", s / HOUR),
        s if s < WEEK => format!("{}d", s / DAY),
        s if s < 52 * WEEK => format!("{}w", s / WEEK),
        s => format!("{}y", s / (52 * WEEK)),
    };
    text.into()
}
