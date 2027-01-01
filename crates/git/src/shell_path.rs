//! Reads the `PATH` of the user's shell, as it is in a terminal. An app opened from the desktop
//! lacks what their startup files add to it, such as the folder nvm keeps npm in.

use std::{
    env,
    ffi::OsString,
    io::{BufRead as _, BufReader, Read},
    os::unix::{ffi::OsStringExt as _, process::CommandExt as _},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use rustix::process::{Pid, Signal, kill_process_group, setsid};

/// A commit can be waiting for the shell, but without its `PATH` a hook may fail.
const LIMIT: Duration = Duration::from_secs(10);

/// The NULs set the `PATH` apart from what startup files print. `sh` prints it because the user's
/// shell may have a syntax of its own.
const PRINT_PATH: &str = r#"/bin/sh -c 'printf "\0%s\0" "$PATH"'"#;

pub(crate) fn of_users_shell() -> Option<OsString> {
    read(&[env::var_os("SHELL")?], LIMIT)
}

/// The `PATH` in the shell that `argv` starts, or `None` when its startup files end it or take
/// longer than `limit`.
pub(crate) fn read(argv: &[OsString], limit: Duration) -> Option<OsString> {
    let (program, args) = argv.split_first()?;
    let mut command = Command::new(program);
    command
        .args(args)
        // Many startup files, such as Ubuntu's `.bashrc`, set up nothing unless it's interactive.
        .args(["-l", "-i", "-c", PRINT_PATH])
        .current_dir(env::home_dir()?)
        // Without it, bash says the terminal is `dumb`, and some startup files stop at that.
        .env("TERM", "xterm-256color")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Startup files that open tmux, zellij or screen don't when they're already in it.
    for inside in ["TMUX", "ZELLIJ", "STY"] {
        command.env(inside, "tarkka");
    }
    leave_terminal(&mut command);
    let mut shell = command.spawn().ok()?;
    let group = Pid::from_child(&shell);
    let printed = shell.stdout.take()?;
    let (found, path) = mpsc::channel();
    thread::spawn(move || {
        found.send(between_nuls(printed)).ok();
        shell.wait().ok();
    });
    path.recv_timeout(limit).unwrap_or_else(|_| {
        kill_process_group(group, Signal::KILL).ok();
        None
    })
}

/// Gives `command` a session of its own. Tarkka can have a terminal nobody sees, and an interactive
/// zsh would wait for its turn in it. The session is also a process group, so what the shell
/// started can be stopped with it.
#[expect(
    unsafe_code,
    reason = "only `pre_exec` can start a session, and `setsid` is safe to call there"
)]
fn leave_terminal(command: &mut Command) {
    // SAFETY: `setsid` is a single system call, which is all that may run between fork and exec.
    unsafe {
        command.pre_exec(|| Ok(setsid().map(drop)?));
    }
}

/// Stops reading at the second NUL, since a job that startup files leave running can keep
/// `printed` open.
fn between_nuls(printed: impl Read) -> Option<OsString> {
    let mut printed = BufReader::new(printed);
    let mut path = Vec::new();
    printed.read_until(0, &mut path).ok()?;
    path.clear();
    printed.read_until(0, &mut path).ok()?;
    path.pop_if(|last| *last == 0)?;
    Some(OsString::from_vec(path))
}

#[cfg(test)]
pub(crate) mod tests;
