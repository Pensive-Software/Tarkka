use std::path::Path;

use gpui::{SharedString, TestAppContext};
use model::{
    Earlier, FileStatus, GitBackend as _, Staging,
    Trust::Trusted,
    fixtures::{DOTFILES, DOTFILES_ROOT, FakeGit},
};

use crate::driver::{App, Key, Window};

const NOTES: &str = "notes.md";
const TODO: &str = "todo.md";
const ADD: &str = "commit:Add notes";

/// Dotfiles on the Changes panel, with a commit that adds the notes under one that adds a to-do
/// list.
struct Notes {
    app: App,
    window: Window,
    /// Of the commit that adds the notes.
    sha: SharedString,
}

#[derive(Debug, PartialEq)]
struct Uncommitted {
    name: SharedString,
    status: FileStatus,
    staging: Staging,
}

impl Notes {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::after(|_| {}, cx)
    }

    /// Once `then` has been done there too.
    fn after(then: impl FnOnce(&FakeGit), cx: &mut TestAppContext) -> Self {
        let git = FakeGit::default();
        commit(&git, NOTES, "one\n", "Add notes");
        let root = Path::new(DOTFILES_ROOT);
        let changes = git.changes(root, Trusted, Earlier::up_to(0), None).unwrap();
        commit(&git, TODO, "later\n", "Add a list");
        then(&git);
        let mut app = App::on_git(git, cx);
        let window = app.open_changes(DOTFILES);
        let sha = changes.head.unwrap();
        Self { app, window, sha }
    }

    fn message(&self) -> String {
        format!("Revert \"Add notes\"\n\nThis reverts commit {}.", self.sha)
    }

    fn uncommitted(&self) -> Vec<Uncommitted> {
        let files = self.app.changes(DOTFILES_ROOT).uncommitted;
        let files = files.iter();
        files
            .map(|file| Uncommitted {
                name: file.name(),
                status: file.status(),
                staging: file.staging(),
            })
            .collect()
    }
}

fn commit(git: &FakeGit, path: &str, text: &str, title: &str) {
    let root = Path::new(DOTFILES_ROOT);
    git.write_file(root, Path::new(path), text.as_bytes())
        .unwrap();
    git.set_staged(root, Trusted, &[path.into()], true).unwrap();
    git.commit(root, Trusted, title).unwrap();
}

fn edit(git: &FakeGit, path: &str) {
    let root = Path::new(DOTFILES_ROOT);
    git.write_file(root, Path::new(path), b"edited\n").unwrap();
}

#[gpui::test]
fn a_revert_is_staged_with_its_message_and_undone(cx: &mut TestAppContext) {
    let mut notes = Notes::after(|git| edit(git, TODO), cx);
    let before = notes.uncommitted();
    let reverted = Uncommitted {
        name: NOTES.into(),
        status: FileStatus::Deleted,
        staging: Staging::Staged,
    };
    notes.window.press(Key::SearchCommits);
    notes.window.type_text("notes");
    notes.window.pick_in_menu(ADD, "Revert commit");
    let after = notes.uncommitted().into_iter();
    let (staged, others): (Vec<_>, Vec<_>) = after.partition(|file| *file == reverted);
    assert_eq!((staged.len(), &others), (1, &before));
    let message = format!("commit-message:{}", notes.message());
    assert!(notes.window.shows(&message));
    assert!(!notes.window.shows("icon-button:Close search"));
    assert!(notes.window.shows("tab-shown:Uncommitted"));

    notes.window.click("undo-revert");
    assert_eq!(notes.uncommitted(), before);
    assert_eq!(notes.app.file(DOTFILES_ROOT, NOTES), "one\n");
    assert!(notes.window.shows("commit-message:"));
    assert!(!notes.window.shows("undo-revert"));
}

#[gpui::test]
fn one_revert_at_a_time_can_be_undone_until_its_committed(cx: &mut TestAppContext) {
    let mut notes = Notes::new(cx);
    notes.window.pick_in_menu(ADD, "Revert commit");
    assert!(notes.window.shows("undo-revert"));
    notes.window.right_click("commit:Add a list");
    assert!(!notes.window.shows("menu-item:Revert commit"));
    notes.window.press(Key::Dismiss);
    notes.window.press(Key::Commit);
    let commits = notes.app.changes(DOTFILES_ROOT).commits;
    assert_eq!(commits[0].message(), notes.message());
    assert!(!notes.window.shows("undo-revert"));
}

#[gpui::test]
fn a_revert_over_edits_is_refused_on_the_commits_row(cx: &mut TestAppContext) {
    let mut notes = Notes::after(|git| edit(git, NOTES), cx);
    let before = notes.uncommitted();
    notes.window.pick_in_menu(ADD, "Revert commit");
    assert!(notes.window.shows("button:Couldn't revert"));
    assert!(notes.window.shows("notice-tooltip:Couldn't revert"));
    assert!(!notes.window.shows("toast"));
    assert_eq!(notes.uncommitted(), before);
}

/// From the panel and from the screen that settles it.
#[gpui::test]
fn aborting_a_revert_that_conflicts_keeps_the_other_edits(cx: &mut TestAppContext) {
    for from_screen in [true, false] {
        let change = |git: &FakeGit| {
            commit(git, NOTES, "one\ntwo\n", "Add to the notes");
            edit(git, TODO);
        };
        let mut notes = Notes::after(change, cx);
        let before = notes.uncommitted();
        let window = &mut notes.window;
        window.pick_in_menu(ADD, "Revert commit");
        assert!(window.shows("leave-conflicts"), "the screen didn't open");
        if from_screen {
            window.click("confirm:Abort revert");
            window.click("confirm:Abort revert?");
        } else {
            window.press(Key::Dismiss);
            window.right_click("commit:Add a list");
            assert!(!window.shows("menu-item:Revert commit"));
            window.press(Key::Dismiss);
            window.click("Abort");
            window.click("Abort");
        }
        assert!(!window.shows("leave-conflicts"));
        assert!(window.shows("commit-message:"));
        assert_eq!(notes.uncommitted(), before);
        assert!(notes.app.changes(DOTFILES_ROOT).in_progress.is_none());
    }
}
