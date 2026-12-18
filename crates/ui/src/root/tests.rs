use gpui::{TestAppContext, VisualTestContext};
use model::fixtures::HARBOR;

use super::*;
use crate::test_support::tarkka_window;

fn palette_open(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |tarkka, _| tarkka.palette_open())
}

fn input_focused(view: &Entity<Tarkka>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| view.read(cx).palette.focus_handle(cx).is_focused(window))
}

#[gpui::test]
fn a_window_reads_the_project_it_switches_to_before_drawing_it(cx: &mut TestAppContext) {
    let (view, cx) = tarkka_window(cx);
    cx.update(|_, cx| {
        settings::Settings::load_project(HARBOR.0, "palette.open_on = \"commands\"\n", cx);
    });
    let tab = view.update_in(cx, |tarkka, window, cx| {
        tarkka.show_project(HARBOR, window, cx);
        tarkka.open_palette(None, window, cx);
        tarkka.palette.read(cx).tab()
    });
    assert_eq!(tab, Tab::Commands);
}

#[gpui::test]
fn escape_closes_the_palette_wherever_focus_is(cx: &mut TestAppContext) {
    let (view, cx) = tarkka_window(cx);
    cx.dispatch_action(OpenPalette);
    view.update_in(cx, |tarkka, window, cx| {
        window.focus(&tarkka.focus_handle, cx)
    });
    assert!(!input_focused(&view, cx));

    cx.simulate_keystrokes("escape");
    assert!(!palette_open(&view, cx));
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn leaving_a_mock_puts_back_the_settings_it_changed(cx: &mut TestAppContext) {
    use settings::Settings;

    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    let source =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<Settings>().source().into());
    let before: String = source(cx);
    cx.dispatch_action(ViewMocks);
    for mock in crate::mocks() {
        let id = mock.id();
        view.update_in(cx, |tarkka, window, cx| {
            tarkka.open_mock(mock, false, window, cx)
        });
        cx.run_until_parked();
        cx.dispatch_action(ViewMocks);
        assert_eq!(source(cx), before, "{id} left its settings behind");
    }
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn opening_settings_over_a_component_mock_leaves_the_mocks(cx: &mut TestAppContext) {
    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    cx.dispatch_action(ViewMocks);
    let tooltips = components::mocks()
        .into_iter()
        .find(|mock| mock.id() == "tooltip/gallery")
        .unwrap();
    view.update_in(cx, |tarkka, window, cx| {
        tarkka.open_mock(tooltips, true, window, cx)
    });
    cx.run_until_parked();

    cx.dispatch_action(OpenSettings);
    view.read_with(cx, |tarkka, _| {
        assert!(tarkka.mocks.is_none());
        assert!(tarkka.settings.is_some());
    });
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn the_mock_browser_closes_the_palette(cx: &mut TestAppContext) {
    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    cx.dispatch_action(OpenPalette);
    cx.dispatch_action(ViewMocks);
    assert!(!palette_open(&view, cx));
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn a_demo_starts_on_the_mock_it_names(cx: &mut TestAppContext) {
    use gpui::size;

    use crate::test_support::px;

    cx.update(|cx| {
        theme::init(cx);
        crate::init(cx);
    });
    let projects = cx.new(|cx| model::fixtures::projects(cx));
    // GPUI's test windows can't maximize, so the demo opens windowed.
    let size = Some(size(px(960.), px(640.)));
    let opened = cx
        .update(|cx| crate::open_demo_window(projects.clone(), Some("project/unsaved"), size, cx));
    assert_eq!(opened, Ok(()));
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows()[0]);
    let shown = window
        .update(cx, |root, _, cx| {
            let tarkka = root.downcast::<Tarkka>().unwrap();
            tarkka.read(cx).mocks.as_ref().and_then(MockMode::shown_id)
        })
        .unwrap();
    assert_eq!(shown.as_deref(), Some("project/unsaved"));

    let missing = cx.update(|cx| crate::open_demo_window(projects, Some("project/nope"), size, cx));
    assert!(missing.unwrap_err().contains("`project/nope`"));
}

#[cfg(feature = "mocks")]
#[gpui::test]
fn the_mock_browser_opens_a_mock_and_puts_the_app_back(cx: &mut TestAppContext) {
    use crate::mock_browser::ViewMocks;

    let (view, cx) = tarkka_window(cx);
    let mocks = |cx: &mut VisualTestContext| {
        view.read_with(cx, |tarkka, _| {
            tarkka.mocks.as_ref().map(|mode| mode.shown.is_some())
        })
    };
    let row_height = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.density().row_height);
    let calm = row_height(cx);

    cx.dispatch_action(ViewMocks);
    assert_eq!(mocks(cx), Some(false));

    let browser = view.read_with(cx, |tarkka, _| tarkka.mock_browser().unwrap());
    // A Dense mock changes the density for the whole app.
    browser.update(cx, |browser, cx| {
        browser.set_filter("project/some_staged_dense", cx)
    });
    cx.simulate_keystrokes("enter");
    assert_eq!(mocks(cx), Some(true));
    assert_ne!(row_height(cx), calm);

    cx.dispatch_action(ViewMocks);
    assert_eq!(mocks(cx), Some(false));
    assert_eq!(row_height(cx), calm);

    cx.simulate_keystrokes("escape");
    assert_eq!(mocks(cx), None);
    let project_focused = cx.update(|window, cx| {
        let project = view.read(cx).project_view().unwrap();
        project.focus_handle(cx).is_focused(window)
    });
    assert!(project_focused);
}
