//! The worktree's terminals in the main view: showing one in its tab, starting one and ending one.

use gpui::{App, AppContext, Context, Entity, Focusable, Window};
use model::{GridSize, Terminal, Terminals};

use super::tabs::Tab;
use crate::project::ProjectView;
use crate::terminal::TerminalView;

/// The size a shell starts at, until the main view lays it out.
const STARTING_SIZE: GridSize = GridSize { rows: 24, cols: 80 };

impl ProjectView {
    /// The terminal the main view shows, if it shows one.
    pub(crate) fn shown_terminal(&self, cx: &App) -> Option<Entity<Terminal>> {
        let view = terminal_view(self.half.tabs.selected()?)?;
        Some(view.read(cx).terminal().clone())
    }

    /// Shows the worktree's terminal used last, or starts one when it has none.
    pub(crate) fn show_last_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let terminals = Terminals::global(cx);
        let last = terminals
            .read(cx)
            .in_worktree(&self.worktree.path)
            .first()
            .cloned();
        match last {
            Some(terminal) => self.show_terminal(terminal, window, cx),
            None => self.open_terminal(window, cx),
        }
    }

    /// Starts a shell in the worktree and shows it.
    pub(crate) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        let terminal = Terminals::global(cx).update(cx, |terminals, cx| {
            terminals.open(&worktree, STARTING_SIZE, cx)
        });
        if let Some(terminal) = terminal {
            self.show_terminal(terminal, window, cx);
        }
    }

    /// Shows `terminal` in its tab, or in a new one, and focuses it.
    pub(crate) fn show_terminal(
        &mut self,
        terminal: Entity<Terminal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Terminals::global(cx).update(cx, |terminals, cx| terminals.used(&terminal, cx));
        let view = match self.terminal_tab(&terminal, cx) {
            Some(view) => view,
            None => cx.new(|cx| TerminalView::new(terminal, window, cx)),
        };
        self.open_tab(view.clone(), cx);
        window.focus(&view.focus_handle(cx), cx);
    }

    /// Ends `terminal`'s shell now, and closes its tab.
    pub(crate) fn end_terminal(&mut self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        Terminals::global(cx).update(cx, |terminals, cx| terminals.end(terminal, cx));
        let shows = |tab: &Tab, cx: &App| {
            terminal_view(tab).is_some_and(|view| view.read(cx).terminal() == terminal)
        };
        self.close_tabs(shows, cx);
    }

    /// The view in the tab that shows `terminal`, if one does.
    fn terminal_tab(&self, terminal: &Entity<Terminal>, cx: &App) -> Option<Entity<TerminalView>> {
        (self.tabs_of_both_halves())
            .filter_map(terminal_view)
            .find(|view| view.read(cx).terminal() == terminal)
    }
}

/// The terminal `tab` holds, if it holds one.
fn terminal_view(tab: &Tab) -> Option<Entity<TerminalView>> {
    match tab {
        Tab::Item(item) => item.view().downcast().ok(),
        Tab::File(_) => None,
    }
}
