use gpui::{ClipboardItem, Modifiers, MouseButton, Point, TestAppContext, point};
use model::Source;

use super::*;
use crate::test_support::click;

/// A little into `line` of the text.
fn within(line: usize, editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Point<Pixels> {
    editor.read_with(cx, |editor, _| {
        let layouts = editor.layouts.borrow();
        let layout = layouts.iter().find(|layout| layout.line == line);
        layout.unwrap().bounds.origin + point(px(12.), px(6.))
    })
}

fn right_click(line: usize, editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    let at = within(line, editor, cx);
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
}

fn pick(item: &'static str, cx: &mut VisualTestContext) {
    let item = cx.debug_bounds(item).expect("the menu has it");
    click(cx, item.center());
}

fn line(line: usize, editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    text(editor, cx).lines().nth(line).unwrap().to_owned()
}

#[gpui::test]
async fn the_menu_cuts_whats_selected_and_pastes_where_it_opened(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    let (first, third) = (line(0, &editor, cx), line(2, &editor, cx));
    cx.simulate_keystrokes("shift-end");
    right_click(0, &editor, cx);
    pick("menu-item:Cut", cx);
    assert_eq!(line(0, &editor, cx), "");

    right_click(2, &editor, cx);
    assert!(cx.debug_bounds("menu-unavailable:Cut").is_some());
    pick("menu-item:Paste", cx);
    let pasted = line(2, &editor, cx);
    let (before, after) = pasted.split_once(&first).expect("it isn't on that line");
    assert_eq!(format!("{before}{after}"), third);

    // The editor has the keyboard back.
    cx.simulate_input("x");
    assert_eq!(line(2, &editor, cx), format!("{before}{first}x{after}"));
}

#[gpui::test]
async fn the_menu_only_copies_from_a_file_that_cant_be_edited(cx: &mut TestAppContext) {
    let source = Source::Commit("5e35ea9".into());
    let (editor, _, cx) = editor_on(source, "crates/ui/src/lib.rs", cx).await;
    cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    cx.simulate_keystrokes(&secondary("a"));
    let shown = editor.read_with(cx, |editor, _| editor.layouts.borrow()[0].line);
    right_click(shown, &editor, cx);
    for item in ["menu-unavailable:Cut", "menu-unavailable:Paste"] {
        assert!(cx.debug_bounds(item).is_some(), "{item}");
    }
    pick("menu-item:Copy", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, Some(text(&editor, cx)));
}

#[gpui::test]
async fn no_hover_card_opens_while_the_menu_is_open(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    let hovers = |cx: &mut VisualTestContext| {
        let at = within(0, &editor, cx);
        cx.simulate_mouse_move(at, None, Modifiers::none());
        editor.read_with(cx, |editor, _| editor.hover.is_some())
    };
    assert!(hovers(cx));
    right_click(4, &editor, cx);
    assert!(!hovers(cx));
}

#[gpui::test]
async fn scrolling_closes_the_menu(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    right_click(0, &editor, cx);
    assert!(cx.debug_bounds("menu-item:Paste").is_some());
    let beside = within(0, &editor, cx) - point(px(8.), px(0.));
    cx.simulate_event(gpui::ScrollEvent {
        position: beside,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-10.))),
        ..Default::default()
    });
    assert!(cx.debug_bounds("menu-item:Paste").is_none());
}
