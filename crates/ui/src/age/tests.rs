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
