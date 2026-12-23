//! Opens everything uncommitted, or everything a commit changed, as one page in a tab of its own,
//! and has it follow what Git reads.

use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, Focusable, Window};
use model::{FileKey, Source};

use super::{
    MainView, MainViewEvent,
    tabs::{Tab, TabId},
};
use crate::{
    project::tab_options::{TABS, TabsMode},
    reading::{ReadingEvent, ReadingView, Subject},
};

impl MainView {
    /// Shows the changed file `key` names on its source's page, or in the editor when it has
    /// conflicts to settle, at `symbol` if one was picked.
    pub(in crate::project) fn show_change(
        &mut self,
        key: FileKey,
        symbol: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let changes = self.worktree.changes(cx);
        if (changes.find(&key)).is_some_and(|file| file.is_conflicted()) {
            return self.select(key, symbol, cx);
        }
        let Some(page) = self.open_page(&key.source, cx) else {
            return;
        };
        page.update(cx, |page, cx| page.go_to(key.path.clone(), cx));
        cx.emit(MainViewEvent::Picked(key));
    }

    /// Shows the page of what `source` changes, as it was left if it has a tab. One that changes
    /// nothing has no page to open.
    pub(in crate::project) fn open_page(
        &mut self,
        source: &Source,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ReadingView>> {
        let page = match self.page(source, cx) {
            Some(page) => page,
            None => self.new_page(source, cx)?,
        };
        self.open_tab(page.clone(), cx);
        if TABS.get_in(self.worktree.scope(), cx) == TabsMode::Off {
            let shown = TabId::Item(page.entity_id());
            let other = |tab: &Tab, cx: &App| {
                let keeps = match tab {
                    Tab::File(file) => file.unsaved(cx),
                    Tab::Item(_) => tab
                        .item_view::<ReadingView>()
                        .is_none_or(|page| page.read(cx).has_unsent(cx)),
                };
                tab.id() != shown && !keeps
            };
            self.close_tabs(other, cx);
        }
        Some(page)
    }

    fn new_page(&mut self, source: &Source, cx: &mut Context<Self>) -> Option<Entity<ReadingView>> {
        let changes = self.worktree.changes(cx);
        if changes.files(source).is_empty() {
            return None;
        }
        let subject = match source {
            Source::Uncommitted => Subject::Uncommitted,
            Source::Commit(sha) => Subject::Commit {
                sha: sha.to_string(),
                title: changes.commit(sha)?.title.to_string(),
            },
        };
        let (projects, worktree) = (self.worktree.projects.clone(), self.worktree.path.clone());
        let page = cx.new(|cx| {
            let page = ReadingView::still_reading(subject, cx).listed_beside();
            page.saved_in(projects, worktree, cx)
        });
        let of = source.clone();
        cx.subscribe(&page, move |this, page, event: &ReadingEvent, cx| {
            this.follow_page(&of, &page, event, cx)
        })
        .detach();
        self.read_page(source, &page, cx);
        Some(page)
    }

    /// Has `page` show the files `source` changes now.
    fn read_page(&mut self, source: &Source, page: &Entity<ReadingView>, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if *source == Source::Uncommitted {
            self.followed = changes.clone();
        }
        let files = changes.files(source);
        let paths = files.iter().map(|file| file.path.clone());
        let openings = self.worktree.projects.update(cx, |projects, cx| {
            projects.open_files(&self.worktree.path, source, paths, cx)
        });
        let files = files.iter().cloned().zip(openings).collect();
        page.update(cx, |page, cx| page.read(files, cx));
    }

    fn follow_page(
        &mut self,
        source: &Source,
        page: &Entity<ReadingView>,
        event: &ReadingEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ReadingEvent::ToggleStaged(path) => {
                cx.emit(MainViewEvent::ToggleStaged(path.clone()));
            }
            ReadingEvent::Open(path) => {
                let key = FileKey {
                    source: source.clone(),
                    path: path.clone(),
                };
                self.select(key, None, cx);
            }
            ReadingEvent::ReadAgain => self.read_page(source, page, cx),
            ReadingEvent::Moved => self.report_selection(cx),
            ReadingEvent::Shown(document) => self.worktree.projects.update(cx, |projects, cx| {
                projects.analyze(&self.worktree.path, document, cx)
            }),
        }
    }

    /// Has the uncommitted page show the files there are once they're read again, or closes it when
    /// there are none.
    pub(super) fn follow_uncommitted(&mut self, cx: &mut Context<Self>) {
        let source = Source::Uncommitted;
        let changes = self.worktree.changes(cx);
        if Arc::ptr_eq(&changes, &self.followed) {
            return;
        }
        if changes.uncommitted.is_empty() {
            self.close_page(&source, cx);
        }
        if let Some(page) = self.page(&source, cx) {
            self.read_page(&source, &page, cx);
        }
    }

    /// Closes the page of what `source` changed, unless it has comments that weren't sent.
    pub(super) fn close_page(&mut self, source: &Source, cx: &mut Context<Self>) {
        let done = |tab: &Tab, cx: &App| {
            page_of(tab, source, cx).is_some_and(|page| !page.read(cx).has_unsent(cx))
        };
        self.close_tabs(done, cx);
    }

    /// The file the half used last shows: its tab's, or the one being read on a page.
    pub(in crate::project) fn shown_file(&self, cx: &App) -> Option<FileKey> {
        if let Some(key) = self.selected() {
            return Some(key.clone());
        }
        let page = self.shown_page()?;
        let page = page.read(cx);
        Some(FileKey {
            source: page.source()?,
            path: page.reading()?.to_path_buf(),
        })
    }

    /// Gives the page that shows the keyboard when nothing in particular has it, as after a click
    /// on a file beside it.
    pub(super) fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_handle.is_focused(window)
            && let Some(page) = self.shown_page()
        {
            window.focus(&page.focus_handle(cx), cx);
        }
    }

    pub(super) fn shown_page(&self) -> Option<Entity<ReadingView>> {
        self.half.tabs.selected()?.item_view()
    }

    /// The page of what `source` changes, if a tab has it.
    fn page(&self, source: &Source, cx: &App) -> Option<Entity<ReadingView>> {
        (self.tabs_of_both_halves()).find_map(|tab| page_of(tab, source, cx))
    }
}

/// The page `tab` holds, if it's of what `source` changes.
fn page_of(tab: &Tab, source: &Source, cx: &App) -> Option<Entity<ReadingView>> {
    let page = tab.item_view::<ReadingView>()?;
    let is_of = page.read(cx).source().as_ref() == Some(source);
    is_of.then_some(page)
}
