use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key, Window};

/// Opens the mock whose id is `id` from the mock browser.
fn open_mock(window: &mut Window, id: &str) {
    window.press(Key::ViewMocks);
    window.type_text(id);
    window.press(Key::Confirm);
}

#[gpui::test]
fn the_mock_browser_opens_a_mock_and_puts_the_app_back(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    let calm = window.row_height();
    // A Dense mock changes the density for the whole app.
    let dense = "project/some_staged_dense";
    open_mock(&mut window, dense);
    assert!(window.shows(&format!("mock:{dense}")));
    assert_ne!(window.row_height(), calm);

    window.press(Key::ViewMocks);
    assert!(window.focus_is_in(Area::MockBrowser));
    assert!(!window.shows(&format!("mock:{dense}")));
    assert_eq!(window.row_height(), calm);

    window.press(Key::Dismiss);
    assert!(!window.focus_is_in(Area::MockBrowser));
    assert!(window.focus_is_in(Area::Project));
}

#[gpui::test]
fn opening_settings_over_a_component_mock_leaves_the_mocks(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    open_mock(&mut window, "tooltip/gallery");
    assert!(window.shows("mock:tooltip/gallery"));
    window.press(Key::OpenSettings);
    assert!(window.shows("settings-page"));
    assert!(!window.shows("mock:tooltip/gallery"));
}

#[gpui::test]
fn the_mock_browser_closes_the_palette(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.press(Key::ViewMocks);
    assert!(!window.shows("palette"));
    assert!(window.focus_is_in(Area::MockBrowser));
}

#[gpui::test]
fn a_demo_starts_on_the_mock_it_names(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_demo("project/unsaved").expect("the mock exists");
    assert!(window.shows("mock:project/unsaved"));
    let missing = app.open_demo("project/nope").err().expect("no such mock");
    assert!(missing.contains("`project/nope`"));
}
