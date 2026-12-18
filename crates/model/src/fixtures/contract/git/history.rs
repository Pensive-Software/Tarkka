//! Checks the commits the changes list: the branch's own, and the base's before them.

use std::path::Path;

use crate::{Changes, Earlier, FileStatus, GitBackend, Source, Trust};
use Trust::Trusted;

use super::support::{checked_versions, find};

pub(super) fn commit_versions_match_the_changes(backend: &dyn GitBackend, worktree: &Path) {
    let commits = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .commits;
    let files = || commits.iter().flat_map(|commit| commit.files.iter());
    find(
        files(),
        &[FileStatus::Renamed],
        "a commit that renames a file",
    );
    find(
        files(),
        &[FileStatus::Deleted],
        "a commit that deletes a file",
    );
    for commit in &commits {
        for file in commit.files.iter() {
            checked_versions(backend, worktree, Source::Commit(commit.sha.clone()), file);
        }
    }
}

/// Asking for fewer of the base's commits gives the newest of them, none of them the branch's own.
pub(super) fn earlier_commits_stop_at_the_count(backend: &dyn GitBackend, worktree: &Path) {
    let shas = |count| -> Vec<_> {
        let changes = backend
            .changes(worktree, Trusted, Earlier::up_to(count), None)
            .unwrap();
        for commit in &changes.earlier {
            let own = changes.commits.iter().any(|own| own.sha == commit.sha);
            assert!(!own, "{} is the branch's own", commit.sha);
        }
        changes
            .earlier
            .into_iter()
            .map(|commit| commit.sha)
            .collect()
    };
    let all = shas(usize::MAX);
    assert_eq!(shas(2), all[..all.len().min(2)]);
    assert!(shas(0).is_empty());
}

/// Leaving merges out of the base's commits lists the others as they were.
pub(super) fn earlier_commits_leave_out_merges_when_asked(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let listed = |merges| -> Vec<_> {
        let earlier = Earlier {
            count: usize::MAX,
            merges,
        };
        let changes = backend.changes(worktree, Trusted, earlier, None).unwrap();
        let commits = changes.earlier.into_iter();
        commits.map(|commit| (commit.sha, commit.merge)).collect()
    };
    let mut kept = listed(true);
    kept.retain(|(_, merge)| !merge);
    assert_eq!(listed(false), kept);
}

/// Naming a base branch that doesn't exist reads the changes as naming none does, and says so.
pub(super) fn a_base_the_repository_lacks_is_reported_and_guessed(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let guessed = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    assert_eq!(guessed.unknown_base, None);
    let named = backend
        .changes(worktree, Trusted, Earlier::up_to(0), Some("no-such-branch"))
        .unwrap();
    assert_eq!(named.unknown_base.as_deref(), Some("no-such-branch"));
    let branch = |changes: &Changes| changes.base.as_ref().map(|base| base.branch.clone());
    assert_eq!(branch(&named), branch(&guessed));
    let shas = |changes: &Changes| -> Vec<_> {
        changes
            .commits
            .iter()
            .map(|commit| commit.sha.clone())
            .collect()
    };
    assert_eq!(shas(&named), shas(&guessed));
}
