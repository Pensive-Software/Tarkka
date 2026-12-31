//! What a commit changes, read from Git by itself and kept, so its files open whether or not the
//! changes list it.

use std::path::Path;

use anyhow::Result;
use gpui::{Context, SharedString, Task};

use super::Projects;
use crate::{CommitChanges, Failure, Source};

impl Projects {
    /// Reads what the commit at `sha`, in full, changes, as the worktree's lists order files.
    /// [`Self::open_files`] then opens them. A failure is held for the badge without a toast, so
    /// show it.
    pub fn read_commit(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<CommitChanges>> {
        let source = Source::Commit(sha.clone());
        let read = self.call_git(
            worktree,
            Failure::quiet("Couldn't read the commit"),
            move |git, worktree, trust| git.commit_changes(worktree, trust, &sha),
            cx,
        );
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let mut commit = read.await?;
            this.update(cx, |this, cx| {
                this.update_worktree(&worktree, cx, |state, _| {
                    state.keep_compared(source, &mut commit.files)
                });
                commit
            })
        })
    }
}
