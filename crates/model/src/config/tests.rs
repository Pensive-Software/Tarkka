use std::{cell::RefCell, rc::Rc};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::fixtures::FakeConfig;

/// The files loaded through `fake`, and a record of the events they sent.
fn load(
    fake: &Arc<FakeConfig>,
    cx: &mut TestAppContext,
) -> (Entity<ConfigFiles>, Rc<RefCell<Vec<String>>>) {
    let files = cx.new(|_| ConfigFiles::new(fake.clone()));
    let events = Rc::new(RefCell::new(Vec::new()));
    cx.update(|cx| {
        let events = events.clone();
        cx.subscribe(&files, move |_, event: &ConfigEvent, _| {
            events.borrow_mut().push(match event {
                ConfigEvent::SettingsRead => "settings read".into(),
                ConfigEvent::ThemesRead => "themes read".into(),
                ConfigEvent::ProjectsRead => "projects read".into(),
                ConfigEvent::TrustedRead => "trusted read".into(),
            })
        })
        .detach();
    });
    files.update(cx, |files, cx| files.load(cx));
    cx.run_until_parked();
    (files, events)
}

#[gpui::test]
fn load_reads_settings_and_themes(cx: &mut TestAppContext) {
    let fake = Arc::new(FakeConfig::new("density = \"dense\"", &[("nord", "")]));
    let (files, events) = load(&fake, cx);
    files.read_with(cx, |files, _| {
        assert_eq!(files.settings, "density = \"dense\"");
        assert_eq!(files.themes.len(), 1);
    });
    // An empty `trusted.toml` is news too: until it's read, nothing is known to be trusted.
    assert_eq!(
        *events.borrow(),
        ["settings read", "themes read", "trusted read"]
    );
}

#[gpui::test]
fn saving_writes_the_settings(cx: &mut TestAppContext) {
    let fake = Arc::new(FakeConfig::new("", &[]));
    let (files, events) = load(&fake, cx);
    events.borrow_mut().clear();
    files.update(cx, |files, cx| {
        files.save_settings("density = \"dense\"".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(fake.settings(), "density = \"dense\"");
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn a_hand_edit_since_the_last_read_wins_over_a_save(cx: &mut TestAppContext) {
    let fake = Arc::new(FakeConfig::new("", &[]));
    let (files, events) = load(&fake, cx);
    fake.edit_settings("theme = \"nord\"");
    files.update(cx, |files, cx| {
        files.save_settings("density = \"dense\"".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(fake.settings(), "theme = \"nord\"");
    files.read_with(cx, |files, _| {
        assert_eq!(files.settings, "theme = \"nord\"")
    });
    assert_eq!(events.borrow().last().unwrap(), "settings read");
}

#[gpui::test]
fn an_added_theme_is_read_back(cx: &mut TestAppContext) {
    let fake = Arc::new(FakeConfig::new("", &[]));
    let (files, events) = load(&fake, cx);
    events.borrow_mut().clear();
    let added = files.update(cx, |files, cx| {
        files.add_theme("nord".into(), "extends = \"tarkka-dark\"\n".into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.foreground_executor().block_test(added).is_ok());
    files.read_with(cx, |files, _| {
        assert_eq!(files.themes[0].name, "nord");
    });
    assert_eq!(*events.borrow(), ["themes read"]);
}

#[gpui::test]
fn changing_a_setting_back_while_it_saves_saves_it_back(cx: &mut TestAppContext) {
    let fake = Arc::new(FakeConfig::new("density = \"calm\"", &[]));
    let (files, _) = load(&fake, cx);
    files.update(cx, |files, cx| {
        files.save_settings("density = \"dense\"".into(), cx)
    });
    while fake.settings() != "density = \"dense\"" {
        cx.executor().tick();
    }
    files.update(cx, |files, cx| {
        files.save_settings("density = \"calm\"".into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(fake.settings(), "density = \"calm\"");
}
