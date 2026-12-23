use super::*;
use crate::test_support::px;

/// How wide columns that would be `widest` wide end up in `room`, when they may wrap down to 280.
fn columns<const N: usize>(widest: [f32; N], room: f32) -> Vec<f32> {
    let fitted = fitted(&widest.map(px), px(room), px(280.));
    fitted.into_iter().map(f32::from).collect()
}

#[test]
fn columns_keep_their_width_until_they_do_not_fit() {
    assert_eq!(columns([100., 300., 200.], 600.), [100., 300., 200.]);
}

#[test]
fn only_the_widest_columns_wrap_and_share_what_the_rest_leave() {
    assert_eq!(columns([100., 900., 500.], 900.), [100., 400., 400.]);
    assert_eq!(columns([100., 900., 300.], 900.), [100., 500., 300.]);
}

#[test]
fn no_column_wraps_to_less_than_its_least_width() {
    assert_eq!(columns([200., 900., 900.], 500.), [200., 280., 280.]);
}
