//! What Tarkka knows about the computer it runs on, which the app reads once at startup.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use gpui::{App, Global, SharedString};
use jiff::{Timestamp, tz::TimeZone};

/// The app that opens folders, such as Finder.
#[derive(Clone, Debug)]
pub struct FileManager {
    /// The name the system shows for it.
    pub name: SharedString,
    /// Shows what's at a path, selected in the folder it's in.
    show: fn(&Path, &App),
}

impl FileManager {
    pub fn new(name: impl Into<SharedString>, show: fn(&Path, &App)) -> Self {
        Self {
            name: name.into(),
            show,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Desktop {
    pub home: Option<PathBuf>,
    /// Whether paths are written as Windows writes them.
    pub windows: bool,
    /// The folder `%APPDATA%` names, which only Windows has.
    pub app_data: Option<PathBuf>,
    /// `None` in the browser and the demo, whose files aren't on this computer.
    pub file_manager: Option<FileManager>,
    pub time_zone: TimeZone,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            home: None,
            windows: false,
            app_data: None,
            file_manager: None,
            time_zone: TimeZone::UTC,
        }
    }
}

impl Global for Desktop {}

impl Desktop {
    /// What the app set at startup, or the defaults where it hasn't.
    pub fn global(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }

    /// `path` as the system's own file manager takes it, with a folder it has a short name for
    /// written as that name.
    pub fn shown(&self, path: &Path) -> SharedString {
        match self.windows {
            true => windows_path(path, self.app_data.as_deref()),
            false => unix_path(path, self.home.as_deref()),
        }
        .into()
    }

    /// Shows the file or folder at `path` in the file manager, if there is one.
    pub fn open_in_file_manager(&self, path: &Path, cx: &App) {
        let Some(file_manager) = &self.file_manager else {
            return;
        };
        match self.windows {
            // File Explorer finds nothing at a path with a `/` in it.
            true => (file_manager.show)(Path::new(&with_backslashes(path)), cx),
            false => (file_manager.show)(path, cx),
        }
    }

    /// What a clock here says at `time`, such as `14:40`.
    pub fn clock(&self, time: SystemTime) -> SharedString {
        let time = Timestamp::try_from(time).unwrap_or_default();
        let time = time.to_zoned(self.time_zone.clone());
        time.strftime("%H:%M").to_string().into()
    }

    /// `text`, such as an error from Git, with the home folder in its paths written as `~`. As in
    /// [`Self::shown`], Windows has no name for it.
    pub fn shown_in(&self, text: &str) -> SharedString {
        let home = self.home.as_deref().filter(|_| !self.windows);
        let home = home.map(Path::to_string_lossy).unwrap_or_default();
        shorten_home(text, home.trim_end_matches('/')).into()
    }
}

/// Leaves `home` alone inside a longer path, and where it only starts another folder's name.
fn shorten_home(text: &str, home: &str) -> String {
    if home.is_empty() {
        return text.to_owned();
    }
    let mut shortened = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(home) {
        let starts = !(shortened.chars().chain(before.chars()).next_back())
            .is_some_and(|c| c.is_alphanumeric() || "/._-~".contains(c));
        let ends =
            !(after.chars().next()).is_some_and(|c| c.is_alphanumeric() || "._-".contains(c));
        shortened.push_str(before);
        shortened.push_str(if starts && ends { "~" } else { home });
        rest = after;
    }
    shortened + rest
}

/// `path` with the home folder written as `~`.
fn unix_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(inside) => format!("~/{}", inside.display()),
        None => path.display().to_string(),
    }
}

/// `path` with `\` between its folders, since Git writes `/` on Windows too.
fn with_backslashes(path: &Path) -> String {
    path.to_string_lossy().replace('/', r"\")
}

/// `path` as [`with_backslashes`] writes it, and the folder `app_data` written as `%APPDATA%`,
/// which File Explorer opens. It has no name for the home folder. It reads the paths as text, so
/// it works the same on every system.
fn windows_path(path: &Path, app_data: Option<&Path>) -> String {
    let path = with_backslashes(path);
    let app_data = app_data.map(with_backslashes).unwrap_or_default();
    let app_data = app_data.trim_end_matches('\\');
    let inside = path
        .split_at_checked(app_data.len())
        .filter(|(folder, _)| !folder.is_empty() && folder.eq_ignore_ascii_case(app_data))
        .map(|(_, inside)| inside)
        .filter(|inside| inside.is_empty() || inside.starts_with('\\'));
    match inside {
        Some(inside) => format!("%APPDATA%{inside}"),
        None => path,
    }
}

#[cfg(test)]
mod tests;
