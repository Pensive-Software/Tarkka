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
    for (key, value) in &command.env {
        match value {
            Some(value) => std.env(key, value),
            None => std.env_remove(key),
        };
    }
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
    Ok(crate::Child {
        stdin: Some(stdin),
        stdout: Some(stdout),
        inner: Child { child },
    })
}

impl Child {
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn kill(&mut self) -> io::Result<()> {
        if self.child.try_wait()?.is_some() {
            return Ok(());
        }
        let group = libc::pid_t::try_from(self.child.id()).map_err(io::Error::other)?;
        // SAFETY: a plain call. The group is the child's own, as it started in one.
        if unsafe { libc::kill(-group, libc::SIGKILL) } != 0 {
            return self.child.kill();
        }
        Ok(())
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.child.wait()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }
}

impl Drop for Child {
    /// Stops it as the job does on Windows, so nothing a sandbox started outlives its handle.
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.kill().ok();
            self.child.wait().ok();
        }
    }
}
