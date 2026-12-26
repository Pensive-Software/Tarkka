//! The title bar's Run button for the worktree shown: picking a configuration, running and
//! stopping it, and how long its run has gone.

use std::time::SystemTime;

use components::{RunAction, RunButton, RunChoice, RunState};
use gpui::{App, Context, IntoElement, Window};
use model::{Notice, RunConfig, RunKind, RunStatus, Runs};

use super::{ButtonMenu, RunControl, Tarkka, screen::ShownProject};
use crate::{
    age::elapsed,
    popover::{self, PopoverHost},
    run_configs::{self, run_configs},
    settings::Place,
    view_callback, view_callback_with,
};

impl Tarkka {
    /// The Run button for the `shown` project's saved configurations. In a repository that isn't
    /// trusted, running asks for trust.
    pub(super) fn run_button(&self, shown: &ShownProject, cx: &Context<Self>) -> RunButton {
        let configs = run_configs(self.projects.read(cx), shown.id, cx);
        let selected = chosen(&configs, shown.run_choice.as_ref());
        let choices: Vec<RunChoice> = configs
            .into_iter()
            .map(|config| RunChoice {
                name: config.name.into(),
                command: config.command.into(),
                local: config.kind == RunKind::Local,
            })
            .collect();
        let state = match self.shown_run(cx) {
            Some((RunStatus::Running { since }, now)) => RunState::Running {
                elapsed: elapsed(now, since),
            },
            Some((RunStatus::Failed, _)) => RunState::Failed,
            Some((RunStatus::Ended, _)) => RunState::Ended,
            None => RunState::Idle,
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
        self.run_clock.tick_while(running, cx);
    }

    /// How the last run of the configuration the Run button shows is going, in the worktree
    /// shown, and the time now.
    pub(super) fn shown_run(&self, cx: &App) -> Option<(RunStatus, SystemTime)> {
        let (worktree, config) = self.shown_config(cx)?;
        let runs = Runs::try_global(cx)?.read(cx);
        let status = runs.get(&worktree, config.kind, &config.name)?.status();
        Some((status, runs.now()))
    }

    pub(super) fn shown_config(&self, cx: &App) -> Option<(std::path::PathBuf, RunConfig)> {
        let shown = self.screen.project()?;
        let mut configs = run_configs(self.projects.read(cx), shown.id, cx);
        let index = chosen(&configs, shown.run_choice.as_ref())?;
        let config = configs.swap_remove(index);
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
            let pressed = self.shown_config(cx);
            return self.ask_trust_to(project, window, cx, move |this, window, cx| {
                // Another command may have taken its place since, which nobody asked to run.
                if this.shown_config(cx) == pressed {
                    this.run_action(action, window, cx)
                }
            });
        }
        let notice = match action {
            RunAction::Choose(index) => {
                let configs = run_configs(self.projects.read(cx), project, cx);
                let choice = configs.into_iter().nth(index).map(|it| (it.kind, it.name));
                if let (Some(shown), Some(choice)) = (self.screen.project_mut(), choice) {
                    shown.run_choice = Some(choice);
                }
                cx.notify();
                return;
            }
            RunAction::EditConfigs => {
                let place = Place::Category(&run_configs::CATEGORY);
                return self.open_settings_at(place, window, cx);
            }
            RunAction::OpenLog => {
                let Some((_, config)) = self.shown_config(cx) else {
                    return;
                };
                if self.settings.is_some() {
                    self.close_settings(window, cx);
                }
                if let Some(shown) = self.screen.project() {
                    let main_view = shown.view.read(cx).main_view().clone();
                    main_view.update(cx, |main_view, cx| {
                        main_view.show_run_log(config.kind, &config.name, cx)
                    });
                }
                return;
            }
            RunAction::Run | RunAction::Stop | RunAction::Restart => {
                let Some((worktree, config)) = self.shown_config(cx) else {
                    return;
                };
                let runs = Runs::global(cx);
                if runs.read(cx).available() {
                    let window = window.window_handle().window_id();
                    runs.update(cx, |runs, cx| match action {
                        RunAction::Stop => runs.stop(&worktree, config.kind, &config.name, cx),
                        _ => runs.run(&worktree, &config, Some(window), cx),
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

/// Where the configuration picked as `choice` is among `configs`, or the first while none is
/// picked or the one picked is gone.
fn chosen(configs: &[RunConfig], choice: Option<&(RunKind, String)>) -> Option<usize> {
    let picked = choice.and_then(|(kind, name)| {
        configs
            .iter()
            .position(|config| config.kind == *kind && config.name == *name)
    });
    picked.or((!configs.is_empty()).then_some(0))
}
