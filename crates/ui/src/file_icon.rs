//! The icon of a file, from the language it's highlighted as.

use std::path::{Path, is_separator};

use components::FileIcon;
use gpui::{App, Entity};
use model::Projects;

/// The icon of the file at `path` in a worktree.
pub(crate) fn file_icon(path: &Path, projects: &Entity<Projects>, cx: &App) -> FileIcon {
    let language = projects.read(cx).language(path);
    let path = path.to_string_lossy();
    let name = path.rsplit(is_separator).next().unwrap_or_default();
    FileIcon::file(name, language.as_str())
}

#[cfg(test)]
mod tests;
