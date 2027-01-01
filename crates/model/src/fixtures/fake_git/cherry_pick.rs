//! A run of cherry-picks as `FakeGit` runs it: commits copied onto the branch one at a time, as a
//! rebase makes them again.

use std::path::PathBuf;

use anyhow::{Result, bail};
use gpui::SharedString;

use super::{FakeWorktree, rebase::Replay, set, worktree::read};
use crate::{Copying, LeftBy, Merged, Picked, Version, fixtures::BranchCommit, short_sha};

impl Replay {
    /// What leaves the conflicts of copying it, with others after it when `more_follow`.
    pub fn copied(&self, more_follow: bool) -> LeftBy {
        LeftBy::CherryPick(Copying {
            picked: Picked {
                sha: short_sha(&self.sha).to_owned().into(),
                message: self.message.clone(),
            },
            more_follow,
            was_empty: false,
        })
    }
}

impl FakeWorktree {
    /// Copies `commits` here, as far as the first that conflicts. They were made on top of the
    /// files here, except that the one at `split`'s path had `split`'s text then.
    pub fn cherry_pick(
        &mut self,
        split: (&str, &str),
        commits: Vec<BranchCommit>,
    ) -> Result<Merged> {
        let mut files = self.head.clone();
        files.insert(split.0.into(), Version::Text(split.1.into()));
        let replays = commits.into_iter().enumerate().map(|(number, commit)| {
            let changes = commit.files.into_iter().map(|(path, text)| {
                let (path, after) = (PathBuf::from(path), Version::Text(text));
                let before = read(&files, &path);
                set(&mut files, &path, Some(after.clone()));
                (path, before, after)
            });
            Replay {
                changes: changes.collect(),
                sha: format!("9c7{number:04x}{:033}", 0).into(),
                message: commit.message.into(),
            }
        });
        self.replaying = replays.collect();
        self.replay_rest()
    }

    /// Commits what's staged with `message`, as the copy `sha` of the commit that stopped, and goes on
    /// to the rest.
    pub fn continue_cherry_pick(&mut self, sha: SharedString, message: &str) -> Result<Merged> {
        let unstaged = |path: &PathBuf| self.index.get(path) != self.disk.get(path);
        let its = self.settled.keys().chain(&self.copied);
        if self.index == self.head && its.into_iter().any(unstaged) {
            bail!("nothing is staged, and a settled file has changes");
        }
        self.commit_replayed(sha, message)?;
        self.replay_rest()
    }
}
