use gpui::size;

use super::*;
use crate::test_support::px;

const RADIUS: Pixels = px(4.);

fn row(top: f32, left: f32, right: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(left), px(top)), size(px(right - left), px(20.)))
}

#[test]
fn a_row_alone_rounds_every_corner_as_far_as_it_has_room() {
    let bends = |right| bends(&row(0., 10., right), None, None, RADIUS);
    assert_eq!(bends(90.), [RADIUS; 4]);
    assert_eq!(bends(16.), [px(3.); 4]);
}

#[test]
fn a_step_between_rows_curves_out_of_the_shorter_and_into_the_longer() {
    let (short, long) = (row(0., 30., 60.), row(20., 10., 90.));
    let above = bends(&short, None, Some(&long), RADIUS);
    assert_eq!(above, [RADIUS, RADIUS, -RADIUS, -RADIUS]);
    let below = bends(&long, Some(&short), None, RADIUS);
    assert_eq!(below, [RADIUS; 4]);
}

#[test]
fn a_step_shorter_than_two_corners_is_split_between_them() {
    let (short, long) = (row(0., 10., 84.), row(20., 10., 90.));
    let above = bends(&short, None, Some(&long), RADIUS);
    assert_eq!(above, [RADIUS, RADIUS, px(-3.), px(0.)]);
    let below = bends(&long, Some(&short), None, RADIUS);
    assert_eq!(below, [px(0.), px(3.), RADIUS, RADIUS]);
}

#[test]
fn rows_apart_are_shapes_of_their_own() {
    let first = row(0., 50., 90.);
    assert!(touch(&first, &row(20., 10., 60.)));
    assert!(!touch(&first, &row(20., 10., 50.)), "only a corner meets");
    assert!(!touch(&first, &row(40., 10., 90.)), "a row is between them");
}
