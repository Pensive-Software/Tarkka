use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{Context, Modifiers, TestAppContext, VisualTestContext, point, px};

use super::*;

const TEXT: &str = "lighthouse-keeper-weather-station";

/// A clickable box of `width` with [`TEXT`] in it.
struct Boxed {
    width: Pixels,
    clicks: Rc<Cell<usize>>,
}

impl Render for Boxed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        let text = FadeText::new(TEXT, |colors| colors.surface_app).whole_in_tooltip("text");
        div()
            .id("box")
            .w(self.width)
            .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
            .child(text)
    }
}

fn boxed(width: Pixels, cx: &mut TestAppContext) -> (Rc<Cell<usize>>, VisualTestContext) {
    cx.update(theme::init);
    let clicks = Rc::new(Cell::new(0));
    let view = Boxed {
        width,
        clicks: clicks.clone(),
    };
    let (_, window) = cx.add_window_view(|_, _| view);
    (clicks, window)
}

/// Whether resting the pointer on the text brings up all of it.
fn shows_whole(cx: &mut VisualTestContext) -> bool {
    cx.simulate_mouse_move(point(px(10.), px(5.)), None, Modifiers::none());
    cx.advance_clock(Duration::from_secs(1));
    cx.run_until_parked_with_frame();
    cx.debug_bounds("tooltip:lighthouse-keeper-weather-station")
        .is_some()
}

#[gpui::test]
fn only_text_that_doesnt_fit_has_a_tooltip(cx: &mut TestAppContext) {
    let (_, ref mut narrow) = boxed(px(60.), cx);
    assert!(shows_whole(narrow));
    let (_, ref mut wide) = boxed(px(2000.), cx);
    assert!(!shows_whole(wide));
}

#[gpui::test]
fn a_click_on_text_with_a_tooltip_reaches_what_its_in(cx: &mut TestAppContext) {
    let (clicks, ref mut cx) = boxed(px(60.), cx);
    cx.simulate_click(point(px(10.), px(5.)), Modifiers::none());
    assert_eq!(clicks.get(), 1);
}
