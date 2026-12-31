//! The PTY backend: it runs the user's shell, or a command through it, with a terminal of its
//! own, through the operating system's pseudo-terminal, which is ConPTY on Windows.

use std::{
    ffi::{OsStr, OsString},
    io::{self, ErrorKind, Read, Write},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc as std_mpsc},
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::mpsc;
use model::{Exit, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};
use portable_pty::{
    Child, ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system,
};

/// Runs the user's login shell, as a terminal app starts one: `$SHELL` on Unix, or the shell the
/// password database names, and `%COMSPEC%` on Windows.
#[derive(Debug, Default)]
pub struct Shells {
    /// A command to run in place of the user's shell.
    command: Option<Vec<OsString>>,
}

impl Shells {
    pub fn running(command: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        Self {
            command: Some(command.into_iter().map(Into::into).collect()),
        }
    }
}

impl PtyBackend for Shells {
    fn shell(&self, folder: &Path, size: GridSize) -> Result<Pty> {
        let command = match &self.command {
            Some(command) => CommandBuilder::from_argv(command.clone()),
            None => CommandBuilder::new_default_prog(),
        };
        start(command, folder, size)
    }

    fn run(&self, folder: &Path, command: &str, size: GridSize) -> Result<Pty> {
        let user_shell = CommandBuilder::new_default_prog().get_shell();
        let mut argv = match &self.command {
            Some(shell) => shell.clone(),
            None => vec![user_shell.clone().into()],
        };
        if cfg!(windows) {
            // portable-pty quotes each argument for a C program, with `\"` for a quote, but cmd
            // reads its command line itself and would keep the backslashes. It expands a variable
            // before it reads the line, so the command reaches it as written.
            argv.extend(["/c".into(), format!("%{COMMAND_VARIABLE}%").into()]);
        } else {
            let line = run_line(&argv);
            argv.extend(["-l", "-i", "-c", line].map(Into::into));
        }
        let mut builder = CommandBuilder::from_argv(argv);
        builder.env(COMMAND_VARIABLE, command);
        if !cfg!(windows) {
            builder.env("SHELL", user_shell);
            builder.env("TARKKA_FOLDER", folder);
            // Startup files that open tmux, zellij or screen don't when they're already in it.
            for inside in ["TMUX", "ZELLIJ", "STY"] {
                builder.env(inside, "tarkka");
            }
        }
        start(builder, folder, size)
    }

    fn left_behind(&self, folder: &Path) -> bool {
        // Every linked worktree has this file, and Git deletes it with the rest.
        let link = folder.join(".git").symlink_metadata();
        let gone = link.is_err_and(|error| error.kind() == ErrorKind::NotFound);
        gone && folder.parent().is_some_and(Path::is_dir)
    }
}

/// Where the shell finds the command a run gives it.
const COMMAND_VARIABLE: &str = "TARKKA_RUN";

/// What an interactive login shell, the last of `argv`, runs once it has read the user's startup
/// files. Many of them, such as Ubuntu's `.bashrc`, set up nothing unless the shell is interactive.
/// They can also change the folder, so each line sets it again.
///
/// The command runs in that same shell where it can, since a new one wouldn't have the functions and
/// aliases a terminal has.
fn run_line(argv: &[OsString]) -> &'static str {
    let shell = argv.last().and_then(|shell| Path::new(shell).file_name());
    match shell.and_then(OsStr::to_str) {
        // Without `set +m`, a background job would outlive the run and keep it from ending. The
        // first trap keeps Ctrl C from opening a prompt, and the second waits for the program it
        // stopped and exits as that did. The subshell isn't interactive, so it prints nothing about
        // jobs.
        Some("bash" | "dash" | "ksh" | "mksh" | "sh" | "zsh") => {
            r#"unset TMUX ZELLIJ STY; trap : INT; set +m; cd "$TARKKA_FOLDER" && (trap "exit \$?" INT; eval "$TARKKA_RUN")"#
        }
        // Without a handler, fish exits with 130 on Ctrl C, however the program did.
        Some("fish") => {
            r#"set -e TMUX ZELLIJ STY; function __tarkka_interrupted --on-signal INT; end; cd "$TARKKA_FOLDER"; and eval "$TARKKA_RUN""#
        }
        // The syntax of any other shell is unknown, so a new one gets the command.
        _ => {
            r#"exec /bin/sh -c 'unset TMUX ZELLIJ STY; cd "$TARKKA_FOLDER" && exec "$SHELL" -c "$TARKKA_RUN"'"#
        }
    }
}

fn start(mut command: CommandBuilder, folder: &Path, size: GridSize) -> Result<Pty> {
    // portable-pty would start it in the home folder instead.
    if !folder.is_dir() {
        bail!("{} isn't a folder", folder.display());
    }
    let pair = native_pty_system().openpty(pty_size(size))?;
    let program = program_name(&command);
    command.cwd(folder);
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let child = pair
        .slave
        .spawn_command(command)
        .context("Couldn't start your shell")?;
    // The shell has its own copy of this end. Holding ours would keep the output from ending
    // when the shell exits.
    drop(pair.slave);
    let mut killer = child.clone_killer();
    attach(program, pair.master, child).inspect_err(|_| {
        killer.kill().ok();
    })
}

/// The file name of what `command` runs, without an extension, such as zsh or cmd.
fn program_name(command: &CommandBuilder) -> String {
    let program = match command.get_argv().first() {
        Some(program) if !command.is_default_prog() => program.clone(),
        _ => command.get_shell().into(),
    };
    Path::new(&program)
        .file_stem()
        .unwrap_or(&program)
        .to_string_lossy()
        .into_owned()
}

/// Gives the shell's input, output and exit a thread each, since each of them blocks.
fn attach(
    program: String,
    master: Box<dyn MasterPty + Send>,
    mut child: Box<dyn Child + Send + Sync>,
) -> Result<Pty> {
    let mut reader = master.try_clone_reader()?;
    let mut writer = master.take_writer()?;
    let killer = Mutex::new(child.clone_killer());
    let master = Arc::new(Mutex::new(Some(master)));
    let (input, typed) = std_mpsc::channel::<Vec<u8>>();
    let (events, received) = mpsc::unbounded();
    let (exited, exit) = std_mpsc::channel();
    spawn("shell input", move || {
        for bytes in typed {
            if writer
                .write_all(&bytes)
                .and_then(|()| writer.flush())
                .is_err()
            {
                break;
            }
        }
    })?;
    spawn("shell output", move || {
        read_until_closed(reader.as_mut(), &events);
        let exit = exit
            .recv()
            .unwrap_or_else(|_| exit_of(Err(io::Error::other("lost"))));
        events.unbounded_send(PtyEvent::Exited(exit)).ok();
    })?;
    let closing = master.clone();
    spawn("shell exit", move || {
        exited.send(exit_of(child.wait())).ok();
        // On Windows the output only ends once the pseudo-console closes.
        locked(&closing).take();
    })?;
    Ok(Pty {
        program,
        process: Box::new(Process {
            input,
            master,
            killer,
        }),
        events: received,
    })
}

fn read_until_closed(reader: &mut dyn Read, events: &mpsc::UnboundedSender<PtyEvent>) {
    let mut buffer = [0; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => {
                events
                    .unbounded_send(PtyEvent::Output(buffer[..read].to_vec()))
                    .ok();
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            // Linux reports an error rather than the end once the shell's side closes.
            Err(_) => return,
        }
    }
}

/// A shell Tarkka lost track of counts as killed.
fn exit_of(status: io::Result<ExitStatus>) -> Exit {
    match status {
        Ok(status) => Exit {
            code: status.exit_code(),
            signal: status.signal().map(str::to_owned),
        },
        Err(_) => Exit::killed(),
    }
}

struct Process {
    input: std_mpsc::Sender<Vec<u8>>,
    /// None once the shell has exited.
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

impl PtyProcess for Process {
    fn write(&self, bytes: &[u8]) -> Result<()> {
        self.input
            .send(bytes.to_vec())
            .map_err(|_| anyhow!("The shell has exited"))
    }

    fn resize(&self, size: GridSize) -> Result<()> {
        match locked(&self.master).as_ref() {
            Some(master) => master.resize(pty_size(size)),
            None => bail!("The shell has exited"),
        }
    }

    fn kill(&self) -> Result<()> {
        let killed = locked(&self.killer).kill();
        // portable-pty 0.9's Windows killer reads TerminateProcess's result backwards: it fails
        // when the shell is stopped, and succeeds when it isn't. The exit event says which.
        if cfg!(windows) {
            return Ok(());
        }
        Ok(killed?)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill().ok();
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<()> {
    thread::Builder::new().name(name.into()).spawn(work)?;
    Ok(())
}

fn pty_size(size: GridSize) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
