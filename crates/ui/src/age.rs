//! How long ago something happened, in its largest whole unit, and how long something has
//! gone on.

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

/// How long something has gone on since `since`, such as a run: `0:42`, or `1:02:03` once it has
/// hours.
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
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_time_gone_shows_hours_only_once_it_has_them() {
        let since = SystemTime::UNIX_EPOCH;
        let time = |seconds| elapsed(since + Duration::from_secs(seconds), since);
        assert_eq!(time(42), "0:42");
        assert_eq!(time(725), "12:05");
        assert_eq!(time(3723), "1:02:03");
    }
}
