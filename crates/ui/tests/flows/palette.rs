use gpui::TestAppContext;
use model::fixtures::{HARBOR, HARBOR_ROOT, TARKKA};

use crate::driver::{App, Area, Key};

#[gpui::test]
fn the_palettes_gear_opens_settings(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    assert!(window.shows("palette"));
    assert!(!window.shows("settings-page"));
    window.click("palette-settings");
    assert!(window.shows("settings-page"));
    assert!(!window.shows("palette"));
}

#[gpui::test]
fn typing_a_project_and_pressing_enter_opens_it(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.type_text("harbor");
    window.press(Key::Confirm);
    assert!(!window.shows("palette"));
    assert!(window.shows("project:harbor"));
}

#[gpui::test]
fn the_palettes_open_folder_asks_for_a_folder(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.type_text("open folder");
    window.press(Key::Confirm);
    assert!(window.asked_for_a_folder());
    assert!(!window.shows("palette"));
}

#[gpui::test]
fn abort_merge_in_the_palette_ends_the_merge(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(HARBOR);
    let merging = |app: &App| {
        let changes = app.changes(HARBOR_ROOT);
        (changes.merging().is_some(), changes.conflicted_count())
    };
    assert_eq!(merging(&app), (true, 2));
    window.press(Key::OpenPalette);
    window.type_text("abort merge");
    window.press(Key::Confirm);
    assert!(!window.shows("palette"));
    assert_eq!(merging(&app), (false, 0));
}

#[gpui::test]
fn a_click_outside_the_palette_closes_it(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.click_inside("palette", 300., 24.);
    assert!(window.shows("palette"));
    assert!(window.focus_is_in(Area::Palette));

    window.click_at_pixels(20., 300.);
    assert!(!window.shows("palette"));
}
