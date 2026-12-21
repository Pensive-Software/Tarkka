use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::TestAppContext;
use model::{
    GitBackend as _, Projects, Staging, Trust,
    fixtures::{self, FailingRead, FakeGit, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key};

/// Stash, Pull and Pop show while nothing is conflicted, and leave once a conflict is, as after a
/// stash that popped with conflicts, since Git refuses each of them then.
#[gpui::test]
fn a_conflict_hides_what_git_would_refuse(cx: &mut TestAppContext) {
    let shown = |fixture: fn(&mut gpui::App) -> Projects, cx: &mut TestAppContext| {
        let mut window = App::on_fixture(fixture, cx).open(TARKKA);
        window.click("rail:Changes");
        ["Stash", "Pull", "Stashed(Pop)"].map(|control| window.shows(control))
    };
    let stashed = |cx: &mut gpui::App| fixtures::stashed_projects(|_| {}, cx);
    assert_eq!(shown(stashed, cx), [true; 3]);
    assert_eq!(shown(fixtures::stash_popped_projects, cx), [false; 3]);
}

const PALETTE: &str = "crates/components/src/palette.rs";

fn uncommitted(app: &App) -> Vec<PathBuf> {
    let changes = app.changes(TARKKA_ROOT);
    changes
        .uncommitted
        .iter()
        .map(|file| file.path.clone())
        .collect()
}

fn commit_button(staged: usize) -> String {
    format!("button:Commit {staged} files")
}

#[gpui::test]
fn staging_outside_tarkka_shows_when_the_window_is_focused_again(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let changes = app.changes(TARKKA_ROOT);
    let staged = changes.staged_count();
    let path = (changes.uncommitted.iter())
        .find(|file| file.staging() == Staging::Unstaged)
        .map(|file| file.path.clone())
        .expect("the sample leaves a file unstaged");
    assert!(window.shows(&commit_button(staged)));

    window.deactivate();
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.set_staged(root, Trust::Trusted, &[path], true).unwrap();
    });
    assert!(window.shows(&commit_button(staged)));

    window.activate();
    assert!(window.shows(&commit_button(staged + 1)));
}

#[gpui::test]
fn ctrl_shift_c_copies_the_hovered_path_and_says_so(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.hover("row:palette.rs");
    window.wait(Duration::from_millis(500));
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard().as_deref(), Some(PALETTE));
    assert!(window.shows("copied-path"));
}

#[gpui::test]
fn ctrl_shift_c_copies_nothing_once_a_key_hides_the_changes_panel(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.hover("row:palette.rs");
    window.wait(Duration::from_millis(500));
    window.press(Key::FilterFiles);
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard(), None);

    // Back on the Changes panel, the pointer rests on the rail rather than the row.
    window.click("rail:Changes");
    window.press(Key::CopyPath);
    assert_eq!(window.clipboard(), None);
}

#[gpui::test]
fn a_stash_sets_every_file_aside_and_pop_brings_them_back(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let before = uncommitted(&app);
    assert!(window.shows_file("palette.rs"), "the first file isn't open");

    window.click("Stash");
    window.click("menu-item:Stash changes");
    assert_eq!(uncommitted(&app), Vec::<PathBuf>::new());
    assert!(
        !window.shows("tab:palette.rs"),
        "a stashed file stayed open"
    );
    assert_eq!(app.changes(TARKKA_ROOT).stashes.len(), 1);

    window.click("button:Pop");
    assert_eq!(uncommitted(&app), before);
    assert_eq!(app.changes(TARKKA_ROOT).stashes, []);
}

#[gpui::test]
fn try_again_reads_the_changes_a_failed_read_left_out(cx: &mut TestAppContext) {
    let mut app = App::on_git(FakeGit::failing(FailingRead::Changes), cx);
    let mut window = app.open_changes(TARKKA);
    assert!(!window.shows("ring:stage-all"));

    app.outside_tarkka(|git| git.fail(None));
    window.click("button:Try again");
    assert!(window.shows("ring:stage-all"));
    assert!(
        window.shows_file("palette.rs"),
        "the first file wasn't opened"
    );
}

/// A read already loading answers for the window too, so the window starts none of its own.
#[gpui::test]
fn a_window_waits_for_the_read_already_loading(cx: &mut TestAppContext) {
    let mut window = App::on_fixture(fixtures::loading_projects, cx).open(TARKKA);
    window.click("rail:Changes");
    assert!(!window.shows("ring:stage-all"), "a second read started");
}

#[gpui::test]
fn a_right_clicked_file_offers_discard_which_discards_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.right_click("row:palette.rs");
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Delete file"));

    window.click("menu-item:Discard changes");
    assert!(!uncommitted(&app).contains(&PathBuf::from(PALETTE)));
    assert!(!window.shows("menu-item:Copy path"), "the menu stayed open");
}

#[gpui::test]
fn a_file_no_commit_has_is_offered_for_deletion(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    window.right_click("row:row.rs");
    assert!(window.shows("menu-item:Delete file"));
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Discard changes"));
}

#[gpui::test]
fn the_newest_commit_alone_offers_amend_and_undo(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let commits = app.changes(TARKKA_ROOT).commits;
    window.right_click(&format!("commit:{}", commits[1].title));
    assert!(!window.shows("menu-item:Amend commit…"));
    assert!(!window.shows("menu-item:Undo commit"));

    window.right_click(&format!("commit:{}", commits[0].title));
    assert!(window.shows("menu-item:Undo commit"));
    window.click("menu-item:Amend commit…");
    assert!(window.shows("amending"));
}

#[gpui::test]
fn the_more_button_offers_to_stash_or_discard_everything(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.click("Stash");
    assert!(window.shows("menu-item:Stash changes"));

    window.click("menu-item:Discard all changes");
    assert_eq!(uncommitted(&app), Vec::<PathBuf>::new());
    assert!(window.shows("undo-discard"), "it stashed instead");
}
