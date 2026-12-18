use gpui::TestAppContext;
use model::fixtures::{TARKKA, TARKKA_ROOT};

use crate::driver::{App, Key};

/// The tarkka sample's linked worktree on `feat/palette-scopes`.
const PALETTE_SCOPES: &str = "~/Projects/tarkka-wt/palette-scopes";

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
    assert!(window.shows("branch:master"));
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
fn switch_branch_opens_the_palette_on_branches(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::SwitchBranch);
    assert!(window.shows("palette"));
    assert!(window.shows("keyword:branch:"));
}

#[gpui::test]
fn picking_a_linked_worktree_shows_it_with_its_branch(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.type_text("palette-scopes");
    window.press(Key::Confirm);
    assert!(window.shows("branch:feat/palette-scopes"));
}

#[gpui::test]
fn another_worktree_keeps_the_panel_and_another_project_opens_on_files(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.click("rail:Changes");
    window.press(Key::OpenPalette);
    window.type_text("palette-scopes");
    window.press(Key::Confirm);
    assert!(window.shows("branch:feat/palette-scopes"));
    assert!(window.shows("rail-selected:Changes"));

    window.press(Key::OpenPalette);
    window.type_text("harbor");
    window.press(Key::Confirm);
    assert!(window.shows("project:harbor"));
    assert!(window.shows("rail-selected:Files"));
}

#[gpui::test]
fn a_branch_is_created_in_the_linked_worktree_shown(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.press(Key::OpenPalette);
    window.type_text("palette-scopes");
    window.press(Key::Confirm);
    window.press(Key::SwitchBranch);
    window.type_text("feat/brand-new");
    window.press(Key::CreateBranch);
    assert_eq!(
        app.branch(PALETTE_SCOPES).as_deref(),
        Some("feat/brand-new")
    );
    assert_eq!(
        app.branch(TARKKA_ROOT).as_deref(),
        Some("feat/command-palette"),
        "the main worktree changed branch"
    );
}

#[gpui::test]
fn ctrl_n_adds_a_worktree_for_a_new_branch_and_shows_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.press(Key::OpenPalette);
    window.type_text("worktree:fix/new-thing");
    window.press(Key::CreateBranch);
    assert!(!window.shows("palette"));
    assert_eq!(
        app.branch("~/Projects/tarkka-worktrees/fix-new-thing")
            .as_deref(),
        Some("fix/new-thing")
    );
    assert!(window.shows("branch:fix/new-thing"));
    assert_eq!(
        app.branch(TARKKA_ROOT).as_deref(),
        Some("feat/command-palette"),
        "the main worktree changed branch"
    );
}

#[gpui::test]
fn picking_a_remote_branch_adds_a_worktree_with_a_local_branch_of_its_name(
    cx: &mut TestAppContext,
) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.press(Key::OpenPalette);
    window.type_text("worktree:devtools");
    window.press(Key::Confirm);
    assert_eq!(
        app.branch("~/Projects/tarkka-worktrees/morgan-devtools-panel")
            .as_deref(),
        Some("morgan/devtools-panel")
    );
    assert!(window.shows("branch:morgan/devtools-panel"));
}
