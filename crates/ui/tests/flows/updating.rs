//! Updating Tarkka from the title bar: what the button says, and what it does with unsaved edits.

use std::{sync::Arc, time::Duration};

use gpui::TestAppContext;
use model::fixtures::{FakeUpdates, HARBOR, TARKKA, TARKKA_ROOT};

use crate::{
    driver::{App, Key, Window},
    reading::comment_saying,
};

const ROW: &str = "crates/components/src/palette/row.rs";
/// Longer than the pointer has to rest on the button, or be off it.
const REST: Duration = Duration::from_millis(400);

/// A window on the sample project whose Tarkka has an update, and its server.
fn with_update(cx: &mut TestAppContext) -> (App, Window, Arc<FakeUpdates>) {
    let updates = Arc::new(FakeUpdates::default());
    let mut app = App::new(cx).with_updates(updates.clone());
    app.user_settings("editor.save = \"manual\"");
    let window = app.open_changes(TARKKA);
    (app, window, updates)
}

fn type_in(window: &mut Window) {
    window.open_in_editor("row.rs");
    window.click("content");
    window.type_text("// typed");
}

fn saved(app: &App) -> bool {
    app.file(TARKKA_ROOT, ROW).contains("// typed")
}

#[gpui::test]
fn the_button_only_shows_while_theres_an_update(cx: &mut TestAppContext) {
    let newest = Arc::new(FakeUpdates::with(Vec::new()));
    let mut app = App::new(cx).with_updates(newest);
    assert!(!app.open_changes(TARKKA).shows("update:Update"));
    let (mut app, mut window, _) = with_update(cx);
    assert!(window.shows("update:Update"));
    assert!(app.open_landing().shows("update:Update"));
}

#[gpui::test]
fn resting_on_the_button_shows_the_changelog_until_the_pointer_leaves_both(
    cx: &mut TestAppContext,
) {
    let (_app, mut window, _) = with_update(cx);
    window.hover("update:Update");
    assert!(!window.shows("update-card"));
    window.wait(REST);
    assert!(window.shows("update-card"));
    window.hover("update-card");
    window.wait(REST);
    assert!(window.shows("update-card"));
    window.hover("project");
    window.wait(REST);
    assert!(!window.shows("update-card"));
}

#[gpui::test]
fn a_click_downloads_it_and_restarts_every_window(cx: &mut TestAppContext) {
    let (mut app, mut window, updates) = with_update(cx);
    let other = app.open_changes(HARBOR);
    window.click("update:Update");
    assert_eq!(updates.installs().as_deref(), Some(FakeUpdates::VERSION));
    assert!(!window.is_open());
    assert!(!other.is_open());
}

#[gpui::test]
fn it_asks_about_unsaved_edits_even_with_another_window_open(cx: &mut TestAppContext) {
    let (mut app, mut window, updates) = with_update(cx);
    type_in(&mut window);
    let other = app.open_changes(HARBOR);
    window.click("update:Update");
    window.press(Key::Dismiss);
    assert!(window.is_open());
    assert_eq!(updates.installs(), None);

    window.click("update:Restart to update");
    window.click("button:Save");
    assert!(saved(&app));
    assert!(!window.is_open() && !other.is_open());
    assert_eq!(updates.installs().as_deref(), Some(FakeUpdates::VERSION));
}

#[gpui::test]
fn dont_save_updates_and_leaves_the_file_alone(cx: &mut TestAppContext) {
    let (app, mut window, updates) = with_update(cx);
    type_in(&mut window);
    window.click("update:Update");
    window.click("button:Don't save");
    assert!(!window.is_open());
    assert!(!saved(&app));
    assert!(updates.installs().is_some());
}

#[gpui::test]
fn it_asks_about_comments_that_werent_sent_after_unsaved_edits(cx: &mut TestAppContext) {
    let (_app, mut window, updates) = with_update(cx);
    comment_saying("Why this one?", &mut window);
    type_in(&mut window);
    window.click("update:Update");
    window.click("button:Don't save");
    window.click("button:Copy as prompt");
    assert!(window.clipboard().unwrap().contains("Why this one?"));
    assert_eq!(updates.installs(), None);
    window.click("button:Update");
    assert!(!window.is_open());
    assert_eq!(updates.installs().as_deref(), Some(FakeUpdates::VERSION));
}

#[gpui::test]
fn dont_copy_updates_without_the_comments(cx: &mut TestAppContext) {
    let (_app, mut window, updates) = with_update(cx);
    comment_saying("Why this one?", &mut window);
    window.click("update:Update");
    window.click("button:Don't copy");
    assert!(!window.is_open());
    assert_eq!(window.clipboard(), None);
    assert_eq!(updates.installs().as_deref(), Some(FakeUpdates::VERSION));
}

#[gpui::test]
fn closing_the_window_after_putting_the_restart_off_only_closes_it(cx: &mut TestAppContext) {
    let (_app, mut window, updates) = with_update(cx);
    type_in(&mut window);
    window.click("update:Update");
    window.press(Key::Dismiss);
    window.close();
    window.click("button:Don't save");
    assert!(!window.is_open());
    assert_eq!(updates.installs(), None);
}

#[gpui::test]
fn it_asks_before_closing_another_tarkka(cx: &mut TestAppContext) {
    let (_app, mut window, updates) = with_update(cx);
    updates.open_another(true);
    window.click("update:Update");
    assert!(window.shows("button:Update anyway"));
    window.press(Key::Dismiss);
    assert_eq!(updates.installs(), None);

    // Once the other is closed, nothing is left to ask.
    updates.open_another(false);
    window.click("update:Restart to update");
    assert!(!window.is_open());
    assert_eq!(updates.installs().as_deref(), Some(FakeUpdates::VERSION));
}

#[gpui::test]
fn another_tarkka_opened_while_it_asks_about_edits_is_asked_about_too(cx: &mut TestAppContext) {
    let (app, mut window, updates) = with_update(cx);
    type_in(&mut window);
    window.click("update:Update");
    updates.open_another(true);
    window.click("button:Save");
    assert!(saved(&app));
    assert_eq!(updates.installs(), None);
    window.click("button:Update anyway");
    assert!(!window.is_open());
    assert_eq!(updates.installs().as_deref(), Some(FakeUpdates::VERSION));
}

#[gpui::test]
fn a_click_opens_the_download_page_when_tarkka_cant_install_it(cx: &mut TestAppContext) {
    let updates = Arc::new(FakeUpdates::default());
    updates.only_from("https://example.com/download");
    let mut app = App::new(cx).with_updates(updates.clone());
    let mut window = app.open_changes(TARKKA);
    window.click("update:Update");
    let opened = cx.opened_url();
    assert_eq!(opened.as_deref(), Some("https://example.com/download"));
    assert!(window.is_open() && window.shows("update:Update"));
    assert_eq!(updates.installs(), None);
}

#[gpui::test]
fn a_failure_shows_on_the_button_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (_app, mut window, updates) = with_update(cx);
    updates.go_offline(true);
    window.click("update:Update");
    assert!(window.is_open());
    assert!(window.shows("badge:1:0"));
    assert!(!window.shows("toast:Couldn't download Tarkka 0.2.1"));

    updates.go_offline(false);
    window.click("update:Update");
    assert!(!window.is_open());
}
