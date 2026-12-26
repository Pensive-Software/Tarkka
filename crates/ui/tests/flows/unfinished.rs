use std::path::Path;

use gpui::TestAppContext;
use model::{
    GitBackend as _, Trust,
    fixtures::{self, DOTFILES, DOTFILES_ROOT, FakeGit, HARBOR, HARBOR_ROOT, WORK_SETUP},
};

use crate::driver::{App, Area, Key, Window};

/// Harbor's sample, partway through a merge, with its Changes panel showing.
fn merging(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    let window = app.open_changes(HARBOR);
    assert!(app.changes(HARBOR_ROOT).merging().is_some());
    (app, window)
}

/// Harbor's sample stopped partway through a rebase on a conflict, with its Changes panel
/// showing.
fn rebasing(cx: &mut TestAppContext) -> (App, Window) {
    let git = FakeGit::default();
    git.start_rebase(Path::new(HARBOR_ROOT), fixtures::rebasing());
    let mut app = App::on_git(git, cx);
    let window = app.open_changes(HARBOR);
    (app, window)
}

/// Has another program take the markers out of each conflicted file and stage it, which settles it.
fn put_right_outside(app: &mut App, root: &str, window: &mut Window) {
    let changes = app.changes(root);
    window.deactivate();
    app.outside_tarkka(|git| {
        for file in changes.uncommitted.iter().filter(|it| it.is_conflicted()) {
            let (root, paths) = (Path::new(root), [file.path.clone()]);
            git.write_file(root, &file.path, b"// Settled\n").unwrap();
            git.set_staged(root, Trust::Trusted, &paths, true).unwrap();
        }
    });
    window.activate();
}

fn ended(app: &App) -> bool {
    let changes = app.changes(HARBOR_ROOT);
    changes.in_progress.is_none() && changes.conflicted_count() == 0
}

#[gpui::test]
fn abort_asks_once_then_ends_the_merge_and_says_so(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    window.click("Abort");
    assert!(window.shows("confirm:Abort merge?"));
    window.press(Key::Dismiss);
    assert!(
        !window.shows("confirm:Abort merge?"),
        "Esc kept the question"
    );

    window.click("Abort");
    window.click("Abort");
    assert!(ended(&app));
    assert!(window.shows("confirm:Aborted"));
}

/// Another program ends the merge while Abort asks and starts a rebase, before Tarkka looks again.
#[gpui::test]
fn abort_asks_afresh_when_a_rebase_takes_the_merges_place(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    window.click("Abort");
    assert!(window.shows("confirm:Abort merge?"));

    let root = Path::new(HARBOR_ROOT);
    window.deactivate();
    app.outside_tarkka(|git| {
        git.abort_merge(root, Trust::Trusted).unwrap();
        git.start_rebase(root, fixtures::rebasing());
    });
    window.activate();
    assert!(window.shows("Abort"));
    assert!(!window.shows("confirm:Abort rebase?"));
}

#[gpui::test]
fn abort_asks_afresh_when_the_same_merge_starts_again(cx: &mut TestAppContext) {
    let root = Path::new(DOTFILES_ROOT);
    let merge = |git: &FakeGit| {
        git.merge(root, Trust::Trusted, WORK_SETUP).unwrap();
    };
    let git = FakeGit::default();
    merge(&git);
    let mut app = App::on_git(git, cx);
    let mut window = app.open_changes(DOTFILES);
    window.click("Abort");
    assert!(window.shows("confirm:Abort merge?"));

    window.deactivate();
    app.outside_tarkka(|git| git.abort_merge(root, Trust::Trusted).unwrap());
    window.activate();
    assert!(!window.shows("Abort"));
    window.deactivate();
    app.outside_tarkka(merge);
    window.activate();
    assert!(window.shows("Abort"));
    assert!(!window.shows("confirm:Abort merge?"));
}

#[gpui::test]
fn abort_ends_a_rebase_too_and_the_title_bar_says_so(cx: &mut TestAppContext) {
    let (app, mut window) = rebasing(cx);
    assert!(window.shows("rebasing:morgan/ui-scaling"));
    window.click("Abort");
    assert!(window.shows("confirm:Abort rebase?"));
    window.click("Abort");
    assert!(ended(&app));
    assert!(window.shows("confirm:Aborted"));
    assert!(window.shows("branch:morgan/ui-scaling"));
}

#[gpui::test]
fn the_commit_button_continues_a_rebase_once_its_conflicts_are_settled(cx: &mut TestAppContext) {
    let (mut app, mut window) = rebasing(cx);
    assert!(!app.changes(HARBOR_ROOT).can_continue_rebase());
    assert!(window.focus_is_in(Area::Project));
    window.press(Key::Commit);
    assert!(window.shows("notice-tooltip:Resolve the conflicts first"));
    assert!(app.changes(HARBOR_ROOT).rebasing().is_some());

    put_right_outside(&mut app, HARBOR_ROOT, &mut window);
    assert!(app.changes(HARBOR_ROOT).can_continue_rebase());
    window.click("button:Continue rebase");
    assert!(app.changes(HARBOR_ROOT).in_progress.is_none());
    assert!(window.shows("button:Rebased"));
}

/// Git's stash would end the merge.
#[gpui::test]
fn a_merge_left_to_finish_offers_no_discard(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    let changes = app.changes(HARBOR_ROOT);
    let file = changes.uncommitted.first().expect("the merge has files");
    window.right_click(&format!("row:{}", file.name()));
    assert!(window.shows("menu-item:Copy path"));
    assert!(!window.shows("menu-item:Discard changes"));
    assert!(!window.shows("menu-item:Delete file"));
    assert!(!window.shows("Stash"), "More is offered");
}

#[gpui::test]
fn a_merge_left_to_finish_offers_neither_amend_nor_undo(cx: &mut TestAppContext) {
    let (app, mut window) = merging(cx);
    let newest = app.changes(HARBOR_ROOT).commits[0].clone();
    window.right_click(&format!("commit:{}", newest.title));
    assert!(!window.shows("menu-item:Amend commit…"));
    assert!(!window.shows("menu-item:Undo commit"));
}

#[gpui::test]
fn a_merge_that_stops_commits_with_gits_message_once_its_conflicts_are_settled(
    cx: &mut TestAppContext,
) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(DOTFILES);
    window.pick_in_palette("merge into");
    window.type_text(WORK_SETUP);
    window.press(Key::Confirm);
    assert_eq!(app.changes(DOTFILES_ROOT).conflicted_count(), 3);
    assert!(window.shows("leave-conflicts"));
    window.press(Key::Dismiss);

    put_right_outside(&mut app, DOTFILES_ROOT, &mut window);
    window.click("button:Commit merge");
    let changes = app.changes(DOTFILES_ROOT);
    assert_eq!(changes.commits[0].title, "Merge branch 'work-setup'");
    assert!(changes.commits[0].merge);
    assert!(changes.in_progress.is_none());
}

/// Undoing a merge commit and committing again would make an ordinary commit.
#[gpui::test]
fn a_merge_commit_offers_amend_but_not_undo(cx: &mut TestAppContext) {
    let (mut app, mut window) = merging(cx);
    put_right_outside(&mut app, HARBOR_ROOT, &mut window);
    window.click("input:Commit message");
    window.press(Key::SelectAll);
    window.type_text("Merge the other branch");
    window.press(Key::Commit);
    let merge = app.changes(HARBOR_ROOT).commits[0].clone();
    assert!(merge.merge, "it didn't commit the merge");

    window.right_click(&format!("commit:{}", merge.title));
    assert!(window.shows("menu-item:Amend commit…"));
    assert!(!window.shows("menu-item:Undo commit"));
    window.press(Key::Dismiss);

    window.press(Key::OpenPalette);
    window.type_text("last commit");
    assert!(window.shows("palette-row:Amend last commit…"));
    assert!(!window.shows("palette-row:Undo last commit"));
}
