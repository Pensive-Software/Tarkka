//! Checks that branches are made, switched, pushed and cloned.

use std::path::Path;

use crate::{Checkout, GitBackend, Prompts, Tracking, Trust};
use Trust::Trusted;

use super::support::{as_ruled, branch_upstream, changes, resolved};

/// A taken name and a branch checked out in another worktree are refused, and so is any change of
/// branch the changes don't allow.
pub(super) fn a_new_branch_is_checked_out_and_switched_back_from(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let branch = || {
        let repository = backend.repository(worktree, Trusted).unwrap();
        repository.worktrees[0].head.branch().cloned()
    };
    let first = branch().expect("the worktree is on a branch");
    let allowed = changes(backend, worktree);
    let new = Checkout::New("contract/new".into());
    let created = backend.check_out(worktree, Trusted, &new);
    if !as_ruled(created, allowed.can_start_branch(), "making a branch") {
        return;
    }
    assert_eq!(branch().as_deref(), Some("contract/new"));
    assert!(
        backend.check_out(worktree, Trusted, &new).is_err(),
        "created a branch whose name is taken"
    );
    let repository = backend.repository(worktree, Trusted).unwrap();
    let linked = repository.worktrees[1].head.branch().cloned();
    let linked = linked.expect("the linked worktree is on a branch");
    assert!(
        backend
            .check_out(worktree, Trusted, &Checkout::Existing(linked.clone()))
            .is_err(),
        "checked out {linked}, which another worktree has"
    );
    backend
        .check_out(worktree, Trusted, &Checkout::Existing(first.clone()))
        .unwrap();
    assert_eq!(branch(), Some(first));
    let branches = backend.repository(worktree, Trusted).unwrap().branches;
    assert!(branches.iter().any(|branch| branch.name == "contract/new"));
}

/// A pull after the push leaves nothing behind, when the changes allow a merge. A fetch right after
/// another moves no remote branch.
pub(super) fn the_upstream_has_every_commit_after_a_push(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    backend.fetch(worktree, Trusted, Prompts::Never).unwrap();
    let moved = backend.fetch(worktree, Trusted, Prompts::Never).unwrap();
    assert!(!moved, "a second fetch moved a remote branch");
    let before = changes(backend, worktree);
    let lacked = before.upstream.is_none() || before.ahead_of_upstream() > 0;
    assert_eq!(backend.push(worktree, Trusted).unwrap(), lacked);
    assert!(
        !backend.push(worktree, Trusted).unwrap(),
        "pushed it all twice"
    );
    let pushed = changes(backend, worktree);
    assert!(pushed.upstream.is_some(), "the push set up no upstream");
    assert_eq!(pushed.ahead_of_upstream(), 0, "commits left unpushed");
    assert_eq!(
        branch_upstream(backend, worktree),
        Some(Tracking::Counts {
            ahead: 0,
            behind: pushed.upstream.as_ref().map_or(0, |it| it.behind),
        }),
        "the branch list and the changes disagree about the upstream"
    );
    let pulled = backend.pull(worktree, Trusted);
    if !as_ruled(pulled, pushed.can_merge(), "pulling") {
        return;
    }
    let upstream = changes(backend, worktree).upstream.unwrap();
    assert_eq!(upstream.behind, 0, "the pull left commits behind");
    assert!(
        !backend.pull(worktree, Trusted).unwrap(),
        "pulled it all twice"
    );
}

/// A clone of the repository is on its branch, tracking it on origin, and a new repository opens
/// with no branches and nothing in it. Each is made in a folder that doesn't exist yet, beside the
/// repository, and neither takes a folder that has files in it.
pub(super) fn a_clone_and_a_new_repository_open_where_they_were_made(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let beside = worktree.parent().expect("the worktree is in a folder");
    let branch = |path: &Path| {
        let repository = backend.repository(path, Trusted).unwrap();
        assert_eq!(resolved(&repository.root), resolved(path));
        repository.worktrees[0].head.branch().cloned()
    };

    let clone = beside.join("contract-clones").join("clone");
    let url = worktree.to_str().expect("the worktree's path is UTF-8");
    backend.clone_repository(url, &clone).unwrap();
    assert_eq!(branch(&clone), branch(worktree));
    let level = Tracking::Counts {
        ahead: 0,
        behind: 0,
    };
    let tracking = branch_upstream(backend, &clone);
    assert_eq!(
        tracking,
        Some(level),
        "the clone's branch isn't level with origin's"
    );
    assert!(
        backend.clone_repository(url, &clone).is_err(),
        "cloned into a folder that has files in it"
    );

    let new = beside.join("contract-new").join("repository");
    backend.init(&new).unwrap();
    assert!(branch(&new).is_some(), "the new repository is on no branch");
    let repository = backend.repository(&new, Trusted).unwrap();
    assert!(repository.branches.is_empty(), "a branch with no commits");
    let changes = changes(backend, &new);
    assert!(changes.commits.is_empty() && changes.uncommitted.is_empty());
    assert!(
        backend.init(worktree).is_err(),
        "made a repository in a folder that has files in it"
    );
}
