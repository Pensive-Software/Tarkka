//! A shell running in a worktree's folder, and the screen it has drawn, which a terminal emulator
//! keeps from the bytes it prints.

use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use futures::StreamExt;
use gpui::{Context, SharedString, Task};

use crate::{Backend, Exit, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};

/// How many lines that scroll off the top are kept for scrolling back.
const SCROLLBACK: usize = 10_000;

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
    size: GridSize,
    screen: vt100::Parser<Titles>,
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
        let mut terminal = Self {
            backend,
            folder,
            size,
            screen: parser(size),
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
        self.screen.screen()
    }

    /// The title the program set, or else the program's name, such as zsh. None while it starts.
    pub fn title(&self) -> Option<SharedString> {
        let titles = self.screen.callbacks();
        titles.title.clone().or_else(|| self.program.clone())
    }

    /// Sends `bytes` as if they were typed. Once the shell has ended they go nowhere.
    pub fn write(&mut self, bytes: &[u8]) {
        if let Some(process) = &self.process {
            process.write(bytes).ok();
        } else if self.status == TerminalStatus::Starting {
            self.typed.extend_from_slice(bytes);
        }
    }

    pub fn resize(&mut self, size: GridSize, cx: &mut Context<Self>) {
        if size == self.size {
            return;
        }
        self.size = size;
        let (rows, cols) = cells(size);
        self.screen.set_size(rows, cols);
        if let Some(process) = &self.process {
            process.resize(size).ok();
        }
        cx.notify();
    }

    /// Starts the shell again on an empty screen, once it has exited or failed.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.status,
            TerminalStatus::Exited(_) | TerminalStatus::Failed
        ) {
            self.start(cx);
        }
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
        self.screen = parser(self.size);
        self.status = TerminalStatus::Starting;
        self.program = None;
        let (folder, size) = (self.folder.clone(), self.size);
        let starting = self.backend.call(
            "Couldn't start a terminal",
            move |backend| backend.shell(&folder, size),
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
            PtyEvent::Output(bytes) => self.screen.process(&bytes),
            PtyEvent::Exited(exit) => {
                self.process = None;
                self.status = TerminalStatus::Exited(exit);
            }
        }
    }
}

/// Keeps the title a program sets, as a terminal app shows in its tab.
#[derive(Default)]
struct Titles {
    title: Option<SharedString>,
}

impl vt100::Callbacks for Titles {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        let title = String::from_utf8_lossy(title).trim().to_owned();
        self.title = (!title.is_empty()).then(|| title.into());
    }
}

fn parser(size: GridSize) -> vt100::Parser<Titles> {
    let (rows, cols) = cells(size);
    vt100::Parser::new_with_callbacks(rows, cols, SCROLLBACK, Titles::default())
}

/// The emulator needs at least one row and column, which a collapsed view could ask for.
fn cells(size: GridSize) -> (NonZeroU16, NonZeroU16) {
    let at_least_one = |count: u16| NonZeroU16::new(count).unwrap_or(NonZeroU16::MIN);
    (at_least_one(size.rows), at_least_one(size.cols))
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
        terminal.update(cx, |terminal, _| terminal.write(text.as_bytes()));
        cx.run_until_parked();
    }

    fn lines(terminal: &Entity<Terminal>, cx: &mut TestAppContext) -> Vec<String> {
        terminal.read_with(cx, |terminal, _| {
            let contents = terminal.screen().contents();
            contents.lines().map(str::to_owned).collect()
        })
    }

    #[gpui::test]
    fn the_screen_shows_what_the_shell_prints(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        cx.run_until_parked();
        typed(&terminal, "echo hello\r", cx);
        assert_eq!(lines(&terminal, cx), ["❯ echo hello", "hello", "❯ "]);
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
    fn a_title_the_program_sets_names_the_terminal(cx: &mut TestAppContext) {
        let terminal = terminal(TARKKA_ROOT, cx);
        cx.run_until_parked();
        terminal.update(cx, |terminal, _| {
            terminal.shown(PtyEvent::Output(b"\x1b]2;cargo test\x07".to_vec()));
            assert_eq!(terminal.title().as_deref(), Some("cargo test"));
        });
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
        assert_eq!(lines(&terminal, cx), ["❯ "]);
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
