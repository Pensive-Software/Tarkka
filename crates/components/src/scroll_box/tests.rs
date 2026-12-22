use gpui::{
    Context, Modifiers, MouseButton, ScrollDelta, TestAppContext, VisualTestContext, div, point,
};

use super::*;
use crate::{
    WHEEL_GLIDE, declare_scroll_settings,
    test_support::{px, run_frames},
};

/// A page of 2000 pixels that scrolls, with a box 202 wide at its top around 800 pixels of content.
struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = div()
            .debug_selector(|| "content".into())
            .w(px(800.))
            .h(px(100.));
        div().id("page").size_full().overflow_y_scroll().child(
            div()
                .h(px(2000.))
                .child(div().w(px(202.)).child(ScrollBox::new("box", content))),
        )
    }
}

fn page(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        theme::init(cx);
        declare_scroll_settings(cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Page);
    cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::none());
    run_frames(cx, WHEEL_GLIDE * 2);
    cx
}

/// How far the content is from where it was before anything scrolled.
fn moved(cx: &mut VisualTestContext) -> (Pixels, Pixels) {
    let origin = cx.debug_bounds("content").unwrap().origin;
    (origin.x - px(1.), origin.y - px(1.))
}

fn wheel(delta: ScrollDelta, modifiers: Modifiers, cx: &mut VisualTestContext) {
    cx.simulate_event(ScrollEvent {
        position: point(px(50.), px(50.)),
        delta,
        modifiers,
        ..Default::default()
    });
    run_frames(cx, WHEEL_GLIDE * 2);
}

#[gpui::test]
fn shift_turns_the_wheel_sideways_and_without_it_the_page_scrolls(cx: &mut TestAppContext) {
    let cx = page(cx);
    let down = ScrollDelta::Pixels(point(px(0.), px(-40.)));
    wheel(down, Modifiers::shift(), cx);
    assert_eq!(moved(cx), (px(-40.), px(0.)));
    wheel(down, Modifiers::none(), cx);
    assert_eq!(moved(cx), (px(-40.), px(-40.)));
}

#[gpui::test]
fn a_trackpad_moves_it_sideways_up_to_its_end(cx: &mut TestAppContext) {
    let cx = page(cx);
    let left = |by: f32| ScrollDelta::Pixels(point(px(-by), px(0.)));
    wheel(left(30.), Modifiers::none(), cx);
    assert_eq!(moved(cx), (px(-30.), px(0.)));
    wheel(left(5000.), Modifiers::none(), cx);
    assert_eq!(moved(cx), (px(-600.), px(0.)));
}

#[gpui::test]
fn dragging_the_bar_moves_the_content_with_it(cx: &mut TestAppContext) {
    let cx = page(cx);
    // The bar is a quarter of its 194 pixel track, which the content's last 600 pixels are along.
    let along = |x: f32| point(px(x), px(97.));
    cx.simulate_mouse_down(along(20.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(along(20.), MouseButton::Left, Modifiers::none());
    assert_eq!(moved(cx).0, px(0.), "it's held where it was grabbed");
    cx.simulate_mouse_move(along(1000.), MouseButton::Left, Modifiers::none());
    run_frames(cx, WHEEL_GLIDE * 2);
    assert_eq!(moved(cx).0, px(-600.));
    cx.simulate_mouse_up(along(1000.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(along(20.), None, Modifiers::none());
    run_frames(cx, WHEEL_GLIDE * 2);
    assert_eq!(moved(cx).0, px(-600.), "it was let go");
}
