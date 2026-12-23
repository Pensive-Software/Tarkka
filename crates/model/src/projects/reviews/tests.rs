use std::{path::Path, time::SystemTime};

use anyhow::bail;
use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    Notices, SavedPlace,
    fixtures::{FakeGit, FakeReviews},
};

fn projects(backend: Arc<dyn ReviewBackend>, cx: &mut TestAppContext) -> Entity<Projects> {
    cx.new(|cx| {
        let mut projects = Projects::new(Arc::new(FakeGit::default()));
        projects.save_reviews_in(backend, cx);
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
    let projects = projects(Arc::new(FakeReviews::default()), cx);
    let read = projects.update(cx, |projects, cx| {
        let (worktree, source) = (PathBuf::from("/a"), Source::Uncommitted);
        let first = review("first");
        let known = first.comments.clone();
        projects
            .save_review(worktree.clone(), source.clone(), first, Vec::new(), cx)
            .detach();
        projects
            .save_review(
                worktree.clone(),
                source.clone(),
                review("second"),
                known,
                cx,
            )
            .detach();
        projects.saved_review(worktree, source, cx)
    });
    assert_eq!(read.await.unwrap(), Some(review("second")));
}

#[gpui::test]
fn quitting_waits_for_the_last_write(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeReviews::default());
    let projects = projects(backend.clone(), cx);
    projects.update(cx, |projects, cx| {
        let known = Vec::new();
        projects
            .save_review("/a".into(), Source::Uncommitted, review("last"), known, cx)
            .detach();
    });
    cx.update(|cx| cx.shutdown());
    let saved = backend.read("/a".as_ref(), &Source::Uncommitted).unwrap();
    assert_eq!(saved, Some(review("last")));
}

/// Reviews on a disk that can be read but not written.
#[derive(Debug)]
struct ReadOnly(FakeReviews);

impl ReviewBackend for ReadOnly {
    fn read(&self, worktree: &Path, source: &Source) -> Result<Option<SavedReview>> {
        self.0.read(worktree, source)
    }

    fn write(&self, _: &Path, _: &Source, _: &SavedReview, _: SystemTime) -> Result<()> {
        bail!("the disk is read-only")
    }

    fn forget_read(&self, then: SystemTime) -> Result<()> {
        self.0.forget_read(then)
    }
}

#[gpui::test]
async fn a_review_whose_date_can_t_be_renewed_is_still_read(cx: &mut TestAppContext) {
    let (worktree, source) = (PathBuf::from("/a"), Source::Uncommitted);
    let backend = FakeReviews::default();
    (backend.write(&worktree, &source, &review("saved"), clock::now())).unwrap();
    let projects = projects(Arc::new(ReadOnly(backend)), cx);
    let read = projects.update(cx, |projects, cx| {
        projects.saved_review(worktree, source, cx)
    });
    assert_eq!(read.await.unwrap(), Some(review("saved")));
    let held = cx.update(|cx| Notices::global(cx).read(cx).held().len());
    assert_eq!(held, 0);
}
