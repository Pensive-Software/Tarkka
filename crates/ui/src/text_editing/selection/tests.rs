use super::*;

#[test]
fn selecting_back_past_the_anchor_reverses() {
    let mut selection = Selection::default();
    selection.move_cursor(4, false);
    selection.move_cursor(6, true);
    selection.move_cursor(2, true);
    assert_eq!(selection.range, 2..4);
    assert_eq!(selection.cursor(), 2);
}

#[test]
fn a_composition_selects_inside_what_it_inserted() {
    let text = Rope::from_str("a😀bc");
    let mut selection = Selection::default();
    selection.mark(&text, 1, "😀b", Some(2..9));
    assert_eq!(selection.marked, Some(1..6));
    assert_eq!(selection.range, 5..6);
}
