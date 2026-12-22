//! The changed files as a tree of folders: the order they're read in, the start that nearly all
//! of their paths share left out, and which folders show open.

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

use crate::tree::{self, Entry as TreeEntry, Open, Shape};

/// A folder holding this share of the files is left out of the paths under it.
const NEARLY_ALL: f32 = 0.8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Folder(Folder),
    File { index: usize, depth: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Folder {
    /// Its whole path, which is empty for the files in no folder.
    pub path: PathBuf,
    /// The part of the path that isn't left out or said by the folder above it.
    pub name: String,
    pub depth: usize,
    /// The files in it and in the folders under it.
    pub files: Range<usize>,
}

impl Entry {
    pub fn depth(&self) -> usize {
        match self {
            Entry::Folder(folder) => folder.depth,
            Entry::File { depth, .. } => *depth,
        }
    }

    /// The files it stands for.
    pub fn files(&self) -> Range<usize> {
        match self {
            Entry::Folder(folder) => folder.files.clone(),
            Entry::File { index, .. } => *index..index + 1,
        }
    }
}

/// Folders the user opened or closed, which stay so until reading gets to them or leaves them.
pub(super) type Toggled = HashMap<PathBuf, bool>;

/// Puts `items` in the order they're read: a folder's own files by name, then its folders.
pub(super) fn sort<T>(items: &mut [T], path: impl Fn(&T) -> &Path) {
    items.sort_by_cached_key(|item| {
        let path = path(item);
        let mut parts: Vec<_> = path
            .iter()
            .map(|part| (true, part.to_string_lossy().to_lowercase()))
            .collect();
        if let Some((is_folder, _)) = parts.last_mut() {
            *is_folder = false;
        }
        parts
    });
}

/// The deepest folder that holds nearly all of `paths`.
fn shared_folder(paths: &[PathBuf]) -> PathBuf {
    let mut shared = PathBuf::new();
    loop {
        let mut counts: HashMap<PathBuf, usize> = HashMap::new();
        let folders = paths
            .iter()
            .filter_map(|path| path.strip_prefix(&shared).ok()?.parent()?.iter().next());
        for folder in folders {
            *counts.entry(shared.join(folder)).or_default() += 1;
        }
        let enough = paths.len() as f32 * NEARLY_ALL;
        match counts
            .into_iter()
            .find(|(_, count)| *count as f32 >= enough)
        {
            Some((folder, _)) => shared = folder,
            None => return shared,
        }
    }
}

/// How the files next to each other are listed.
#[derive(PartialEq)]
enum Group {
    /// Under one row for the folder they're all right in.
    Beside(PathBuf),
    /// As a tree, with this folder left out of it.
    Under(PathBuf),
}

/// `paths`, sorted by [`sort`], as a tree with every folder in it.
pub(super) fn entries(paths: &[PathBuf]) -> Vec<Entry> {
    let shared = shared_folder(paths);
    let group = |path: &Path| {
        let parent = path.parent().unwrap_or(Path::new(""));
        if parent == Path::new("") || parent == shared {
            Group::Beside(parent.into())
        } else if path.starts_with(&shared) {
            Group::Under(shared.clone())
        } else {
            Group::Under(PathBuf::new())
        }
    };
    let mut entries = Vec::new();
    let mut start = 0;
    for run in paths.chunk_by(|a, b| group(a) == group(b)) {
        let files = start..start + run.len();
        match group(&run[0]) {
            Group::Beside(folder) => {
                let name = match folder.to_string_lossy() {
                    name if name.is_empty() => "Top level".into(),
                    name => name.into_owned(),
                };
                entries.push(Entry::Folder(Folder {
                    path: folder,
                    name,
                    depth: 0,
                    files: files.clone(),
                }));
                entries.extend(files.clone().map(|index| Entry::File { index, depth: 1 }));
            }
            Group::Under(left_out) => entries.extend(tree(run, &left_out, start)),
        }
        start = files.end;
    }
    entries
}

/// `paths` as a tree without the folder `left_out` at their start. The first is file `start`.
fn tree(paths: &[PathBuf], left_out: &Path, start: usize) -> Vec<Entry> {
    let shape = Shape {
        open: Open::All,
        fold: true,
        sort: None,
    };
    let shown = paths
        .iter()
        .map(|path| TreeEntry::file(path.strip_prefix(left_out).unwrap_or(path)));
    let mut entries = Vec::new();
    // Where each folder the row is in sits among the entries, whose files end where it does.
    let mut inside: Vec<usize> = Vec::new();
    for row in tree::rows(shown, &shape) {
        inside.truncate(row.depth);
        match row.kind {
            tree::RowKind::Folder { .. } => {
                inside.push(entries.len());
                entries.push(Entry::Folder(Folder {
                    path: left_out.join(&row.path),
                    name: row.name,
                    depth: row.depth,
                    files: start..start,
                }));
            }
            tree::RowKind::File { index } => {
                let index = start + index;
                for folder in &inside {
                    if let Entry::Folder(folder) = &mut entries[*folder] {
                        if folder.files.is_empty() {
                            folder.files.start = index;
                        }
                        folder.files.end = index + 1;
                    }
                }
                entries.push(Entry::File {
                    index,
                    depth: row.depth,
                });
            }
        }
    }
    entries
}

/// Whether `folder` shows open while file `reading` is being read: only the folders down to it do,
/// as the settings list shows only what's under the page being read.
pub(super) fn is_open(folder: &Folder, reading: usize, toggled: &Toggled) -> bool {
    let toggled = toggled.get(&folder.path).copied();
    toggled.unwrap_or_else(|| folder.files.contains(&reading))
}

/// Lets go of what the user did to the folders that reading goes into or out of, from file `from`
/// to `to`, so they open and close by themselves again.
pub(super) fn moved(entries: &[Entry], from: usize, to: usize, toggled: &mut Toggled) {
    if toggled.is_empty() {
        return;
    }
    for entry in entries {
        if let Entry::Folder(folder) = entry
            && folder.files.contains(&from) != folder.files.contains(&to)
        {
            toggled.remove(&folder.path);
        }
    }
}

/// The entries that show, by their places: every one whose folders are all open.
pub(super) fn shown(entries: &[Entry], is_open: impl Fn(&Folder) -> bool) -> Vec<usize> {
    let mut shown = Vec::new();
    let mut index = 0;
    while let Some(entry) = entries.get(index) {
        shown.push(index);
        index += 1;
        if let Entry::Folder(folder) = entry
            && !is_open(folder)
        {
            while entries
                .get(index)
                .is_some_and(|inside| inside.depth() > folder.depth)
            {
                index += 1;
            }
        }
    }
    shown
}

#[cfg(test)]
mod tests;
