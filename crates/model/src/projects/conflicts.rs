//! Reads the two sides of a conflicted file and what they started from, for showing them beside
//! the merged text.

use std::path::Path;

use anyhow::{Context as _, Result};
use gpui::{AppContext as _, Context, Entity, Task};

use super::Projects;
use crate::{
    BinaryConflict, Document, FileKey, FileOrigin, FileSource, FileVersions, GitBackend, Source,
    Version, document::Contents,
};

/// What the documents of a conflict are from, in place of a commit.
const SIDES: &str = "index";

/// A conflicted file as Git keeps it for each side, in read-only documents that color its lines.
#[derive(Clone)]
pub struct ConflictDocuments {
    /// Ours is its base and theirs its text.
    pub sides: Entity<Document>,
    /// What both sides started from, as its text. None when both added the file.
    pub base: Option<Entity<Document>>,
}

/// A conflicted file as it was read.
pub enum ConflictedFile {
    Text(ConflictDocuments),
    /// One of its versions isn't text, so it has no lines to settle it by.
    Binary(BinaryConflict),
}

impl ConflictedFile {
    /// Its sides, unless it's binary.
    pub fn documents(self) -> Option<ConflictDocuments> {
        match self {
            Self::Text(documents) => Some(documents),
            Self::Binary(_) => None,
        }
    }
}

impl Projects {
    /// Reads the conflicted file at `path` as each branch has it and as both started from it, off
    /// the UI thread.
    pub fn open_conflict_sides(
        &self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<ConflictedFile>> {
        let title = format!("Couldn't read both sides of {}", path.display());
        let read = {
            let path = path.to_path_buf();
            self.call_git(
                worktree,
                title,
                move |git, worktree, trust| {
                    let sides = git.conflict_sides(worktree, trust, &path)?;
                    Ok((sides, git.read_file(worktree, &path)?))
                },
                cx,
            )
        };
        let key = FileKey {
            source: Source::Commit(SIDES.into()),
            path: path.to_path_buf(),
        };
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let (sides, on_disk) = read.await?;
            let versions = [&sides.base, &sides.ours, &sides.theirs, &on_disk];
            if versions.map(Version::is_binary).contains(&true) {
                return Ok(ConflictedFile::Binary(BinaryConflict {
                    ours: sides.ours,
                    theirs: sides.theirs,
                    on_disk,
                }));
            }
            let source = FileSource {
                path: key.path.clone(),
                origin: FileOrigin::Commit(None),
            };
            let versions = |old, new| FileVersions {
                old,
                new,
                old_source: source.clone(),
                new_source: source.clone(),
            };
            let base =
                (sides.base != Version::Missing).then(|| versions(Version::Missing, sides.base));
            let sides = versions(sides.ours, sides.theirs);
            let (sides, base) = cx
                .background_executor()
                .spawn(async move { (Contents::new(sides), base.and_then(Contents::new)) })
                .await;
            let sides = sides.context("both sides are text")?;
            this.update(cx, |this, cx| {
                let mut open = |contents| {
                    let (git, languages) = (this.git.clone(), this.languages.clone());
                    cx.new(|_| {
                        Document::new(worktree.clone(), key.clone(), contents, languages, git)
                    })
                };
                ConflictedFile::Text(ConflictDocuments {
                    sides: open(sides),
                    base: base.map(open),
                })
            })
        })
    }

    /// Reads the file at `path` in `worktree` as it is on disk, off the UI thread.
    pub fn read_on_disk(
        &self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<Version>> {
        let title = format!("Couldn't read {}", path.display());
        let path = path.to_path_buf();
        let read = move |git: &dyn GitBackend, worktree: &Path, _| git.read_file(worktree, &path);
        self.call_git(worktree, title, read, cx)
    }
}

#[cfg(test)]
mod tests;
