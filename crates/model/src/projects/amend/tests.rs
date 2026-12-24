use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    Commit, Staging,
    fixtures::{self, FakeGit},
};

async fn read(cx: &mut TestAppContext) -> (Entity<Projects>, PathBuf) {
    let projects = cx.new(|_| fixtures::trusting(Arc::new(FakeGit::default())));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    (projects, root)
}

fn newest(projects: &Entity<Projects>, root: &Path, cx: &mut TestAppContext) -> Commit {
    projects.read_with(cx, |projects, cx| {
        projects.changes(root, cx).unwrap().commits[0].clone()
    })
}

fn staged(projects: &Entity<Projects>, root: &Path, cx: &mut TestAppContext) -> Vec<PathBuf> {
    projects.read_with(cx, |projects, cx| {
        let files = projects.changes(root, cx).unwrap().uncommitted.iter();
        let staged = files.filter(|file| file.staging() != Staging::Unstaged);
        staged.map(|file| file.path.clone()).collect()
    })
}

#[gpui::test]
async fn an_amend_takes_whats_staged_and_undo_puts_the_old_commit_back(cx: &mut TestAppContext) {
    let (projects, root) = read(cx).await;
    let (old, was_staged) = (newest(&projects, &root, cx), staged(&projects, &root, cx));
    assert!(!was_staged.is_empty(), "the sample has nothing staged");

    let amend = projects.update(cx, |projects, cx| {
        projects.amend(&root, "A better title".into(), cx)
    });
    amend.await.unwrap();
    let amended = newest(&projects, &root, cx);
    assert_eq!(amended.title, "A better title");
    assert_ne!(amended.sha, old.sha);
    let offered = projects.read_with(cx, |projects, cx| {
        projects.read_worktree(&root, cx)?.amended().cloned()
    });
    let offered = offered.expect("the amend can't be undone");
    assert_eq!(
        (offered.commit, offered.replaced),
        (amended.sha, old.sha.clone())
    );

    let undo = projects.update(cx, |projects, cx| projects.undo_amend(&root, cx));
    undo.await.unwrap();
    let back = newest(&projects, &root, cx);
    assert_eq!((back.sha, back.title), (old.sha, old.title));
    assert_eq!(staged(&projects, &root, cx), was_staged);
    projects.read_with(cx, |projects, cx| {
        assert_eq!(projects.read_worktree(&root, cx).unwrap().amended(), None)
    });
}

#[gpui::test]
async fn an_amend_cant_be_undone_once_undo_for_passes_or_after_another_commit(
    cx: &mut TestAppContext,
) {
    let (projects, root) = read(cx).await;
    let offered = |cx: &mut TestAppContext| {
        projects.read_with(cx, |projects, cx| {
            (projects.read_worktree(&root, cx)).is_some_and(|it| it.amended().is_some())
        })
    };
    let amend = |cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| {
            projects.amend(&root, "Amended".into(), cx)
        })
    };
    let wait = |time: Duration, cx: &mut TestAppContext| {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
    };

    amend(cx).await.unwrap();
    wait(UNDO_FOR - Duration::from_secs(1), cx);
    projects.update(cx, |projects, cx| projects.hold_amended(&root, true, cx));
    wait(UNDO_FOR * 8, cx);
    assert!(offered(cx), "it ended while held");
    projects.update(cx, |projects, cx| projects.hold_amended(&root, false, cx));
    wait(UNDO_FOR, cx);
    assert!(!offered(cx));

    // A commit on top of the amended one would go too if the amend were undone.
    amend(cx).await.unwrap();
    assert!(offered(cx));
    let unstaged = projects.read_with(cx, |projects, cx| {
        let files = &projects.changes(&root, cx).unwrap().uncommitted;
        files[0].path.clone()
    });
    projects.update(cx, |projects, cx| {
        projects.set_staged(&root, &unstaged, true, cx).detach()
    });
    let commit = projects.update(cx, |projects, cx| projects.commit(&root, "Next".into(), cx));
    commit.await.unwrap();
    assert!(!offered(cx));
}
