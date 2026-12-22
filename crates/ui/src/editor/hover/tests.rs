use super::*;

#[test]
fn the_word_under_the_pointer_bounds_where_it_can_move() {
    let text = Rope::from_str("let naïve = 1;\n  x");
    assert_eq!(word_at(&text, 5), 4..10);
    assert_eq!(word_at(&text, 4), 4..10);
    assert_eq!(word_at(&text, 3), 3..4);
    // `ï` is two bytes, so the line ends at 15.
    assert_eq!(word_at(&text, 15), 15..15);
    assert_eq!(word_at(&text, 16), 16..17);
    assert_eq!(word_at(&text, 18), 18..19);
}

#[test]
fn a_problem_with_no_width_covers_the_character_after_it() {
    assert!(covers(&(4..4), 4));
    assert!(!covers(&(4..4), 5));
    assert!(covers(&(4..6), 5));
    assert!(!covers(&(4..6), 6));
}
