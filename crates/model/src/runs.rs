//! The runs of each worktree's run configurations: the last run of each, which keeps its output
//! until it runs again.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Subscription, WindowId};

use crate::{
    Backend, GridSize, Origin, PtyBackend, RunConfig, RunKind, Terminal, TerminalStatus, clock,
};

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
    window: Option<WindowId>,
    started: SystemTime,
    /// When it stopped running, once it has.
    ended: Option<SystemTime>,
    /// Stopped from Tarkka, so its exit isn't a failure.
    stopped: bool,
    /// Kept from the terminal's, so a view that shows only this redraws when it changes rather
    /// than at each output.
    status: RunStatus,
    _following: Subscription,
}

/// The run of a configuration started from `window` failed in the worktree at `folder`.
#[derive(Clone, Debug)]
pub struct RunFailed {
    pub folder: PathBuf,
    pub kind: RunKind,
    pub name: String,
    pub window: Option<WindowId>,
}

impl EventEmitter<RunFailed> for Runs {}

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

    pub fn status(&self) -> RunStatus {
        self.status
    }

    pub fn started(&self) -> SystemTime {
        self.started
    }

    /// When it stopped running, once it has.
    pub fn ended(&self) -> Option<SystemTime> {
        self.ended
    }

    fn status_from(&self, terminal: &TerminalStatus) -> RunStatus {
        match terminal {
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

    /// The last run of the `kind` of configuration named `name` in the worktree at `folder`.
    pub fn get(&self, folder: &Path, kind: RunKind, name: &str) -> Option<&Run> {
        Some(&self.runs[self.position(folder, kind, name)?])
    }

    fn position(&self, folder: &Path, kind: RunKind, name: &str) -> Option<usize> {
        (self.runs.iter()).position(|run| {
            run.folder == folder && run.config.kind == kind && run.config.name == name
        })
    }

    /// Runs `config` in the worktree at `folder` on an empty screen, stopping its last run first
    /// if that still runs. `window` is the one it's started from, if it's one.
    pub fn run(
        &mut self,
        folder: &Path,
        config: &RunConfig,
        window: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let started = self.now();
        let last = self.position(folder, config.kind, &config.name);
        if let Some(run) = last.map(|at| &mut self.runs[at])
            && run.config.command == config.command
        {
            run.window = window;
            run.started = started;
            run.ended = None;
            run.stopped = false;
            run.status = RunStatus::Running { since: started };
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
            _following: cx.observe(&terminal, Self::follow),
            terminal,
            window,
            started,
            ended: None,
            stopped: false,
            status: RunStatus::Running { since: started },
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

    /// Stops the run of the `kind` of configuration named `name` in the worktree at `folder`, if
    /// it runs.
    pub fn stop(&mut self, folder: &Path, kind: RunKind, name: &str, cx: &mut Context<Self>) {
        let Some(at) = self.position(folder, kind, name) else {
            return;
        };
        let run = &mut self.runs[at];
        if let RunStatus::Running { .. } = run.status {
            run.stopped = true;
            run.terminal.update(cx, |terminal, cx| terminal.end(cx));
        }
    }

    /// Stops every run in the worktree at `folder` and forgets them, output and all.
    pub(crate) fn end_in(&mut self, folder: &Path, cx: &mut Context<Self>) {
        for run in self.runs.extract_if(.., |run| run.folder == folder) {
            run.terminal.update(cx, |terminal, cx| terminal.end(cx));
            cx.notify();
        }
    }

    /// The folders something ran in.
    pub(crate) fn folders(&self) -> impl Iterator<Item = PathBuf> {
        self.runs.iter().map(|run| run.folder.clone())
    }

    /// Notices that `terminal`'s run changed how it's going, such as on exiting.
    fn follow(&mut self, terminal: Entity<Terminal>, cx: &mut Context<Self>) {
        let now = self.now();
        let Some(run) = self.runs.iter_mut().find(|run| run.terminal == terminal) else {
            return;
        };
        let status = run.status_from(terminal.read(cx).status());
        if status == run.status {
            return;
        }
        run.status = status;
        if !matches!(status, RunStatus::Running { .. }) {
            run.ended.get_or_insert(now);
        }
        if status == RunStatus::Failed {
            cx.emit(RunFailed {
                folder: run.folder.clone(),
                kind: run.config.kind,
                name: run.config.name.clone(),
                window: run.window,
            });
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
