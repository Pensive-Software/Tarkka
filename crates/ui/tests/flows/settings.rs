use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key, Window};

#[gpui::test]
fn the_gear_opens_settings_and_escape_goes_back(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.click("settings");
    assert!(window.shows("settings-page"));
    window.press(Key::Dismiss);
    assert!(!window.shows("settings-page"));
    assert!(window.focus_is_in(Area::Project));

    // The palette over Settings gives focus back to Settings, not the hidden project.
    window.press(Key::OpenSettings);
    window.press(Key::OpenPalette);
    window.press(Key::Dismiss);
    assert!(window.shows("settings-page"));
    assert!(window.focus_is_in(Area::Settings));
}

#[gpui::test]
fn escape_closes_a_settings_menu_in_the_palette_before_the_palette(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.activate();
    window.press(Key::OpenPalette);
    window.type_text("theme");
    window.click("select:theme");
    assert!(window.focus_is_in(Area::Menu));

    window.press(Key::Dismiss);
    assert!(!window.focus_is_in(Area::Menu));
    assert!(
        window.shows("palette"),
        "Escape closed the palette with the menu"
    );
    assert!(window.focus_is_in(Area::Palette));
    window.press(Key::Dismiss);
    assert!(!window.shows("palette"));
}

#[gpui::test]
fn escape_closes_a_settings_menu_before_settings(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.activate();
    window.press(Key::OpenSettings);
    window.click("select:theme");
    assert!(window.focus_is_in(Area::Menu));

    window.press(Key::Dismiss);
    assert!(!window.focus_is_in(Area::Menu));
    assert!(
        window.shows("settings-page"),
        "Escape closed Settings with the menu"
    );
    window.press(Key::Dismiss);
    assert!(!window.shows("settings-page"));
}

#[gpui::test]
fn settings_open_on_everywhere_and_the_window_keeps_its_projects_theme(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.project_settings(TARKKA, "theme = \"tarkka-paper\"\n");
    let mut window = app.open(TARKKA);
    window.press(Key::OpenSettings);
    assert!(window.shows("selected:Everywhere"));
    assert_eq!(window.theme(), "Tarkka Paper");
}

#[gpui::test]
fn the_palettes_gear_opens_the_palettes_settings(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.click("palette-settings");
    assert!(!window.shows("palette"));
    assert!(window.shows("rail-selected:Command palette"));
    assert!(window.shows("selected:Tabs"));
}

#[gpui::test]
fn ctrl_enter_on_a_palette_setting_shows_it_in_settings(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    // Second on the second page of Files, so landing on the page alone won't pass.
    show_setting(&mut window, "Open with");
    assert!(window.shows("rail-selected:Files"));
    assert!(window.shows("selected:Open with"));
}

#[gpui::test]
fn ctrl_enter_shows_a_setting_where_the_project_sets_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.project_settings(TARKKA, "density = \"dense\"\n");
    let mut window = app.open(TARKKA);
    show_setting(&mut window, "Density");
    assert!(window.shows("selected:tarkka"));
    assert!(window.shows("selected:Density"));
}

#[gpui::test]
fn ctrl_enter_shows_a_setting_only_a_project_has(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    show_setting(&mut window, "Base branch");
    assert!(window.shows("selected:tarkka"));
    assert!(window.shows("selected:Base branch"));
}

fn show_setting(window: &mut Window, name: &str) {
    window.press(Key::OpenPalette);
    window.type_text(&format!("setting:{name}"));
    window.press(Key::ConfirmSecondary);
}

#[gpui::test]
fn the_gear_isnt_hovered_after_escape_with_the_pointer_elsewhere(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.hover("settings");
    assert!(window.shows("rail-tooltip:Settings"));
    window.click("settings");
    window.hover("settings-page");
    window.press(Key::Dismiss);
    assert!(!window.shows("rail-tooltip:Settings"));
}
