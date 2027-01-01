//! Checks that files are written, created and listed as they are on disk.

use std::{path::Path, slice};

use crate::{FileStatus, GitBackend, Source, TomlFile, Trust, Version};
use Trust::Trusted;

use super::support::{changes, checked_versions, find};

pub(super) fn a_written_file_reads_back(backend: &dyn GitBackend, worktree: &Path) {
    let uncommitted = changes(backend, worktree).uncommitted;
    let modified = find(&uncommitted, &[FileStatus::Modified], "a modified file");
    let text = "written by the contract\n";
    backend
        .write_file(worktree, &modified.path, text.as_bytes())
        .unwrap();
    assert_eq!(
        backend.read_file(worktree, &modified.path).unwrap(),
        Version::Text(text.into())
    );
}

pub(super) fn uncommitted_versions_match_the_files(backend: &dyn GitBackend, worktree: &Path) {
    let uncommitted = changes(backend, worktree).uncommitted;
    find(
        &uncommitted,
        &[FileStatus::Added, FileStatus::Untracked],
        "a new file",
    );
    find(&uncommitted, &[FileStatus::Deleted], "a deleted file");
    let versions = checked_versions(backend, worktree, Source::Uncommitted, &uncommitted);
    for (file, versions) in uncommitted.iter().zip(versions) {
        let on_disk = backend.read_file(worktree, &file.path).unwrap();
        let path = file.path.display();
        assert_eq!(versions.new, on_disk, "{path}'s new version isn't on disk");
    }
}

pub(super) fn files_are_what_is_on_disk(backend: &dyn GitBackend, worktree: &Path) {
    let listed = backend.files(worktree, Trusted).unwrap();
    for file in changes(backend, worktree).uncommitted {
        let deleted = [file.index, file.worktree].contains(&Some(FileStatus::Deleted));
        assert_eq!(
            listed.files.contains(&file.path),
            !deleted,
            "{} listed: {:?}",
            file.path.display(),
            listed.files
        );
    }
    for ignored in listed.ignored_files.iter().chain(&listed.ignored_folders) {
        assert!(
            !listed.files.contains(ignored),
            "{} is ignored",
            ignored.display()
        );
    }
}

pub(super) fn a_linked_file_is_one_in_the_worktree(backend: &dyn GitBackend, worktree: &Path) {
    let file = Path::new("contract-linked/file.md");
    backend.create_file(worktree, file).unwrap();
    assert_eq!(backend.linked_file(worktree, file).unwrap(), file);
    let refused = ["../contract-outside.md", "contract-linked/.Git/config"];
    for there in refused {
        (backend.write_file(worktree, Path::new(there), b"there\n")).unwrap();
    }
    for refused in (refused.iter()).chain(&["contract-linked/missing.md", "contract-linked"]) {
        let found = backend.linked_file(worktree, Path::new(refused));
        assert!(found.is_err(), "{refused} is {found:?}");
    }
}

pub(super) fn a_linked_file_is_read_up_to_a_size(backend: &dyn GitBackend, worktree: &Path) {
    let file = Path::new("contract-linked.bin");
    backend.write_file(worktree, file, b"four").unwrap();
    assert_eq!(backend.read_linked(worktree, file, 4).unwrap(), b"four");
    assert!(backend.read_linked(worktree, file, 3).is_err());
}

/// A created file is listed, untracked and empty, along with the folder it made. Creating it again,
/// over a modified file, over a folder or inside a file fails and leaves them alone.
pub(super) fn a_created_file_is_untracked_and_empty(backend: &dyn GitBackend, worktree: &Path) {
    let path = Path::new("created/by/the/contract.txt");
    backend.create_file(worktree, path).unwrap();
    assert_eq!(
        backend.read_file(worktree, path).unwrap(),
        Version::Text("".into())
    );
    assert!(
        backend
            .files(worktree, Trusted)
            .unwrap()
            .files
            .contains(&path.to_path_buf())
    );
    let uncommitted = changes(backend, worktree).uncommitted;
    let created = uncommitted.iter().find(|file| file.path == path);
    let created = created.expect("the created file is uncommitted");
    assert_eq!(created.status(), FileStatus::Untracked);
    checked_versions(
        backend,
        worktree,
        Source::Uncommitted,
        slice::from_ref(created),
    );

    let modified = find(&uncommitted, &[FileStatus::Modified], "a modified file");
    let text = backend.read_file(worktree, &modified.path).unwrap();
    let inside_a_file = modified.path.join("inside.txt");
    for taken in [
        path,
        &modified.path,
        Path::new("created/by"),
        &inside_a_file,
    ] {
        let display = taken.display();
        assert!(
            backend.create_file(worktree, taken).is_err(),
            "created {display} again"
        );
    }
    assert_eq!(backend.read_file(worktree, &modified.path).unwrap(), text);
}

pub(super) fn a_folder_lists_what_is_directly_in_it(backend: &dyn GitBackend, worktree: &Path) {
    let folder = Path::new("contract-folder");
    let (file, inner) = (folder.join("file.txt"), folder.join("inner"));
    for path in [&file, &inner.join("deeper/file.txt")] {
        backend.create_file(worktree, path).unwrap();
    }
    let listed = backend.read_folder(worktree, folder).unwrap();
    assert_eq!(
        (listed.files, listed.folders),
        (vec![file.clone()], vec![inner])
    );
    for not_a_folder in [&file, &folder.join("missing")] {
        assert!(backend.read_folder(worktree, not_a_folder).is_err());
    }
}

/// Uses a folder of its own, since a worktree's root can already hold `.toml` files, such as the
/// tarkka sample's `Cargo.toml`.
pub(super) fn a_folder_lists_its_toml_files_as_last_written(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let folder = Path::new("contract-toml");
    let listed = |folder: &Path| backend.toml_files(worktree, folder).unwrap();
    assert_eq!(listed(folder), []);
    for text in ["b = 1\n", "a = 2\n"] {
        for file in ["listed.toml", "listed.txt"] {
            backend
                .write_file(worktree, &folder.join(file), text.as_bytes())
                .unwrap();
        }
        assert_eq!(listed(folder), [TomlFile::new("listed", text)]);
    }
}
