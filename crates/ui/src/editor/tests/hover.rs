use gpui::{Modifiers, TestAppContext, point};
use model::{Source, fixtures::LANGUAGE_SAMPLE};

use super::*;
use crate::editor::hover;

#[gpui::test]
async fn resting_on_a_symbol_shows_what_the_server_says_until_the_pointer_leaves(
    cx: &mut TestAppContext,
) {
    let (editor, _, cx) = editor_on(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    let (call, line) = editor.read_with(cx, |editor, cx| {
        let text = editor.text(cx).unwrap();
        let call = text.to_string().find("shorten(&greeting)").unwrap();
        (call, text.byte_to_line(call))
    });
    let (over, beside, hinted) = editor.read_with(cx, |editor, _| {
        let layouts = editor.layouts.borrow();
        let layout = layouts.iter().find(|layout| layout.line == line).unwrap();
        let at = layout.position_of(call + 1, editor.scroll_x);
        let (x, y) = (at.x, at.y + layout.line_height() / 2.);
        let end = layout.bounds.right() - layout.bounds.size.width / 10.;
        let hinted = layouts
            .iter()
            .find(|layout| layout.text().contains("let greeting"))
            .map(|layout| layout.text().to_owned());
        (point(x, y), point(end, y), hinted)
    });
    // The fake server's inferred type shows after the binding.
    assert!(
        hinted.is_some_and(|text| text.contains("let greeting: String = ")),
        "no hint"
    );

    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| {
        editor.hover.as_ref().is_some_and(|hover| !hover.shown)
    }));
    cx.executor().advance_clock(hover::HOVER_DELAY);
    cx.run_until_parked();
    editor.read_with(cx, |editor, cx| {
        let hover = editor.hover.as_ref().unwrap();
        assert!(hover.shown);
        assert_eq!(hover.at.line, line);
        let info = hover.info.as_ref().unwrap();
        let code = info.document.code.iter();
        let mut code = code.map(|code| code.text.as_str());
        assert!(code.any(|code| code.contains("fn shorten(text: &str) -> String")));
        assert!(hover.card(cx).is_some());
    });

    let card = cx.debug_bounds("hover-card").unwrap();
    cx.simulate_mouse_move(card.center(), None, Modifiers::none());
    cx.executor().advance_clock(hover::HOVER_DELAY);
    cx.run_until_parked();
    assert!(
        editor.read_with(cx, |editor, _| editor.hover.is_some()),
        "it closed under the pointer"
    );
    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.executor().advance_clock(hover::HOVER_DELAY);
    cx.run_until_parked();

    // Past the end of the line is off the text: the card waits briefly, then closes.
    cx.simulate_mouse_move(beside, None, Modifiers::none());
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.hover.is_some()));
    cx.executor().advance_clock(hover::HOVER_DELAY);
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.hover.is_none()));

    // A change to the text, as a reload makes, closes the card. An offset from lines painted
    // before it that's now past the end opens none.
    editor.update(cx, |editor, cx| {
        editor.hover(call + 1, gpui::Pixels::ZERO, cx)
    });
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.hover.is_some()));
    let document = editor.read_with(cx, |editor, _| editor.document.clone().unwrap());
    document.update(cx, |document, cx| document.edit(0..0, "// ", cx));
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.hover.is_none()));
    editor.update(cx, |editor, cx| {
        let past_the_end = editor.text(cx).unwrap().len_bytes() + 10;
        editor.hover(past_the_end, gpui::Pixels::ZERO, cx);
        assert!(editor.hover.is_none());
    });
}

#[gpui::test]
async fn the_card_hangs_under_the_result_of_the_three_panes(cx: &mut TestAppContext) {
    let (editor, cx) = three_panes_editor(cx).await;
    let over = editor.read_with(cx, |editor, cx| {
        let text = editor.text(cx).unwrap();
        let name = text.to_string().find("fn ").unwrap() + 3;
        let line = text.byte_to_line(name);
        let layouts = editor.layouts.borrow();
        let layout = layouts.iter().find(|layout| layout.line == line).unwrap();
        let at = layout.position_of(name, editor.scroll_x);
        point(at.x + px(1.), at.y + layout.line_height() / 2.)
    });
    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.executor().advance_clock(hover::HOVER_DELAY);
    cx.run_until_parked();
    let card = cx.debug_bounds("hover-card").unwrap();
    // Give or take the line between the panes.
    assert!((card.left() - over.x).abs() < px(2.), "{card:?} {over:?}");
}
