use gpui::{point, size};

use super::*;
use crate::test_support::px;

#[test]
fn the_outer_fifth_of_each_edge_splits_toward_it() {
    let bounds = Bounds::new(point(px(100.), px(50.)), size(px(1000.), px(500.)));
    let at = |x: f32, y: f32| side_at(bounds, point(px(x), px(y)));
    assert_eq!(at(150., 300.), Some(Side::Left));
    assert_eq!(at(1050., 300.), Some(Side::Right));
    assert_eq!(at(600., 120.), Some(Side::Top));
    assert_eq!(at(600., 500.), Some(Side::Bottom));
    assert_eq!(at(600., 300.), None);
    assert_eq!(at(320., 300.), None, "past the band");
    assert_eq!(at(50., 300.), None, "outside the main view");
    // In a corner, the edge the pointer is nearer to as a share of the main view.
    assert_eq!(at(110., 140.), Some(Side::Left));
}
