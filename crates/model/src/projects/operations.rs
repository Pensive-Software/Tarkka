//! Git work that `Projects` runs for the views, which they watch rather than own: what's running,
//! one of each at a time, and how each one went, for every window to show.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{Context, EventEmitter, SharedString, Task};

use super::{Projects, writes::Touches};
use crate::{Claim, Detail, Failure, Notice, Notices, Origin, progress::Progress};

/// How long work runs before a toast says that it does, so that what's quick only says how it went.
const SLOW: Duration = Duration::from_millis(300);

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
    AbortMerge,
    AbortRebase,
    EndSettling,
    Revert,
    AbortRevert,
}

impl GitWork {
    pub const ALL: [GitWork; 14] = [
        GitWork::Fetch,
        GitWork::Pull,
        GitWork::Push,
        GitWork::Commit,
        GitWork::Stash,
        GitWork::PopStash,
        GitWork::ApplyStash,
        GitWork::DropStash,
        GitWork::ContinueRebase,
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
            GitWork::AbortMerge | GitWork::AbortRebase | GitWork::AbortRevert => "Aborted",
            GitWork::EndSettling => "Settled",
            GitWork::Revert => "Reverted",
        }
    }

    /// [`Self::done`] for where no button says what it was done to.
    fn done_to(self) -> &'static str {
        match self {
            GitWork::PopStash => "Popped the stash",
            GitWork::ApplyStash => "Applied the stash",
            GitWork::DropStash => "Dropped the stash",
            GitWork::AbortMerge => "Aborted the merge",
            GitWork::AbortRebase => "Aborted the rebase",
            GitWork::AbortRevert => "Aborted the revert",
            _ => self.done(),
        }
    }

    /// The work with the line under its title, such as "2 commits to origin/main".
    pub(super) fn about(self, about: Option<impl Into<SharedString>>) -> Described {
        Described {
            work: self,
            about: about.map(Into::into),
        }
    }
}

/// Git work, and what its toast says under the title.
pub(super) struct Described {
    pub work: GitWork,
    pub about: Option<SharedString>,
}

impl From<GitWork> for Described {
    fn from(work: GitWork) -> Self {
        Self { work, about: None }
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
    /// Merging `branch` into the one checked out in `worktree`.
    Merge {
        worktree: PathBuf,
        branch: SharedString,
    },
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

    /// Where [`GitWork`] or a merge runs.
    pub fn worktree(&self) -> Option<&PathBuf> {
        match self {
            Operation::Git { worktree, .. } | Operation::Merge { worktree, .. } => Some(worktree),
            _ => None,
        }
    }

    pub fn done(&self) -> Notice {
        let title: SharedString = match self {
            Operation::Clone { path, .. } => format!("Cloned {}", folder_name(path)).into(),
            Operation::Create { path } => format!("Created {}", folder_name(path)).into(),
            Operation::Git { work, .. } => work.done().into(),
            Operation::Merge { branch, .. } => format!("Merged {branch}").into(),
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
            Operation::Merge { .. } => "Couldn't merge".into(),
            Operation::RemoveWorktree { .. } => "Couldn't delete worktree".into(),
            Operation::DeleteBranch { .. } => "Couldn't delete branch".into(),
        }
    }

    /// What its toast says while it runs and once it's done, over `about`. `None` for one that's shown
    /// wherever the person is, or where they asked for it.
    fn toasts(&self, about: Option<SharedString>) -> Option<(Notice, Notice)> {
        let (doing, done) = match self {
            Operation::Git { work, .. } => (
                capitalized(work.doing()),
                Notice::done(work.done_to(), Origin::Git),
            ),
            Operation::Merge { branch, .. } => (format!("Merging {branch}"), self.done()),
            _ => return None,
        };
        let detail = about.map(Detail::from);
        let doing = Notice {
            detail: detail.clone(),
            ..Notice::working(doing, Origin::Git)
        };
        let done = Notice { detail, ..done };
        Some((doing, done))
    }
}

fn capitalized(words: &str) -> String {
    let (first, rest) = words.split_at(1);
    first.to_uppercase() + rest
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
    /// Whether it stopped on conflicts.
    pub conflicted: bool,
}

impl EventEmitter<Finished> for Projects {}

/// What an operation that didn't fail says.
pub(super) enum Says {
    /// [`Operation::done`].
    Done,
    /// That there was nothing to do.
    UpToDate,
    Nothing,
    /// Nothing where the worktree is open, whose views show it. A toast anywhere else.
    Elsewhere,
    /// As [`Self::Elsewhere`] says, unless there's this to say, which is held for the badge where
    /// the worktree is open. Its views open the conflict screen.
    Conflicted(Option<Notice>),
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
    /// `says` gives for the result, or else the failure. Unless a control shows it, a toast says so
    /// too, with `about` under its title.
    pub(super) fn run<T: Send + 'static>(
        &mut self,
        operation: Operation,
        about: Option<SharedString>,
        start: impl FnOnce(&mut Self, Failure, &mut Context<Self>) -> Task<Result<T>>,
        says: impl FnOnce(&T) -> Says + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<T>> {
        if let Some(refused) = self.refuse(&operation) {
            return Task::ready(Err(anyhow!(refused)));
        }
        self.running.insert(operation.clone());
        cx.notify();
        let progress = Progress::default();
        let (doing, done) = operation.toasts(about).unzip();
        let slow = doing.map(|doing| self.toast_once_slow(&operation, doing, &progress, cx));
        let failure = self.failure(&operation).in_place_of(progress.clone());
        let work = start(self, failure, cx);
        let (ended, result) = oneshot::channel();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            drop(slow);
            let says = result.as_ref().map(says);
            this.update(cx, |this, cx| {
                this.running.remove(&operation);
                let shown = this.shown.claimed(&operation);
                let worktree = operation.worktree();
                let open = worktree.is_some_and(|it| this.open.claimed(it));
                let conflicted = matches!(says, Ok(Says::Conflicted(_)));
                let (notice, toast) = match says {
                    Ok(Says::Done) => (Some(operation.done()), done.filter(|_| !shown)),
                    Ok(Says::UpToDate) => {
                        let notice = this.up_to_date(&operation, cx);
                        (Some(notice.clone()), (!shown).then_some(notice))
                    }
                    Ok(Says::Nothing) => (None, None),
                    Ok(Says::Conflicted(Some(warning))) if open => {
                        Notices::post(warning.clone(), cx);
                        (Some(warning), None)
                    }
                    Ok(Says::Conflicted(Some(warning))) => (Some(warning.clone()), Some(warning)),
                    Ok(_) if open => (None, None),
                    Ok(Says::Elsewhere | Says::Conflicted(None)) => {
                        (None, this.elsewhere(&operation, cx))
                    }
                    Err(error) => (Some(operation.failed(error)), None),
                };
                progress.end(toast, cx);
                cx.emit(Finished {
                    operation,
                    notice,
                    conflicted,
                });
                cx.notify();
            })
            .ok();
            ended.send(result).ok();
        })
        .detach();
        cx.background_executor().spawn(async move { result.await? })
    }

    fn toast_once_slow(
        &self,
        operation: &Operation,
        doing: Notice,
        progress: &Progress,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let (operation, progress) = (operation.clone(), progress.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            let shown = this.update(cx, |this, cx| {
                if this.shown.claimed(&operation) {
                    return None;
                }
                progress.start(doing, cx);
                Some(this.shown.next(operation))
            });
            if let Ok(Some(shown)) = shown
                && shown.await.is_ok()
            {
                cx.update(|cx| progress.hide(cx));
            }
        })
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

    /// Claims on `work` in `worktree`, for a control that shows it running and how it went, a
    /// failure too.
    pub fn claim(&self, worktree: &Path, work: GitWork) -> [Claim; 2] {
        let went = self.git_claims.claim((worktree.to_path_buf(), work));
        [went, self.claim_running(worktree, work)]
    }

    /// A claim on `work` in `worktree`, for a control that shows it until it's done, but not why
    /// it failed.
    pub fn claim_running(&self, worktree: &Path, work: GitWork) -> Claim {
        self.shown.claim(Operation::git(worktree, work))
    }

    /// A claim on `worktree` for as long as it's open, for the view that opens the conflict screen
    /// when work there stops on conflicts.
    pub fn claim_open(&self, worktree: &Path) -> Claim {
        self.open.claim(worktree.to_path_buf())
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
            // No control shows how a merge or a delete went, so a refused one toasts.
            Operation::Merge { .. }
            | Operation::RemoveWorktree { .. }
            | Operation::DeleteBranch { .. } => title.into(),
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
            Operation::Merge { branch, .. } => Some(format!("Already merging {branch}")),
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
