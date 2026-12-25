use components::Answer;
use gpui::{TestAppContext, VisualTestContext};
use model::ConflictSide;

use super::*;
use crate::{
    editor::keys::{Redo, Undo},
    test_support::secondary,
};

/// Three panes on the conflict screen, with the cursor on the empty line of the first conflict's
/// result, and where that line starts.
async fn on_empty_result(
    cx: &mut TestAppContext,
) -> (Entity<Editor>, usize, &mut VisualTestContext) {
    let (editor, cx) = three_panes_editor(cx).await;
    let start = text(&editor, cx).find("<<<<<<<").unwrap();
    editor.update_in(cx, |editor, window, cx| {
        editor.on_conflict_screen = true;
        editor.update_rows(cx);
        editor.move_cursor(start, false, window, cx);
    });
    cx.run_until_parked();
    (editor, start, cx)
}

fn cursor(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    editor.read_with(cx, |editor, _| editor.selection.cursor())
}

fn answer(
    editor: &Entity<Editor>,
    side: ConflictSide,
    answer: Option<Answer>,
    cx: &mut VisualTestContext,
) {
    editor.update(cx, |editor, cx| editor.answer(0, side, answer, cx));
}

#[gpui::test]
async fn text_typed_in_an_empty_result_settles_nothing_and_stays_once_its_settled(
    cx: &mut TestAppContext,
) {
    let (editor, start, cx) = on_empty_result(cx).await;
    let conflicted = text(&editor, cx);
    cx.simulate_input("mine");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("too");
    let typed = text(&editor, cx);
    assert_eq!(
        typed,
        [&conflicted[..start], "mine\ntoo\n", &conflicted[start..]].concat()
    );
    let answered =
        |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.answered_conflicts());
    assert_eq!(answered(cx), [false, false]);

    answer(&editor, ConflictSide::Ours, Some(Answer::Dismissed), cx);
    answer(&editor, ConflictSide::Theirs, Some(Answer::Dismissed), cx);
    assert_eq!(answered(cx), [true, false]);
    let end = start + conflicted[start..].find(">>>>>>>").unwrap();
    let end = end + conflicted[end..].find('\n').unwrap() + 1;
    assert_eq!(
        text(&editor, cx),
        [&conflicted[..start], "mine\ntoo\n", &conflicted[end..]].concat()
    );
    answer(&editor, ConflictSide::Theirs, None, cx);
    assert_eq!(text(&editor, cx), typed);
}

#[gpui::test]
async fn undo_takes_back_what_was_typed_in_an_empty_result_at_once(cx: &mut TestAppContext) {
    let (editor, start, cx) = on_empty_result(cx).await;
    let conflicted = text(&editor, cx);
    for letter in ["o", "w", "n"] {
        cx.simulate_input(letter);
    }
    let typed = text(&editor, cx);
    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    cx.run_until_parked();
    assert_eq!(text(&editor, cx), conflicted);
    assert_eq!(cursor(&editor, cx), start);
    editor.update_in(cx, |editor, window, cx| editor.redo(&Redo, window, cx));
    cx.run_until_parked();
    assert_eq!(text(&editor, cx), typed);
    assert!(editor.read_with(cx, |editor, _| editor.has_own_text()));
}

#[gpui::test]
async fn deleting_all_that_was_typed_leaves_the_empty_line(cx: &mut TestAppContext) {
    let (editor, start, cx) = on_empty_result(cx).await;
    let conflicted = text(&editor, cx);
    cx.simulate_input("a");
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&editor, cx), conflicted);
    assert_eq!(cursor(&editor, cx), start);
    // One line break is two empty lines, so taking it back leaves the one.
    cx.simulate_keystrokes("enter");
    assert_eq!(
        text(&editor, cx),
        [&conflicted[..start], "\n\n", &conflicted[start..]].concat()
    );
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&editor, cx), conflicted);
}

#[gpui::test]
async fn the_cursor_and_edits_stay_on_the_empty_line(cx: &mut TestAppContext) {
    let (editor, start, cx) = on_empty_result(cx).await;
    let conflicted = text(&editor, cx);
    let after = editor.read_with(cx, |editor, cx| {
        let line = editor.conflicts.framed()[0].lines.end;
        editor.text(cx).unwrap().line_to_byte(line)
    });
    for key in ["end", "home", "delete", &secondary("/")] {
        cx.simulate_keystrokes(key);
        assert_eq!(cursor(&editor, cx), start, "{key}");
    }
    for (key, to) in [
        ("right", after),
        ("left", start),
        ("down", after),
        ("end", conflicted[after..].find('\n').unwrap() + after),
        // From further along, there's nothing on the line to go to but its start.
        ("up", start),
        ("backspace", start - 1),
    ] {
        cx.simulate_keystrokes(key);
        assert_eq!(cursor(&editor, cx), to, "{key}");
    }
    assert_eq!(text(&editor, cx), conflicted);
}

#[gpui::test]
async fn typing_over_a_selection_that_ends_on_the_empty_line_joins_nothing_onto_the_conflict(
    cx: &mut TestAppContext,
) {
    let (editor, start, cx) = on_empty_result(cx).await;
    let conflicted = text(&editor, cx);
    cx.simulate_keystrokes("shift-left shift-left");
    cx.simulate_input("x");
    assert_eq!(
        text(&editor, cx),
        [&conflicted[..start - 2], "x\n", &conflicted[start..]].concat()
    );
    assert_eq!(conflict_total(&editor, cx), 2);
}

fn conflict_total(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    editor.read_with(cx, |editor, _| editor.conflict_count())
}
