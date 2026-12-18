//! The runs of each worktree's run configurations: the last run of each, which keeps its output
//! until it runs again.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use gpui::{App, AppContext, Context, Entity, Global};

use crate::{Backend, GridSize, Origin, PtyBackend, RunConfig, Terminal, TerminalStatus, clock};

/// The size a run starts at, until a view lays it out.
const STARTING_SIZE: GridSize = GridSize {
    rows: 24,
    cols: 120,
};

#[derive(Default)]
pub struct Runs {
    /// None where nothing can run, such as in a browser.
    backend: Option<Backend<dyn PtyBackend>>,
    runs: Vec<Run>,
    /// The time runs are timed from, fixed in mocks so they don't change. The clock otherwise.
    pub as_of: Option<SystemTime>,
}

/// The last run of a configuration in a worktree.
pub struct Run {
    folder: PathBuf,
    config: RunConfig,
    terminal: Entity<Terminal>,
    started: SystemTime,
    /// Stopped from Tarkka, so its exit isn't a failure.
    stopped: bool,
}

/// How a run is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Running {
        since: SystemTime,
    },
    /// It didn't start, or it exited without success on its own.
    Failed,
    /// It exited with success, or was stopped.
    Ended,
}

impl Run {
    pub fn config(&self) -> &RunConfig {
        &self.config
    }

    /// What it prints, and how it exited.
    pub fn terminal(&self) -> &Entity<Terminal> {
        &self.terminal
    }

    pub fn status(&self, cx: &App) -> RunStatus {
        match self.terminal.read(cx).status() {
            TerminalStatus::Starting | TerminalStatus::Running => RunStatus::Running {
                since: self.started,
            },
            TerminalStatus::Exited(exit) if exit.success() || self.stopped => RunStatus::Ended,
            TerminalStatus::Exited(_) | TerminalStatus::Failed => RunStatus::Failed,
        }
    }
}

struct GlobalRuns(Entity<Runs>);

impl Global for GlobalRuns {}

impl Runs {
    pub fn new(backend: Option<Arc<dyn PtyBackend>>) -> Self {
        Self {
            backend: backend.map(|backend| Backend::new(backend, Origin::Terminal)),
            ..Self::default()
        }
    }

    /// The app's runs, made with nothing able to run on first use.
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(runs) = Self::try_global(cx) {
            return runs;
        }
        let runs = cx.new(|_| Self::default());
        Self::set_global(runs.clone(), cx);
        runs
    }

    /// The app's runs, unless none were made yet.
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        Some(cx.try_global::<GlobalRuns>()?.0.clone())
    }

    pub fn set_global(runs: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalRuns(runs));
    }

    /// Whether a command can run here, so a view knows to offer it.
    pub fn available(&self) -> bool {
        self.backend.is_some()
    }

    pub fn now(&self) -> SystemTime {
        self.as_of.unwrap_or_else(clock::now)
    }

    /// The last run of the configuration named `name` in the worktree at `folder`.
    pub fn get(&self, folder: &Path, name: &str) -> Option<&Run> {
        Some(&self.runs[self.position(folder, name)?])
    }

    fn position(&self, folder: &Path, name: &str) -> Option<usize> {
        (self.runs.iter()).position(|run| run.folder == folder && run.config.name == name)
    }

    /// Runs `config` in the worktree at `folder` on an empty screen, stopping its last run first
    /// if that still runs.
    pub fn run(&mut self, folder: &Path, config: &RunConfig, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let started = self.now();
        let last = self.position(folder, &config.name);
        if let Some(run) = last.map(|at| &mut self.runs[at])
            && run.config.command == config.command
        {
            run.started = started;
            run.stopped = false;
            run.terminal.update(cx, |terminal, cx| terminal.restart(cx));
            cx.notify();
            return;
        }
        let terminal = cx.new(|cx| {
            let (folder, command) = (folder.to_path_buf(), config.command.clone());
            Terminal::run(backend, folder, command, STARTING_SIZE, cx)
        });
        let run = Run {
            folder: folder.to_path_buf(),
            config: config.clone(),
            terminal,
            started,
            stopped: false,
        };
        // A configuration whose command changed starts over in a terminal of its own.
        match last {
            Some(at) => {
                let last = std::mem::replace(&mut self.runs[at], run);
                last.terminal.update(cx, |terminal, cx| terminal.end(cx));
            }
            None => self.runs.push(run),
        }
        cx.notify();
    }

    /// Stops the run of the configuration named `name` in the worktree at `folder`, if it runs.
    pub fn stop(&mut self, folder: &Path, name: &str, cx: &mut Context<Self>) {
        if let Some(at) = self.position(folder, name) {
            let run = &mut self.runs[at];
            run.stopped = true;
            run.terminal.update(cx, |terminal, cx| terminal.end(cx));
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::fixtures::{FakePty, TARKKA_ROOT};

    fn runs(cx: &mut TestAppContext) -> Entity<Runs> {
        cx.new(|_| Runs::new(Some(Arc::new(FakePty::default()))))
    }

    fn config(name: &str, command: &str) -> RunConfig {
        RunConfig {
            name: name.into(),
            command: command.into(),
        }
    }

    fn run(runs: &Entity<Runs>, config: &RunConfig, cx: &mut TestAppContext) {
        runs.update(cx, |runs, cx| runs.run(Path::new(TARKKA_ROOT), config, cx));
        cx.run_until_parked();
    }

    fn status(runs: &Entity<Runs>, name: &str, cx: &mut TestAppContext) -> Option<RunStatus> {
        runs.read_with(cx, |runs, cx| {
            Some(runs.get(Path::new(TARKKA_ROOT), name)?.status(cx))
        })
    }

    fn terminal(runs: &Entity<Runs>, name: &str, cx: &mut TestAppContext) -> Entity<Terminal> {
        runs.read_with(cx, |runs, _| {
            let run = runs.get(Path::new(TARKKA_ROOT), name).unwrap();
            run.terminal().clone()
        })
    }

    #[gpui::test]
    fn a_run_fails_only_when_it_exits_without_success_on_its_own(cx: &mut TestAppContext) {
        let runs = runs(cx);
        run(&runs, &config("echo", "echo hi"), cx);
        assert_eq!(status(&runs, "echo", cx), Some(RunStatus::Ended));
        run(&runs, &config("demo", "cargo run --features demo"), cx);
        assert_eq!(status(&runs, "demo", cx), Some(RunStatus::Failed));

        run(&runs, &config("app", "cargo run"), cx);
        assert!(matches!(
            status(&runs, "app", cx),
            Some(RunStatus::Running { .. })
        ));
        runs.update(cx, |runs, cx| runs.stop(Path::new(TARKKA_ROOT), "app", cx));
        cx.run_until_parked();
        assert_eq!(status(&runs, "app", cx), Some(RunStatus::Ended));
    }

    #[gpui::test]
    fn running_again_starts_over_in_the_same_log(cx: &mut TestAppContext) {
        let runs = runs(cx);
        let app = config("app", "cargo run");
        run(&runs, &app, cx);
        let first = terminal(&runs, "app", cx);
        first.update(cx, |terminal, cx| terminal.write(b"typed", cx));
        cx.run_until_parked();

        run(&runs, &app, cx);
        assert_eq!(terminal(&runs, "app", cx), first);
        let screen = first.read_with(cx, |terminal, _| terminal.screen().contents());
        assert!(!screen.contains("typed"), "{screen}");
        assert!(matches!(
            status(&runs, "app", cx),
            Some(RunStatus::Running { .. })
        ));

        run(&runs, &config("app", "cargo run -p tarkka"), cx);
        assert_ne!(
            terminal(&runs, "app", cx),
            first,
            "a new command gets a new log"
        );
        let ended = first.read_with(cx, |terminal, _| terminal.status().clone());
        assert!(matches!(ended, TerminalStatus::Exited(_)), "{ended:?}");
    }
}
