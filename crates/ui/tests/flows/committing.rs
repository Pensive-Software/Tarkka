use gpui::{TestAppContext, point};
use model::{
    Commit,
    fixtures::{TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window, px};

fn changes_panel(project: model::ProjectId, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    let window = app.open_changes(project);
    (app, window)
}

/// Types `message` in the empty commit box, in place of anything there.
fn write_message(window: &mut Window, message: &str) {
    window.click("input:Commit message");
    window.press(Key::SelectAll);
    window.type_text(message);
}

fn newest(app: &App, worktree: &str) -> Commit {
    app.changes(worktree).commits[0].clone()
}

/// Picks `action` in the menu of the newest commit, `commit`.
fn on_newest(window: &mut Window, commit: &Commit, action: &str) {
    window.pick_in_menu(&format!("commit:{}", commit.title), action);
}

fn push(window: &mut Window) {
    window.click("Push");
}

#[gpui::test]
fn ctrl_enter_commits_whats_staged_and_clears_the_message(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let staged = app.changes(TARKKA_ROOT).staged_count();
    assert!(staged > 0, "the sample stages some files");
    write_message(&mut window, "Commit from the view");
    window.press(Key::Commit);

    let commit = newest(&app, TARKKA_ROOT);
    assert_eq!(commit.title, "Commit from the view");
    assert_eq!(commit.files.len(), staged);
    assert!(window.shows("commit-message:"));
    assert!(window.shows("button:Committed"));
}

#[gpui::test]
fn enter_starts_a_description_under_the_title(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    write_message(&mut window, "A title");
    window.press(Key::Confirm);
    window.press(Key::Confirm);
    window.type_text("Its description");
    window.press(Key::Commit);

    let commit = newest(&app, TARKKA_ROOT);
    assert_eq!(commit.title, "A title");
    assert_eq!(commit.description.as_deref(), Some("Its description"));
}

#[gpui::test]
fn ctrl_enter_with_another_panel_shown_says_what_it_needs_in_the_changes_panel(
    cx: &mut TestAppContext,
) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let before = app.changes(TARKKA_ROOT).commits.len();
    window.click("rail:Files");
    window.press(Key::Commit);
    assert_eq!(app.changes(TARKKA_ROOT).commits.len(), before);
    assert!(window.shows("notice-tooltip:Write a commit message first"));
}

#[gpui::test]
fn ctrl_enter_without_a_message_commits_nothing(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let before = app.changes(TARKKA_ROOT).commits.len();
    write_message(&mut window, "  ");
    window.press(Key::Commit);
    assert_eq!(app.changes(TARKKA_ROOT).commits.len(), before);
    assert!(window.shows("notice-tooltip:Write a commit message first"));
}

#[gpui::test]
fn amending_edits_the_newest_commits_message_and_undo_puts_it_back(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let old = newest(&app, TARKKA_ROOT);
    assert!(old.description.is_some(), "the sample has no description");
    on_newest(&mut window, &old, "Amend commit…");
    assert!(window.shows(&format!("commit-message:{}", old.message())));
    assert!(window.shows("amending"));

    // The cursor starts at the end of the title.
    window.type_text("!");
    window.press(Key::Commit);
    let amended = newest(&app, TARKKA_ROOT);
    assert_ne!(amended.sha, old.sha);
    assert_eq!(amended.title, format!("{}!", old.title));
    assert_eq!(amended.description, old.description);
    assert!(window.shows("commit-message:"));
    assert!(!window.shows("amending"));

    window.click("undo-amend");
    assert_eq!(newest(&app, TARKKA_ROOT).sha, old.sha);
    assert!(!window.shows("undo-amend"));
}

#[gpui::test]
fn stopping_an_amend_leaves_the_commit_and_empties_the_box(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let old = newest(&app, TARKKA_ROOT);
    on_newest(&mut window, &old, "Amend commit…");
    window.click("icon-button:Stop amending");
    assert!(!window.shows("amending"));
    assert!(window.shows("commit-message:"));
    window.press(Key::Commit);
    assert_eq!(
        newest(&app, TARKKA_ROOT).sha,
        old.sha,
        "it amended after all"
    );
}

#[gpui::test]
fn an_undone_commit_is_made_again_as_it_was_by_committing(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let old = newest(&app, TARKKA_ROOT);
    on_newest(&mut window, &old, "Undo commit");
    assert_ne!(newest(&app, TARKKA_ROOT).sha, old.sha);
    assert!(window.shows(&format!("commit-message:{}", old.message())));

    window.press(Key::Commit);
    let again = newest(&app, TARKKA_ROOT);
    assert_eq!(again.title, old.title);
    assert_eq!(again.description, old.description);
    for file in old.files.iter() {
        let path = &file.path;
        assert!(
            again.files.iter().any(|it| &it.path == path),
            "{}",
            path.display()
        );
    }
}

#[gpui::test]
fn a_pushed_commit_is_only_changed_after_the_warning(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    push(&mut window);
    let pushed = newest(&app, TARKKA_ROOT);
    assert!(pushed.pushed);

    on_newest(&mut window, &pushed, "Amend commit…");
    write_message(&mut window, "Amended after the push");
    window.press(Key::Commit);
    assert!(window.shows("button:Amend anyway"));
    assert_eq!(newest(&app, TARKKA_ROOT).sha, pushed.sha);

    window.press(Key::Dismiss);
    assert!(!window.shows("confirm-warning"));
    assert_eq!(newest(&app, TARKKA_ROOT).sha, pushed.sha);
    assert!(window.shows("amending"), "cancelling stopped the amend");

    window.press(Key::Commit);
    window.click("confirm-warning");
    assert_eq!(newest(&app, TARKKA_ROOT).title, "Amended after the push");
    assert!(!window.shows("confirm-warning"));
}

#[gpui::test]
fn amending_a_pushed_commit_with_another_panel_shown_warns_in_the_changes_panel(
    cx: &mut TestAppContext,
) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    push(&mut window);
    let pushed = newest(&app, TARKKA_ROOT);
    on_newest(&mut window, &pushed, "Amend commit…");
    write_message(&mut window, "Amended after the push");
    window.click("rail:Files");
    window.press(Key::Commit);
    assert!(window.shows("button:Amend anyway"));
    assert_eq!(newest(&app, TARKKA_ROOT).sha, pushed.sha);

    window.click("confirm-warning");
    assert_eq!(newest(&app, TARKKA_ROOT).title, "Amended after the push");
}

#[gpui::test]
fn undoing_a_pushed_commit_warns_first(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    push(&mut window);
    let pushed = newest(&app, TARKKA_ROOT);
    on_newest(&mut window, &pushed, "Undo commit");
    assert!(window.shows("button:Undo anyway"));
    assert_eq!(newest(&app, TARKKA_ROOT).sha, pushed.sha);

    window.click("confirm-warning");
    assert_ne!(newest(&app, TARKKA_ROOT).sha, pushed.sha);
}

#[gpui::test]
fn undoing_a_pushed_commit_from_the_palette_warns_with_another_panel_shown(
    cx: &mut TestAppContext,
) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    push(&mut window);
    let pushed = newest(&app, TARKKA_ROOT);
    window.click("rail:Files");
    window.pick_in_palette("undo last commit");
    assert!(window.shows("button:Undo anyway"));
    assert_eq!(newest(&app, TARKKA_ROOT).sha, pushed.sha);

    window.click("confirm-warning");
    assert_ne!(newest(&app, TARKKA_ROOT).sha, pushed.sha);
}

#[gpui::test]
fn the_commit_button_stays_inside_the_narrowest_panel(cx: &mut TestAppContext) {
    let (app, mut window) = changes_panel(TARKKA, cx);
    let edge = window.bounds("panel-edge").center();
    window.drag("panel-edge", point(px(0.), edge.y));
    on_newest(&mut window, &newest(&app, TARKKA_ROOT), "Amend commit…");
    let staged = app.changes(TARKKA_ROOT).staged_count();
    let button = window.bounds(&format!("button:Amend with {staged} files"));
    assert!(button.left() >= window.bounds("settings").right());
    assert!(button.right() <= window.bounds("panel-edge").right());
}
