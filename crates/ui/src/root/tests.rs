use gpui::{TestAppContext, VisualTestContext};
use model::fixtures::{self, HARBOR, TARKKA};

use super::*;
use crate::{
    notices::TOAST_SECONDS,
    test_support::{allow_whole_window, init},
};

fn palette_open(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |tarkka, _| tarkka.palette_open())
}

fn input_focused(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| view.read(cx).palette.focus_handle(cx).is_focused(window))
}

#[gpui::test]
#[expect(
    clippy::disallowed_methods,
    reason = "a flow draws after switching project"
)]
fn a_window_reads_the_project_it_switches_to_before_drawing_it(cx: &mut TestAppContext) {
    allow_whole_window();
    init(cx);
    let projects = cx.new(|cx| fixtures::projects(cx));
    let (view, cx) =
        cx.add_window_view(|window, cx| Tarkka::new(projects, Some(TARKKA), window, cx));
    cx.update(|_, cx| {
        settings::Settings::load_project(HARBOR, "notices.toast_seconds = 10\n", cx);
    });
    let seconds = view.update_in(cx, |tarkka, window, cx| {
        tarkka.show_project(HARBOR, window, cx);
        TOAST_SECONDS.get(window, cx)
    });
    assert_eq!(seconds, 10);
}

#[gpui::test]
#[expect(
    clippy::disallowed_methods,
    reason = "no input moves focus out of an open palette and leaves it open"
)]
fn escape_closes_the_palette_wherever_focus_is(cx: &mut TestAppContext) {
    allow_whole_window();
    init(cx);
    let projects = cx.new(|cx| fixtures::projects(cx));
    let (view, cx) =
        cx.add_window_view(|window, cx| Tarkka::new(projects, Some(TARKKA), window, cx));
    cx.dispatch_action(OpenPalette);
    view.update_in(cx, |tarkka, window, cx| {
        window.focus(&tarkka.focus_handle, cx)
    });
    assert!(!input_focused(&view, cx));

    cx.simulate_keystrokes("escape");
    assert!(!palette_open(&view, cx));
}
