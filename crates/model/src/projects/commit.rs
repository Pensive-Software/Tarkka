//! Reads a branch's commits, and what one changes. That's kept from the first read on, since a commit
//! never changes.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use futures::{FutureExt as _, future::Shared};
use gpui::{Context, SharedString, Task};

use super::{Projects, WorktreeState};
use crate::{CommitChanges, Failure, FileChange, History, Load, list_order};

/// What [`Projects::read_commit`] gives each caller: what the commit changes, once it's read.
pub type CommitRead = Shared<Task<Load<CommitChanges>>>;

pub(super) enum Entry {
    /// So a second request waits for the same read.
    Reading(CommitRead),
    Read(CommitChanges),
}

impl WorktreeState {
    /// The files the commit at `sha` changes, once [`Projects::read_commit`] has read them.
    pub fn commit_files(&self, sha: &str) -> Option<&Arc<[FileChange]>> {
        Some(&self.read_commit(sha)?.files)
    }

    /// As [`Self::commit_files`], for any commit read, whether or not the changes list it.
    pub fn commit_title(&self, sha: &str) -> Option<&SharedString> {
        Some(&self.read_commit(sha)?.title)
    }

    fn read_commit(&self, sha: &str) -> Option<&CommitChanges> {
        match self.commits.get(sha)? {
            Entry::Read(commit) => Some(commit),
            Entry::Reading(_) => None,
        }
    }
}

impl Projects {
    /// Reads what the commit at `sha`, in full, changes, as the worktree's lists order files, unless
    /// it's been read already. [`Self::open_files`] then opens them. A failure is held for the badge
    /// without a toast, so show it. The next request tries again.
    pub fn read_commit(
        &mut self,
        worktree: &Path,
        sha: SharedString,
        cx: &mut Context<Self>,
    ) -> CommitRead {
        match self.worktree(worktree, cx).read(cx).commits.get(&sha) {
            Some(Entry::Read(commit)) => return Task::ready(Load::Ready(commit.clone())).shared(),
            Some(Entry::Reading(reading)) => return reading.clone(),
            None => {}
        }
        let read = self.call_git(
            worktree,
            Failure::quiet("Couldn't read the commit"),
            {
                let sha = sha.clone();
                move |git, worktree, trust| {
                    let mut commit = git.commit_changes(worktree, trust, &sha)?;
                    Arc::make_mut(&mut commit.files)
                        .sort_by_cached_key(|file| list_order(&file.path));
                    Ok(commit)
                }
            },
            cx,
        );
        let reading = cx.spawn({
            let (worktree, sha) = (worktree.to_path_buf(), sha.clone());
            async move |this, cx| {
                let read = read.await;
                this.update(cx, |this, cx| {
                    this.update_worktree(&worktree, cx, |state, cx| {
                        match &read {
                            Ok(commit) => state.commits.insert(sha, Entry::Read(commit.clone())),
                            Err(_) => state.commits.remove(&sha),
                        };
                        cx.notify();
                    })
                })
                .ok();
                read.map_or_else(|error| Load::failed(&error), Load::Ready)
            }
        });
        let reading = reading.shared();
        self.update_worktree(worktree, cx, |state, _| {
            state.commits.insert(sha, Entry::Reading(reading.clone()))
        });
        reading
    }

    /// Reads every commit of the worktree's branch.
    pub fn read_history(&self, worktree: &Path, cx: &mut Context<Self>) -> Task<Result<History>> {
        self.call_git(
            worktree,
            "Couldn't read every commit",
            |git, worktree, trust| git.history(worktree, trust).map(History::new),
            cx,
        )
    }

    /// The files that any of `commits` changes, none of which is a merge. A failure is held for the
    /// badge without a toast.
    pub fn changed_paths(
        &self,
        worktree: &Path,
        commits: Vec<SharedString>,
        cx: &mut Context<Self>,
    ) -> Task<Result<HashSet<PathBuf>>> {
        self.call_git(
            worktree,
            Failure::quiet("Couldn't read what the branch changes"),
            move |git, worktree, trust| {
                let commits: Vec<_> = commits.iter().map(AsRef::as_ref).collect();
                git.changed_paths(worktree, trust, &commits)
            },
            cx,
        )
    }
}

#[cfg(test)]
mod tests;
