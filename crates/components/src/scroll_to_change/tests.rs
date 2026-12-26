use std::{cell::RefCell, rc::Rc};

use gpui::{Context, Modifiers, ScrollDelta, TestAppContext, point, px, size};

use super::*;

/// A scrollable page with one control in its top-left corner, like a settings card.
struct Page {
    steps: Rc<RefCell<Vec<isize>>>,
    page_scrolls: Rc<RefCell<usize>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let steps = self.steps.clone();
        let page_scrolls = self.page_scrolls.clone();
        div()
            .id("page")
            .size_full()
            .on_scroll(move |_, _, _| *page_scrolls.borrow_mut() += 1)
            .child(
                ScrollToChange::new("control", div().w(px(100.)).h(px(28.)))
                    .on_step(move |step, _, _| steps.borrow_mut().push(step)),
            )
    }
}

fn wheel(cx: &mut gpui::VisualTestContext, lines: f32) {
    cx.simulate_event(ScrollEvent {
        position: point(px(20.), px(10.)),
        delta: ScrollDelta::Lines(point(0., lines)),
        ..Default::default()
    });
}

#[gpui::test]
fn the_wheel_scrolls_the_page_until_the_pointer_has_rested(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let steps = Rc::new(RefCell::new(Vec::new()));
    let page_scrolls = Rc::new(RefCell::new(0));
    let (_, ref mut cx) = cx.add_window_view(|_, _| Page {
        steps: steps.clone(),
        page_scrolls: page_scrolls.clone(),
    });
    cx.simulate_resize(size(px(400.), px(200.)));
    cx.simulate_mouse_move(point(px(20.), px(10.)), None, Modifiers::none());
    wheel(cx, -1.);
    assert!(steps.borrow().is_empty());
    assert_eq!(*page_scrolls.borrow(), 1);

    cx.advance_clock(DWELL);
    cx.run_until_parked_with_frame();
    wheel(cx, -1.);
    wheel(cx, 1.);
    assert_eq!(*steps.borrow(), [1, -1]);
    assert_eq!(
        *page_scrolls.borrow(),
        1,
        "an armed control keeps the wheel"
    );

    cx.simulate_mouse_move(point(px(300.), px(150.)), None, Modifiers::none());
    wheel(cx, -1.);
    assert_eq!(steps.borrow().len(), 2, "leaving hands the wheel back");
}
