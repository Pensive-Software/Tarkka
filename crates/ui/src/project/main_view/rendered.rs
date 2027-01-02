//! Which tabs show their Markdown file as a page, alone or beside its text, and the README, which a
//! project opens on.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Window};
use model::{FileKey, Source, Unpicked};

use super::{
    MainView,
    markdown_page::{FollowedTo, MarkdownPage},
    tabs::{FileTab, TabId},
};
use crate::project::Panel;

/// What shows of a file. Only a Markdown file has a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::project) enum View {
    Text,
    Both,
    Page,
}

impl MainView {
    pub(super) fn is_markdown(&self, key: &FileKey, cx: &App) -> bool {
        let projects = self.worktree.projects.read(cx);
        key.as_supplied().is_none() && projects.language(&key.path).as_str() == "markdown"
    }

    /// Beside the Changes panel, a file opens on its changes.
    pub(super) fn opens_as(&self, key: &FileKey, cx: &App) -> View {
        match self.rail.read(cx).panel() == Panel::Files && self.is_markdown(key, cx) {
            true => View::Page,
            false => View::Text,
        }
    }

    pub(super) fn show_as(&mut self, key: &FileKey, view: View, cx: &mut Context<Self>) {
        if let Some(tab) = self.halves.file_mut(key) {
            tab.view = view;
            self.follow_rendered(key, cx);
            cx.notify();
        }
    }

    /// Shows the text of the selected tab's file, such as to put the caret in it.
    pub(in crate::project) fn show_text(&mut self, cx: &mut Context<Self>) {
        let tab = self.halves.used().tabs.selected_file();
        if let Some(tab) = tab.filter(|tab| tab.view == View::Page) {
            self.show_as(&tab.key.clone(), View::Text, cx);
        }
    }

    pub(super) fn pick_view(
        &mut self,
        key: &FileKey,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.halves.use_half_with(&TabId::File(key.clone()));
        self.show_as(key, view, cx);
        window.focus(&self.shown_focus(cx), cx);
    }

    /// Makes the page of a tab that shows one once its document is open, and drops it once the tab
    /// shows text.
    pub(super) fn follow_rendered(&mut self, key: &FileKey, cx: &mut Context<Self>) {
        let Some(tab) = self.halves.file_mut(key) else {
            return;
        };
        let document = tab
            .opened
            .document()
            .filter(|_| tab.view != View::Text)
            .cloned();
        if document.is_some() && tab.page.is_some() {
            return;
        }
        tab.page = document.map(|document| {
            let worktree = self.worktree.clone();
            let top = tab.page_top.take().map(|top| *top);
            let page = cx.new(|cx| MarkdownPage::new(worktree, document, top, cx));
            cx.subscribe(&page, |this, _, FollowedTo(path), cx| {
                let key = FileKey {
                    source: Source::Uncommitted,
                    path: path.clone(),
                };
                this.select(key.clone(), cx);
                let is_text = |tab: &mut FileTab| tab.view == View::Text;
                if this.is_markdown(&key, cx) && this.halves.file_mut(&key).is_some_and(is_text) {
                    this.show_as(&key, View::Page, cx);
                }
            })
            .detach();
            page
        });
    }

    /// Opens the README beside the Files panel, unless a tab is open or the user closed them all.
    /// The next file takes its tab. Nobody asked for it, so one that's a link out of the worktree
    /// stays closed.
    pub(in crate::project) fn open_readme(&mut self, cx: &mut Context<Self>) {
        let files = self.worktree.files(cx);
        let Some(path) = files.as_ref().and_then(|files| readme(&files.files)) else {
            return;
        };
        let projects = self.worktree.projects.read(cx);
        let is_inside = projects.is_inside(&self.worktree.path, &path, cx);
        cx.spawn(async move |this, cx| {
            if is_inside.await {
                this.update(cx, |this, cx| this.show_readme(&path, cx)).ok();
            }
        })
        .detach();
    }

    fn show_readme(&mut self, path: &Path, cx: &mut Context<Self>) {
        let projects = self.worktree.projects.read(cx);
        let is_empty =
            self.halves.tabs().next().is_none() && projects.opens_afresh(&self.worktree.path);
        if is_empty && self.rail.read(cx).panel() == Panel::Files {
            self.select_uncommitted_path(path, cx);
            self.unpicked = Unpicked::OnReadme;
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
