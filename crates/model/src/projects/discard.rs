//! Discarding files' uncommitted changes with a way back: Git sets them aside as a stash, Undo
//! pops it for a while, and then the stash is dropped.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use futures::channel::oneshot;
use gpui::{App, Context, SharedString, Task, WeakEntity};

use super::{Projects, UNDO_FOR, WorktreeState, popped::stash_kept, writes::stash_message};
use crate::{
    Changes, Failure, FileChange, FileKey, FileStatus, Notice, Notices, Origin, Restore, Restored,
    Source,
};

/// Changes that were discarded and can still come back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discarded {
    /// The stash that holds them.
    pub sha: SharedString,
    /// Where the files were, in the order the changes listed them.
    pub paths: Vec<PathBuf>,
    /// The file the changes listed after them, which says where in the list they were.
    pub before: Option<PathBuf>,
    /// Whether no commit has any of them, so discarding them deleted them.
    pub deleted: bool,
    /// Deletions that were staged, which Git's stash sets aside unstaged.
    restage: Vec<PathBuf>,
}

impl Discarded {
    /// The files of `changes` at `paths`, which the stash at `sha` holds.
    fn of(changes: &Changes, paths: &[PathBuf], sha: &str) -> Self {
        let discarded = |file: &&FileChange| paths.contains(&file.path);
        let files: Vec<_> = changes.uncommitted.iter().filter(discarded).collect();
        let mut after = changes
            .uncommitted
            .iter()
            .skip_while(|file| !discarded(file));
        let before = after.find(|file| !discarded(file));
        Self {
            sha: sha.to_owned().into(),
            paths: files.iter().map(|file| file.path.clone()).collect(),
            before: before.map(|file| file.path.clone()),
            deleted: files.iter().all(|file| file.is_new()),
            restage: staged_deletions(&files),
        }
    }
}

/// A discard and the timer that ends it, which is none while something holds it.
pub(super) struct Pending {
    discarded: Discarded,
    _expiry: Option<Task<()>>,
}

/// The paths of `files` that the index deletes: a deleted file's own, and the one a rename came
/// from.
fn staged_deletions(files: &[&FileChange]) -> Vec<PathBuf> {
    let staged =
        |file: &&&FileChange| matches!(file.index, Some(FileStatus::Deleted | FileStatus::Renamed));
    let path = |file: &&FileChange| match &file.renamed_from {
        Some(from) => from.clone(),
        None => file.path.clone(),
    };
    files.iter().filter(staged).map(path).collect()
}

impl WorktreeState {
    /// What was discarded and can still be undone, oldest first.
    pub fn discarded(&self) -> impl Iterator<Item = &Discarded> {
        self.discarded.iter().map(|pending| &pending.discarded)
    }

    fn take_discarded(&mut self, sha: &str) -> Option<Discarded> {
        let index = (self.discarded.iter()).position(|it| it.discarded.sha == sha)?;
        Some(self.discarded.remove(index).discarded)
    }
}

impl Projects {
    /// Takes the stashes that hold a discard out of `changes`, so a discard never shows as a
    /// stash while it can be undone. Stashes are the repository's, so every worktree's count.
    pub(super) fn hide_discarded(&self, changes: &mut Changes, cx: &App) {
        let pending = (self.worktrees.values()).flat_map(|state| &state.read(cx).discarded);
        let held: Vec<_> = pending.map(|pending| &pending.discarded.sha).collect();
        changes.stashes.retain(|stash| !held.contains(&&stash.sha));
    }

    /// Discards the uncommitted changes to the files at `paths` in `worktree`, leaving each as
    /// the last commit has it, and offers them back for [`UNDO_FOR`]. Open files with
    /// edits that aren't saved are saved first, so what's set aside is what the editor showed,
    /// and the discard stops if one can't be. A failure toasts, since the rows are gone.
    pub fn discard(
        &mut self,
        worktree: &Path,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(changes) = self.changes(worktree, cx).cloned() else {
            return Task::ready(Err(anyhow!("the changes aren't read yet")));
        };
        let files = (changes.uncommitted.iter()).filter(|file| paths.contains(&file.path));
        let files = stash_message(files);
        let title = format!("Couldn't discard {files}");
        let message = format!("Discarded {files}");
        let offered = changes.offers_stash();
        let pathspecs = changes.staging_pathspecs(paths, false);
        let discarded = Discarded::of(&changes, paths, "");
        let unstage = discarded.restage.clone();
        let saves: Vec<_> = (discarded.paths.iter())
            .filter_map(|path| {
                let key = FileKey {
                    source: Source::Uncommitted,
                    path: path.clone(),
                };
                let document = self.read_worktree(worktree, cx)?.document(&key)?;
                let dirty = document.read(cx).is_dirty();
                dirty.then(|| (path.clone(), document.update(cx, |it, cx| it.saved(cx))))
            })
            .collect();

        let (done, finished) = oneshot::channel();
        let worktree = worktree.to_path_buf();
        self.writes.push(
            async move |this: WeakEntity<Self>, cx| {
                let result = async {
                    for (path, saved) in saves {
                        if !saved.await {
                            let unsaved =
                                anyhow!("{} has edits that couldn't be saved", path.display());
                            let notice = Notice::failed(title.clone(), Origin::Git, &unsaved);
                            cx.update(|cx| Notices::post(notice, cx));
                            return Err(unsaved);
                        }
                    }
                    let write = this.update(cx, |this, cx| {
                        this.call_git(
                            &worktree,
                            title.clone(),
                            move |git, worktree, trust| {
                                // Git would leave a merge half undone.
                                if !offered {
                                    bail!("Finish or abort the merge first");
                                }
                                git.set_staged(worktree, trust, &unstage, false)?;
                                let set_aside = git.discard(worktree, trust, &pathspecs, &message);
                                if set_aside.is_err() {
                                    git.set_staged(worktree, trust, &unstage, true).ok();
                                }
                                set_aside
                            },
                            cx,
                        )
                    })?;
                    let sha: SharedString = write.await?.into();
                    this.update(cx, |this, cx| {
                        let expiry = this.expire_discarded(&worktree, sha.clone(), cx);
                        let discarded = Discarded { sha, ..discarded };
                        this.update_worktree(&worktree, cx, |state, cx| {
                            state.discarded.push(Pending {
                                discarded,
                                _expiry: Some(expiry),
                            });
                            cx.notify();
                        });
                    })?;
                    Ok(())
                }
                .await;
                // The read shows what Git has, whether or not it set the files aside.
                if let Ok(read) = this.update(cx, |this, cx| this.read_changes(worktree, cx)) {
                    read.await.ok();
                }
                done.send(result).ok();
            },
            cx,
        );
        cx.background_executor()
            .spawn(async move { finished.await? })
    }

    /// Brings back what the stash at `sha` holds of a discard in `worktree`, with its staged
    /// deletions staged again. `None` once the discard can't be undone. A conflict leaves its files
    /// to resolve and keeps the stash, as [`Self::restore_stash`] does. It then shows with the other
    /// stashes, as it does when Git refuses.
    pub fn undo_discard(
        &mut self,
        worktree: &Path,
        sha: &str,
        cx: &mut Context<Self>,
    ) -> Task<Result<Option<Restored>>> {
        let Some(Discarded { sha, restage, .. }) = self.take_discarded(worktree, sha, cx) else {
            return Task::ready(Ok(None));
        };
        let unfinished = self.changes(worktree, cx).and_then(|it| it.unfinished());
        let popped = Some(sha.clone());
        let failure = Failure::from("Couldn't undo the discard");
        let restored = self.write(worktree, failure, cx, move |git, worktree, trust| {
            let restored = git.restore_stash(worktree, trust, &sha, Restore::Pop)?;
            if restored == Restored::Clean {
                git.set_staged(worktree, trust, &restage, true)?;
            }
            Ok(restored)
        });
        let restored = self.remember_popped(worktree, popped, restored, cx);
        cx.spawn(async move |_, cx| {
            let restored = restored.await?;
            if let Some(notice) = stash_kept(&restored, Restore::Pop, unfinished) {
                cx.update(|cx| Notices::post(notice, cx));
            }
            Ok(Some(restored))
        })
    }

    /// Keeps the discard whose stash is at `sha` from ending while `held`, as while the pointer
    /// is on its Undo, and starts its time over once it's let go.
    pub fn hold_discarded(
        &mut self,
        worktree: &Path,
        sha: &str,
        held: bool,
        cx: &mut Context<Self>,
    ) {
        let expiry = (!held).then(|| self.expire_discarded(worktree, sha.to_owned().into(), cx));
        self.update_worktree(worktree, cx, |state, _| {
            let mut pending = state.discarded.iter_mut();
            if let Some(pending) = pending.find(|pending| pending.discarded.sha == sha) {
                pending._expiry = expiry;
            }
        });
    }

    /// Ends the discard whose stash is at `sha` once [`UNDO_FOR`] passes, by dropping the
    /// stash. Dropping the task keeps it.
    fn expire_discarded(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_FOR).await;
            this.update(cx, |this, cx| {
                if this.take_discarded(&worktree, &sha, cx).is_none() {
                    return;
                }
                let failure = Failure::quiet("Couldn't drop a discarded file's stash");
                this.write(&worktree, failure, cx, move |git, worktree, trust| {
                    git.drop_stash(worktree, trust, &sha)
                })
                .detach();
            })
            .ok();
        })
    }

    /// Shows the uncommitted files at `paths` in `worktree` as discarded, with no end to it, for
    /// a mock.
    #[cfg(any(test, feature = "fixtures"))]
    pub fn show_discarded(&mut self, worktree: &Path, paths: &[PathBuf], cx: &mut App) {
        let changes = self.changes(worktree, cx).expect("the changes are read");
        let mut changes = Changes::clone(changes);
        let discarded = Discarded::of(&changes, paths, "d15ca4d");
        changes
            .uncommitted
            .retain(|file| !paths.contains(&file.path));
        self.insert_changes(worktree, crate::Load::Ready(changes), cx);
        self.update_worktree(worktree, cx, |state, _| {
            state.discarded.push(Pending {
                discarded,
                _expiry: None,
            });
        });
    }

    fn take_discarded(&mut self, worktree: &Path, sha: &str, cx: &mut App) -> Option<Discarded> {
        self.update_worktree(worktree, cx, |state, cx| {
            let taken = state.take_discarded(sha);
            if taken.is_some() {
                cx.notify();
            }
            taken
        })
    }
}

#[cfg(test)]
mod tests;
