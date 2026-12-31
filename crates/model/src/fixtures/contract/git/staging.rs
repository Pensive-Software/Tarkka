//! Checks that staging, and deleting a file, show in the changes.

use std::path::Path;

use crate::{FileChange, FileStatus, GitBackend, Staging, Trust, Version};
use Trust::Trusted;

use super::support::{assert_staged, changes, paths};

pub(super) fn staging_shows_in_the_changes(backend: &dyn GitBackend, worktree: &Path) {
    let set_staged = |files: &[FileChange], staged| {
        let paths = paths(files, staged);
        backend
            .set_staged(worktree, Trusted, &paths, staged)
            .unwrap();
        changes(backend, worktree).uncommitted
    };
    let uncommitted = changes(backend, worktree).uncommitted;

    let uncommitted = set_staged(&uncommitted, true);
    assert_staged(&uncommitted, |_| true);

    let uncommitted = set_staged(&uncommitted, false);
    assert_staged(&uncommitted, |_| false);

    let first = uncommitted.first().expect("a file is uncommitted").clone();
    let uncommitted = set_staged(std::slice::from_ref(&first), true);
    assert_staged(&uncommitted, |file| file.path == first.path);
}

pub(super) fn a_deleted_folder_goes_with_its_new_files(backend: &dyn GitBackend, worktree: &Path) {
    let folder = Path::new("folder");
    let [added, new] = ["added.txt", "in/new.txt"].map(|file| folder.join(file));
    for file in [&added, &new] {
        backend.create_file(worktree, file).unwrap();
    }
    backend
        .set_staged(worktree, Trusted, &[added], true)
        .unwrap();
    backend.delete_file(worktree, Trusted, folder).unwrap();
    let files = backend.files(worktree, Trusted).unwrap().files;
    assert!(files.iter().all(|path| !path.starts_with(folder)));
    let left = changes(backend, worktree).uncommitted;
    assert!(left.iter().all(|file| !file.path.starts_with(folder)));
}

pub(super) fn a_deleted_file_leaves_the_disk_and_is_staged(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let before = changes(backend, worktree);
    let modified = before
        .uncommitted
        .iter()
        .find(|file| file.status() == FileStatus::Modified && file.renamed_from.is_none());
    let path = modified.expect("a file is modified").path.clone();
    backend.delete_file(worktree, Trusted, &path).unwrap();
    assert_eq!(
        backend.read_file(worktree, &path).unwrap(),
        Version::Missing
    );
    let after = changes(backend, worktree);
    let file = after.file(&path).expect("the deletion is uncommitted");
    assert_eq!(
        (file.status(), file.staging()),
        (FileStatus::Deleted, Staging::Staged)
    );
}
