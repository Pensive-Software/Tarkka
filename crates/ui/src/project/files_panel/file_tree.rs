//! Picks which of a worktree's files the Files panel lists, by its settings and the filter, and
//! lays them out as the tree's rows.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use model::{OpenedFolders, WorktreeFiles};

use crate::{
    project::files_options::IgnoredFiles,
    tree::{Entry, Open, Row, Shape, Sort},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TreeOptions {
    pub dotfiles: bool,
    pub ignored: IgnoredFiles,
    pub fold: bool,
    pub sort: Sort,
}

/// A `filter` matches the whole path, ignoring case, and opens every folder above a match. It
/// leaves out ignored folders.
pub(crate) fn rows<'a>(
    files: &'a WorktreeFiles,
    opened: &'a OpenedFolders,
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
    let ignored = |path: &'a Path, folder| Entry {
        path,
        ignored: dim,
        folder,
    };
    let mut in_folders = Vec::new();
    if with_ignored && filter.is_empty() {
        let mut left: Vec<_> = files.ignored_folders.iter().collect();
        while let Some(folder) = left.pop() {
            in_folders.push(ignored(folder, true));
            if let Some(contents) = opened.get(folder).filter(|_| open.contains(folder)) {
                in_folders.extend(contents.files.iter().map(|path| ignored(path, false)));
                left.extend(&contents.folders);
            }
        }
    }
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
        .chain(in_folders)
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
    crate::tree::rows(entries, &shape)
}

/// Every folder but the ignored ones, which are read only when they're opened one by one.
pub(crate) fn folders(files: &WorktreeFiles) -> HashSet<PathBuf> {
    files
        .files
        .iter()
        .chain(&files.ignored_files)
        .flat_map(|path| ancestors(path))
        .collect()
}

pub(crate) fn ancestors(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    path.ancestors()
        .skip(1)
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests;
