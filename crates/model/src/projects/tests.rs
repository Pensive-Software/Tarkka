use std::{cell::Cell, rc::Rc};

use gpui::TestAppContext;

use super::*;
use crate::{
    FileKey, Notices, Source,
    fixtures::{self, FakeGit},
};

#[gpui::test]
fn a_checked_out_branch_shows_once_as_its_worktree(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let work = projects.work();
    let scopes: Vec<_> = work
        .iter()
        .filter(|work| work.name == "feat/palette-scopes")
        .collect();
    assert_eq!(scopes.len(), 1);
    assert!(matches!(scopes[0].kind, WorkKind::Linked(_)));
}

#[test]
fn ages_count_from_now_not_from_when_a_project_opened() {
    let mut projects = Projects::new(Arc::new(FakeGit::default()));
    let opened = SystemTime::UNIX_EPOCH;
    let repository = Repository {
        root: "~/code/old".into(),
        worktrees: vec![Worktree {
            path: "~/code/old".into(),
            head: Head::Branch("main".into()),
            last_change: opened,
            uncommitted: 0,
            commits_only_here: 0,
        }],
        ..Repository::default()
    };
    projects.add(repository, opened);
    let day = Duration::from_secs(24 * 60 * 60);
    assert!(projects.now() > opened + day);
    assert!(projects.active(day).is_empty());
}

#[gpui::test]
fn active_leaves_out_work_older_than_the_window(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    let week = Duration::from_secs(7 * 24 * 60 * 60);
    let active = projects.active(week);
    assert!(active.iter().all(|work| work.name != "hotfix/1.8.2"));
    assert!(active.iter().any(|work| work.name == "feat/palette-scopes"));
}

#[gpui::test]
async fn open_reads_the_repository_and_keeps_one_project_per_root(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let mut opened = Vec::new();
    for path in ["~/code/harbor", "~/code/harbor-wt/tooltip-clip"] {
        let open = projects.update(cx, |projects, cx| projects.open(path.into(), cx));
        let (project, _) = open.await.unwrap();
        opened.push(project);
    }
    assert_eq!(opened, [ProjectId(0), ProjectId(0)]);
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.projects.len(), 1);
        assert_eq!(
            projects.current_branch(ProjectId(0)).unwrap(),
            "morgan/ui-scaling"
        );
    });
}

#[gpui::test]
async fn refresh_reads_the_repository_but_leaves_when_it_was_opened(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let opened = SystemTime::UNIX_EPOCH;
    // As it was before a branch was checked out in a terminal.
    let before = Repository {
        root: root.clone(),
        worktrees: Vec::new(),
        ..Repository::default()
    };
    let project = projects.update(cx, |projects, _| projects.add(before, opened));
    projects.update(cx, |projects, cx| projects.refresh(project, root, cx));
    cx.run_until_parked();
    projects.read_with(cx, |projects, _| {
        assert_eq!(
            projects.current_branch(project).unwrap(),
            "feat/command-palette"
        );
        assert_eq!(projects.project(project).unwrap().last_opened, opened);
        assert!(projects.themes(project).is_some());
    });
}

#[gpui::test]
async fn open_fails_outside_any_repository_and_reports_it(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let open = projects.update(cx, |projects, cx| projects.open("~/nowhere".into(), cx));
    assert!(open.await.is_err());
    projects.read_with(cx, |projects, _| assert!(projects.projects.is_empty()));
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| {
        let held = notices.held();
        assert_eq!(held.len(), 1);
        // FakeGit has no such repository, which is a gap in the samples, not a Git failure.
        assert_eq!(held[0].notice.origin, Origin::Fixture);
    });
}

/// How many times `entity` notifies its observers from now on.
fn notifications<T: 'static>(entity: &Entity<T>, cx: &mut TestAppContext) -> Rc<Cell<usize>> {
    let count = Rc::new(Cell::new(0));
    let counted = count.clone();
    cx.update(|cx| cx.observe(entity, move |_, _| counted.set(counted.get() + 1)))
        .detach();
    count
}

#[gpui::test]
async fn a_save_redraws_only_the_views_on_its_worktree(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    let [tarkka, harbor] = [fixtures::TARKKA_ROOT, fixtures::HARBOR_ROOT]
        .map(|root| projects.update(cx, |projects, cx| projects.worktree(Path::new(root), cx)));
    let key = FileKey {
        source: Source::Uncommitted,
        path: "crates/theme/src/colors.rs".into(),
    };
    let opened = projects
        .update(cx, |projects, cx| {
            projects.open_document(fixtures::TARKKA_ROOT.into(), key, cx)
        })
        .await;
    cx.run_until_parked();
    let notified = [&tarkka, &harbor].map(|worktree| notifications(worktree, cx));
    let projects_notified = notifications(&projects, cx);

    let saved = opened.document().unwrap().update(cx, |document, cx| {
        document.edit(0..0, "// typed\n", cx);
        document.saved(cx)
    });
    assert!(saved.await);
    cx.run_until_parked();
    assert!(notified[0].get() > 0, "the save didn't reread its worktree");
    assert_eq!(notified[1].get(), 0);
    assert_eq!(projects_notified.get(), 0);
}

#[gpui::test]
fn a_listing_that_finishes_after_a_newer_one_started_is_dropped(cx: &mut gpui::App) {
    let mut projects = Projects::new(Arc::new(FakeGit::default()));
    let root = Path::new(fixtures::TARKKA_ROOT);
    let start = |projects: &mut Projects, cx: &mut gpui::App| {
        projects.update_worktree(root, cx, |state, _| state.file_reads.advance())
    };
    let older = start(&mut projects, cx);
    let newer = start(&mut projects, cx);
    projects.finish_listing(
        root,
        newer,
        fixtures::worktree_files(),
        Default::default(),
        cx,
    );
    projects.finish_listing(
        root,
        older,
        WorktreeFiles::default(),
        Default::default(),
        cx,
    );
    let files = projects.read_worktree(root, cx).unwrap().files().unwrap();
    assert_eq!(**files, fixtures::worktree_files());
}
