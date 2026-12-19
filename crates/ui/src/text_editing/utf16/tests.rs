use super::*;

#[test]
fn a_character_outside_the_basic_plane_counts_twice() {
    let text = Rope::from_str("a😀b");
    assert_eq!(to_utf16(&text, 5), 3);
    assert_eq!(from_utf16(&text, 3), 5);
    assert_eq!(range_to_utf16(&text, &(0..6)), 0..4);
    assert_eq!(from_utf16(&text, 99), 6);
}
