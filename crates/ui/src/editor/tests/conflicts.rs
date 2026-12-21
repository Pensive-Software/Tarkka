use components::Answer;
use gpui::{TestAppContext, VisualTestContext};
use model::{
    ConflictSide, Source,
    fixtures::{CONFLICTED_SAMPLE, HARBOR_ROOT},
};

use super::*;
use crate::editor::keys::Undo;

#[gpui::test]
async fn only_a_conflicted_file_shows_its_conflicts_as_sides(cx: &mut TestAppContext) {
    let source = Source::Uncommitted;
    let (editor, _, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
    assert_eq!(side_labels(&editor, cx), 0);
    editor.update(cx, |editor, cx| editor.set_conflicted(true, cx));
    assert_eq!(side_labels(&editor, cx), 4);
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    assert_eq!(side_labels(&editor, cx), 0);
}

#[gpui::test]
async fn answering_both_sides_settles_a_conflict_as_one_undo_step(cx: &mut TestAppContext) {
    let (editor, cx) = conflicted_editor(cx).await;
    let conflicted = text(&editor, cx);
    editor.update(cx, |editor, cx| {
        editor.answer(1, ConflictSide::Theirs, Answer::Accepted, cx);
    });
    assert_eq!(text(&editor, cx), conflicted);
    editor.update(cx, |editor, cx| {
        editor.answer(1, ConflictSide::Ours, Answer::Accepted, cx);
    });
    cx.run_until_parked();
    let settled = text(&editor, cx);
    // Theirs was answered first, so its lines come first.
    assert!(settled.contains(
        "    let size = base * scale;\n    let size = size.max(MIN_FONT);\n    \
         size.round()\n    size.round()\n}"
    ));
    assert_eq!(side_labels(&editor, cx), 2);

    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    cx.run_until_parked();
    assert_eq!(text(&editor, cx), conflicted);
    assert_eq!(side_labels(&editor, cx), 4);
}

#[gpui::test]
async fn the_cursor_and_edits_stay_off_marker_lines(cx: &mut TestAppContext) {
    let (editor, cx) = conflicted_editor(cx).await;
    let conflicted = text(&editor, cx);
    let ours = "    window.scale_factor() * settings.ui_scale";
    let ours_end = conflicted.find(ours).unwrap() + ours.len();
    let theirs = conflicted.find("    window.scale_factor().max").unwrap();
    let cursor =
        |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.selection.cursor());

    editor.update_in(cx, |editor, window, cx| {
        editor.move_cursor(ours_end, false, window, cx)
    });
    // Past the end of ours is theirs, with the marker line between them stepped over.
    cx.simulate_keystrokes("right");
    assert_eq!(cursor(cx), theirs);
    // Backspace there would join theirs onto the marker.
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&editor, cx), conflicted);
    cx.simulate_keystrokes("left");
    assert_eq!(cursor(cx), ours_end);
    cx.simulate_keystrokes("delete");
    assert_eq!(text(&editor, cx), conflicted);
    // Typing on a side's own line still edits it.
    cx.simulate_input("x");
    assert!(text(&editor, cx).contains(&format!("{ours}x\n=======")));
}
