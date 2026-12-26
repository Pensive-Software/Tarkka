//! The title bar's Run button for the worktree shown: picking a configuration, running and
//! stopping it, and how long its run has gone. A long list of configurations has a field to find
//! one in.

use std::time::SystemTime;

use components::{RunAction, RunButton, RunChoice, RunState};
use gpui::{App, Context, Entity, Focusable, SharedString, Window, actions, div, prelude::*};
use model::{Notice, PACKAGE_FILE, PackageFile, ProjectId, RunConfig, RunKind, RunStatus, Runs};
use theme::dp;

use super::{ButtonMenu, RunControl, Tarkka, screen::ShownProject};
use crate::{
    age::elapsed,
    key_binding,
    popover::{self, PopoverHost},
    run_configs::{self, run_configs},
    search_field::search_field,
    settings::Place,
    text_input::{Changed, TextInput},
    view_callback, view_callback_with,
};

/// A longer list has a field to find in.
const LISTED: usize = 10;

actions!(run_button, [PickFound]);

const FIND: &str = "FindRun";

pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([key_binding("enter", PickFound, Some(FIND), cx)]);
}

impl Tarkka {
    /// The Run button for the `shown` project's saved configurations. In a repository that isn't
    /// trusted, running asks for trust.
    pub(super) fn run_button(
        &self,
        shown: &ShownProject,
        window: &Window,
        cx: &Context<Self>,
    ) -> RunButton {
        let configs = run_configs(self.projects.read(cx), shown.id, cx);
        let selected = chosen(&configs, shown.run_choice.as_ref());
        let choices = self.run_choices(shown.id, cx);
        let long = choices.len() > LISTED;
        let mut opened = self.button_menu.opened(&ButtonMenu::Run);
        if let Some(opened) = &mut opened {
            opened.highlighted = self.found_run(shown.id, cx);
        }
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
            .opened(opened)
            .when(long, |button| {
                let field = div()
                    .key_context(FIND)
                    // The menu's widest, so it keeps its width while typing narrows the list.
                    .w(dp(310.))
                    .on_action(cx.listener(Self::pick_found))
                    .child(search_field(&self.run_find, None, window, cx));
                button.find(field, self.run_find.read(cx).text().to_owned())
            })
            .on_open(view_callback(cx, Self::open_run_menu))
            .on_close(popover::dismiss(cx))
            .notice(
                self.run_notice
                    .tooltip(RunControl)
                    .map(IntoElement::into_any_element),
            )
            .outcome(self.run_notice.tone(RunControl))
            .on_action(view_callback_with(cx, Self::run_action))
    }

    pub(super) fn run_find(cx: &mut Context<Self>) -> Entity<TextInput> {
        let find = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Find a configuration", cx);
            input
        });
        cx.subscribe(&find, |_, _, _: &Changed, cx| cx.notify())
            .detach();
        find
    }

    fn run_choices(&self, project: ProjectId, cx: &App) -> Vec<RunChoice> {
        let projects = self.projects.read(cx);
        let scripts: SharedString = match projects.package_file(project) {
            PackageFile::Read { manager, .. } => {
                format!("{PACKAGE_FILE}, with {}", manager.name()).into()
            }
            PackageFile::Missing | PackageFile::Invalid => PACKAGE_FILE.into(),
        };
        let configs = run_configs(projects, project, cx).into_iter();
        let choices = configs.map(|config| RunChoice {
            command: config.does().to_owned().into(),
            name: config.name.into(),
            section: match config.kind {
                RunKind::Project => "Project".into(),
                RunKind::Local => "Local".into(),
                RunKind::Script => scripts.clone(),
            },
        });
        choices.collect()
    }

    /// The first configuration that holds what's typed in the open menu, which Enter picks.
    fn found_run(&self, project: ProjectId, cx: &App) -> Option<usize> {
        let typed = self.run_find.read(cx).text();
        let mut choices = self.run_choices(project, cx).into_iter();
        choices
            .position(|choice| choice.found_by(typed))
            .filter(|_| !typed.is_empty())
    }

    fn pick_found(&mut self, _: &PickFound, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.screen.project().map(|shown| shown.id);
        if let Some(index) = shown.and_then(|project| self.found_run(project, cx)) {
            self.run_action(RunAction::Choose(index), window, cx);
            self.close_popover(window, cx);
        }
    }

    /// Focuses the field to find in when the list is long.
    pub(super) fn open_run_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_find.update(cx, |find, cx| find.set_text("", cx));
        self.open_popover(ButtonMenu::Run, window, cx);
        let shown = self.screen.project().map(|shown| shown.id);
        if shown.is_some_and(|project| self.run_choices(project, cx).len() > LISTED) {
            window.focus(&self.run_find.focus_handle(cx), cx);
        }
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

/// The scripts the button starts on in a project with nothing but scripts, the first one there is.
/// The one the file happens to list first could be anything, such as `clean`.
const STARTING_SCRIPTS: [&str; 2] = ["dev", "start"];

/// Where the configuration picked as `choice` is among `configs`, or the one the button starts on
/// while none is picked or the one picked is gone.
fn chosen(configs: &[RunConfig], choice: Option<&(RunKind, String)>) -> Option<usize> {
    let picked = choice.and_then(|(kind, name)| {
        configs
            .iter()
            .position(|config| config.kind == *kind && config.name == *name)
    });
    picked.or_else(|| {
        let first = configs.first()?;
        let named = |name: &&str| configs.iter().position(|config| config.name == **name);
        let script = || STARTING_SCRIPTS.iter().find_map(named);
        let starting = (first.kind == RunKind::Script).then(script).flatten();
        Some(starting.unwrap_or(0))
    })
}
