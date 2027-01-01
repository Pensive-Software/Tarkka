//! Opens the files again that were open when the worktree last showed, and keeps Projects told of
//! those open now.

use gpui::{App, Context, Window};
use model::{FileKey, Load, OpenTabs, Source, TabRow, TabSplit, Unpicked};

use super::{
    MainView,
    half::Half,
    halves::Which,
    split::Side,
    tabs::{FileTab, Tab, TabId, Tabs},
};
use crate::project::tab_options::{TABS, TabsMode};

impl MainView {
    /// A file is read once its tab shows, so many tabs don't slow opening the worktree.
    pub(super) fn reopen_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let projects = self.worktree.projects.read(cx);
        let Some(tabs) = projects.remembered_tabs(&self.worktree.path).cloned() else {
            return;
        };
        self.unpicked = tabs.unpicked;
        self.halves[Which::First].tabs = reopened(&tabs.first);
        if let Some(split) = &tabs.split {
            let mut second = Half::new(&self.worktree, window, cx);
            second.tabs = reopened(&split.second);
            let side = if split.down {
                Side::Bottom
            } else {
                Side::Right
            };
            self.halves.split_with(second, side);
            if let Some(halves) = self.halves.split_mut() {
                halves.share = f32::from(split.first_percent.clamp(10, 90)) / 100.;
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
        let tabs = self.open_tabs();
        if tabs == self.remembered {
            return;
        }
        self.remembered = tabs.clone();
        let worktree = &self.worktree.path;
        (self.worktree.projects).update(cx, |it, cx| it.remember_tabs(worktree, tabs, cx));
    }

    fn open_tabs(&self) -> OpenTabs {
        let first = row(&self.halves[Which::First].tabs);
        let split = self.halves.split().map(|split| TabSplit {
            down: split.down,
            used: self.halves.which_used() == Which::Second,
            first_percent: (split.share * 100.).round() as u8,
            second: row(&self.halves[Which::Second].tabs),
        });
        let (first, split) = match split {
            Some(split) if first.files.is_empty() => (split.second, None),
            split => (first, split.filter(|split| !split.second.files.is_empty())),
        };
        OpenTabs {
            unpicked: match self.shown_page() {
                Some(_) => Unpicked::LeftOnPage,
                None => self.unpicked,
            },
            first,
            split,
        }
    }
}

fn reopened(row: &TabRow) -> Tabs {
    let mut tabs = Tabs::default();
    for (index, path) in row.files.iter().enumerate() {
        let key = FileKey {
            source: Source::Uncommitted,
            path: path.clone(),
        };
        let preview = row.preview == Some(index);
        tabs.push(Tab::File(FileTab {
            reopened: true,
            rendered: row.pages.contains(&index),
            ..FileTab::new(key, false, preview)
        }));
    }
    if let Some(selected) = row.selected.filter(|&index| index < tabs.len()) {
        tabs.select(selected);
    }
    tabs
}

/// Leaves out a path that isn't Unicode, which can't be written down.
fn row(tabs: &Tabs) -> TabRow {
    let open: Vec<&FileTab> = (tabs.iter())
        .filter_map(|tab| match tab {
            Tab::File(file) => Some(file),
            Tab::Item(_) => None,
        })
        .filter(|file| file.key.source == Source::Uncommitted && file.key.path.to_str().is_some())
        .collect();
    let position = |id: &TabId| {
        open.iter()
            .position(|file| matches!(id, TabId::File(key) if *key == file.key))
    };
    TabRow {
        files: open.iter().map(|file| file.key.path.clone()).collect(),
        selected: tabs.recent().find_map(position),
        preview: open.iter().position(|file| file.preview),
        pages: (open.iter().enumerate())
            .filter(|(_, file)| file.rendered)
            .map(|(index, _)| index)
            .collect(),
    }
}
