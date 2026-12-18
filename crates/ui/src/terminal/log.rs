//! A run's log in the main view: a header naming its configuration and how its run is going, then
//! what the run printed, which takes no typing.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use components::{IconName, Spinner};
use gpui::{
    App, Context, Entity, ScrollEvent, SharedString, Subscription, Window, div, prelude::*,
};
use model::{Exit, RunKind, RunStatus, Runs, Terminal, TerminalStatus};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{
    grid::{self, CursorShape},
    header, scroll,
};
use crate::{
    age::{age, elapsed},
    project::TabItem,
    ticking::Ticking,
};

pub(crate) struct RunLogView {
    /// The worktree the configuration runs in.
    folder: PathBuf,
    /// The configuration's kind and name.
    kind: RunKind,
    name: SharedString,
    /// What its last run prints.
    terminal: Entity<Terminal>,
    /// The part of a line a trackpad has scrolled that hasn't moved the screen yet.
    scrolled: f32,
    /// Moves the time a run has gone.
    clock: Ticking,
    /// Hears how the run goes, and a run that prints in a terminal of its own.
    _runs: Subscription,
    /// Redraws it as the run prints.
    _printing: Subscription,
}

impl RunLogView {
    /// The log of the runs of the `kind` of configuration named `name` in the worktree at
    /// `folder`, starting with the one printing in `terminal`.
    pub(crate) fn new(
        folder: PathBuf,
        kind: RunKind,
        name: SharedString,
        terminal: Entity<Terminal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let runs = Runs::global(cx);
        Self {
            folder,
            kind,
            name,
            _runs: cx.observe(&runs, Self::follow),
            _printing: cx.observe(&terminal, |_, _, cx| cx.notify()),
            terminal,
            scrolled: 0.,
            clock: Ticking::default(),
        }
    }

    /// Whether it's the log of the `kind` of configuration named `name` in the worktree at
    /// `folder`.
    pub(crate) fn shows(&self, folder: &Path, kind: RunKind, name: &str) -> bool {
        self.folder == folder && self.kind == kind && self.name == name
    }

    /// Follows a run whose command changed into the terminal it prints in now.
    fn follow(&mut self, runs: Entity<Runs>, cx: &mut Context<Self>) {
        let runs = runs.read(cx);
        let terminal =
            (runs.get(&self.folder, self.kind, &self.name)).map(|run| run.terminal().clone());
        if let Some(terminal) = terminal.filter(|terminal| *terminal != self.terminal) {
            self._printing = cx.observe(&terminal, |_, _, cx| cx.notify());
            self.terminal = terminal;
        }
        cx.notify();
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        scroll(&self.terminal, &mut self.scrolled, event, window, cx);
    }
}

/// How a run with `status` whose terminal is `terminal` is going, for the end of the header, such
/// as Running 0:42 or Exited with 101 · 2m ago.
fn going(
    status: RunStatus,
    terminal: &TerminalStatus,
    ended: Option<SystemTime>,
    now: SystemTime,
) -> SharedString {
    let ago = ended
        .map(|ended| format!(" · {} ago", age(now, ended)))
        .unwrap_or_default();
    match (status, terminal) {
        (RunStatus::Running { since }, _) => format!("Running {}", elapsed(now, since)),
        (_, TerminalStatus::Failed) => "Didn't start".into(),
        // Only a run Tarkka stopped ends without success. Windows gives its exit no signal.
        (RunStatus::Ended, TerminalStatus::Exited(exit)) if !exit.success() => {
            format!("Stopped{ago}")
        }
        (
            _,
            TerminalStatus::Exited(Exit {
                signal: Some(signal),
                ..
            }),
        ) => format!("{signal}{ago}"),
        (_, TerminalStatus::Exited(Exit { code, .. })) => format!("Exited with {code}{ago}"),
        (_, TerminalStatus::Starting | TerminalStatus::Running) => String::new(),
    }
    .into()
}

impl Render for RunLogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let runs = Runs::global(cx);
        let runs = runs.read(cx);
        let now = runs.now();
        let run = runs.get(&self.folder, self.kind, &self.name);
        let command = run.map(|run| SharedString::from(run.config().command.clone()));
        let going = run.map(|run| {
            let terminal = self.terminal.read(cx).status();
            (
                run.status(),
                going(run.status(), terminal, run.ended(), now),
            )
        });
        let running = matches!(going, Some((RunStatus::Running { .. }, _)));
        self.clock.tick_while(running, cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let fonts = &cx.theme().fonts;
        let status = going.map(|(status, text)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .text_color(match status {
                    RunStatus::Running { .. } => colors.text_muted,
                    RunStatus::Failed => colors.diff_removed,
                    RunStatus::Ended => colors.text_faint,
                })
                .when(running, |status| {
                    status.child(
                        Spinner::new("running")
                            .size(IconSize::Small)
                            .color(colors.text_muted),
                    )
                })
                .child(text)
        });
        let name = self.name.clone();
        let header = header(IconName::ScrollText, self.name.clone(), cx)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(fonts.code.clone())
                    .children(command),
            )
            .children(status);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(colors.surface_app)
            .child(header)
            .child(
                div()
                    .id("log")
                    .debug_selector(|| format!("log-{name}"))
                    .on_scroll(cx.listener(Self::scroll))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px_3()
                    .py(dp(6.))
                    .font_family(fonts.code.clone())
                    .typeset(density.terminal)
                    .text_color(colors.text)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(grid::grid(self.terminal.clone(), CursorShape::Hidden)),
                    ),
            )
    }
}

/// Closing it leaves the run going.
impl TabItem for RunLogView {
    fn label(&self, _: &App) -> SharedString {
        self.name.clone()
    }

    fn icon(&self) -> IconName {
        IconName::ScrollText
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use gpui::TestAppContext;
    use model::{
        RunConfig,
        fixtures::{FakePty, TARKKA_ROOT},
    };

    use super::*;

    #[test]
    fn a_stopped_run_says_so_with_or_without_a_signal() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let ended = Some(now - Duration::from_secs(120));
        let exited = |code, signal: Option<&str>| {
            TerminalStatus::Exited(Exit {
                code,
                signal: signal.map(Into::into),
            })
        };
        let stopped = |exit| going(RunStatus::Ended, &exit, ended, now);
        assert_eq!(stopped(exited(1, None)), "Stopped · 2m ago");
        assert_eq!(stopped(exited(1, Some("Killed"))), "Stopped · 2m ago");
        assert_eq!(stopped(exited(0, None)), "Exited with 0 · 2m ago");
        let failed = |exit| going(RunStatus::Failed, &exit, ended, now);
        assert_eq!(
            failed(exited(1, Some("Segmentation fault"))),
            "Segmentation fault · 2m ago"
        );
        assert_eq!(failed(exited(101, None)), "Exited with 101 · 2m ago");
    }

    #[gpui::test]
    fn a_log_follows_its_configuration_into_the_terminal_a_new_command_prints_in(
        cx: &mut TestAppContext,
    ) {
        let runs = cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))));
        cx.update(|cx| Runs::set_global(runs.clone(), cx));
        let folder = Path::new(TARKKA_ROOT);
        let run = |command: &str, cx: &mut TestAppContext| {
            let config = RunConfig {
                name: "app".into(),
                command: command.into(),
                kind: RunKind::Project,
            };
            runs.update(cx, |runs, cx| runs.run(folder, &config, cx));
            cx.run_until_parked();
            runs.read_with(cx, |runs, _| {
                runs.get(folder, RunKind::Project, "app")
                    .unwrap()
                    .terminal()
                    .clone()
            })
        };
        let first = run("echo one", cx);
        let log = cx.new(|cx| {
            RunLogView::new(
                folder.into(),
                RunKind::Project,
                "app".into(),
                first.clone(),
                cx,
            )
        });

        let second = run("echo two", cx);
        assert_ne!(second, first);
        log.read_with(cx, |log, _| assert_eq!(log.terminal, second));
    }
}
