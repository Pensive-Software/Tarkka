use super::*;

#[test]
fn a_query_without_capitals_matches_any_case_and_one_with_them_only_its_own() {
    let text = "Row row ROW é Row";
    assert_eq!(matches(text, "row"), [0..3, 4..7, 8..11, 15..18]);
    assert_eq!(matches(text, "Row"), [0..3, 15..18]);
    assert!(matches(text, "").is_empty());
    // Matches don't overlap.
    assert_eq!(matches("aaaa", "aa"), [0..2, 2..4]);
}

#[test]
fn stepping_goes_around_at_both_ends() {
    let text = Found::Text;
    let matches = [text(2..4), text(8..10), text(20..22)];
    assert_eq!(step(&matches, &text(2..4), true), Some(text(8..10)));
    assert_eq!(step(&matches, &text(20..22), true), Some(text(2..4)));
    assert_eq!(step(&matches, &text(2..4), false), Some(text(20..22)));
    assert_eq!(step(&matches, &text(8..10), false), Some(text(2..4)));
    // A bare cursor at a match's start takes that match, and one inside it the next.
    assert_eq!(step(&matches, &text(8..8), true), Some(text(8..10)));
    assert_eq!(step(&matches, &text(9..9), true), Some(text(20..22)));
    assert_eq!(step(&[], &text(0..0), true), None);
}

/// Matches in two removed lines that show above the text line at byte 10, between matches
/// on the lines above and below.
fn around_removed_lines() -> (Vec<Range<usize>>, Vec<RemovedMatch>) {
    let removed = |line, range| RemovedMatch {
        line,
        before: 10,
        range,
    };
    (
        vec![2..4, 10..12],
        vec![removed(1, 6..8), removed(2, 12..14)],
    )
}

#[test]
fn a_removed_lines_matches_come_in_order_above_the_text_under_it() {
    let (text, removed) = around_removed_lines();
    let order: Vec<_> = in_order(&text, &removed).collect();
    assert_eq!(
        order,
        [
            Found::Text(2..4),
            Found::Removed(removed[0].clone()),
            Found::Removed(removed[1].clone()),
            Found::Text(10..12),
        ]
    );
}

#[test]
fn stepping_passes_through_removed_lines() {
    let (text, removed) = around_removed_lines();
    let matches: Vec<_> = in_order(&text, &removed).collect();
    let [first, upper, lower, last] = matches.clone().try_into().unwrap();
    assert_eq!(step(&matches, &first, true), Some(upper.clone()));
    assert_eq!(step(&matches, &upper, true), Some(lower.clone()));
    assert_eq!(step(&matches, &lower, true), Some(last.clone()));
    assert_eq!(step(&matches, &last, false), Some(lower.clone()));
    assert_eq!(step(&matches, &upper, false), Some(first));
    // A cursor at the start of the line under the removed lines is past them.
    let cursor = Found::Text(10..10);
    assert_eq!(step(&matches, &cursor, true), Some(last));
    assert_eq!(step(&matches, &cursor, false), Some(lower.clone()));
    // Typing again from a removed match finds it again.
    assert_eq!(
        step(&matches, &upper.clone().collapsed(), true),
        Some(upper)
    );
}
