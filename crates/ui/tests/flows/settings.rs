use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Area, Key};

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
fn the_gear_in_settings_goes_back_to_the_project(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenSettings);
    window.click("settings");
    assert!(!window.shows("settings-page"));
    assert!(window.shows("project:tarkka"));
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
