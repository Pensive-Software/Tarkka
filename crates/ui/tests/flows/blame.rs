//! Who last changed each line, beside the lines in the editor.

use gpui::TestAppContext;
use model::fixtures::{FailingRead, FakeGit, TARKKA};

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
