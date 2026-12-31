//! A revert as `FakeGit` runs it: each file of a commit taken back whole, or left in conflict when
//! it has changed since.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use gpui::SharedString;

use super::{
    ConflictStages, FakeWorktree, Recorded, set,
    worktree::{Tree, old_path, popped_onto, read},
};
use crate::{InProgress, LeftBy, Picked, Reverted, Version, short_sha};

/// The last revert, for taking it back.
#[derive(Debug)]
pub(crate) struct Revert {
    after: SharedString,
    files: Vec<Changed>,
}

/// A file a revert changed, which was staged as it was on disk before and after.
#[derive(Debug)]
struct Changed {
    path: PathBuf,
    before: Version,
    after: Version,
}

impl FakeWorktree {
    pub fn revert(&mut self, sha: &str) -> Result<Reverted> {
        if !self.conflicts.is_empty() {
            bail!("a conflict is left to settle");
        }
        let Some(commit) = self.known_commit(sha).cloned() else {
            bail!("bad revision '{sha}'");
        };
        let before = tree_name(&self.index);
        let mut files = Vec::new();
        let mut conflicts = Vec::new();
        for (path, committed, wanted) in taken_out(&commit) {
            let ours = read(&self.index, &path);
            if ours == wanted {
                continue;
            }
            if read(&self.disk, &path) != ours {
                bail!("Your local changes to the following files would be overwritten by merge");
            }
            let mut after = wanted.clone();
            if ours != committed {
                after = popped_onto(present(&ours), present(&wanted));
                let stages = ConflictStages {
                    base: committed,
                    theirs: wanted,
                    on_disk: after.clone(),
                };
                conflicts.push((path.clone(), stages));
            }
            let before = ours;
            files.push(Changed {
                path,
                before,
                after,
            });
        }
        if files.is_empty() {
            bail!("none of its changes are here any more");
        }
        let conflicted = !conflicts.is_empty();
        self.settled.clear();
        self.conflicts.extend(conflicts);
        for file in &files {
            set(&mut self.disk, &file.path, present(&file.after).cloned());
            if !self.conflicts.contains_key(&file.path) {
                set(&mut self.index, &file.path, present(&file.after).cloned());
            }
        }
        let title = &commit.commit.title;
        let message: SharedString =
            format!("Revert \"{title}\"\n\nThis reverts commit {sha}.").into();
        if conflicted {
            self.leave_conflicts(LeftBy::Revert(Picked {
                sha: short_sha(sha).to_owned().into(),
                message: message.clone(),
            }));
        }
        let after = match &self.in_progress {
            Some(InProgress::Settling(settling)) => settling.merged.clone().unwrap_or_default(),
            _ => tree_name(&self.index),
        };
        self.reverted = Some(Revert {
            after: after.clone(),
            files,
        });
        Ok(Reverted {
            sha: sha.to_owned().into(),
            message,
            before,
            after,
            conflicted,
        })
    }

    pub fn undo_revert(&mut self, undone: &Reverted) -> Result<()> {
        let reverted = self.reverted.take_if(|it| it.after == undone.after);
        let Some(reverted) = reverted else {
            bail!("there's no such revert");
        };
        let changed_since = |file: &&Changed| {
            let stopped_on = [&self.conflicts, &self.settled];
            let settled = stopped_on.iter().any(|it| it.contains_key(&file.path));
            let left = |tree| read(tree, &file.path) == file.after;
            !settled && !(left(&self.index) && left(&self.disk))
        };
        if let Some(file) = reverted.files.iter().find(changed_since) {
            let path = file.path.display().to_string();
            self.reverted = Some(reverted);
            bail!("{path} has changed since the revert");
        }
        for file in &reverted.files {
            for tree in [&mut self.index, &mut self.disk] {
                set(tree, &file.path, present(&file.before).cloned());
            }
        }
        self.conflicts.clear();
        self.end_settling();
        Ok(())
    }
}

/// Each file of `commit`, as it left it and as it was before.
fn taken_out(commit: &Recorded) -> Vec<(PathBuf, Version, Version)> {
    let mut files = Vec::new();
    for (file, (old, new)) in commit.files.iter().zip(&commit.versions) {
        let from: &Path = old_path(file);
        if from == file.path {
            files.push((file.path.clone(), new.clone(), old.clone()));
        } else {
            files.push((file.path.clone(), new.clone(), Version::Missing));
            files.push((from.to_path_buf(), Version::Missing, old.clone()));
        }
    }
    files
}

fn present(version: &Version) -> Option<&Version> {
    Some(version).filter(|version| **version != Version::Missing)
}

/// Git names a tree by what's in it.
fn tree_name(tree: &Tree) -> SharedString {
    let mut name = DefaultHasher::new();
    format!("{tree:?}").hash(&mut name);
    format!("{:040x}", name.finish()).into()
}
