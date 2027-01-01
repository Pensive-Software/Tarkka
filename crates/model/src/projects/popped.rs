//! Brings back stashes, and remembers the one whose conflicts are being settled, so ending them can
//! drop it. Git doesn't say which stash its conflicts came from.

use std::path::Path;

use anyhow::Result;
use futures::channel::oneshot;
use gpui::{Context, SharedString, Task};

use super::{GitWork, Projects, WorktreeState, operations::Says};
use crate::{Changes, InProgress, Joining, Notice, Origin, Popped, Restore, Restored, Severity};

impl WorktreeState {
    /// The stash popped here whose conflicts are being settled. `None` when Tarkka didn't pop it
    /// since it started, or not all of it came back.
    pub fn popped(&self) -> Option<&Popped> {
        self.popped.as_ref()
    }

    pub(super) fn forget_stale_pop(&mut self, changes: &Changes) {
        self.popped.take_if(|popped| !left(popped, changes));
    }
}

/// Whether the conflicts `popped` left are what's in progress.
fn left(popped: &Popped, changes: &Changes) -> bool {
    match &changes.in_progress {
        Some(InProgress::Settling(settling)) => settling.merged.as_ref() == Some(&popped.merged),
        _ => false,
    }
}

impl Projects {
    /// Brings back the stash at `sha` into `worktree`, dropping it once it's back unless `restore`
    /// keeps it. One that conflicts is kept until [`Self::end_settling`] drops it. A warning is
    /// posted when that can't.
    pub fn restore_stash(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        restore: Restore,
        cx: &mut Context<Self>,
    ) -> Task<Result<Restored>> {
        let work = match restore {
            Restore::Pop => GitWork::PopStash,
            Restore::Apply => GitWork::ApplyStash,
        };
        let work = work.about(self.stash_named(worktree, &sha, cx));
        let unfinished = self.changes(worktree, cx).and_then(|it| it.unfinished());
        let says = move |restored: &Restored| match restored {
            Restored::Clean => Says::Done,
            Restored::Conflicted { .. } => {
                stash_kept(restored, restore, unfinished).map_or(Says::Elsewhere, Says::Warning)
            }
        };
        let popped = (restore == Restore::Pop).then(|| sha.clone());
        let restored = self.write_work_saying(says, worktree, work, cx, move |git, path, trust| {
            git.restore_stash(path, trust, &sha, restore)
        });
        self.remember_popped(worktree, popped, restored, cx)
    }

    /// Passes on `restored`, once the stash `popped` is remembered as what left the conflicts, or
    /// nothing is.
    pub(super) fn remember_popped(
        &mut self,
        worktree: &Path,
        popped: Option<SharedString>,
        restored: Task<Result<Restored>>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Restored>> {
        let (done, result) = oneshot::channel();
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let restored = restored.await;
            if let Ok(Restored::Conflicted { merged, whole }) = &restored {
                let sha = popped.filter(|_| *whole);
                let popped = (sha.zip(merged.clone())).map(|(sha, merged)| Popped { sha, merged });
                this.update(cx, |this, cx| {
                    this.update_worktree(&worktree, cx, |state, cx| {
                        let left = |it: &Popped| state.changes().is_some_and(|now| left(it, now));
                        state.popped = popped.filter(left);
                        cx.notify();
                    })
                })
                .ok();
            }
            done.send(restored).ok();
        })
        .detach();
        cx.background_executor().spawn(async move { result.await? })
    }

    /// Ends the settled conflicts that no merge or rebase left in `worktree`, whose files stay as
    /// they are. The stash popped onto them is dropped, unless `restore` keeps it.
    pub fn end_settling(
        &mut self,
        worktree: &Path,
        restore: Restore,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let popped = self
            .read_worktree(worktree, cx)
            .and_then(WorktreeState::popped);
        let popped = popped.filter(|_| restore == Restore::Pop).cloned();
        self.write_work_saying(
            |()| Says::Elsewhere,
            worktree,
            GitWork::EndSettling,
            cx,
            move |git, worktree, trust| git.end_settling(worktree, trust, popped.as_ref()),
        )
    }

    /// Takes the conflicts in `worktree` as left by the stash at `sha`, for a mock.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_popped(&mut self, worktree: &Path, sha: &str, cx: &mut gpui::App) {
        let changes = self.changes(worktree, cx).expect("the changes are read");
        let Some(InProgress::Settling(settling)) = &changes.in_progress else {
            panic!("no stash's conflicts are left");
        };
        let merged = settling.merged.clone().expect("Git wrote a tree");
        let popped = Popped {
            sha: sha.to_owned().into(),
            merged,
        };
        self.update_worktree(worktree, cx, |state, _| state.popped = Some(popped));
    }
}

/// The warning that a stash is still there after it `restored` with conflicts, when settling them
/// won't drop it: some of it didn't come back, or a merge or a rebase was left `unfinished`, which
/// they're settled as part of.
pub(super) fn stash_kept(
    restored: &Restored,
    restore: Restore,
    unfinished: Option<Joining>,
) -> Option<Notice> {
    let (title, detail) = match (restored, restore) {
        (Restored::Conflicted { whole: false, .. }, restore) => {
            let title = match restore {
                Restore::Pop => "Popped without some new files",
                Restore::Apply => "Applied without some new files",
            };
            let why = "Files by the same names are here already. The stash was kept.";
            (title, why)
        }
        (Restored::Conflicted { .. }, Restore::Pop) if unfinished.is_some() => (
            "Popped with conflicts",
            "Resolve them, then drop the stash. It was kept.",
        ),
        _ => return None,
    };
    Some(Notice {
        severity: Severity::Warning,
        origin: Origin::Git,
        title: title.into(),
        detail: Some(detail.into()),
    })
}

#[cfg(test)]
mod tests;
