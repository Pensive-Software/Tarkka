use gpui::{Modifiers, TestAppContext, VisualTestContext, point};
use model::{Source, fixtures::LANGUAGE_SAMPLE};

use super::*;

#[gpui::test]
async fn ctrl_click_on_a_symbol_moves_the_cursor_to_its_definition(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor_on(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    let (call, declared) = editor.read_with(cx, |editor, cx| {
        let text = editor.text(cx).unwrap().to_string();
        let call = text.find("shorten(&greeting)").unwrap();
        (call, text.find("fn shorten").unwrap() + "fn ".len())
    });
    let over = editor.read_with(cx, |editor, cx| {
        let line = editor.text(cx).unwrap().byte_to_line(call);
        let layouts = editor.layouts.borrow();
        let layout = layouts.iter().find(|layout| layout.line == line).unwrap();
        let at = layout.position_of(call + 1, editor.scroll_x);
        point(at.x, at.y + layout.line_height() / 2.)
    });
    let ctrl = cx.update(|_, cx| Modifiers::secondary_key(cx));
    let link = |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.link.clone());

    cx.simulate_mouse_move(over, None, Modifiers::none());
    assert_eq!(link(cx), None);
    cx.simulate_mouse_move(over, None, ctrl);
    assert_eq!(link(cx), Some(call..call + "shorten".len()));
    cx.simulate_click(over, ctrl);
    cx.run_until_parked_with_frame();
    let cursor = editor.read_with(cx, |editor, _| editor.selection.cursor());
    assert_eq!(cursor, declared);
}
