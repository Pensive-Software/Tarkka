//! Checks a rebase, from the pull that starts it to the last of its commits.

use std::path::{Path, PathBuf};

use crate::{
    ConflictSide, GitBackend, Merged, Rebasing, Reconcile, Trust, Version, fixtures::BranchCommit,
};
use Trust::Trusted;

use super::support::{Snapshot, changes};

/// Checks a rebase that stops twice, on a worktree with nothing uncommitted. Its branch has
/// `commits` that its upstream, the branch `onto`, lacks. The first and the last of them each stop
/// on a conflict in the file they list first, and the ones between don't.
///
/// Each stop lists every commit, how far the rebase got, and only the files that commit stopped on,
/// settled or not, as a merge does. It goes on once they're settled. Aborting at any stop brings
/// the branch back as it was.
pub fn a_rebase_that_stops_twice(
    backend: &dyn GitBackend,
    worktree: &Path,
    onto: &str,
    commits: &[BranchCommit],
) {
    let snapshot = || Snapshot::of(backend, worktree, Trusted);
    let rebasing = || changes(backend, worktree).rebasing().cloned();
    let go_on = || backend.continue_rebase(worktree, Trusted);
    let start = || {
        let pulled = backend.pull_with(worktree, Trusted, Reconcile::Rebase);
        assert_eq!(pulled.unwrap(), Merged::Conflicted);
        rebasing().expect("the rebase is left to finish")
    };
    let title = |commit: &BranchCommit| commit.message.lines().next().unwrap();
    let stopped_at = |rebasing: Rebasing, at: usize| {
        let titles: Vec<_> = rebasing
            .commits
            .iter()
            .map(|it| it.title.as_ref())
            .collect();
        assert_eq!(titles, commits.iter().map(title).collect::<Vec<_>>());
        assert_eq!(rebasing.onto, onto);
        assert_eq!(rebasing.step, at + 1);
        assert_eq!(rebasing.message, commits[at].message);
        assert_eq!(rebasing.stopped(), Some(&rebasing.commits[at]));
        let (path, theirs) = &commits[at].files[0];
        assert_eq!(rebasing.conflicted, [PathBuf::from(path)]);
        let left = changes(backend, worktree);
        assert_eq!(left.conflicted_count(), 1);
        assert_eq!(left.commits.len(), at, "the commits before it are made");
        let sides = backend.conflict_sides(worktree, Trusted, Path::new(path));
        (sides.unwrap(), Version::Text(theirs.clone()))
    };
    let settle = |at: usize| {
        let path = PathBuf::from(commits[at].files[0].0);
        let side = ConflictSide::Theirs;
        backend.take_side(worktree, Trusted, &path, side).unwrap();
        let settled = changes(backend, worktree);
        assert_eq!(settled.conflicted_count(), 0);
        assert_eq!(settled.rebasing().unwrap().conflicted, [path]);
    };
    let last = commits.len() - 1;

    let before = snapshot();
    let (sides, theirs) = stopped_at(start(), 0);
    assert_eq!(sides.theirs, theirs, "theirs is the branch's own commit");
    assert!(go_on().is_err(), "went on over a conflict");
    settle(0);
    backend.abort_rebase(worktree, Trusted).unwrap();
    assert_eq!(snapshot(), before, "aborting at the first stop");

    start();
    settle(0);
    assert_eq!(go_on().unwrap(), Merged::Conflicted);
    stopped_at(rebasing().unwrap(), last);
    backend.abort_rebase(worktree, Trusted).unwrap();
    assert_eq!(snapshot(), before, "aborting at the last stop");

    start();
    settle(0);
    assert_eq!(go_on().unwrap(), Merged::Conflicted);
    let path = Path::new(commits[last].files[0].0);
    let as_stopped = backend.read_file(worktree, path).unwrap();
    settle(last);
    backend.reopen_conflict(worktree, Trusted, path).unwrap();
    stopped_at(rebasing().unwrap(), last);
    backend.restart_conflict(worktree, Trusted, path).unwrap();
    let restarted = backend.read_file(worktree, path).unwrap();
    assert_eq!(line_count(&restarted), line_count(&as_stopped));
    settle(last);
    assert_eq!(go_on().unwrap(), Merged::Done);

    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None);
    assert!(after.uncommitted.is_empty());
    assert_eq!(after.upstream.unwrap().behind, 0);
    let made: Vec<_> = after.commits.iter().map(|it| it.title.as_ref()).collect();
    assert_eq!(made, commits.iter().rev().map(title).collect::<Vec<_>>());
}

/// Git names the sides in its markers differently once it writes them again.
fn line_count(version: &Version) -> usize {
    match version {
        Version::Text(text) => text.lines().count(),
        _ => panic!("the file is text"),
    }
}
