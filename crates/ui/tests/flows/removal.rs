use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::fixtures::{self, HARBOR};

use crate::driver::{App, Key, Window};

/// The branch crumb of harbor's main worktree.
const ROOT_CRUMB: &str = "branch:morgan/ui-scaling";
/// On `fix/tooltip-clip`, which is merged and has nothing uncommitted. The list's third row.
const MERGED: &str = "~/code/harbor-wt/tooltip-clip";
/// On `agent/settings-search`, with uncommitted files and commits master lacks. The second.
const SEARCH: &str = "~/code/harbor-wt/settings-search";

/// How long a deleted worktree's row takes to fold shut.
const FOLDS_IN: Duration = Duration::from_millis(400);

/// Harbor's window on the worktrees agents left behind.
fn harbor(cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::on_fixture(fixtures::leftover_projects, cx);
    let window = app.open(HARBOR);
    (app, window)
}

fn list_worktrees(window: &mut Window) {
    window.press(Key::OpenPalette);
    window.type_text("worktree:");
}

/// Whether harbor still has a worktree at `folder`, and a branch named `branch`.
fn has(app: &App, folder: &str, branch: &str) -> (bool, bool) {
    let repository = app.project_repository(HARBOR);
    let worktree = (repository.worktrees.iter()).any(|it| it.path == Path::new(folder));
    let branch = repository.branches.iter().any(|it| it.name == branch);
    (worktree, branch)
}

#[gpui::test]
fn a_merged_worktree_goes_at_once_with_its_branch_and_the_list_stays_open(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    assert_eq!(has(&app, MERGED, "fix/tooltip-clip"), (false, false));
    // The list shows it going, so nothing toasts.
    assert!(!window.shows("toast"));
    assert!(window.shows("palette"));
}

#[gpui::test]
fn a_worktree_with_uncommitted_files_asks_and_goes_on_enter(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (true, true));

    // Esc takes the question back and leaves the palette open, so Enter would switch.
    window.press(Key::Dismiss);
    assert!(window.shows("palette"));

    window.press(Key::DeleteRow);
    window.press(Key::Confirm);
    // Its branch has commits master lacks, so it stays.
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (false, true));
    assert!(!window.shows("toast"));
    assert!(window.shows(ROOT_CRUMB), "Enter switched worktree");
}

#[gpui::test]
fn a_deleted_worktrees_row_folds_shut_and_the_branch_it_kept_opens_below(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    list_worktrees(&mut window);
    let before = window.count("palette-entry-");

    window.press(Key::Down);
    window.press(Key::DeleteRow);
    window.press(Key::Confirm);
    // Its row stays where it was while it folds shut, and the branch it kept opens below.
    assert_eq!(window.count("palette-entry-"), before + 1);

    window.wait(FOLDS_IN);
    assert_eq!(window.count("palette-entry-"), before);
    assert!(window.shows("palette-row:agent/settings-search"));
}

#[gpui::test]
fn moving_off_a_row_that_asks_takes_the_question_back(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    for key in [Key::Down, Key::DeleteRow, Key::Down, Key::Up, Key::Confirm] {
        window.press(key);
    }
    // Enter switched to it, as on any row.
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (true, true));
    assert!(window.shows("branch:agent/settings-search"));
}

#[gpui::test]
fn a_click_off_the_question_only_takes_it_back(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    // On the row that asks, then on the one below it.
    for row in ["palette-entry-1", "palette-entry-2"] {
        window.press(Key::DeleteRow);
        window.click_start(row);
        assert!(window.shows(ROOT_CRUMB), "clicking {row}");
        assert!(window.shows("palette"));
    }

    // With the question taken back, a click opens the row as usual.
    window.click_start("palette-entry-1");
    assert!(window.shows("branch:agent/settings-search"));
    assert_eq!(has(&app, SEARCH, "agent/settings-search"), (true, true));
}

#[gpui::test]
fn enter_is_no_answer_once_the_row_that_asked_is_gone(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::DeleteRow);

    // Another window deletes it first, so the merged worktree takes its row.
    let mut other = app.open(HARBOR);
    list_worktrees(&mut other);
    other.press(Key::Down);
    other.press(Key::DeleteRow);
    other.press(Key::Confirm);
    assert!(!has(&app, SEARCH, "agent/settings-search").0);

    window.press(Key::Confirm);
    assert_eq!(has(&app, MERGED, "fix/tooltip-clip"), (true, true));
    assert!(
        window.shows("branch:fix/tooltip-clip"),
        "Enter didn't switch"
    );
}

#[gpui::test]
fn deleting_in_an_untrusted_repository_asks_for_trust(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor(cx);
    app.trust_none();
    // Not now, so the palette opens.
    window.press(Key::Dismiss);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    assert!(window.shows("trust-repository"));
    assert_eq!(has(&app, MERGED, "fix/tooltip-clip"), (true, true));
}

#[gpui::test]
fn a_window_on_a_worktree_that_is_deleted_moves_to_the_main_one(cx: &mut TestAppContext) {
    let (mut app, mut window) = harbor(cx);
    list_worktrees(&mut window);
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::Confirm);
    assert!(window.shows("branch:fix/tooltip-clip"));

    // As another window's list deletes it.
    let mut other = app.open(HARBOR);
    list_worktrees(&mut other);
    other.press(Key::Down);
    other.press(Key::Down);
    other.press(Key::DeleteRow);
    assert!(window.shows(ROOT_CRUMB));
    assert!(window.shows("toast:Worktree deleted"));
}
