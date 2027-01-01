//! Changing the branch's newest commit: amending it, with a while to undo that, and taking it
//! back off the branch.

use std::path::{Path, PathBuf};

use anyhow::Result;
use gpui::{Context, SharedString, Task};

use super::{GitWork, Projects, UNDO_FOR, WorktreeState, operations::Says, writes::Touches};
use crate::{Changes, Failure};

/// An amend that can still be undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amended {
    /// The commit the amend made.
    pub commit: SharedString,
    /// The one it replaced, which Undo puts back.
    pub replaced: SharedString,
}

/// An amend and the timer that ends it, which is none while something holds it.
pub(super) struct Pending {
    amended: Amended,
    _expiry: Option<Task<()>>,
}

impl WorktreeState {
    pub fn amended(&self) -> Option<&Amended> {
        Some(&self.amended.as_ref()?.amended)
    }

    /// Ends the offer to undo an amend once `changes` no longer start with the commit it made,
    /// since undoing it then would take other commits with it.
    pub(super) fn forget_stale_amend(&mut self, changes: &Changes) {
        let newest = changes.commits.first().map(|commit| &commit.sha);
        let made = self.amended.as_ref().map(|it| &it.amended.commit);
        if made.is_some() && made != newest {
            self.amended = None;
        }
    }
}

impl Projects {
    /// Replaces the newest commit in `worktree` with one that also takes what's staged, under
    /// `message`, once the files at `unsaved` are saved, and offers the old one back for
    /// [`UNDO_FOR`]. It runs as a commit, so a second one is refused meanwhile and the Commit button
    /// says how it went.
    pub fn amend(
        &mut self,
        worktree: &Path,
        message: String,
        unsaved: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let amend = self.save_then_work(
            |_| Says::Done,
            worktree,
            GitWork::Commit.about(message.lines().next().map(str::to_owned)),
            unsaved,
            cx,
            move |git, worktree, trust| git.amend(worktree, trust, &message),
        );
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let replaced: SharedString = amend.await?.into();
            this.update(cx, |this, cx| {
                let newest = this
                    .changes(&worktree, cx)
                    .and_then(|it| it.commits.first());
                let Some(commit) = newest.map(|commit| commit.sha.clone()) else {
                    return;
                };
                let expiry = this.expire_amended(&worktree, cx);
                this.update_worktree(&worktree, cx, |state, cx| {
                    state.amended = Some(Pending {
                        amended: Amended { commit, replaced },
                        _expiry: Some(expiry),
                    });
                    cx.notify();
                });
            })
        })
    }

    /// Puts back the commit the amend in `worktree` replaced, with what the amend took staged
    /// again. Does nothing once the amend can't be undone.
    pub fn undo_amend(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        let pending = self.update_worktree(worktree, cx, |state, cx| {
            let pending = state.amended.take();
            if pending.is_some() {
                cx.notify();
            }
            pending
        });
        let Some(pending) = pending else {
            return Task::ready(Ok(()));
        };
        let replaced = pending.amended.replaced;
        let failure = Failure::from("Couldn't undo the amend");
        self.write(
            worktree,
            failure,
            Touches::Git,
            cx,
            move |git, worktree, trust| git.undo_amend(worktree, trust, &replaced),
        )
    }

    /// Keeps the amend in `worktree` from ending while `held`, as while the pointer is on its
    /// Undo, and starts its time over once it's let go.
    pub fn hold_amended(&mut self, worktree: &Path, held: bool, cx: &mut Context<Self>) {
        let expiry = (!held).then(|| self.expire_amended(worktree, cx));
        self.update_worktree(worktree, cx, |state, _| {
            if let Some(pending) = state.amended.as_mut() {
                pending._expiry = expiry;
            }
        });
    }

    /// Ends the offer to undo the amend in `worktree` once [`UNDO_FOR`] passes. Dropping the
    /// task keeps it.
    fn expire_amended(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<()> {
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            this.update(cx, |this, cx| {
                this.update_worktree(&worktree, cx, |state, cx| {
                    state.amended = None;
                    cx.notify();
                })
            })
            .ok();
        })
    }

    /// Takes the newest commit in `worktree` off its branch and leaves its changes staged. A
    /// failure toasts, since no control shows it.
    pub fn undo_commit(&mut self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<()>> {
        let failure = Failure::from("Couldn't undo the commit");
        self.write(
            worktree,
            failure,
            Touches::Git,
            cx,
            |git, worktree, trust| git.undo_commit(worktree, trust),
        )
    }

    /// Shows the newest commit in `worktree` as just amended, in place of the commit `replaced`,
    /// with no end to it, for a mock.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_amended(&mut self, worktree: &Path, replaced: &str, cx: &mut gpui::App) {
        let changes = self.changes(worktree, cx).expect("the changes are read");
        let commit = changes.commits[0].sha.clone();
        self.update_worktree(worktree, cx, |state, _| {
            state.amended = Some(Pending {
                amended: Amended {
                    commit,
                    replaced: replaced.to_owned().into(),
                },
                _expiry: None,
            });
        });
    }
}

#[cfg(test)]
mod tests;
