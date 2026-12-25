//! Checks merging, and amending a merge commit.

use std::path::Path;

use crate::{
    ConflictSide, ConflictSides, FileChange, FileStatus, GitBackend, Merged, Staging, Trust,
    Version, fixtures::Incoming, taking,
};
use Trust::Trusted;

use super::support::{Snapshot, as_ruled, changes};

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

/// Checks a merge that stops on conflicts, on a worktree with nothing staged. `branch` brings in
/// `files`, and the worktree has another file changed, which the merge leaves alone.
///
/// Edits the merge would overwrite are refused. The merge leaves each file as `files` say, and
/// aborting it puts the worktree back as it was, though a file is settled by then. A settled file
/// can be made conflicted again, and any of them put back as the merge left it, or taken from either
/// side. Once every conflict is settled the merge commits, and merging the branch again brings
/// nothing in.
pub fn a_merge_that_stops(
    backend: &dyn GitBackend,
    worktree: &Path,
    branch: &str,
    files: &[Incoming],
) {
    let merge = || backend.merge(worktree, Trusted, branch);
    let snapshot = || Snapshot::of(backend, worktree, Trusted);
    let clean = files.iter().find(|file| !file.conflicted).unwrap();
    let conflicted: Vec<_> = files.iter().filter(|file| file.conflicted).collect();
    let settle = |file: &Incoming| match file.theirs.bytes() {
        Some(theirs) => {
            backend.write_file(worktree, &file.path, theirs).unwrap();
            let paths = [file.path.clone()];
            backend.set_staged(worktree, Trusted, &paths, true).unwrap();
        }
        None => backend.delete_file(worktree, Trusted, &file.path).unwrap(),
    };

    // Whether Git has it conflicted, with each side in its markers whatever they call them.
    let is_as_merged = |file: &Incoming| {
        let sides = |version: &Version| match version {
            Version::Text(text) => [ConflictSide::Ours, ConflictSide::Theirs]
                .map(|side| Version::Text(taking(&text.as_str().into(), side))),
            other => [other.clone(), other.clone()],
        };
        let on_disk = backend.read_file(worktree, &file.path).unwrap();
        let changes = changes(backend, worktree);
        changes.file(&file.path).unwrap().is_conflicted() && sides(&on_disk) == sides(&file.merged)
    };

    let own = [changes(backend, worktree).uncommitted[0].path.clone()];
    backend.set_staged(worktree, Trusted, &own, true).unwrap();
    let before = snapshot();
    assert!(merge().is_err(), "merged over a staged file");
    assert_eq!(snapshot(), before);
    backend.set_staged(worktree, Trusted, &own, false).unwrap();

    let before = snapshot();
    assert_eq!(merge().unwrap(), Merged::Conflicted);
    let stopped = changes(backend, worktree);
    let merging = stopped.merging().expect("the merge is left to finish");
    assert_eq!(merging.from, branch);
    assert_eq!(merging.message, format!("Merge branch '{branch}'"));
    let paths = |files: &[&Incoming]| files.iter().map(|it| it.path.clone()).collect::<Vec<_>>();
    assert_eq!(merging.conflicted, paths(&conflicted));
    assert_eq!(stopped.uncommitted.len(), files.len() + 1);
    assert_eq!(stopped.file(&own[0]).unwrap().merged_in, None);
    for file in files {
        let path = file.path.display();
        let listed = stopped.file(&file.path).unwrap();
        assert_eq!(
            listed.status() == FileStatus::Conflicted,
            file.conflicted,
            "{path}"
        );
        assert_eq!(listed.merged_in.is_none(), file.conflicted, "{path}");
        let on_disk = backend.read_file(worktree, &file.path).unwrap();
        assert_eq!(on_disk, file.merged, "{path}");
        let sides = backend.conflict_sides(worktree, Trusted, &file.path);
        if file.conflicted {
            let Incoming {
                base, ours, theirs, ..
            } = file.clone();
            assert_eq!(sides.unwrap(), ConflictSides { base, ours, theirs });
        } else {
            assert_eq!(listed.staging(), Staging::Staged, "{path}");
            assert!(sides.is_err(), "{path} has sides, but no conflict");
        }
    }

    settle(conflicted[0]);
    backend.abort_merge(worktree, Trusted).unwrap();
    assert_eq!(snapshot(), before, "aborting left something behind");

    assert_eq!(merge().unwrap(), Merged::Conflicted);
    let reopen = |path: &Path| backend.reopen_conflict(worktree, Trusted, path);
    let restart = |path: &Path| backend.restart_conflict(worktree, Trusted, path);
    for (settled, file) in conflicted.iter().enumerate() {
        let commit = backend.commit(worktree, Trusted, "Too early");
        assert!(commit.is_err(), "committed over a conflict");
        settle(file);

        reopen(&file.path).unwrap();
        let reopened = changes(backend, worktree);
        let left = conflicted.len() - settled;
        assert_eq!(reopened.conflicted_count(), left);
        assert!(reopened.file(&file.path).unwrap().is_conflicted());
        let on_disk = backend.read_file(worktree, &file.path).unwrap();
        let reopened = match &file.theirs {
            Version::Missing => &file.ours,
            settled => settled,
        };
        assert_eq!(on_disk, *reopened, "{}", file.path.display());

        restart(&file.path).unwrap();
        assert!(is_as_merged(file), "{}, conflicted", file.path.display());
        settle(file);
        restart(&file.path).unwrap();
        assert!(is_as_merged(file), "{}, settled", file.path.display());

        for (side, has) in [
            (ConflictSide::Ours, &file.ours),
            (ConflictSide::Theirs, &file.theirs),
        ] {
            backend
                .take_side(worktree, Trusted, &file.path, side)
                .unwrap();
            assert_eq!(backend.read_file(worktree, &file.path).unwrap(), *has);
            let taken = changes(backend, worktree);
            assert_eq!(taken.conflicted_count(), left - 1);
            assert!(
                !taken
                    .file(&file.path)
                    .is_some_and(|it| it.merged_in.is_some())
            );
            let unstaged = |file: &FileChange| file.staging() != Staging::Staged;
            assert!(!taken.file(&file.path).is_some_and(unstaged));
        }

        let settled = changes(backend, worktree);
        assert_eq!(settled.conflicted_count(), left - 1);
        let merging = settled.merging().unwrap();
        assert_eq!(merging.conflicted, paths(&conflicted));
        let sides = backend.conflict_sides(worktree, Trusted, &file.path);
        assert_eq!(sides.unwrap().theirs, file.theirs);
    }
    let take = backend.take_side(worktree, Trusted, &clean.path, ConflictSide::Ours);
    for had_none in [reopen(&clean.path), restart(&clean.path), take] {
        assert!(had_none.is_err(), "it had no conflict");
    }
    backend.commit(worktree, Trusted, &merging.message).unwrap();
    let settled = &conflicted[0].path;
    let take = backend.take_side(worktree, Trusted, settled, ConflictSide::Ours);
    for too_late in [reopen(settled), restart(settled), take] {
        assert!(too_late.is_err(), "it's committed");
    }
    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None);
    assert_eq!(after.uncommitted.len(), 1);
    assert_eq!(after.uncommitted[0].path, own[0]);
    for file in conflicted.into_iter().chain([clean]) {
        let kept = backend.read_file(worktree, &file.path).unwrap();
        assert_eq!(kept, file.theirs, "{}", file.path.display());
    }
    assert_eq!(merge().unwrap(), Merged::Done);
    assert_eq!(changes(backend, worktree).in_progress, None);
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
