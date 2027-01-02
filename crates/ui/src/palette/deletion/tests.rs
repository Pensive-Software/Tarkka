use model::fixtures::{self, HARBOR};

use super::*;

const ROOT: &str = "~/code/harbor";

fn deletion(projects: &Projects, action: Action, cx: &App) -> Option<Deletion> {
    Deletion::of(projects, Some((HARBOR, Path::new(ROOT))), &action, cx)
}

fn worktree(folder: &str) -> Action {
    Action::Emit(PaletteEvent::Open {
        project: HARBOR,
        worktree: Some(folder.into()),
        new_window: false,
    })
}

fn branch(name: &str) -> Action {
    Action::Emit(PaletteEvent::AddWorktree {
        project: HARBOR,
        folder: "~/code/harbor-worktrees/any".into(),
        checkout: Checkout::Existing(name.to_owned().into()),
        new_window: false,
    })
}

#[gpui::test]
fn a_delete_may_lose_work_only_where_theres_some_to_lose(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    let loss = |action| deletion(&projects, action, cx).expect("a trash").loss;
    let (refuse, accept) = (Loss::Refuse, Loss::Accept);
    assert_eq!(loss(worktree("~/code/harbor-wt/tooltip-clip")), refuse);
    assert_eq!(loss(worktree("~/code/harbor-wt/settings-search")), accept);
    assert_eq!(loss(branch("fix/crash-on-resize")), refuse);
    assert_eq!(loss(branch("hotfix/1.8.2")), accept);
}

#[gpui::test]
fn deleting_a_detached_worktree_may_lose_the_commits_no_branch_has(cx: &mut gpui::App) {
    let git = fixtures::FakeGit::with_leftovers();
    let detached = Path::new("~/code/harbor-wt/bisect-1.8");
    let file = [std::path::PathBuf::from("found.md")];
    model::GitBackend::create_file(&git, detached, &file[0]).unwrap();
    model::GitBackend::set_staged(&git, detached, model::Trust::Trusted, &file, true).unwrap();
    model::GitBackend::commit(&git, detached, model::Trust::Trusted, "Found it").unwrap();
    let projects = fixtures::trusting(std::sync::Arc::new(git));
    let deletion = deletion(&projects, worktree("~/code/harbor-wt/bisect-1.8"), cx);
    assert_eq!(deletion.expect("a trash").loss, Loss::Accept);
}

#[gpui::test]
fn the_worktree_shown_the_main_one_and_the_base_branch_have_no_trash(cx: &mut gpui::App) {
    let projects = fixtures::leftover_projects(cx);
    let linked = Path::new("~/code/harbor-wt/tooltip-clip");
    let shown_there = Deletion::of(
        &projects,
        Some((HARBOR, linked)),
        &worktree("~/code/harbor-wt/tooltip-clip"),
        cx,
    );
    assert_eq!(shown_there, None);
    let main = worktree("~/code/harbor");
    assert_eq!(
        Deletion::of(&projects, Some((HARBOR, linked)), &main, cx),
        None
    );
    assert_eq!(deletion(&projects, branch("master"), cx), None);
}

#[gpui::test]
fn a_branch_has_no_trash_until_what_its_base_lacks_is_counted(cx: &mut gpui::App) {
    let projects = fixtures::projects(cx);
    assert_eq!(deletion(&projects, branch("hotfix/1.8.2"), cx), None);
}
