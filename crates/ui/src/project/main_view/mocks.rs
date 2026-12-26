//! What mocks do to the main view, as if a person had.

use gpui::{Context, Focusable, Pixels, Point, Task, Window};
use model::{FileChange, Load, Opened, Source};

use super::{MainView, close_unsaved::UnsavedClose, split::Side, tabs::Tab};
use crate::{popover::PopoverHost, reading::ReadingView};

impl MainView {
    pub(crate) fn close_shown_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.halves.used().tabs.selected_index() {
            self.close_tab(index, window, cx);
        }
    }

    /// Also closes the page that shows every uncommitted file.
    pub(crate) fn select_uncommitted(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.worktree.changes(cx).uncommitted.get(index) {
            self.select_uncommitted_path(&file.path, cx);
            self.close_page(&Source::Uncommitted, cx);
        }
    }

    /// Replaces what the page was told to read.
    pub(crate) fn read_on_page(
        &mut self,
        files: Vec<(FileChange, Task<Load<Opened>>)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.shown_page() {
            page.update(cx, |page, cx| page.read(files, cx));
        }
    }

    pub(crate) fn on_page(
        &self,
        then: impl FnOnce(&mut ReadingView, &mut Window, &mut Context<ReadingView>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.shown_page() {
            page.update(cx, |page, cx| then(page, window, cx));
        }
    }

    /// Skips the wait that comes before the spinner.
    pub(crate) fn show_page_spinner(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.shown_page() {
            page.update(cx, |page, cx| page.show_spinner(cx));
        }
    }

    pub(crate) fn type_when_open(
        &mut self,
        text: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.halves.used().editor.focus_handle(cx), cx);
        let mut typed = false;
        cx.observe(&self.halves.used().editor, move |_, editor, cx| {
            if !typed && editor.read(cx).document().is_some() {
                typed = true;
                editor.update(cx, |editor, cx| editor.type_at(0, text, cx));
            }
        })
        .detach();
    }

    /// Waits until the files are open.
    pub fn ask_to_close(
        &mut self,
        typed: &'static [usize],
        closing: &'static [usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ask_once_open(typed, closing, window, cx) {
            return;
        }
        let mut asked = false;
        let this = cx.entity();
        cx.observe_in(&this, window, move |this, _, window, cx| {
            asked = asked || this.ask_once_open(typed, closing, window, cx);
        })
        .detach();
    }

    /// Does nothing until the files are open.
    fn ask_once_open(
        &mut self,
        typed: &[usize],
        closing: &[usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let documents: Option<Vec<_>> = (typed.iter())
            .map(|&index| match self.halves.used().tabs.get(index)? {
                Tab::File(file) => file.opened.document().cloned(),
                Tab::Item(_) => None,
            })
            .collect();
        let Some(documents) = documents else {
            return false;
        };
        for document in documents {
            document.update(cx, |document, cx| document.edit(0..0, "// TODO: ", cx));
        }
        let tabs = (closing.iter())
            .filter_map(|&index| self.halves.used().tabs.get(index).map(Tab::id))
            .collect();
        self.open_popover(UnsavedClose { tabs }, window, cx);
        true
    }

    pub(in crate::project) fn show_split_zone(&mut self, side: Side) {
        self.tab_drag.zone = Some(side);
    }

    pub fn show_tab_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab_menu(index, position, window, cx);
        self.tab_menu.highlight(highlighted);
    }
}
