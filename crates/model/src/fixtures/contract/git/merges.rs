//! Checks merging, and amending a merge commit.

use std::path::Path;

use crate::{GitBackend, Merged, Trust};
use Trust::Trusted;

use super::support::{as_ruled, changes};

/// Checks `backend` on a worktree whose branch's newest commit is a merge, with nothing left to
/// finish. The changes say it's one and that it can't be undone, and undoing it is refused and
/// leaves it, since its changes would commit again as an ordinary commit. Amending it keeps it
/// a merge.
pub fn merge_commit(backend: &dyn GitBackend, worktree: &Path) {
    let read = || changes(backend, worktree);
    let before = read();
    assert!(before.commits[0].merge, "the newest commit isn't a merge");
    assert!(before.can_rewrite() && !before.can_undo_commit());
    assert!(
        backend.undo_commit(worktree, Trusted).is_err(),
        "undid a merge"
    );
    assert_eq!(read().commits[0].sha, before.commits[0].sha);

    backend.amend(worktree, Trusted, "Merged, amended").unwrap();
    let amended = read();
    assert_eq!(amended.commits[0].title, "Merged, amended");
    assert!(amended.commits[0].merge, "amending left an ordinary commit");
    assert_eq!(amended.commits.len(), before.commits.len());
    assert!(backend.undo_commit(worktree, Trusted).is_err());
}

/// A merge goes ahead when the changes allow one. Aborting a merge left to finish leaves no
/// conflict.
/// Merging the branch the worktree is on brings nothing in, so it's done with no merge left, and
/// aborting then fails.
pub(super) fn a_merge_left_to_finish_is_aborted_and_a_merge_of_nothing_new_is_done(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let read = || changes(backend, worktree);
    let repository = backend.repository(worktree, Trusted).unwrap();
    let own = repository.worktrees[0].head.branch().cloned();
    let own = own.expect("the worktree is on a branch");
    let allowed = read().can_merge();
    as_ruled(backend.merge(worktree, Trusted, &own), allowed, "merging");
    if read().merging().is_some() {
        backend.abort_merge(worktree, Trusted).unwrap();
        let aborted = read();
        assert_eq!(aborted.merging(), None);
        assert_eq!(aborted.conflicted_count(), 0);
    }
    assert!(read().can_merge(), "a merge is refused after the abort");
    assert_eq!(
        backend.merge(worktree, Trusted, &own).unwrap(),
        Merged::Done
    );
    assert_eq!(read().merging(), None);
    assert!(
        backend.abort_merge(worktree, Trusted).is_err(),
        "aborted a merge that wasn't there"
    );
}
