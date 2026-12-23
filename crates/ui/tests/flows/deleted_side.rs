use std::path::Path;

use gpui::TestAppContext;
use model::{
    FileChange, FileStatus, GitBackend as _, Staging, Trust,
    fixtures::{
        self, DELETED_ON_OURS, DELETED_ON_THEIRS, FakeGit, HARBOR, HARBOR_ROOT, RefusedWrite,
    },
};

use crate::driver::{App, Key, Window};

/// Harbor partway through a merge that left a file deleted on each side: hidpi.rs, which the
/// merged branch deleted, and font_cache.rs, which ours did. layout.rs, after both, has a
/// conflict.
fn deleted_on_each_side() -> FakeGit {
    let git = FakeGit::default();
    git.delete_on_each_side(Path::new(HARBOR_ROOT));
    git
}

/// Harbor as `git` has it, under `save`, the user's setting for saving, showing `file`.
fn showing(git: FakeGit, save: &str, file: &str, cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::on_git(git, cx);
    app.user_settings(&format!("editor.save = \"{save}\"\n"));
    let mut window = app.open_changes(HARBOR);
    window.click(&format!("row:{file}"));
    (app, window)
}

/// How `path` is listed, if it's uncommitted.
fn listed(app: &App, path: &str) -> Option<(FileStatus, Staging)> {
    let changes = app.changes(HARBOR_ROOT);
    let file = changes.file(Path::new(path))?;
    Some((file.status(), file.staging()))
}

fn type_in_the_file(window: &mut Window) {
    window.click("content");
    window.type_text("// edited");
}

fn delete(window: &mut Window) {
    window.click("confirm:Delete file");
    window.click("confirm:Delete?");
}

#[gpui::test]
fn keep_stages_the_file_and_goes_on_to_the_next_conflicted_one(cx: &mut TestAppContext) {
    let (app, mut window) = showing(deleted_on_each_side(), "auto", "hidpi.rs", cx);
    assert!(window.shows("deleted-on:Deleted on master"));
    let kept = app.file(HARBOR_ROOT, DELETED_ON_THEIRS);

    window.click("button:Keep");
    assert_eq!(app.file(HARBOR_ROOT, DELETED_ON_THEIRS), kept);
    // Staged as it was on HEAD, it has nothing left to commit.
    assert_eq!(listed(&app, DELETED_ON_THEIRS), None);
    assert!(window.shows_file("layout.rs"));
}

#[gpui::test]
fn delete_with_nothing_to_lose_deletes_at_once_and_goes_on(cx: &mut TestAppContext) {
    let (app, mut window) = showing(deleted_on_each_side(), "auto", "font_cache.rs", cx);
    assert!(window.shows("deleted-on:Deleted on morgan/ui-scaling"));

    window.click("confirm:Delete file");
    assert!(!app.on_disk(HARBOR_ROOT, DELETED_ON_OURS));
    // HEAD never had it, so nothing is left to commit.
    assert_eq!(listed(&app, DELETED_ON_OURS), None);
    assert!(window.shows_file("hidpi.rs"));
    assert!(!window.shows("tab:font_cache.rs"));
    assert!(
        window.shows("confirm:Delete file"),
        "Delete is still asking"
    );
}

#[gpui::test]
fn delete_asks_before_it_discards_unsaved_edits(cx: &mut TestAppContext) {
    let (mut app, mut window) = showing(deleted_on_each_side(), "manual", "hidpi.rs", cx);
    type_in_the_file(&mut window);

    window.click("confirm:Delete file");
    assert!(window.shows("confirm:Delete?"));
    window.press(Key::Dismiss);
    assert!(
        window.shows("confirm:Delete file"),
        "Esc didn't take the question back"
    );
    assert!(app.on_disk(HARBOR_ROOT, DELETED_ON_THEIRS));

    delete(&mut window);
    assert!(!app.on_disk(HARBOR_ROOT, DELETED_ON_THEIRS));
    let deleted = Some((FileStatus::Deleted, Staging::Staged));
    assert_eq!(listed(&app, DELETED_ON_THEIRS), deleted);
    assert!(window.shows_file("layout.rs"));
    // Its edits went with it, so saving on leaving the window doesn't write it back.
    app.user_settings("editor.save = \"auto\"\n");
    window.deactivate();
    assert!(!app.on_disk(HARBOR_ROOT, DELETED_ON_THEIRS));
}

#[gpui::test]
fn a_failed_delete_keeps_the_edits_unsaved(cx: &mut TestAppContext) {
    let git = deleted_on_each_side();
    git.refuse_writes(Some(RefusedWrite::Delete));
    let (app, mut window) = showing(git, "manual", "hidpi.rs", cx);
    type_in_the_file(&mut window);

    delete(&mut window);
    assert!(app.on_disk(HARBOR_ROOT, DELETED_ON_THEIRS));
    assert!(window.shows_file("hidpi.rs"));
    assert!(window.shows("confirm:Delete file"));
    window.middle_click("tab:hidpi.rs");
    assert!(window.shows("confirm-warning"), "the edits went");
}

#[gpui::test]
fn delete_asks_when_the_file_on_disk_isnt_the_side_that_kept_it(cx: &mut TestAppContext) {
    let git = deleted_on_each_side();
    let root = Path::new(HARBOR_ROOT);
    git.write_file(root, Path::new(DELETED_ON_THEIRS), "// edited\n")
        .unwrap();
    let (_, mut window) = showing(git, "auto", "hidpi.rs", cx);
    window.click("confirm:Delete file");
    assert!(window.shows("confirm:Delete?"));
}

#[gpui::test]
fn a_rebase_says_where_by_the_commit_it_replays(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    git.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
    git.delete_on_each_side(Path::new(HARBOR_ROOT));
    let (_, mut window) = showing(git, "auto", "hidpi.rs", cx);
    assert!(window.shows("deleted-on:Deleted on a3f19c2"));
}

/// Harbor untrusted, after Not now, with an unsaved edit in hidpi.rs, which a side deleted.
fn untrusted_with_edits(cx: &mut TestAppContext) -> (App, Window) {
    let (mut app, mut window) = showing(deleted_on_each_side(), "manual", "hidpi.rs", cx);
    type_in_the_file(&mut window);
    app.trust_none();
    window.press(Key::Dismiss);
    (app, window)
}

#[gpui::test]
fn delete_asks_about_the_edits_once_the_repository_is_trusted(cx: &mut TestAppContext) {
    let (app, mut window) = untrusted_with_edits(cx);
    window.click("confirm:Delete file");
    window.click("trust-repository");
    assert!(window.shows("confirm:Delete?"));
    assert!(app.on_disk(HARBOR_ROOT, DELETED_ON_THEIRS));
    window.click("confirm:Delete?");
    assert!(!app.on_disk(HARBOR_ROOT, DELETED_ON_THEIRS));
}

#[gpui::test]
fn keep_saves_the_edits_and_stages_the_file_once_the_repository_is_trusted(
    cx: &mut TestAppContext,
) {
    let (app, mut window) = untrusted_with_edits(cx);
    window.click("button:Keep");
    window.click("trust-repository");
    let kept = app.file(HARBOR_ROOT, DELETED_ON_THEIRS);
    assert!(kept.contains("// edited"));
    let staging = listed(&app, DELETED_ON_THEIRS).map(|(_, staging)| staging);
    assert_eq!(staging, Some(Staging::Staged));
}

#[gpui::test]
fn delete_is_dropped_when_the_file_was_kept_elsewhere_by_then(cx: &mut TestAppContext) {
    let (mut app, mut window) = showing(deleted_on_each_side(), "auto", "font_cache.rs", cx);
    app.trust_none();
    window.press(Key::Dismiss);
    window.click("confirm:Delete file");
    app.outside_tarkka(|git| {
        let kept = [DELETED_ON_OURS.into()];
        git.set_staged(Path::new(HARBOR_ROOT), Trust::Trusted, &kept, true)
            .unwrap()
    });
    window.click("trust-repository");
    assert!(app.on_disk(HARBOR_ROOT, DELETED_ON_OURS));
}

#[gpui::test]
fn keep_is_dropped_when_the_file_has_conflicts_by_then(cx: &mut TestAppContext) {
    let (mut app, mut window) = showing(deleted_on_each_side(), "auto", "font_cache.rs", cx);
    app.trust_none();
    window.press(Key::Dismiss);
    window.click("button:Keep");
    let conflicted = "<<<<<<< ours\n=======\nfn cache() {}\n>>>>>>> theirs\n";
    app.outside_tarkka(|git| {
        let (root, file) = (Path::new(HARBOR_ROOT), Path::new(DELETED_ON_OURS));
        git.write_file(root, file, conflicted).unwrap()
    });
    window.click("trust-repository");
    assert!(window.shows("conflicts-left:1"));
    assert!(!window.shows("button:Keep"));
    let changes = app.changes(HARBOR_ROOT);
    let file = changes.file(Path::new(DELETED_ON_OURS));
    assert!(file.is_some_and(FileChange::is_conflicted));
}
