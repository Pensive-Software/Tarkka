//! A PTY backend whose shell is a script, so tests and mocks run one with no process. It echoes
//! what's typed as a terminal does, other control keys as `^G` and the like, and knows `echo`,
//! `pwd`, `stty size` and `exit`. It prints a sample run with a failing test for `cargo test`, and
//! for `cargo run` an app that keeps running, or panics with `--features demo`.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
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

/// What `cargo run` prints before the app is up.
const CARGO_RUN: &str = "\
\x1b[1;32m   Compiling\x1b[0m model v0.1.0 (~/Projects/tarkka/crates/model)\r
\x1b[1;32m   Compiling\x1b[0m ui v0.1.0 (~/Projects/tarkka/crates/ui)\r
\x1b[1;32m   Compiling\x1b[0m tarkka v0.1.0 (~/Projects/tarkka/crates/tarkka)\r
\x1b[1;32m    Finished\x1b[0m `dev` profile [unoptimized + debuginfo] target(s) in 38.12s\r
\x1b[1;32m     Running\x1b[0m `target/debug/tarkka`\r
\x1b[90m[2026-12-16T18:02:11Z INFO  tarkka] opening 3 projects\x1b[0m\r
";

/// What the demo prints as it fails.
const DEMO_PANIC: &str = "\
\r
thread 'main' panicked at crates/ui/src/root/mod.rs:412:18:\r
called `Option::unwrap()` on a `None` value\r
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\r
";

/// Starts shells only in the folders it knows, the sample main worktrees unless it's made with
/// others. Every folder has its worktree until [`Self::delete_worktree`].
#[derive(Debug)]
pub struct FakePty {
    folders: Vec<PathBuf>,
    deleted: Mutex<Vec<PathBuf>>,
    running: Arc<AtomicUsize>,
}

impl Default for FakePty {
    fn default() -> Self {
        Self::new([TARKKA_ROOT, HARBOR_ROOT].map(PathBuf::from).into())
    }
}

impl FakePty {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            deleted: Mutex::default(),
            running: Arc::default(),
        }
    }

    /// Deletes the worktree at `folder`, as Git or something else would. A `FakeGit` still has it.
    pub fn delete_worktree(&self, folder: &Path) {
        self.deleted().push(folder.to_path_buf());
    }

    fn deleted(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.deleted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many of the shells and commands it started haven't ended yet.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::SeqCst)
    }
}

impl PtyBackend for FakePty {
    fn shell(&self, folder: &Path, size: GridSize) -> Result<Pty> {
        let (shell, events) = self.start(folder, size)?;
        shell.print(PROMPT);
        Ok(running(shell, events))
    }

    fn run(&self, folder: &Path, command: &str, size: GridSize) -> Result<Pty> {
        let (mut shell, events) = self.start(folder, size)?;
        let (output, outcome) = shell.answer(command.trim());
        shell.print(&output);
        if let Outcome::Exits(code) | Outcome::ExitsShell(code) = outcome {
            shell.exit(Exit { code, signal: None });
        }
        Ok(running(shell, events))
    }

    fn left_behind(&self, folder: &Path) -> bool {
        self.deleted().iter().any(|deleted| deleted == folder)
    }
}

impl FakePty {
    fn start(
        &self,
        folder: &Path,
        size: GridSize,
    ) -> Result<(Shell, mpsc::UnboundedReceiver<PtyEvent>)> {
        if !self.folders.iter().any(|known| known == folder) {
            return Err(
                FixtureGap(format!("The samples have no folder {}", folder.display())).into(),
            );
        }
        let (events, received) = mpsc::unbounded();
        self.running.fetch_add(1, Ordering::SeqCst);
        let shell = Shell {
            folder: folder.to_path_buf(),
            size,
            line: String::new(),
            events: Some(events),
            running: self.running.clone(),
        };
        Ok((shell, received))
    }
}

fn running(shell: Shell, events: mpsc::UnboundedReceiver<PtyEvent>) -> Pty {
    Pty {
        program: "zsh".into(),
        process: Box::new(FakeProcess(Mutex::new(shell))),
        events,
    }
}

struct FakeProcess(Mutex<Shell>);

impl FakeProcess {
    fn shell(&self) -> MutexGuard<'_, Shell> {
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

/// How a command the sample shell runs ends.
enum Outcome {
    Exits(u32),
    /// As `exit` does, which ends an interactive shell too.
    ExitsShell(u32),
    /// As a server or an app does, until it's stopped.
    KeepsRunning,
}

struct Shell {
    folder: PathBuf,
    size: GridSize,
    line: String,
    /// None once it has exited.
    events: Option<mpsc::UnboundedSender<PtyEvent>>,
    /// The count of its backend's shells that haven't ended, which it leaves when it exits.
    running: Arc<AtomicUsize>,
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
        let (output, outcome) = self.answer(command);
        self.print(&output);
        match outcome {
            Outcome::ExitsShell(code) => self.exit(Exit { code, signal: None }),
            _ => self.print(PROMPT),
        }
    }

    /// What `command` prints, and how it ends.
    fn answer(&self, command: &str) -> (String, Outcome) {
        let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
        match name {
            "" => (String::new(), Outcome::Exits(0)),
            "exit" => (
                String::new(),
                Outcome::ExitsShell(rest.parse().unwrap_or(0)),
            ),
            "echo" => (format!("{rest}\r\n"), Outcome::Exits(0)),
            "pwd" => (format!("{}\r\n", self.folder.display()), Outcome::Exits(0)),
            "stty" if rest == "size" => {
                let size = format!("{} {}\r\n", self.size.rows, self.size.cols);
                (size, Outcome::Exits(0))
            }
            "cargo" if rest.starts_with("test") => (CARGO_TEST.into(), Outcome::Exits(101)),
            "cargo" if rest.starts_with("run") && rest.contains("--features demo") => {
                (format!("{CARGO_RUN}{DEMO_PANIC}"), Outcome::Exits(101))
            }
            "cargo" if rest.starts_with("run") => (CARGO_RUN.into(), Outcome::KeepsRunning),
            _ => {
                let unknown = format!(
                    "{name}: the sample shell only knows echo, pwd, stty size, cargo test, cargo \
                     run and exit\r\n"
                );
                (unknown, Outcome::Exits(127))
            }
        }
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
            self.running.fetch_sub(1, Ordering::SeqCst);
            events.unbounded_send(PtyEvent::Exited(exit)).ok();
        }
    }
}

#[cfg(test)]
mod tests;
