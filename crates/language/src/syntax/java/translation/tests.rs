use super::*;
#[test]
fn eligible_backslashes_multiple_markers_and_surrogate_pairs() {
    for (raw, expected) in [
        (r"\u0061", "a"),
        (r"\uuuu0061", "a"),
        (r"\\u005a", r"\\u005a"),
        (r"\\\u005a", r"\\Z"),
        (r"\u005cu005a", r"\u005a"),
        (r"\u005c\u005a", r"\Z"),
        (r"\uD801\uDC00", "𐐀"),
    ] {
        let translated = translate(raw, &SyntaxCancellation::default()).unwrap();
        assert_eq!(translated.text, expected, "{raw}");
        assert_eq!(translated.boundaries.len(), translated.text.len() + 1);
        assert_eq!(translated.boundaries.last(), Some(&raw.len()));
    }
}
