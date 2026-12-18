//! What the trash on a row of the `worktree:` list deletes, and what that would discard.

use std::path::{Path, PathBuf};

use gpui::SharedString;
use model::{Checkout, Loss, Operation, ProjectId, Projects};

use super::Action;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The linked worktree at `folder`, named as its row is: after its branch.
    Worktree {
        folder: PathBuf,
        name: SharedString,
    },
    Branch(SharedString),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deletion {
    pub project: ProjectId,
    pub target: Target,
    /// What deleting it discards, which its trash asks about first. `None` discards nothing.
    pub loses: Option<SharedString>,
}

impl Deletion {
    /// What the trash deletes on the row that does `action`, in the window that shows `shown`:
    /// a linked worktree other than the one shown, or a local branch other than the base. A
    /// branch has no trash until the commits its base lacks are counted.
    pub(super) fn of(
        projects: &Projects,
        shown: Option<(ProjectId, &Path)>,
        action: &Action,
    ) -> Option<Self> {
        let (project, target, loses) = match action {
            Action::Open {
                project,
                worktree: Some(folder),
                ..
            } => {
                let repository = &projects.project(*project)?.repository;
                let mut worktrees = repository.worktrees.iter();
                let worktree = worktrees.find(|it| &it.path == folder)?;
                if shown? == (*project, folder.as_path()) {
                    return None;
                }
                let name = worktree.branch.clone().unwrap_or("detached".into());
                let at_stake = worktree.at_stake();
                let loses = at_stake.map(|at_stake| format!("Discards {at_stake}").into());
                let folder = folder.clone();
                (project, Target::Worktree { folder, name }, loses)
            }
            Action::AddWorktree {
                project,
                checkout: Checkout::Existing(branch),
                ..
            } => {
                let unmerged = projects.unmerged(*project)?;
                let loses = match (&unmerged.base, unmerged.commits.get(branch)) {
                    (Some(base), _) if base == branch => return None,
                    (Some(_), None) => None,
                    (Some(base), Some(1)) => Some(format!("Deletes 1 commit that isn't in {base}")),
                    (Some(base), Some(commits)) => {
                        Some(format!("Deletes {commits} commits that aren't in {base}"))
                    }
                    (None, _) => Some("Deletes commits no base branch is known to have".into()),
                };
                (
                    project,
                    Target::Branch(branch.clone()),
                    loses.map(Into::into),
                )
            }
            _ => return None,
        };
        Some(Self {
            project: *project,
            target,
            loses,
        })
    }

    /// Whether Git may discard what the row said it would, once the row has asked.
    pub(super) fn loss(&self) -> Loss {
        match self.loses {
            Some(_) => Loss::Accept,
            None => Loss::Refuse,
        }
    }

    /// The Git work that deletes it, which runs once at a time.
    pub(super) fn operation(&self, projects: &Projects) -> Option<Operation> {
        Some(match &self.target {
            Target::Worktree { folder, .. } => Operation::RemoveWorktree {
                folder: folder.clone(),
            },
            Target::Branch(branch) => Operation::DeleteBranch {
                root: projects.project(self.project)?.repository.root.clone(),
                branch: branch.clone(),
            },
        })
    }

    /// Whether Git is deleting it now.
    pub(super) fn running(&self, projects: &Projects) -> bool {
        (self.operation(projects)).is_some_and(|operation| projects.running(&operation))
    }
}

#[cfg(test)]
mod tests {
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
}
