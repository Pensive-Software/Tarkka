use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::{App, Window};

/// Where the palette clones from. The sample Git clones any URL as an empty repository.
const CLONE_URL: &str = "https://github.com/pensive/tarkka-copy";

/// Clones [`CLONE_URL`] into ~/Projects from the palette.
fn clone(window: &mut Window) {
    window.pick_in_palette(CLONE_URL);
}

/// Makes a new repository named lantern-docs in ~/Projects from the palette.
fn create(window: &mut Window) {
    window.pick_in_palette("new:lantern-docs");
}

#[gpui::test]
fn a_clone_opens_in_the_window_that_started_it_and_says_so(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    app.before_git_answers(|| {
        clone(&mut window);
        assert!(window.shows("activity:Cloning tarkka-copy"));
    });
    assert!(window.shows("project:tarkka-copy"));
    assert!(window.shows("activity:Cloned tarkka-copy"));
}

#[gpui::test]
fn a_clone_leaves_a_window_that_moved_on_where_it_is(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    app.before_git_answers(|| {
        clone(&mut window);
        window.pick_in_palette("project:harbor");
    });
    assert!(window.shows("project:harbor"));
    assert!(window.shows("activity:Cloned tarkka-copy"));
    window.pick_in_palette("project:tarkka-copy");
    assert!(window.shows("project:tarkka-copy"));
}

#[gpui::test]
fn every_window_shows_a_clone_running_and_how_it_went(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    let mut other = app.open_landing();
    app.before_git_answers(|| {
        clone(&mut window);
        assert!(other.shows("activity:Cloning tarkka-copy"));
    });
    assert!(other.shows("activity:Cloned tarkka-copy"));
    // Only the window that asked opens it.
    assert!(!other.shows("project:tarkka-copy"));
}

#[gpui::test]
fn a_second_clone_while_one_runs_says_so(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    app.before_git_answers(|| {
        clone(&mut window);
        clone(&mut window);
        assert!(window.shows("notice-tooltip:Already cloning tarkka-copy"));
    });
}

#[gpui::test]
fn a_new_repository_opens_trusted_or_says_why_git_refused(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    let mut other = app.open_landing();
    create(&mut window);
    assert!(window.shows("project:lantern-docs"));
    assert!(!window.shows("restricted"));

    // The same folder again has a repository in it.
    let refused = "notice-tooltip:Couldn't create ~/Projects/lantern-docs";
    assert!(!window.shows(refused));
    create(&mut window);
    assert!(window.shows(refused));
    // Only the window that asked says so.
    assert!(!other.shows(refused));
}

#[gpui::test]
fn a_refused_create_toasts_while_another_window_is_the_active_one(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    create(&mut window);
    let mut other = app.open_landing();
    other.activate();
    create(&mut window);
    assert!(window.shows("toast:Couldn't create ~/Projects/lantern-docs"));
}
