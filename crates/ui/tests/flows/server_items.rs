//! What a plugin's server says in the title bar: reading it, acting on it, and whose window it's in.

use gpui::TestAppContext;
use model::{
    ItemAction, ItemIcon, ItemTone, ServerItem,
    fixtures::{FAKE_JAVA_SERVERS, HARBOR, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window};

const ITEM: &str = "server-item:Build failed";
const ROW: &str = "server-item-row:Build failed";
const RETRY: &str = "button:Retry build";

/// A window on the sample project, where a Java server says the build failed.
fn with_failed_build(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx).with_language_servers();
    let window = app.open_changes(TARKKA);
    let failed = ServerItem {
        id: "build".into(),
        label: "Build failed".into(),
        icon: Some(ItemIcon::Build),
        tone: ItemTone::Warning,
        description: Some("Maven said:\n```\nno such parent\n```".into()),
        actions: vec![ItemAction {
            id: "retry".into(),
            label: "Retry build".into(),
        }],
    };
    app.show_server_items(TARKKA_ROOT, FAKE_JAVA_SERVERS[1], vec![failed]);
    (app, window)
}

#[gpui::test]
fn a_servers_item_shows_only_in_its_projects_window(cx: &mut TestAppContext) {
    let (mut app, mut window) = with_failed_build(cx);
    assert!(window.shows(ITEM));
    assert!(!app.open_changes(HARBOR).shows("server-items"));
    app.show_server_items(TARKKA_ROOT, FAKE_JAVA_SERVERS[1], Vec::new());
    assert!(!window.shows("server-items"));
}

#[gpui::test]
fn items_never_cover_tarkkas_own_controls(cx: &mut TestAppContext) {
    let (_app, mut window) = with_failed_build(cx);
    window.press(Key::SwitchBranch);
    window.type_text("feat/a-branch-with-quite-a-long-name-to-it");
    window.press(Key::CreateBranch);
    let mut shown = Vec::new();
    for width in (500..=1500).step_by(20) {
        window.resize(width as f32, 800.);
        let shows = window.shows("server-items");
        shown.push(shows);
        if shows {
            let items = window.bounds("server-items");
            let (before, after) = (window.bounds("worktrees"), window.bounds("run"));
            assert!(
                before.right() <= items.left(),
                "over the worktrees at {width}"
            );
            assert!(items.right() <= after.left(), "over Run at {width}");
        }
    }
    // Once there's room, they stay.
    assert!(!shown[0] && shown[shown.len() - 1]);
    assert!(shown.is_sorted());
}

#[gpui::test]
fn a_click_on_an_item_opens_what_it_says_until_escape(cx: &mut TestAppContext) {
    let (_app, mut window) = with_failed_build(cx);
    assert!(!window.shows(ROW));
    window.click(ITEM);
    assert!(window.shows(ROW) && window.shows(RETRY));
    window.press(Key::Dismiss);
    assert!(!window.shows(ROW));
    assert!(window.shows(ITEM));
}

#[gpui::test]
fn an_action_reaches_the_server_and_closes_the_card(cx: &mut TestAppContext) {
    let (_app, mut window) = with_failed_build(cx);
    window.click(ITEM);
    window.click(RETRY);
    // The sample server takes its items off once one is acted on.
    assert!(!window.shows(ROW) && !window.shows("server-items"));
}
