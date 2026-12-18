use gpui::TestAppContext;
use model::fixtures::{HARBOR, HARBOR_ROOT, TARKKA, TARKKA_ROOT};

use crate::driver::Window;

/// The branch checked out in the tarkka sample's main worktree, as Git has it.
fn tarkka_branch(window: &Window) -> Option<String> {
    let repository = window.repository(TARKKA_ROOT);
    let main = &repository.worktrees[0];
    main.branch.as_ref().map(|branch| branch.to_string())
}

#[gpui::test]
fn the_palettes_gear_opens_settings(cx: &mut TestAppContext) {
    let mut window = Window::open(TARKKA, cx);
    window.press("secondary-k");
    assert!(window.shows("palette"));
    assert!(!window.shows("settings-page"));
    window.click("palette-settings");
    assert!(window.shows("settings-page"));
    assert!(!window.shows("palette"));
}

#[gpui::test]
fn picking_a_branch_checks_it_out(cx: &mut TestAppContext) {
    let mut window = Window::open(TARKKA, cx);
    assert_eq!(
        tarkka_branch(&window).as_deref(),
        Some("feat/command-palette")
    );
    window.press("secondary-b");
    window.type_text("master");
    window.press("enter");
    assert!(!window.shows("palette"));
    assert_eq!(tarkka_branch(&window).as_deref(), Some("master"));
}

#[gpui::test]
fn ctrl_n_creates_a_branch_named_after_the_query(cx: &mut TestAppContext) {
    let mut window = Window::open(TARKKA, cx);
    window.press("secondary-b");
    window.type_text("feat/brand-new");
    window.press("secondary-n");
    assert!(!window.shows("palette"));
    assert_eq!(tarkka_branch(&window).as_deref(), Some("feat/brand-new"));
}

#[gpui::test]
fn abort_merge_in_the_palette_ends_the_merge(cx: &mut TestAppContext) {
    let mut window = Window::open(HARBOR, cx);
    let merging = |window: &Window| {
        let changes = window.changes(HARBOR_ROOT);
        (changes.merging().is_some(), changes.conflicted_count())
    };
    assert_eq!(merging(&window), (true, 2));
    window.press("secondary-k");
    window.type_text("abort merge");
    window.press("enter");
    assert!(!window.shows("palette"));
    assert_eq!(merging(&window), (false, 0));
}
