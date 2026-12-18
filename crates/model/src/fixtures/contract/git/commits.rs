//! Checks that a commit takes what is staged, and that the newest commit is amended and undone.

use std::path::Path;

use crate::{Changes, Earlier, FileChange, FileStatus, GitBackend, Source, Staging, Trust};
use Trust::Trusted;

use super::support::{as_ruled, assert_staged, checked_versions, paths};

/// A commit takes the staged file and leaves the others uncommitted. It's refused with an empty
/// message, and whenever the changes say it can't be made, as with nothing staged outside a merge.
pub(super) fn committing_takes_what_is_staged(backend: &dyn GitBackend, worktree: &Path) {
    let uncommitted = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted;
    backend
        .set_staged(worktree, Trusted, &paths(&uncommitted, false), false)
        .unwrap();
    let unstaged = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    as_ruled(
        backend.commit(worktree, Trusted, "Nothing staged"),
        unstaged.can_commit(),
        "committing nothing staged",
    );
    let uncommitted = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap()
        .uncommitted;
    let first = uncommitted
        .iter()
        .find(|file| !file.is_conflicted())
        .expect("a file is uncommitted")
        .clone();
    backend
        .set_staged(
            worktree,
            Trusted,
            &paths(std::slice::from_ref(&first), true),
            true,
        )
        .unwrap();
    assert!(
        backend.commit(worktree, Trusted, "\n").is_err(),
        "committed with an empty message"
    );

    let before = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    let committed = backend.commit(
        worktree,
        Trusted,
        "Commit from the contract\n\nIts description.\n",
    );
    if !as_ruled(committed, before.can_commit(), "committing") {
        return;
    }
    let after = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    assert_eq!(after.commits.len(), before.commits.len() + 1);
    let commit = &after.commits[0];
    assert_eq!(commit.title, "Commit from the contract");
    assert_eq!(commit.description.as_deref(), Some("Its description."));
    assert!(!commit.pushed, "the upstream can't have a new commit");
    let files: Vec<_> = commit.files.iter().map(|file| &file.path).collect();
    assert_eq!(files, [&first.path]);
    for file in commit.files.iter() {
        checked_versions(backend, worktree, Source::Commit(commit.sha.clone()), file);
    }
    let path = first.path.display();
    assert!(
        after.file(&first.path).is_none(),
        "{path} is still uncommitted"
    );
    assert_eq!(after.uncommitted.len(), before.uncommitted.len() - 1);
    assert_staged(&after.uncommitted, |_| false);
}

/// A created file, once committed, is in the commit and no longer uncommitted, and another one
/// created beside it is listed once, still untracked.
pub(super) fn a_committed_new_file_leaves_the_uncommitted_files(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let (path, left) = (
        Path::new("created/committed.txt"),
        Path::new("created/left.txt"),
    );
    for created in [path, left] {
        backend.create_file(worktree, created).unwrap();
    }
    let before = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    let unstage = paths(&before.uncommitted, false);
    backend
        .set_staged(worktree, Trusted, &unstage, false)
        .unwrap();
    let staged = [path.to_path_buf()];
    backend
        .set_staged(worktree, Trusted, &staged, true)
        .unwrap();
    let allowed = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    let committed = backend.commit(worktree, Trusted, "Commit a created file");
    if !as_ruled(committed, allowed.can_commit(), "committing") {
        return;
    }

    let after = backend
        .changes(worktree, Trusted, Earlier::up_to(0), None)
        .unwrap();
    let commit = &after.commits[0];
    let files: Vec<_> = commit.files.iter().map(|file| &file.path).collect();
    assert_eq!(files, [path]);
    assert_eq!(commit.files[0].status(), FileStatus::Added);
    checked_versions(
        backend,
        worktree,
        Source::Commit(commit.sha.clone()),
        &commit.files[0],
    );
    assert!(
        after.file(path).is_none(),
        "the committed file is still uncommitted"
    );
    let listed = after.uncommitted.iter().filter(|file| file.path == left);
    assert_eq!(listed.count(), 1, "{} isn't listed once", left.display());
    assert_eq!(
        after.file(left).map(FileChange::status),
        Some(FileStatus::Untracked)
    );
    let files = backend.files(worktree, Trusted).unwrap().files;
    assert!(
        files.contains(&path.to_path_buf()),
        "the committed file isn't listed"
    );
}

/// Amending replaces the branch's newest commit with one under the new message that also has
/// what was staged, and says which commit it replaced. Undoing the amend puts that commit back
/// with the same files staged again. Undoing the commit takes it off the branch and leaves its
/// files staged, with any change made to them since left unstaged, as they are on disk. Each is
/// refused whenever the changes say the commit can't be rewritten, and an amend with an empty
/// message is too. The commit is made again at the end, from nothing staged but its own files.
pub(super) fn the_newest_commit_is_amended_and_undone(backend: &dyn GitBackend, worktree: &Path) {
    let read = || {
        backend
            .changes(worktree, Trusted, Earlier::up_to(0), None)
            .unwrap()
    };
    let files = |changes: &Changes| -> Vec<_> {
        let file = |file: &FileChange| {
            let text = backend.read_file(worktree, &file.path).unwrap();
            (file.path.clone(), file.status(), file.staging(), text)
        };
        changes.uncommitted.iter().map(file).collect()
    };
    let shas = |changes: &Changes| -> Vec<_> {
        let commits = changes.commits.iter();
        commits.map(|commit| commit.sha.clone()).collect()
    };
    let before = read();
    let allowed = before.can_rewrite();
    if !allowed {
        let amended = backend.amend(worktree, Trusted, "Refused");
        as_ruled(amended, allowed, "amending");
        as_ruled(backend.undo_commit(worktree, Trusted), allowed, "undoing");
        assert_eq!(files(&read()), files(&before));
        assert_eq!(shas(&read()), shas(&before));
        return;
    }
    let all = paths(&before.uncommitted, false);
    backend.set_staged(worktree, Trusted, &all, false).unwrap();
    let before = read();
    assert!(before.can_undo_commit(), "the newest commit is a merge");
    let unstaged = |file: &&FileChange| file.staging() == Staging::Unstaged;
    let more = before.uncommitted.iter().find(unstaged).cloned();
    let more = [more.expect("a file is left unstaged")];
    let (more, unstage) = (paths(&more, true), paths(&more, false));
    backend.set_staged(worktree, Trusted, &more, true).unwrap();
    let staged = read();
    let newest = staged.commits[0].clone();
    assert!(
        backend.amend(worktree, Trusted, "\n").is_err(),
        "amended with an empty message"
    );

    let message = "Amended by the contract\n\nIts new description.\n";
    let replaced = backend.amend(worktree, Trusted, message).unwrap();
    assert_eq!(replaced, newest.sha.as_ref());
    let amended = read();
    assert_eq!(shas(&amended)[1..], shas(&staged)[1..]);
    let commit = &amended.commits[0];
    assert_ne!(commit.sha, newest.sha);
    assert_eq!(commit.title, "Amended by the contract");
    assert_eq!(commit.description.as_deref(), Some("Its new description."));
    assert!(!commit.pushed, "the upstream can't have the new commit");
    let committed = |commit: &crate::Commit| -> Vec<_> {
        commit.files.iter().map(|file| file.path.clone()).collect()
    };
    for path in committed(&newest).iter().chain(&more) {
        assert!(committed(commit).contains(path), "{}", path.display());
    }
    assert!(
        more.iter().all(|path| amended.file(path).is_none()),
        "the amend left what was staged uncommitted"
    );

    backend.undo_amend(worktree, Trusted, &replaced).unwrap();
    let undone = read();
    assert_eq!(shas(&undone), shas(&staged));
    assert_eq!(undone.commits[0].title, newest.title);
    assert_eq!(files(&undone), files(&staged));

    backend.undo_commit(worktree, Trusted).unwrap();
    let off = read();
    assert_eq!(shas(&off), shas(&staged)[1..]);
    for path in committed(&newest) {
        let changed_since = staged.file(&path).map(FileChange::staging) == Some(Staging::Unstaged);
        let expected = if changed_since {
            Staging::Partly
        } else {
            Staging::Staged
        };
        let staging = off.file(&path).map(FileChange::staging);
        assert_eq!(staging, Some(expected), "{}", path.display());
    }
    let on_disk = |changes: &Changes| -> Vec<_> {
        let files = files(changes).into_iter();
        files.map(|(path, _, _, text)| (path, text)).collect()
    };
    for file in on_disk(&staged) {
        assert!(
            on_disk(&off).contains(&file),
            "{} changed",
            file.0.display()
        );
    }
    backend
        .set_staged(worktree, Trusted, &unstage, false)
        .unwrap();
    backend
        .commit(worktree, Trusted, "Commit from the contract again")
        .unwrap();
    assert_eq!(files(&read()), files(&before));
}
