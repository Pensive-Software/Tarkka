use super::*;

#[test]
fn a_press_takes_the_nearer_thumb() {
    assert_eq!(nearest(1, (0, 10)), Thumb::From);
    assert_eq!(nearest(7, (0, 10)), Thumb::To);
}

#[test]
fn the_thumbs_never_meet() {
    assert_eq!(moved(Thumb::From, 9, (2, 5)), (4, 5));
    assert_eq!(moved(Thumb::To, 0, (2, 5)), (2, 3));
    assert_eq!(moved(Thumb::To, 10, (2, 5)), (2, 10));
}
