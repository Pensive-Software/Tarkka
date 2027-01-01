//! Reverts a commit, and remembers the revert for as long as it can be taken back.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{Context, SharedString, Task};

use super::{
    GitWork, Projects, WorktreeState,
    operations::Says,
    writes::{Touches, listed},
};
use crate::{Changes, FileChange, GitBackend, InProgress, Joining, Reverted, Trust, short_sha};

#[derive(Clone)]
pub(super) struct Kept {
    reverted: Reverted,
    /// The commit it was staged on.
    head: Option<SharedString>,
}

impl Kept {
    /// Whether its conflicts are what's in progress, or it's still staged on the same commit.
    fn is_left(&self, changes: &Changes) -> bool {
        match &changes.in_progress {
            Some(InProgress::Settling(settling)) if self.reverted.conflicted => {
                settling.merged.as_ref() == Some(&self.reverted.after)
            }
            _ if self.reverted.conflicted => false,
            _ => changes.head == self.head && changes.staged_count() > 0,
        }
    }
}

impl WorktreeState {
    /// The last revert Tarkka made here, until it's committed or something else ends it.
    pub fn reverted(&self) -> Option<&Reverted> {
        self.reverted.as_ref().map(|kept| &kept.reverted)
    }

    /// What Abort puts the worktree back from, as in "Abort merge". Of what leaves conflicts
    /// to settle, only a revert that Tarkka made can be aborted.
    pub fn abortable(&self) -> Option<&'static str> {
        let unfinished = self.changes()?.unfinished();
        let unfinished = unfinished.filter(|it| *it != Joining::CherryPick);
        let reverting = self.reverted().is_some_and(|it| it.conflicted);
        unfinished
            .map(Joining::name)
            .or(reverting.then_some("revert"))
    }

    fn keep_reverted(&mut self, reverted: Reverted) {
        let head = self.changes().and_then(|changes| changes.head.clone());
        self.reverted = Some(Kept { reverted, head });
    }

    pub(super) fn forget_stale_revert(&mut self, changes: &Changes) {
        self.reverted.take_if(|kept| !kept.is_left(changes));
    }
}

impl Projects {
    /// Stages the opposite of the commit at `sha` in `worktree`. Stopping on conflicts isn't a
    /// failure, and the changes then show what's left to settle. A failure names the files whose
    /// edits are in the way, if any are.
    pub fn revert(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<Reverted>> {
        let changes = self.changes(worktree, cx);
        let files = changes.iter().flat_map(|it| &it.uncommitted);
        let edited = files.filter(|file| file.worktree.is_some());
        let edited: Vec<_> = edited.map(|file| file.path.clone()).collect();
        let revert = self.write_work_saying(
            |_| Says::Nothing,
            worktree,
            GitWork::Revert,
            cx,
            move |git, path, trust| {
                git.revert(path, trust, &sha)
                    .map_err(|error| in_the_way(git, path, trust, &sha, &edited).unwrap_or(error))
            },
        );
        let (done, result) = oneshot::channel();
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let reverted = revert.await;
            if let Ok(reverted) = &reverted {
                let reverted = reverted.clone();
                this.update(cx, |this, cx| {
                    this.update_worktree(&worktree, cx, |state, cx| {
                        state.keep_reverted(reverted);
                        cx.notify();
                    })
                })
                .ok();
            }
            done.send(reverted).ok();
        })
        .detach();
        cx.background_executor().spawn(async move { result.await? })
    }

    /// Takes back the last revert in `worktree` and leaves every other edit. Does nothing once
    /// there's none to take back, or while that's being done.
    pub fn undo_revert(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        let kept = self.update_worktree(worktree, cx, |state, cx| {
            let kept = state.reverted.clone();
            // Abort shows how it goes for as long as there's something to abort.
            state.reverted.take_if(|kept| !kept.reverted.conflicted);
            cx.notify();
            kept
        });
        let Some(kept) = kept else {
            return Task::ready(Ok(()));
        };
        let reverted = kept.reverted.clone();
        let conflicted = reverted.conflicted;
        let undo =
            move |git: &dyn GitBackend, path: &Path, trust| git.undo_revert(path, trust, &reverted);
        let undo = match conflicted {
            true => {
                self.write_work_saying(|()| Says::Done, worktree, GitWork::AbortRevert, cx, undo)
            }
            // No control shows it, so a refused one toasts.
            false => {
                let failure = "Couldn't undo the revert".into();
                self.write(worktree, failure, Touches::Files, cx, undo)
            }
        };
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let undone = undo.await;
            let left = undone.is_err().then_some(kept);
            this.update(cx, |this, cx| {
                this.update_worktree(&worktree, cx, |state, cx| {
                    let changes = state.changes();
                    state.reverted = left.filter(|it| changes.is_some_and(|now| it.is_left(now)));
                    cx.notify();
                })
            })?;
            undone
        })
    }

    /// Takes `reverted` as just made in `worktree`, for a mock.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_reverted(&mut self, worktree: &Path, reverted: Reverted, cx: &mut gpui::App) {
        self.update_worktree(worktree, cx, |state, _| state.keep_reverted(reverted));
    }
}

/// Says which of the `edited` files the commit at `sha` changed, if it did any of them.
fn in_the_way(
    git: &dyn GitBackend,
    worktree: &Path,
    trust: Trust,
    sha: &str,
    edited: &[PathBuf],
) -> Option<anyhow::Error> {
    let files = git.commit_changes(worktree, trust, sha).ok()?.files;
    let touched = |file: &&FileChange| {
        edited.contains(&file.path)
            || (file.renamed_from.as_ref()).is_some_and(|it| edited.contains(it))
    };
    let names: Vec<_> = files.iter().filter(touched).map(FileChange::name).collect();
    let have = match names.len() {
        0 => return None,
        1 => "has",
        _ => "have",
    };
    let (names, sha) = (listed(names.iter()), short_sha(sha));
    Some(anyhow!(
        "{names} {have} edits of yours. Commit or stash them, then revert {sha} again. \
         Nothing was changed."
    ))
}

#[cfg(test)]
mod tests;
