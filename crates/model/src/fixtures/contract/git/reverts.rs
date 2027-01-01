//! Checks staging the opposite of a commit, and taking that back.

use std::path::{Path, PathBuf};

use gpui::SharedString;

use crate::{Checkout, GitBackend, InProgress, LeftBy, Picked, Trust::Trusted, Version, short_sha};

use super::support::{Snapshot, changes};

const FILE: &str = "f.txt";
const NEW: &str = "new.txt";
/// Has a staged change of its own that no commit here touches.
const STAGED: &str = "other.txt";
/// The same, but it isn't staged.
const EDITED: &str = "full/left-behind";

/// A revert is staged beside what's staged already, and taking it back leaves everything as it
/// was. `worktree` is in [`Clean`](crate::fixtures::states::State::Clean).
pub fn a_revert_is_staged_and_taken_back(backend: &dyn GitBackend, worktree: &Path) {
    let sha = commit(backend, worktree, "Change two files", &[FILE, NEW]);
    edit_others(backend, worktree);
    let snapshot = || Snapshot::of(backend, worktree, Trusted);
    let before = snapshot();

    write(backend, worktree, FILE, "edited\n");
    let edited = snapshot();
    let refused = backend.revert(worktree, Trusted, &sha);
    assert!(refused.is_err(), "it went over an edit");
    assert_eq!(snapshot(), edited);
    write(backend, worktree, FILE, "Change two files\n");

    let reverted = backend.revert(worktree, Trusted, &sha).unwrap();
    assert!(!reverted.conflicted);
    let message = format!("Revert \"Change two files\"\n\nThis reverts commit {sha}.");
    assert_eq!(reverted.message, message);
    assert_eq!(
        read(backend, worktree, FILE),
        Version::Text("main\n".into())
    );
    assert_eq!(read(backend, worktree, NEW), Version::Missing);
    let after = changes(backend, worktree);
    assert_eq!(after.in_progress, None, "Git waits for something");
    assert_eq!(after.staged_count(), 3);
    let again = backend.revert(worktree, Trusted, &sha);
    assert!(again.is_err(), "there was nothing left to revert");

    write(backend, worktree, FILE, "edited since\n");
    let edited = snapshot();
    let refused = backend.undo_revert(worktree, Trusted, &reverted);
    assert!(refused.is_err(), "it lost an edit");
    assert_eq!(snapshot(), edited);
    write(backend, worktree, FILE, "main\n");
    backend.undo_revert(worktree, Trusted, &reverted).unwrap();
    assert_eq!(snapshot(), before);
}

/// A revert of what a later commit changed again leaves conflicts, and taking it back keeps the
/// other edits, though a file is settled by then. `worktree` is in
/// [`Clean`](crate::fixtures::states::State::Clean).
pub fn a_revert_that_conflicts_is_taken_back(backend: &dyn GitBackend, worktree: &Path) {
    let sha = commit(backend, worktree, "Change two files", &[FILE, NEW]);
    commit(backend, worktree, "Change one again", &[FILE]);
    edit_others(backend, worktree);
    let snapshot = || Snapshot::of(backend, worktree, Trusted);
    let before = snapshot();

    let revert = || {
        let reverted = backend.revert(worktree, Trusted, &sha).unwrap();
        assert!(reverted.conflicted);
        let left = changes(backend, worktree).in_progress;
        let Some(InProgress::Settling(left)) = left else {
            panic!("{left:?} is in progress");
        };
        let picked = Picked {
            sha: short_sha(&sha).to_owned().into(),
            message: reverted.message.clone(),
        };
        assert_eq!(left.left_by, LeftBy::Revert(picked));
        assert_eq!(left.merged.as_ref(), Some(&reverted.after));
        assert_eq!(left.conflicted, [Path::new(FILE)]);
        assert_eq!(read(backend, worktree, NEW), Version::Missing);
        reverted
    };
    let undo = |reverted| backend.undo_revert(worktree, Trusted, reverted);
    let reverted = revert();
    undo(&reverted).unwrap();
    assert_eq!(snapshot(), before);
    assert!(undo(&reverted).is_err(), "it's gone already");

    let reverted = revert();
    write(backend, worktree, FILE, "settled\n");
    stage(backend, worktree, &[FILE]);
    undo(&reverted).unwrap();
    assert_eq!(snapshot(), before);

    let reverted = revert();
    write(backend, worktree, NEW, "made again\n");
    let made_again = snapshot();
    assert!(undo(&reverted).is_err(), "it went over a new file");
    assert_eq!(snapshot(), made_again);
}

/// Ending a revert's settled conflicts leaves its files staged, and nothing that stops a switch to
/// another branch, even when they settled to what was there before. `worktree` is in
/// [`Clean`](crate::fixtures::states::State::Clean).
pub fn a_revert_that_conflicts_is_ended(backend: &dyn GitBackend, worktree: &Path) {
    let sha = commit(backend, worktree, "Change", &[FILE]);
    commit(backend, worktree, "Change again", &[FILE]);
    for (settled, staged, branch) in [("Change again\n", 0, "kept"), ("both\n", 1, "reverted")] {
        let reverted = backend.revert(worktree, Trusted, &sha).unwrap();
        assert!(reverted.conflicted);
        write(backend, worktree, FILE, settled);
        stage(backend, worktree, &[FILE]);
        backend.end_settling(worktree, Trusted, None).unwrap();
        let switched = backend.check_out(worktree, Trusted, &Checkout::New(branch.into()));
        switched.expect("nothing is left to finish");
        let after = changes(backend, worktree);
        assert_eq!(after.in_progress, None);
        assert_eq!(after.staged_count(), staged);
        assert_eq!(read(backend, worktree, FILE), Version::Text(settled.into()));
    }
}

/// Commits `title` as the text of each of `files`, and returns the commit's sha.
fn commit(backend: &dyn GitBackend, worktree: &Path, title: &str, files: &[&str]) -> SharedString {
    for file in files {
        write(backend, worktree, file, &format!("{title}\n"));
    }
    stage(backend, worktree, files);
    backend.commit(worktree, Trusted, title).unwrap();
    let head = changes(backend, worktree).head;
    head.expect("it was just committed")
}

fn edit_others(backend: &dyn GitBackend, worktree: &Path) {
    write(backend, worktree, STAGED, "staged\n");
    stage(backend, worktree, &[STAGED]);
    write(backend, worktree, EDITED, "edited\n");
}

fn write(backend: &dyn GitBackend, worktree: &Path, path: &str, text: &str) {
    let path = Path::new(path);
    if backend.read_file(worktree, path).unwrap() == Version::Missing {
        backend.create_file(worktree, path).unwrap();
    }
    backend.write_file(worktree, path, text.as_bytes()).unwrap();
}

fn stage(backend: &dyn GitBackend, worktree: &Path, paths: &[&str]) {
    let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
    backend.set_staged(worktree, Trusted, &paths, true).unwrap();
}

fn read(backend: &dyn GitBackend, worktree: &Path, path: &str) -> Version {
    backend.read_file(worktree, Path::new(path)).unwrap()
}
