//! Who last changed each line, beside the lines in the editor.

use std::{sync::Arc, time::Duration};

use gpui::TestAppContext;
use model::fixtures::{FailingRead, FakeForge, FakeGit, TARKKA};

use crate::driver::{App, Key, Window};

/// The samples' files all have a line of theirs.
fn says_who(window: &mut Window) -> bool {
    window.shows("blame:Noor Hale")
}

#[gpui::test]
fn blame_shows_in_every_file_until_its_turned_off(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    assert!(!says_who(&mut window));
    window.press(Key::ToggleBlame);
    assert!(says_who(&mut window));

    window.open_in_editor("palette.rs");
    assert!(window.shows_file("palette.rs"));
    assert!(says_who(&mut window));
    window.click("icon-button:Blame");
    assert!(!says_who(&mut window));
    window.open_in_editor("root.rs");
    assert!(window.shows_file("root.rs"));
    assert!(!says_who(&mut window));
}

#[gpui::test]
fn blame_that_couldnt_be_read_says_so_on_its_button(cx: &mut TestAppContext) {
    const FAILED: &str = "outcome:Couldn't read blame:Error";
    let git = FakeGit::default();
    git.fail(Some(FailingRead::Blame));
    let mut app = App::on_git(git, cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    window.press(Key::ToggleBlame);
    assert!(window.shows(FAILED));
    assert!(!says_who(&mut window));

    app.outside_tarkka(|git| git.fail(None));
    window.press(Key::ToggleBlame);
    assert!(!window.shows(FAILED));
    window.press(Key::ToggleBlame);
    assert!(says_who(&mut window));
}

#[gpui::test]
fn resting_on_blame_says_which_commit_and_opens_it(cx: &mut TestAppContext) {
    /// The card's button, for the commit Noor wrote.
    const OPEN: &str = "button:7edb2ff";
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    window.press(Key::ToggleBlame);
    window.hover("blame:Noor Hale");
    assert!(!window.shows(OPEN), "before the pointer rests");
    window.wait(Duration::from_secs(1));
    assert!(window.shows(OPEN));

    window.hover(OPEN);
    window.wait(Duration::from_secs(1));
    assert!(window.shows(OPEN), "with the pointer on the card");
    window.hover("tab-shown:root.rs");
    window.wait(Duration::from_secs(1));
    assert!(!window.shows(OPEN), "after the pointer left");

    window.hover("blame:Noor Hale");
    window.wait(Duration::from_secs(1));
    window.click(OPEN);
    assert!(window.shows("tab-shown:Commit"));
}

#[gpui::test]
fn a_page_of_changes_has_the_editors_blame(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    window.press(Key::ToggleBlame);
    window.click("row:palette.rs");
    assert!(window.shows_page_at("palette.rs"));
    assert!(says_who(&mut window));
    window.press(Key::ToggleBlame);
    assert!(!says_who(&mut window));
}

#[gpui::test]
fn blame_in_a_pull_request_opens_its_commit_in_changes(cx: &mut TestAppContext) {
    /// Wrote the pull request's one commit.
    const WRITER: &str = "blame:Sam Doe";
    let forge = Arc::new(FakeForge::default());
    let mut window = App::new(cx).with_forge(forge).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    window.click("pull:913");
    window.press(Key::StepForward);
    window.wait(Duration::from_secs(1));
    window.click("icon-button:Blame");
    window.hover(WRITER);
    window.wait(Duration::from_secs(1));
    window.click("button:0000000");
    assert!(window.shows("tab-shown:Commit"));
    assert!(!window.shows("back:All open"));
}
