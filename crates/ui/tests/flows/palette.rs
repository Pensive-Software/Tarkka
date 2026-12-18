use gpui::TestAppContext;
use model::fixtures::{HARBOR, HARBOR_ROOT, TARKKA, TARKKA_ROOT};

use crate::driver::{App, Key};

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
fn picking_a_branch_checks_it_out(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    assert_eq!(
        app.branch(TARKKA_ROOT).as_deref(),
        Some("feat/command-palette")
    );
    window.press(Key::SwitchBranch);
    window.type_text("master");
    window.press(Key::Confirm);
    assert!(!window.shows("palette"));
    assert_eq!(app.branch(TARKKA_ROOT).as_deref(), Some("master"));
}

#[gpui::test]
fn ctrl_n_creates_a_branch_named_after_the_query(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.press(Key::SwitchBranch);
    window.type_text("feat/brand-new");
    window.press(Key::CreateBranch);
    assert!(!window.shows("palette"));
    assert_eq!(app.branch(TARKKA_ROOT).as_deref(), Some("feat/brand-new"));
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
