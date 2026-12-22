//! Discarding uncommitted files, from the Changes panel or the palette, and which file shows once
//! they're gone.

use std::path::{Path, PathBuf};

use gpui::{App, Context};
use model::{FileChange, FileKey, Source};

use super::{Panel, ProjectView};

impl ProjectView {
    /// Discards the uncommitted changes to the files at `paths`, and shows the Changes panel
    /// with its files unfolded, where the line that offers Undo takes their place. The file
    /// after them is shown when one of them was.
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
        let next = self.shown_after(&paths, cx);
        let worktree = self.worktree.path.clone();
        let discard = self
            .worktree
            .projects
            .update(cx, |projects, cx| projects.discard(&worktree, &paths, cx));
        cx.spawn(async move |this, cx| {
            if discard.await.is_ok() {
                this.update(cx, |this, cx| {
                    (this.main_view)
                        .update(cx, |main_view, cx| main_view.show_after_discard(next, cx))
                })
                .ok();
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

    /// The file to show once those at `paths` are discarded, if the selected file is one of
    /// them: the next one down the list that stays, or else the last one above. The outer none
    /// is for a selection the discard leaves alone.
    fn shown_after(&self, paths: &[PathBuf], cx: &App) -> Option<Option<FileKey>> {
        let selected = self.main_view.read(cx).selected_uncommitted()?;
        let changes = self.worktree.changes(cx);
        let files = &changes.uncommitted;
        let at = files.iter().position(|file| file.path == selected)?;
        if !paths.contains(&files[at].path) {
            return None;
        }
        let stays = |file: &&FileChange| !paths.contains(&file.path);
        let (above, below) = files.split_at(at);
        let next = below.iter().find(stays).or(above.iter().rfind(stays));
        Some(next.map(|file| uncommitted(&file.path)))
    }
}

fn uncommitted(path: &Path) -> FileKey {
    FileKey {
        source: Source::Uncommitted,
        path: path.to_path_buf(),
    }
}
