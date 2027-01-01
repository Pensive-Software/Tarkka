//! Deleting a project's worktrees and branches, and reading which branches its base has merged.

mod processes;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, ensure};
use gpui::{App, Context, SharedString, Task};

use processes::end_processes_in;

use super::{Operation, ProjectId, Projects, Worktree, operations::Says, writes::Touches};
use crate::{GitBackend, Loss, ProjectFile, Unmerged};

impl Projects {
    /// The commits the base lacks of each of `project`'s branches, once read.
    pub fn unmerged(&self, project: ProjectId) -> Option<&Arc<Unmerged>> {
        self.project_state(project)?.unmerged.as_ref()
    }

    /// Counts the commits the base lacks of each of `project`'s branches, against the base branch
    /// picked for the project, else the one its project file names.
    pub fn read_unmerged(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.root(project) else {
            return Task::ready(Ok(()));
        };
        let chosen = self.chosen_base(project);
        let read = self.call_git(
            &root,
            "Couldn't compare the branches with the base",
            move |git, root, trust| {
                git.unmerged(root, trust, named_base(chosen, git, root).as_deref())
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let unmerged = read.await?;
            this.update(cx, |this, cx| {
                this.project_state_mut(project).unmerged = Some(Arc::new(unmerged));
                cx.notify();
            })
        })
    }

    /// Counts them again when something has asked for them before, since a commit, a fetch or a
    /// new base moves them.
    pub(super) fn reread_unmerged(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if self.unmerged(project).is_some() {
            self.read_unmerged(project, cx).detach();
        }
    }

    /// Whether deleting `worktree` discards nothing of the user's: no uncommitted files, no unsaved
    /// edits, and no commits that no branch has.
    pub fn nothing_at_stake(&self, worktree: &Worktree, cx: &App) -> bool {
        worktree.uncommitted == 0
            && worktree.commits_only_here == 0
            && self.only_unsaved(worktree, cx) == 0
    }

    /// How many files in `worktree` have edits that aren't saved, leaving out those its
    /// uncommitted files already count.
    pub fn only_unsaved(&self, worktree: &Worktree, cx: &App) -> usize {
        let unsaved = self.unsaved_files(&worktree.path, cx);
        let changes = self.changes(&worktree.path, cx);
        let uncommitted = unsaved.iter().filter(|document| {
            changes.is_some_and(|it| it.file(document.read(cx).path()).is_some())
        });
        // The changes may be older than the count, which mustn't hide a file with edits.
        unsaved.len() - uncommitted.count().min(worktree.uncommitted)
    }

    /// Deletes `project`'s linked worktree at `folder`, running Git in its worktree at `from`,
    /// then deletes the branch it had checked out when the base has every commit of it. Its
    /// uncommitted files and unsaved edits go only when `loss` accepts that. The project's
    /// worktrees and branches are read again before it's done, and the list that asked shows what
    /// went and what was kept, so only a failure posts a notice.
    ///
    /// The terminals and runs in it end once Git has deleted it, since Git can still refuse to.
    pub fn remove_worktree(
        &mut self,
        project: ProjectId,
        from: &Path,
        folder: PathBuf,
        loss: Loss,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let repository = self.project(project).map(|project| &project.repository);
        let mut worktrees = repository.into_iter().flat_map(|it| &it.worktrees);
        let removed = worktrees.find(|worktree| worktree.path == folder);
        let branch = removed.and_then(|worktree| worktree.head.branch().cloned());
        // Git can't refuse for edits it doesn't know of.
        let keeps_edits = loss == Loss::Refuse && !self.unsaved_files(&folder, cx).is_empty();
        let chosen = self.chosen_base(project);
        let (from, cached) = (from.to_path_buf(), folder.clone());
        let operation = Operation::RemoveWorktree {
            folder: folder.clone(),
        };
        let done = self.run(
            operation,
            None,
            |this, failure, cx| {
                let write = this.write(
                    &from,
                    failure,
                    Touches::Files,
                    cx,
                    move |git, from, trust| {
                        ensure!(!keeps_edits, "{} has unsaved edits", folder.display());
                        git.remove_worktree(from, trust, &folder, loss)?;
                        let Some(branch) = branch else {
                            return Ok(());
                        };
                        let base = named_base(chosen, git, from);
                        let unmerged = git.unmerged(from, trust, base.as_deref())?;
                        if !unmerged.is_merged(&branch) || unmerged.is_base(&branch) {
                            return Ok(());
                        }
                        git.delete_branch(from, trust, &branch, base.as_deref(), Loss::Refuse)
                            .context("The worktree is deleted, but its branch isn't")
                    },
                );
                this.then_read_repository(project, write, cx)
            },
            |()| Says::Done,
            cx,
        );
        cx.spawn(async move |this, cx| {
            done.await?;
            this.update(cx, |this, cx| {
                // Another worktree added there later starts with nothing read.
                this.worktrees.remove(&cached);
                this.forget_tabs(&cached, cx);
                end_processes_in(&cached, cx);
            })
        })
    }

    /// Deletes `project`'s branch `branch`, running Git in its worktree at `from`. The commits
    /// the base lacks of it go only when `loss` accepts that. The project's branches are read
    /// again before it's done, and only a failure posts a notice.
    pub fn delete_branch(
        &mut self,
        project: ProjectId,
        from: &Path,
        branch: SharedString,
        loss: Loss,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.root(project) else {
            return Task::ready(Ok(()));
        };
        let chosen = self.chosen_base(project);
        let from = from.to_path_buf();
        let operation = Operation::DeleteBranch {
            root,
            branch: branch.clone(),
        };
        self.run(
            operation,
            None,
            |this, failure, cx| {
                let write =
                    this.write(&from, failure, Touches::Git, cx, move |git, from, trust| {
                        let base = named_base(chosen, git, from);
                        git.delete_branch(from, trust, &branch, base.as_deref(), loss)
                    });
                this.then_read_repository(project, write, cx)
            },
            |()| Says::Done,
            cx,
        )
    }

    /// Keeps `unmerged` as what the base lacks of `project`'s branches, as read.
    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn insert_unmerged(&mut self, project: ProjectId, unmerged: Unmerged) {
        self.project_state_mut(project).unmerged = Some(Arc::new(unmerged));
    }

    /// Drops the worktree at `folder` from what's read of `project`, as reading the repository
    /// does once something has deleted it.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn forget_worktree(&mut self, project: ProjectId, folder: &Path) {
        if let Some(known) = self.projects.iter_mut().find(|it| it.id == project) {
            known.repository.worktrees.retain(|it| it.path != folder);
        }
    }

    fn root(&self, project: ProjectId) -> Option<PathBuf> {
        Some(self.project(project)?.repository.root.clone())
    }

    fn chosen_base(&self, project: ProjectId) -> Option<SharedString> {
        self.project_state(project)?.chosen_base.clone()
    }

    /// `write`'s result, once `project`'s worktrees and branches are read again, whether or not
    /// Git accepted the write.
    fn then_read_repository<T: 'static>(
        &mut self,
        project: ProjectId,
        write: Task<Result<T>>,
        cx: &mut Context<Self>,
    ) -> Task<Result<T>> {
        cx.spawn(async move |this, cx| {
            let result = write.await;
            let read = this.update(cx, |this, cx| this.read_repository(project, cx))?;
            read.await.ok();
            result
        })
    }
}

/// The base branch named for a project: the one `chosen` for it, else the one the project file
/// in the worktree at `worktree` names. A file that can't be read names none, as the changes
/// read then says.
fn named_base(
    chosen: Option<SharedString>,
    git: &dyn GitBackend,
    worktree: &Path,
) -> Option<String> {
    match chosen {
        Some(chosen) => Some(chosen.to_string()),
        None => ProjectFile::base_branch_in(git, worktree).ok().flatten(),
    }
}

#[cfg(test)]
mod tests;
