use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    GitBackend as _, Notices, Reconcile, Trust,
    fixtures::{self, DOTFILES_ROOT, FakeGit, WORK_SETUP},
};

fn toasts(cx: &mut TestAppContext) -> Vec<Notice> {
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |it, _| {
        it.toasts().iter().map(|(_, it)| it.clone()).collect()
    })
}

fn notice(severity: Severity, title: &'static str, detail: &'static str) -> Notice {
    Notice {
        severity,
        origin: Origin::Git,
        title: title.into(),
        detail: Some(match severity {
            Severity::Warning => Detail::plain(detail),
            _ => detail.into(),
        }),
    }
}

/// The dotfiles on `git`, once their changes are read.
async fn dotfiles(git: FakeGit, cx: &mut TestAppContext) -> (Entity<Projects>, PathBuf) {
    let projects = cx.new(|_| fixtures::trusting(Arc::new(git)));
    let root = PathBuf::from(DOTFILES_ROOT);
    let read = projects.update(cx, |it, cx| it.read_changes(root.clone(), cx));
    read.await.unwrap();
    (projects, root)
}

#[gpui::test]
async fn a_merge_that_stops_toasts_only_where_its_worktree_isnt_open(cx: &mut TestAppContext) {
    let (projects, root) = dotfiles(FakeGit::default(), cx).await;
    let merge = |projects: &mut Projects, cx: &mut gpui::Context<Projects>| {
        projects.merge(&root, WORK_SETUP.into(), cx)
    };
    let open = projects.read_with(cx, |it, _| it.claim_open(&root));
    projects.update(cx, merge).await.unwrap();
    assert_eq!(toasts(cx), []);

    drop(open);
    let abort = projects.update(cx, |it, cx| it.abort_merge(&root, cx));
    abort.await.unwrap();
    let before = toasts(cx).len();
    projects.update(cx, merge).await.unwrap();
    let stopped = "Merge stopped on conflicts";
    let stopped = notice(Severity::Warning, stopped, "3 files to settle in dotfiles");
    assert_eq!(toasts(cx)[before..], [stopped]);
}

#[gpui::test]
async fn a_pull_that_stops_says_it_was_a_pull(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    git.fall_behind(Path::new(DOTFILES_ROOT), WORK_SETUP);
    let (projects, root) = dotfiles(git, cx).await;
    let pull = projects.update(cx, |it, cx| it.pull_with(&root, Reconcile::Merge, cx));
    pull.await.unwrap();
    let stopped = "Pull stopped on conflicts";
    let stopped = notice(Severity::Warning, stopped, "3 files to settle in dotfiles");
    assert_eq!(toasts(cx), [stopped]);
}

#[gpui::test]
async fn work_with_nothing_to_do_says_so(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    let root = Path::new(DOTFILES_ROOT);
    git.fall_behind(root, "origin/main");
    git.pull(root, Trust::Trusted).unwrap();
    git.push(root, Trust::Trusted).unwrap();
    let (projects, root) = dotfiles(git, cx).await;
    let push = projects.update(cx, |it, cx| it.push(&root, cx));
    push.await.unwrap();
    let pull = projects.update(cx, |it, cx| it.pull(&root, cx));
    pull.await.unwrap();
    assert_eq!(
        toasts(cx),
        [
            notice(
                Severity::Neutral,
                "Nothing to push",
                "origin/main has every commit"
            ),
            notice(
                Severity::Neutral,
                "Nothing to pull",
                "Up to date with origin/main"
            ),
        ]
    );
}
