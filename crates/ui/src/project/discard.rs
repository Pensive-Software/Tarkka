//! Discarding uncommitted files, from the Changes panel or the palette.

use std::path::PathBuf;

use gpui::Context;

use super::{Panel, ProjectView};

impl ProjectView {
    /// Discards the uncommitted changes to the files at `paths`, and shows the Changes panel
    /// with its files unfolded, where the line that offers Undo takes their place.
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

    /// [`Self::discard`] for every uncommitted file.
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
