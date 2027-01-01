//! Which tabs show their Markdown file as a page rather than as text, and the README, which a
//! project opens on.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Window};
use model::FileKey;

use super::{MainView, markdown_page::MarkdownPage, tabs::TabId};
use crate::project::Panel;

impl MainView {
    pub(super) fn is_markdown(&self, key: &FileKey, cx: &App) -> bool {
        let projects = self.worktree.projects.read(cx);
        key.as_supplied().is_none() && projects.language(&key.path).as_str() == "markdown"
    }

    /// Beside the Changes panel, a file opens on its changes.
    pub(super) fn opens_rendered(&self, key: &FileKey, cx: &App) -> bool {
        self.rail.read(cx).panel() == Panel::Files && self.is_markdown(key, cx)
    }

    /// Shows the file as a page, or as text.
    pub(super) fn show_rendered(&mut self, key: &FileKey, rendered: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.halves.file_mut(key) {
            tab.rendered = rendered;
            self.follow_rendered(key, cx);
            cx.notify();
        }
    }

    /// Shows the selected tab's file as text, such as to put the caret in it.
    pub(in crate::project) fn show_text(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.selected().cloned() {
            self.show_rendered(&key, false, cx);
        }
    }

    pub(super) fn pick_rendered(
        &mut self,
        key: &FileKey,
        rendered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.halves.use_half_with(&TabId::File(key.clone()));
        self.show_rendered(key, rendered, cx);
        window.focus(&self.shown_focus(cx), cx);
    }

    /// Makes the page of a tab that shows one once its document is open, and drops it once the tab
    /// shows text.
    pub(super) fn follow_rendered(&mut self, key: &FileKey, cx: &mut Context<Self>) {
        let Some(tab) = self.halves.file_mut(key) else {
            return;
        };
        let document = tab.opened.document().filter(|_| tab.rendered).cloned();
        if document.is_some() && tab.page.is_some() {
            return;
        }
        tab.page = document.map(|document| cx.new(|cx| MarkdownPage::new(document, cx)));
    }

    /// Opens the README beside the Files panel, unless a tab is open or the user closed them all.
    /// The next file takes its tab.
    pub(in crate::project) fn open_readme(&mut self, cx: &mut Context<Self>) {
        let projects = self.worktree.projects.read(cx);
        let is_empty =
            self.halves.tabs().next().is_none() && projects.opens_afresh(&self.worktree.path);
        if !is_empty || self.rail.read(cx).panel() != Panel::Files {
            return;
        }
        let files = self.worktree.files(cx);
        if let Some(readme) = files.as_ref().and_then(|files| readme(&files.files)) {
            self.select_uncommitted_path(&readme, cx);
            self.on_readme = true;
            for tab in self.halves.used_mut().tabs.files_mut() {
                tab.preview = true;
            }
        }
    }
}

/// The README at the root, whatever its case. `README.md` comes before one with another of
/// Markdown's endings.
fn readme(files: &[PathBuf]) -> Option<PathBuf> {
    let rank = |path: &Path| {
        let name = path.to_str()?.to_ascii_lowercase();
        ["readme.md", "readme.markdown", "readme.mdown", "readme.mkd"]
            .iter()
            .position(|known| *known == name)
    };
    let found = files.iter().filter_map(|path| Some((rank(path)?, path)));
    found.min().map(|(_, path)| path.clone())
}

#[cfg(test)]
mod tests;
