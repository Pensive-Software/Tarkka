//! Git work that `Projects` runs for the views, which they watch rather than own: what's running,
//! one of each at a time, and how each one went, for every window to show.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{Context, EventEmitter, SharedString, Task};

use super::{Projects, writes::Touches};
use crate::{Claim, Failure, Notice, Notices, Origin};

/// Git work a control in a worktree starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GitWork {
    Fetch,
    Pull,
    Push,
    Commit,
    Stash,
    PopStash,
    ApplyStash,
    DropStash,
    ContinueRebase,
    ContinueCherryPick,
    AbortMerge,
    AbortRebase,
    EndSettling,
    Revert,
    AbortRevert,
}

impl GitWork {
    pub const ALL: [GitWork; 15] = [
        GitWork::Fetch,
        GitWork::Pull,
        GitWork::Push,
        GitWork::Commit,
        GitWork::Stash,
        GitWork::PopStash,
        GitWork::ApplyStash,
        GitWork::DropStash,
        GitWork::ContinueRebase,
        GitWork::ContinueCherryPick,
        GitWork::AbortMerge,
        GitWork::AbortRebase,
        GitWork::EndSettling,
        GitWork::Revert,
        GitWork::AbortRevert,
    ];

    /// Whether it talks to the remotes, which two at once of in one repository can make fail.
    pub(super) fn reaches_remote(self) -> bool {
        matches!(self, GitWork::Fetch | GitWork::Pull | GitWork::Push)
    }

    pub(super) fn touches(self) -> Touches {
        match self {
            GitWork::Fetch
            | GitWork::Push
            | GitWork::Commit
            | GitWork::DropStash
            | GitWork::EndSettling => Touches::Git,
            GitWork::Pull
            | GitWork::Stash
            | GitWork::PopStash
            | GitWork::ApplyStash
            | GitWork::ContinueRebase
            | GitWork::ContinueCherryPick
            | GitWork::AbortMerge
            | GitWork::AbortRebase
            | GitWork::Revert
            | GitWork::AbortRevert => Touches::Files,
        }
    }

    pub fn failed(self) -> &'static str {
        match self {
            GitWork::Fetch => "Couldn't fetch",
            GitWork::Pull => "Couldn't pull",
            GitWork::Push => "Couldn't push",
            GitWork::Commit => "Couldn't commit",
            GitWork::Stash => "Couldn't stash",
            GitWork::PopStash => "Couldn't pop stash",
            GitWork::ApplyStash => "Couldn't apply stash",
            GitWork::DropStash => "Couldn't drop stash",
            GitWork::ContinueRebase => "Couldn't continue the rebase",
            GitWork::ContinueCherryPick => "Couldn't finish the cherry-pick",
            GitWork::AbortMerge => "Couldn't abort the merge",
            GitWork::AbortRebase => "Couldn't abort the rebase",
            GitWork::EndSettling => "Couldn't finish",
            GitWork::Revert => "Couldn't revert",
            GitWork::AbortRevert => "Couldn't abort the revert",
        }
    }

    fn doing(self) -> &'static str {
        match self {
            GitWork::Fetch => "fetching",
            GitWork::Pull => "pulling",
            GitWork::Push => "pushing",
            GitWork::Commit => "committing",
            GitWork::Stash => "stashing",
            GitWork::PopStash => "popping a stash",
            GitWork::ApplyStash => "applying a stash",
            GitWork::DropStash => "dropping a stash",
            GitWork::ContinueRebase => "continuing a rebase",
            GitWork::ContinueCherryPick => "finishing a cherry-pick",
            GitWork::AbortMerge => "aborting a merge",
            GitWork::AbortRebase => "aborting a rebase",
            GitWork::EndSettling => "finishing the conflicts",
            GitWork::Revert => "reverting a commit",
            GitWork::AbortRevert => "aborting a revert",
        }
    }

    pub fn done(self) -> &'static str {
        match self {
            GitWork::Fetch => "Fetched",
            GitWork::Pull => "Pulled",
            GitWork::Push => "Pushed",
            GitWork::Commit => "Committed",
            GitWork::Stash => "Stashed",
            GitWork::PopStash => "Popped",
            GitWork::ApplyStash => "Applied",
            GitWork::DropStash => "Dropped",
            GitWork::ContinueRebase => "Rebased",
            GitWork::ContinueCherryPick => "Cherry-picked",
            GitWork::AbortMerge | GitWork::AbortRebase | GitWork::AbortRevert => "Aborted",
            GitWork::EndSettling => "Settled",
            GitWork::Revert => "Reverted",
        }
    }
}

/// Work that runs to the end whatever happens to the window that started it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    /// Cloning `url` into `path`. One runs at a time.
    Clone { url: String, path: PathBuf },
    /// Making an empty repository at `path`.
    Create { path: PathBuf },
    /// `work` in the worktree at `worktree`. Each runs once at a time in each worktree.
    Git { worktree: PathBuf, work: GitWork },
    /// Deleting the linked worktree at `folder`.
    RemoveWorktree { folder: PathBuf },
    /// Deleting the branch `branch` of the repository at `root`.
    DeleteBranch { root: PathBuf, branch: SharedString },
}

impl Operation {
    pub fn git(worktree: &Path, work: GitWork) -> Self {
        Operation::Git {
            worktree: worktree.to_path_buf(),
            work,
        }
    }

    pub fn done(&self) -> Notice {
        let title: SharedString = match self {
            Operation::Clone { path, .. } => format!("Cloned {}", folder_name(path)).into(),
            Operation::Create { path } => format!("Created {}", folder_name(path)).into(),
            Operation::Git { work, .. } => work.done().into(),
            Operation::RemoveWorktree { .. } => "Worktree deleted".into(),
            Operation::DeleteBranch { .. } => "Branch deleted".into(),
        };
        Notice::done(title, Origin::Git)
    }

    /// What it says when it failed with `error`, titled as the notices hold the failure.
    pub fn failed(&self, error: &anyhow::Error) -> Notice {
        Notice::failed(self.failed_title(), Origin::Git, error)
    }

    fn failed_title(&self) -> SharedString {
        match self {
            Operation::Clone { url, .. } => format!("Couldn't clone {url}").into(),
            Operation::Create { path } => format!("Couldn't create {}", path.display()).into(),
            Operation::Git { work, .. } => work.failed().into(),
            Operation::RemoveWorktree { .. } => "Couldn't delete worktree".into(),
            Operation::DeleteBranch { .. } => "Couldn't delete branch".into(),
        }
    }
}

/// The last part of `path`, such as zed for ~/Projects/zed.
pub(super) fn folder_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// What a title bar claims about repositories being made.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Made {
    Clones,
    Create(PathBuf),
}

/// An operation ended, with what it says about how it went, if that's anything.
#[derive(Clone, Debug)]
pub struct Finished {
    pub operation: Operation,
    pub notice: Option<Notice>,
}

impl EventEmitter<Finished> for Projects {}

/// What an operation that didn't fail says.
pub(super) enum Says {
    /// [`Operation::done`].
    Done,
    /// Nothing, since it stopped partway, and the changes show what's left to finish.
    Nothing,
    /// This, which is posted too.
    Warning(Notice),
}

impl Projects {
    pub fn running(&self, operation: &Operation) -> bool {
        self.running.contains(operation)
    }

    pub fn cloning(&self) -> Option<String> {
        self.running.iter().find_map(|operation| match operation {
            Operation::Clone { path, .. } => Some(folder_name(path)),
            _ => None,
        })
    }

    /// Starts `operation` with `start`, which gets how to report a failure, unless it's already
    /// running, or it's a clone and another is. A refused start fails without a report, since the
    /// operation already running reports how it went. Once it ends, [`Finished`] carries what
    /// `says` gives for the result, or else the failure.
    pub(super) fn run<T: Send + 'static>(
        &mut self,
        operation: Operation,
        start: impl FnOnce(&mut Self, Failure, &mut Context<Self>) -> Task<Result<T>>,
        says: impl FnOnce(&T) -> Says + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<T>> {
        if let Some(refused) = self.refuse(&operation) {
            return Task::ready(Err(anyhow!(refused)));
        }
        self.running.insert(operation.clone());
        cx.notify();
        let failure = self.failure(&operation);
        let work = start(self, failure, cx);
        let (done, result) = oneshot::channel();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let says = result.as_ref().map(says);
            this.update(cx, |this, cx| {
                this.running.remove(&operation);
                let notice = match says {
                    Ok(Says::Done) => Some(operation.done()),
                    Ok(Says::Nothing) => None,
                    Ok(Says::Warning(warning)) => {
                        Notices::post(warning.clone(), cx);
                        Some(warning)
                    }
                    Err(error) => Some(operation.failed(error)),
                };
                cx.emit(Finished { operation, notice });
                cx.notify();
            })
            .ok();
            done.send(result).ok();
        })
        .detach();
        cx.background_executor().spawn(async move { result.await? })
    }

    /// A claim on how every clone went, for a title bar, which shows each one.
    pub fn claim_clones(&self) -> Claim {
        self.made_claims.claim(Made::Clones)
    }

    /// A claim on how making a repository at `path` went, for the title bar of the window that
    /// asked, which is the one that shows it.
    pub fn claim_create(&self, path: &Path) -> Claim {
        self.made_claims.claim(Made::Create(path.to_path_buf()))
    }

    /// A claim on how `work` in `worktree` went, for a control that shows it.
    pub fn claim(&self, worktree: &Path, work: GitWork) -> Claim {
        self.git_claims.claim((worktree.to_path_buf(), work))
    }

    /// How `operation` reports a failure: held without a toast while something claims it.
    fn failure(&self, operation: &Operation) -> Failure {
        let title = operation.failed_title();
        match operation {
            Operation::Clone { .. } => {
                Failure::unless_claimed(title, &self.made_claims, Made::Clones)
            }
            Operation::Create { path } => {
                Failure::unless_claimed(title, &self.made_claims, Made::Create(path.clone()))
            }
            Operation::Git { worktree, work } => {
                Failure::unless_claimed(title, &self.git_claims, (worktree.clone(), *work))
            }
            // No control shows how a delete went, so a refused one toasts.
            Operation::RemoveWorktree { .. } | Operation::DeleteBranch { .. } => title.into(),
        }
    }

    /// Why `operation` can't start now, such as "Already pushing in ~/Projects/tarkka".
    fn refuse(&self, operation: &Operation) -> Option<String> {
        match operation {
            Operation::Clone { .. } => self.cloning().map(|name| format!("Already cloning {name}")),
            _ if !self.running(operation) => None,
            Operation::Create { path } => Some(format!("Already creating {}", path.display())),
            Operation::Git { worktree, work } => Some(format!(
                "Already {} in {}",
                work.doing(),
                worktree.display()
            )),
            Operation::RemoveWorktree { folder } => {
                Some(format!("Already deleting {}", folder.display()))
            }
            Operation::DeleteBranch { branch, .. } => Some(format!("Already deleting {branch}")),
        }
    }

    /// Shows `operation` running, as if it had just started.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_running(&mut self, operation: Operation) {
        self.running.insert(operation);
    }
}

#[cfg(test)]
mod tests;
