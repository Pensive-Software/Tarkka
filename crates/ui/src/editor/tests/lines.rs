use gpui::TestAppContext;

use super::*;
use crate::{editor::keys::Undo, test_support::secondary};

#[gpui::test]
async fn shift_tab_outdents_the_selected_lines_as_one_undo_step(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    let original = "    one\n        two\nthree\n    four";
    retype(original, cx);
    // Selects the second and third lines, up to the fourth's start.
    cx.simulate_keystrokes(&secondary("home"));
    cx.simulate_keystrokes("down shift-down shift-down shift-tab");
    assert_eq!(text(&editor, cx), "    one\n    two\nthree\n    four");
    editor.read_with(cx, |editor, _| assert_eq!(editor.selection.range, 8..22));

    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    assert_eq!(text(&editor, cx), original);
}

#[gpui::test]
async fn shift_tab_keeps_the_cursor_on_its_text(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    retype("        one", cx);
    cx.simulate_keystrokes("left shift-tab");
    assert_eq!(text(&editor, cx), "    one");
    cx.simulate_input("X");
    assert_eq!(text(&editor, cx), "    onXe");
}

#[gpui::test]
async fn tab_indents_the_lines_of_a_selection_that_spans_several(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    retype("one\n\ntwo\nthree", cx);
    cx.simulate_keystrokes(&secondary("home"));
    cx.simulate_keystrokes("shift-down shift-down shift-end tab");
    assert_eq!(text(&editor, cx), "    one\n\n    two\nthree");
    // The lines stay selected, so Tab again indents them again.
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&editor, cx), "        one\n\n        two\nthree");

    // A selection inside one line is typed over.
    cx.simulate_keystrokes("down home shift-right tab");
    assert_eq!(text(&editor, cx), "        one\n\n        two\n    hree");
}

#[gpui::test]
async fn ctrl_slash_comments_the_selected_lines_the_way_the_language_does(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor(cx).await;
    let original = "fn main() {\n    run();\n}";
    retype(original, cx);
    cx.simulate_keystrokes(&secondary("home"));
    cx.simulate_keystrokes("shift-down shift-end");
    cx.simulate_keystrokes(&secondary("/"));
    assert_eq!(text(&editor, cx), "// fn main() {\n//     run();\n}");
    // The lines stay selected, so the same keys take the comments off.
    cx.simulate_keystrokes(&secondary("/"));
    assert_eq!(text(&editor, cx), original);

    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    assert_eq!(text(&editor, cx), "// fn main() {\n//     run();\n}");
}
