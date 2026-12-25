use std::path::Path;

use gpui::{AppContext as _, TestAppContext};

use super::*;
use crate::{
    GitBackend as _, Staging,
    fixtures::{self, FailingRead, FakeGit},
};

#[gpui::test]
fn a_read_that_finishes_after_a_newer_one_started_is_dropped(cx: &mut App) {
    let mut projects = Projects::new(Arc::new(FakeGit::default()));
    let root = Path::new(fixtures::TARKKA_ROOT);
    let oldest = projects.start_read(root, cx);
    let older = projects.start_read(root, cx);
    let newer = projects.start_read(root, cx);
    let mut staged = fixtures::changes();
    staged.set_all_staged(true);

    let failed = Load::Failed("fatal: unable to read tree".into());
    assert!(!projects.finish_read(root, oldest, failed, cx));
    assert!(
        projects
            .read_worktree(root, cx)
            .unwrap()
            .changes_load()
            .is_none()
    );
    assert!(projects.finish_read(root, newer, Load::Ready(staged), cx));
    let unstaged = Load::Ready(fixtures::changes());
    assert!(!projects.finish_read(root, older, unstaged, cx));
    let cached = projects.changes(root, cx).unwrap();
    assert_eq!(cached.staging(), Staging::Staged);
}

#[gpui::test]
fn a_read_that_fails_after_changes_were_read_keeps_them(cx: &mut App) {
    let mut projects = Projects::new(Arc::new(FakeGit::default()));
    let root = Path::new(fixtures::TARKKA_ROOT);
    let first = projects.start_read(root, cx);
    assert!(projects.finish_read(root, first, Load::Ready(fixtures::changes()), cx));

    let again = projects.start_read(root, cx);
    let failed = Load::Failed("fatal: index file corrupt".into());
    assert!(!projects.finish_read(root, again, failed, cx));
    let load = projects.read_worktree(root, cx).unwrap().changes_load();
    assert!(matches!(load, Some(Load::Ready(_))));
}

#[gpui::test]
async fn a_failed_read_says_why_and_reading_again_loads(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::failing(FailingRead::Changes));
    let projects = cx.new(|_| Projects::new(git.clone()));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let read = |cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
    };
    let load = |cx: &mut TestAppContext| {
        projects.read_with(cx, |projects, cx| {
            projects.read_worktree(&root, cx)?.changes_load().cloned()
        })
    };

    let first = read(cx);
    assert!(matches!(load(cx), Some(Load::Loading)));
    assert!(first.await.is_err());
    let Some(Load::Failed(why)) = load(cx) else {
        panic!("the failed read isn't kept");
    };
    assert!(why.contains("unable to read tree"), "{why}");

    git.fail(None);
    let again = read(cx);
    assert!(matches!(load(cx), Some(Load::Loading)));
    again.await.unwrap();
    assert!(matches!(load(cx), Some(Load::Ready(_))));
}

#[gpui::test]
async fn asking_for_more_earlier_commits_reads_again_but_fewer_doesnt(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let earlier = |count, cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| {
            projects.set_earlier(root.clone(), count, cx)
        });
        cx.run_until_parked();
        projects.read_with(cx, |projects, cx| {
            projects
                .changes(&root, cx)
                .map(|changes| changes.earlier.len())
        })
    };
    assert_eq!(earlier(2, cx), None, "nothing reads before the changes do");
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx));
    read.await.unwrap();
    assert_eq!(earlier(2, cx), Some(2));
    let all = earlier(usize::MAX, cx).unwrap();
    assert!(all > 2);
    assert_eq!(earlier(2, cx), Some(all));
}

#[gpui::test]
async fn changes_are_read_against_the_base_the_project_file_names_and_warns_once_when_it_lacks_it(
    cx: &mut TestAppContext,
) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| Projects::new(git.clone()));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let open = projects.update(cx, |projects, cx| projects.open(root.clone(), cx));
    open.await.unwrap();
    let read = |base: &str, cx: &mut TestAppContext| {
        let file = format!("base_branch = \"{base}\"\n");
        git.write_file(&root, Path::new(PROJECT_FILE), file.as_bytes())
            .unwrap();
        projects.update(cx, |projects, cx| {
            projects.read_changes(root.clone(), cx).detach();
        });
        cx.run_until_parked();
        projects.read_with(cx, |projects, cx| {
            let base = projects.changes(&root, cx).unwrap().base.clone();
            base.map(|base| base.branch.to_string())
        })
    };
    let warnings = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let notices = Notices::global(cx);
            let held = notices.read(cx).held();
            held.iter().map(|held| held.count).collect::<Vec<_>>()
        })
    };
    assert_eq!(
        read("feat/command-palette", cx),
        None,
        "checked out, so it's the base"
    );
    assert!(warnings(cx).is_empty());
    assert_eq!(read("no-such-branch", cx).as_deref(), Some("master"));
    read("no-such-branch", cx);
    assert_eq!(
        warnings(cx),
        [1],
        "a read that finds it again doesn't warn again"
    );
}

#[gpui::test]
async fn a_project_file_that_doesnt_parse_warns_and_changes_still_read(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| Projects::new(git.clone()));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    git.write_file(&root, Path::new(PROJECT_FILE), b"base_branch = dev\n")
        .unwrap();
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx));
    read.await.unwrap();
    projects.read_with(cx, |projects, cx| {
        let base = projects.changes(&root, cx).unwrap().base.as_ref().unwrap();
        assert_eq!(base.branch, "master");
    });
    cx.update(|cx| {
        let notices = Notices::global(cx);
        let held = notices.read(cx).held();
        let held: Vec<_> = held
            .iter()
            .map(|held| (held.notice.severity, held.notice.origin))
            .collect();
        assert_eq!(held, [(Severity::Warning, Origin::Config)]);
    });
}

#[gpui::test]
async fn hiding_merges_reads_the_earlier_commits_again_without_them(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let open = projects.update(cx, |projects, cx| projects.open(root.clone(), cx));
    let project = open.await.unwrap();
    projects.update(cx, |projects, cx| {
        projects.set_earlier(root.clone(), usize::MAX, cx)
    });
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx));
    read.await.unwrap();
    let merges = |shown, cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| {
            projects.set_merges_shown(project, shown, cx)
        });
        cx.run_until_parked();
        projects.read_with(cx, |projects, cx| {
            let earlier = &projects.changes(&root, cx).unwrap().earlier;
            (earlier.len(), earlier.iter().filter(|it| it.merge).count())
        })
    };
    let (all, merged) = merges(true, cx);
    assert!(merged > 0, "the sample's base has merges");
    assert_eq!(merges(false, cx), (all - merged, 0));
    assert_eq!(merges(true, cx), (all, merged));
}

#[gpui::test]
async fn a_base_picked_while_the_first_read_runs_is_read_against(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let open = projects.update(cx, |projects, cx| projects.open(root.clone(), cx));
    let project = open.await.unwrap();
    projects.update(cx, |projects, cx| {
        projects.read_changes(root.clone(), cx).detach();
        // Checked out in the root, so it has no base of its own.
        projects.set_base_branch(project, Some("feat/command-palette".into()), cx);
    });
    cx.run_until_parked();
    projects.read_with(cx, |projects, cx| {
        assert!(projects.changes(&root, cx).unwrap().base.is_none());
    });
}
