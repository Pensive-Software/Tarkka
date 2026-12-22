use std::path::Path;

use gpui::TestAppContext;
use model::{
    GitBackend as _, Trust,
    fixtures::{FakeGit, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window};

/// Stashes a new file of tarkka's under `message`, which lists it first.
fn stash(git: &FakeGit, message: &str) {
    let root = Path::new(TARKKA_ROOT);
    git.create_file(root, Path::new(&format!("{message}.md")))
        .unwrap();
    git.stash(root, Trust::Trusted, message).unwrap();
}

/// Tarkka's window on the `stash:` list, with "newer" above "older".
fn listed(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    stash(&git, "older");
    stash(&git, "newer");
    let mut app = App::on_git(git, cx);
    let mut window = app.open(TARKKA);
    window.activate();
    list_stashes(&mut window);
    (app, window)
}

fn list_stashes(window: &mut Window) {
    window.press(Key::OpenPalette);
    window.type_text("stash:");
}

fn stashes(app: &App) -> Vec<String> {
    let stashes = app.changes(TARKKA_ROOT).stashes;
    (stashes.iter())
        .map(|stash| stash.message.to_string())
        .collect()
}

type Press = fn(&mut Window);

/// The two ways to drop the second stash listed: how each asks, and how it answers.
const WAYS: [(Press, Press); 2] = [
    (
        |window| {
            window.hover("palette-entry-1");
            window.click("confirm:Drop stash");
        },
        |window| window.click("confirm:Delete?"),
    ),
    (
        |window| {
            window.press(Key::Down);
            window.press(Key::DeleteRow);
        },
        |window| window.press(Key::Confirm),
    ),
];

#[gpui::test]
fn a_stash_asks_before_its_dropped(cx: &mut TestAppContext) {
    for (ask, answer) in WAYS {
        let (app, mut window) = listed(cx);
        ask(&mut window);
        assert_eq!(stashes(&app), ["newer", "older"]);
        answer(&mut window);
        assert_eq!(stashes(&app), ["newer"]);
    }
}

#[gpui::test]
fn a_question_stays_on_its_stash_when_another_is_made(cx: &mut TestAppContext) {
    for (ask, answer) in WAYS {
        let (mut app, mut window) = listed(cx);
        ask(&mut window);
        app.outside_tarkka(|git| stash(git, "newest"));
        // Tarkka reads the stashes again when the user comes back to it.
        window.deactivate();
        window.activate();
        assert!(
            window.shows("palette-entry-2"),
            "the new stash isn't listed"
        );
        answer(&mut window);
        assert_eq!(stashes(&app), ["newest", "newer"]);
    }
}

#[gpui::test]
fn a_question_goes_with_its_stash(cx: &mut TestAppContext) {
    let root = Path::new(TARKKA_ROOT);
    let (mut app, mut window) = listed(cx);
    app.outside_tarkka(|git| git.create_file(root, Path::new("typed.md")).unwrap());
    let mut other = app.open_changes(TARKKA);
    other.activate();
    other.click("content");
    other.type_text("TYPED");
    window.press(Key::DeleteRow);

    let newer = app.changes(TARKKA_ROOT).stashes[0].sha.clone();
    app.outside_tarkka(|git| git.drop_stash(root, Trust::Trusted, &newer).unwrap());
    // Leaving the other window saves its file, which reads the stashes again.
    other.deactivate();
    assert!(app.file(TARKKA_ROOT, "typed.md").contains("TYPED"));

    // With no question left to take back, Esc closes the list.
    window.press(Key::Dismiss);
    assert!(!window.shows("palette"));
}
