//! What Tarkka knows about the computer it runs on, which the app reads once at startup.

use std::path::{Path, PathBuf};

use gpui::{App, Global, SharedString};

#[derive(Clone, Debug)]
pub struct Desktop {
    pub home: Option<PathBuf>,
    /// Whether paths are written as Windows writes them.
    pub windows: bool,
    /// The folder `%APPDATA%` names, which only Windows has.
    pub app_data: Option<PathBuf>,
    /// The name the system shows for the app that opens folders, such as Finder.
    pub file_manager: SharedString,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            home: None,
            windows: false,
            app_data: None,
            file_manager: "your file manager".into(),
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
}

/// `path` with the home folder written as `~`.
fn unix_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(inside) => format!("~/{}", inside.display()),
        None => path.display().to_string(),
    }
}

/// `path` with `\` between its folders, since Git writes `/` on Windows too, and the folder
/// `app_data` written as `%APPDATA%`, which File Explorer opens. It has no name for the home
/// folder. It reads the paths as text, so it works the same on every system.
fn windows_path(path: &Path, app_data: Option<&Path>) -> String {
    let written = |path: &Path| path.to_string_lossy().replace('/', r"\");
    let path = written(path);
    let app_data = app_data.map(written).unwrap_or_default();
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
