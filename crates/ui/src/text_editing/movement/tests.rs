use super::*;

fn rope(text: &str) -> Rope {
    Rope::from_str(text)
}

#[test]
fn characters_step_over_line_endings_as_one() {
    let text = rope("ab\r\ncd");
    assert_eq!(next(&text, 2), 4);
    assert_eq!(previous(&text, 4), 2);
    assert_eq!(previous(&text, 0), 0);
    assert_eq!(next(&text, 6), 6);
}

#[test]
fn a_grapheme_is_one_step() {
    let text = rope("e\u{301}x");
    assert_eq!(next(&text, 0), 3);
    assert_eq!(previous(&text, 3), 0);
}

#[test]
fn words_skip_spaces_and_stop_at_line_edges() {
    let text = rope("let value = 1;\nnext");
    assert_eq!(next_word(&text, 0), 3);
    assert_eq!(next_word(&text, 3), 9);
    assert_eq!(previous_word(&text, 9), 4);
    assert_eq!(next_word(&text, 14), 15);
}

#[test]
fn columns_clamp_to_short_lines() {
    let text = rope("long line\nab\n");
    assert_eq!(column(&text, 7), 7);
    assert_eq!(at_column(&text, 1, 7), 12);
    assert_eq!(at_column(&text, 2, 3), 13);
}
