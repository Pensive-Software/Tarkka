use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::fixtures::{FailingRead, FakeGit, TARKKA_ROOT};

/// The sample's newest commit.
const NEWEST: &str = "5e35ea9";

fn read(projects: &Entity<Projects>, cx: &mut TestAppContext) -> CommitRead {
    projects.update(cx, |projects, cx| {
        projects.read_commit(TARKKA_ROOT.as_ref(), NEWEST.into(), cx)
    })
}

/// Git refuses every read after the first, so a second one would fail.
#[gpui::test]
async fn a_commit_is_read_from_git_once(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| Projects::new(git.clone()));
    let first = read(&projects, cx);
    let meanwhile = read(&projects, cx);
    assert!(first.ptr_eq(&meanwhile), "it reads it twice at once");
    assert!(first.await.ready().is_some());
    git.fail(Some(FailingRead::Commit));
    assert!(read(&projects, cx).await.ready().is_some());
}

#[gpui::test]
async fn a_commit_that_couldnt_be_read_is_read_when_asked_again(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::failing(FailingRead::Commit));
    let projects = cx.new(|_| Projects::new(git.clone()));
    assert!(matches!(read(&projects, cx).await, Load::Failed(_)));
    git.fail(None);
    assert!(read(&projects, cx).await.ready().is_some());
}
