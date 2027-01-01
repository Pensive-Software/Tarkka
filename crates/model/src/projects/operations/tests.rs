use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{TrustedRepositories, fixtures};

fn projects(cx: &mut TestAppContext) -> Entity<Projects> {
    cx.new(|_| fixtures::trusting(Arc::default()))
}

#[gpui::test]
async fn a_second_commit_while_one_runs_is_refused(cx: &mut TestAppContext) {
    let projects = projects(cx);
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let (first, second) = projects.update(cx, |projects, cx| {
        let first = projects.commit(&root, "First".into(), Vec::new(), cx);
        (
            first,
            projects.commit(&root, "Second".into(), Vec::new(), cx),
        )
    });
    let refused = second.await.unwrap_err().to_string();
    assert_eq!(refused, "Already committing in ~/Projects/tarkka");
    first.await.unwrap();
    projects.read_with(cx, |projects, cx| {
        let commits = &projects.changes(&root, cx).unwrap().commits;
        assert_eq!(commits[0].title, "First");
        assert!(commits.iter().all(|commit| commit.title != "Second"));
    });
    // The refusal isn't news: the commit running says how it went.
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| assert_eq!(notices.counts(), (0, 0)));
}

#[gpui::test]
async fn one_clone_runs_at_a_time(cx: &mut TestAppContext) {
    let projects = cx.new(|_| {
        let mut projects = Projects::new(Arc::new(fixtures::FakeGit::default()));
        projects.insert_trusted(TrustedRepositories::default());
        projects
    });
    let clone = |name: &str, projects: &mut Projects, cx: &mut Context<Projects>| {
        let path = PathBuf::from("~/Projects").join(name);
        projects.clone_repository(fixtures::TARKKA_ROOT.into(), path, cx)
    };
    let (first, second) = projects.update(cx, |projects, cx| {
        let first = clone("tarkka-copy", projects, cx);
        assert_eq!(projects.cloning().as_deref(), Some("tarkka-copy"));
        (first, clone("tarkka-other", projects, cx))
    });
    let refused = second.await.unwrap_err().to_string();
    assert_eq!(refused, "Already cloning tarkka-copy");
    first.await.unwrap();
    projects.read_with(cx, |projects, _| assert_eq!(projects.cloning(), None));
}

#[gpui::test]
async fn finishing_says_how_it_went_after_the_changes_are_read(cx: &mut TestAppContext) {
    let projects = projects(cx);
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let said = Rc::new(RefCell::new(Vec::new()));
    let ahead = Rc::new(Cell::new(None));
    cx.update(|cx| {
        let (said, ahead) = (said.clone(), ahead.clone());
        cx.subscribe(&projects, move |projects, finished: &Finished, cx| {
            let changes = projects
                .read(cx)
                .changes(Path::new(fixtures::TARKKA_ROOT), cx);
            ahead.set(changes.map(|changes| changes.ahead_of_upstream()));
            said.borrow_mut().push(finished.clone());
        })
        .detach()
    });
    let push = projects.update(cx, |projects, cx| {
        let push = projects.push(&root, cx);
        assert!(projects.running(&Operation::git(&root, GitWork::Push)));
        push
    });
    push.await.unwrap();
    let said = said.borrow();
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].operation, Operation::git(&root, GitWork::Push));
    assert_eq!(said[0].notice.as_ref().unwrap().title, "Pushed");
    assert_eq!(ahead.get(), Some(0));
    projects.read_with(cx, |projects, _| {
        assert!(!projects.running(&Operation::git(&root, GitWork::Push)))
    });
}

/// Git is done by then, and the changes are being read again.
#[gpui::test]
fn work_claimed_only_as_it_ends_doesnt_toast(cx: &mut TestAppContext) {
    let projects = projects(cx);
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let (ended, ends) = oneshot::channel();
    projects.update(cx, |projects, cx| {
        let pushes = |_: &mut Projects, _, cx: &mut Context<Projects>| {
            cx.background_executor().spawn(async move { ends.await? })
        };
        let push = Operation::git(&root, GitWork::Push);
        projects
            .run(push, None, pushes, |()| Says::Done, cx)
            .detach();
    });
    cx.run_until_parked();
    let _claims = projects.read_with(cx, |it, _| it.claim(&root, GitWork::Push));
    ended.send(Ok(())).unwrap();
    cx.run_until_parked();
    projects.read_with(cx, |it, _| {
        assert!(!it.running(&Operation::git(&root, GitWork::Push)));
    });
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| assert!(notices.toasts().is_empty()));
}

#[gpui::test]
async fn a_merge_toasts_what_it_merged(cx: &mut TestAppContext) {
    let projects = projects(cx);
    let merge = Operation::Merge {
        worktree: fixtures::TARKKA_ROOT.into(),
        branch: "work-setup".into(),
    };
    let merged = projects.update(cx, |projects, cx| {
        let merges = |_: &mut Projects, _, _: &mut Context<Projects>| Task::ready(Ok(()));
        projects.run(merge, None, merges, |()| Says::Done, cx)
    });
    merged.await.unwrap();
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| {
        let toasts: Vec<_> = notices.toasts().iter().map(|(_, it)| &it.title).collect();
        assert_eq!(toasts, ["Merged work-setup"]);
    });
}
