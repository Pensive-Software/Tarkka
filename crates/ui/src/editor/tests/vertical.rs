use gpui::{
    EntityInputHandler, Modifiers, MouseButton, MouseDownEvent, TestAppContext, VisualTestContext,
    point,
};

use super::*;
use crate::test_support::secondary;

fn goal(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Goal> {
    editor.read_with(cx, |editor, _| editor.goal)
}

#[gpui::test]
async fn left_or_right_on_a_selection_forgets_the_goal(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    for key in ["left", "right"] {
        cx.simulate_keystrokes("shift-down");
        assert!(goal(&editor, cx).is_some());
        cx.simulate_keystrokes(key);
        assert_eq!(goal(&editor, cx), None, "after {key}");
    }
}

/// Sets a goal with Down, then checks that `step` forgets it.
fn forgets_the_goal(
    editor: &Entity<Editor>,
    cx: &mut VisualTestContext,
    name: &str,
    step: impl FnOnce(&mut VisualTestContext),
) {
    cx.simulate_keystrokes("down");
    assert!(goal(editor, cx).is_some());
    step(cx);
    assert_eq!(goal(editor, cx), None, "after {name}");
}

#[gpui::test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test clicks at window pixels"
)]
async fn clicks_undo_and_select_all_forget_the_goal(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    cx.simulate_input("x");
    let inside = editor.read_with(cx, |editor, _| {
        let layouts = editor.layouts.borrow();
        let row = layouts.first().unwrap();
        point(px(300.), row.bounds.center().y)
    });
    forgets_the_goal(&editor, cx, "click", |cx| {
        crate::test_support::click(cx, inside)
    });
    forgets_the_goal(&editor, cx, "double click", |cx| {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: inside,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    });
    forgets_the_goal(&editor, cx, "undo", |cx| {
        cx.simulate_keystrokes(&secondary("z"))
    });
    forgets_the_goal(&editor, cx, "select all", |cx| {
        cx.simulate_keystrokes(&secondary("a"))
    });
    forgets_the_goal(&editor, cx, "an input method's selection", |cx| {
        editor.update_in(cx, |editor, window, cx| {
            editor.set_selected_text_range(0..1, window, cx)
        })
    });
}

#[gpui::test]
async fn keys_move_by_row_on_a_wrapped_line(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    let long = "word ".repeat(100);
    cx.simulate_input(&format!("{long}\n"));
    cx.simulate_keystrokes(&secondary("home"));
    let at = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            let cursor = editor.selection.cursor();
            let layouts = editor.layouts.borrow();
            let layout = layouts.iter().find(|layout| layout.line == 0).unwrap();
            (cursor, layout.row_of(cursor))
        })
    };
    // Down stays on the line, at the start of its next row.
    cx.simulate_keystrokes("down");
    let (start, row) = at(cx);
    assert_eq!((row, &long[start - 1..start]), (1, " "));
    // End stops on the row's last character, then goes on to the line's end.
    cx.simulate_keystrokes("end");
    let (end, row) = at(cx);
    assert_eq!((row, &long[end..end + 1]), (1, " "));
    cx.simulate_keystrokes("end");
    assert_eq!(at(cx).0, long.len());
    let (_, last) = at(cx);
    assert!(last > 1);
    // Home goes back to the start of the row, then of the line.
    cx.simulate_keystrokes("home");
    let (start, row) = at(cx);
    assert_eq!((row, &long[start - 1..start]), (last, " "));
    cx.simulate_keystrokes("home");
    assert_eq!(at(cx), (0, 0));
    // Up from the next line lands on the last row, not the first.
    cx.simulate_keystrokes("end end down home up");
    assert_eq!(at(cx).1, last);
}
