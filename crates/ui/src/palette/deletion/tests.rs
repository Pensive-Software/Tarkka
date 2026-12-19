use model::fixtures::{self, HARBOR};

use super::*;

const ROOT: &str = "~/code/harbor";

/// What the trash deletes on a row of harbor's list, in the window on its main worktree.
fn deletion(projects: &Projects, action: Action) -> Option<Deletion> {
    Deletion::of(projects, Some((HARBOR, Path::new(ROOT))), &action)
}

fn worktree(folder: &str) -> Action {
    Action::Open {
        project: HARBOR,
        worktree: Some(folder.into()),
        new_window: false,
    }
}

fn branch(name: &str) -> Action {
    Action::AddWorktree {
        project: HARBOR,
        folder: "~/code/harbor-worktrees/any".into(),
        checkout: Checkout::Existing(name.to_owned().into()),
        new_window: false,
    }
}

#[gpui::test]
fn a_row_says_what_its_trash_would_discard(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    let loses = |action| {
        let deletion = deletion(&projects, action).expect("a trash");
        deletion.loses.map(|lost| lost.to_string())
    };
    assert_eq!(loses(worktree("~/code/harbor-wt/tooltip-clip")), None);
    assert_eq!(
        loses(worktree("~/code/harbor-wt/settings-search")).as_deref(),
        Some("Discards 3 uncommitted files")
    );
    assert_eq!(
        loses(worktree("~/code/harbor-wt/keymap-export")).as_deref(),
        Some("Discards 1 uncommitted file")
    );
    assert_eq!(loses(branch("fix/crash-on-resize")), None);
    assert_eq!(
        loses(branch("hotfix/1.8.2")).as_deref(),
        Some("Deletes 3 commits that aren't in master")
    );
}

#[test]
fn a_detached_worktree_asks_about_the_commits_no_branch_has() {
    let git = fixtures::FakeGit::with_leftovers();
    let detached = Path::new("~/code/harbor-wt/bisect-1.8");
    let file = [std::path::PathBuf::from("found.md")];
    model::GitBackend::create_file(&git, detached, &file[0]).unwrap();
    model::GitBackend::set_staged(&git, detached, model::Trust::Trusted, &file, true).unwrap();
    model::GitBackend::commit(&git, detached, model::Trust::Trusted, "Found it").unwrap();
    model::GitBackend::create_file(&git, detached, Path::new("notes.md")).unwrap();
    let projects = fixtures::trusting(std::sync::Arc::new(git));
    let deletion = deletion(&projects, worktree("~/code/harbor-wt/bisect-1.8"));
    assert_eq!(
        deletion.expect("a trash").loses.as_deref(),
        Some("Discards 1 uncommitted file and 1 commit no branch has")
    );
}

#[gpui::test]
fn the_worktree_shown_the_main_one_and_the_base_branch_have_no_trash(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    let linked = Path::new("~/code/harbor-wt/tooltip-clip");
    let shown_there = Deletion::of(
        &projects,
        Some((HARBOR, linked)),
        &worktree("~/code/harbor-wt/tooltip-clip"),
    );
    assert_eq!(shown_there, None);
    let main = Action::Open {
        project: HARBOR,
        worktree: None,
        new_window: false,
    };
    assert_eq!(Deletion::of(&projects, Some((HARBOR, linked)), &main), None);
    assert_eq!(deletion(&projects, branch("master")), None);
}

#[gpui::test]
fn a_branch_has_no_trash_until_what_its_base_lacks_is_counted(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    assert_eq!(deletion(&projects, branch("hotfix/1.8.2")), None);
}
