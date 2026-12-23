use gpui::{ClipboardItem, Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::test_support::{px, secondary, word};

fn input_window(cx: &mut TestAppContext) -> (Entity<TextInput>, &mut VisualTestContext) {
    crate::test_support::init(cx);
    let (input, cx) = cx.add_window_view(|_, cx| TextInput::new(cx));
    input.update_in(cx, |input, window, cx| {
        window.focus(&input.focus_handle(cx), cx)
    });
    (input, cx)
}

fn text(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> String {
    input.read_with(cx, |input, _| input.text().to_string())
}

#[gpui::test]
fn select_all_cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.simulate_input("tarkka");
    cx.simulate_keystrokes(&format!("{} {}", secondary("a"), secondary("x")));
    assert_eq!(text(&input, cx), "");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("tarkka"));

    cx.simulate_keystrokes(&format!("{} {}", secondary("v"), secondary("v")));
    assert_eq!(text(&input, cx), "tarkkatarkka");
}

#[gpui::test]
fn arrows_backspace_and_delete_edit_around_the_cursor(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.simulate_input("abcd");
    cx.simulate_keystrokes("left left backspace");
    assert_eq!(text(&input, cx), "acd");
    cx.simulate_keystrokes("delete");
    assert_eq!(text(&input, cx), "ad");
    cx.simulate_keystrokes("home");
    cx.simulate_input("x");
    cx.simulate_keystrokes("end");
    cx.simulate_input("y");
    assert_eq!(text(&input, cx), "xady");
}

#[gpui::test]
fn the_word_keys_move_and_delete_by_word(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.simulate_input("open the file");
    cx.simulate_keystrokes(&format!("{} {}", word("left"), word("left")));
    cx.simulate_input("x");
    assert_eq!(text(&input, cx), "open xthe file");
    cx.simulate_keystrokes(&word("backspace"));
    assert_eq!(text(&input, cx), "open the file");
}

#[gpui::test]
fn shift_home_and_shift_end_select_to_the_ends(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.simulate_input("abcd");
    cx.simulate_keystrokes("left left shift-home");
    cx.simulate_input("x");
    assert_eq!(text(&input, cx), "xcd");
    cx.simulate_keystrokes("shift-end");
    cx.simulate_input("y");
    assert_eq!(text(&input, cx), "xy");
}

#[gpui::test]
fn home_stops_after_leading_spaces_first(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.simulate_input("  ab");
    cx.simulate_keystrokes("home");
    cx.simulate_input("x");
    assert_eq!(text(&input, cx), "  xab");
    cx.simulate_keystrokes("home home");
    cx.simulate_input("y");
    assert_eq!(text(&input, cx), "y  xab");
}

#[gpui::test]
fn pasted_line_breaks_become_spaces(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("one\r\ntwo\nthree".into()));
    cx.simulate_keystrokes(&secondary("v"));
    assert_eq!(text(&input, cx), "one two three");
}

#[gpui::test]
fn an_input_methods_line_breaks_become_spaces(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    input.update_in(cx, |input, window, cx| {
        input.replace_text_in_range(None, "a\r\nb\rc\nd", window, cx)
    });
    assert_eq!(text(&input, cx), "a b c d");
    cx.simulate_keystrokes("home end");
    cx.simulate_input("!");
    assert_eq!(text(&input, cx), "a b c d!");
}

#[gpui::test]
fn a_composition_can_select_inside_a_combining_character(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    cx.simulate_input("ab");
    input.update_in(cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "e\u{301}", Some(1..1), window, cx);
        assert_eq!(input.marked_text_range(window, cx), Some(2..4));
        assert_eq!(input.selection.range, 3..3);
        input.replace_text_in_range(None, "\u{e9}", window, cx);
        assert_eq!(input.marked_text_range(window, cx), None);
    });
    assert_eq!(text(&input, cx), "ab\u{e9}");
}

/// Where the cursor is drawn, and the field it's in.
fn cursor_in_field(
    input: &Entity<TextInput>,
    cx: &mut VisualTestContext,
) -> (Bounds<Pixels>, Bounds<Pixels>) {
    cx.run_until_parked();
    input.update_in(cx, |input, window, cx| {
        let field = input.last_bounds.expect("the field is drawn");
        let at = utf16::to_utf16(&input.text_rope(), input.selection.cursor());
        let cursor = input.bounds_for_range(at..at, field, window, cx);
        (cursor.expect("the text is laid out"), field)
    })
}

#[gpui::test]
fn a_line_longer_than_its_field_scrolls_to_its_cursor(cx: &mut TestAppContext) {
    let (input, cx) = input_window(cx);
    let long = "long line ".repeat(100);
    input.update(cx, |input, cx| input.set_text(long, cx));
    let (cursor, field) = cursor_in_field(&input, cx);
    assert!(field.left() < cursor.left() && cursor.right() < field.right());

    cx.simulate_click(field.origin + point(px(1.), px(1.)), Modifiers::none());
    cx.simulate_input("!");
    let typed = text(&input, cx).find('!');
    assert!(typed > Some(0), "the click went to the start of the text");

    cx.simulate_keystrokes("home");
    let (cursor, field) = cursor_in_field(&input, cx);
    assert_eq!(cursor.left(), field.left());
}

fn area_window(cx: &mut TestAppContext) -> (Entity<TextInput>, &mut VisualTestContext) {
    crate::test_support::init(cx);
    let (input, cx) = cx.add_window_view(|_, cx| TextInput::area(3..=3, cx));
    input.update_in(cx, |input, window, cx| {
        window.focus(&input.focus_handle(cx), cx)
    });
    (input, cx)
}

#[gpui::test]
fn an_area_keeps_line_breaks_and_moves_between_its_rows(cx: &mut TestAppContext) {
    let (input, cx) = area_window(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("three\r\nup".into()));
    cx.simulate_input("one");
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes(&secondary("v"));
    assert_eq!(text(&input, cx), "one\nthree\nup");

    cx.simulate_keystrokes("up up");
    cx.simulate_input("!");
    assert_eq!(text(&input, cx), "on!e\nthree\nup");
    cx.simulate_keystrokes("shift-down backspace");
    assert_eq!(text(&input, cx), "on!ee\nup");
}

#[gpui::test]
fn up_and_down_keep_their_place_over_a_shorter_row(cx: &mut TestAppContext) {
    let (input, cx) = area_window(cx);
    input.update(cx, |input, cx| input.set_text("above\n\nbelow", cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("up up");
    cx.simulate_input("!");
    assert_eq!(text(&input, cx), "above!\n\nbelow");
}

#[gpui::test]
fn an_area_scrolls_to_its_cursor(cx: &mut TestAppContext) {
    let (input, cx) = area_window(cx);
    input.update(cx, |input, cx| input.set_text("a\nb\nc\nd\ne", cx));
    cx.run_until_parked();
    let scrolled = |cx: &mut VisualTestContext| {
        input.read_with(cx, |input, _| {
            let area = input.area.as_ref().expect("an area");
            -area.scroll.handle().offset().y
        })
    };
    assert!(scrolled(cx) > Pixels::ZERO);
    cx.simulate_keystrokes("up up up up");
    assert_eq!(scrolled(cx), Pixels::ZERO);
}

#[gpui::test]
fn an_area_is_as_tall_as_its_text_within_its_rows(cx: &mut TestAppContext) {
    crate::test_support::init(cx);
    // A text style of its own, which the text is measured outside of.
    struct Small(Entity<TextInput>);
    impl Render for Small {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(100.))
                .text_size(px(10.))
                .line_height(px(12.))
                .child(self.0.clone())
        }
    }
    let (small, cx) = cx.add_window_view(|_, cx| Small(cx.new(|cx| TextInput::area(2..=4, cx))));
    let input = small.read_with(cx, |small, _| small.0.clone());
    let mut height = |text: &str| {
        input.update(cx, |input, cx| input.set_text(text.to_owned(), cx));
        cx.run_until_parked();
        input.read_with(cx, |input, _| {
            let area = input.area.as_ref().expect("an area");
            area.scroll.handle().bounds().size.height
        })
    };
    assert_eq!(height("a"), px(24.));
    assert_eq!(height("a\nb\nc"), px(36.));
    assert_eq!(height("a\nb\nc\nd\ne"), px(48.));
}
