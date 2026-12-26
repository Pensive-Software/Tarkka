//! Keeps saving open files and running Git from overlapping, since both write the same files.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use futures::future;
use gpui::{Context, Entity, Task};

use super::Projects;
use crate::{Document, FileKey, Source};

impl Projects {
    /// Saves the uncommitted files at `paths` that have edits to save. Fails when one can't be,
    /// which is reported as any failed save is.
    pub fn save_files(
        &self,
        worktree: &Path,
        paths: impl IntoIterator<Item = PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let unsaved = paths.into_iter().filter_map(|path| {
            let document = self.uncommitted_document(worktree, &path, cx)?;
            let saved = document.update(cx, |it, cx| it.is_dirty().then(|| it.saved(cx)))?;
            Some(async move {
                match saved.await {
                    true => Ok(()),
                    false => Err(anyhow!(
                        "{} has edits that couldn't be saved",
                        path.display()
                    )),
                }
            })
        });
        let saves = future::join_all(unsaved.collect::<Vec<_>>());
        cx.background_executor()
            .spawn(async move { saves.await.into_iter().collect() })
    }

    /// Ends once every save under way in `worktree` has, for Git to run after.
    pub(super) fn saves_under_way(&self, worktree: &Path, cx: &mut Context<Self>) -> Task<()> {
        let open = self.read_worktree(worktree, cx);
        let open: Vec<_> = open
            .into_iter()
            .flat_map(|state| state.open_documents())
            .map(|(_, document)| document)
            .filter(|document| document.read(cx).is_saving())
            .collect();
        let saves = open
            .into_iter()
            .map(|document| document.update(cx, |it, cx| it.finish_saves(cx)));
        let saves = future::join_all(saves.collect::<Vec<_>>());
        cx.background_executor().spawn(async move {
            saves.await;
        })
    }

    /// The file at `path` as it's open to edit, if it is.
    pub(super) fn uncommitted_document(
        &self,
        worktree: &Path,
        path: &Path,
        cx: &Context<Self>,
    ) -> Option<Entity<Document>> {
        self.read_worktree(worktree, cx)?.document(&FileKey {
            source: Source::Uncommitted,
            path: path.to_path_buf(),
        })
    }
}

#[cfg(test)]
mod tests;
