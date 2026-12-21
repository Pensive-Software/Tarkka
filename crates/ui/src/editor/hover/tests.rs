use super::*;

#[test]
fn markdown_becomes_code_text_and_rules() {
    let markdown = "\n```rust\nsmoke\n```\n\n---\n\n```rust\npub fn answer() -> i32\n```\n\nReturns **the** answer, see [`Answer`](https://example.com).\nIt never `panics`.\n\n- first\n- second\n---\n";
    assert_eq!(
        blocks(markdown),
        [
            HoverBlock::Code("smoke".into()),
            HoverBlock::Rule,
            HoverBlock::Code("pub fn answer() -> i32".into()),
            HoverBlock::Text("Returns the answer, see Answer. It never panics.".into()),
            HoverBlock::Text("- first\n- second".into()),
        ]
    );
    assert_eq!(
        blocks("Calls `__init__` on a `[u8; 4]`, or ``a `b` c``, in [a] list."),
        [HoverBlock::Text(
            "Calls __init__ on a [u8; 4], or a `b` c, in [a] list.".into()
        )]
    );
    assert_eq!(
        blocks("plain\\_text with 2 * 3"),
        [HoverBlock::Text("plain_text with 2 * 3".into())]
    );
    assert!(blocks("```\n\n```").is_empty());
}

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
