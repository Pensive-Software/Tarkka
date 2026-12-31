use std::path::Path;

use gpui::TestAppContext;
use model::{
    Earlier, GitBackend as _, Restore, Staging, Trust,
    fixtures::{self, FakeGit, HARBOR, HARBOR_ROOT, RefusedWrite, TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window};

/// Staged whole in the sample, as [`SCOPE`] is.
const ROW: &str = "crates/components/src/palette/row.rs";
const SCOPE: &str = "crates/components/src/palette/scope.rs";
const PARTLY_STAGED: &str = "crates/components/src/palette.rs";
const UNSTAGED: &str = "crates/theme/src/colors.rs";

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap()
}

fn type_in(window: &mut Window, path: &str) {
    window.open_in_editor(name(path));
    window.click("content");
    window.type_text("TYPED");
}

/// Tarkka's window under `save`, the user's setting for saving, with a commit message written and
/// then each of `paths` typed in.
fn typed_in(save: &str, paths: &[&str], cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    app.user_settings(&format!("editor.save = \"{save}\"\n"));
    let mut window = app.open_changes(TARKKA);
    window.click("input:Commit message");
    window.type_text("Commit the edits");
    for path in paths {
        type_in(&mut window, path);
    }
    (app, window)
}

fn committed(app: &App) -> bool {
    app.changes(TARKKA_ROOT).commits[0].title == "Commit the edits"
}

/// Whether the newest commit has what was typed in the file at `path`.
fn took(app: &App, root: &str, path: &str) -> bool {
    app.in_newest_commit(root, path).contains("TYPED")
}

fn typed_on_disk(app: &App, path: &str) -> bool {
    app.file(TARKKA_ROOT, path).contains("TYPED")
}

/// Another program changes the file at `path` and stages it.
fn change_outside(app: &mut App, path: &str) {
    app.outside_tarkka(|git| {
        let (root, path) = (Path::new(TARKKA_ROOT), Path::new(path));
        git.write_file(root, path, b"elsewhere").unwrap();
        git.set_staged(root, Trust::Trusted, &[path.to_path_buf()], true)
            .unwrap();
    });
}

#[gpui::test]
fn save_and_commit_takes_every_staged_files_edits(cx: &mut TestAppContext) {
    let ways: [fn(&mut Window); 2] = [
        |window| window.click("button:Commit 3 files"),
        |window| window.press(Key::Commit),
    ];
    for commit in ways {
        let (app, mut window) = typed_in("manual", &[ROW, SCOPE], cx);
        commit(&mut window);
        assert!(!committed(&app), "it committed before asking");
        window.click("button:Save and commit");
        assert!(committed(&app));
        for path in [ROW, SCOPE] {
            assert!(took(&app, TARKKA_ROOT, path), "{path} was left out");
            assert!(app.changes(TARKKA_ROOT).file(Path::new(path)).is_none());
        }
    }
}

#[gpui::test]
fn commit_anyway_takes_whats_staged_and_keeps_the_edits_unsaved(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[ROW], cx);
    window.press(Key::Commit);
    window.click("button:Commit anyway");
    assert!(committed(&app));
    assert!(!took(&app, TARKKA_ROOT, ROW));
    assert!(!typed_on_disk(&app, ROW));

    window.middle_click("tab:row.rs");
    window.click("confirm-warning");
    assert!(typed_on_disk(&app, ROW), "the edits went");
}

#[gpui::test]
fn cancel_commits_nothing_and_keeps_the_message(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[ROW], cx);
    // The dialog is the Changes panel's, which isn't showing.
    window.click("rail:Files");
    window.press(Key::Commit);
    assert!(window.shows("button:Save and commit"));
    window.press(Key::Dismiss);
    assert!(!window.shows("button:Save and commit"));
    assert!(!committed(&app));
    assert!(!typed_on_disk(&app, ROW));
    assert!(window.shows("commit-message:Commit the edits"));
}

#[gpui::test]
fn a_save_that_fails_commits_nothing_and_leaves_what_saved_staged(cx: &mut TestAppContext) {
    let (mut app, mut window) = typed_in("manual", &[ROW, SCOPE], cx);
    change_outside(&mut app, SCOPE);
    window.press(Key::Commit);
    window.click("button:Save and commit");
    assert!(!committed(&app));
    assert!(window.shows("commit-message:Commit the edits"));
    assert_eq!(app.file(TARKKA_ROOT, SCOPE), "elsewhere");

    assert!(typed_on_disk(&app, ROW));
    let changes = app.changes(TARKKA_ROOT);
    let row = changes.file(Path::new(ROW)).unwrap();
    assert_eq!(row.staging(), Staging::Staged);
}

#[gpui::test]
fn files_a_commit_already_leaves_part_of_out_arent_asked_about(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[PARTLY_STAGED, UNSTAGED], cx);
    window.press(Key::Commit);
    assert!(committed(&app));
    assert!(!typed_on_disk(&app, PARTLY_STAGED));
    assert!(!typed_on_disk(&app, UNSTAGED));
}

#[gpui::test]
fn amending_a_pushed_commit_asks_about_the_edits_after_its_warning(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[ROW], cx);
    window.click("Push");
    let pushed = app.changes(TARKKA_ROOT).commits[0].clone();
    window.pick_in_menu(&format!("commit:{}", pushed.title), "Amend commit…");
    window.press(Key::Commit);
    window.click("button:Amend anyway");
    assert_eq!(app.changes(TARKKA_ROOT).commits[0].sha, pushed.sha);
    window.click("button:Save and amend");
    assert_ne!(app.changes(TARKKA_ROOT).commits[0].sha, pushed.sha);
    assert!(took(&app, TARKKA_ROOT, ROW));
}

#[gpui::test]
fn under_auto_saving_a_commit_right_after_typing_takes_the_edits(cx: &mut TestAppContext) {
    let ways: [fn(&mut Window); 2] = [
        |window| window.click("button:Commit 3 files"),
        |window| window.press(Key::Commit),
    ];
    for commit in ways {
        let (app, mut window) = typed_in("auto", &[ROW], cx);
        assert!(!typed_on_disk(&app, ROW), "it saved before the commit");
        commit(&mut window);
        assert!(committed(&app));
        assert!(took(&app, TARKKA_ROOT, ROW));
    }
}

/// Another program pops the newest stash.
fn pop_outside(app: &mut App) {
    let sha = app.changes(TARKKA_ROOT).stashes[0].sha.clone();
    app.outside_tarkka(|git| {
        git.restore_stash(Path::new(TARKKA_ROOT), Trust::Trusted, &sha, Restore::Pop)
            .unwrap();
    });
}

/// The ways a save of [`ROW`] can fail.
const FAILED_SAVES: [fn(&mut App); 2] = [
    |app| change_outside(app, ROW),
    |app| app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save))),
];

/// Auto has no Commit anyway, so a file it can't save mustn't hold up every commit.
#[gpui::test]
fn under_auto_saving_a_file_that_cant_be_saved_stops_only_the_first_commit(
    cx: &mut TestAppContext,
) {
    for fail_saves in FAILED_SAVES {
        let (mut app, mut window) = typed_in("auto", &[ROW], cx);
        fail_saves(&mut app);
        window.press(Key::Commit);
        assert!(!committed(&app));
        window.press(Key::Commit);
        assert!(committed(&app));
        assert!(!took(&app, TARKKA_ROOT, ROW));
        assert!(!typed_on_disk(&app, ROW));

        app.user_settings("editor.save = \"manual\"\n");
        window.middle_click("tab:row.rs");
        assert!(window.shows("button:Don't save"), "the edits went");
    }
}

#[gpui::test]
fn under_auto_saving_a_commit_takes_edits_again_once_saves_work(cx: &mut TestAppContext) {
    let (mut app, mut window) = typed_in("auto", &[ROW], cx);
    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save)));
    window.press(Key::Commit);
    assert!(!committed(&app));

    app.outside_tarkka(|git| git.refuse_writes(None));
    window.click("content");
    window.type_text("AGAIN");
    window.press(Key::Commit);
    assert!(committed(&app));
    let committed = app.in_newest_commit(TARKKA_ROOT, ROW);
    assert!(committed.contains("TYPED") && committed.contains("AGAIN"));
}

#[gpui::test]
fn under_auto_saving_a_stash_waits_for_a_failed_write_to_work(cx: &mut TestAppContext) {
    let (mut app, mut window) = typed_in("auto", &[ROW], cx);
    app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save)));
    for _ in 0..2 {
        window.pick_in_palette("stash changes");
        assert!(app.changes(TARKKA_ROOT).stashes.is_empty());
    }
    assert!(window.shows(&format!("toast:Couldn't save {ROW}")));

    app.outside_tarkka(|git| git.refuse_writes(None));
    window.pick_in_palette("stash changes");
    assert_eq!(app.changes(TARKKA_ROOT).stashes.len(), 1);
    pop_outside(&mut app);
    assert!(typed_on_disk(&app, ROW));
}

/// Unlike a failed write, trying again can't work, so waiting for it would end stashing.
#[gpui::test]
fn under_auto_saving_a_file_changed_on_disk_doesnt_hold_up_a_stash(cx: &mut TestAppContext) {
    let (mut app, mut window) = typed_in("auto", &[ROW], cx);
    change_outside(&mut app, ROW);
    window.pick_in_palette("stash changes");
    assert_eq!(app.changes(TARKKA_ROOT).stashes.len(), 1);
    let refused = format!("toast:{ROW} changed on disk, so your edits weren't saved");
    assert!(window.shows(&refused));
}

#[gpui::test]
fn a_file_whose_edits_cant_be_saved_isnt_deleted(cx: &mut TestAppContext) {
    let (mut app, mut window) = typed_in("auto", &[UNSTAGED], cx);
    change_outside(&mut app, UNSTAGED);
    window.pick_in_menu(&format!("row:{}", name(UNSTAGED)), "Delete");
    assert!(window.shows(&format!("toast:Couldn't delete {UNSTAGED}")));
    assert_eq!(app.file(TARKKA_ROOT, UNSTAGED), "elsewhere");
    assert!(window.shows(&format!("tab:{}", name(UNSTAGED))));
}

#[gpui::test]
fn save_and_stash_takes_every_files_edits(cx: &mut TestAppContext) {
    let ways: [fn(&mut Window); 2] = [
        |window| window.pick_in_palette("stash changes"),
        |window| {
            window.click("icon-button:More");
            window.click("menu-item:Stash changes");
        },
    ];
    // README.md has no changes until it's saved.
    let typed = [ROW, UNSTAGED, "README.md"];
    for stash in ways {
        let (mut app, mut window) = typed_in("manual", &typed, cx);
        stash(&mut window);
        assert!(app.changes(TARKKA_ROOT).stashes.is_empty());
        assert!(!window.shows("button:Stash anyway"));
        window.click("button:Save and stash");
        let changes = app.changes(TARKKA_ROOT);
        assert!(changes.uncommitted.is_empty());

        pop_outside(&mut app);
        for path in typed {
            assert!(typed_on_disk(&app, path), "{path} was left out");
        }
        let changes = app.changes(TARKKA_ROOT);
        let row = changes.file(Path::new(ROW)).unwrap();
        assert_eq!(row.staging(), Staging::Staged);
    }
}

/// Harbor's merge or rebase in `git`, with its conflicts settled outside Tarkka and one of those
/// files typed in since, which it returns the path of.
fn settled_then_typed_in(git: FakeGit, cx: &mut TestAppContext) -> (App, Window, String) {
    let root = Path::new(HARBOR_ROOT);
    let changes = git.changes(root, Trust::Trusted, Earlier::up_to(0), None);
    let changes = changes.unwrap();
    let conflicted = changes.uncommitted.iter().filter(|it| it.is_conflicted());
    let conflicted: Vec<_> = conflicted.map(|file| file.path.clone()).collect();
    for path in &conflicted {
        git.write_file(root, path, b"// Settled\n").unwrap();
    }
    git.set_staged(root, Trust::Trusted, &conflicted, true)
        .unwrap();
    let mut app = App::on_git(git, cx);
    app.user_settings("editor.save = \"manual\"\n");
    let mut window = app.open_changes(HARBOR);
    let path = conflicted[0].display().to_string();
    type_in(&mut window, &path);
    (app, window, path)
}

#[gpui::test]
fn finishing_a_merge_or_a_rebase_asks_too(cx: &mut TestAppContext) {
    let rebasing = FakeGit::default();
    rebasing.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
    let ways = [
        (FakeGit::default(), "Commit merge", "Save and commit"),
        (rebasing, "Continue rebase", "Save and continue"),
    ];
    for (git, finish, save) in ways {
        let (app, mut window, path) = settled_then_typed_in(git, cx);
        window.click(&format!("button:{finish}"));
        assert!(app.changes(HARBOR_ROOT).in_progress.is_some());
        window.click(&format!("button:{save}"));
        assert!(app.changes(HARBOR_ROOT).in_progress.is_none());
        assert!(app.file(HARBOR_ROOT, &path).contains("TYPED"));
        assert!(took(&app, HARBOR_ROOT, &path), "{finish} left them out");
    }
}
