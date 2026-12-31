use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::*;
use crate::{
    reading::tests::{number, page, settle, written},
    test_support::click,
};

fn right_click(line: DiffLine, view: &Entity<ReadingView>, cx: &mut VisualTestContext) {
    let at = number(0, line, view, cx);
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    settle(cx);
}

fn pick(item: &'static str, cx: &mut VisualTestContext) {
    let item = cx.debug_bounds(item).expect("the menu has it");
    click(cx, item.center());
    settle(cx);
}

fn copied(cx: &mut VisualTestContext) -> String {
    pick("menu-item:Copy", cx);
    (cx.read_from_clipboard().and_then(|item| item.text())).unwrap()
}

#[gpui::test]
fn the_menu_is_on_the_lines_picked_or_else_the_one_right_clicked(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    let shift = Modifiers::shift();
    for line in [2, 4] {
        let at = number(0, DiffLine::New(line), &view, cx);
        cx.simulate_click(at, shift);
    }
    settle(cx);
    right_click(DiffLine::New(3), &view, cx);
    assert_eq!(copied(cx).split('\n').count(), 3);

    right_click(DiffLine::New(0), &view, cx);
    assert_eq!(copied(cx), "[package]");

    right_click(DiffLine::New(0), &view, cx);
    pick("menu-item:Comment", cx);
    let on = |line| Some((DiffLine::New(line), DiffLine::New(line)));
    assert_eq!(written(&view, cx).map(|(_, lines)| lines), on(0));

    // Leaves what's typed and moves it, as a drag over other lines does.
    cx.simulate_input("Why?");
    right_click(DiffLine::New(4), &view, cx);
    pick("menu-item:Comment", cx);
    let moved = written(&view, cx).unwrap();
    assert_eq!((moved.0.as_str(), Some(moved.1)), ("Why?", on(4)));
}

#[gpui::test]
fn lines_folded_away_between_the_ones_picked_are_copied_too(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    view.read_with(cx, |view, _| {
        let around = view.lines.rows.windows(3).find_map(|rows| {
            let RowKind::Code(Row::Fold { lines, .. }) = &rows[1].kind else {
                return None;
            };
            Some((rows[1].file, rows[0].line()?, rows[2].line()?, lines.len()))
        });
        let (file, from, to, folded) = around.expect("no fold is between two lines");
        let text = view.picked_text(Pick { file, from, to }).unwrap();
        assert_eq!(text.split('\n').count(), folded + 2);
    });
}
