//! Checks settling conflicts that no merge or rebase left, on a worktree in
//! [`State::StashPopConflicts`](crate::fixtures::states::State::StashPopConflicts).

use std::path::{Path, PathBuf};

use crate::{GitBackend, InProgress, LeftBy, Settling, Staging, Trust::Trusted, Version};

use super::support::{Snapshot, changes};

/// A stash's conflicts stay in progress once they're settled, when each can still be reopened or
/// started over, or its file unstaged. Ending them leaves the files, what's staged and the stash.
pub fn a_stashs_conflicts_are_settled_and_ended(backend: &dyn GitBackend, worktree: &Path) {
    let path = Path::new("f.txt");
    let snapshot = || Snapshot::of(backend, worktree, Trusted);
    let settled = || {
        let changes = changes(backend, worktree);
        (changes.conflicted_count() == 0).then(|| settling(backend, worktree))
    };
    let popped = settling(backend, worktree);
    assert_eq!(popped.left_by, LeftBy::Stash);
    assert_eq!(popped.conflicted, [path]);
    let conflicted = snapshot();
    assert!(
        backend.end_settling(worktree, Trusted).is_err(),
        "ended with a conflict left"
    );
    assert_eq!(snapshot(), conflicted);

    settle(backend, worktree, path);
    assert_eq!(settled().as_ref(), Some(&popped));
    let stage = |staged| {
        let paths = [path.to_path_buf()];
        backend.set_staged(worktree, Trusted, &paths, staged)
    };
    stage(false).unwrap();
    assert_eq!(settled().as_ref(), Some(&popped), "unstaging reopened it");
    stage(true).unwrap();
    backend.reopen_conflict(worktree, Trusted, path).unwrap();
    assert_eq!(settled(), None, "it wasn't reopened");
    settle(backend, worktree, path);
    backend.restart_conflict(worktree, Trusted, path).unwrap();
    assert_eq!(settled(), None, "it wasn't started over");

    settle(backend, worktree, path);
    let before = snapshot();
    let stashes = changes(backend, worktree).stashes;
    backend.end_settling(worktree, Trusted).unwrap();
    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None);
    assert_eq!(after.stashes, stashes, "ending them dropped the stash");
    assert_eq!(snapshot().uncommitted, before.uncommitted);
    assert!(backend.reopen_conflict(worktree, Trusted, path).is_err());
}

/// Committing ends them too.
pub fn committing_ends_a_stashs_conflicts(backend: &dyn GitBackend, worktree: &Path) {
    let path = Path::new("f.txt");
    settle(backend, worktree, path);
    let file = changes(backend, worktree).uncommitted.remove(0);
    assert_eq!((file.path, file.merged_in), (PathBuf::from(path), None));
    backend.commit(worktree, Trusted, "Settled").unwrap();
    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None);
    assert!(after.uncommitted.is_empty());
    assert!(backend.reopen_conflict(worktree, Trusted, path).is_err());
}

fn settling(backend: &dyn GitBackend, worktree: &Path) -> Settling {
    match changes(backend, worktree).in_progress {
        Some(InProgress::Settling(settling)) => settling,
        other => panic!("{other:?} is in progress"),
    }
}

fn settle(backend: &dyn GitBackend, worktree: &Path, path: &Path) {
    backend.write_file(worktree, path, b"both\n").unwrap();
    let paths = [path.to_path_buf()];
    backend.set_staged(worktree, Trusted, &paths, true).unwrap();
    let file = changes(backend, worktree).uncommitted.remove(0);
    assert_eq!(file.staging(), Staging::Staged);
    let on_disk = backend.read_file(worktree, path).unwrap();
    assert_eq!(on_disk, Version::Text("both\n".into()));
}
