//! Files in a worktree that could be links out of it.

use std::path::Path;

use gpui::{App, Task};

use super::Projects;

impl Projects {
    /// Whether the file at `path` is in the worktree once links are followed, for one that's opened
    /// before the user asks for it.
    pub fn is_inside(&self, worktree: &Path, path: &Path, cx: &App) -> Task<bool> {
        let (worktree, path) = (worktree.to_path_buf(), path.to_path_buf());
        let found = (self.git).try_call(move |git| git.linked_file(&worktree, &path), cx);
        cx.background_executor()
            .spawn(async move { found.await.is_some() })
    }
}
