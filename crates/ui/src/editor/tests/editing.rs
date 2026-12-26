use gpui::TestAppContext;
use model::Source;

use super::*;
use crate::{editor::keys::Undo, test_support::secondary};

#[gpui::test]
async fn a_new_line_keeps_the_indentation(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    cx.simulate_keystrokes("end enter");
    cx.simulate_input("next");
    let text = text(&editor, cx);
    assert_eq!(text.lines().nth(1), Some("    next"));
}

#[gpui::test]
async fn a_new_line_in_a_crlf_file_ends_with_crlf(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    cx.simulate_input("first\r\n");
    cx.simulate_keystrokes("up end enter");
    assert!(text(&editor, cx).starts_with("first\r\n\r\n"));
}

#[gpui::test]
async fn undoing_a_change_leaves_the_cursor_unfolded(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    cx.simulate_keystrokes(&secondary("end"));
    cx.simulate_input("x");
    cx.run_until_parked_with_frame();
    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    cx.run_until_parked_with_frame();
    editor.read_with(cx, |editor, cx| {
        let line = editor
            .text(cx)
            .unwrap()
            .byte_to_line(editor.selection.cursor());
        assert!(editor.row_of(line).is_some());
    });
}

#[gpui::test]
async fn undo_takes_back_the_typing_since_the_cursor_last_moved(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    let original = text(&editor, cx);
    cx.simulate_input("one");
    cx.simulate_keystrokes("right");
    cx.simulate_input("two");
    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    assert!(text(&editor, cx).starts_with("one"));
    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    assert_eq!(text(&editor, cx), original);
}

#[gpui::test]
async fn a_commits_file_ignores_typing(cx: &mut TestAppContext) {
    let source = Source::Commit("5e35ea9".into());
    let (editor, _, ref mut cx) = editor_on(source, "crates/ui/src/lib.rs", cx).await;
    let original = text(&editor, cx);
    cx.simulate_input("x");
    cx.simulate_keystrokes("enter backspace");
    // Tab on a selection of several lines indents them, in a file that can change.
    cx.simulate_keystrokes(&secondary("a"));
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&editor, cx), original);
}
