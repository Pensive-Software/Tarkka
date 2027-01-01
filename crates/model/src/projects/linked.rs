//! Files in a worktree that could be links out of it: those a Markdown file links to or shows, and
//! one that's opened before the user asks for it.

use std::path::{Path, PathBuf};

use anyhow::Result;
use gpui::{App, Task};

use super::Projects;
use crate::LARGEST_IMAGE;

impl Projects {
    /// Whether the file at `path` is in the worktree once links are followed, for one that's opened
    /// before the user asks for it.
    pub fn is_inside(&self, worktree: &Path, path: &Path, cx: &App) -> Task<bool> {
        let (worktree, path) = (worktree.to_path_buf(), path.to_path_buf());
        let found = (self.git).try_call(move |git| git.linked_file(&worktree, &path), cx);
        cx.background_executor()
            .spawn(async move { found.await.is_some() })
    }

    /// Where the file that a link names really is, as [`crate::GitBackend::linked_file`] says.
    pub fn find_linked(
        &self,
        worktree: &Path,
        path: PathBuf,
        cx: &mut App,
    ) -> Task<Result<PathBuf>> {
        let worktree = worktree.to_path_buf();
        self.git.call(
            format!("Couldn't open {}", path.display()),
            move |git| git.linked_file(&worktree, &path),
            cx,
        )
    }

    /// The bytes of an image, or `None` when it can't be read, is larger than the forge's may be, or
    /// isn't in the worktree.
    pub fn read_image(&self, worktree: &Path, path: &Path, cx: &App) -> Task<Option<Vec<u8>>> {
        let (worktree, path) = (worktree.to_path_buf(), path.to_path_buf());
        (self.git).try_call(
            move |git| git.read_linked(&worktree, &path, LARGEST_IMAGE),
            cx,
        )
    }
}
