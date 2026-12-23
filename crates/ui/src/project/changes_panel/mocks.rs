//! What mocks do to the Changes panel, as if a person had.

use gpui::{Context, Pixels, Point, Window};
use model::{FileKey, Notice, Source};

use super::{ChangesPanel, Rewrite};
use crate::{popover::PopoverHost, project::Control};

impl ChangesPanel {
    /// Shows `notice` on `control`, as if it had just been used.
    pub fn show_lasting(&mut self, control: Control, notice: Notice, cx: &mut Context<Self>) {
        self.notice.update(cx, |notices, cx| {
            notices.show_lasting(control, notice);
            cx.notify();
        });
    }

    /// Opens the Pull menu with the action at `highlighted` filled, as the pointer on it does.
    pub fn show_pull_menu(&mut self, highlighted: Option<usize>, cx: &mut Context<Self>) {
        self.pull_menu = true;
        self.pull_menu_highlighted = highlighted;
        cx.notify();
    }

    /// Presses Abort once, which asks before it aborts.
    pub fn arm_abort(&mut self, cx: &mut Context<Self>) {
        self.abort_armed = true;
        cx.notify();
    }

    /// Types `message` in the commit box.
    pub fn write_message(
        &mut self,
        message: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.message
            .update(cx, |input, cx| input.set_text(message, cx));
        self.focus_message(window, cx);
    }

    /// Shows the path of the `index`th uncommitted file at once, as if the pointer had rested
    /// on it.
    pub fn show_path(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(file) = self.worktree.changes(cx).uncommitted.get(index).cloned() else {
            return;
        };
        let key = FileKey {
            source: Source::Uncommitted,
            path: file.path,
        };
        self.hovered = Some(key.clone());
        self.tooltip = Some(key);
        cx.notify();
    }

    /// Shows the path of the `index`th uncommitted file as just copied.
    pub fn show_copied(&mut self, index: usize, cx: &mut Context<Self>) {
        self.show_path(index, cx);
        self.copied = Some(gpui::Task::ready(()));
    }

    /// Opens the newest commit's menu with `highlighted` filled, as if its row had been
    /// right-clicked at `position` in the window.
    pub fn show_commit_menu(
        &mut self,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_commit_menu(position, window, cx);
        self.menu.highlight(highlighted);
    }

    /// Opens the menu on the row of the uncommitted file at `path`, or the More button's with
    /// none, with `highlighted` filled, as if it had been opened at `position` in the window.
    pub fn show_changes_menu(
        &mut self,
        path: Option<&str>,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match path {
            Some(path) => self.open_file_menu(path.into(), position, window, cx),
            None => self.open_more_menu(position, window, cx),
        }
        self.menu.highlight(highlighted);
    }

    /// Opens the warning about `rewrite`, as picking it on a pushed commit does.
    pub fn show_rewrite_warning(
        &mut self,
        rewrite: Rewrite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_popover(rewrite, window, cx);
    }
}
