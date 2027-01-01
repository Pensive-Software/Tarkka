use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

use super::*;
use crate::{
    reading::tests::{number, page, settle, wheel, written},
    test_support::{click, px, secondary},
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
    clipboard(cx)
}

fn copied_by_key(cx: &mut VisualTestContext) -> String {
    cx.simulate_keystrokes(&secondary("c"));
    clipboard(cx)
}

fn clipboard(cx: &mut VisualTestContext) -> String {
    (cx.read_from_clipboard().and_then(|item| item.text())).unwrap()
}

#[gpui::test]
fn the_menu_is_on_the_lines_picked_or_else_the_one_right_clicked(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    for line in [1, 3] {
        let at = number(0, DiffLine::New(line), &view, cx);
        cx.simulate_click(at, Modifiers::shift());
    }
    settle(cx);
    right_click(DiffLine::Old(2), &view, cx);
    let picked = [
        r#"name = "ferry""#,
        r#"version = "0.8.2""#,
        r#"version = "0.9.0""#,
        r#"edition = "2024""#,
    ];
    assert_eq!(copied(cx), picked.join("\n"));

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
fn the_copy_key_takes_the_picked_lines_unless_a_field_or_the_comments_have_the_keyboard(
    cx: &mut TestAppContext,
) {
    let (view, cx) = page(1400., cx);
    let at = number(0, DiffLine::New(0), &view, cx);
    cx.simulate_click(at, Modifiers::shift());
    settle(cx);
    assert_eq!(copied_by_key(cx), "[package]");

    cx.simulate_keystrokes("c");
    cx.simulate_input("Why?");
    cx.simulate_keystrokes(&secondary("a"));
    assert_eq!(copied_by_key(cx), "Why?");

    view.update_in(cx, |view, window, cx| {
        window.focus(&view.find.focus_handle(cx), cx)
    });
    assert_eq!(copied_by_key(cx), "Why?", "nothing is selected");
    cx.simulate_input("ferry");
    cx.simulate_keystrokes(&secondary("a"));
    assert_eq!(copied_by_key(cx), "ferry");

    view.update_in(cx, |view, window, cx| {
        window.focus(&view.focus_handle, cx);
        view.toggle_comments(window, cx);
    });
    settle(cx);
    assert_eq!(copied_by_key(cx), "ferry", "the comments cover the lines");
}

#[gpui::test]
fn lines_folded_away_between_the_ones_picked_are_copied_too(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    view.read_with(cx, |view, cx| {
        let around = view.lines.rows.windows(3).find_map(|rows| {
            let RowKind::Code(Row::Fold { lines, .. }) = &rows[1].kind else {
                return None;
            };
            let (file, from, to) = (rows[1].file, rows[0].line()?, rows[2].line()?);
            Some((Pick { file, from, to }, lines.start - 1..lines.end + 1))
        });
        let (pick, lines) = around.expect("no fold is between two lines");
        let document = view.files[pick.file].file.document.as_ref().unwrap();
        let text = document.read(cx).text().to_string();
        let whole: Vec<_> = text.lines().collect();
        assert_eq!(view.picked_text(pick), Some(whole[lines].join("\n")));
    });
}

#[gpui::test]
fn scrolling_closes_the_menu(cx: &mut TestAppContext) {
    let (view, cx) = page(1400., cx);
    right_click(DiffLine::New(0), &view, cx);
    assert!(cx.debug_bounds("menu-item:Copy").is_some());
    let beside = number(0, DiffLine::New(4), &view, cx) - point(px(8.), px(0.));
    wheel(cx, beside);
    assert!(cx.debug_bounds("menu-item:Copy").is_none());
}

#[gpui::test]
fn closing_the_menu_leaves_the_keyboard_to_the_page_or_the_comment_being_written(
    cx: &mut TestAppContext,
) {
    let (view, cx) = page(1400., cx);
    let from_the_search = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            window.focus(&view.find.focus_handle(cx), cx)
        });
        right_click(DiffLine::New(0), &view, cx);
        cx.simulate_keystrokes("escape");
        settle(cx);
    };
    from_the_search(cx);
    cx.simulate_keystrokes("c");
    cx.simulate_input("Wh");
    from_the_search(cx);
    cx.simulate_input("y?");
    assert_eq!(written(&view, cx).unwrap().0, "Why?");
}
