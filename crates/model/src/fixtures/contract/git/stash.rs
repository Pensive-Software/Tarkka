//! Checks that stashing and discarding set work aside and bring it back as it was.

use std::path::Path;

use crate::{
    Changes, Earlier, FileChange, FileKey, FileStatus, GitBackend, Restore, Restored, Source,
    Trust, Version,
};
use Trust::Trusted;

use super::support::as_ruled;

/// A stash leaves nothing uncommitted, every file as committed, and is listed first, on the
/// worktree's branch. Applying it brings every file back as it was, staged or not, and keeps it,
/// and applying it again over those files is refused, as is applying it once dropped. Popping
/// drops it. Stashing nothing is refused, and so is stashing while a conflict is left to resolve.
pub(super) fn stashed_work_comes_back_as_it_was(backend: &dyn GitBackend, worktree: &Path) {
    let read = || {
        backend
            .changes(worktree, Trusted, Earlier::up_to(0), None)
            .unwrap()
    };
    let files = |changes: &Changes| -> Vec<_> {
        let files = changes.uncommitted.iter();
        let file = |file: &FileChange| {
            let text = backend.read_file(worktree, &file.path).unwrap();
            (file.path.clone(), file.status(), file.staging(), text)
        };
        files.map(file).collect()
    };
    let before = read();
    let committed: Vec<_> = before
        .uncommitted
        .iter()
        .map(|file| {
            let key = FileKey {
                source: Source::Uncommitted,
                path: file.path.clone(),
            };
            let versions = backend.versions(worktree, Trusted, &key, None).unwrap();
            (file.path.clone(), versions.old)
        })
        .collect();
    let stashed = backend.stash(worktree, Trusted, "Stashed by the contract");
    if !as_ruled(stashed, before.can_stash(), "stashing") {
        assert_eq!(files(&read()), files(&before));
        return;
    }
    let after = read();
    assert_eq!(files(&after), [], "files left uncommitted");
    let read_now = committed.iter().map(|(path, _)| {
        let version = backend.read_file(worktree, path).unwrap();
        (path.clone(), version)
    });
    assert_eq!(
        read_now.collect::<Vec<_>>(),
        committed,
        "files left changed"
    );
    assert_eq!(after.stashes.len(), before.stashes.len() + 1);
    let stash = after.stashes[0].clone();
    assert_eq!(stash.message, "Stashed by the contract");
    let repository = backend.repository(worktree, Trusted).unwrap();
    assert_eq!(stash.branch, repository.worktrees[0].branch);
    assert!(
        backend.stash(worktree, Trusted, "Nothing").is_err(),
        "stashed nothing"
    );

    let apply = |restore| backend.restore_stash(worktree, Trusted, &stash.sha, restore);
    assert_eq!(apply(Restore::Apply).unwrap(), Restored::Clean);
    assert_eq!(files(&read()), files(&before));
    assert_eq!(read().stashes[0], stash, "applying dropped the stash");
    assert!(apply(Restore::Pop).is_err(), "overwrote uncommitted files");
    assert_eq!(files(&read()), files(&before));
    backend.drop_stash(worktree, Trusted, &stash.sha).unwrap();
    assert!(apply(Restore::Apply).is_err(), "applied a dropped stash");

    backend.stash(worktree, Trusted, "Popped").unwrap();
    let popped = read().stashes[0].sha.clone();
    let pop = backend.restore_stash(worktree, Trusted, &popped, Restore::Pop);
    assert_eq!(pop.unwrap(), Restored::Clean);
    let after = read();
    assert_eq!(files(&after), files(&before));
    assert_eq!(after.stashes, before.stashes, "popping kept the stash");
}

/// Discarding each uncommitted file in turn takes that file alone out of the uncommitted list,
/// leaves it on disk as committed, which is not at all for a file no commit has, and lists a
/// stash that pops it back as it was, staged or not. A rename is discarded with the path it came
/// from. A staged deletion is refused until it's unstaged, as is the path a rename came from.
/// Discarding a file with no change is refused, and so is discarding while a conflict is left to
/// resolve.
pub(super) fn a_discarded_file_is_as_committed_until_its_stash_is_popped(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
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
    let before = read();
    let unchanged = backend.discard(worktree, Trusted, &["no/such/file".into()], "Nothing");
    assert!(unchanged.is_err(), "discarded a file with no change");
    for file in &before.uncommitted {
        let key = FileKey {
            source: Source::Uncommitted,
            path: file.path.clone(),
        };
        let renamed_from = file.renamed_from.as_deref();
        let versions = backend.versions(worktree, Trusted, &key, renamed_from);
        let committed = match renamed_from {
            Some(_) => Version::Missing,
            None => versions.unwrap().old,
        };
        let pathspecs: Vec<_> = (file.renamed_from.iter().cloned())
            .chain([file.path.clone()])
            .collect();
        let discard =
            || backend.discard(worktree, Trusted, &pathspecs, "Discarded by the contract");
        let deleted = (file.index == Some(FileStatus::Deleted)).then(|| file.path.clone());
        let staged_deletion: Vec<_> = file.renamed_from.iter().cloned().chain(deleted).collect();
        if before.can_stash() && !staged_deletion.is_empty() {
            assert!(discard().is_err(), "set aside a staged deletion");
            assert_eq!(files(&read()), files(&before));
            assert_eq!(read().stashes, before.stashes);
            backend
                .set_staged(worktree, Trusted, &staged_deletion, false)
                .unwrap();
        }
        let discarded = discard();
        let sha = discarded.as_ref().ok().cloned();
        if !as_ruled(discarded, before.can_stash(), "discarding") {
            assert_eq!(files(&read()), files(&before));
            return;
        }
        let sha = sha.expect("it went ahead");
        let after = read();
        let others = |changes: &Changes| -> Vec<_> {
            let mut files = files(changes);
            files.retain(|(path, ..)| !pathspecs.contains(path));
            files
        };
        assert_eq!(files(&after), others(&before), "{}", file.path.display());
        let on_disk = backend.read_file(worktree, &file.path).unwrap();
        assert_eq!(on_disk, committed, "{}", file.path.display());
        assert_eq!(after.stashes[0].sha, sha);
        assert_eq!(after.stashes[0].message, "Discarded by the contract");

        let pop = backend.restore_stash(worktree, Trusted, &sha, Restore::Pop);
        assert_eq!(pop.unwrap(), Restored::Clean);
        backend
            .set_staged(worktree, Trusted, &staged_deletion, true)
            .unwrap();
        let after = read();
        assert_eq!(files(&after), files(&before), "{}", file.path.display());
        assert_eq!(after.stashes, before.stashes, "popping kept the stash");
    }
}

/// A stash sets an untracked file that was created aside with the rest, and popping it brings the
/// file back, still untracked and empty.
pub(super) fn a_stash_sets_a_created_file_aside_and_brings_it_back(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let path = Path::new("created/stashed.txt");
    backend.create_file(worktree, path).unwrap();
    let read = || {
        backend
            .changes(worktree, Trusted, Earlier::up_to(0), None)
            .unwrap()
    };
    let listed = || backend.files(worktree, Trusted).unwrap().files;
    let allowed = read().can_stash();
    let stashed = backend.stash(worktree, Trusted, "Stash a created file");
    if !as_ruled(stashed, allowed, "stashing") {
        return;
    }
    assert_eq!(backend.read_file(worktree, path).unwrap(), Version::Missing);
    assert!(
        read().file(path).is_none(),
        "the created file is still uncommitted"
    );
    assert!(
        !listed().contains(&path.to_path_buf()),
        "the created file is still listed"
    );

    let sha = read().stashes[0].sha.clone();
    backend
        .restore_stash(worktree, Trusted, &sha, Restore::Pop)
        .unwrap();
    assert_eq!(
        backend.read_file(worktree, path).unwrap(),
        Version::Text("".into())
    );
    let status = read().file(path).map(FileChange::status);
    assert_eq!(status, Some(FileStatus::Untracked));
    assert!(
        listed().contains(&path.to_path_buf()),
        "the created file isn't listed"
    );
}
