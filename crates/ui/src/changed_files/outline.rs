//! The rows changed files are listed in, flat or as a tree of folders, in the order they're read,
//! and which of the folders are open.

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

use gpui::SharedString;

use super::FileLayout;
use crate::tree::{self, Entry as TreeEntry, Open, Shape};

/// A folder holding this share of the files is left out of the paths under it.
const NEARLY_ALL: f32 = 0.8;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Entry {
    Folder(Folder),
    File {
        index: usize,
        depth: usize,
        /// The folder to say after its name, when a flat list has another file by that name.
        place: Option<SharedString>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Folder {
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

    pub fn files(&self) -> Range<usize> {
        match self {
            Entry::Folder(folder) => folder.files.clone(),
            Entry::File { index, .. } => *index..index + 1,
        }
    }
}

/// An entry that shows, given which folders are open.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Row {
    File {
        index: usize,
        depth: usize,
        place: Option<SharedString>,
    },
    Folder {
        folder: Folder,
        open: bool,
    },
}

impl Row {
    /// Whether it's the row for `file`, or for a closed folder that has it.
    pub fn stands_for(&self, file: usize) -> bool {
        match self {
            Row::File { index, .. } => *index == file,
            Row::Folder { folder, open } => !open && folder.holds(Some(file)),
        }
    }
}

/// Folders the user opened or closed, which stay so until reading gets to them or leaves them.
pub(crate) type Toggled = HashMap<PathBuf, bool>;

/// The deepest folder that holds nearly all of `paths`.
fn shared_folder(paths: &[&Path]) -> PathBuf {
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

/// Every row for `paths`, which are in [`model::list_order`], with all the folders open.
pub(crate) fn entries<'a>(
    layout: FileLayout,
    paths: impl IntoIterator<Item = &'a Path>,
) -> Vec<Entry> {
    let paths: Vec<_> = paths.into_iter().collect();
    let shared = shared_folder(&paths);
    match layout {
        FileLayout::Flat => flat(&paths, &shared),
        FileLayout::Tree => folders(&paths, &shared),
    }
}

fn flat(paths: &[&Path], shared: &Path) -> Vec<Entry> {
    let mut named: HashMap<_, usize> = HashMap::new();
    for path in paths {
        *named.entry(path.file_name()).or_default() += 1;
    }
    let file = |(index, path): (usize, &&Path)| Entry::File {
        index,
        depth: 0,
        place: (named[&path.file_name()] > 1)
            .then(|| place(path, shared))
            .flatten(),
    };
    paths.iter().enumerate().map(file).collect()
}

/// The folder `path` is in, without the `shared` one unless it's right in that. `None` at the top.
fn place(path: &Path, shared: &Path) -> Option<SharedString> {
    let folder = path.parent()?;
    let folder = match folder.strip_prefix(shared) {
        Ok(under) if under == Path::new("") => Path::new(folder.file_name()?),
        Ok(under) => under,
        Err(_) => folder,
    };
    Some(folder.to_string_lossy().into_owned().into())
}

fn folders(paths: &[&Path], shared: &Path) -> Vec<Entry> {
    let group = |path: &Path| {
        let parent = path.parent().unwrap_or(Path::new(""));
        if parent == Path::new("") || parent == shared {
            Group::Beside(parent.into())
        } else if path.starts_with(shared) {
            Group::Under(shared.into())
        } else {
            Group::Under(PathBuf::new())
        }
    };
    let mut entries = Vec::new();
    let mut start = 0;
    for run in paths.chunk_by(|a, b| group(a) == group(b)) {
        let files = start..start + run.len();
        match group(run[0]) {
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
                entries.extend(files.clone().map(|index| Entry::File {
                    index,
                    depth: 1,
                    place: None,
                }));
            }
            Group::Under(left_out) => entries.extend(tree(run, &left_out, start)),
        }
        start = files.end;
    }
    entries
}

/// `paths` as a tree without the folder `left_out` at their start. The first is file `start`.
fn tree(paths: &[&Path], left_out: &Path, start: usize) -> Vec<Entry> {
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
                    place: None,
                });
            }
        }
    }
    entries
}

impl Folder {
    pub fn holds(&self, file: Option<usize>) -> bool {
        file.is_some_and(|file| self.files.contains(&file))
    }

    /// Whether it shows open while file `reading` is being read: only the folders down to it do.
    pub fn is_open(&self, reading: Option<usize>, toggled: &Toggled) -> bool {
        let toggled = toggled.get(&self.path).copied();
        toggled.unwrap_or_else(|| self.holds(reading))
    }
}

/// Lets go of what the user did to the folders that reading goes into or out of, from file `from`
/// to `to`, so they open and close by themselves again. Either is `None` for a file that isn't in
/// this list.
pub(crate) fn moved(
    entries: &[Entry],
    from: Option<usize>,
    to: Option<usize>,
    toggled: &mut Toggled,
) {
    if toggled.is_empty() {
        return;
    }
    for entry in entries {
        if let Entry::Folder(folder) = entry
            && folder.holds(from) != folder.holds(to)
        {
            toggled.remove(&folder.path);
        }
    }
}

/// The rows of `paths` that show while the one at `reading` is being read.
pub(crate) fn rows<'a>(
    layout: FileLayout,
    paths: impl IntoIterator<Item = &'a Path>,
    reading: Option<usize>,
    toggled: &Toggled,
) -> Vec<Row> {
    let entries = entries(layout, paths);
    let is_open = |folder: &Folder| folder.is_open(reading, toggled);
    shown(&entries, is_open)
        .into_iter()
        .map(|entry| match entries[entry].clone() {
            Entry::File {
                index,
                depth,
                place,
            } => Row::File {
                index,
                depth,
                place,
            },
            Entry::Folder(folder) => Row::Folder {
                open: is_open(&folder),
                folder,
            },
        })
        .collect()
}

/// The entries that show, by their places: every one whose folders are all open.
pub(crate) fn shown(entries: &[Entry], is_open: impl Fn(&Folder) -> bool) -> Vec<usize> {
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
