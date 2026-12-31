//! Every file in a worktree, as Git sees it: the ones it tracks or would add, and the ones
//! `.gitignore` leaves out.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorktreeFiles {
    /// Every file on disk that Git tracks or would add, relative to the worktree's root. A
    /// tracked file deleted from disk isn't here.
    pub files: Vec<PathBuf>,
    /// Files that `.gitignore` leaves out.
    pub ignored_files: Vec<PathBuf>,
    /// Folders that `.gitignore` leaves out whole, such as `target`. Their contents aren't listed.
    pub ignored_folders: Vec<PathBuf>,
}

impl WorktreeFiles {
    /// Whether a file or folder is at `path`, as far as the lists tell: anything in an ignored
    /// folder counts.
    pub fn has(&self, path: &Path) -> bool {
        self.lists(path) || (self.ignored_folders.iter()).any(|folder| path.starts_with(folder))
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
