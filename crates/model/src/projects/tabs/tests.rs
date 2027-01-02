use std::{path::PathBuf, sync::Arc};

use anyhow::{Result, bail};
use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    Loss, OpenTab, ProjectId, RecentProject, TabRow,
    fixtures::{FakeGit, FakeRecent},
};

const ROOT: &str = "~/code/harbor";
/// On a merged branch with nothing uncommitted, so it's deleted unasked.
const LINKED: &str = "~/code/harbor-wt/tooltip-clip";

fn open(file: &str) -> OpenTabs {
    OpenTabs {
        first: TabRow {
            tabs: vec![OpenTab::File(file.into())],
            selected: Some(0),
            ..TabRow::default()
        },
        ..OpenTabs::default()
    }
}

/// Launches with harbor's root on the command line, resolving to its project.
async fn launch(
    backend: Arc<dyn RecentBackend>,
    cx: &mut TestAppContext,
) -> (Entity<Projects>, ProjectId) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let launching = projects.update(cx, |projects, cx| {
        projects.launch(Some(backend), vec![ROOT.into()], cx)
    });
    let (project, _) = launching.await.expect("harbor opens");
    (projects, project)
}

fn remembered(
    projects: &Entity<Projects>,
    worktree: &str,
    cx: &mut TestAppContext,
) -> Option<OpenTabs> {
    projects.read_with(cx, |projects, _| {
        projects.remembered_tabs(Path::new(worktree)).cloned()
    })
}

#[gpui::test]
async fn the_next_launch_has_each_worktrees_last_tabs(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    let (projects, _) = launch(recent.clone(), cx).await;
    projects.update(cx, |projects, cx| {
        for (worktree, file) in [(ROOT, "a.rs"), (LINKED, "b.rs"), (ROOT, "c.rs")] {
            projects.remember_tabs(Path::new(worktree), open(file), cx);
        }
    });
    cx.run_until_parked();

    let (projects, _) = launch(recent, cx).await;
    assert_eq!(remembered(&projects, ROOT, cx), Some(open("c.rs")));
    assert_eq!(remembered(&projects, LINKED, cx), Some(open("b.rs")));
}

#[gpui::test]
fn a_worktree_opens_afresh_until_files_are_left_open_or_all_closed(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let left = |unpicked| OpenTabs {
        unpicked,
        ..OpenTabs::default()
    };
    projects.update(cx, |projects, cx| {
        let root = Path::new(ROOT);
        assert!(projects.opens_afresh(root));
        for (tabs, afresh) in [
            (left(Unpicked::Nothing), true),
            (left(Unpicked::ClosedAll), false),
            (open("a.rs"), false),
        ] {
            projects.remember_tabs(root, tabs.clone(), cx);
            assert_eq!(projects.opens_afresh(root), afresh, "{tabs:?}");
        }
    });
}

#[gpui::test]
async fn deleting_a_worktree_forgets_its_tabs(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::default());
    let (projects, project) = launch(recent.clone(), cx).await;
    let removing = projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(crate::fixtures::trusted(), cx);
        projects.remember_tabs(Path::new(LINKED), open("a.rs"), cx);
        projects.remove_worktree(project, Path::new(ROOT), LINKED.into(), Loss::Accept, cx)
    });
    removing.await.unwrap();
    cx.run_until_parked();
    assert_eq!(remembered(&projects, LINKED, cx), None);
    assert_eq!(recent.read_tabs().unwrap(), []);
}

/// Remembers harbor, in files where the tabs can't be read.
#[derive(Debug)]
struct UnreadableTabs;

impl RecentBackend for UnreadableTabs {
    fn read(&self) -> Result<Vec<RecentProject>> {
        Ok(vec![RecentProject {
            root: ROOT.into(),
            worktree: PathBuf::from(LINKED),
            opened: std::time::SystemTime::UNIX_EPOCH,
        }])
    }

    fn write(&self, _: &[RecentProject]) -> Result<()> {
        Ok(())
    }

    fn read_tabs(&self) -> Result<Vec<WorktreeTabs>> {
        bail!("expected a value")
    }

    fn write_tabs(&self, _: &[WorktreeTabs]) -> Result<()> {
        Ok(())
    }
}

#[gpui::test]
async fn the_last_project_opens_when_the_tabs_cant_be_read(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let launching = projects.update(cx, |projects, cx| {
        projects.launch(Some(Arc::new(UnreadableTabs)), Vec::new(), cx)
    });
    let (_, worktree) = launching.await.expect("harbor opens");
    assert_eq!(worktree, Path::new(LINKED));
    assert_eq!(remembered(&projects, LINKED, cx), None);
}
