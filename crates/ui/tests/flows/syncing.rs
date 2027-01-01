use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    Version,
    fixtures::{
        DOTFILES, DOTFILES_ROOT, FakeGit, Incoming, RefusedWrite, TARKKA, TARKKA_ROOT, WORK_SETUP,
    },
};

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

/// Long enough that a toast says it's still running.
const SLOW: Duration = Duration::from_millis(350);

/// The tarkka sample in the window the user is looking at, with the Files panel open, and what a
/// push from there says under its title.
fn on_files(git: FakeGit, cx: &mut TestAppContext) -> (App, Window, String) {
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(TARKKA);
    window.click("rail:Files");
    let changes = app.changes(TARKKA_ROOT);
    let ahead = commits(changes.ahead_of_upstream());
    let remote = changes.upstream.expect("the sample has an upstream").remote;
    (app, window, format!("toast-note:{ahead} to {remote}"))
}

#[gpui::test]
fn a_slow_push_from_the_palette_toasts_until_it_says_how_it_went(cx: &mut TestAppContext) {
    for (refused, went) in [
        (None, "toast:Pushed"),
        (Some(RefusedWrite::Push), "toast:Couldn't push"),
    ] {
        let git = FakeGit::default();
        git.refuse_writes(refused);
        let (mut app, mut window, pushes) = on_files(git, cx);
        app.while_git_is_slow(|| {
            window.pick_in_palette("Push");
            assert!(!window.shows("toast"), "it may still be quick");
            window.wait(SLOW);
            assert!(window.shows("toast:Pushing") && window.shows(&pushes));
            window.wait(Duration::from_secs(10));
            assert!(window.shows("toast:Pushing") && !window.shows("toast-close"));
        });
        assert!(window.shows(went) && !window.shows("toast:Pushing"));
        window.wait(Duration::from_secs(4));
        assert!(!window.shows("toast"));
    }
}

#[gpui::test]
fn a_quick_push_from_the_palette_only_says_that_it_pushed(cx: &mut TestAppContext) {
    let (_app, mut window, pushed) = on_files(FakeGit::default(), cx);
    window.pick_in_palette("Push");
    assert!(window.shows("toast:Pushed") && window.shows(&pushed));
    window.wait(SLOW);
    assert!(!window.shows("toast:Pushing"));
}

#[gpui::test]
fn a_slow_push_whose_button_shows_doesnt_toast(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    app.while_git_is_slow(|| {
        window.pick_in_palette("Push");
        window.wait(SLOW);
        assert!(!window.shows("toast"));
    });
    assert!(window.shows("button:Pushed") && !window.shows("toast"));
}

#[gpui::test]
fn the_button_takes_over_a_slow_push_while_its_panel_shows(cx: &mut TestAppContext) {
    for (closes, went) in [(false, "button:Pushed"), (true, "toast:Pushed")] {
        let (mut app, mut window, _) = on_files(FakeGit::default(), cx);
        app.while_git_is_slow(|| {
            window.pick_in_palette("Push");
            window.wait(SLOW);
            assert!(window.shows("toast:Pushing"));
            window.click("rail:Changes");
            assert!(!window.shows("toast"), "the button shows it too");
            if closes {
                window.click("rail:Files");
            }
        });
        assert!(window.shows(went));
        assert_eq!(window.shows("toast"), closes);
    }
}

#[gpui::test]
fn the_button_takes_over_a_slow_push_once_its_window_is_looked_at(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    app.while_git_is_slow(|| {
        window.click("Push");
        window.deactivate();
        window.wait(SLOW);
        assert!(window.shows("toast:Pushing"));
        window.activate();
        assert!(!window.shows("toast"));
    });
    assert!(window.shows("button:Pushed") && !window.shows("toast"));
}

/// Nothing was left to send, so the button didn't show until the push started.
#[gpui::test]
fn a_push_or_pull_with_nothing_to_do_shows_on_its_button(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let upstream = app.changes(TARKKA_ROOT).upstream.unwrap();
    let (behind, remote) = (commits(upstream.behind), upstream.remote);
    window.click("Pull");
    window.click(&format!("menu-item:Merge {behind} from {remote} in"));
    window.click("Push");
    window.wait(Duration::from_secs(10));
    for (work, went) in [
        ("Push", "button:Nothing to push"),
        ("Pull", "button:Nothing to pull"),
    ] {
        assert!(!window.shows(work), "{work} is still offered");
        app.while_git_is_slow(|| {
            window.pick_in_palette(work);
            window.wait(SLOW);
            assert!(window.shows("busy:0") && !window.shows("toast"));
        });
        assert!(window.shows(went) && !window.shows("toast"));
    }
    assert!(!window.shows("button:Nothing to push"), "both don't fit");
}

/// The push waits for the commit and sends it too.
#[gpui::test]
fn a_push_just_after_a_commit_doesnt_miscount(cx: &mut TestAppContext) {
    let (mut app, mut window, miscounted) = on_files(FakeGit::default(), cx);
    window.click("rail:Changes");
    window.click("input:Commit message");
    window.type_text("One more");
    app.while_git_is_slow(|| {
        window.press(Key::Commit);
        window.click("rail:Files");
        window.pick_in_palette("Push");
        window.wait(SLOW);
        assert!(window.shows("toast:Pushing") && !window.shows(&miscounted));
    });
    assert!(window.shows("toast:Pushed") && !window.shows(&miscounted));
    let changes = app.changes(TARKKA_ROOT);
    assert_eq!(changes.commits[0].title, "One more");
    assert_eq!(changes.ahead_of_upstream(), 0);
}

#[gpui::test]
fn merging_a_branch_toasts(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    let new = Incoming::clean("notes.md", Version::Missing, Version::Text("new\n".into()));
    git.start_behind(Path::new(DOTFILES_ROOT), WORK_SETUP, vec![new]);
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    window.pick_in_palette("merge into");
    window.type_text(WORK_SETUP);
    window.press(Key::Confirm);
    assert!(window.shows("toast:Merged work-setup"));
    assert!(window.shows("toast-note:Into main"));
    assert_eq!(app.file(DOTFILES_ROOT, "notes.md"), "new\n");
}

#[gpui::test]
fn merging_a_branch_thats_already_in_says_so(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.pick_in_palette("merge into");
    window.type_text("master");
    window.press(Key::Confirm);
    assert!(window.shows("toast:Nothing to merge"));
    assert!(window.shows("toast-note:feat/command-palette already has master"));
}
