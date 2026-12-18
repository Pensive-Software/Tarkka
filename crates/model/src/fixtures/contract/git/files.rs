//! Checks that files are written, created and listed as they are on disk.

use std::path::Path;

use crate::{Earlier, FileStatus, GitBackend, Source, TomlFile, Trust, Version};
use Trust::Trusted;

use super::support::{checked_versions, find};

pub(super) fn a_written_file_reads_back(backend: &dyn GitBackend, worktree: &Path) {
    let uncommitted = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted;
    let modified = find(&uncommitted, &[FileStatus::Modified], "a modified file");
    let text = "written by the contract\n";
    backend.write_file(worktree, &modified.path, text).unwrap();
    assert_eq!(
        backend.read_file(worktree, &modified.path).unwrap(),
        Version::Text(text.into())
    );
}

/// An uncommitted file's new version is the file as it is on disk.
pub(super) fn uncommitted_versions_match_the_files(backend: &dyn GitBackend, worktree: &Path) {
    let uncommitted = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted;
    find(
        &uncommitted,
        &[FileStatus::Added, FileStatus::Untracked],
        "a new file",
    );
    find(&uncommitted, &[FileStatus::Deleted], "a deleted file");
    for file in &uncommitted {
        let versions = checked_versions(backend, worktree, Source::Uncommitted, file);
        let on_disk = backend.read_file(worktree, &file.path).unwrap();
        let path = file.path.display();
        assert_eq!(versions.new, on_disk, "{path}'s new version isn't on disk");
    }
}

/// Every uncommitted file on disk is listed, and a deleted one isn't.
pub(super) fn files_are_what_is_on_disk(backend: &dyn GitBackend, worktree: &Path) {
    let listed = backend.files(worktree, Trusted).unwrap();
    for file in backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted
    {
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
    let uncommitted = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted;
    let created = uncommitted.iter().find(|file| file.path == path);
    let created = created.expect("the created file is uncommitted");
    assert_eq!(created.status(), FileStatus::Untracked);
    checked_versions(backend, worktree, Source::Uncommitted, created);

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
                .write_file(worktree, &folder.join(file), text)
                .unwrap();
        }
        assert_eq!(listed(folder), [TomlFile::new("listed", text)]);
    }
}
