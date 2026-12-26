use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::fixtures::{self, FakeGit};

async fn read(cx: &mut TestAppContext) -> (Entity<Projects>, PathBuf) {
    let projects = cx.new(|_| fixtures::trusting(Arc::new(FakeGit::default())));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    (projects, root)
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
            projects.amend(&root, "Amended".into(), Vec::new(), cx)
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
        projects.set_staged(&root, &unstaged, true, cx)
    });
    let commit = projects.update(cx, |projects, cx| {
        projects.commit(&root, "Next".into(), Vec::new(), cx)
    });
    commit.await.unwrap();
    assert!(!offered(cx));
}
