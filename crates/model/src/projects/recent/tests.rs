use std::time::{Duration, SystemTime};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::fixtures::{FakeGit, FakeRecent};

fn remembered(root: &str, worktree: &str, seconds: u64) -> RecentProject {
    RecentProject {
        root: root.into(),
        worktree: worktree.into(),
        opened: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
    }
}

/// Launches with `paths` and `recent`, resolving to the projects and what the window shows,
/// once every project has opened.
async fn launch(
    recent: &Arc<FakeRecent>,
    paths: &[&str],
    cx: &mut TestAppContext,
) -> (Entity<Projects>, Option<(ProjectId, PathBuf)>) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let paths = paths.iter().map(PathBuf::from).collect();
    let shown = projects
        .update(cx, |projects, cx| {
            projects.launch(Some(recent.clone()), paths, cx)
        })
        .await;
    cx.run_until_parked();
    (projects, shown)
}

fn id(projects: &Entity<Projects>, root: &str, cx: &mut TestAppContext) -> ProjectId {
    projects.read_with(cx, |projects, _| {
        let root = Path::new(root);
        projects
            .projects
            .iter()
            .find(|project| project.repository.root == root)
            .unwrap()
            .id
    })
}

fn roots(recent: &FakeRecent) -> Vec<PathBuf> {
    recent
        .read()
        .unwrap()
        .into_iter()
        .map(|project| project.root)
        .collect()
}

#[gpui::test]
async fn a_path_shows_first_and_the_projects_remembered_open_after_it(cx: &mut TestAppContext) {
    let worktree = "~/code/harbor-wt/tooltip-clip";
    let recent = Arc::new(FakeRecent::new(vec![remembered(
        "~/code/harbor",
        worktree,
        200,
    )]));
    let path = "~/code/lantern-wt/thumbnail-manifest";
    let (projects, shown) = launch(&recent, &[path], cx).await;
    let lantern = id(&projects, "~/code/lantern", cx);
    assert_eq!(shown, Some((lantern, path.into())));
    let harbor = id(&projects, "~/code/harbor", cx);
    projects.read_with(cx, |projects, _| {
        let opened = projects.project(harbor).unwrap().last_opened;
        assert_eq!(opened, SystemTime::UNIX_EPOCH + Duration::from_secs(200));
    });
    assert_eq!(
        roots(&recent),
        [PathBuf::from("~/code/lantern"), "~/code/harbor".into()]
    );
}

#[gpui::test]
async fn without_paths_the_worktree_last_shown_shows(cx: &mut TestAppContext) {
    let worktree = "~/code/harbor-wt/tooltip-clip";
    let recent = Arc::new(FakeRecent::new(vec![
        remembered("~/Projects/tarkka", "~/Projects/tarkka", 100),
        remembered("~/code/harbor", worktree, 200),
    ]));
    let (projects, shown) = launch(&recent, &[], cx).await;
    let harbor = id(&projects, "~/code/harbor", cx);
    assert_eq!(shown, Some((harbor, worktree.into())));
    projects.read_with(cx, |projects, _| assert_eq!(projects.projects.len(), 2));
}

#[gpui::test]
async fn a_worktree_that_is_gone_shows_its_root(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::new(vec![remembered(
        "~/code/harbor",
        "~/code/harbor-wt/deleted",
        100,
    )]));
    let (projects, shown) = launch(&recent, &[], cx).await;
    let harbor = id(&projects, "~/code/harbor", cx);
    assert_eq!(shown, Some((harbor, "~/code/harbor".into())));
}

#[gpui::test]
async fn a_project_that_wont_open_is_forgotten_and_the_next_shows(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::new(vec![
        remembered("~/nowhere", "~/nowhere", 300),
        remembered("~/code/harbor", "~/code/harbor", 200),
    ]));
    let (projects, shown) = launch(&recent, &[], cx).await;
    let harbor = id(&projects, "~/code/harbor", cx);
    assert_eq!(shown, Some((harbor, "~/code/harbor".into())));
    assert_eq!(roots(&recent), [PathBuf::from("~/code/harbor")]);
}

#[gpui::test]
async fn nothing_to_open_shows_nothing(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    let (_, shown) = launch(&recent, &["~/nowhere"], cx).await;
    assert_eq!(shown, None);
}

#[gpui::test]
async fn the_worktree_shown_is_remembered_first(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::new(vec![
        remembered("~/Projects/tarkka", "~/Projects/tarkka", 100),
        remembered("~/code/harbor", "~/code/harbor", 200),
    ]));
    let (projects, _) = launch(&recent, &[], cx).await;
    let tarkka = id(&projects, "~/Projects/tarkka", cx);
    let worktree = PathBuf::from("~/Projects/tarkka-wt/palette-scopes");
    projects.update(cx, |projects, cx| {
        projects.shown(tarkka, worktree.clone(), cx)
    });
    cx.run_until_parked();
    let first = recent.read().unwrap().remove(0);
    assert_eq!(
        (first.root, first.worktree),
        ("~/Projects/tarkka".into(), worktree)
    );
    let recent_first = projects.read_with(cx, |projects, _| projects.recent()[0].id);
    assert_eq!(recent_first, tarkka);
}
