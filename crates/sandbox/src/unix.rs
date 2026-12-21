//! What Linux and macOS share: a process in a group of its own, so stopping it stops everything
//! it started.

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
    let mut std = process::Command::new(program);
    std.args(args)
        .stdin(Stdio::from(stdin))
        .stdout(Stdio::from(stdout))
        .stderr(match command.stderr {
            Stderr::Null => Stdio::null(),
            Stderr::Inherit => Stdio::inherit(),
        })
        .process_group(0);
    std.env_clear().envs(command.environment());
    if let Some(dir) = &command.current_dir {
        std.current_dir(dir);
    }
    Ok((std, stdin_writer, stdout_reader))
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
        let status = self.child.wait()?;
        self.collected();
        Ok(status)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.collected();
        }
        Ok(status)
    }

    /// Kills everything left in its group, unless it was collected, after which the group's
    /// number may be another's once the group is empty.
    fn kill_group(&self) {
        if self.collected {
            return;
        }
        // SAFETY: a plain call. The group is the child's own, as it started in one, and as it
        // isn't collected yet, its number is no one else's. It fails harmlessly once the group
        // is empty.
        unsafe { libc::kill(-self.group, libc::SIGKILL) };
    }

    /// Ends what it left running, as it has just been collected, so nothing it started outlives
    /// it. Its number can't be another group's while anything is left in this one.
    fn collected(&mut self) {
        self.kill_group();
        self.collected = true;
    }
}

impl Drop for Child {
    /// Stops it as the job does on Windows, so nothing a sandbox started outlives its handle.
    fn drop(&mut self) {
        self.kill().ok();
        if !self.collected {
            self.child.wait().ok();
        }
    }
}
