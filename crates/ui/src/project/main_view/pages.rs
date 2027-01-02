//! Opens everything uncommitted, or everything a commit changed, as one page in a tab of its own,
//! and has it follow what Git reads.

use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, Focusable, Window};
use model::{CommentsOn, FileChange, FileKey, Load, Source, Unread};

use super::{
    MainView, MainViewEvent,
    tabs::{Tab, TabId},
};
use crate::{
    project::tab_options::{TABS, TabsMode},
    reading::{ReadingEvent, ReadingView, Subject},
    terminal::RunLogView,
};

impl MainView {
    /// Shows the file on its source's page, or in the editor when it has conflicts to settle.
    pub(in crate::project) fn show_change(&mut self, key: FileKey, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if (changes.uncommitted_file(&key)).is_some_and(|file| file.is_conflicted()) {
            return self.select(key, cx);
        }
        let Some(page) = self.open_page(&key.source, cx) else {
            return;
        };
        page.update(cx, |page, cx| page.go_to(key.path.clone(), cx));
        cx.emit(MainViewEvent::Picked(key));
    }

    /// Shows the page as it was left if it has a tab, or reads it again if it couldn't be read.
    /// Nothing uncommitted has no page to open. A commit is read from Git by its full SHA, whether
    /// or not the changes list it.
    pub(in crate::project) fn open_page(
        &mut self,
        source: &Source,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ReadingView>> {
        let page = match self.page(source, cx) {
            Some(page) => {
                if page.read(cx).unread().is_some() {
                    self.read_page(source, &page, cx);
                }
                page
            }
            None => self.new_page(source, cx)?,
        };
        self.open_tab(page.clone(), cx);
        if TABS.get_in(self.worktree.scope(), cx) == TabsMode::Off {
            let shown = TabId::Item(page.entity_id());
            let other = |tab: &Tab, cx: &App| {
                let keeps = match tab {
                    Tab::File(file) => file.unsaved(cx),
                    Tab::Item(_) => match tab.item_view::<ReadingView>() {
                        Some(page) => page.read(cx).has_unsent(cx),
                        None => tab.item_view::<RunLogView>().is_none(),
                    },
                };
                tab.id() != shown && !keeps
            };
            self.close_tabs(other, cx);
        }
        Some(page)
    }

    fn new_page(&mut self, source: &Source, cx: &mut Context<Self>) -> Option<Entity<ReadingView>> {
        if *source == Source::Uncommitted && self.worktree.changes(cx).uncommitted.is_empty() {
            return None;
        }
        let page = self.unread_page(source, cx)?;
        self.read_page(source, &page, cx);
        Some(page)
    }

    /// A page that [`Self::read_page`] is yet to read.
    pub(super) fn unread_page(
        &self,
        source: &Source,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ReadingView>> {
        let changes = self.worktree.changes(cx);
        let subject = match source {
            Source::Uncommitted => Subject::Uncommitted,
            Source::Commit(sha) => Subject::Commit {
                sha: sha.to_string(),
                title: (changes.commit(sha))
                    .map_or_else(String::new, |commit| commit.title.to_string()),
            },
            // The changes never list these files, so they have no page to open here.
            Source::Between { .. } | Source::Supplied { .. } => return None,
        };
        let projects = self.worktree.projects.clone();
        let (worktree, scope) = (self.worktree.path.clone(), self.worktree.scope());
        let on = CommentsOn::Changes {
            worktree: self.worktree.path.clone(),
            source: source.clone(),
        };
        let page = cx.new(|cx| {
            ReadingView::still_reading(subject, projects, cx)
                .listed_beside()
                .blames(worktree, scope, cx)
                .keeps_unsent(on, cx)
        });
        let of = source.clone();
        cx.subscribe(&page, move |this, page, event: &ReadingEvent, cx| {
            this.follow_page(&of, &page, event, cx)
        })
        .detach();
        Some(page)
    }

    pub(super) fn read_page(
        &mut self,
        source: &Source,
        page: &Entity<ReadingView>,
        cx: &mut Context<Self>,
    ) {
        let (projects, worktree) = (self.worktree.projects.clone(), self.worktree.path.clone());
        let commit = source.commit().cloned().map(|sha| {
            projects.update(cx, |projects, cx| projects.read_commit(&worktree, sha, cx))
        });
        let of = source.clone();
        let open = move |files: &[FileChange], cx: &mut App| {
            let paths = files.iter().map(|file| file.path.clone());
            projects.update(cx, |projects, cx| {
                projects.open_files(&worktree, &of, paths, cx)
            })
        };
        if let Some(commit) = commit {
            return page.update(cx, |page, cx| page.read_commit(commit, open, cx));
        }
        let Some(changes) = self.worktree.state.read(cx).changes().cloned() else {
            page.update(cx, |page, cx| page.wait_again(cx));
            let (projects, worktree) = (&self.worktree.projects, self.worktree.path.clone());
            let read = projects.update(cx, |projects, cx| projects.read_changes(worktree, cx));
            return read.detach();
        };
        self.followed = changes;
        let files = &self.followed.uncommitted;
        let openings = open(files, cx);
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
                self.select(key, cx);
            }
            ReadingEvent::ResolvePicked(path) => {
                cx.emit(MainViewEvent::ResolvePicked(path.clone()));
            }
            ReadingEvent::OpenBlamed(open) => {
                self.halves.use_half_with(&TabId::Item(page.entity_id()));
                self.open_blamed(open, cx);
            }
            ReadingEvent::ReadAgain => self.read_page(source, page, cx),
            ReadingEvent::Moved => self.report_selection(cx),
            ReadingEvent::Shown(document) => self.worktree.projects.update(cx, |projects, cx| {
                projects.analyze(&self.worktree.path, document, cx)
            }),
            ReadingEvent::OpenDefinition(key, offset) => {
                self.halves.use_half_with(&TabId::Item(page.entity_id()));
                cx.emit(MainViewEvent::OpenDefinition(key.clone(), *offset));
            }
            // Its tab closes it.
            ReadingEvent::Left => {}
            // Only a pull request is stacked.
            ReadingEvent::OpenStacked(_) => {}
        }
    }

    /// Closes the page when there are no files left. One that's yet to show waits for
    /// [`Self::read_if_unread`].
    pub(super) fn follow_uncommitted(&mut self, cx: &mut Context<Self>) {
        let source = Source::Uncommitted;
        let changes = match self.worktree.state.read(cx).changes_load().cloned() {
            Some(Load::Ready(changes)) => changes,
            Some(Load::Failed(why)) => {
                if let Some(page) = self.page(&source, cx) {
                    page.update(cx, |page, cx| page.failed(Unread::Failed(why), cx));
                }
                return;
            }
            Some(Load::Loading) | None => return,
        };
        if Arc::ptr_eq(&changes, &self.followed) {
            return;
        }
        if changes.uncommitted.is_empty() {
            self.close_page(&source, cx);
        }
        if let Some(page) = self.page(&source, cx)
            && !page.read(cx).is_untold()
        {
            self.read_page(&source, &page, cx);
        }
    }

    /// Keeps a page with comments that weren't sent.
    pub(super) fn close_page(&mut self, source: &Source, cx: &mut Context<Self>) {
        let done = |tab: &Tab, cx: &App| {
            page_of(tab, source, cx).is_some_and(|page| !page.read(cx).has_unsent(cx))
        };
        self.close_tabs(done, cx);
    }

    /// Returns the tab's file, or the one being read on a page.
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

    /// Gives the page the keyboard when nothing else has it, as after a click on a file beside it.
    pub(super) fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = match self.halves.used().tabs.selected() {
            Some(Tab::File(tab)) => tab.page.as_ref().map(|page| page.focus_handle(cx)),
            _ => self.shown_page().map(|page| page.focus_handle(cx)),
        };
        if let Some(page) = page
            && self.focus_handle.is_focused(window)
        {
            window.focus(&page, cx);
        }
    }

    pub(super) fn shown_page(&self) -> Option<Entity<ReadingView>> {
        self.halves.used().tabs.selected()?.item_view()
    }

    pub(super) fn page(&self, source: &Source, cx: &App) -> Option<Entity<ReadingView>> {
        (self.halves.tabs()).find_map(|tab| page_of(tab, source, cx))
    }
}

fn page_of(tab: &Tab, source: &Source, cx: &App) -> Option<Entity<ReadingView>> {
    let page = tab.item_view::<ReadingView>()?;
    let is_of = page.read(cx).source().as_ref() == Some(source);
    is_of.then_some(page)
}
