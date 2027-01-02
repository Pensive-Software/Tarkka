//! What Linux and macOS share: a process in a group of its own, so stopping it stops everything
//! it started.

#![expect(
    unsafe_code,
    reason = "waiting for and killing a process group goes through libc"
)]

use std::{
    io::{self, PipeReader, PipeWriter},
    os::unix::process::CommandExt as _,
    process::{self, ExitStatus, Stdio},
};

use crate::{Command, Stderr};

pub(crate) struct Child {
    child: process::Child,
    /// Its process group, which everything it starts is in.
    group: libc::pid_t,
    /// Set once it has ended and been collected, after which the group's number may be another's.
    collected: bool,
}

/// A std command for `program` and `args` with `command`'s environment, folder and output, and
/// the pipes to its standard input and output.
pub(crate) fn std_command(
    command: &Command,
    program: &std::path::Path,
    args: &[std::ffi::OsString],
) -> io::Result<(process::Command, PipeWriter, PipeReader)> {
    let (stdin, stdin_writer) = io::pipe()?;
    let (stdout_reader, stdout) = io::pipe()?;
    let stderr = match command.stderr {
        Stderr::Null => Stdio::null(),
        Stderr::Inherit => Stdio::inherit(),
        Stderr::Output => Stdio::from(stdout.try_clone()?),
    };
    let mut std = process::Command::new(program);
    std.args(args)
        .stdin(Stdio::from(stdin))
        .stdout(Stdio::from(stdout))
        .stderr(stderr)
        .process_group(0);
    std.env_clear().envs(command.environment());
    if let Some(dir) = &command.current_dir {
        std.current_dir(dir);
    }
    Ok((std, stdin_writer, stdout_reader))
}

/// Starts `command` with no sandbox.
pub(crate) fn spawn_unconfined(command: &Command) -> anyhow::Result<crate::Child> {
    let (std, stdin, stdout) = std_command(command, &command.program, &command.args)?;
    Ok(start(std, stdin, stdout)?)
}

/// Starts `std`, holding the pipes' other ends.
pub(crate) fn start(
    mut std: process::Command,
    stdin: PipeWriter,
    stdout: PipeReader,
) -> io::Result<crate::Child> {
    let child = std.spawn()?;
    // The child's ends of the pipes close with the command, so its output ends when it does.
    drop(std);
    let group = libc::pid_t::try_from(child.id()).map_err(io::Error::other)?;
    Ok(crate::Child {
        stdin: Some(stdin),
        stdout: Some(stdout),
        unreadable: Vec::new(),
        inner: Child {
            child,
            group,
            collected: false,
        },
    })
}

impl Child {
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Ends it and everything it started, even once it has ended itself, as a build script it
    /// started may still run.
    pub fn kill(&mut self) -> io::Result<()> {
        self.kill_group();
        self.child.kill()
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        if !self.collected {
            self.ended(false)?;
            self.kill_group();
        }
        let status = self.child.wait()?;
        self.collected = true;
        Ok(status)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if !self.collected {
            if !self.ended(true)? {
                return Ok(None);
            }
            self.kill_group();
        }
        let status = self.child.try_wait()?;
        self.collected = status.is_some();
        Ok(status)
    }

    /// Waits until it has ended, or with `now`, says whether it has, without collecting it, so
    /// its group's number stays its own while what it left running is killed.
    fn ended(&self, now: bool) -> io::Result<bool> {
        let pid = libc::id_t::try_from(self.group).map_err(io::Error::other)?;
        let flags = libc::WEXITED | libc::WNOWAIT | if now { libc::WNOHANG } else { 0 };
        loop {
            // SAFETY: it's plain data, for which zeroes are valid. It starts zeroed as the call
            // may leave it untouched when nothing has ended.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: it writes only into `info`, and the process is this one's child, not
            // collected yet.
            if unsafe { libc::waitid(libc::P_PID, pid, &mut info, flags) } == 0 {
                return Ok(info.si_signo != 0);
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    /// Kills everything left in its group, unless it was collected, after which the group's
    /// number may be another's.
    fn kill_group(&self) {
        if self.collected {
            return;
        }
        // SAFETY: a plain call. The group is the child's own, as it started in one, and as the
        // child isn't collected, even if it has ended, its number is no one else's. It fails
        // harmlessly once the group is empty.
        unsafe { libc::kill(-self.group, libc::SIGKILL) };
    }
}

impl Drop for Child {
    /// Stops it as the job does on Windows, so nothing a sandbox started outlives its handle.
    fn drop(&mut self) {
        self.kill().ok();
        self.wait().ok();
    }
}
