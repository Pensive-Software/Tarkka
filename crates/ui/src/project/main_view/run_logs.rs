//! The worktree's run logs in the main view: showing a configuration's log in its tab, or in a
//! new one.

use gpui::{App, AppContext, Context, Entity};
use model::{RunKind, Runs};

use super::tabs::Tab;
use crate::project::ProjectView;
use crate::terminal::RunLogView;

impl ProjectView {
    /// Shows the log of the `kind` of configuration named `name` in this worktree, unless it
    /// hasn't run.
    pub(crate) fn show_run_log(&mut self, kind: RunKind, name: &str, cx: &mut Context<Self>) {
        let view = match self.run_log_tab(kind, name, cx) {
            Some(view) => view,
            None => {
                let runs = Runs::global(cx);
                let Some(run) = runs.read(cx).get(&self.worktree.path, kind, name) else {
                    return;
                };
                let (name, terminal) = (run.config().name.clone(), run.terminal().clone());
                let folder = self.worktree.path.clone();
                cx.new(|cx| RunLogView::new(folder, kind, name.into(), terminal, cx))
            }
        };
        self.open_tab(view, cx);
    }

    /// The view in the tab that shows the log of the `kind` of configuration named `name`, if
    /// one does.
    fn run_log_tab(&self, kind: RunKind, name: &str, cx: &App) -> Option<Entity<RunLogView>> {
        (self.tabs_of_both_halves())
            .filter_map(run_log_view)
            .find(|view| view.read(cx).shows(&self.worktree.path, kind, name))
    }
}

/// The run log `tab` holds, if it holds one.
fn run_log_view(tab: &Tab) -> Option<Entity<RunLogView>> {
    match tab {
        Tab::Item(item) => item.view().downcast().ok(),
        Tab::File(_) => None,
    }
}
