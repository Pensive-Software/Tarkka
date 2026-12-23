//! Checks that worktrees are listed, added and removed, and that each reads the project id.

use std::path::Path;

use crate::{Checkout, GitBackend, Head, Loss, Tracking, Trust, Worktree};
use Trust::Trusted;

use super::support::{branch_upstream, resolved};

pub(super) fn lists_the_main_worktree_first(backend: &dyn GitBackend, worktree: &Path) {
    let repository = backend.repository(worktree, Trusted).unwrap();
    assert!(
        repository.worktrees.len() > 1,
        "the repository needs a linked worktree"
    );
    let first = &repository.worktrees[0].path;
    assert_eq!(resolved(first), resolved(worktree));
    assert_eq!(repository.root, *first);
    for listed in &repository.worktrees {
        let root = backend.repository(&listed.path, Trusted).unwrap().root;
        assert_eq!(root, repository.root, "from {}", listed.path.display());
    }
}

pub(super) fn every_worktree_reads_the_project_id(backend: &dyn GitBackend, worktree: &Path) {
    let repository = backend.repository(worktree, Trusted).unwrap();
    assert!(!repository.identity.first_commits.is_empty());
    let linked = &repository.worktrees[1].path;
    backend.set_project_id(linked, Trusted, "7f3a9c2e").unwrap();
    for path in [worktree, linked] {
        let id = backend.repository(path, Trusted).unwrap().identity.id;
        assert_eq!(id.as_deref(), Some("7f3a9c2e"), "from {}", path.display());
    }
}

/// A worktree is added for a new branch, for one tracking a remote branch, and for one that isn't
/// checked out, and is listed with its branch at the path the call returns. A branch checked out
/// in another worktree is refused, and so is a folder that's already a worktree, without leaving
/// the new branch behind.
pub(super) fn a_worktree_is_added_with_its_branch(backend: &dyn GitBackend, worktree: &Path) {
    let repository = || backend.repository(worktree, Trusted).unwrap();
    let folder = |branch: &str| repository().worktree_folder(branch, None);
    let add = |checkout: &Checkout| {
        let folder = folder(checkout.branch());
        let added = backend.add_worktree(worktree, Trusted, &folder, checkout)?;
        assert_eq!(resolved(&added), resolved(&folder));
        let listed = repository()
            .checked_out(checkout.branch())
            .map(Path::to_path_buf);
        assert_eq!(
            listed,
            Some(added.clone()),
            "{} isn't listed where it was added",
            checkout.branch()
        );
        anyhow::Ok(added)
    };

    add(&Checkout::New("contract/worktree".into())).unwrap();
    assert!(
        add(&Checkout::Existing("contract/worktree".into())).is_err(),
        "checked out contract/worktree in a second worktree"
    );
    let taken = Checkout::New("contract/taken".into());
    let into_taken = backend.add_worktree(worktree, Trusted, &folder("contract/worktree"), &taken);
    assert!(into_taken.is_err(), "added a worktree where there's one");
    let branches = repository().branches;
    assert!(
        branches
            .iter()
            .all(|branch| branch.name != "contract/taken"),
        "a refused worktree left its new branch behind"
    );

    let remote = repository().remote_branches.first().cloned();
    let remote = remote.expect("the repository needs a remote branch");
    let from_remote = Checkout::Track {
        branch: "contract/from-remote".into(),
        upstream: remote.full_name().clone(),
    };
    let tracking = add(&from_remote).unwrap();
    assert_eq!(
        branch_upstream(backend, &tracking),
        Some(Tracking::Counts {
            ahead: 0,
            behind: 0
        }),
        "a branch made to track a remote branch doesn't"
    );

    let repository = repository();
    let mut free = repository.branches.iter();
    let free = free.find(|branch| repository.checked_out(&branch.name).is_none());
    let free = free.expect("the repository needs a branch no worktree has checked out");
    add(&Checkout::Existing(free.name.clone())).unwrap();
}

/// A worktree added here on a new branch lacks the commits this branch lacks, and one more once
/// it commits a file. A worktree with an uncommitted file is only removed when losing the file is
/// accepted, and the main worktree never is. Removing a worktree leaves its branch, which a
/// worktree keeps from being deleted. Without accepting a loss, a branch is deleted exactly when
/// the base has every commit of it. A commit made on a detached head is on no branch, so its
/// worktree is only removed when losing the commit is accepted.
pub(super) fn a_worktree_and_a_branch_go_unless_work_would_be_lost(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let repository = || backend.repository(worktree, Trusted).unwrap();
    let unmerged = || backend.unmerged(worktree, Trusted, None).unwrap();
    let lacked = |branch: &str| unmerged().commits.get(branch).copied().unwrap_or(0);
    let has_base = unmerged().base.is_some();
    let here = repository().worktrees[0].head.branch().cloned();
    let started_with = lacked(&here.expect("the worktree is on a branch"));
    let add = |branch: &str| {
        let folder = repository().worktree_folder(branch, None);
        let checkout = Checkout::New(branch.to_owned().into());
        let added = backend.add_worktree(worktree, Trusted, &folder, &checkout);
        added.unwrap()
    };
    let uncommitted = |path: &Path| {
        let worktrees = repository().worktrees;
        let listed = worktrees.iter().find(|it| it.path == path);
        listed.map(|it| it.uncommitted)
    };
    let has_branch = |branch: &str| repository().branches.iter().any(|it| it.name == branch);
    let remove = |folder: &Path, loss| backend.remove_worktree(worktree, Trusted, folder, loss);
    let delete = |branch: &str, loss| backend.delete_branch(worktree, Trusted, branch, None, loss);
    let file = Path::new("contract_removed.txt");

    let kept = "contract/kept";
    let added = add(kept);
    assert_eq!(lacked(kept), started_with, "{kept} started here");
    assert_eq!(uncommitted(&added), Some(0));
    backend.create_file(&added, file).unwrap();
    assert_eq!(uncommitted(&added), Some(1));
    assert!(
        remove(&added, Loss::Refuse).is_err(),
        "removed a worktree with an uncommitted file"
    );
    assert_eq!(uncommitted(&added), Some(1), "a refused removal changed it");
    backend
        .set_staged(&added, Trusted, &[file.to_path_buf()], true)
        .unwrap();
    backend.commit(&added, Trusted, "Contract kept").unwrap();
    let with_commit = started_with + usize::from(has_base);
    assert_eq!(lacked(kept), with_commit, "after a commit");
    assert!(
        remove(&repository().root, Loss::Accept).is_err(),
        "removed the main worktree"
    );
    assert!(
        delete(kept, Loss::Accept).is_err(),
        "deleted a branch that a worktree has checked out"
    );
    remove(&added, Loss::Refuse).unwrap();
    assert_eq!(uncommitted(&added), None, "a removed worktree is listed");
    assert!(has_branch(kept), "removing a worktree deleted its branch");
    assert_eq!(lacked(kept), with_commit, "after its worktree went");
    assert!(
        delete(kept, Loss::Refuse).is_err(),
        "deleted a branch with a commit the base lacks"
    );
    assert!(has_branch(kept), "a refused delete took the branch");
    delete(kept, Loss::Accept).unwrap();
    assert!(!has_branch(kept));

    let started = "contract/started";
    let added = add(started);
    backend.create_file(&added, file).unwrap();
    remove(&added, Loss::Accept).unwrap();
    assert_eq!(uncommitted(&added), None, "a removed worktree is listed");
    let nothing_lost = has_base && started_with == 0;
    assert_eq!(
        delete(started, Loss::Refuse).is_ok(),
        nothing_lost,
        "the base lacks {started_with} of {started}'s commits"
    );
    if !nothing_lost {
        delete(started, Loss::Accept).unwrap();
    }
    assert!(!has_branch(started));

    let mut worktrees = repository().worktrees.into_iter();
    let detached = worktrees.find(|it| matches!(it.head, Head::Detached(_)));
    let Some(Worktree {
        path: detached,
        head,
        ..
    }) = detached
    else {
        return;
    };
    let only_here = |path: &Path| {
        let worktrees = repository().worktrees;
        let listed = worktrees.iter().find(|it| it.path == path);
        listed.map(|it| it.commits_only_here)
    };
    assert_eq!(only_here(&detached), Some(0));
    backend.create_file(&detached, file).unwrap();
    backend
        .set_staged(&detached, Trusted, &[file.to_path_buf()], true)
        .unwrap();
    backend
        .commit(&detached, Trusted, "Contract detached")
        .unwrap();
    assert_eq!(only_here(&detached), Some(1), "after a commit");
    let mut worktrees = repository().worktrees.into_iter();
    let moved = worktrees.find(|it| it.path == detached).unwrap().head;
    assert!(
        matches!(moved, Head::Detached(_)) && moved != head,
        "{moved:?}"
    );
    assert!(
        remove(&detached, Loss::Refuse).is_err(),
        "removed a detached worktree with a commit no branch has"
    );
    assert_eq!(
        only_here(&detached),
        Some(1),
        "a refused removal changed it"
    );
    remove(&detached, Loss::Accept).unwrap();
    assert_eq!(only_here(&detached), None, "a removed worktree is listed");
}
