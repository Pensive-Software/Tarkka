//! What the Git checks share: reading a worktree whole, and the asserts that several make.

use std::path::{Path, PathBuf};

use gpui::SharedString;

use crate::{
    Changes, Commit, Earlier, FileChange, FileKey, FileOrigin, FileStatus, FileVersions,
    GitBackend, InProgress, Source, Staging, Tracking, Trust, Version, WorktreeFiles,
};
use Trust::Trusted;

/// What a refused write must leave as it was: the repository's worktrees and branches, and the
/// worktree's changes and files.
#[derive(Debug, PartialEq)]
pub(super) struct Snapshot {
    worktrees: Vec<(PathBuf, Option<SharedString>)>,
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
                .map(|it| (it.path.clone(), it.branch.clone()))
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
}

/// The changes at `worktree`, read trusted, without any of the base's commits.
pub(super) fn changes(backend: &dyn GitBackend, worktree: &Path) -> Changes {
    let changes = backend.changes(worktree, Trusted, Earlier::up_to(0), None);
    changes.unwrap()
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
    let name = here.and_then(|it| it.branch.clone());
    let name = name.expect("the worktree is on a branch");
    let mut branches = repository.branches.into_iter();
    let branch = branches.find(|it| it.name == name);
    branch.expect("the branch is listed").upstream
}

/// Both versions of `file`, checked against its status: a new file has no old version, a deleted
/// one has no new version, and a renamed one's old version is at `renamed_from`, not its new path.
pub(super) fn checked_versions(
    backend: &dyn GitBackend,
    worktree: &Path,
    source: Source,
    file: &FileChange,
) -> FileVersions {
    let key = FileKey {
        source,
        path: file.path.clone(),
    };
    let versions = backend
        .versions(worktree, Trusted, &key, file.renamed_from.as_deref())
        .unwrap();
    let path = file.path.display();
    assert_eq!(
        versions.old_source.path,
        file.renamed_from.as_ref().unwrap_or(&file.path).clone()
    );
    assert_eq!(versions.new_source.path, file.path);
    assert!(matches!(versions.old_source.origin, FileOrigin::Commit(_)));
    match &key.source {
        Source::Uncommitted => assert_eq!(versions.new_source.origin, FileOrigin::Worktree),
        Source::Commit(sha) => assert_eq!(
            versions.new_source.origin,
            FileOrigin::Commit(Some(sha.to_string()))
        ),
    }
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
            let at_new_path = backend.versions(worktree, Trusted, &key, None).unwrap();
            assert_eq!(
                at_new_path.old,
                Version::Missing,
                "{path} has an old version at its new path"
            );
        }
        FileStatus::Modified | FileStatus::Conflicted => {}
    }
    versions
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

/// Each file is all staged when `staged` says so, and else all unstaged.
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
