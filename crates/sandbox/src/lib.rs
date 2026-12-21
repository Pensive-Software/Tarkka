//! Runs a program that can read only the files and folders it's given, change only the folders
//! it's given, and reach no network unless it's let.
//!
//! Tarkka runs each language server and plugin host in one. A server like rust-analyzer runs the
//! repository's build scripts and proc macros, and a pull request under review can change those,
//! so opening one mustn't let its code read the user's keys or tokens, change their other files,
//! or send anything anywhere.
//!
//! - **Windows:** an AppContainer. Each folder it may use gets a capability, named from its path,
//!   that its permissions grant. Granting one writes the permission onto every file under it, once.
//!   A job ends the program's whole tree when Tarkka stops it or goes away, and keeps it off the
//!   clipboard and desktop.
//! - **Linux:** Landlock, for files, and a seccomp filter that refuses every socket, so neither
//!   the network nor another program's Unix socket, such as the session bus, can be reached.
//! - **macOS:** a Seatbelt profile that denies everything else.
//!
//! Anywhere else, or where the system can't sandbox, [`Command::spawn`] fails rather than run the
//! program as it is.

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    io::{PipeReader, PipeWriter},
    path::{Path, PathBuf},
    process::ExitStatus,
};

use anyhow::{Context as _, Result};
use sha2::{Digest, Sha256};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as imp;
#[cfg(target_os = "macos")]
use macos as imp;
#[cfg(windows)]
use windows as imp;

/// What a sandboxed program may reach.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// Names the sandbox, such as `rust-analyzer`. On Windows, programs with the same name share
    /// an AppContainer.
    pub name: String,
    /// Files and folders it may read, and run programs from. One that doesn't exist is left out.
    pub read: Vec<PathBuf>,
    /// Folders it may read and change. Each is made if it's missing.
    pub write: Vec<PathBuf>,
    /// Where Tarkka keeps what it has set up for sandboxes, such as which folders it has finished
    /// granting on Windows. Without one, a grant cut short is only noticed at its top folder.
    pub state: Option<PathBuf>,
    /// Whether it may reach the internet. On Windows it still can't reach the machine's own
    /// ports or the local network, and on Linux it still can't reach another program's Unix
    /// socket.
    pub network: bool,
}

/// Told how far setting up a sandbox has got: `None` until it knows, then the fraction done.
pub type Report<'a> = &'a (dyn Fn(Option<f32>) + Sync);

/// Where a sandboxed program's errors go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stderr {
    #[default]
    Null,
    /// Tarkka's own.
    Inherit,
}

/// A program to run in a sandbox, with its standard input and output piped to Tarkka.
#[derive(Clone, Debug)]
pub struct Command {
    program: PathBuf,
    args: Vec<OsString>,
    /// Changes to Tarkka's environment: a value to set, or `None` to remove.
    env: Vec<(OsString, Option<OsString>)>,
    current_dir: Option<PathBuf>,
    stderr: Stderr,
    policy: Policy,
}

impl Command {
    /// Runs `program`, which must be an absolute path, in a sandbox that `policy` describes. It
    /// can always run `program` itself.
    pub fn new(program: impl Into<PathBuf>, policy: Policy) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            current_dir: None,
            stderr: Stderr::Null,
            policy,
        }
    }

    pub fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(arg.as_ref().to_owned());
        self
    }

    pub fn args(&mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> &mut Self {
        for arg in args {
            self.arg(arg);
        }
        self
    }

    pub fn env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        self.env
            .push((key.as_ref().to_owned(), Some(value.as_ref().to_owned())));
        self
    }

    pub fn env_remove(&mut self, key: impl AsRef<OsStr>) -> &mut Self {
        self.env.push((key.as_ref().to_owned(), None));
        self
    }

    pub fn current_dir(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
        self.current_dir = Some(dir.into());
        self
    }

    pub fn stderr(&mut self, stderr: Stderr) -> &mut Self {
        self.stderr = stderr;
        self
    }

    /// Gives it `dir` as its temporary folder, which it may change.
    pub fn temp(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
        let dir = dir.into();
        for key in ["TEMP", "TMP", "TMPDIR"] {
            self.env(key, &dir);
        }
        self.policy.write.push(dir);
        self
    }

    /// Starts it. Fails, rather than run it outside a sandbox, when the system can't sandbox it.
    pub fn spawn(&self) -> Result<Child> {
        self.spawn_reporting(&|_| {})
    }

    /// [`spawn`](Self::spawn), telling `report` how far it is through setting up the sandbox,
    /// which on Windows can take minutes the first time it's given a large folder: `None` until
    /// it knows, then the fraction done. It isn't told anything when there's nothing to set up.
    pub fn spawn_reporting(&self, report: Report<'_>) -> Result<Child> {
        let mut policy = self.policy.clone();
        policy.read.retain(|path| path.exists());
        policy.read.push(self.program.clone());
        for folder in &policy.write {
            fs::create_dir_all(folder)
                .with_context(|| format!("Couldn't make {}", folder.display()))?;
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            imp::spawn(self, &policy, report)
                .with_context(|| format!("Couldn't start {} in a sandbox", self.program.display()))
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = report;
            anyhow::bail!(
                "Tarkka can't sandbox {} on this system, so it doesn't run it",
                self.program.display()
            )
        }
    }

    /// Tarkka's environment with this command's changes, sorted by name.
    #[cfg(windows)]
    fn environment(&self) -> Vec<(OsString, OsString)> {
        let mut env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        for (key, value) in &self.env {
            env.retain(|(existing, _)| !same_key(existing, key));
            if let Some(value) = value {
                env.push((key.clone(), value.clone()));
            }
        }
        env.sort_by_key(|(key, _)| key.to_string_lossy().to_uppercase());
        env
    }
}

/// Whether two environment variable names name the same variable, ignoring case as Windows does.
#[cfg(windows)]
fn same_key(a: &OsStr, b: &OsStr) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// A sandboxed program that's running.
pub struct Child {
    pub stdin: Option<PipeWriter>,
    pub stdout: Option<PipeReader>,
    inner: imp::Child,
}

impl Child {
    pub fn id(&self) -> u32 {
        self.inner.id()
    }

    /// Ends it, and every program it started.
    pub fn kill(&mut self) -> io::Result<()> {
        self.inner.kill()
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.inner.wait()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.inner.try_wait()
    }
}

impl std::fmt::Debug for Child {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Child").field("id", &self.id()).finish()
    }
}

/// Makes `link` a folder that leads to `target`, as a junction on Windows and a symbolic link
/// elsewhere, so a sandbox can be given a folder of its own that holds another it may only read.
/// Replaces a link at `link` that leads elsewhere.
pub fn link_folder(link: &Path, target: &Path) -> Result<()> {
    if fs::read_link(link).is_ok_and(|existing| same_path(&existing, target)) {
        return Ok(());
    }
    if fs::symlink_metadata(link).is_ok() {
        fs::remove_dir(link)
            .or_else(|_| fs::remove_file(link))
            .with_context(|| format!("Couldn't replace {}", link.display()))?;
    }
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    windows::junction(link, target)?;
    Ok(())
}

/// Whether two paths are the same, ignoring Windows' `\\?\` and `\??\` prefixes.
fn same_path(a: &Path, b: &Path) -> bool {
    let plain = |path: &Path| {
        let text = path.to_string_lossy();
        text.strip_prefix(r"\\?\")
            .or_else(|| text.strip_prefix(r"\??\"))
            .unwrap_or(&text)
            .to_owned()
    };
    plain(a) == plain(b)
}

/// A short name for `path`, the same each time, such as for a folder of its own.
pub fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    };
    Sha256::digest(text.as_bytes())[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests;
