//! Checks bringing back stashes that conflict, and settling the conflicts they leave.

use std::path::{Path, PathBuf};

use gpui::SharedString;

use crate::{
    GitBackend, InProgress, LeftBy, Popped, Restore, Restored, Settling, Staging, Trust::Trusted,
    Version,
};

use super::support::{Snapshot, changes};

/// A stash's conflicts stay in progress once they're settled, when each can still be reopened or
/// started over, or its file unstaged. Ending them leaves the files, what's staged and the stash.
/// `worktree` is in [`StashPopConflicts`](crate::fixtures::states::State::StashPopConflicts).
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
        backend.end_settling(worktree, Trusted, None).is_err(),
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
    backend.end_settling(worktree, Trusted, None).unwrap();
    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None);
    assert_eq!(after.stashes, stashes, "ending them dropped the stash");
    assert_eq!(snapshot().uncommitted, before.uncommitted);
    assert!(backend.reopen_conflict(worktree, Trusted, path).is_err());
}

/// Committing ends them too. `worktree` is in [`StashPopConflicts`](crate::fixtures::states::State::StashPopConflicts).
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

/// A stash that conflicts when it's popped is dropped with its conflicts, and no other stash is. The
/// one of `worktree`'s own is older.
pub fn a_popped_stash_is_dropped_with_its_conflicts(backend: &dyn GitBackend, worktree: &Path) {
    let path = Path::new("f.txt");
    let own = shas(backend, worktree);
    let pop = || {
        let sha = stash_and_move_on(backend, worktree);
        let restored = backend.restore_stash(worktree, Trusted, &sha, Restore::Pop);
        let Restored::Conflicted { merged, whole } = restored.unwrap() else {
            panic!("it came back without conflicts");
        };
        assert!(whole);
        assert_eq!(settling(backend, worktree).merged, merged);
        assert!(shas(backend, worktree).contains(&sha));
        let merged = merged.expect("Git wrote a tree");
        settle(backend, worktree, path);
        Popped { sha, merged }
    };
    let end = |popped| backend.end_settling(worktree, Trusted, Some(popped));

    let popped = pop();
    let another = Popped {
        merged: "4b825dc642cb6eb9a060e54bf8d69288fbee4904".into(),
        ..popped.clone()
    };
    assert!(end(&another).is_err(), "they aren't the ones it left");
    assert!(shas(backend, worktree).contains(&popped.sha));
    end(&popped).unwrap();
    assert_eq!(shas(backend, worktree), own);
    assert_eq!(changes(backend, worktree).in_progress, None);
    let on_disk = backend.read_file(worktree, path).unwrap();
    assert_eq!(on_disk, Version::Text("both\n".into()));

    let popped = pop();
    backend.drop_stash(worktree, Trusted, &popped.sha).unwrap();
    end(&popped).expect("it was dropped already");
    assert_eq!(shas(backend, worktree), own);
}

/// Git leaves out a stash's new file where there's one already, and brings back the rest.
pub fn a_pop_says_when_a_new_file_was_left_out(backend: &dyn GitBackend, worktree: &Path) {
    let new_file = Path::new("new.txt");
    let write = |text: &str| {
        backend
            .write_file(worktree, new_file, text.as_bytes())
            .unwrap()
    };
    write("stashed\n");
    let sha = stash_and_move_on(backend, worktree);
    write("written since\n");
    let restored = backend.restore_stash(worktree, Trusted, &sha, Restore::Pop);
    let left_out = |it: &Restored| matches!(it, Restored::Conflicted { whole: false, .. });
    assert!(restored.as_ref().is_ok_and(left_out), "{restored:?}");
    let on_disk = backend.read_file(worktree, new_file).unwrap();
    assert_eq!(on_disk, Version::Text("written since\n".into()));
}

/// Stashes a change to `f.txt` and commits another to it, so the stash conflicts. Returns its sha.
fn stash_and_move_on(backend: &dyn GitBackend, worktree: &Path) -> SharedString {
    let path = Path::new("f.txt");
    backend.write_file(worktree, path, b"popped\n").unwrap();
    backend.stash(worktree, Trusted, "Popped").unwrap();
    let sha = shas(backend, worktree).remove(0);
    let moved_on = format!("moved on from {sha}\n");
    backend
        .write_file(worktree, path, moved_on.as_bytes())
        .unwrap();
    let paths = [path.to_path_buf()];
    backend.set_staged(worktree, Trusted, &paths, true).unwrap();
    backend.commit(worktree, Trusted, "Move on").unwrap();
    sha
}

fn shas(backend: &dyn GitBackend, worktree: &Path) -> Vec<SharedString> {
    let stashes = changes(backend, worktree).stashes;
    stashes.into_iter().map(|stash| stash.sha).collect()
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
