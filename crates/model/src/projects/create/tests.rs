use std::sync::Arc;

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    Notices, TrustedRepositories,
    fixtures::{FakeGit, TARKKA_ROOT},
};

fn projects(cx: &mut TestAppContext) -> Entity<Projects> {
    cx.new(|_| {
        let mut projects = Projects::new(Arc::new(FakeGit::default()));
        projects.insert_trusted(TrustedRepositories::default());
        projects
    })
}

#[gpui::test]
async fn a_clone_opens_untrusted(cx: &mut TestAppContext) {
    let projects = projects(cx);
    let path = PathBuf::from("~/Projects/tarkka-copy");
    let clone = projects.update(cx, |projects, cx| {
        projects.clone_repository(TARKKA_ROOT.into(), path.clone(), cx)
    });
    let project = clone.await.unwrap();
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.project(project).unwrap().repository.root, path);
        assert!(projects.untrusted(project));
    });
}

#[gpui::test]
async fn a_new_repository_opens_trusted(cx: &mut TestAppContext) {
    let projects = projects(cx);
    let path = PathBuf::from("~/Projects/lantern-docs");
    let create = projects.update(cx, |projects, cx| projects.create(path.clone(), cx));
    let project = create.await.unwrap();
    projects.read_with(cx, |projects, _| assert!(!projects.untrusted(project)));
}

#[gpui::test]
async fn a_clone_where_a_trusted_repository_was_opens_untrusted(cx: &mut TestAppContext) {
    let path = PathBuf::from("~/Projects/tarkka-copy");
    let projects = cx.new(|_| {
        let mut projects = Projects::new(Arc::new(FakeGit::default()));
        projects.insert_trusted(TrustedRepositories::new([(path.clone(), "the old key")]));
        projects
    });
    let clone = projects.update(cx, |projects, cx| {
        projects.clone_repository(TARKKA_ROOT.into(), path, cx)
    });
    let project = clone.await.unwrap();
    projects.read_with(cx, |projects, _| {
        assert!(projects.untrusted(project));
        assert_eq!(
            projects.trusted_repositories(),
            Some(&TrustedRepositories::default()),
            "the old trust stayed listed"
        );
    });
}

#[gpui::test]
async fn nothing_is_made_before_the_trusted_list_is_read(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let path = PathBuf::from("~/Projects/lantern-docs");
    let create = projects.update(cx, |projects, cx| projects.create(path, cx));
    assert!(create.await.is_err());
    projects.read_with(cx, |projects, _| assert!(projects.projects.is_empty()));
}

#[gpui::test]
async fn a_refused_clone_toasts_unless_a_title_bar_claims_it(cx: &mut TestAppContext) {
    let projects = projects(cx);
    // A sample is already there.
    let refused_clone = |cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| {
            projects.clone_repository(TARKKA_ROOT.into(), TARKKA_ROOT.into(), cx)
        })
    };
    let notices = cx.update(Notices::global);
    let toasts = |cx: &mut TestAppContext| notices.read_with(cx, |it, _| it.toasts().len());

    let claim = projects.read_with(cx, |projects, _| projects.claim_clones());
    assert!(refused_clone(cx).await.is_err());
    assert_eq!(toasts(cx), 0);
    drop(claim);
    assert!(refused_clone(cx).await.is_err());
    assert_eq!(toasts(cx), 1);
    notices.read_with(cx, |notices, _| assert_eq!(notices.held()[0].count, 2));
}
