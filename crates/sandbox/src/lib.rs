//! Runs a program that can read only the files and folders it's given, change only the folders
//! it's given, and reach no network unless it's let.
//!
//! Tarkka runs each language server that analyzes a pull request in one, and the host and builds of
//! each plugin the user hasn't trusted. A server like rust-analyzer runs the repository's build
//! scripts and proc macros, and a pull request can change those, so opening one mustn't let its
//! code read the user's keys or tokens, change their other files, or send anything anywhere.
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
//!
//! [`Command::unconfined`] does run one as it is, for a server or a trusted plugin that
//! analyzes the user's own worktree, and only makes sure that what it starts ends with it.

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    io::{PipeReader, PipeWriter},
    path::{Path, PathBuf},
    process::ExitStatus,
};

use anyhow::{Context as _, Result};
use sha2::{Digest, Sha256};

pub mod folders;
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
    /// Names the sandbox. On Windows, programs with the same name share an AppContainer, where one
    /// can take over another and use what that was given. So those that mustn't reach what each
    /// other is given need different names.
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
    /// Whether it may take connections, as two programs of one build do to talk. It matters on
    /// macOS, where other machines can then connect to it too, as elsewhere what may reach the
    /// internet, or on Windows what shares its sandbox, can anyway.
    pub listen: bool,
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
    /// With its output, in the order it wrote both.
    Output,
}

/// A program to run, in a sandbox unless it's [`unconfined`](Self::unconfined), with its standard
/// input and output piped to Tarkka.
#[derive(Clone, Debug)]
pub struct Command {
    program: PathBuf,
    confined: bool,
    args: Vec<OsString>,
    /// Changes to Tarkka's environment: a value to set, or `None` to remove.
    env: Vec<(OsString, Option<OsString>)>,
    current_dir: Option<PathBuf>,
    stderr: Stderr,
    policy: Policy,
    /// Files it's kept from seeing are there, where the system can.
    hidden: Vec<PathBuf>,
    /// Whether it keeps Tarkka's variables about reaching the internet, when it may.
    network_settings: bool,
    /// Whether what it starts has to stay in its process group, where the system can keep it.
    stays_in_group: bool,
}

impl Command {
    /// Runs `program`, which must be an absolute path, in a sandbox that `policy` describes. It
    /// can always run `program` itself.
    pub fn new(program: impl Into<PathBuf>, policy: Policy) -> Self {
        Self {
            program: program.into(),
            confined: true,
            args: Vec::new(),
            env: Vec::new(),
            current_dir: None,
            stderr: Stderr::Null,
            policy,
            hidden: Vec::new(),
            network_settings: true,
            stays_in_group: false,
        }
    }

    /// Runs `program` with no sandbox and all of Tarkka's environment, as the user would. Only for
    /// what they'd run themselves, as in a repository they trust. What it starts still ends with
    /// it.
    pub fn unconfined(program: impl Into<PathBuf>) -> Self {
        Self {
            confined: false,
            ..Self::new(program, Policy::default())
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

    /// Gives it `args` alone, rather than any it had.
    pub fn set_args(&mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> &mut Self {
        self.args.clear();
        self.args(args)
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

    /// Keeps it from seeing that the file at `path` is there, where the system can, which is on
    /// macOS. On Windows it can't see a file it isn't given anyway, and on Linux it sees the
    /// file is there but can't read it.
    pub fn hide(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.hidden.push(path.into());
        self
    }

    /// Keeps from it Tarkka's variables about reaching the internet, such as a proxy with its
    /// password, for a program that wouldn't use them.
    pub fn without_network_settings(&mut self) -> &mut Self {
        self.network_settings = false;
        self
    }

    /// Keeps what it starts from leaving its process group, where the system can, which is on
    /// Linux, so all of it stops with it. On Windows it stops anyway.
    pub fn stay_in_group(&mut self) -> &mut Self {
        self.stays_in_group = true;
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

    /// Starts it. Fails when the system can't sandbox it, rather than run it outside a sandbox that
    /// it's meant to have.
    pub fn spawn(&self) -> Result<Child> {
        self.spawn_reporting(&|_| {})
    }

    /// [`spawn`](Self::spawn), telling `report` how far it is through setting up the sandbox,
    /// which on Windows can take minutes the first time it's given a large folder: `None` until
    /// it knows, then the fraction done. It isn't told anything when there's nothing to set up.
    pub fn spawn_reporting(&self, report: Report<'_>) -> Result<Child> {
        if !self.confined {
            return imp::spawn_unconfined(self)
                .with_context(|| format!("Couldn't start {}", self.program.display()));
        }
        let mut policy = self.policy.clone();
        // The certificates the variables it keeps say to trust, wherever they are.
        if policy.network {
            let certificates = self.environment().into_iter().filter(|(key, value)| {
                CERTIFICATES.iter().any(|name| same_key(key, name.as_ref()))
                    && Path::new(value).is_absolute()
            });
            policy
                .read
                .extend(certificates.map(|(_, value)| value.into()));
        }
        policy.read.retain(|path| path.exists());
        policy.read.push(self.program.clone());
        for folder in &policy.write {
            own_folder(folder)?;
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

    /// What the program's environment is: what it keeps of Tarkka's, as [`KEPT`] says, or all of it
    /// without a sandbox, with this command's changes, sorted by name.
    fn environment(&self) -> Vec<(OsString, OsString)> {
        self.environment_from(std::env::vars_os())
    }

    /// [`environment`](Self::environment), from `inherited` rather than Tarkka's environment.
    fn environment_from(
        &self,
        inherited: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Vec<(OsString, OsString)> {
        let online = self.policy.network && self.network_settings;
        let mut env: Vec<(OsString, OsString)> = (inherited.into_iter())
            .filter(|(key, _)| !self.confined || kept(key, online))
            .collect();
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

/// The variables of Tarkka's environment a sandboxed program keeps: what finding programs, the
/// system's own folders and the language need. People keep tokens and keys in theirs, such as
/// `GITHUB_TOKEN`, which a pull request's build script could otherwise read and send.
const KEPT: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TERM",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "__CF_USER_TEXT_ENCODING",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "OS",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_IDENTIFIER",
    "PROCESSOR_LEVEL",
    "PROCESSOR_REVISION",
    "USERNAME",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "CommonProgramFiles",
    "CommonProgramFiles(x86)",
    "CommonProgramW6432",
    "ALLUSERSPROFILE",
    "PUBLIC",
    "RUST_BACKTRACE",
    "RUST_LOG",
    // What builds of C code a build script makes need.
    "SDKROOT",
    "DEVELOPER_DIR",
    "CC",
    "CXX",
    "AR",
    "PKG_CONFIG_PATH",
    "LIBCLANG_PATH",
];

/// Those kept too when a program may reach the internet: proxies, which may hold a password the
/// proxy needs, the certificates to trust, and where rustup downloads from.
const KEPT_ONLINE: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NIX_SSL_CERT_FILE",
    "RUSTUP_DIST_SERVER",
    "RUSTUP_UPDATE_ROOT",
];

/// Those of [`KEPT_ONLINE`] that name certificates, which the program is let read.
const CERTIFICATES: &[&str] = &["SSL_CERT_FILE", "SSL_CERT_DIR", "NIX_SSL_CERT_FILE"];

/// The beginnings of Cargo's network settings, kept when a program may reach the internet, such
/// as a mirror in place of crates.io, but not its tokens.
const KEPT_ONLINE_STARTS: &[&str] = &[
    "CARGO_HTTP_",
    "CARGO_NET_",
    "CARGO_REGISTRIES_",
    "CARGO_REGISTRY_",
];

/// Whether a sandboxed program keeps Tarkka's variable `key`, `online` or not. Names are matched
/// ignoring case, as Windows does, and as proxies are often named in lowercase.
fn kept(key: &OsStr, online: bool) -> bool {
    let key = key.to_string_lossy().to_uppercase();
    let listed = |names: &[&str]| names.iter().any(|name| name.eq_ignore_ascii_case(&key));
    let secret = key.ends_with("TOKEN") || key.contains("CREDENTIAL");
    let network = listed(KEPT_ONLINE)
        || (KEPT_ONLINE_STARTS
            .iter()
            .any(|start| key.starts_with(start))
            && !secret);
    listed(KEPT) || (online && network) || key.starts_with("LC_")
}

/// Whether two environment variable names name the same variable, ignoring case on Windows, as
/// it does.
fn same_key(a: &OsStr, b: &OsStr) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

/// A program that's running.
pub struct Child {
    pub stdin: Option<PipeWriter>,
    pub stdout: Option<PipeReader>,
    /// What it was to read that it can't, as only an administrator may let it.
    unreadable: Vec<PathBuf>,
    inner: imp::Child,
}

impl Child {
    pub fn id(&self) -> u32 {
        self.inner.id()
    }

    /// The files and folders of its policy's `read` it can't read, which on Windows are those
    /// only an administrator may let it read, unless every app package may read them already.
    /// It can read every other.
    pub fn unreadable(&self) -> &[PathBuf] {
        &self.unreadable
    }

    /// Calls `exited` on a thread of its own once it has ended, even while something else holds
    /// its pipes open, as a program Tarkka started at the same time on Windows might. Elsewhere,
    /// its output ending says it has ended, so this does nothing.
    pub fn on_exit(&self, exited: impl FnOnce() + Send + 'static) -> io::Result<()> {
        #[cfg(windows)]
        return self.inner.on_exit(exited);
        #[cfg(not(windows))]
        {
            drop(exited);
            Ok(())
        }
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

/// Whether any sandbox can read the file at `path`, whatever its policy says, as one in the system's
/// own folders. Never on macOS, where [`Command::hide`] keeps a file from one.
pub fn reads_anyway(path: &Path) -> bool {
    #[cfg(windows)]
    return windows::reads_anyway(path);
    #[cfg(target_os = "linux")]
    return linux::reads_anyway(path);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = path;
        false
    }
}

/// Whether Tarkka runs as administrator. On Windows a sandbox it starts then isn't told which drive
/// a path is on, which WASI needs to list a folder, or to make, rename or remove one, so a plugin
/// can't there. Reading and writing files still works.
pub fn elevated() -> bool {
    #[cfg(windows)]
    return windows::elevated();
    #[cfg(not(windows))]
    return false;
}

/// Makes `folder` one a sandbox may change: a real folder, and not a link a sandbox put in its
/// place, as on macOS it can, which would lead its next start's grant, or what Tarkka writes
/// there, to wherever the link leads. Makes it if it's missing.
pub fn own_folder(folder: &Path) -> Result<()> {
    if let Ok(found) = fs::symlink_metadata(folder) {
        if found.is_dir() && !found.file_type().is_symlink() {
            return Ok(());
        }
        fs::remove_file(folder)
            .or_else(|_| fs::remove_dir(folder))
            .with_context(|| format!("Couldn't replace {}", folder.display()))?;
    }
    fs::create_dir_all(folder).with_context(|| format!("Couldn't make {}", folder.display()))
}

/// Moves a file Tarkka wrote at `staged`, in a folder no sandbox may change, to `at`, in one a
/// sandbox may, replacing whatever is there, a link a sandbox put there included, rather than
/// following it. The file can then be used as one made there could be, which on Windows a moved
/// file otherwise can't, as it keeps the permissions of the folder it was written in.
pub fn place_file(staged: &Path, at: &Path) -> Result<()> {
    #[cfg(windows)]
    return windows::place_file(staged, at);
    #[cfg(unix)]
    return fs::rename(staged, at).with_context(|| format!("Couldn't write {}", at.display()));
}

/// Makes `link` a folder that leads to `target`, as a junction on Windows and a symbolic link
/// elsewhere, so a sandbox can be given a folder of its own that holds another it may only read.
/// Replaces whatever else is at `link`, a link that leads elsewhere or what a sandbox put there,
/// without following a link.
pub fn link_folder(link: &Path, target: &Path) -> Result<()> {
    if fs::read_link(link).is_ok_and(|existing| same_path(&existing, target)) {
        return Ok(());
    }
    if let Ok(found) = fs::symlink_metadata(link) {
        let removed = if found.is_dir() && !found.file_type().is_symlink() {
            fs::remove_dir_all(link)
        } else {
            fs::remove_dir(link).or_else(|_| fs::remove_file(link))
        };
        removed.with_context(|| format!("Couldn't replace {}", link.display()))?;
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
