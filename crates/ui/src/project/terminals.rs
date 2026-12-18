//! The worktree's terminals in the main view: showing one in its tab, starting one and ending one.

use gpui::{App, AppContext, Context, Entity, Focusable, Window};
use model::{GridSize, Terminal, Terminals};

use super::{ProjectView, tabs::Tab};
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
            .in_worktree(&self.worktree)
            .first()
            .cloned();
        match last {
            Some(terminal) => self.show_terminal(terminal, window, cx),
            None => self.open_terminal(window, cx),
        }
    }

    /// Starts a shell in the worktree and shows it.
    pub(crate) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let worktree = self.worktree.clone();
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{TestAppContext, VisualTestContext};
    use model::{FileKey, Source, TerminalStatus, UNDO_FOR, fixtures::FakePty};

    use std::time::Duration;

    use super::*;
    use crate::{
        project::{
            tab_options::{TABS, TabsMode},
            tabs::TabId,
        },
        test_support::{click, project_window, run_frames},
    };

    /// A window on the tarkka sample's view, where terminals run the sample shell.
    async fn window_with_terminals(
        cx: &mut TestAppContext,
    ) -> (Entity<ProjectView>, &mut VisualTestContext) {
        let (view, _, cx) = project_window(model::fixtures::TARKKA_ROOT.into(), cx).await;
        cx.update(|_, cx| {
            let terminals = cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))));
            Terminals::set_global(terminals, cx);
        });
        (view, cx)
    }

    fn press_button(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| view.show_last_terminal(window, cx));
        cx.run_until_parked();
    }

    fn show_a_file(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| {
            let path = view.changes(cx).uncommitted[1].path.clone();
            let key = FileKey {
                source: Source::Uncommitted,
                path,
            };
            view.select(key, None, cx)
        });
        cx.run_until_parked();
    }

    fn listed(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Vec<Entity<Terminal>> {
        view.read_with(cx, |view, cx| {
            let terminals = Terminals::try_global(cx).unwrap();
            terminals.read(cx).in_worktree(&view.worktree).to_vec()
        })
    }

    fn shown(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> Option<Entity<Terminal>> {
        view.read_with(cx, |view, cx| view.shown_terminal(cx))
    }

    fn ended(terminal: &Entity<Terminal>, cx: &mut VisualTestContext) -> bool {
        terminal.read_with(cx, |terminal, _| {
            matches!(terminal.status(), TerminalStatus::Exited(_))
        })
    }

    async fn the_terminal_shows_again_after_a_file(mode: TabsMode, cx: &mut TestAppContext) {
        let (view, cx) = window_with_terminals(cx).await;
        cx.update(|_, cx| TABS.set(mode, cx));
        press_button(&view, cx);
        let started = listed(&view, cx);
        assert_eq!(started.len(), 1, "the button starts a terminal");
        assert_eq!(shown(&view, cx).as_ref(), started.first());

        show_a_file(&view, cx);
        assert_eq!(shown(&view, cx), None);
        press_button(&view, cx);
        assert_eq!(
            listed(&view, cx),
            started,
            "the same terminal, not a new one"
        );
        assert_eq!(shown(&view, cx).as_ref(), started.first());
        let items = view.read_with(cx, |view, _| {
            (view.half.tabs.iter())
                .filter(|tab| matches!(tab, Tab::Item(_)))
                .count()
        });
        assert_eq!(items, 1, "in the tab it had");
    }

    #[gpui::test]
    async fn with_tabs_the_button_shows_the_same_terminal_after_a_file(cx: &mut TestAppContext) {
        the_terminal_shows_again_after_a_file(TabsMode::PerFile, cx).await;
    }

    #[gpui::test]
    async fn with_tabs_off_the_button_shows_the_same_terminal_after_a_file(
        cx: &mut TestAppContext,
    ) {
        the_terminal_shows_again_after_a_file(TabsMode::Off, cx).await;
    }

    #[gpui::test]
    async fn the_button_shows_the_terminal_used_last(cx: &mut TestAppContext) {
        let (view, cx) = window_with_terminals(cx).await;
        press_button(&view, cx);
        let first = shown(&view, cx).unwrap();
        view.update_in(cx, |view, window, cx| view.open_terminal(window, cx));
        cx.run_until_parked();
        view.update_in(cx, |view, window, cx| {
            view.show_terminal(first.clone(), window, cx)
        });
        cx.run_until_parked();

        show_a_file(&view, cx);
        press_button(&view, cx);
        assert_eq!(shown(&view, cx), Some(first));
    }

    #[gpui::test]
    async fn clicking_into_a_terminal_makes_it_the_one_used_last(cx: &mut TestAppContext) {
        let (view, cx) = window_with_terminals(cx).await;
        cx.update(|window, _| window.activate_window());
        press_button(&view, cx);
        let first = shown(&view, cx).unwrap();
        view.update_in(cx, |view, window, cx| view.open_terminal(window, cx));
        cx.run_until_parked();

        let index = view.read_with(cx, |view, cx| {
            let tab = view.terminal_tab(&first, cx).unwrap();
            view.half
                .tabs
                .position(&TabId::Item(tab.entity_id()))
                .unwrap()
        });
        view.update(cx, |view, cx| view.select_tab(index, cx));
        run_frames(cx, Duration::from_millis(20));
        view.update_in(cx, |view, window, cx| {
            let tab = view.terminal_tab(&first, cx).unwrap();
            window.focus(&tab.focus_handle(cx), cx);
        });
        run_frames(cx, Duration::from_millis(20));

        show_a_file(&view, cx);
        press_button(&view, cx);
        assert_eq!(shown(&view, cx), Some(first));
    }

    #[gpui::test]
    async fn closing_a_terminals_tab_ends_its_shell_once_the_undo_time_passes(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = window_with_terminals(cx).await;
        press_button(&view, cx);
        let terminal = shown(&view, cx).unwrap();
        view.update_in(cx, |view, window, cx| {
            let index = view.half.tabs.selected_index().unwrap();
            view.close_tab(index, window, cx)
        });
        cx.run_until_parked();
        assert!(listed(&view, cx).is_empty());
        assert!(!ended(&terminal, cx), "it ends only once Undo is gone");

        cx.executor().advance_clock(UNDO_FOR);
        cx.run_until_parked();
        assert!(ended(&terminal, cx));
    }

    /// Shows a terminal and closes its tab, returning the terminal.
    fn close_a_terminal(
        view: &Entity<ProjectView>,
        cx: &mut VisualTestContext,
    ) -> Entity<Terminal> {
        press_button(view, cx);
        let terminal = shown(view, cx).unwrap();
        view.update_in(cx, |view, window, cx| {
            let index = view.half.tabs.selected_index().unwrap();
            view.close_tab(index, window, cx)
        });
        run_frames(cx, Duration::from_millis(20));
        terminal
    }

    async fn undo_brings_back_a_closed_terminal(mode: TabsMode, cx: &mut TestAppContext) {
        let (view, cx) = window_with_terminals(cx).await;
        cx.update(|_, cx| TABS.set(mode, cx));
        let terminal = close_a_terminal(&view, cx);
        assert_eq!(shown(&view, cx), None);

        let undo = cx.debug_bounds("toast-undo").expect("Undo isn't drawn");
        click(cx, undo.center());
        run_frames(cx, Duration::from_millis(20));
        assert_eq!(shown(&view, cx).as_ref(), Some(&terminal));
        assert_eq!(listed(&view, cx), std::slice::from_ref(&terminal));
        assert!(cx.debug_bounds("toast-undo").is_none());
        cx.executor().advance_clock(UNDO_FOR * 2);
        cx.run_until_parked();
        assert!(!ended(&terminal, cx));
    }

    #[gpui::test]
    async fn with_tabs_undo_brings_back_a_closed_terminal(cx: &mut TestAppContext) {
        undo_brings_back_a_closed_terminal(TabsMode::PerFile, cx).await;
    }

    #[gpui::test]
    async fn with_tabs_off_undo_brings_back_a_closed_terminal(cx: &mut TestAppContext) {
        undo_brings_back_a_closed_terminal(TabsMode::Off, cx).await;
    }

    #[gpui::test]
    async fn the_x_on_a_closed_terminals_toast_ends_its_shell_now(cx: &mut TestAppContext) {
        let (view, cx) = window_with_terminals(cx).await;
        let terminal = close_a_terminal(&view, cx);

        let close = cx.debug_bounds("toast-close").expect("the x isn't drawn");
        click(cx, close.center());
        run_frames(cx, Duration::from_millis(20));
        assert!(ended(&terminal, cx));
        assert!(cx.debug_bounds("toast-close").is_none());
    }

    #[gpui::test]
    async fn ending_a_terminal_from_the_menu_closes_its_tab(cx: &mut TestAppContext) {
        let (view, cx) = window_with_terminals(cx).await;
        press_button(&view, cx);
        let first = shown(&view, cx).unwrap();
        view.update_in(cx, |view, window, cx| view.open_terminal(window, cx));
        cx.run_until_parked();
        let second = shown(&view, cx).unwrap();

        view.update(cx, |view, cx| view.end_terminal(&first, cx));
        cx.run_until_parked();
        assert!(ended(&first, cx));
        assert_eq!(listed(&view, cx), vec![second.clone()]);
        let tab = view.read_with(cx, |view, cx| view.terminal_tab(&first, cx));
        assert!(tab.is_none(), "its tab closed");
        assert_eq!(shown(&view, cx), Some(second));
    }
}
