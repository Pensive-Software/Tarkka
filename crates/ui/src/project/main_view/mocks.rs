//! What mocks do to the main view, as if a person had.

use gpui::{Context, Focusable, Pixels, Point, Task, Window};
use model::{FileChange, Load, Opened, Source};

use super::{MainView, close_unsaved::UnsavedClose, rendered::View, split::Side, tabs::Tab};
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

    pub(crate) fn show_side_by_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.selected().cloned() {
            self.pick_view(&key, View::Both, window, cx);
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

    pub fn ask_to_close(
        &mut self,
        typed: &'static [usize],
        closing: &'static [usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let tabs = (closing.iter())
                .filter_map(|&index| this.halves.used().tabs.get(index).map(Tab::id))
                .collect();
            this.open_popover(UnsavedClose { tabs }, window, cx);
        };
        self.once_typed_in(typed, ask, window, cx);
    }

    /// Types in the tabs at `typed` once their files are open, and then does `then`.
    pub fn once_typed_in(
        &mut self,
        typed: &'static [usize],
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.type_in_tabs(typed, cx) {
            return then(self, window, cx);
        }
        let mut then = Some(then);
        let this = cx.entity();
        cx.observe_in(&this, window, move |this, _, window, cx| {
            if then.is_some()
                && this.type_in_tabs(typed, cx)
                && let Some(then) = then.take()
            {
                then(this, window, cx);
            }
        })
        .detach();
    }

    /// Returns false, and types in none, until the files are open.
    fn type_in_tabs(&mut self, typed: &[usize], cx: &mut Context<Self>) -> bool {
        let documents: Option<Vec<_>> = (typed.iter())
            .map(|&index| match self.halves.used().tabs.get(index)? {
                Tab::File(file) => file.opened.document().cloned(),
                Tab::Item(_) => None,
            })
            .collect();
        let opened = documents.is_some();
        for document in documents.into_iter().flatten() {
            document.update(cx, |document, cx| document.edit(0..0, "// TODO: ", cx));
        }
        opened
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
