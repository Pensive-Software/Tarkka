use super::*;
use text::{Rope, SourceId, SourceStamp};

#[test]
fn laid_over_spans_win_and_cut_the_ones_under_them() {
    let text = "let line = format!(\"Hi {name}\"); call(line)";
    let snapshot = TextSnapshot::new(
        SourceStamp {
            source: SourceId::default(),
            revision: 0,
        },
        &Rope::from_str(text),
    );
    let spans = |words: &[(&str, TokenRole)]| -> Vec<TokenSpan> {
        words
            .iter()
            .map(|(word, role)| {
                let at = text.find(word).unwrap();
                TokenSpan::new(&snapshot, at..at + word.len(), *role).unwrap()
            })
            .collect()
    };
    let under = spans(&[
        ("let", TokenRole::Keyword),
        ("format!", TokenRole::Function),
        ("\"Hi {name}\"", TokenRole::String),
    ]);
    // One inside a span, one over the end of another, and ones past every span.
    let over = spans(&[
        ("line", TokenRole::Variable),
        ("t!(", TokenRole::Operator),
        ("name", TokenRole::Parameter),
        ("call", TokenRole::FunctionCall),
    ]);
    let shown: Vec<_> = overlay(&under, &over)
        .into_iter()
        .map(|span| (&text[span.bytes()], span.role()))
        .collect();
    assert_eq!(
        shown,
        [
            ("let", TokenRole::Keyword),
            ("line", TokenRole::Variable),
            ("forma", TokenRole::Function),
            ("t!(", TokenRole::Operator),
            ("\"Hi {", TokenRole::String),
            ("name", TokenRole::Parameter),
            ("}\"", TokenRole::String),
            ("call", TokenRole::FunctionCall),
        ]
    );
}

#[test]
fn spans_use_bytes_and_reject_invalid_unicode_boundaries() {
    let snapshot = TextSnapshot::new(
        SourceStamp {
            source: SourceId::default(),
            revision: 0,
        },
        &Rope::from_str("aé😀\r\n"),
    );
    let span = TokenSpan::new(&snapshot, 1..7, TokenRole::String).unwrap();
    assert_eq!(span.bytes(), 1..7);
    assert_eq!(span.role(), TokenRole::String);
    for bytes in [1..2, 3..5, 0..10, Range { start: 7, end: 1 }] {
        assert!(TokenSpan::new(&snapshot, bytes, TokenRole::Plain).is_err());
    }
    assert!(TokenSpan::new(&snapshot, 9..9, TokenRole::Plain).is_ok());
}
