//! Rows deleted from the worktree list, kept a moment after Git deletes what they name so they
//! fold shut, and the branch a deleted worktree leaves behind, which opens into the list.

use model::{Branch, Operation, Project, ProjectId, Projects, Worktree};

use super::deletion::{Deletion, Target};

/// A deleted row, as it showed before Git deleted what it names.
pub(crate) struct Leaving {
    project: ProjectId,
    operation: Operation,
    row: Gone,
    /// Whether it has folded shut, after which only the branch it left behind is still arriving.
    folded: bool,
}

enum Gone {
    Worktree(Worktree),
    /// A local branch, and where it was among the repository's branches.
    Branch(Branch, usize),
}

impl Leaving {
    /// The row `deletion` deletes, as it shows now. `None` for a stash, since the palette closes
    /// on dropping it.
    pub fn of(projects: &Projects, deletion: &Deletion) -> Option<Self> {
        let repository = &projects.project(deletion.project)?.repository;
        let row = match &deletion.target {
            Target::Worktree { folder, .. } => {
                let mut worktrees = repository.worktrees.iter();
                Gone::Worktree(worktrees.find(|it| &it.path == folder)?.clone())
            }
            Target::Branch(name) => {
                let mut branches = repository.branches.iter();
                let at = branches.position(|it| &it.name == name)?;
                Gone::Branch(repository.branches[at].clone(), at)
            }
            Target::Stash(_) => return None,
        };
        Some(Self {
            project: deletion.project,
            operation: deletion.operation(projects)?,
            row,
            folded: false,
        })
    }

    /// Whether it's the row `operation` deletes.
    pub fn deletes(&self, operation: &Operation) -> bool {
        &self.operation == operation
    }

    /// Done folding shut, so it's no longer listed.
    pub fn fold(&mut self) {
        self.folded = true;
    }

    /// The worktree folding shut in `project`'s list, once Git has deleted it.
    pub fn worktree(&self, project: &Project) -> Option<&Worktree> {
        match &self.row {
            Gone::Worktree(worktree) if self.folding(project) && !listed(worktree, project) => {
                Some(worktree)
            }
            _ => None,
        }
    }

    /// The local branch folding shut in `project`'s list once Git has deleted it, and where it
    /// was among the repository's branches.
    pub fn branch(&self, project: &Project) -> Option<(&Branch, usize)> {
        let branches = &project.repository.branches;
        match &self.row {
            Gone::Branch(branch, at) if self.folding(project) => {
                let gone = !branches.iter().any(|it| it.name == branch.name);
                gone.then_some((branch, *at))
            }
            _ => None,
        }
    }

    /// The branch a deleted worktree had checked out, which opens into `project`'s list of
    /// branches without a worktree when Git keeps it.
    pub fn left_behind(&self, project: &Project) -> Option<&str> {
        match &self.row {
            Gone::Worktree(worktree) if self.project == project.id => {
                let gone = !listed(worktree, project);
                worktree.head.held().filter(|_| gone).map(AsRef::as_ref)
            }
            _ => None,
        }
    }

    fn folding(&self, project: &Project) -> bool {
        self.project == project.id && !self.folded
    }
}

fn listed(worktree: &Worktree, project: &Project) -> bool {
    let mut worktrees = project.repository.worktrees.iter();
    worktrees.any(|it| it.path == worktree.path)
}
