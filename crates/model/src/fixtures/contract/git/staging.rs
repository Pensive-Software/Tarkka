//! Checks that staging, and deleting a file, show in the changes.

use std::path::Path;

use crate::{Earlier, FileChange, FileStatus, GitBackend, Staging, Trust, Version};
use Trust::Trusted;

use super::support::{assert_staged, paths};

/// Staging all of the files, none of them, then one, shows that way when the changes are read.
pub(super) fn staging_shows_in_the_changes(backend: &dyn GitBackend, worktree: &Path) {
    let set_staged = |files: &[FileChange], staged| {
        let paths = paths(files, staged);
        backend
            .set_staged(worktree, Trusted, &paths, staged)
            .unwrap();
        backend
            .changes(worktree, Trusted, Earlier::up_to(0), None)
            .unwrap()
            .uncommitted
    };
    let uncommitted = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted;

    let uncommitted = set_staged(&uncommitted, true);
    assert_staged(&uncommitted, |_| true);

    let uncommitted = set_staged(&uncommitted, false);
    assert_staged(&uncommitted, |_| false);

    let first = uncommitted.first().expect("a file is uncommitted").clone();
    let uncommitted = set_staged(std::slice::from_ref(&first), true);
    assert_staged(&uncommitted, |file| file.path == first.path);
}

pub(super) fn a_deleted_file_leaves_the_disk_and_is_staged(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let changes = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    let modified = changes
        .uncommitted
        .iter()
        .find(|file| file.status() == FileStatus::Modified && file.renamed_from.is_none());
    let path = modified.expect("a file is modified").path.clone();
    backend.delete_file(worktree, Trusted, &path).unwrap();
    assert_eq!(
        backend.read_file(worktree, &path).unwrap(),
        Version::Missing
    );
    let changes = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    let file = changes.file(&path).expect("the deletion is uncommitted");
    assert_eq!(
        (file.status(), file.staging()),
        (FileStatus::Deleted, Staging::Staged)
    );
}
