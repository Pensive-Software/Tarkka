//! How long ago something happened, in its largest whole unit, and how long something has
//! gone on.

use std::time::{Duration, SystemTime};

use components::Recency;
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

/// The same for a time from a clock that can be ahead of this one, where it's `now`.
pub(crate) fn age_or_now(now: SystemTime, time: SystemTime) -> SharedString {
    let age = age(now, time);
    match age.is_empty() {
        true => "now".into(),
        false => age,
    }
}

/// The same in a sentence: `2h ago`, or `just now` for less than a minute.
pub(crate) fn ago(now: SystemTime, time: SystemTime) -> String {
    let gone = now.duration_since(time).unwrap_or_default();
    match gone < Duration::from_secs(60) {
        true => "just now".into(),
        false => format!("{} ago", age(now, time)),
    }
}

/// Roughly how long before `now` something happened.
pub(crate) fn recency(now: SystemTime, time: SystemTime) -> Recency {
    const DAY: u64 = 24 * 60 * 60;
    match now.duration_since(time).unwrap_or_default().as_secs() / DAY {
        0 => Recency::Day,
        1..7 => Recency::Week,
        7..30 => Recency::Month,
        30..365 => Recency::Year,
        _ => Recency::Older,
    }
}

/// How long something lasted, in its two largest units: `42s`, `4m 12s`, `1h 3m`.
pub(crate) fn took(lasted: Duration) -> String {
    let seconds = lasted.as_secs();
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}s"),
        (0, minutes, seconds) => format!("{minutes}m {seconds}s"),
        (hours, minutes, _) => format!("{hours}h {minutes}m"),
    }
}

/// The same roughly, for a guess: `about 12 minutes`.
pub(crate) fn about(lasts: Duration) -> String {
    const HOUR: u64 = 60;
    let minutes = (lasts.as_secs() + 30) / 60;
    match (minutes, (minutes + HOUR / 2) / HOUR) {
        (..=1, _) => "about a minute".into(),
        (..HOUR, _) => format!("about {minutes} minutes"),
        (_, 1) => "about an hour".into(),
        (_, hours) => format!("about {hours} hours"),
    }
}

/// `0:42`, or `1:02:03` once it has hours.
pub(crate) fn elapsed(now: SystemTime, since: SystemTime) -> SharedString {
    let seconds = now.duration_since(since).unwrap_or_default().as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
    .into()
}

#[cfg(test)]
mod tests;
