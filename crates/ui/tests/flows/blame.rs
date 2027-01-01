//! Who last changed each line, beside the lines in the editor.

use std::{path::Path, sync::Arc, time::Duration};

use gpui::TestAppContext;
use model::{
    GitBackend as _,
    fixtures::{FailingRead, FakeForge, FakeGit, TARKKA, TARKKA_ROOT, pull_requests::busy},
};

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
fn blame_is_in_the_right_click_menu_of_the_code(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    window.pick_in_menu("editor:root.rs", "Show blame");
    assert!(says_who(&mut window));

    window.click("row:palette.rs");
    assert!(window.shows_page_at("palette.rs") && says_who(&mut window));
    window.pick_in_menu("blame:Noor Hale", "Hide blame");
    assert!(!says_who(&mut window));
}

#[gpui::test]
fn a_library_file_has_no_blame_to_show_or_hide(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_language_servers();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        let text = b"Object first;\n";
        git.write_file(root, Path::new("First.java"), text).unwrap();
    });
    let mut window = app.open_editor(TARKKA, "First.java");
    window.press(Key::ToggleBlame);
    window.right_click("editor:First.java");
    assert!(window.shows("menu-item:Hide blame"));
    window.press(Key::Dismiss);
    window.press(Key::ToggleBlame);
    window.follow_inside("editor:First.java", 80., 10.);
    assert!(window.shows_file("Object.java"));

    window.press(Key::ToggleBlame);
    window.right_click("editor:Object.java");
    assert!(window.shows("menu-unavailable:Cut"));
    assert!(!window.shows("menu-item:Hide blame"));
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

/// Wrote the one commit of each sample pull request.
const WRITER: &str = "blame:Sam Doe";

#[gpui::test]
fn blame_in_a_pull_request_opens_its_commit_in_changes(cx: &mut TestAppContext) {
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
    assert!(!window.shows("button:#913"), "it's the one that's open");
    window.click("button:0000000");
    assert!(window.shows("tab-shown:Commit"));
    assert!(!window.shows("back:All open"));
}

#[gpui::test]
fn a_blamed_line_leads_to_the_pull_request_it_came_with(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    forge.bring("7edb2ff", 868);
    let mut app = App::new(cx).with_forge(forge);
    let mut window = app.open_editor(TARKKA, "root.rs");
    window.press(Key::ToggleBlame);
    let follow = |window: &mut Window| {
        window.hover("blame:Noor Hale");
        window.wait(Duration::from_secs(1));
        window.click("button:#868");
        assert!(window.shows("back:All open"));
    };
    follow(&mut window);
    assert!(window.shows("button:Comments 0"), "its files never came");
    window.press(Key::StepForward);
    assert!(window.shows("row-selected:Cargo.toml"));

    window.click("rail:Changes");
    follow(&mut window);
    assert!(window.shows("row-selected:Cargo.toml"), "it opened again");

    window.press(Key::Dismiss);
    window.click("pull:913");
    window.press(Key::StepForward);
    window.click("rail:Changes");
    follow(&mut window);
    assert!(
        window.shows("row-selected:Overview"),
        "the other one stayed"
    );
}

#[gpui::test]
fn a_blamed_line_leads_to_another_in_the_stack_and_back(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let head = busy().open.into_iter().find(|pull| pull.number == 891);
    forge.bring(&head.unwrap().head_commit, 884);
    let mut window = App::new(cx).with_forge(forge).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    window.click("pull:891");
    assert!(window.shows("stack-place:4/6"));
    window.press(Key::StepForward);
    window.wait(Duration::from_secs(1));
    window.press(Key::ToggleBlame);
    window.hover(WRITER);
    window.wait(Duration::from_secs(1));
    window.click("button:#884");
    assert!(window.shows("stack-place:3/6") && window.shows("row-selected:Overview"));
    window.type_text("]");
    assert!(window.shows("stack-place:4/6"));
    assert!(window.shows("row-selected:Cargo.toml"), "it lost its place");
}
