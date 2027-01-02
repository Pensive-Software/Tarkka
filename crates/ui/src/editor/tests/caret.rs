use super::*;
use crate::text_editing::SMOOTH_CURSOR;

/// The height the cursor is drawn at while it glides.
fn gliding(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Pixels> {
    editor.read_with(cx, |editor, cx| Some(editor.caret.gliding(cx)?.y))
}

/// How many things wait for the next frame, which it then draws.
fn next_frame(cx: &mut VisualTestContext) -> usize {
    let ran = cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    ran
}

#[gpui::test]
async fn the_cursor_glides_across_rows_and_then_asks_for_no_more_frames(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    let row = |line: usize, cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            let layouts = editor.layouts.borrow();
            let layout = layouts.iter().find(|layout| layout.line == line);
            layout.unwrap().bounds.top()
        })
    };
    let (first, second) = (row(0, cx), row(1, cx));
    assert_eq!(gliding(&editor, cx), None);

    cx.simulate_keystrokes("down");
    let cursor = editor.read_with(cx, |editor, _| editor.selection.cursor());
    assert!(cursor > 0, "the cursor itself doesn't wait");
    assert_eq!(gliding(&editor, cx), Some(first));
    cx.executor().advance_clock(Duration::from_millis(20));
    assert!(next_frame(cx) > 0);
    let on_the_way = gliding(&editor, cx).unwrap();
    assert!(first < on_the_way && on_the_way < second, "{on_the_way:?}");

    run_frames(cx, Duration::from_millis(100));
    assert_eq!(gliding(&editor, cx), None);
    assert_eq!(next_frame(cx), 0);
}

#[gpui::test]
async fn the_cursor_jumps_with_motion_reduced_or_the_setting_off(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.simulate_keystrokes("down");
    assert_eq!(gliding(&editor, cx), None);
    cx.update(|_, cx| {
        cx.set_reduce_motion(false);
        SMOOTH_CURSOR.set(false, cx);
    });
    cx.simulate_keystrokes("down");
    assert_eq!(gliding(&editor, cx), None);
    cx.update(|_, cx| SMOOTH_CURSOR.set(true, cx));
    cx.simulate_keystrokes("down down");
    assert!(gliding(&editor, cx).is_some());
}
