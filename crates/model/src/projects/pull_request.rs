//! What pull requests change, read from Git and kept so their files open.

use std::path::Path;

use anyhow::Result;
use gpui::{Context, Task};

use super::Projects;
use crate::{Comparison, Failure, PullRequestCommits, list_order};

impl Projects {
    /// Lists what the pull request at `commits` changes, as the worktree's lists order files, and
    /// downloads it first when the repository lacks it. [`Self::open_files`] then opens them from
    /// the comparison's source. A failure is held for the badge without a toast, so show it.
    pub fn compare(
        &mut self,
        worktree: &Path,
        commits: PullRequestCommits,
        cx: &mut Context<Self>,
    ) -> Task<Result<Comparison>> {
        let compared = self.call_git(
            worktree,
            Failure::quiet("Couldn't read the pull request"),
            move |git, worktree, trust| git.pull_request_changes(worktree, trust, &commits),
            cx,
        );
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let mut comparison = compared.await?;
            comparison
                .files
                .sort_by_cached_key(|file| list_order(&file.path));
            this.update(cx, |this, cx| {
                let (source, files) = (comparison.source.clone(), comparison.files.clone());
                let state = this.worktree(&worktree, cx);
                state.update(cx, |state, _| state.compared.insert(source, files));
                comparison
            })
        })
    }
}

#[cfg(test)]
mod tests;
