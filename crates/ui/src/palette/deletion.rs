//! What the trash on a row of the `worktree:` or `stash:` list deletes, and what that would
//! discard.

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
    /// The stash with this sha.
    Stash(SharedString),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deletion {
    pub project: ProjectId,
    pub target: Target,
    /// The work deleting it discards, such as uncommitted files and unmerged commits, which its
    /// trash's tooltip says while it asks. `None` when there's none.
    pub loses: Option<SharedString>,
}

impl Deletion {
    /// What the trash deletes on the row that does `action`, in the window that shows `shown`:
    /// a linked worktree other than the one shown, a local branch other than the base, or a
    /// stash. A branch has no trash until the commits its base lacks are counted.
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
            Action::Stashed(_, sha) => (
                &shown?.0,
                Target::Stash(sha.clone()),
                Some("Discards its changes".into()),
            ),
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

    /// The Git work that deletes it, which runs once at a time. `None` for a stash, since the
    /// Changes panel drops it.
    pub(super) fn operation(&self, projects: &Projects) -> Option<Operation> {
        Some(match &self.target {
            Target::Worktree { folder, .. } => Operation::RemoveWorktree {
                folder: folder.clone(),
            },
            Target::Branch(branch) => Operation::DeleteBranch {
                root: projects.project(self.project)?.repository.root.clone(),
                branch: branch.clone(),
            },
            Target::Stash(_) => return None,
        })
    }

    /// Whether Git is deleting it now.
    pub(super) fn running(&self, projects: &Projects) -> bool {
        (self.operation(projects)).is_some_and(|operation| projects.running(&operation))
    }
}

#[cfg(test)]
mod tests;
