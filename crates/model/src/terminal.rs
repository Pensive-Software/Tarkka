//! A shell running in a worktree's folder, or a command it runs, and the screen it has drawn,
//! which a terminal emulator keeps from the bytes it prints.

use std::path::{Path, PathBuf};

use futures::StreamExt;
use gpui::{Context, SharedString, Task};

use crate::{Backend, Emulator, Exit, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalStatus {
    Starting,
    Running,
    Exited(Exit),
    /// The shell didn't start. The notices say why.
    Failed,
}

pub struct Terminal {
    backend: Backend<dyn PtyBackend>,
    folder: PathBuf,
    /// What the shell runs and exits with, for a run. None for a shell that waits for typing.
    command: Option<String>,
    size: GridSize,
    emulator: Emulator,
    status: TerminalStatus,
    /// What runs, once it has started.
    program: Option<SharedString>,
    process: Option<Box<dyn PtyProcess>>,
    /// What was typed before the shell started, which it gets once it does.
    typed: Vec<u8>,
    _running: Task<()>,
}

impl Terminal {
    /// Starts a shell in `folder`, with a screen of `size`.
    pub(crate) fn new(
        backend: Backend<dyn PtyBackend>,
        folder: PathBuf,
        size: GridSize,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::starting(backend, folder, None, size, cx)
    }

    /// Has the shell run `command` in `folder`, with a screen of `size`.
    pub(crate) fn run(
        backend: Backend<dyn PtyBackend>,
        folder: PathBuf,
        command: String,
        size: GridSize,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::starting(backend, folder, Some(command), size, cx)
    }

    fn starting(
        backend: Backend<dyn PtyBackend>,
        folder: PathBuf,
        command: Option<String>,
        size: GridSize,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut terminal = Self {
            backend,
            folder,
            command,
            size,
            emulator: Emulator::new(size),
            status: TerminalStatus::Starting,
            program: None,
            process: None,
            typed: Vec::new(),
            _running: Task::ready(()),
        };
        terminal.start(cx);
        terminal
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn status(&self) -> &TerminalStatus {
        &self.status
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.emulator.screen()
    }

    /// What runs, such as zsh. None while it starts, or if it didn't.
    pub fn program(&self) -> Option<&SharedString> {
        self.program.as_ref()
    }

    /// The title the program set, or else the program's name, such as zsh. None while it starts.
    pub fn title(&self) -> Option<SharedString> {
        let title = self.emulator.title().cloned();
        title.or_else(|| self.program.clone())
    }

    /// Sends `bytes` as if they were typed, showing the newest output again. Once the shell has
    /// ended they go nowhere.
    pub fn write(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if self.emulator.scrolled_back() > 0 {
            self.emulator.scroll_back(0);
            cx.notify();
        }
        if let Some(process) = &self.process {
            process.write(bytes).ok();
        } else if self.status == TerminalStatus::Starting {
            self.typed.extend_from_slice(bytes);
        }
    }

    /// Scrolls `lines` toward older output, or toward newer output for a negative count.
    pub fn scroll(&mut self, lines: isize, cx: &mut Context<Self>) {
        let back = self.emulator.scrolled_back().saturating_add_signed(lines);
        self.emulator.scroll_back(back);
        cx.notify();
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    pub fn resize(&mut self, size: GridSize, cx: &mut Context<Self>) {
        if size == self.size {
            return;
        }
        self.size = size;
        self.emulator.resize(size);
        if let Some(process) = &self.process {
            process.resize(size).ok();
        }
        cx.notify();
    }

    /// Starts the shell again on an empty screen, stopping it first if it still runs.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        self.end(cx);
        self.start(cx);
    }

    /// Stops the shell, if it still runs or is starting.
    pub fn end(&mut self, cx: &mut Context<Self>) {
        if self.status == TerminalStatus::Starting {
            // Dropping the start drops the shell it returns.
            self._running = Task::ready(());
            self.status = TerminalStatus::Exited(Exit::killed());
            cx.notify();
        }
        self.process.take();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.emulator = Emulator::new(self.size);
        self.status = TerminalStatus::Starting;
        self.program = None;
        let (folder, command, size) = (self.folder.clone(), self.command.clone(), self.size);
        let failure = match &command {
            Some(command) => format!("Couldn't run {command}"),
            None => "Couldn't start a terminal".into(),
        };
        let starting = self.backend.call(
            failure,
            move |backend| match command {
                Some(command) => backend.run(&folder, &command, size),
                None => backend.shell(&folder, size),
            },
            cx,
        );
        self._running = cx.spawn(async move |this, cx| {
            let started = starting.await;
            let Some(events) = this
                .update(cx, |terminal, cx| terminal.started(started, cx))
                .ok()
                .flatten()
            else {
                return;
            };
            // A busy program prints faster than the screen redraws, so whatever has arrived is
            // shown at once.
            let mut batches = events.ready_chunks(64);
            while let Some(batch) = batches.next().await {
                let shown = this.update(cx, |terminal, cx| {
                    for event in batch {
                        terminal.shown(event);
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        cx.notify();
    }

    /// Takes over the shell `started` holds, and returns its events.
    fn started(
        &mut self,
        started: anyhow::Result<Pty>,
        cx: &mut Context<Self>,
    ) -> Option<futures::channel::mpsc::UnboundedReceiver<PtyEvent>> {
        cx.notify();
        let Ok(Pty {
            program,
            process,
            events,
        }) = started
        else {
            self.status = TerminalStatus::Failed;
            return None;
        };
        process.resize(self.size).ok();
        if !self.typed.is_empty() {
            process.write(&std::mem::take(&mut self.typed)).ok();
        }
        self.status = TerminalStatus::Running;
        self.program = Some(program.into());
        self.process = Some(process);
        Some(events)
    }

    fn shown(&mut self, event: PtyEvent) {
        match event {
            PtyEvent::Output(bytes) => {
                let answers = self.emulator.process(&bytes);
                if let Some(process) = self.process.as_ref().filter(|_| !answers.is_empty()) {
                    process.write(&answers).ok();
                }
            }
            PtyEvent::Exited(exit) => {
                self.process = None;
                self.status = TerminalStatus::Exited(exit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{AppContext, Entity, TestAppContext};

    use super::*;
    use crate::{
        Origin,
        fixtures::{FakePty, TARKKA_ROOT},
    };

    const SIZE: GridSize = GridSize { rows: 10, cols: 40 };

    fn terminal(folder: &str, cx: &mut TestAppContext) -> Entity<Terminal> {
        let backend: Arc<dyn PtyBackend> = Arc::new(FakePty::default());
        let backend = Backend::new(backend, Origin::Terminal);
        cx.new(|cx| Terminal::new(backend, folder.into(), SIZE, cx))
    }

    fn typed(terminal: &Entity<Terminal>, text: &str, cx: &mut TestAppContext) {
        terminal.update(cx, |terminal, cx| terminal.write(text.as_bytes(), cx));
        cx.run_until_parked();
    }

    fn lines(terminal: &Entity<Terminal>, cx: &mut TestAppContext) -> Vec<String> {
        terminal.read_with(cx, |terminal, _| {
            let rows = terminal
                .screen()
                .rows(0, SIZE.cols)
                .map(|row| row.trim_end().to_owned());
            let mut rows: Vec<_> = rows.collect();
            while rows.last().is_some_and(String::is_empty) {
                rows.pop();
            }
            rows
        })
    }

    #[gpui::test]
    fn the_screen_shows_what_the_shell_prints(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        cx.run_until_parked();
        typed(&terminal, "echo hello\r", cx);
        assert_eq!(lines(&terminal, cx), ["❯ echo hello", "hello", "❯"]);
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.status(), &TerminalStatus::Running);
            assert_eq!(terminal.title().as_deref(), Some("zsh"));
        });
    }

    #[gpui::test]
    fn what_is_typed_while_the_shell_starts_reaches_it(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.status(), &TerminalStatus::Starting);
        });
        typed(&terminal, "echo early\r", cx);
        assert!(lines(&terminal, cx).contains(&"early".to_owned()));
    }

    #[gpui::test]
    fn typing_shows_the_newest_output_again(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        cx.run_until_parked();
        typed(&terminal, "cargo test\r", cx);
        let newest = lines(&terminal, cx);
        terminal.update(cx, |terminal, cx| terminal.scroll(3, cx));
        let scrolled = lines(&terminal, cx);
        assert_ne!(scrolled, newest);
        assert_eq!(scrolled[3..6], newest[..3]);
        typed(&terminal, "e", cx);
        assert_eq!(lines(&terminal, cx).last().unwrap(), "❯ e");
    }

    #[gpui::test]
    fn an_exited_shell_restarts_on_an_empty_screen(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        cx.run_until_parked();
        typed(&terminal, "echo before\rexit\r", cx);
        terminal.read_with(cx, |terminal, _| {
            let exited = Exit {
                code: 0,
                signal: None,
            };
            assert_eq!(terminal.status(), &TerminalStatus::Exited(exited));
        });
        terminal.update(cx, |terminal, cx| terminal.restart(cx));
        cx.run_until_parked();
        assert_eq!(lines(&terminal, cx), ["❯"]);
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.status(), &TerminalStatus::Running);
        });
    }

    #[gpui::test]
    fn a_shell_that_fails_to_start_says_so(cx: &mut TestAppContext) {
        let terminal = terminal("~/no-such-worktree", cx);
        cx.run_until_parked();
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.status(), &TerminalStatus::Failed);
            assert_eq!(terminal.title(), None);
        });
    }

    #[gpui::test]
    fn an_ended_shell_exits_without_success(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        cx.run_until_parked();
        terminal.update(cx, |terminal, cx| terminal.end(cx));
        cx.run_until_parked();
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.status(), &TerminalStatus::Exited(Exit::killed()));
        });
    }

    #[gpui::test]
    fn a_shell_ended_while_it_starts_never_runs(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        terminal.update(cx, |terminal, cx| terminal.end(cx));
        cx.run_until_parked();
        terminal.read_with(cx, |terminal, _| {
            assert_eq!(terminal.status(), &TerminalStatus::Exited(Exit::killed()));
            assert!(terminal.process.is_none());
        });
    }
}
