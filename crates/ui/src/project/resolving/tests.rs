use std::{cell::Cell, path::Path, rc::Rc};

use gpui::{App, TestAppContext};
use model::{
    ConflictSide, GitBackend as _, Reconcile, Trust,
    fixtures::{DOTFILES_ROOT, FakeGit, work_setup_commits},
};

use super::ProjectView;
use crate::test_support::{allow_whole_window, project_window_on};

/// Another window's focus or a save reads the changes whenever it likes. Stays inline: a flow can't
/// have one read them partway through a write.
#[gpui::test(iterations = 20)]
async fn the_screen_stays_when_the_changes_are_read_between_two_commits(cx: &mut TestAppContext) {
    allow_whole_window();
    let (git, root) = (FakeGit::default(), Path::new(DOTFILES_ROOT));
    git.diverge(root, work_setup_commits());
    git.pull_with(root, Trust::Trusted, Reconcile::Rebase)
        .unwrap();
    let conflicted = Path::new(".gitconfig");
    git.take_side(root, Trust::Trusted, conflicted, ConflictSide::Theirs)
        .unwrap();
    let (view, projects, git, ref mut cx) = project_window_on(git, DOTFILES_ROOT, cx).await;
    view.update_in(cx, |view, window, cx| {
        view.resolve_conflicts(None, window, cx)
    });
    cx.run_until_parked_with_frame();

    let left = Rc::new(Cell::new(false));
    let screen = view.read_with(cx, |view, _| view.conflict_screen().unwrap().clone());
    let _followed = cx.update(|_, cx| {
        let (view, left) = (view.downgrade(), left.clone());
        cx.observe(&screen, move |screen, cx| {
            let open = |view: &ProjectView, _: &App| view.conflict_screen().is_some();
            let open = view.read_with(cx, open).unwrap();
            let blank = screen.read(cx).shown_path().is_none();
            left.set(left.get() || !open || blank);
        })
    });
    view.update(cx, |view, cx| {
        (view.changes_panel).update(cx, |panel, cx| panel.finish(false, cx))
    });
    git.make_stopped_commit(root);
    projects.update(cx, |projects, cx| {
        projects.read_changes(root.to_path_buf(), cx).detach()
    });
    cx.run_until_parked_with_frame();
    assert!(
        !left.get(),
        "it went, or lost its files, between two commits"
    );
    view.read_with(cx, |view, cx| {
        let changes = view.worktree.changes(cx);
        assert_eq!(changes.rebasing().unwrap().step, 3);
        let screen = view.conflict_screen().expect("it stopped again");
        let shown = screen.read(cx).shown_path();
        assert_eq!(shown, Some(Path::new(".tmux.conf")));
    });
}
