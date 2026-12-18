//! The worktree's run logs in the main view: showing a configuration's log in its tab, or in a
//! new one.

use gpui::{App, AppContext, Context, Entity};
use model::Runs;

use super::{ProjectView, tabs::Tab};
use crate::terminal::RunLogView;

impl ProjectView {
    /// Shows the log of the configuration named `name` in this worktree, unless it hasn't run.
    pub(crate) fn show_run_log(&mut self, name: &str, cx: &mut Context<Self>) {
        let view = match self.run_log_tab(name, cx) {
            Some(view) => view,
            None => {
                let runs = Runs::global(cx);
                let Some(run) = runs.read(cx).get(&self.worktree, name) else {
                    return;
                };
                let (name, terminal) = (run.config().name.clone(), run.terminal().clone());
                let folder = self.worktree.clone();
                cx.new(|cx| RunLogView::new(folder, name.into(), terminal, cx))
            }
        };
        self.open_tab(view, cx);
    }

    /// The view in the tab that shows the log of the configuration named `name`, if one does.
    fn run_log_tab(&self, name: &str, cx: &App) -> Option<Entity<RunLogView>> {
        (self.tabs_of_both_halves())
            .filter_map(run_log_view)
            .find(|view| view.read(cx).shows(&self.worktree, name))
    }
}

/// The run log `tab` holds, if it holds one.
fn run_log_view(tab: &Tab) -> Option<Entity<RunLogView>> {
    match tab {
        Tab::Item(item) => item.view().downcast().ok(),
        Tab::File(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{TestAppContext, VisualTestContext};
    use model::{RunConfig, RunStatus, fixtures::FakePty};

    use super::*;
    use crate::{
        project::tab_options::{TABS, TabsMode},
        test_support::project_window,
    };

    /// A window on the tarkka sample's view, with `cargo run` running as the tarkka configuration.
    async fn window_with_a_run(
        cx: &mut TestAppContext,
    ) -> (Entity<ProjectView>, &mut VisualTestContext) {
        let (view, _, cx) = project_window(model::fixtures::TARKKA_ROOT.into(), cx).await;
        cx.update(|_, cx| {
            let runs = cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))));
            Runs::set_global(runs.clone(), cx);
            let config = RunConfig {
                name: "tarkka".into(),
                command: "cargo run".into(),
            };
            runs.update(cx, |runs, cx| {
                runs.run(model::fixtures::TARKKA_ROOT.as_ref(), &config, cx)
            });
        });
        cx.run_until_parked();
        (view, cx)
    }

    fn logs_open(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |view, _| {
            view.tabs_of_both_halves().filter_map(run_log_view).count()
        })
    }

    fn show_log(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| view.show_run_log("tarkka", cx));
        cx.run_until_parked();
    }

    async fn a_log_shows_in_one_tab(mode: TabsMode, cx: &mut TestAppContext) {
        let (view, cx) = window_with_a_run(cx).await;
        cx.update(|_, cx| TABS.set(mode, cx));
        show_log(&view, cx);
        show_log(&view, cx);
        assert_eq!(logs_open(&view, cx), 1);
    }

    #[gpui::test]
    async fn with_tabs_a_log_shows_in_one_tab(cx: &mut TestAppContext) {
        a_log_shows_in_one_tab(TabsMode::PerFile, cx).await;
    }

    #[gpui::test]
    async fn with_tabs_off_a_log_shows_in_one_tab(cx: &mut TestAppContext) {
        a_log_shows_in_one_tab(TabsMode::Off, cx).await;
    }

    #[gpui::test]
    async fn closing_a_logs_tab_leaves_its_run_going(cx: &mut TestAppContext) {
        let (view, cx) = window_with_a_run(cx).await;
        show_log(&view, cx);
        view.update_in(cx, |view, window, cx| {
            let index = view.half.tabs.selected_index().unwrap();
            view.close_tab(index, window, cx)
        });
        cx.run_until_parked();
        assert_eq!(logs_open(&view, cx), 0);
        let status = cx.update(|_, cx| {
            let runs = Runs::global(cx).read(cx);
            let run = runs.get(model::fixtures::TARKKA_ROOT.as_ref(), "tarkka");
            run.map(model::Run::status)
        });
        assert!(
            matches!(status, Some(RunStatus::Running { .. })),
            "{status:?}"
        );
    }
}
