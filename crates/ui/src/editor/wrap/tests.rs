use crate::test_support::px;

use super::*;

/// A stop for every byte of `text`, as a font where each is 10 wide draws it.
fn mono(text: &str) -> Vec<(usize, Pixels)> {
    (0..=text.len())
        .map(|index| (index, px(index as f32 * 10.)))
        .collect()
}

/// `text` as its rows, `columns` wide and with continuations `indent` columns narrower.
fn wrapped(text: &str, columns: usize, indent: usize) -> Vec<&str> {
    let stops = mono(text);
    let breaks = breaks(
        text,
        &stops,
        px(columns as f32 * 10.),
        px(indent as f32 * 10.),
    );
    let rows = Rows {
        breaks,
        indent: Pixels::ZERO,
    };
    (0..rows.count())
        .map(|row| &text[rows.range(row, text.len())])
        .collect()
}

#[test]
fn a_row_breaks_after_the_last_space_that_starts_on_it() {
    assert_eq!(wrapped("one two three", 9, 0), ["one two ", "three"]);
    // The space that ends a full row hangs past it.
    assert_eq!(wrapped("one two three", 7, 0), ["one two ", "three"]);
    assert_eq!(wrapped("a  b", 2, 0), ["a  ", "b"]);
}

#[test]
fn a_word_longer_than_a_row_breaks_where_the_row_ends() {
    assert_eq!(wrapped("abcdefgh ij", 3, 0), ["abc", "def", "gh ", "ij"]);
}

#[test]
fn the_indentation_is_never_a_place_to_break() {
    assert_eq!(wrapped("    abcdef", 6, 0), ["    ab", "cdef"]);
}

#[test]
fn continuation_rows_are_narrower_by_the_indent() {
    assert_eq!(
        wrapped("aa bb cc dd ee", 6, 3),
        ["aa bb ", "cc ", "dd ", "ee"]
    );
}

#[test]
fn a_line_that_fits_or_ends_in_spaces_stays_on_one_row() {
    assert_eq!(wrapped("short", 10, 0), ["short"]);
    assert_eq!(wrapped("fits     ", 5, 0), ["fits     "]);
    assert_eq!(wrapped("", 5, 0), [""]);
}

#[test]
fn a_hanging_indent_starts_past_the_lines_own_but_keeps_half_the_row() {
    let text = "    let a = b;";
    let stops = mono(text);
    let hanging = |width: f32| rows(text, &stops, WrapIndent::Hanging, px(width), px(10.));
    assert_eq!(hanging(100.).indent, px(50.));
    assert_eq!(hanging(80.).indent, px(40.));
    let edge = rows(text, &stops, WrapIndent::Edge, px(100.), px(10.));
    assert_eq!(edge.indent, Pixels::ZERO);
}

#[test]
fn a_row_keeps_a_space_free_at_its_right_edge() {
    let text = "aaaa bbbb";
    let stops = mono(text);
    let breaks = |width: f32| rows(text, &stops, WrapIndent::Edge, px(width), px(10.)).breaks;
    assert_eq!(breaks(100.), Vec::<usize>::new());
    assert_eq!(breaks(90.), [5]);
}

#[test]
fn a_break_starts_the_row_below() {
    let rows = Rows {
        breaks: vec![4, 8],
        indent: px(20.),
    };
    assert_eq!(rows.count(), 3);
    assert_eq!(
        [3, 4, 7, 8, 12].map(|index| rows.row_of(index)),
        [0, 1, 1, 2, 2]
    );
    assert_eq!(rows.range(1, 12), 4..8);
    assert_eq!(rows.range(2, 12), 8..12);
    assert_eq!(rows.indent(0), Pixels::ZERO);
    assert_eq!(rows.indent(2), px(20.));
}
