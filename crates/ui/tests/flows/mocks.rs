use std::time::Duration;

use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key, Window, px};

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
fn the_arrows_move_around_the_grid_and_scroll_it(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.resize(1000., 400.);
    window.press(Key::ViewMocks);
    window.type_text("settings/");
    let mut mocks = ui::mocks().into_iter();
    let last = mocks.rfind(|mock| mock.subject == "settings");
    let last = last.expect("settings has mocks").id();
    let card = format!("mock-card:{last}");
    assert!(window.bounds(&card).bottom() > px(400.));
    for key in [[Key::Down; 10], [Key::Right; 10]].concat() {
        window.press(key);
    }
    window.wait(Duration::from_millis(50));
    assert!(window.bounds(&card).bottom() <= px(400.));
    window.press(Key::Confirm);
    assert!(window.shows(&format!("mock:{last}")));
}

#[gpui::test]
fn stepping_through_open_mocks_goes_on_into_the_next_subject(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    open_mock(&mut window, "toast");
    let (last, next) = ("mock:notices/toasting", "mock:toast/gallery");
    assert!(window.shows(last));
    window.press(Key::NextMock);
    assert!(window.shows(next));
    window.press(Key::PreviousMock);
    assert!(window.shows(last));
    window.press(Key::NextMock);

    // Back in the browser, the mock last open is the one selected.
    window.press(Key::ViewMocks);
    window.press(Key::Confirm);
    assert!(window.shows(next));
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
fn the_landing_screen_opens_the_mock_browser(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_landing();
    window.click("button:Mock browser");
    assert!(window.focus_is_in(Area::MockBrowser));
}

#[gpui::test]
fn a_demo_starts_on_the_mock_it_names(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_demo("project/unsaved").expect("the mock exists");
    assert!(window.shows("mock:project/unsaved"));
    // Alone, so a recording shows only the mock.
    assert!(!window.shows("step-help"));
    window.press(Key::NextMock);
    assert!(window.shows("step-help"));
    let missing = app.open_demo("project/nope").err().expect("no such mock");
    assert!(missing.contains("`project/nope`"));
}
