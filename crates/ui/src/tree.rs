//! Folds paths into a tree's rows: chains of single-child folders joined into one row, closed
//! folders' contents left out, and each folder's children sorted or kept in the order they came.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// One path to place in the tree.
pub(crate) struct Entry<'a> {
    pub path: &'a Path,
    /// Drawn dimmed, for what `.gitignore` leaves out.
    pub ignored: bool,
    /// A folder whose contents aren't listed, so it can't open.
    pub sealed: bool,
}

impl<'a> Entry<'a> {
    pub fn file(path: &'a Path) -> Self {
        Self {
            path,
            ignored: false,
            sealed: false,
        }
    }
}

pub(crate) enum Open<'a> {
    All,
    Only(&'a HashSet<PathBuf>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    FoldersFirst,
    Mixed,
}

/// How the entries become rows.
pub(crate) struct Shape<'a> {
    pub open: Open<'a>,
    pub fold: bool,
    /// `None` keeps the order in which files and folders first appear.
    pub sort: Option<Sort>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RowKind {
    Folder {
        open: bool,
        openable: bool,
    },
    /// The file at this index of the entries.
    File {
        index: usize,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// A folded chain's path is its deepest folder's.
    pub path: PathBuf,
    /// The last part of the path, or a folded chain joined with `/`.
    pub name: String,
    pub depth: usize,
    pub kind: RowKind,
    pub ignored: bool,
}

#[derive(Default)]
struct Node {
    children: BTreeMap<String, Node>,
    /// The index of the first entry at or under this node, which orders it when nothing sorts.
    first: usize,
    /// Set on a file.
    index: Option<usize>,
    ignored: bool,
    sealed: bool,
}

pub(crate) fn rows<'a>(entries: impl IntoIterator<Item = Entry<'a>>, shape: &Shape) -> Vec<Row> {
    let mut root = Node::default();
    for (index, entry) in entries.into_iter().enumerate() {
        root.insert(entry, index);
    }
    let mut rows = Vec::new();
    root.flatten(Path::new(""), 0, shape, &mut rows);
    rows
}

impl Node {
    fn insert(&mut self, entry: Entry, index: usize) {
        let mut node = self;
        for part in entry.path.iter() {
            node = node
                .children
                .entry(part.to_string_lossy().into_owned())
                .or_insert_with(|| Node {
                    first: index,
                    ..Node::default()
                });
        }
        node.index = (!entry.sealed).then_some(index);
        node.ignored = entry.ignored;
        node.sealed = entry.sealed;
    }

    fn is_folder(&self) -> bool {
        self.index.is_none()
    }

    /// Adds the rows for this folder's children, which sit `depth` levels in under `path`.
    fn flatten(&self, path: &Path, depth: usize, shape: &Shape, rows: &mut Vec<Row>) {
        let mut children: Vec<_> = self.children.iter().collect();
        match shape.sort {
            None => children.sort_by_key(|(_, node)| node.first),
            Some(sort) => children.sort_by_cached_key(|(name, node)| {
                let files_after = sort == Sort::FoldersFirst && !node.is_folder();
                (files_after, name.to_lowercase())
            }),
        }
        for (name, mut node) in children {
            let mut name = name.clone();
            let mut full = path.join(&name);
            if node.is_folder() && shape.fold {
                while let [(next, inner)] = node.children.iter().collect::<Vec<_>>()[..]
                    && inner.is_folder()
                    && !inner.sealed
                {
                    name = format!("{name}/{next}");
                    full = full.join(next);
                    node = inner;
                }
            }
            let kind = match node.index {
                Some(index) => RowKind::File { index },
                None => RowKind::Folder {
                    open: !node.sealed
                        && match shape.open {
                            Open::All => true,
                            Open::Only(open) => open.contains(&full),
                        },
                    openable: !node.sealed,
                },
            };
            let open = matches!(kind, RowKind::Folder { open: true, .. });
            rows.push(Row {
                path: full.clone(),
                name,
                depth,
                kind,
                ignored: node.ignored,
            });
            if open {
                node.flatten(&full, depth + 1, shape, rows);
            }
        }
    }
}

#[cfg(test)]
mod tests;
