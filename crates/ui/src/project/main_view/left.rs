//! Goes back to what the main view showed before. A file or page that gave up its tab, as they do
//! while tabs are off, opens again where it was left.

use std::path::{Path, PathBuf};

use gpui::{App, Context, ListOffset, Window};
use model::{Runs, Source};

use super::{
    MainView,
    halves::Which,
    tabs::{FileTab, ItemTab, Tab, TabId},
};
use crate::{
    editor::Place,
    project::recent_views::{MOST, RecentView},
    reading::ReadingView,
    terminal::RunLogView,
};

/// Where files and pages were when their tabs closed, the one that closed last at the end.
#[derive(Default)]
pub(super) struct Left(Vec<(RecentView, LeftAt)>);

enum LeftAt {
    File(LeftFile),
    /// The file being read on a page.
    Reading(PathBuf),
}

/// How a file's tab showed it.
pub(super) struct LeftFile {
    /// `None` if the editor never showed it.
    place: Option<Box<Place>>,
    /// Whether it showed as a page.
    rendered: bool,
    /// The top of that page.
    page_top: Option<Box<ListOffset>>,
}

impl LeftFile {
    pub fn restore(self, tab: &mut FileTab) {
        tab.place = self.place;
        tab.rendered = self.rendered;
        tab.page_top = self.page_top;
    }
}

impl Left {
    fn keep(&mut self, view: RecentView, at: LeftAt) {
        self.0.retain(|(other, _)| *other != view);
        self.0.push((view, at));
        if self.0.len() > MOST {
            self.0.remove(0);
        }
    }

    fn take(&mut self, view: &RecentView) -> Option<LeftAt> {
        let index = self.0.iter().position(|(other, _)| other == view)?;
        Some(self.0.remove(index).1)
    }
}

/// `None` for a page of files that can't be read again.
pub(super) fn recent_view(tab: &Tab, cx: &App) -> Option<RecentView> {
    if let Some(page) = tab.item_view::<ReadingView>() {
        return page.read(cx).source().map(RecentView::Page);
    }
    if let Some(log) = tab.item_view::<RunLogView>() {
        let (kind, name) = log.read(cx).configuration();
        return Some(RecentView::RunLog(kind, name));
    }
    Some(match tab.id() {
        TabId::File(key) => RecentView::File(key),
        TabId::Item(id) => RecentView::Tab(id),
    })
}

impl MainView {
    pub(in crate::project) fn shown_view(&self, cx: &App) -> Option<RecentView> {
        recent_view(self.halves.used().tabs.selected()?, cx)
    }

    /// What every tab shows, the one selected last in each half first.
    pub(in crate::project) fn open_views(&self, cx: &App) -> Vec<RecentView> {
        let halves = self.halves.each();
        let tabs = halves.flat_map(|which| {
            let tabs = &self.halves[which].tabs;
            (tabs.recent()).filter_map(|id| tabs.get(tabs.position(id)?))
        });
        tabs.filter_map(|tab| recent_view(tab, cx)).collect()
    }

    /// The tab that has `view` open.
    pub(in crate::project) fn tab_of(&self, view: &RecentView, cx: &App) -> Option<&Tab> {
        (self.halves.tabs()).find(|tab| recent_view(tab, cx).as_ref() == Some(view))
    }

    pub(in crate::project) fn item_tab_of(&self, view: &RecentView, cx: &App) -> Option<&ItemTab> {
        match self.tab_of(view, cx)? {
            Tab::Item(item) => Some(item),
            Tab::File(_) => None,
        }
    }

    /// Whether it's open, or can be opened again, as a file can until it's deleted.
    pub(in crate::project) fn can_show(&self, view: &RecentView, cx: &App) -> bool {
        if self.tab_of(view, cx).is_some() {
            return true;
        }
        match view {
            RecentView::File(key) => self.worktree.file(key, cx).is_some(),
            RecentView::Page(Source::Uncommitted) => {
                !self.worktree.changes(cx).uncommitted.is_empty()
            }
            RecentView::Page(_) => true,
            RecentView::RunLog(kind, name) => Runs::try_global(cx).is_some_and(|runs| {
                let runs = runs.read(cx);
                runs.get(&self.worktree.path, *kind, name).is_some()
            }),
            RecentView::Tab(_)
            | RecentView::PullRequests
            | RecentView::PullRequest(_)
            | RecentView::Conflicts => false,
        }
    }

    /// Gives it the keyboard too.
    pub(in crate::project) fn go_back_to(
        &mut self,
        view: &RecentView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match view {
            RecentView::File(key) => {
                let left = match self.left.take(view) {
                    Some(LeftAt::File(left)) => Some(left),
                    _ => None,
                };
                self.select_at(key.clone(), left, cx);
            }
            RecentView::Page(source) => {
                let was_open = self.page(source, cx).is_some();
                let left = self.left.take(view).filter(|_| !was_open);
                let page = self.open_page(source, cx);
                if let (Some(page), Some(LeftAt::Reading(path))) = (page, left) {
                    page.update(cx, |page, cx| page.go_to(path, cx));
                }
            }
            RecentView::RunLog(kind, name) => self.show_run_log(*kind, name, cx),
            RecentView::Tab(id) => {
                let id = TabId::Item(*id);
                let which = self.halves.use_half_with(&id);
                if let Some(index) = self.halves[which].tabs.position(&id) {
                    self.select_tab(index, cx);
                }
            }
            RecentView::PullRequests | RecentView::PullRequest(_) | RecentView::Conflicts => return,
        }
        window.focus(&self.shown_focus(cx), cx);
    }

    /// Call it just before the tab at `index` closes.
    pub(super) fn keep_left(&mut self, which: Which, index: usize, cx: &App) {
        let half = &self.halves[which];
        let Some(tab) = half.tabs.get(index) else {
            return;
        };
        let at = match tab {
            Tab::File(file) => {
                let editor = half.editor.read(cx);
                let document = editor.document();
                let in_editor = document.is_some_and(|it| *it.read(cx).key() == file.key);
                let place = match in_editor {
                    true => Some(Box::new(editor.place())),
                    false => file.place.clone(),
                };
                Some(LeftAt::File(LeftFile {
                    place,
                    rendered: file.rendered,
                    page_top: match &file.page {
                        Some(page) => Some(Box::new(page.read(cx).top())),
                        None => file.page_top.clone(),
                    },
                }))
            }
            Tab::Item(_) => tab.item_view::<ReadingView>().and_then(|page| {
                let reading = page.read(cx).heading_for().map(Path::to_path_buf);
                reading.map(LeftAt::Reading)
            }),
        };
        if let (Some(view), Some(at)) = (recent_view(tab, cx), at) {
            self.left.keep(view, at);
        }
    }
}
