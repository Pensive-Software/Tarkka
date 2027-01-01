//! What the Git checks share: reading a worktree whole, and the asserts that several make.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::SharedString;

use crate::{
    ChangedFile, Changes, Commit, Earlier, FileChange, FileOrigin, FileStatus, FileVersions,
    GitBackend, Head, InProgress, Source, Staging, Tracking, Trust, Version, WorktreeFiles,
};
use Trust::Trusted;

/// What a refused write must leave as it was: the repository's worktrees and branches, and the
/// worktree's changes and files.
#[derive(Debug, PartialEq)]
pub(super) struct Snapshot {
    worktrees: Vec<(PathBuf, Head)>,
    branches: Vec<SharedString>,
    remote_branches: Vec<String>,
    pub(super) uncommitted: Vec<(PathBuf, FileStatus, Staging, Version)>,
    commits: Vec<SharedString>,
    in_progress: Option<InProgress>,
    stashes: Vec<SharedString>,
    files: WorktreeFiles,
}

impl Snapshot {
    pub(super) fn of(backend: &dyn GitBackend, worktree: &Path, trust: Trust) -> Self {
        let repository = backend.repository(worktree, trust).unwrap();
        let changes = backend
            .changes(worktree, trust, Earlier::up_to(0), None)
            .unwrap();
        let shas = |commits: Vec<Commit>| commits.into_iter().map(|it| it.sha).collect();
        Self {
            worktrees: (repository.worktrees.iter())
                .map(|it| (it.path.clone(), it.head.clone()))
                .collect(),
            branches: repository.branches.into_iter().map(|it| it.name).collect(),
            remote_branches: (repository.remote_branches.iter())
                .map(|it| it.full_name().to_string())
                .collect(),
            uncommitted: uncommitted_files(backend, worktree, &changes),
            commits: shas(changes.commits),
            in_progress: changes.in_progress,
            stashes: changes.stashes.into_iter().map(|it| it.sha).collect(),
            files: backend.files(worktree, trust).unwrap(),
        }
    }

    /// The same without the files a rebase stopped on, which Git can only name while it remembers
    /// their conflicts.
    pub(super) fn without_settled(mut self) -> Self {
        if let Some(InProgress::Rebase(rebasing)) = &mut self.in_progress {
            rebasing.conflicted.clear();
        }
        self
    }
}

pub(super) fn changes(backend: &dyn GitBackend, worktree: &Path) -> Changes {
    let changes = backend.changes(worktree, Trusted, Earlier::up_to(0), None);
    changes.unwrap()
}

/// Saves `text` at `path`, making the file when it isn't there.
pub(super) fn write(backend: &dyn GitBackend, worktree: &Path, path: &str, text: &str) {
    let path = Path::new(path);
    if backend.read_file(worktree, path).unwrap() == Version::Missing {
        backend.create_file(worktree, path).unwrap();
    }
    backend.write_file(worktree, path, text.as_bytes()).unwrap();
}

pub(super) fn stage(backend: &dyn GitBackend, worktree: &Path, paths: &[&str]) {
    let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
    backend.set_staged(worktree, Trusted, &paths, true).unwrap();
}

pub(super) fn read(backend: &dyn GitBackend, worktree: &Path, path: &str) -> Version {
    backend.read_file(worktree, Path::new(path)).unwrap()
}

/// The files the commit at `sha` changes.
pub(super) fn files_in(backend: &dyn GitBackend, worktree: &Path, sha: &str) -> Arc<[FileChange]> {
    let commit = backend.commit_changes(worktree, Trusted, sha);
    commit.unwrap().files
}

/// Each uncommitted file in `changes`, with its status, what of it is staged, and its text on disk.
pub(super) fn uncommitted_files(
    backend: &dyn GitBackend,
    worktree: &Path,
    changes: &Changes,
) -> Vec<(PathBuf, FileStatus, Staging, Version)> {
    let file = |file: &FileChange| {
        let text = backend.read_file(worktree, &file.path).unwrap();
        (file.path.clone(), file.status(), file.staging(), text)
    };
    changes.uncommitted.iter().map(file).collect()
}

/// How the branch checked out at `worktree` compares with its upstream, as the branch list says.
pub(super) fn branch_upstream(backend: &dyn GitBackend, worktree: &Path) -> Option<Tracking> {
    let repository = backend.repository(worktree, Trusted).unwrap();
    let mut worktrees = repository.worktrees.iter();
    let here = worktrees.find(|it| resolved(&it.path) == resolved(worktree));
    let name = here.and_then(|it| it.head.branch().cloned());
    let name = name.expect("the worktree is on a branch");
    let mut branches = repository.branches.into_iter();
    let branch = branches.find(|it| it.name == name);
    branch.expect("the branch is listed").upstream
}

pub(super) fn versions(
    backend: &dyn GitBackend,
    worktree: &Path,
    source: &Source,
    files: &[ChangedFile],
) -> Vec<FileVersions> {
    let read = backend.versions(worktree, Trusted, source, files).unwrap();
    assert_eq!(read.len(), files.len(), "one result for each file");
    read.into_iter().map(Result::unwrap).collect()
}

/// Both versions of each of `files`, read together and checked against their status.
pub(super) fn checked_versions(
    backend: &dyn GitBackend,
    worktree: &Path,
    source: Source,
    files: &[FileChange],
) -> Vec<FileVersions> {
    let changed: Vec<_> = files.iter().map(ChangedFile::from).collect();
    let read = versions(backend, worktree, &source, &changed);
    for (file, read) in files.iter().zip(&read) {
        check_versions(backend, worktree, &source, file, read);
    }
    read
}

/// Checks `versions` against the status of `file`: a new file has no old version, a deleted one
/// has no new version, and a renamed one's old version is at `renamed_from`, not its new path.
fn check_versions(
    backend: &dyn GitBackend,
    worktree: &Path,
    source: &Source,
    file: &FileChange,
    versions: &FileVersions,
) {
    let path = file.path.display();
    assert_eq!(
        versions.old_source.path,
        file.renamed_from.as_ref().unwrap_or(&file.path).clone()
    );
    assert_eq!(versions.new_source.path, file.path);
    let commit = |sha: &SharedString| FileOrigin::Commit(Some(sha.to_string()));
    match source {
        Source::Between { from, .. } => assert_eq!(versions.old_source.origin, commit(from)),
        _ => assert!(matches!(versions.old_source.origin, FileOrigin::Commit(_))),
    }
    let new_origin = source.commit().map_or(FileOrigin::Worktree, commit);
    assert_eq!(versions.new_source.origin, new_origin);
    match file.status() {
        FileStatus::Added | FileStatus::Untracked => {
            assert_eq!(versions.old, Version::Missing, "{path} is new");
        }
        FileStatus::Deleted => {
            assert_eq!(versions.new, Version::Missing, "{path} is deleted");
        }
        FileStatus::Renamed => {
            assert!(file.renamed_from.is_some(), "{path} has no old path");
            assert_ne!(
                versions.old,
                Version::Missing,
                "{path} has no old version at its old path"
            );
            let at_new_path = ChangedFile {
                path: file.path.clone(),
                renamed_from: None,
            };
            let at_new_path = self::versions(backend, worktree, source, &[at_new_path]);
            assert_eq!(
                at_new_path[0].old,
                Version::Missing,
                "{path} has an old version at its new path"
            );
        }
        FileStatus::Modified | FileStatus::Conflicted => {}
    }
}

/// Checks that `result` went ahead exactly when the changes' rule `allowed` it, and says whether
/// it did.
pub(super) fn as_ruled<T>(result: anyhow::Result<T>, allowed: bool, what: &str) -> bool {
    match result {
        Ok(_) => assert!(allowed, "{what} went ahead, though the changes refuse it"),
        Err(error) => assert!(
            !allowed,
            "{what} failed, though the changes allow it: {error}"
        ),
    }
    allowed
}

pub(super) fn assert_staged(files: &[FileChange], staged: impl Fn(&FileChange) -> bool) {
    for file in files {
        let expected = if staged(file) {
            Staging::Staged
        } else {
            Staging::Unstaged
        };
        assert_eq!(file.staging(), expected, "{}", file.path.display());
    }
}

pub(super) fn find<'a>(
    files: impl IntoIterator<Item = &'a FileChange>,
    statuses: &[FileStatus],
    what: &str,
) -> &'a FileChange {
    files
        .into_iter()
        .find(|file| statuses.contains(&file.status()))
        .unwrap_or_else(|| panic!("the worktree needs {what}"))
}

/// What to pass `set_staged` for all of each file.
pub(super) fn paths(files: &[FileChange], staged: bool) -> Vec<PathBuf> {
    files
        .iter()
        .flat_map(|file| {
            let from = file.renamed_from.iter().filter(|_| !staged);
            from.chain([&file.path])
        })
        .cloned()
        .collect()
}

/// `path` with its symlinks resolved, since Git reports a temporary folder on macOS by its real
/// path under `/private`. A fake's paths aren't on disk, so they stay as they are.
pub(super) fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
