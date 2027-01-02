//! Checks downloading a pull request and reading what it changes.

use std::path::{Path, PathBuf};

use crate::{Blamed, FileStatus, GitBackend, PullRequestCommits, Source, Trust};
use Trust::{Restricted, Trusted};

use super::support::{Snapshot, checked_versions};

/// Checks a pull request that the repository's remote has and the repository lacks. It adds the
/// file "added", edits "edited", moves "moved from" to "moved to" and deletes "removed".
///
/// Downloading it is refused in a restricted repository, and when no remote is the one it's on.
/// It leaves the repository and the worktree as they were. After that a restricted repository
/// reads the same files, and which commit the lines it adds are from.
///
/// Its files can then be put in a folder of their own in `apart`, which is refused in a restricted
/// repository and leaves the repository as it was too. Another is used while one is held, and the
/// first again after.
pub fn a_pull_request_is_downloaded_and_read(
    backend: &dyn GitBackend,
    worktree: &Path,
    commits: &PullRequestCommits,
    apart: &Path,
) {
    let before = Snapshot::of(backend, worktree, Trusted);
    let changes = |trust, commits| backend.pull_request_changes(worktree, trust, commits);
    assert!(changes(Restricted, commits).is_err(), "it was downloaded");
    let elsewhere = PullRequestCommits {
        remote: "example.com/no/such/remote".into(),
        ..commits.clone()
    };
    assert!(changes(Trusted, &elsewhere).is_err(), "no remote has it");

    changes(Trusted, commits).unwrap();
    assert_eq!(Snapshot::of(backend, worktree, Trusted), before);
    let read = changes(Restricted, commits).unwrap();
    let mut listed: Vec<_> = (read.files.iter())
        .map(|file| (file.path.clone(), file.status()))
        .collect();
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = [
        ("added", FileStatus::Added),
        ("edited", FileStatus::Modified),
        ("moved to", FileStatus::Renamed),
        ("removed", FileStatus::Deleted),
    ];
    assert_eq!(
        listed,
        expected.map(|(path, status)| (PathBuf::from(path), status))
    );
    assert!(matches!(&read.source, Source::Between { to, .. } if *to == commits.head));
    checked_versions(backend, worktree, read.source, &read.files);
    let added = Blamed {
        commit: commits.head.clone(),
        path: "added".into(),
        since: Some(commits.base.clone()),
    };
    let blame = backend.blame(worktree, Restricted, &added).unwrap();
    let from = &blame.line(0).unwrap().sha;
    backend.commit_changes(worktree, Restricted, from).unwrap();

    let check_out = |trust, sha: &str| backend.check_out_apart(worktree, trust, sha, apart);
    assert!(
        check_out(Restricted, &commits.head).is_err(),
        "it was written"
    );
    assert!(
        check_out(Trusted, &"0".repeat(40)).is_err(),
        "no such commit"
    );
    let first = check_out(Trusted, &commits.head).unwrap();
    let second = check_out(Trusted, &commits.base).unwrap();
    assert!(first.folder.starts_with(apart) && second.folder.starts_with(apart));
    assert_ne!(first.folder, second.folder);
    let folder = first.folder.clone();
    drop(first);
    let again = check_out(Trusted, &commits.base).unwrap();
    assert_eq!(again.folder, folder);
    assert_eq!(Snapshot::of(backend, worktree, Trusted), before);
}
