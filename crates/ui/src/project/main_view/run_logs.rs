//! Shows a configuration's run log in its tab, or in a new one: when asked to, and when its run
//! fails.

use gpui::{App, AppContext, Context, Entity, Subscription, Window};
use model::{RunFailed, RunKind, Runs};

use super::{
    MainView,
    tabs::{Tab, TabId},
};
use crate::terminal::{RunLogView, options::OPEN_FAILED_RUNS};

impl MainView {
    /// Does nothing when the configuration hasn't run.
    pub(crate) fn show_run_log(&mut self, kind: RunKind, name: &str, cx: &mut Context<Self>) {
        if let Some(log) = self.run_log(kind, name, cx) {
            self.open_tab(log, cx);
        }
    }

    /// The view in the configuration's log tab, or a new one. `None` when it hasn't run.
    fn run_log(
        &self,
        kind: RunKind,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Option<Entity<RunLogView>> {
        if let Some(log) = self.run_log_tab(kind, name, cx) {
            return Some(log);
        }
        let runs = Runs::global(cx);
        let run = runs.read(cx).get(&self.worktree.path, kind, name)?;
        let (name, terminal) = (run.config().name.clone(), run.terminal().clone());
        let folder = self.worktree.path.clone();
        Some(cx.new(|cx| RunLogView::new(folder, kind, name.into(), terminal, cx)))
    }

    fn run_log_tab(&self, kind: RunKind, name: &str, cx: &App) -> Option<Entity<RunLogView>> {
        (self.halves.tabs())
            .filter_map(Tab::item_view::<RunLogView>)
            .find(|view| view.read(cx).shows(&self.worktree.path, kind, name))
    }

    pub(super) fn note_typing(cx: &mut Context<Self>) -> Subscription {
        cx.observe_keystrokes(|this, _, window, cx| {
            if this.has_keyboard(window, cx) {
                this.typed = Some(Runs::global(cx).read(cx).now());
            }
        })
    }

    /// Whether keys go to what the half used last shows, rather than to a panel or a dialog.
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let shown = self.shown_focus(cx);
        shown != self.focus_handle && shown.contains_focused(window, cx)
    }

    pub(super) fn follow_failed_runs(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let runs = Runs::global(cx);
        cx.subscribe_in(&runs, window, |this, _, failed: &RunFailed, window, cx| {
            let here = failed.folder == this.worktree.path
                && failed.window == Some(window.window_handle().window_id());
            if here && OPEN_FAILED_RUNS.get_in(this.worktree.scope(), cx) {
                this.show_failed_run(failed, window, cx);
            }
        })
    }

    /// Shows the log in the half its tab is in, or in the one used last, behind what the user has
    /// typed in there since the run started.
    fn show_failed_run(&mut self, failed: &RunFailed, window: &Window, cx: &mut Context<Self>) {
        let Some(log) = self.run_log(failed.kind, &failed.name, cx) else {
            return;
        };
        let runs = Runs::global(cx);
        let run = (runs.read(cx)).get(&failed.folder, failed.kind, &failed.name);
        let typed = run.is_some_and(|run| self.typed > Some(run.started()));
        let id = TabId::Item(log.entity_id());
        let which = self.halves.which_has(&id);
        let tab = self.halves[which].tabs.position(&id);
        match tab {
            // The keyboard is in the other half, which stays the one used last.
            Some(index) if which != self.halves.which_used() => {
                self.halves[which].tabs.select(index);
                self.show_selected(which, cx);
            }
            _ if !(typed && self.has_keyboard(window, cx)) => self.open_tab(log, cx),
            Some(_) => {}
            None => {
                let observed = cx.observe(&log, |_, _, cx| cx.notify());
                self.halves[which]
                    .tabs
                    .push_behind(Tab::item(log, observed));
            }
        }
        cx.notify();
    }
}
