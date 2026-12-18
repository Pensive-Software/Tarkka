use gpui::TestAppContext;
use model::fixtures::{FakeGit, RefusedWrite, TARKKA};

use crate::driver::{App, Key, Window};

/// The tarkka sample's Changes panel, in the window the user is looking at, where Git refuses
/// to push.
fn refusing(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.refuse_writes(Some(RefusedWrite::Push));
    let mut app = App::on_git(git, cx);
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("rail:Changes");
    (app, window)
}

#[gpui::test]
fn a_push_refused_while_its_button_shows_doesnt_toast(cx: &mut TestAppContext) {
    let (_, mut window) = refusing(cx);
    window.click("Push");
    assert!(window.shows("notice-tooltip:Couldn't push"));
    assert!(!window.shows("toast"));
}

#[gpui::test]
fn a_push_refused_after_the_window_moved_on_toasts(cx: &mut TestAppContext) {
    let (mut app, mut window) = refusing(cx);
    app.before_git_answers(|| {
        window.click("Push");
        window.pick_in_palette("project:harbor");
    });
    assert!(window.shows("toast:Couldn't push"));
}

#[gpui::test]
fn a_push_refused_behind_settings_toasts(cx: &mut TestAppContext) {
    let (mut app, mut window) = refusing(cx);
    app.before_git_answers(|| {
        window.click("Push");
        window.press(Key::OpenSettings);
    });
    assert!(window.shows("toast:Couldn't push"));
}
