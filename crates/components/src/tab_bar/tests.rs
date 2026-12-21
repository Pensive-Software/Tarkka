use std::{cell::RefCell, rc::Rc};

use gpui::{
    Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext,
    VisualTestContext, point, px,
};

use super::*;

#[derive(Debug, PartialEq)]
enum Event {
    Select(usize),
    Close(usize),
    Keep(usize),
    Menu(usize),
    /// The bar a tab was picked up from, and its index there.
    Lift(&'static str, usize),
    /// The bar a tab was dropped on, and where it landed.
    Drop(&'static str, usize),
}

struct Bar {
    events: Rc<RefCell<Vec<Event>>>,
    shift_closes: bool,
    held: Option<usize>,
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = |event: fn(usize) -> Event| {
            let events = self.events.clone();
            move |index, _: &mut Window, _: &mut App| events.borrow_mut().push(event(index))
        };
        let events = self.events.clone();
        let dropped = |bar: &'static str| {
            let events = self.events.clone();
            move |at, _: &mut Window, _: &mut App| events.borrow_mut().push(Event::Drop(bar, at))
        };
        let lifted = {
            let (events, this) = (self.events.clone(), cx.entity().downgrade());
            move |index, _: &mut Window, cx: &mut App| {
                events.borrow_mut().push(Event::Lift("bar", index));
                this.update(cx, |bar, cx| {
                    bar.held = Some(index);
                    cx.notify();
                })
                .ok();
            }
        };
        div()
            .w(px(800.))
            .child(TabBar::new("other", [Tab::new("three")]).on_drop(dropped("other")))
            .child(
                TabBar::new("bar", [Tab::new("one"), Tab::new("two")])
                    .selected(Some(0))
                    .shift_closes(self.shift_closes)
                    .on_select(log(Event::Select))
                    .on_close(log(Event::Close))
                    .on_keep(log(Event::Keep))
                    .on_menu(move |(index, _), _, _| events.borrow_mut().push(Event::Menu(index)))
                    .held(self.held)
                    .on_lift(lifted)
                    .on_drop(dropped("bar")),
            )
    }
}

/// The events a bar of two tabs reported, the bar's window, and the middle of its second tab.
fn bar(
    cx: &mut TestAppContext,
    shift_closes: bool,
) -> (
    Rc<RefCell<Vec<Event>>>,
    &mut VisualTestContext,
    Point<Pixels>,
) {
    cx.update(theme::init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = cx.add_window_view(|_, _| Bar {
        events: events.clone(),
        shift_closes,
        held: None,
    });
    let second = cx
        .debug_bounds("tab:two")
        .expect("the tab is drawn")
        .center();
    (events, cx, second)
}

#[gpui::test]
fn a_click_selects_and_a_double_click_keeps(cx: &mut TestAppContext) {
    let (events, cx, second) = bar(cx, true);
    cx.simulate_click(second, Modifiers::none());
    cx.simulate_event(MouseDownEvent {
        position: second,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position: second,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    assert_eq!(*events.borrow(), [Event::Select(1), Event::Keep(1)]);
}

#[gpui::test]
fn the_x_closes_without_selecting(cx: &mut TestAppContext) {
    let (events, cx, _) = bar(cx, true);
    let close = cx.debug_bounds("close-tab:one").expect("the x is drawn");
    cx.simulate_click(close.center(), Modifiers::none());
    assert_eq!(*events.borrow(), [Event::Close(0)]);
}

#[gpui::test]
fn middle_and_shift_clicks_close(cx: &mut TestAppContext) {
    let (events, cx, second) = bar(cx, true);
    cx.simulate_mouse_down(second, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(second, MouseButton::Middle, Modifiers::none());
    cx.simulate_click(second, Modifiers::shift());
    assert_eq!(*events.borrow(), [Event::Close(1), Event::Close(1)]);
}

#[gpui::test]
fn shift_click_selects_when_turned_off(cx: &mut TestAppContext) {
    let (events, cx, second) = bar(cx, false);
    cx.simulate_click(second, Modifiers::shift());
    assert_eq!(*events.borrow(), [Event::Select(1)]);
}

/// Presses the tab at `from`, drags it through `to`, and lets go there.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        from + point(px(5.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
}

#[gpui::test]
fn a_tab_drags_past_the_middle_of_the_next(cx: &mut TestAppContext) {
    let (events, cx, second) = bar(cx, true);
    let first = cx
        .debug_bounds("tab:one")
        .expect("the tab is drawn")
        .center();
    let past = cx
        .debug_bounds("tab:two")
        .expect("the tab is drawn")
        .right();
    drag(cx, first, point(past - px(4.), second.y));
    assert_eq!(
        *events.borrow(),
        [Event::Lift("bar", 0), Event::Drop("bar", 1)]
    );
}

#[gpui::test]
fn a_tab_dropped_where_it_was_lands_there(cx: &mut TestAppContext) {
    let (events, cx, _) = bar(cx, true);
    let first = cx
        .debug_bounds("tab:one")
        .expect("the tab is drawn")
        .center();
    drag(cx, first, first + point(px(4.), px(0.)));
    assert_eq!(
        *events.borrow(),
        [Event::Lift("bar", 0), Event::Drop("bar", 0)]
    );
}

#[gpui::test]
fn a_tab_drags_into_another_bar(cx: &mut TestAppContext) {
    let (events, cx, second) = bar(cx, true);
    let other = cx.debug_bounds("tab-bar-other").expect("the bar is drawn");
    drag(cx, second, point(other.right() - px(40.), other.center().y));
    assert_eq!(
        *events.borrow(),
        [Event::Lift("bar", 1), Event::Drop("other", 1)]
    );
}

/// A bar of many tabs in a row too narrow to show them all.
struct Crowded;

impl Render for Crowded {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<Tab> = (0..12).map(|index| Tab::new(format!("{index}"))).collect();
        div()
            .w(px(240.))
            .child(TabBar::new("crowded", tabs).on_drop(|_, _, _| {}))
    }
}

#[gpui::test]
fn a_tab_held_in_the_rows_fade_scrolls_it_by_the_executors_clock(cx: &mut TestAppContext) {
    // So the rooms a drag makes open at once, and only the scroll moves the tabs.
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
    });
    let (_, cx) = cx.add_window_view(|_, _| Crowded);
    let first = cx.debug_bounds("tab:0").expect("the tab is drawn");
    let row = cx
        .debug_bounds("tab-bar-crowded")
        .expect("the bar is drawn");
    let fade = point(row.right() - px(4.), first.center().y);
    cx.simulate_mouse_down(first.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        first.center() + point(px(5.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(fade, MouseButton::Left, Modifiers::none());
    let left = |cx: &mut VisualTestContext| cx.debug_bounds("tab:0").expect("drawn").left();
    let before = left(cx);
    // One frame a tenth of a second on, which a frame-counted scroll would take as one step.
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let rem = cx.update(|window, _| window.rem_size());
    let expected = SCROLL_SPEED.to_pixels(rem) * 0.1;
    let scrolled = before - left(cx);
    assert!(
        (scrolled - expected).abs() < px(1.),
        "scrolled {scrolled:?}, expected {expected:?}"
    );
}

#[gpui::test]
fn a_right_click_opens_the_menu(cx: &mut TestAppContext) {
    let (events, cx, second) = bar(cx, true);
    cx.simulate_mouse_down(second, MouseButton::Right, Modifiers::none());
    assert_eq!(*events.borrow(), [Event::Menu(1)]);
}
