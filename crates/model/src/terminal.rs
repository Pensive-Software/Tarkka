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
mod tests;
