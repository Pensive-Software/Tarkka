//! Checks the commits the changes list: the branch's own, and the base's before them.

use std::path::Path;

use crate::{Changes, Commit, Earlier, FileChange, FileStatus, GitBackend, Source, Trust};
use Trust::Trusted;

use super::support::{as_ruled, changes, checked_versions, find};

pub(super) fn commit_versions_match_the_changes(backend: &dyn GitBackend, worktree: &Path) {
    let commits = changes(backend, worktree).commits;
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
        let source = Source::Commit(commit.sha.clone());
        checked_versions(backend, worktree, source, &commit.files);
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

pub(super) fn a_base_the_repository_lacks_is_reported_and_guessed(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let guessed = changes(backend, worktree);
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

/// An amend leaves the commit it replaced on no branch, so the changes no longer list it.
pub(super) fn a_commit_is_read_by_itself_listed_or_not(backend: &dyn GitBackend, worktree: &Path) {
    let summaries = |files: &[FileChange]| -> Vec<_> {
        let file = |it: &FileChange| {
            let from = it.renamed_from.clone();
            (it.path.clone(), from, it.index, it.added, it.removed)
        };
        files.iter().map(file).collect()
    };
    let check = |commit: &Commit| {
        let read = backend.commit_changes(worktree, Trusted, &commit.sha);
        let read = read.unwrap();
        assert_eq!(read.title, commit.title);
        let (read_files, listed) = (summaries(&read.files), summaries(&commit.files));
        assert_eq!(read_files, listed, "{}", commit.title);
    };
    let earlier = Earlier::up_to(usize::MAX);
    let listed = backend.changes(worktree, Trusted, earlier, None).unwrap();
    for commit in listed.commits.iter().chain(&listed.earlier) {
        check(commit);
    }
    for missing in ["0123456789".repeat(4).as_str(), "--all"] {
        let read = backend.commit_changes(worktree, Trusted, missing);
        assert!(read.is_err(), "it read a commit for {missing}");
    }

    let parents = |commit: &Commit| -> Vec<_> {
        let source = Source::Commit(commit.sha.clone());
        let read = checked_versions(backend, worktree, source, &commit.files);
        read.into_iter().map(|it| it.old_source.origin).collect()
    };
    let before = listed.commits.first().map(parents);
    let amended = backend.amend(worktree, Trusted, "Amended by the contract");
    if !as_ruled(amended, listed.can_rewrite(), "amending") {
        return;
    }
    let replaced = &listed.commits[0];
    let now = changes(backend, worktree);
    assert!(now.commit(&replaced.sha).is_none(), "it's still listed");
    check(replaced);

    let path = Path::new("committed-after-the-amend.txt");
    backend.create_file(worktree, path).unwrap();
    backend
        .set_staged(worktree, Trusted, &[path.into()], true)
        .unwrap();
    backend.commit(worktree, Trusted, "One more").unwrap();
    assert_eq!(Some(parents(replaced)), before);
}
