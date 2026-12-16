//! A PTY backend whose shell is a script, so tests and mocks run one with no process. It echoes
//! what's typed as a terminal does, and knows `echo`, `pwd`, `stty size` and `exit`.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Result, bail};
use futures::channel::mpsc;

use crate::{Exit, FixtureGap, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};

use super::{HARBOR_ROOT, TARKKA_ROOT};

const PROMPT: &str = "❯ ";

/// Starts shells only in the folders it knows, the sample main worktrees unless it's made with
/// others.
#[derive(Debug)]
pub struct FakePty {
    folders: Vec<PathBuf>,
}

impl Default for FakePty {
    fn default() -> Self {
        Self::new([TARKKA_ROOT, HARBOR_ROOT].map(PathBuf::from).into())
    }
}

impl FakePty {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self { folders }
    }
}

impl PtyBackend for FakePty {
    fn shell(&self, folder: &Path, size: GridSize) -> Result<Pty> {
        if !self.folders.iter().any(|known| known == folder) {
            return Err(
                FixtureGap(format!("The samples have no folder {}", folder.display())).into(),
            );
        }
        let (events, received) = mpsc::unbounded();
        let shell = Shell {
            folder: folder.to_path_buf(),
            size,
            line: String::new(),
            events: Some(events),
        };
        shell.print(PROMPT);
        Ok(Pty {
            process: Box::new(FakeProcess(Mutex::new(shell))),
            events: received,
        })
    }
}

struct FakeProcess(Mutex<Shell>);

impl FakeProcess {
    fn shell(&self) -> std::sync::MutexGuard<'_, Shell> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PtyProcess for FakeProcess {
    fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut shell = self.shell();
        if shell.events.is_none() {
            bail!("The shell has exited");
        }
        for char in String::from_utf8_lossy(bytes).chars() {
            shell.typed(char);
        }
        Ok(())
    }

    fn resize(&self, size: GridSize) -> Result<()> {
        self.shell().size = size;
        Ok(())
    }

    fn kill(&self) -> Result<()> {
        self.shell().exit(Exit {
            code: 1,
            signal: Some("Killed".into()),
        });
        Ok(())
    }
}

impl Drop for FakeProcess {
    fn drop(&mut self) {
        self.kill().ok();
    }
}

struct Shell {
    folder: PathBuf,
    size: GridSize,
    line: String,
    /// None once it has exited.
    events: Option<mpsc::UnboundedSender<PtyEvent>>,
}

impl Shell {
    fn typed(&mut self, char: char) {
        match char {
            '\r' => {
                self.print("\r\n");
                let line = std::mem::take(&mut self.line);
                self.run(line.trim());
            }
            '\x7f' => {
                if self.line.pop().is_some() {
                    self.print("\x08 \x08");
                }
            }
            '\x03' => {
                self.line.clear();
                self.print("^C\r\n");
                self.print(PROMPT);
            }
            char if !char.is_control() => {
                self.line.push(char);
                self.print(&char.to_string());
            }
            _ => {}
        }
    }

    fn run(&mut self, command: &str) {
        let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
        let answer = match name {
            "" => String::new(),
            "exit" => {
                return self.exit(Exit {
                    code: 0,
                    signal: None,
                });
            }
            "echo" => format!("{rest}\r\n"),
            "pwd" => format!("{}\r\n", self.folder.display()),
            "stty" if rest == "size" => format!("{} {}\r\n", self.size.rows, self.size.cols),
            _ => format!("{name}: the sample shell only knows echo, pwd, stty size and exit\r\n"),
        };
        self.print(&answer);
        self.print(PROMPT);
    }

    fn print(&self, text: &str) {
        if let Some(events) = &self.events
            && !text.is_empty()
        {
            events
                .unbounded_send(PtyEvent::Output(text.as_bytes().to_vec()))
                .ok();
        }
    }

    fn exit(&mut self, exit: Exit) {
        if let Some(events) = self.events.take() {
            events.unbounded_send(PtyEvent::Exited(exit)).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::contract;

    #[test]
    fn keeps_the_contract() {
        contract::pty(
            &FakePty::default(),
            Path::new(TARKKA_ROOT),
            "pwd",
            Some("stty size"),
        );
    }
}
