//! The title bar's Run button for the worktree shown: picking a configuration, running and
//! stopping it, and how long its run has gone.

use std::time::{Duration, SystemTime};

use components::{RunAction, RunButton, RunChoice, RunState};
use gpui::{App, Context, IntoElement, SharedString, Window};
use model::{Notice, RunConfig, RunStatus, Runs};

use super::{ButtonMenu, RunControl, Tarkka, screen::ShownProject};
use crate::{
    popover::{self, PopoverHost},
    view_callback, view_callback_with,
};

impl Tarkka {
    /// The Run button for the `shown` project's saved configurations. In a repository that isn't
    /// trusted, running asks for trust.
    pub(super) fn run_button(&self, shown: &ShownProject, cx: &Context<Self>) -> RunButton {
        let choices: Vec<RunChoice> = self
            .projects
            .read(cx)
            .run_configs(shown.id)
            .iter()
            .map(|config| RunChoice {
                name: config.name.clone().into(),
                command: config.command.clone().into(),
            })
            .collect();
        let selected = (shown.run_choice < choices.len()).then_some(shown.run_choice);
        let state = match self.shown_run(cx) {
            Some((RunStatus::Running { since }, now)) => RunState::Running {
                elapsed: elapsed(now.duration_since(since).unwrap_or_default()),
            },
            Some((RunStatus::Failed, _)) => RunState::Failed,
            Some((RunStatus::Ended, _)) | None => RunState::Idle,
        };
        RunButton::new(choices, selected)
            .state(state)
            .opened(self.button_menu.opened(&ButtonMenu::Run))
            .on_open(view_callback(cx, |this: &mut Self, window, cx| {
                this.open_popover(ButtonMenu::Run, window, cx)
            }))
            .on_close(popover::dismiss(cx))
            .notice(
                self.run_notice
                    .tooltip(RunControl)
                    .map(IntoElement::into_any_element),
            )
            .outcome(self.run_notice.tone(RunControl))
            .on_action(view_callback_with(cx, Self::run_action))
    }

    /// Draws the window again each second while the run the Run button shows is going, so its
    /// time moves.
    pub(super) fn keep_run_time(&mut self, cx: &mut Context<Self>) {
        let running = matches!(self.shown_run(cx), Some((RunStatus::Running { .. }, _)));
        if !running || self.run_clock.is_some() {
            return;
        }
        self.run_clock = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            this.update(cx, |this, cx| {
                this.run_clock = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// How the last run of the configuration the Run button shows is going, in the worktree
    /// shown, and the time now.
    pub(super) fn shown_run(&self, cx: &App) -> Option<(RunStatus, SystemTime)> {
        let (worktree, config) = self.shown_config(cx)?;
        let runs = Runs::try_global(cx)?.read(cx);
        let status = runs.get(&worktree, &config.name)?.status(cx);
        Some((status, runs.now()))
    }

    /// The worktree shown, and the configuration its Run button runs.
    fn shown_config(&self, cx: &App) -> Option<(std::path::PathBuf, RunConfig)> {
        let shown = self.screen.project()?;
        let configs = self.projects.read(cx).run_configs(shown.id);
        let config = configs.get(shown.run_choice)?.clone();
        Some((shown.view.read(cx).worktree().to_path_buf(), config))
    }

    pub(super) fn run_action(
        &mut self,
        action: RunAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.screen.project().map(|shown| shown.id) else {
            return;
        };
        let starts = matches!(action, RunAction::Run | RunAction::Restart);
        if starts && self.projects.read(cx).untrusted(project) {
            return self.ask_trust(window, cx);
        }
        let notice = match action {
            RunAction::Choose(index) => {
                if let Some(shown) = self.screen.project_mut() {
                    shown.run_choice = index;
                }
                cx.notify();
                return;
            }
            RunAction::EditConfigs => Notice::not_wired("Editing run configurations"),
            RunAction::OpenLog => Notice::not_wired("The run log"),
            RunAction::Run | RunAction::Stop | RunAction::Restart => {
                let Some((worktree, config)) = self.shown_config(cx) else {
                    return;
                };
                let runs = Runs::global(cx);
                if runs.read(cx).available() {
                    runs.update(cx, |runs, cx| match action {
                        RunAction::Stop => runs.stop(&worktree, &config.name, cx),
                        _ => runs.run(&worktree, &config, cx),
                    });
                    cx.notify();
                    return;
                }
                Notice::hint("Running needs the desktop app")
            }
        };
        self.run_notice
            .show(RunControl, notice, |this| &mut this.run_notice, cx);
        cx.notify();
    }
}

/// How long a run has gone, such as 0:42 or 1:02:03.
fn elapsed(gone: Duration) -> SharedString {
    let seconds = gone.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runs_time_shows_hours_only_once_it_has_them() {
        let time = |seconds| elapsed(Duration::from_secs(seconds));
        assert_eq!(time(42), "0:42");
        assert_eq!(time(725), "12:05");
        assert_eq!(time(3723), "1:02:03");
    }
}
