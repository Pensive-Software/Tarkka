use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    SavedPlace,
    fixtures::{FakeGit, FakeReviews},
};

fn projects(backend: &Arc<FakeReviews>, cx: &mut TestAppContext) -> Entity<Projects> {
    cx.new(|cx| {
        let mut projects = Projects::new(Arc::new(FakeGit::default()));
        projects.keep_reviews(backend.clone(), cx);
        projects
    })
}

fn review(text: &str) -> SavedReview {
    SavedReview {
        comments: vec![SavedComment {
            path: "a.rs".into(),
            place: SavedPlace::Outdated("+two\n".into()),
            text: text.into(),
            included: true,
        }],
        files: Vec::new(),
    }
}

/// A page closed and opened again at once reads what closing it wrote.
#[gpui::test(iterations = 20)]
async fn a_review_is_read_after_the_writes_before_it(cx: &mut TestAppContext) {
    let projects = projects(&Arc::default(), cx);
    let read = projects.update(cx, |projects, cx| {
        let (worktree, source) = (PathBuf::from("/a"), Source::Uncommitted);
        let first = review("first");
        let was = first.comments.clone();
        projects
            .keep_review(
                worktree.clone(),
                source.clone(),
                first,
                Vec::new(),
                false,
                cx,
            )
            .detach();
        projects
            .keep_review(
                worktree.clone(),
                source.clone(),
                review("second"),
                was,
                false,
                cx,
            )
            .detach();
        projects.kept_review(worktree, source, cx)
    });
    assert_eq!(read.await.unwrap(), Some(review("second")));
}

#[gpui::test]
fn quitting_waits_for_the_last_write(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeReviews::default());
    let projects = projects(&backend, cx);
    projects.update(cx, |projects, cx| {
        let was = Vec::new();
        projects
            .keep_review(
                "/a".into(),
                Source::Uncommitted,
                review("last"),
                was,
                false,
                cx,
            )
            .detach();
    });
    cx.update(|cx| cx.shutdown());
    let kept = backend.read("/a".as_ref(), &Source::Uncommitted).unwrap();
    assert_eq!(kept, Some(review("last")));
}
