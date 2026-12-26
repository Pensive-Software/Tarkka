use components::{ContextMenu, IconName};
use gpui::{Entity, KeyBinding, Modifiers, ScrollDelta, TestAppContext, VisualTestContext, point};
use theme::dp;

use super::*;

actions!(popover_test, [CancelField]);

/// A field in a scrolling area, and a popover the test opens over them. A click anywhere else lands
/// on nothing that takes the focus.
struct Host {
    /// The view's own focus, on a small spot under the scrolling area.
    focus: FocusHandle,
    /// Like a naming row, it has its own Escape, and it can go away while the popover is open.
    field: Option<FocusHandle>,
    field_cancelled: bool,
    /// Whether the popover is drawn, as a menu is while its panel shows.
    drawn: bool,
    /// A field in the popover itself, which is then a plain box around it.
    inside: Option<FocusHandle>,
    popover: Popover<()>,
}

impl Focusable for Host {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PopoverHost<()> for Host {
    fn popover(&mut self) -> &mut Popover<()> {
        &mut self.popover
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let menu = self
            .popover
            .shown()
            .filter(|_| self.drawn)
            .map(|(_, opened)| match &self.inside {
                Some(inside) => div()
                    .track_focus(&opened.focus.expect("it's open"))
                    .child(div().track_focus(inside).size(dp(20.)))
                    .into_any_element(),
                None => ContextMenu::new([(IconName::File, "New file")])
                    .position(point(dp(300.).to_pixels(rem), dp(20.).to_pixels(rem)))
                    .opened(opened)
                    .on_close(dismiss(cx))
                    .into_any_element(),
            });
        div()
            .size_full()
            .on_action(close_on_escape(cx))
            .child(
                div()
                    .id("scroller")
                    .size(dp(200.))
                    .on_scroll(close_on_scroll(cx))
                    .children(self.field.as_ref().map(|field| {
                        div()
                            .key_context("Field")
                            .track_focus(field)
                            .on_action(cx.listener(|host, _: &CancelField, _, _| {
                                host.field_cancelled = true
                            }))
                            .size(dp(100.))
                    })),
            )
            .child(div().track_focus(&self.focus).size(dp(20.)))
            .children(menu)
    }
}

/// The window is active, so it reports focus changes.
fn opened_over_the_field(cx: &mut TestAppContext) -> (Entity<Host>, VisualTestContext) {
    crate::test_support::init(cx);
    cx.update(|cx| cx.bind_keys([KeyBinding::new("escape", CancelField, Some("Field"))]));
    let (host, mut window) = cx.add_window_view(|_, cx| Host {
        focus: cx.focus_handle(),
        field: Some(cx.focus_handle()),
        field_cancelled: false,
        drawn: true,
        inside: None,
        popover: Popover::default(),
    });
    let cx = &mut window;
    // An inactive window reports no change of focus.
    cx.update(|window, _| window.activate_window());
    host.update_in(cx, |host, window, cx| {
        window.focus(host.field.as_ref().unwrap(), cx);
        host.open_popover((), window, cx);
    });
    cx.run_until_parked_with_frame();
    (host, window)
}

fn focus_inside(host: &Entity<Host>, cx: &mut VisualTestContext) {
    let inside = host.update(cx, |host, cx| {
        cx.notify();
        host.inside.insert(cx.focus_handle()).clone()
    });
    cx.run_until_parked_with_frame();
    cx.update(|window, cx| window.focus(&inside, cx));
    cx.run_until_parked_with_frame();
}

fn is_open(host: &Entity<Host>, cx: &mut VisualTestContext) -> bool {
    host.read_with(cx, |host, _| host.popover.key().is_some())
}

fn field_is_focused(host: &Entity<Host>, cx: &mut VisualTestContext) -> bool {
    host.update_in(cx, |host, window, _| {
        host.field.as_ref().unwrap().is_focused(window)
    })
}

#[gpui::test]
fn escape_closes_it_before_what_it_opened_over(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    cx.simulate_keystrokes("escape");
    let cancelled = host.read_with(cx, |host, _| host.field_cancelled);
    assert!(!cancelled, "Escape reached the field under it");
    assert!(!is_open(&host, cx), "Escape left it open");
    assert!(
        field_is_focused(&host, cx),
        "the field didn't get the focus back"
    );
}

#[gpui::test]
fn a_click_outside_closes_it(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    let position =
        cx.update(|window, _| point(dp(500.), dp(500.)).map(|it| it.to_pixels(window.rem_size())));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    cx.run_until_parked_with_frame();
    assert!(!is_open(&host, cx));
    assert!(field_is_focused(&host, cx));
}

#[gpui::test]
fn losing_the_focus_closes_it_and_leaves_the_focus_where_it_went(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    let elsewhere = host.update_in(cx, |host, window, cx| {
        window.focus(&host.focus, cx);
        host.focus.clone()
    });
    cx.run_until_parked_with_frame();
    assert!(!is_open(&host, cx));
    cx.update(|window, _| assert!(elsewhere.is_focused(window)));
}

#[gpui::test]
fn a_field_in_it_can_take_the_focus(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    focus_inside(&host, cx);
    assert!(is_open(&host, cx), "focusing its own field closed it");
    host.update_in(cx, |host, window, cx| window.focus(&host.focus, cx));
    cx.run_until_parked_with_frame();
    assert!(!is_open(&host, cx), "it stayed open without the focus");
    host.update_in(cx, |host, window, _| assert!(host.focus.is_focused(window)));
}

#[gpui::test]
fn closing_it_from_a_field_in_it_gives_the_focus_back(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    focus_inside(&host, cx);
    host.update_in(cx, |host, window, cx| host.close_popover(window, cx));
    assert!(field_is_focused(&host, cx));
}

#[gpui::test]
fn it_closes_once_it_isnt_drawn(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    host.update(cx, |host, cx| {
        host.drawn = false;
        cx.notify();
    });
    cx.run_until_parked_with_frame();
    assert!(!is_open(&host, cx), "it stayed open unseen");
    assert!(field_is_focused(&host, cx));
}

#[gpui::test]
fn scrolling_what_its_anchored_to_closes_it(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    let position =
        cx.update(|window, _| point(dp(50.), dp(50.)).map(|it| it.to_pixels(window.rem_size())));
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., 1.)),
        ..ScrollEvent::default()
    });
    cx.run_until_parked_with_frame();
    assert!(!is_open(&host, cx));
    assert!(field_is_focused(&host, cx));
}

#[gpui::test]
fn the_focus_goes_to_the_view_when_what_had_it_is_gone(cx: &mut TestAppContext) {
    let (host, ref mut cx) = opened_over_the_field(cx);
    host.update(cx, |host, cx| {
        host.field = None;
        cx.notify();
    });
    cx.run_until_parked_with_frame();
    cx.simulate_keystrokes("escape");
    assert!(!is_open(&host, cx));
    host.update_in(cx, |host, window, _| assert!(host.focus.is_focused(window)));
}
