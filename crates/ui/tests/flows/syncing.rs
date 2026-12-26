use std::time::Duration;

use gpui::TestAppContext;
use model::fixtures::{FakeGit, RefusedWrite, TARKKA, TARKKA_ROOT};

use crate::driver::{App, Key, Window};

/// The tarkka sample, where Git refuses `write`, in a window not yet looked at.
fn refusing_in_the_background(write: RefusedWrite, cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.refuse_writes(Some(write));
    let mut app = App::on_git(git, cx);
    let mut window = app.open(TARKKA);
    window.click("rail:Changes");
    (app, window)
}

/// The tarkka sample's Changes panel, in the window the user is looking at, where Git refuses
/// `write`.
fn refusing(write: RefusedWrite, cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.refuse_writes(Some(write));
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(TARKKA);
    (app, window)
}

/// One error is held for the badge.
const ONE_ERROR: &str = "badge:1:0";

fn commits(count: usize) -> String {
    match count {
        1 => "1 commit".to_owned(),
        count => format!("{count} commits"),
    }
}

/// Switching worktree drops the view that started the push, and the one that comes back on
/// the worktree shows it running, then done.
#[gpui::test]
fn a_push_outlives_the_view_that_started_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let ahead = app.changes(TARKKA_ROOT).ahead_of_upstream();
    app.before_git_answers(|| {
        window.click("Push");
        window.pick_in_palette("worktree:fuzzy-ranking");
        window.pick_in_palette("worktree:feat/command-palette");
        assert!(window.shows(&format!("busy:{ahead}")));
    });
    assert_eq!(app.changes(TARKKA_ROOT).ahead_of_upstream(), 0);
    assert!(!window.shows(&format!("busy:{ahead}")));
    assert!(window.shows("button:Pushed"));
}

/// Behind and ahead of its upstream, with uncommitted files a rebase won't start over.
#[gpui::test]
fn a_diverged_branch_pulls_by_the_way_picked_from_the_menu(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let before = app.changes(TARKKA_ROOT);
    let upstream = before.upstream.clone().expect("the sample has an upstream");
    let ahead = before.ahead_of_upstream();
    assert!(upstream.behind > 0 && ahead > 0);

    window.click("Pull");
    let remote = upstream.remote;
    let rebase = format!("Rebase {} onto {remote}", commits(ahead));
    assert!(window.shows(&format!("menu-unavailable:{rebase}")));
    window.click(&format!(
        "menu-item:Merge {} from {remote} in",
        commits(upstream.behind)
    ));
    assert_eq!(app.changes(TARKKA_ROOT).upstream.unwrap().behind, 0);
    assert!(window.shows("button:Pulled"));
}

#[gpui::test]
fn a_second_click_on_pull_or_escape_closes_its_menu(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let before = app.changes(TARKKA_ROOT);
    let ahead = commits(before.ahead_of_upstream());
    let remote = before.upstream.expect("the sample has an upstream").remote;
    let rebase = format!("menu-unavailable:Rebase {ahead} onto {remote}");

    window.click("Pull");
    assert!(window.shows(&rebase));
    window.click("Pull");
    assert!(!window.shows(&rebase));

    window.click("Pull");
    assert!(window.shows(&rebase));
    window.press(Key::Dismiss);
    assert!(!window.shows(&rebase));
}

#[gpui::test]
fn a_push_refused_while_its_button_shows_doesnt_toast(cx: &mut TestAppContext) {
    let (_, mut window) = refusing(RefusedWrite::Push, cx);
    window.click("Push");
    assert!(window.shows("notice-tooltip:Couldn't push"));
    assert!(!window.shows("toast"));
    assert!(window.shows(ONE_ERROR));
}

#[gpui::test]
fn a_push_refused_in_a_window_never_looked_at_toasts(cx: &mut TestAppContext) {
    let (_, mut window) = refusing_in_the_background(RefusedWrite::Push, cx);
    window.click("Push");
    assert!(window.shows("notice-tooltip:Couldn't push"));
    assert!(window.shows("toast:Couldn't push"));
    assert!(window.shows(ONE_ERROR));
}

#[gpui::test]
fn a_push_refused_after_the_user_moved_to_another_app_toasts(cx: &mut TestAppContext) {
    let (mut app, mut window) = refusing(RefusedWrite::Push, cx);
    app.before_git_answers(|| {
        window.click("Push");
        window.deactivate();
    });
    assert!(window.shows("toast:Couldn't push"));
    assert!(window.shows(ONE_ERROR));
}

#[gpui::test]
fn a_push_refused_after_the_window_moved_on_toasts(cx: &mut TestAppContext) {
    let (mut app, mut window) = refusing(RefusedWrite::Push, cx);
    app.before_git_answers(|| {
        window.click("Push");
        window.pick_in_palette("project:harbor");
    });
    assert!(window.shows("toast:Couldn't push"));
}

#[gpui::test]
fn a_push_refused_behind_settings_toasts(cx: &mut TestAppContext) {
    let (mut app, mut window) = refusing(RefusedWrite::Push, cx);
    app.before_git_answers(|| {
        window.click("Push");
        window.press(Key::OpenSettings);
    });
    assert!(window.shows("toast:Couldn't push"));
}

#[gpui::test]
fn a_push_refused_from_the_palette_with_the_files_panel_open_toasts(cx: &mut TestAppContext) {
    let (_, mut window) = refusing(RefusedWrite::Push, cx);
    window.click("rail:Files");
    window.pick_in_palette("Push");
    assert!(window.shows("toast:Couldn't push"));
    assert!(window.shows(ONE_ERROR));
}

#[gpui::test]
fn a_refused_push_and_a_fetch_just_after_both_show(cx: &mut TestAppContext) {
    let (_, mut window) = refusing(RefusedWrite::Push, cx);
    window.click("Push");
    window.wait(Duration::from_millis(200));
    window.click("icon-button:Fetch");
    assert!(window.shows("notice-tooltip:Couldn't push"));
    assert!(window.shows("outcome:Fetch:Success"));
    assert!(!window.shows("toast"));
    assert!(window.shows(ONE_ERROR));
}

#[gpui::test]
fn a_refused_stash_with_its_button_scrolled_away_toasts(cx: &mut TestAppContext) {
    let (_, mut window) = refusing(RefusedWrite::Stash, cx);
    // Short enough that the timeline scrolls.
    window.resize(1000., 300.);
    assert!(window.shows("Stash"));
    window.scroll("ring:stage-all", 100.);
    assert!(
        !window.shows("Stash"),
        "the Stash button didn't scroll away"
    );

    window.pick_in_palette("Stash changes");
    assert!(window.shows("toast:Couldn't stash"));
    assert!(window.shows(ONE_ERROR));
}
