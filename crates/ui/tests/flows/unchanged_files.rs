//! How a file with nothing changed in it shows beside the Changes panel.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::TestAppContext;
use model::{
    GitBackend as _, Trust, Version,
    fixtures::{DOTFILES, DOTFILES_ROOT, FakeGit, Incoming, TARKKA, TARKKA_ROOT, WORK_SETUP},
};

use crate::driver::{App, Window};

/// Long enough to fold.
const ROOT: &str = "crates/ui/src/root.rs";

/// The button that opens a fold.
const FOLD: &str = "button:All";

fn folds(window: &mut Window) -> bool {
    assert!(window.shows_file("root.rs"));
    window.shows(FOLD)
}

fn look_away_and_back(window: &mut Window) {
    window.deactivate();
    window.activate();
}

#[gpui::test]
fn a_file_folds_around_its_changes_once_another_program_makes_some(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::clean(), cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    assert!(!folds(&mut window));

    let changed = app.file(TARKKA_ROOT, ROOT) + "\n// elsewhere";
    app.outside_tarkka(|git| {
        let (root, path) = (Path::new(TARKKA_ROOT), Path::new(ROOT));
        git.write_file(root, path, changed.as_bytes()).unwrap();
    });
    look_away_and_back(&mut window);
    assert!(folds(&mut window));
}

#[gpui::test]
fn a_file_shows_whole_once_another_program_commits_its_changes(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    assert!(folds(&mut window));

    let changes = app.changes(TARKKA_ROOT).uncommitted;
    let paths: Vec<PathBuf> = changes.iter().map(|file| file.path.clone()).collect();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.set_staged(root, Trust::Trusted, &paths, true).unwrap();
        git.commit(root, Trust::Trusted, "Elsewhere").unwrap();
    });
    look_away_and_back(&mut window);
    assert!(!folds(&mut window));
}

#[gpui::test]
fn picking_changes_again_folds_a_file_that_was_typed_in(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::clean(), cx);
    let mut window = app.open_editor(TARKKA, "root.rs");
    window.click("content");
    window.type_text("TYPED");
    // Until it's saved, which moves the switch over for the count of changed lines.
    window.wait(Duration::from_secs(2));
    assert!(!folds(&mut window), "it folded while typing");
    window.type_text("TYPED");
    assert!(
        !folds(&mut window),
        "saving had it fold with the next letter"
    );

    window.click("selected:Changes");
    assert!(folds(&mut window));
}

#[gpui::test]
fn a_file_folds_around_its_conflict_once_a_merge_leaves_one(cx: &mut TestAppContext) {
    let lines = |middle: &str| {
        let around = "set -g status on\n".repeat(20);
        Version::Text(format!("{around}{middle}\n{around}"))
    };
    let git = FakeGit::default();
    let root = Path::new(DOTFILES_ROOT);
    let conflict = Incoming {
        path: "long.conf".into(),
        base: lines("base"),
        ours: lines("ours"),
        theirs: lines("theirs"),
        merged: lines("<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> work-setup"),
        conflicted: true,
    };
    git.bring_in(root, vec![conflict]);
    let mut app = App::on_git(git, cx);
    let mut window = app.open_editor(DOTFILES, "long.conf");
    assert!(!window.shows(FOLD));

    app.outside_tarkka(|git| {
        git.merge(root, Trust::Trusted, WORK_SETUP).unwrap();
    });
    look_away_and_back(&mut window);
    assert!(window.shows_file("long.conf"));
    assert!(window.shows("conflicts-left:1 conflict"));
    assert!(window.shows(FOLD));
}
