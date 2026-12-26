use gpui::{
    Context, Modifiers, MouseButton, ScrollDelta, TestAppContext, VisualTestContext, div, point,
};

use super::*;
use crate::{
    WHEEL_GLIDE, declare_scroll_settings,
    test_support::{px, run_frames},
};

/// A page of 2000 pixels that scrolls and counts its clicks, with a box 202 wide at its top around
/// 800 pixels of content.
struct Page {
    clicks: Rc<Cell<usize>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = div()
            .debug_selector(|| "content".into())
            .w(px(800.))
            .h(px(100.));
        let clicks = self.clicks.clone();
        div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
            .child(
                div()
                    .h(px(2000.))
                    .child(div().w(px(202.)).child(ScrollBox::new("box", content))),
            )
    }
}

fn page(cx: &mut TestAppContext) -> VisualTestContext {
    page_and_clicks(cx).0
}

fn page_and_clicks(cx: &mut TestAppContext) -> (VisualTestContext, Rc<Cell<usize>>) {
    let clicks = Rc::<Cell<_>>::default();
    let page = Page {
        clicks: clicks.clone(),
    };
    cx.update(|cx| {
        theme::init(cx);
        declare_scroll_settings(cx);
    });
    let (_, mut window) = cx.add_window_view(|_, _| page);
    let cx = &mut window;
    cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::none());
    run_frames(cx, WHEEL_GLIDE * 2);
    (window, clicks)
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
    let cx = &mut page(cx);
    let down = ScrollDelta::Pixels(point(px(0.), px(-40.)));
    wheel(down, Modifiers::shift(), cx);
    assert_eq!(moved(cx), (px(-40.), px(0.)));
    wheel(down, Modifiers::none(), cx);
    assert_eq!(moved(cx), (px(-40.), px(-40.)));
}

#[gpui::test]
fn a_trackpad_moves_it_sideways_up_to_its_end(cx: &mut TestAppContext) {
    let cx = &mut page(cx);
    let left = |by: f32| ScrollDelta::Pixels(point(px(-by), px(0.)));
    wheel(left(30.), Modifiers::none(), cx);
    assert_eq!(moved(cx), (px(-30.), px(0.)));
    wheel(left(5000.), Modifiers::none(), cx);
    assert_eq!(moved(cx), (px(-600.), px(0.)));
}

#[gpui::test]
fn dragging_the_bar_moves_the_content_with_it(cx: &mut TestAppContext) {
    let (ref mut cx, clicks) = page_and_clicks(cx);
    // The bar is a quarter of its 194 pixel track, which the content's last 600 pixels are along.
    let along = |x: f32| point(px(x), px(97.));
    let drag = |x, cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(along(x), MouseButton::Left, Modifiers::none());
        run_frames(cx, WHEEL_GLIDE * 2);
        moved(cx).0
    };
    cx.simulate_mouse_down(along(20.), MouseButton::Left, Modifiers::none());
    assert_eq!(drag(30., cx), px(0.), "it's held where it was grabbed");
    assert_eq!(drag(1000., cx), px(-600.));
    assert!(drag(100., cx) > px(-600.), "it comes back");
    cx.simulate_mouse_up(along(100.), MouseButton::Left, Modifiers::none());
    let left = moved(cx).0;
    cx.simulate_mouse_move(along(20.), None, Modifiers::none());
    run_frames(cx, WHEEL_GLIDE * 2);
    assert_eq!(moved(cx).0, left, "it was let go");
    cx.simulate_click(along(20.), Modifiers::none());
    assert_eq!(clicks.get(), 0, "the bar keeps its clicks from the page");
}
