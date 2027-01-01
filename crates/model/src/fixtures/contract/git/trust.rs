//! Checks the trust key, and that a restricted repository is only read.

use std::path::Path;

use crate::{Checkout, GitBackend, Loss, Prompts, Restore, Reverted, Trust};
use Trust::{Restricted, Trusted};

use super::support::Snapshot;

pub(super) fn a_trust_key_is_made_once_and_kept(backend: &dyn GitBackend, worktree: &Path) {
    let linked = backend.repository(worktree, Trusted).unwrap().worktrees[1]
        .path
        .clone();
    let key = backend
        .make_trust_key(linked.as_path(), Restricted)
        .unwrap();
    assert_eq!(backend.make_trust_key(worktree, Restricted).unwrap(), key);
    for path in [worktree, &linked] {
        let kept = backend.repository(path, Trusted).unwrap().trust_key;
        assert_eq!(kept.as_ref(), Some(&key), "from {}", path.display());
        assert_eq!(backend.trust_key(path), kept, "from {}", path.display());
    }
}

pub(super) fn a_restricted_repository_is_only_read(backend: &dyn GitBackend, worktree: &Path) {
    let read = |trust| Snapshot::of(backend, worktree, trust);
    let before = read(Trusted);
    assert_eq!(read(Restricted), before);

    let all: Vec<_> = before.uncommitted.iter().map(|it| it.0.clone()).collect();
    let root = backend.repository(worktree, Trusted).unwrap().root;
    let branch = Checkout::New("restricted".into());
    let reverted = Reverted {
        sha: "HEAD".into(),
        message: "".into(),
        before: "HEAD".into(),
        after: "HEAD".into(),
        conflicted: false,
    };
    let refused = [
        (
            "staging",
            backend.set_staged(worktree, Restricted, &all, true),
        ),
        (
            "unstaging",
            backend.set_staged(worktree, Restricted, &all, false),
        ),
        (
            "deleting a file",
            backend.delete_file(worktree, Restricted, &all[0]),
        ),
        (
            "reopening a conflict",
            backend.reopen_conflict(worktree, Restricted, &all[0]),
        ),
        (
            "restarting a conflict",
            backend.restart_conflict(worktree, Restricted, &all[0]),
        ),
        (
            "committing",
            backend.commit(worktree, Restricted, "Restricted"),
        ),
        (
            "amending",
            backend.amend(worktree, Restricted, "Restricted").map(drop),
        ),
        (
            "undoing an amend",
            backend.undo_amend(worktree, Restricted, "HEAD"),
        ),
        (
            "undoing a commit",
            backend.undo_commit(worktree, Restricted),
        ),
        (
            "reverting",
            backend.revert(worktree, Restricted, "HEAD").map(drop),
        ),
        (
            "undoing a revert",
            backend.undo_revert(worktree, Restricted, &reverted),
        ),
        (
            "fetching",
            backend
                .fetch(worktree, Restricted, Prompts::Allowed)
                .map(drop),
        ),
        ("pulling", backend.pull(worktree, Restricted)),
        ("pushing", backend.push(worktree, Restricted)),
        (
            "switching branch",
            backend.check_out(worktree, Restricted, &branch),
        ),
        (
            "merging",
            backend.merge(worktree, Restricted, "restricted").map(drop),
        ),
        (
            "aborting a merge",
            backend.abort_merge(worktree, Restricted),
        ),
        (
            "committing a cherry-pick",
            backend
                .continue_cherry_pick(worktree, Restricted, "side")
                .map(drop),
        ),
        (
            "adding a worktree",
            backend
                .add_worktree(worktree, Restricted, &root.join("restricted"), &branch)
                .map(drop),
        ),
        (
            "removing a worktree",
            backend.remove_worktree(worktree, Restricted, &root.join("restricted"), Loss::Accept),
        ),
        (
            "deleting a branch",
            backend.delete_branch(worktree, Restricted, "restricted", None, Loss::Accept),
        ),
        (
            "stashing",
            backend.stash(worktree, Restricted, "Restricted"),
        ),
        (
            "restoring a stash",
            backend
                .restore_stash(worktree, Restricted, "HEAD", Restore::Apply)
                .map(drop),
        ),
        (
            "dropping a stash",
            backend.drop_stash(worktree, Restricted, "HEAD"),
        ),
        (
            "discarding",
            backend
                .discard(worktree, Restricted, &all, "Restricted")
                .map(drop),
        ),
    ];
    for (call, result) in refused {
        assert!(
            result.is_err(),
            "{call} went ahead in a restricted repository"
        );
    }
    assert_eq!(read(Trusted), before);
}
