//! Checks every cell of the table in [`crate::fixtures::states`] on a worktree made in that state.

use std::{path::Path, thread};

use crate::fixtures::states::{self, Outcome, State, Unfinished};
use crate::{GitBackend, Head, InProgress, Trust::Trusted, Version};

use super::support::{Snapshot, changes};

/// Checks every cell of the table in [`states`]. `set_up` makes a backend with a worktree in the
/// state given, then calls back with them, once for each action, so each starts afresh. A write
/// must go ahead exactly when the table says Git allows it, and a refused one must leave the
/// worktree as it was. Where `Changes` has a rule for the action, it must agree with the table.
///
/// Each state has its own thread, since real Git takes most of a minute to make every worktree in
/// turn.
pub fn states(set_up: &(dyn Fn(State, &Check) + Sync)) {
    thread::scope(|scope| {
        for (state, outcomes) in states::TABLE {
            scope.spawn(move || {
                for (action, outcome) in states::ACTIONS.into_iter().zip(outcomes) {
                    set_up(state, &|backend, worktree| {
                        a_write_goes_ahead_as_the_table_says(
                            backend, worktree, state, action, outcome,
                        );
                    });
                }
            });
        }
    });
}

type Check<'a> = dyn Fn(&dyn GitBackend, &Path) + 'a;

fn a_write_goes_ahead_as_the_table_says(
    backend: &dyn GitBackend,
    worktree: &Path,
    state: State,
    action: states::Action,
    outcome: Outcome,
) {
    let at = format!("{action:?} in {state:?}");
    let changes = changes(backend, worktree);
    let repository = backend.repository(worktree, Trusted).unwrap();
    let (files, unfinished) = state.reads_as();
    let read: Vec<_> = (changes.uncommitted.iter())
        .map(|file| (file.path.to_str().unwrap(), file.status(), file.staging()))
        .collect();
    assert_eq!(read, files, "{state:?} reads as another state");
    let read_unfinished = match &changes.in_progress {
        None => Unfinished::Nothing,
        Some(InProgress::Merge(_)) => Unfinished::Merge,
        Some(InProgress::Rebase(_)) => Unfinished::Rebase,
        Some(InProgress::Settling(_)) => Unfinished::Settling,
    };
    assert_eq!(
        read_unfinished, unfinished,
        "what {state:?} has left to finish"
    );
    let sides = backend.conflict_sides(worktree, Trusted, Path::new("f.txt"));
    let read = sides.ok().map(|it| [it.base, it.ours, it.theirs]);
    let text = |text: &str| Version::Text(text.into());
    let sides = state.sides().map(|sides| sides.map(text));
    assert_eq!(read, sides, "{state:?}'s conflict");
    let head = &repository.worktrees[0].head;
    let as_expected = match (state, unfinished) {
        (State::Detached, _) => matches!(head, Head::Detached(sha) if !sha.is_empty()),
        // Git detaches HEAD for as long as a rebase runs.
        (_, Unfinished::Rebase) => *head == Head::Rebasing("main".into()),
        _ => *head == Head::Branch("main".into()),
    };
    assert!(as_expected, "{state:?} has {head:?}");

    let allowed = outcome != Outcome::Refused;
    if let Some(rule) = action.rule() {
        assert_eq!(rule(&changes), allowed, "{at}: the rule disagrees with Git");
    }
    if let Some(offered) = action.offered() {
        let expected = outcome == Outcome::Allowed;
        assert_eq!(offered(&changes), expected, "{at}: Tarkka's offer");
    }
    let before = Snapshot::of(backend, worktree, Trusted);
    match action.run(backend, worktree, &changes, &repository) {
        Ok(()) => assert!(allowed, "{at} went ahead, though Git refuses it"),
        Err(error) => {
            assert!(!allowed, "{at} was refused, though Git allows it: {error}");
            let after = Snapshot::of(backend, worktree, Trusted);
            // `git merge` forgets the settled conflicts before it refuses to start.
            let [after, before] = match action {
                states::Action::Merge => [after, before].map(Snapshot::without_settled),
                _ => [after, before],
            };
            assert_eq!(after, before, "{at} was refused, but changed the worktree");
        }
    }
}
