//! Picks which of a worktree's files the Files panel lists, by its settings and the filter, and
//! lays them out as the tree's rows.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use model::WorktreeFiles;

use crate::project::{
    files_options::{IgnoredFiles, Sort},
    tree::{Entry, Open, Row, Shape},
};

/// What decides which rows show, read from the panel's settings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TreeOptions {
    pub dotfiles: bool,
    pub ignored: IgnoredFiles,
    pub fold: bool,
    pub sort: Sort,
}

/// The rows for `files`, opening the folders in `open`. A non-empty `filter` keeps only files
/// whose path contains it, ignoring case, and opens every folder above them.
pub(crate) fn rows<'a>(
    files: &'a WorktreeFiles,
    open: &HashSet<PathBuf>,
    filter: &str,
    options: &TreeOptions,
) -> Vec<Row> {
    let filter = filter.to_lowercase();
    let shown = |path: &Path| {
        (options.dotfiles
            || !path
                .iter()
                .any(|part| part.to_string_lossy().starts_with('.')))
            && path.to_string_lossy().to_lowercase().contains(&filter)
    };
    let with_ignored = options.ignored != IgnoredFiles::Hidden;
    let dim = options.ignored == IgnoredFiles::Dimmed;
    let ignored = |path: &'a Path, sealed| Entry {
        path,
        ignored: dim,
        sealed,
    };
    let entries = files
        .files
        .iter()
        .map(|path| Entry::file(path))
        .chain(
            files
                .ignored_files
                .iter()
                .filter(|_| with_ignored)
                .map(|path| ignored(path, false)),
        )
        .chain(
            files
                .ignored_folders
                .iter()
                .filter(|_| with_ignored && filter.is_empty())
                .map(|path| ignored(path, true)),
        )
        .filter(|entry| shown(entry.path));
    let shape = Shape {
        open: if filter.is_empty() {
            Open::Only(open)
        } else {
            Open::All
        },
        fold: options.fold,
        sort: Some(options.sort),
    };
    crate::project::tree::rows(entries, &shape)
}

/// Every folder that holds one of `files`, so opening them all shows the whole tree.
pub(crate) fn folders(files: &WorktreeFiles) -> HashSet<PathBuf> {
    files
        .files
        .iter()
        .chain(&files.ignored_files)
        .flat_map(|path| ancestors(path))
        .collect()
}

/// Every folder above `path`, so opening them all shows it.
pub(crate) fn ancestors(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    path.ancestors()
        .skip(1)
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests;
