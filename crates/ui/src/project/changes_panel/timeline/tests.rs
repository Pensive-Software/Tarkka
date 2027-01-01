use std::{cell::RefCell, rc::Rc};

use gpui::{Entity, TestAppContext, VisualTestContext};
use model::fixtures::{self, FailingRead, FakeGit, TARKKA_ROOT};

use super::*;
use crate::test_support::{allow_whole_window, project_window_on};

/// What `changes` show with nothing open but the commits in `history`.
fn inputs(changes: &Arc<Changes>, history: Option<Arc<History>>) -> TimelineInputs {
    TimelineInputs {
        changes: changes.clone(),
        shows_stashed: false,
        discarded: Vec::new(),
        amended: None,
        reverted: None,
        merges: true,
        layout: FileLayout::Flat,
        reading: None,
        toggled: HashMap::new(),
        uncommitted_open: false,
        history,
        found: None,
        open_commit: None,
    }
}

#[test]
fn hidden_merges_leave_the_timeline_and_origin_stays_where_pushed_work_starts() {
    let mut changes = fixtures::changes();
    // A pushed merge of the base, under the unpushed commits.
    let mut merge = changes.commits[2].clone();
    (merge.sha, merge.merge) = ("9c4e1a7".into(), true);
    changes.commits.insert(2, merge);
    let every = changes.commits.iter().chain(&changes.earlier).cloned();
    let history = Arc::new(History::new(every.collect()));
    let changes = Arc::new(changes);
    let rows = |merges| -> Vec<SharedString> {
        let inputs = TimelineInputs {
            merges,
            ..inputs(&changes, Some(history.clone()))
        };
        let items = timeline_items(&changes, &inputs);
        let rows = items.into_iter().filter_map(|item| match item {
            Item::Origin => Some("origin".into()),
            Item::Commit { sha, .. } => Some(sha),
            _ => None,
        });
        rows.collect()
    };
    let is_merge = |sha: &SharedString| changes.commit(sha).is_some_and(|it| it.merge);
    let shown = rows(true);
    assert_eq!(shown[2..4], ["origin", "9c4e1a7"]);
    let mut without = shown;
    without.retain(|sha| !is_merge(sha));
    assert_eq!(rows(false), without);
}

#[test]
fn a_branch_cut_off_goes_on_under_the_button() {
    let mut changes = fixtures::changes();
    let every: Vec<_> = (changes.commits.iter())
        .chain(&changes.earlier)
        .cloned()
        .collect();
    let history = Arc::new(History::new(every.clone()));
    changes.earlier.clear();
    changes.cut_off = true;
    let changes = Arc::new(changes);
    let rows = |history| -> Vec<SharedString> {
        let items = timeline_items(&changes, &inputs(&changes, history));
        let rows = items.into_iter().filter_map(|item| match item {
            Item::Commit { sha, .. } => Some(sha),
            Item::ExpandToggle => Some("button".into()),
            _ => None,
        });
        rows.collect()
    };
    let mut expected: Vec<_> = every.into_iter().map(|commit| commit.sha).collect();
    expected.insert(changes.commits.len(), "button".into());
    assert_eq!(rows(Some(history)), expected);
    assert_eq!(rows(None), expected[..=changes.commits.len()]);
}

/// How many rows of files show.
#[derive(Debug, PartialEq)]
struct FileRows {
    uncommitted: usize,
    /// Under the open commit, if there's one.
    committed: Option<usize>,
}

impl FileRows {
    fn shown(panel: &Entity<ChangesPanel>, cx: &mut VisualTestContext) -> Self {
        panel.update_in(cx, |panel, window, cx| {
            let changes = panel.worktree.changes(cx);
            panel.update_timeline(&changes, window, cx);
            let items = &panel.timeline.items;
            let count = |is: fn(&Item) -> bool| items.iter().filter(|item| is(item)).count();
            let open = count(|item| matches!(item, Item::Commit { open: true, .. })) > 0;
            Self {
                uncommitted: count(|item| matches!(item, Item::UncommittedFile(_))),
                committed: open.then(|| count(|item| matches!(item, Item::CommitFile { .. }))),
            }
        })
    }

    /// With the uncommitted files folded.
    fn only_under_a_commit(files: usize) -> Self {
        Self {
            uncommitted: 0,
            committed: Some(files),
        }
    }
}

/// The Changes panel on the tarkka sample, and its commits, newest first.
async fn panel_on(
    git: FakeGit,
    cx: &mut TestAppContext,
) -> (Entity<ChangesPanel>, Vec<Commit>, &mut VisualTestContext) {
    allow_whole_window();
    let (view, _, _, cx) = project_window_on(git, TARKKA_ROOT, cx).await;
    let panel = view.read_with(cx, |view, _| view.changes_panel.clone());
    let commits = panel.read_with(cx, |panel, cx| panel.worktree.changes(cx).commits.clone());
    (panel, commits, cx)
}

fn toggle(panel: &Entity<ChangesPanel>, commit: &Commit, cx: &mut VisualTestContext) {
    panel.update(cx, |panel, cx| panel.toggle_commit(commit.sha.clone(), cx));
}

#[gpui::test]
async fn a_commit_opens_with_its_files_all_at_once(cx: &mut TestAppContext) {
    let (panel, commits, cx) = panel_on(FakeGit::default(), cx).await;
    let before = FileRows::shown(&panel, cx);
    assert!(before.uncommitted > 0);
    toggle(&panel, &commits[0], cx);
    assert_eq!(
        FileRows::shown(&panel, cx),
        before,
        "it moved before the files were read"
    );
    cx.run_until_parked();
    let files = fixtures::commit_files(&commits[0].sha).len();
    assert_eq!(
        FileRows::shown(&panel, cx),
        FileRows::only_under_a_commit(files)
    );
}

#[gpui::test]
async fn a_commit_doesnt_open_once_another_is_picked(cx: &mut TestAppContext) {
    let (panel, commits, cx) = panel_on(FakeGit::default(), cx).await;
    let opened = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.observe(&panel, move |panel, cx| {
            opened
                .borrow_mut()
                .extend(panel.read(cx).open_commit.clone())
        })
        .detach();
    });
    toggle(&panel, &commits[0], cx);
    toggle(&panel, &commits[1], cx);
    cx.run_until_parked();
    let opened = opened.borrow();
    assert!(!opened.is_empty() && opened.iter().all(|sha| *sha == commits[1].sha));
}

#[gpui::test]
async fn a_commit_that_couldnt_be_read_opens_without_files(cx: &mut TestAppContext) {
    let (panel, commits, cx) = panel_on(FakeGit::failing(FailingRead::Commit), cx).await;
    toggle(&panel, &commits[0], cx);
    cx.run_until_parked();
    assert_eq!(
        FileRows::shown(&panel, cx),
        FileRows::only_under_a_commit(0)
    );
}
