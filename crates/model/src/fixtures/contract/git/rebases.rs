//! Checks a rebase, from the pull that starts it to the last of its commits.

use std::{
    path::{Path, PathBuf},
    slice,
};

use crate::{
    ConflictSide, GitBackend, Joining, Merged, Rebasing, Reconcile, Trust, Version,
    fixtures::{BranchCommit, work_setup_commits},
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
        assert_eq!(
            settled.rebasing().unwrap().conflicted,
            slice::from_ref(&path)
        );
        let files = settled.uncommitted.iter();
        let (stopped_on, others): (Vec<_>, Vec<_>) = files.partition(|it| it.path == path);
        assert!(stopped_on.iter().all(|it| it.merged_in.is_none()));
        assert_eq!(others.len(), commits[at].files.len() - 1);
        for file in others {
            assert_eq!(file.merged_in, Some(Joining::Rebase), "{:?}", file.path);
        }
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
    let stopped = || changes(backend, worktree).stopped().unwrap();
    let first = stopped();
    settle(0);
    assert_eq!(stopped(), first);
    assert_eq!(go_on().unwrap(), Merged::Conflicted);
    assert!(stopped().goes_on_from(&first) && !first.goes_on_from(&stopped()));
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

    let reopened = backend.reopen_conflict(worktree, Trusted, path);
    assert!(reopened.is_err(), "it's committed");

    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None);
    assert!(after.uncommitted.is_empty());
    assert_eq!(after.upstream.unwrap().behind, 0);
    let made: Vec<_> = after.commits.iter().map(|it| it.title.as_ref()).collect();
    assert_eq!(made, commits.iter().rev().map(title).collect::<Vec<_>>());
}

/// Checks a rebase that Git refuses to go on with, since the next commit adds a file that's there
/// untracked. `diverge` leaves the worktree on a branch with the commits given, which its upstream
/// lacks, where the first of the sample's conflicts.
///
/// The rebase waits at the commit that was refused, counted once and with nothing conflicted, and
/// goes on once the file is out of the way.
pub fn a_rebase_refused_partway(
    backend: &dyn GitBackend,
    worktree: &Path,
    diverge: impl FnOnce(Vec<BranchCommit>),
) {
    let [first, _, last] = <[BranchCommit; 3]>::try_from(work_setup_commits()).unwrap();
    let in_the_way = PathBuf::from("notes.md");
    let conflicted = PathBuf::from(first.files[0].0);
    let adds = BranchCommit {
        message: "Add notes",
        files: vec![("notes.md", "Notes\n".to_owned())],
    };
    diverge(vec![first, adds, last]);
    let pulled = backend.pull_with(worktree, Trusted, Reconcile::Rebase);
    assert_eq!(pulled.unwrap(), Merged::Conflicted);
    let theirs = ConflictSide::Theirs;
    backend
        .take_side(worktree, Trusted, &conflicted, theirs)
        .unwrap();
    backend
        .write_file(worktree, &in_the_way, b"mine\n")
        .unwrap();

    for _ in 0..2 {
        assert!(backend.continue_rebase(worktree, Trusted).is_err());
        let refused = changes(backend, worktree);
        let rebasing = refused.rebasing().expect("the rebase is left to finish");
        assert_eq!((rebasing.step, rebasing.commits.len()), (2, 3));
        assert_eq!(rebasing.stopped().unwrap().title, "Add notes");
        assert_eq!(rebasing.conflicted, Vec::<PathBuf>::new());
    }
    backend
        .discard(worktree, Trusted, &[in_the_way], "Notes")
        .unwrap();
    let went_on = backend.continue_rebase(worktree, Trusted);
    assert_eq!(went_on.unwrap(), Merged::Conflicted);
    let stopped = changes(backend, worktree);
    let rebasing = stopped.rebasing().unwrap();
    assert_eq!((rebasing.step, rebasing.commits.len()), (3, 3));
}

/// Git names the sides in its markers differently once it writes them again.
fn line_count(version: &Version) -> usize {
    match version {
        Version::Text(text) => text.lines().count(),
        _ => panic!("the file is text"),
    }
}
