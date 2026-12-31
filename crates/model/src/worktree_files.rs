//! Every file in a worktree, as Git sees it: the ones it tracks or would add, and the ones
//! `.gitignore` leaves out.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeFiles {
    /// Every file on disk that Git tracks or would add, relative to the worktree's root. A
    /// tracked file deleted from disk isn't here.
    pub files: Vec<PathBuf>,
    /// Files that `.gitignore` leaves out.
    pub ignored_files: Vec<PathBuf>,
    /// Folders that `.gitignore` leaves out whole, such as `target`. What's in one is read only
    /// once it's opened, into [`OpenedFolders`].
    pub ignored_folders: Vec<PathBuf>,
}

/// What's in each ignored folder that's been opened, by the folder's path.
pub type OpenedFolders = HashMap<PathBuf, Arc<FolderContents>>;

/// What's directly in one folder, in no order. Paths are relative to the worktree's root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderContents {
    /// Links too, even to a folder.
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
}

impl WorktreeFiles {
    /// Whether a file or folder is at `path`, as far as the lists tell: anything in an ignored
    /// folder counts.
    pub fn has(&self, path: &Path) -> bool {
        self.lists(path) || self.in_ignored_folder(path)
    }

    /// Whether a file is at `path`, as far as the lists tell: anything in an ignored folder counts.
    pub fn has_file(&self, path: &Path) -> bool {
        let mut listed = self.files.iter().chain(&self.ignored_files);
        listed.any(|file| file == path) || self.in_ignored_folder(path)
    }

    /// Whether `path` is an ignored folder or inside one.
    pub fn in_ignored_folder(&self, path: &Path) -> bool {
        (self.ignored_folders.iter()).any(|folder| path.starts_with(folder))
    }

    /// Whether the lists name a file or folder at `path`, or anything in it.
    pub fn lists(&self, path: &Path) -> bool {
        (self.files.iter())
            .chain(&self.ignored_files)
            .chain(&self.ignored_folders)
            .any(|listed| listed.starts_with(path))
    }
}

#[cfg(test)]
mod tests;
