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

#[test]
fn a_guess_is_rounded_to_minutes_and_then_to_hours() {
    let minutes = |minutes: f32| about(Duration::from_secs_f32(minutes * 60.));
    assert_eq!(minutes(0.2), "about a minute");
    assert_eq!(minutes(10.6), "about 11 minutes");
    assert_eq!(minutes(60.), "about an hour");
    assert_eq!(minutes(100.), "about 2 hours");
}
