//! The trait that PTY backends implement: a shell, or a command it runs, with a terminal of its
//! own, which Tarkka talks to in raw bytes. Turning those bytes into a grid of cells is the
//! emulator's job, not the backend's.

use std::{fmt::Debug, path::Path};

use anyhow::Result;
use futures::channel::mpsc;

/// The size of a terminal, in character cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub rows: u16,
    pub cols: u16,
}

/// Starting a shell blocks until its process runs. Everything after that arrives on its events.
pub trait PtyBackend: Send + Sync + Debug {
    /// Starts the user's shell in `folder` with a terminal of `size`. Fails if `folder` isn't a
    /// folder, rather than starting somewhere else.
    fn shell(&self, folder: &Path, size: GridSize) -> Result<Pty>;

    /// Has the user's shell run `command` in `folder`, as [`Self::shell`] starts it, and exit
    /// with the command's exit code.
    fn run(&self, folder: &Path, command: &str, size: GridSize) -> Result<Pty>;

    /// Whether the worktree at `folder` was deleted, even if the empty folder is still there, as
    /// Windows keeps one a program runs in. False when it might only be out of reach, such as on
    /// a drive that was unplugged.
    fn left_behind(&self, folder: &Path) -> bool;
}

/// A program running with a terminal of its own.
pub struct Pty {
    /// What runs, such as zsh, for a terminal to name while the program sets no title.
    pub program: String,
    pub process: Box<dyn PtyProcess>,
    /// What the program writes, then how it exited, after which the events end.
    pub events: mpsc::UnboundedReceiver<PtyEvent>,
}

/// The program's side of a [`Pty`]. Dropping it stops the program.
pub trait PtyProcess: Send + Sync {
    /// Sends `bytes` as if they were typed. They're queued, so this never waits on the program.
    fn write(&self, bytes: &[u8]) -> Result<()>;

    /// Tells the program its terminal is now `size`.
    fn resize(&self, size: GridSize) -> Result<()>;

    fn kill(&self) -> Result<()>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PtyEvent {
    Output(Vec<u8>),
    /// Always the last event.
    Exited(Exit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub code: u32,
    /// The signal that stopped it on Unix, such as "Killed".
    pub signal: Option<String>,
}

impl Exit {
    /// How a program Tarkka stopped, or lost track of, exits.
    pub fn killed() -> Self {
        Self {
            code: 1,
            signal: Some("Killed".into()),
        }
    }

    pub fn success(&self) -> bool {
        self.code == 0 && self.signal.is_none()
    }
}
