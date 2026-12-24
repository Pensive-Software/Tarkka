//! What mocks do to the main view, as if a person had.

use gpui::{Context, Focusable, Pixels, Point, Task, Window};
use model::{FileChange, Load, Opened, Source, conflicts};

use super::{MainView, close_unsaved::UnsavedClose, split::Side, tabs::Tab};
use crate::{popover::PopoverHost, reading::ReadingView};

impl MainView {
    /// Closes the shown tab, as its x does.
    pub(crate) fn close_shown_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.half.tabs.selected_index() {
            self.close_tab(index, window, cx);
        }
    }

    /// Shows the `index`th uncommitted file in the editor, with the page of them all closed.
    pub(crate) fn select_uncommitted(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(file) = self.worktree.changes(cx).uncommitted.get(index) {
            self.select_uncommitted_path(&file.path, cx);
            self.close_page(&Source::Uncommitted, cx);
        }
    }

    /// Has the page that shows read `files`, in place of what it was told to read.
    pub(crate) fn read_on_page(
        &mut self,
        files: Vec<(FileChange, Task<Load<Opened>>)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.shown_page() {
            page.update(cx, |page, cx| page.read(files, cx));
        }
    }

    /// Does something on the page that shows.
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

    /// Shows the spinner of the page that shows, without the wait before it.
    pub(crate) fn show_page_spinner(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.shown_page() {
            page.update(cx, |page, cx| page.show_spinner(cx));
        }
    }

    /// Focuses the editor and types `text` at the start of the selected file once it's open.
    pub(crate) fn type_when_open(
        &mut self,
        text: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.half.editor.focus_handle(cx), cx);
        let mut typed = false;
        cx.observe(&self.half.editor, move |_, editor, cx| {
            if !typed && editor.read(cx).document().is_some() {
                typed = true;
                editor.update(cx, |editor, cx| editor.type_at(0, text, cx));
            }
        })
        .detach();
    }

    /// Picks the `index`th symbol of the selected file, as clicking it in the symbol layout does.
    pub(crate) fn select_symbol(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(key) = self.selected().cloned() {
            self.select(key, Some(index), cx);
        }
    }

    /// Types in the files of the tabs at `typed` once they're open, then asks about closing the
    /// tabs at `closing`, as closing them under Manual saving does.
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

    /// [`Self::ask_to_close`], if the files are open yet.
    fn ask_once_open(
        &mut self,
        typed: &[usize],
        closing: &[usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let documents: Option<Vec<_>> = (typed.iter())
            .map(|&index| match self.half.tabs.get(index)? {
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
            .filter_map(|&index| self.half.tabs.get(index).map(Tab::id))
            .collect();
        self.open_popover(UnsavedClose { tabs }, window, cx);
        true
    }

    /// Settles the selected file's conflicts once it's open, as clicking through them does, and
    /// then marks it resolved if `mark` is set.
    pub fn settle_when_open(&mut self, mark: bool, cx: &mut Context<Self>) {
        let mut settled = false;
        cx.observe(&self.half.editor, move |this, editor, cx| {
            if !settled && editor.read(cx).conflict_count() > 0 {
                settled = true;
                editor.update(cx, |editor, cx| editor.settle_conflicts(cx));
                if mark {
                    this.resolve(false, cx);
                }
            }
        })
        .detach();
    }

    /// Replaces the selected file's first conflict with one of its markers once it's open, as
    /// settling it by hand can, and presses Mark resolved.
    pub fn leave_marker_when_open(&mut self, cx: &mut Context<Self>) {
        let mut left = false;
        cx.observe(&self.half.editor, move |this, editor, cx| {
            let Some(document) = editor.read(cx).document().cloned() else {
                return;
            };
            let first = conflicts(document.read(cx).text()).into_iter().next();
            let Some(conflict) = first.filter(|_| !left) else {
                return;
            };
            left = true;
            document.update(cx, |document, cx| {
                let start = document.text().line_to_byte(conflict.lines().start);
                let marker = document.text().line_to_byte(conflict.end());
                document.edit(start..marker, "    metrics.row_height\n", cx);
            });
            this.half.leaving_markers = Some(1);
        })
        .detach();
    }

    /// Shows the half a tab dropped on the main view's `side` would make, as if one were dragged
    /// there.
    pub(in crate::project) fn show_split_zone(&mut self, side: Side) {
        self.tab_drag.zone = Some(side);
    }

    /// Opens the menu on the tab at `index` with `highlighted` filled, as if it had been
    /// right-clicked at `position` in the window.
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
