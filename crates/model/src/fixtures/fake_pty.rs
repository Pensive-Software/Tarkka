//! A PTY backend whose shell is a script, so tests and mocks run one with no process. It echoes
//! what's typed as a terminal does, other control keys as `^G` and the like, and knows `echo`, `pwd`, `stty size` and `exit`, and prints a
//! sample run with a failing test for `cargo test`.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Result, bail};
use futures::channel::mpsc;

use crate::{Exit, FixtureGap, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};

use super::{HARBOR_ROOT, TARKKA_ROOT};

const PROMPT: &str = "\x1b[32m❯\x1b[0m ";

/// What `cargo test` prints, in color: one of four tests fails.
const CARGO_TEST: &str = "\
\x1b[1;32m   Compiling\x1b[0m components v0.1.0 (~/Projects/tarkka/crates/components)\r
\x1b[1;32m    Finished\x1b[0m `test` profile [unoptimized + debuginfo] target(s) in 4.21s\r
\x1b[1;32m     Running\x1b[0m unittests src/lib.rs (target/debug/deps/components-3f2a91c0)\r
\r
running 4 tests\r
test palette::tests::matches_are_highlighted ... \x1b[32mok\x1b[0m\r
test palette::tests::rows_keep_their_order ... \x1b[32mok\x1b[0m\r
test palette::tests::status_shows_on_the_right ... \x1b[31mFAILED\x1b[0m\r
test palette::tests::empty_query_lists_all ... \x1b[32mok\x1b[0m\r
\r
failures:\r
\r
---- palette::tests::status_shows_on_the_right stdout ----\r
thread 'palette::tests::status_shows_on_the_right' panicked at crates/components/src/palette.rs:88:9:\r
assertion `left == right` failed\r
  left: \x1b[33mSome(Right)\x1b[0m\r
 right: \x1b[33mSome(Left)\x1b[0m\r
\r
test result: \x1b[31mFAILED\x1b[0m. 3 passed; 1 failed; 0 ignored; 0 measured; 41 filtered out\r
\r
\x1b[1;31merror\x1b[0m: test failed, to rerun pass `-p components --lib`\r
";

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
            program: "zsh".into(),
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
        self.shell().exit(Exit::killed());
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
            char if char < ' ' => self.print(&format!("^{}", (char as u8 + b'@') as char)),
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
            "cargo" if rest.starts_with("test") => CARGO_TEST.into(),
            _ => format!(
                "{name}: the sample shell only knows echo, pwd, stty size, cargo test and exit\r\n"
            ),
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
