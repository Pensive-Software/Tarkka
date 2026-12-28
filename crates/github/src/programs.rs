//! Finds the programs that Tarkka asks about GitHub, such as `gh`, and gets them ready to run.

use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Where programs might be, in the order to try. The default has none.
#[derive(Clone, Debug, Default)]
pub(crate) struct Programs {
    folders: Vec<PathBuf>,
}

impl Programs {
    pub(crate) fn from_env() -> Self {
        let mut folders = on_path(&env::var_os("PATH").unwrap_or_default());
        folders.extend(install_folders());
        Self { folders }
    }

    #[cfg(all(test, unix))]
    pub(crate) fn looking_in(folder: &Path) -> Self {
        Self {
            folders: vec![folder.into()],
        }
    }

    pub(crate) fn find(&self, name: &str) -> Option<PathBuf> {
        let name = format!("{name}{}", env::consts::EXE_SUFFIX);
        let paths = self.folders.iter().map(|folder| folder.join(&name));
        paths.into_iter().find(|path| runnable(path))
    }
}

/// Runs `program` with nothing to read and no window of its own.
pub(crate) fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Without it, every call flashes a console window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The folders on `path`, without the relative ones, which would run whatever is in the folder
/// Tarkka started from.
fn on_path(path: &OsStr) -> Vec<PathBuf> {
    env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .collect()
}

/// An app opened from the Dock gets launchd's `PATH`, which has none of these.
#[cfg(target_os = "macos")]
fn install_folders() -> Vec<PathBuf> {
    ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
        .map(PathBuf::from)
        .into()
}

/// Where the installer of `gh` puts it, which the `PATH` lacks until Tarkka is opened again.
#[cfg(windows)]
fn install_folders() -> Vec<PathBuf> {
    let programs = env::var_os("ProgramFiles");
    let folder = programs.map(|programs| PathBuf::from(programs).join("GitHub CLI"));
    folder.into_iter().collect()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn install_folders() -> Vec<PathBuf> {
    Vec::new()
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

#[cfg(test)]
mod tests;
