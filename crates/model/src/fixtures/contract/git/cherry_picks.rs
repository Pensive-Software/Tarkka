//! Checks committing a cherry-pick that stopped, and going on with several.

use std::path::{Path, PathBuf};

use crate::{
    Checkout, Earlier, GitBackend, Joining, Merged, Trust::Trusted, Version, fixtures::BranchCommit,
};

use super::support::{Snapshot, changes, read, stage, write};

const FILE: &str = "f.txt";
const OTHER: &str = "other.txt";
const NEW: &str = "notes.md";

/// A settled cherry-pick ends in its commit, which Git then switches branches after. `worktree` is
/// in [`PickStopped`](crate::fixtures::states::State::PickStopped).
pub fn a_cherry_pick_is_committed(backend: &dyn GitBackend, worktree: &Path) {
    let go_on = || backend.continue_cherry_pick(worktree, Trusted, "Side, typed");
    let snapshot = || Snapshot::of(backend, worktree, Trusted);
    let stopped = snapshot();
    assert!(go_on().is_err(), "it went on over a conflict");
    assert_eq!(snapshot(), stopped);

    write(backend, worktree, FILE, "both\n");
    stage(backend, worktree, &[FILE]);
    let settled = snapshot();
    let ended = backend.end_settling(worktree, Trusted, None);
    assert!(ended.is_err(), "it ended without its commit");
    assert_eq!(snapshot(), settled);
    let unstage = |staged| {
        let paths = [PathBuf::from(FILE)];
        backend
            .set_staged(worktree, Trusted, &paths, staged)
            .unwrap();
    };
    unstage(false);
    assert!(!changes(backend, worktree).copies_nothing());
    let unstaged = snapshot();
    assert!(go_on().is_err(), "it ended with its changes left out");
    assert_eq!(snapshot(), unstaged);
    unstage(true);

    assert_eq!(go_on().unwrap(), Merged::Done);
    assert_eq!(titles(backend, worktree)[0], "Side, typed");
    assert!(changes(backend, worktree).uncommitted.is_empty());
    assert_eq!(text(backend, worktree, FILE), "both\n");
    assert_ended(backend, worktree);
}

/// One that settles to what was there before makes no commit, and leaves an unrelated edit alone.
/// `worktree` is in [`PickStopped`](crate::fixtures::states::State::PickStopped).
pub fn a_cherry_pick_settled_to_nothing_ends(backend: &dyn GitBackend, worktree: &Path) {
    let before = changes(backend, worktree).head;
    write(backend, worktree, OTHER, "edited\n");
    write(backend, worktree, FILE, "main\n");
    stage(backend, worktree, &[FILE]);
    assert!(changes(backend, worktree).copies_nothing());
    let went_on = backend.continue_cherry_pick(worktree, Trusted, "side");
    assert_eq!(went_on.unwrap(), Merged::Done);
    assert_eq!(changes(backend, worktree).head, before);
    assert_eq!(text(backend, worktree, OTHER), "edited\n");
    assert_ended(backend, worktree);
}

/// A run of several commits each, and stops at every one that conflicts. One that Git is refused
/// leaves nothing in progress, and the ones before it made. `worktree` is in
/// [`Clean`](crate::fixtures::states::State::Clean), and `pick` copies the commits given there from
/// a branch that split off when `f.txt` was `base`.
pub fn a_run_of_cherry_picks_goes_on(
    backend: &dyn GitBackend,
    worktree: &Path,
    pick: impl FnOnce(Vec<BranchCommit>),
) {
    let commit = |message, files: &[(&'static str, &str)]| BranchCommit {
        message,
        files: (files.iter())
            .map(|(path, text)| (*path, (*text).to_owned()))
            .collect(),
    };
    let stopped_at = |title: &str| {
        let stopped = changes(backend, worktree);
        let copying = stopped.copying().expect("a commit is left");
        assert_eq!(copying.picked.message, title);
        assert!(copying.more_follow);
        let in_progress = stopped.in_progress.as_ref().unwrap();
        assert_eq!(in_progress.conflicted(), [PathBuf::from(FILE)]);
        stopped
    };
    let settle_and_go_on = |message: &str| {
        write(backend, worktree, FILE, &format!("{message}\n"));
        stage(backend, worktree, &[FILE]);
        backend.continue_cherry_pick(worktree, Trusted, message)
    };
    pick(vec![
        commit("One", &[(FILE, "one\n")]),
        commit("Two", &[(OTHER, "two\n")]),
        commit("Three", &[(FILE, "three\n"), (OTHER, "three\n")]),
        commit("Four", &[(NEW, "four\n")]),
        commit("Five", &[(OTHER, "five\n")]),
    ]);
    assert!(!stopped_at("One").copies_nothing());
    assert_eq!(settle_and_go_on("One, typed").unwrap(), Merged::Conflicted);

    let stopped = stopped_at("Three");
    let brought_in = |path: &str| stopped.file(Path::new(path)).unwrap().merged_in;
    assert_eq!(brought_in(OTHER), Some(Joining::CherryPick));
    assert_eq!(brought_in(FILE), None);
    write(backend, worktree, NEW, "in the way\n");
    let refused = settle_and_go_on("Three, typed");
    assert!(refused.is_err(), "it went over a file Git has no copy of");
    assert_eq!(changes(backend, worktree).in_progress, None);
    let made = titles(backend, worktree);
    assert_eq!(made[..3], ["Three, typed", "Two", "One, typed"]);
    assert_eq!(text(backend, worktree, NEW), "in the way\n");
    let again = backend.continue_cherry_pick(worktree, Trusted, "Four");
    assert!(again.is_err(), "it left out the commit Git was refused");
    assert_eq!(titles(backend, worktree), made);
}

/// Nothing is left that can be reopened, or that stops a switch to another branch.
fn assert_ended(backend: &dyn GitBackend, worktree: &Path) {
    assert_eq!(changes(backend, worktree).in_progress, None);
    let reopened = backend.reopen_conflict(worktree, Trusted, Path::new(FILE));
    assert!(reopened.is_err(), "its conflict is still there");
    let switched = backend.check_out(worktree, Trusted, &Checkout::New("ended".into()));
    switched.expect("nothing is left to finish");
}

/// Every commit's title, newest first.
fn titles(backend: &dyn GitBackend, worktree: &Path) -> Vec<String> {
    let changes = backend.changes(worktree, Trusted, Earlier::up_to(10), None);
    let changes = changes.unwrap();
    let commits = changes.commits.iter().chain(&changes.earlier);
    commits.map(|commit| commit.title.to_string()).collect()
}

fn text(backend: &dyn GitBackend, worktree: &Path, path: &str) -> String {
    match read(backend, worktree, path) {
        Version::Text(text) => text.to_string(),
        other => panic!("{path} is {other:?}"),
    }
}
