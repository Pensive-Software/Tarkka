use super::unwrapped;

#[test]
fn a_wrapped_paragraph_becomes_one_line() {
    let wrapped = "The palette fills the page, so the same keys work\n\
        before and after a project is open. Escape clears\n\
        the field first and then closes the palette on\n\
        Windows.\n\
        \n\
        The field keeps what you typed when the palette\n\
        closes.";
    let shown = "The palette fills the page, so the same keys work before and after a project is \
        open. Escape clears the field first and then closes the palette on Windows.\n\
        \n\
        The field keeps what you typed when the palette closes.";
    assert_eq!(unwrapped(wrapped), shown);
}

#[test]
fn a_wrapped_list_item_becomes_one_line() {
    let wrapped = "- Ctrl K opens the palette from any screen, even\n  \
          with a dialog open\n\
        - Escape closes it";
    let shown = "- Ctrl K opens the palette from any screen, even with a dialog open\n\
        - Escape closes it";
    assert_eq!(unwrapped(wrapped), shown);
}

/// In each of these, the word after a break wouldn't have fit on the line above.
#[test]
fn a_break_somebody_meant_stays() {
    for meant in [
        "- Ctrl K opens the palette from any screen you're on\n- Escape closes it",
        "1. Ctrl K opens the palette from any screen you're on\n2. Escape closes it",
        "    let palette = Palette::open(window, cx, Scope::All);\n    palette.focus(window);",
        "```\nlet palette = Palette::open(window, cx, Scope::All);\npalette.focus(window);\n```",
        "Signed-off-by: Sam Doe <sam.doe@mail.example.com>\nReviewed-by: Alex Roe <alex@example.com>",
        "crates/ui/src/project/changes_panel/timeline.rs\ncrates/ui/src/project/rail.rs",
        "> The palette should open from any screen you're on\n> and close on Escape",
        "Closes https://example.com/tarkka/tarkka/issues/1204\nCloses https://example.com/issues/98",
        "Fixes #12\nCloses #13",
    ] {
        assert_eq!(unwrapped(meant), meant);
    }
}

#[test]
fn a_long_link_doesnt_hide_how_wide_a_paragraph_was_wrapped() {
    let wrapped = "The palette keeps what you typed when it closes, as\n\
        asked for in\n\
        https://example.com/tarkka/tarkka/issues/1204#issuecomment-2048";
    let shown = wrapped.replace('\n', " ");
    assert_eq!(unwrapped(wrapped), shown);
}

#[test]
fn a_line_that_ends_early_stays_apart() {
    let text = "The palette opens on Ctrl K.\nThe field keeps what you typed when it closes.";
    assert_eq!(unwrapped(text), text);
}
