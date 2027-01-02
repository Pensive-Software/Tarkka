//! Opens the tabs again that were open when the worktree last showed, and keeps Projects told of
//! those open now.

use gpui::{App, Context, Window};
use model::{FileKey, Load, OpenTab, OpenTabs, PageOf, Source, TabRow, TabSplit};

use super::{
    MainView,
    half::Half,
    halves::Which,
    rendered::View,
    split::Side,
    tabs::{FileTab, Tab, TabId, Tabs},
};
use crate::{
    project::tab_options::{TABS, TabsMode},
    reading::ReadingView,
};

impl MainView {
    /// What a tab has is read once it shows, so many tabs don't slow opening the worktree.
    pub(super) fn reopen_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let projects = self.worktree.projects.read(cx);
        let Some(tabs) = projects.remembered_tabs(&self.worktree.path).cloned() else {
            return;
        };
        self.unpicked = tabs.unpicked;
        self.halves[Which::First].tabs = self.reopened(&tabs.first, cx);
        if let Some(split) = &tabs.split {
            let mut second = Half::new(&self.worktree, window, cx);
            second.tabs = self.reopened(&split.second, cx);
            let side = if split.down {
                Side::Bottom
            } else {
                Side::Right
            };
            self.halves.split_with(second, side);
            if let Some(halves) = self.halves.split_mut() {
                halves.edge.share = f32::from(split.first_percent.clamp(10, 90)) / 100.;
            }
            if split.used {
                self.halves.use_half(Which::Second);
            }
            if TABS.get_in(self.worktree.scope(), cx) == TabsMode::Off {
                self.halves.join();
            }
        }
        self.reopened_unchecked = true;
        self.remembered = tabs;
        self.show_open_documents(cx);
        self.follow_worktree(cx);
    }

    /// A file that's open already costs nothing to show, and may have edits its tab has to mark.
    fn show_open_documents(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<_> = (self.halves.tabs())
            .filter_map(|tab| match tab {
                Tab::File(file) => Some(file.key.clone()),
                Tab::Item(_) => None,
            })
            .collect();
        for key in keys {
            if self.worktree.state.read(cx).document(&key).is_some() {
                self.open(key, cx);
            }
        }
    }

    /// Waits for the lists, which say what was renamed, and which files are still there.
    pub(super) fn read_if_unread(&mut self, which: Which, cx: &mut Context<Self>) {
        if let Some(tab) = self.halves[which].tabs.selected_file()
            && tab.unread()
            && self.lists_read(cx)
        {
            self.open(tab.key.clone(), cx);
        }
        let page = (self.halves[which].tabs.selected()).and_then(Tab::item_view::<ReadingView>);
        if let Some(page) = page.filter(|page| page.read(cx).is_untold())
            && let Some(source) = page.read(cx).source()
            && (source != Source::Uncommitted || !self.worktree.changes(cx).uncommitted.is_empty())
        {
            self.read_page(&source, &page, cx);
        }
    }

    fn lists_read(&self, cx: &App) -> bool {
        let state = self.worktree.state.read(cx);
        let changes_read = !matches!(state.changes_load(), None | Some(Load::Loading));
        changes_read && state.files().is_some()
    }

    /// Closes the reopened tabs of files the lists don't have, once they're read.
    pub(super) fn close_gone_reopened(&mut self, cx: &mut Context<Self>) {
        if !self.reopened_unchecked || !self.lists_read(cx) {
            return;
        }
        self.reopened_unchecked = false;
        let worktree = self.worktree.clone();
        let gone = |tab: &Tab, cx: &App| match tab {
            Tab::File(tab) => tab.unread() && worktree.file(&tab.key, cx).is_none(),
            Tab::Item(_) => false,
        };
        self.close_tabs(gone, cx);
    }

    /// Closes the file's reopened tab when reading it found nothing, as when it went after the
    /// lists were read. Returns whether it did.
    pub(super) fn close_if_gone(&mut self, key: &FileKey, cx: &mut Context<Self>) -> bool {
        let gone = self.halves.file_mut(key).is_some_and(|tab| {
            let document = tab.opened.document().map(|document| document.read(cx));
            tab.reopened && document.is_some_and(|it| !it.exists() && !it.is_dirty())
        });
        if gone {
            let id = TabId::File(key.clone());
            self.close_tabs(|tab, _| tab.id() == id, cx);
        }
        gone
    }

    /// Another window can show the same worktree, so this only says what changed in this one.
    pub(super) fn remember_tabs(&mut self, cx: &mut Context<Self>) {
        let tabs = self.open_tabs(cx);
        if tabs == self.remembered {
            return;
        }
        self.remembered = tabs.clone();
        let worktree = &self.worktree.path;
        (self.worktree.projects).update(cx, |it, cx| it.remember_tabs(worktree, tabs, cx));
    }

    fn open_tabs(&self, cx: &App) -> OpenTabs {
        let first = row(&self.halves[Which::First].tabs, cx);
        let split = self.halves.split().map(|split| TabSplit {
            down: split.edge.down,
            used: self.halves.which_used() == Which::Second,
            first_percent: (split.edge.share * 100.).round() as u8,
            second: row(&self.halves[Which::Second].tabs, cx),
        });
        let (first, split) = match split {
            Some(split) if first.tabs.is_empty() => (split.second, None),
            split => (first, split.filter(|split| !split.second.tabs.is_empty())),
        };
        OpenTabs {
            unpicked: self.unpicked,
            panel: self.rail.read(cx).panel().into(),
            first,
            split,
        }
    }

    fn reopened(&self, row: &TabRow, cx: &mut Context<Self>) -> Tabs {
        let mut tabs = Tabs::default();
        for (index, tab) in row.tabs.iter().enumerate() {
            let path = match tab {
                OpenTab::File(path) => path.clone(),
                OpenTab::Page { page } => {
                    let source = match page {
                        PageOf::Uncommitted => Source::Uncommitted,
                        PageOf::Commit(sha) => Source::Commit(sha.clone()),
                    };
                    if let Some(page) = self.unread_page(&source, cx) {
                        let observed = cx.observe(&page, |_, _, cx| cx.notify());
                        tabs.push(Tab::item(page, observed));
                    }
                    continue;
                }
            };
            let key = FileKey {
                source: Source::Uncommitted,
                path,
            };
            let preview = row.preview == Some(index);
            let view = if row.side_by_side.contains(&index) {
                View::Both
            } else if row.pages.contains(&index) {
                View::Page
            } else {
                View::Text
            };
            tabs.push(Tab::File(FileTab {
                reopened: true,
                view,
                ..FileTab::new(key, false, preview)
            }));
        }
        if let Some(selected) = row.selected.filter(|&index| index < tabs.len()) {
            tabs.select(selected);
        }
        tabs
    }
}

fn row(tabs: &Tabs, cx: &App) -> TabRow {
    let (open, remembered): (Vec<&Tab>, Vec<OpenTab>) = (tabs.iter())
        .filter_map(|tab| Some((tab, remembered(tab, cx)?)))
        .unzip();
    let files = || {
        (open.iter().enumerate()).filter_map(|(index, tab)| match tab {
            Tab::File(file) => Some((index, file)),
            Tab::Item(_) => None,
        })
    };
    let showing = |view| {
        let files = files().filter(|(_, file)| file.view == view);
        files.map(|(index, _)| index).collect()
    };
    TabRow {
        tabs: remembered,
        selected: (tabs.recent()).find_map(|id| open.iter().position(|tab| tab.id() == *id)),
        preview: files().find_map(|(index, file)| file.preview.then_some(index)),
        pages: showing(View::Page),
        side_by_side: showing(View::Both),
    }
}

/// `None` for a terminal or a log, and for a path that isn't Unicode, which can't be written down.
fn remembered(tab: &Tab, cx: &App) -> Option<OpenTab> {
    let source = match tab {
        Tab::File(file) => {
            let is_written =
                file.key.source == Source::Uncommitted && file.key.path.to_str().is_some();
            return is_written.then(|| OpenTab::File(file.key.path.clone()));
        }
        Tab::Item(_) => tab.item_view::<ReadingView>()?.read(cx).source()?,
    };
    let page = match source {
        Source::Uncommitted => PageOf::Uncommitted,
        Source::Commit(sha) => PageOf::Commit(sha),
        Source::Between { .. } | Source::Supplied { .. } => return None,
    };
    Some(OpenTab::Page { page })
}
