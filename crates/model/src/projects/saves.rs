//! Keeps saving open files and running Git from overlapping, since both write the same files.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use futures::future;
use gpui::{App, AsyncApp, Context, Entity, Task, WeakEntity};

use super::Projects;
use crate::{Document, FileKey, Source, Staging, list_order};

impl Projects {
    /// The open files in `worktree` whose edits aren't all on disk, in [`list_order`].
    pub fn unsaved_files(&self, worktree: &Path, cx: &App) -> Vec<Entity<Document>> {
        let open = self.read_worktree(worktree, cx).into_iter();
        let open = open.flat_map(|state| state.open_documents());
        let mut unsaved: Vec<_> = open
            .map(|(_, document)| document)
            .filter(|document| document.read(cx).is_dirty())
            .collect();
        unsaved.sort_by_cached_key(|document| list_order(&document.read(cx).key().path));
        unsaved
    }

    /// Saves the files at `paths` for the write whose turn it is. Those that were staged whole are
    /// staged again, even when another can't be saved, so none is left with part of it unstaged.
    pub(super) fn save_as_staged(
        &self,
        worktree: &Path,
        paths: Vec<PathBuf>,
        cx: &Context<Self>,
    ) -> impl AsyncFnOnce(&WeakEntity<Self>, &mut AsyncApp) -> Result<()> + 'static {
        let changes = self.changes(worktree, cx);
        let staged_whole = |path: &&PathBuf| {
            let file = changes.and_then(|changes| changes.file(path));
            file.is_some_and(|file| file.staging() == Staging::Staged)
        };
        let staged: Vec<_> = paths.iter().filter(staged_whole).cloned().collect();
        let worktree = worktree.to_path_buf();
        async move |this, cx| {
            let saving = this.update(cx, |this, cx| this.save_files(&worktree, paths, cx))?;
            let saved = saving.await;
            let staging = this.update(cx, |this, cx| {
                let unsaved = |path: &PathBuf| {
                    let document = this.uncommitted_document(&worktree, path, cx);
                    document.is_some_and(|document| document.read(cx).is_dirty())
                };
                let staged: Vec<_> = staged.into_iter().filter(|path| !unsaved(path)).collect();
                this.call_git(
                    &worktree,
                    "Couldn't stage",
                    move |git, worktree, trust| git.set_staged(worktree, trust, &staged, true),
                    cx,
                )
            })?;
            staging.await?;
            saved
        }
    }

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
