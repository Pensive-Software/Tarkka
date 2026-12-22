//! Reads the two sides of a conflicted file and what they started from, for showing them beside
//! the merged text.

use std::path::Path;

use anyhow::Result;
use gpui::{AppContext as _, Context, Entity, Task};

use super::Projects;
use crate::{
    Document, FileKey, FileOrigin, FileSource, FileVersions, Source, Version, document::Contents,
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

impl Projects {
    /// Reads the conflicted file at `path` as each branch has it and as both started from it, off
    /// the UI thread. None when a side is binary.
    pub fn open_conflict_sides(
        &self,
        worktree: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<Option<ConflictDocuments>>> {
        let title = format!("Couldn't read both sides of {}", path.display());
        let read = {
            let path = path.to_path_buf();
            self.call_git(
                worktree,
                title,
                move |git, worktree, trust| git.conflict_sides(worktree, trust, &path),
                cx,
            )
        };
        let key = FileKey {
            source: Source::Commit(SIDES.into()),
            path: path.to_path_buf(),
        };
        let worktree = worktree.to_path_buf();
        cx.spawn(async move |this, cx| {
            let sides = read.await?;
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
            this.update(cx, |this, cx| {
                let mut open = |contents| {
                    cx.new(|cx| {
                        let git = this.git.clone();
                        let mut document =
                            Document::new(worktree.clone(), key.clone(), contents, git);
                        document.set_languages(this.languages.clone(), cx);
                        document
                    })
                };
                Some(ConflictDocuments {
                    sides: open(sides?),
                    base: base.map(open),
                })
            })
        })
    }
}

#[cfg(test)]
mod tests;
