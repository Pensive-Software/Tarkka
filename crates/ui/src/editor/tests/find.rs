use components::Answer;
use gpui::{TestAppContext, VisualTestContext};
use model::{ConflictSide, DocumentSide, Source, fixtures::SYNTAX_SAMPLE};
use theme::ActiveTheme;

use super::*;
use crate::test_support::{secondary, word};

fn selected(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Range<usize> {
    editor.read_with(cx, |editor, _| editor.selection.range.clone())
}

#[gpui::test]
async fn ctrl_f_selects_matches_as_the_query_is_typed_and_enter_steps_on(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    let original = "one two\nONE\none two";
    retype(original, cx);
    cx.simulate_keystrokes(&secondary("home"));
    cx.simulate_keystrokes(&secondary("f"));
    cx.simulate_input("one");
    assert_eq!(selected(&editor, cx), 0..3);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        selected(&editor, cx),
        8..11,
        "a query in small letters finds ONE"
    );
    cx.simulate_keystrokes("enter enter");
    assert_eq!(
        selected(&editor, cx),
        0..3,
        "the last match steps on to the first"
    );
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(selected(&editor, cx), 12..15);
    // Tab and typing stay in the field.
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&editor, cx), original);

    cx.simulate_keystrokes("escape");
    editor.update_in(cx, |editor, window, _| {
        assert!(editor.find.is_none());
        assert!(editor.focus_handle.is_focused(window));
    });
    // The match is still selected, so typing replaces it.
    cx.simulate_input("1");
    assert_eq!(text(&editor, cx), "one two\nONE\n1 two");
}

#[gpui::test]
async fn ctrl_f_searches_for_the_selected_text_and_follows_edits(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    retype("beta alpha\nbeta", cx);
    cx.simulate_keystrokes(&secondary("home"));
    cx.simulate_keystrokes(&word("shift-right"));
    cx.simulate_keystrokes(&secondary("f"));
    // The selection is the first match, and Enter goes to the second.
    assert_eq!(selected(&editor, cx), 0..4);
    cx.simulate_keystrokes("enter");
    assert_eq!(selected(&editor, cx), 11..15);

    // Text typed into the file adds a match and moves the ones after it.
    editor.update(cx, |editor, cx| editor.insert(Some(0..0), "beta ", cx));
    cx.simulate_keystrokes("enter");
    assert_eq!(selected(&editor, cx), 5..9);
    cx.simulate_keystrokes("enter");
    assert_eq!(selected(&editor, cx), 16..20);
}

#[gpui::test]
async fn find_counts_and_steps_to_the_matches_in_removed_lines_that_show(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
    let sample = text(&editor, cx);
    let replaced = sample.find("    private final").unwrap();
    let cafe = sample.find("final").unwrap();
    let limit = sample.rfind("final").unwrap();
    let count = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            editor
                .find_count(editor.find.as_ref().unwrap(), cx)
                .unwrap()
        })
    };
    // The fills behind the match in the removed line.
    let removed_fills = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            let colors = &cx.theme().colors;
            let document = editor.document.as_ref().unwrap().read(cx);
            let line = document.base_line_range(2).unwrap();
            let fills = editor.find_fills(DocumentSide::Base, &line, colors);
            let fill = |color| fills.iter().all(|(_, fill)| *fill == color);
            (fills.len(), fill(colors.selection), fill(colors.find_match))
        })
    };
    cx.simulate_keystrokes(&secondary("f"));
    cx.simulate_input("final");
    // The removed line shows above the line that replaced it, so its match comes first, in
    // the selection's color, with the cursor waiting under it.
    assert_eq!(count(cx), "1 of 3");
    assert_eq!(selected(&editor, cx), replaced..replaced);
    assert_eq!(removed_fills(cx), (1, true, false));
    cx.simulate_keystrokes("enter");
    assert_eq!(count(cx), "2 of 3");
    assert_eq!(selected(&editor, cx), cafe..cafe + "final".len());
    assert_eq!(removed_fills(cx), (1, false, true));
    cx.simulate_keystrokes("enter enter");
    assert_eq!(
        count(cx),
        "1 of 3",
        "the last match steps on to the removed one"
    );
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(selected(&editor, cx), limit..limit + "final".len());

    // Plain shows no removed lines, so there's nothing to find in them.
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    assert_eq!(count(cx), "2 of 2");
    assert_eq!(removed_fills(cx).0, 0);
}

#[gpui::test]
async fn find_leaves_out_the_marker_lines_a_conflicts_labels_stand_for(cx: &mut TestAppContext) {
    let (editor, ref mut cx) = conflicted_editor(cx).await;
    let conflicted = text(&editor, cx);
    let selected = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| editor.selection.range.clone())
    };
    let cursor = selected(cx);
    cx.simulate_keystrokes(&secondary("f"));
    // Only the marker lines say HEAD, and they don't show.
    cx.simulate_input("HEAD");
    assert_eq!(selected(cx), cursor);
    // A side's own lines are text to find, both of them.
    cx.simulate_keystrokes(&secondary("a"));
    cx.simulate_input("scale_factor");
    let ours = conflicted.find("scale_factor").unwrap();
    assert_eq!(selected(cx), ours..ours + "scale_factor".len());
    cx.simulate_keystrokes("enter");
    let theirs = conflicted.rfind("scale_factor").unwrap();
    assert_eq!(selected(cx), theirs..theirs + "scale_factor".len());
    // Escape closes the field and leaves the conflict as it was.
    cx.simulate_keystrokes("escape");
    assert_eq!(text(&editor, cx), conflicted);
    assert_eq!(side_labels(&editor, cx), 4);
    editor.update_in(cx, |editor, window, _| {
        assert!(editor.focus_handle.is_focused(window));
    });
}

#[gpui::test]
async fn find_in_the_three_panes_reaches_a_conflict_once_it_settles_into_the_result(
    cx: &mut TestAppContext,
) {
    let (editor, ref mut cx) = three_panes_editor(cx).await;
    let conflicted = text(&editor, cx);
    let selected = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| editor.selection.range.clone())
    };
    let count = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            let find = editor.find.as_ref().unwrap();
            editor.find_count(find, cx).unwrap()
        })
    };
    cx.simulate_keystrokes(&secondary("f"));
    // Both sides say scale_factor, but only the side panes show them.
    cx.simulate_input("scale_factor");
    assert_eq!(count(cx), "No matches");

    editor.update(cx, |editor, cx| {
        editor.answer(0, ConflictSide::Ours, Some(Answer::Accepted), cx);
        editor.answer(0, ConflictSide::Theirs, Some(Answer::Dismissed), cx);
    });
    cx.run_until_parked_with_frame();
    assert_eq!(count(cx), "1 match");
    cx.simulate_keystrokes("enter");
    assert_eq!(count(cx), "1 of 1");
    let settled = text(&editor, cx);
    let ours = settled.find("scale_factor").unwrap();
    assert_eq!(selected(cx), ours..ours + "scale_factor".len());

    // Escape closes the field and leaves the other conflict in the panes.
    cx.simulate_keystrokes("escape");
    assert_ne!(settled, conflicted);
    assert!(editor.read_with(cx, |editor, _| editor.shows_panes()));
    editor.update_in(cx, |editor, window, _| {
        assert!(editor.find.is_none());
        assert!(editor.focus_handle.is_focused(window));
    });
}
