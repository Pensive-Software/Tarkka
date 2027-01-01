//! Finds the Git a [`GitCli`] runs: the first on the `PATH`, or in a folder Git usually installs
//! to, that's new enough for every command in this crate.

#[cfg(unix)]
use std::io::{self, IsTerminal as _};
use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use model::{GitProblem, GitVersion};

#[cfg(unix)]
use crate::shell_path;
use crate::{GitCli, command};

/// How long a problem stands before Tarkka looks for Git again. Opening a repository runs about
/// ten commands in under a second, so they share one look.
const RECHECK: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Git {
    pub path: PathBuf,
    pub version: GitVersion,
}

impl GitCli {
    pub fn from_env() -> Self {
        Self::looking_in(candidates(&env::var_os("PATH").unwrap_or_default()))
    }

    pub(crate) fn looking_in(candidates: Vec<PathBuf>) -> Self {
        Self {
            finder: Finder::new(candidates),
            shell_path: LazyLock::new(Box::new(|| None)),
        }
    }

    /// Gives Git the `PATH` of the user's shell too, so hooks find what they would in a terminal.
    /// Opened from a terminal, Tarkka has that `PATH` already, and on Windows every app does.
    pub fn with_shell_path(self) -> Self {
        #[cfg(unix)]
        if !io::stdin().is_terminal() {
            return Self {
                shell_path: LazyLock::new(Box::new(shell_path::of_users_shell)),
                ..self
            };
        }
        self
    }
}

#[derive(Debug)]
pub(crate) struct Finder {
    candidates: Vec<PathBuf>,
    recheck: Duration,
    last: Mutex<Option<(Result<Git, GitProblem>, Instant)>>,
}

impl Finder {
    fn new(candidates: Vec<PathBuf>) -> Self {
        Self {
            candidates,
            recheck: RECHECK,
            last: Mutex::default(),
        }
    }

    /// The Git found, kept until [`Self::forget`]. A problem is kept for [`RECHECK`]. Calls that
    /// arrive while it looks wait for its answer instead of looking too.
    pub(crate) fn git(&self) -> Result<Git, GitProblem> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(&*last, Some((Err(_), at)) if at.elapsed() >= self.recheck) {
            *last = None;
        }
        let (found, _) = last.get_or_insert_with(|| (find(&self.candidates), Instant::now()));
        found.clone()
    }

    /// [`Self::git`], without keeping a problem for [`RECHECK`].
    pub(crate) fn look_again(&self) -> Result<Git, GitProblem> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.take_if(|(found, _)| found.is_err());
        drop(last);
        self.git()
    }

    /// Makes the next call look again, such as after the Git it found went missing.
    pub(crate) fn forget(&self) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Where Git might be, in the order to try: each folder on `path`, then where installers put Git
/// when an app's `PATH` may not include it. A relative folder is skipped, since it would run
/// whatever `git` is in the folder Tarkka started from, and a folder listed twice is tried once.
fn candidates(path: &OsStr) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .chain(install_folders())
        .map(|folder| git_in(&folder))
        .filter(|candidate| seen.insert(candidate.clone()))
        .collect()
}

/// The `PATH` for Git and for the hooks and filters it runs, such as `npx` and `git-lfs`: the folders
/// of the user's shell, then of `ours`, then the install folders. A relative or empty one is
/// skipped. Git runs in the worktree, so it would run a program that someone's branch put there.
pub(crate) fn search_path(shell: Option<&OsStr>, ours: &OsStr) -> OsString {
    let mut seen = HashSet::new();
    let listed = shell.into_iter().chain([ours]).flat_map(env::split_paths);
    let folders = (listed.chain(install_folders()))
        .filter(|folder| folder.is_absolute() && seen.insert(folder.clone()));
    env::join_paths(folders).unwrap_or_else(|_| ours.to_owned())
}

fn git_in(folder: &Path) -> PathBuf {
    folder.join(format!("git{}", env::consts::EXE_SUFFIX))
}

/// An app opened from the Dock gets launchd's `PATH`, which has none of these.
#[cfg(target_os = "macos")]
fn install_folders() -> Vec<PathBuf> {
    ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
        .map(PathBuf::from)
        .into()
}

/// Git for Windows installs for every user or for one.
#[cfg(windows)]
fn install_folders() -> Vec<PathBuf> {
    [
        ("ProgramFiles", r"Git\cmd"),
        ("LOCALAPPDATA", r"Programs\Git\cmd"),
    ]
    .into_iter()
    .filter_map(|(base, folder)| Some(PathBuf::from(env::var_os(base)?).join(folder)))
    .collect()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn install_folders() -> Vec<PathBuf> {
    Vec::new()
}

fn find(candidates: &[PathBuf]) -> Result<Git, GitProblem> {
    first_usable(
        candidates
            .iter()
            .filter(|path| runnable(path) && !stands_in(path))
            .map(|path| check(path.clone())),
    )
}

/// The first Git that's new enough. Failing that, the first one's problem, since that's the Git the
/// user's terminal runs.
fn first_usable(
    checked: impl IntoIterator<Item = Result<Git, GitProblem>>,
) -> Result<Git, GitProblem> {
    let mut first_problem = None;
    for found in checked {
        match found {
            Ok(git) => return Ok(git),
            Err(problem) => {
                first_problem.get_or_insert(problem);
            }
        }
    }
    Err(first_problem.unwrap_or(GitProblem::Missing))
}

/// Whether this is the `git` macOS has before Apple's command line tools are installed. All it does
/// is open a prompt to install them, so Tarkka doesn't run it.
#[cfg(target_os = "macos")]
fn stands_in(path: &Path) -> bool {
    path == Path::new("/usr/bin/git")
        && !command::clean(Path::new("/usr/bin/xcode-select"))
            .arg("--print-path")
            .output()
            .is_ok_and(|printed| printed.status.success())
}

#[cfg(not(target_os = "macos"))]
fn stands_in(_: &Path) -> bool {
    false
}

/// A file that could be a program: on Unix one with an execute bit, on Windows any file.
fn runnable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

fn check(path: PathBuf) -> Result<Git, GitProblem> {
    let output = match command::clean(&path).arg("version").output() {
        Ok(output) => output,
        Err(error) => return Err(broken(path, error.to_string())),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = match (stderr.trim(), output.status.code()) {
            ("", Some(code)) => format!("it exited with code {code}"),
            ("", None) => "it was stopped".to_owned(),
            (stderr, _) => stderr.to_owned(),
        };
        return Err(broken(path, reason));
    }
    judge(path, &String::from_utf8_lossy(&output.stdout))
}

fn judge(path: PathBuf, printed: &str) -> Result<Git, GitProblem> {
    let Some(version) = parse_version(printed) else {
        return Err(broken(path, format!("it printed `{}`", printed.trim())));
    };
    if version < GitVersion::MINIMUM {
        return Err(GitProblem::TooOld { path, version });
    }
    Ok(Git { path, version })
}

fn broken(path: PathBuf, reason: String) -> GitProblem {
    GitProblem::Broken { path, reason }
}

/// Reads `git version 2.43.0`, and the builds that add to it, such as `2.39.5 (Apple Git-154)` and
/// `2.47.1.windows.2`. A missing patch number reads as zero.
fn parse_version(printed: &str) -> Option<GitVersion> {
    let numbers = printed.trim().strip_prefix("git version ")?;
    let mut numbers = numbers.split(['.', ' ']).map(str::parse::<u32>);
    let major = numbers.next()?.ok()?;
    let minor = numbers.next()?.ok()?;
    let patch = numbers.next().and_then(Result::ok).unwrap_or(0);
    Some(GitVersion::new(major, minor, patch))
}

#[cfg(test)]
mod tests;
