//! Discarding uncommitted files, from the Changes panel or the palette, and which file shows once
//! they're gone.

use std::path::{Path, PathBuf};

use gpui::{App, Context};
use model::{FileChange, FileKey, Source};

use super::{Panel, ProjectView, main_view::tabs::Tab};

impl ProjectView {
    /// Discards the uncommitted changes to the files at `paths`, and shows the Changes panel
    /// with its files unfolded, where the line that offers Undo takes their place. The file
    /// after them is shown when one of them was.
    pub(crate) fn discard(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() || !self.worktree.trusted_or_ask(cx) {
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
                this.update(cx, |this, cx| this.show_after_discard(next, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// [`Self::discard`] for every uncommitted file.
    pub(crate) fn discard_all(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        let paths = changes.uncommitted.iter().map(|file| file.path.clone());
        self.discard(paths.collect(), cx);
    }

    /// The file to show once those at `paths` are discarded, if the selected file is one of
    /// them: the next one down the list that stays, or else the last one above. The outer none
    /// is for a selection the discard leaves alone.
    fn shown_after(&self, paths: &[PathBuf], cx: &App) -> Option<Option<FileKey>> {
        let selected = self.selected_uncommitted()?;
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

    fn show_after_discard(&mut self, next: Option<Option<FileKey>>, cx: &mut Context<Self>) {
        let Some(next) = next else {
            return;
        };
        let discarded = self.selected().cloned();
        // The next file shows first, so closing the discarded one doesn't go back to another.
        if let Some(key) = next.filter(|key| self.worktree.changes(cx).find(key).is_some()) {
            self.select(key, None, cx);
        }
        let shown = |tab: &Tab, _: &App| matches!(tab, Tab::File(tab) if Some(&tab.key) == discarded.as_ref());
        self.close_tabs(shown, cx);
        self.show_first_if_none(cx);
    }
}

fn uncommitted(path: &Path) -> FileKey {
    FileKey {
        source: Source::Uncommitted,
        path: path.to_path_buf(),
    }
}
