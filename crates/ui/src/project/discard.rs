//! Discarding uncommitted files, from the Changes panel or the palette, and deleting files and
//! folders.

use std::path::{Path, PathBuf};

use gpui::Context;
use model::FileChange;

use super::{Panel, ProjectView};

impl ProjectView {
    /// Shows the Changes panel with its files unfolded, where the line that offers Undo takes the
    /// files' place.
    pub(crate) fn discard(&mut self, mut paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        paths.retain(|path| changes.file(path).is_some());
        if paths.is_empty() {
            return;
        }
        let again = paths.clone();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, |this, _, cx| this.discard(again, cx));
        if !trusted {
            return;
        }
        self.show_panel(Panel::Changes, cx);
        (self.changes_panel).update(cx, |panel, cx| panel.set_uncommitted_open(true, cx));
        let worktree = self.worktree.path.clone();
        let discard = self
            .worktree
            .projects
            .update(cx, |projects, cx| projects.discard(&worktree, &paths, cx));
        cx.spawn(async move |this, cx| {
            if discard.await.is_ok() {
                this.update(cx, |this, cx| this.close_gone_files(cx)).ok();
            }
        })
        .detach();
    }

    /// Discards a new file instead, which deletes it and offers Undo.
    pub(super) fn delete(&mut self, path: &Path, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if changes.offers_stash() && changes.file(path).is_some_and(FileChange::is_new) {
            return self.discard(vec![path.to_path_buf()], cx);
        }
        let path = path.to_path_buf();
        let again = path.clone();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.delete(&again, cx));
        if !trusted {
            return;
        }
        let worktree = self.worktree.path.clone();
        let delete = self
            .worktree
            .projects
            .update(cx, |projects, cx| projects.delete(&worktree, &path, cx));
        cx.spawn(async move |this, cx| {
            if delete.await.is_ok() {
                this.update(cx, |this, cx| {
                    (this.main_view).update(cx, |main_view, cx| main_view.close_files_in(&path, cx))
                })
                .ok();
            }
        })
        .detach();
    }

    pub(crate) fn discard_all(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if changes.uncommitted.is_empty() {
            return;
        }
        let trusted = self
            .worktree
            .trusted_or_ask(cx, |this, _, cx| this.discard_all(cx));
        if !trusted {
            return;
        }
        let paths = changes.uncommitted.iter().map(|file| file.path.clone());
        self.discard(paths.collect(), cx);
    }
}
