use std::time::Duration;

use model::{
    DropReason, Dropped, MergeQueue, MergedBy, StateChange,
    fixtures::{
        as_of,
        pull_requests::{discussed, stack},
    },
};

use super::*;

fn note(full: &PullRequest) -> String {
    stands(full, as_of()).1.unwrap_or_default()
}

#[test]
fn those_that_merge_with_it_are_named_or_counted() {
    let mut full = discussed();
    full.mergeable = Some(Mergeable::Ready);
    stack(&mut full);
    assert_eq!(stands(&full, as_of()).0, "Ready to merge");
    assert_eq!(note(&full), "#412 and #415 merge with it");
    full.stack.remove(1);
    assert_eq!(note(&full), "#415 merges with it");
    let under = full.stack[1].clone();
    full.stack.splice(1..1, vec![under; 3]);
    assert_eq!(note(&full), "The 4 under it merge with it");
}

#[test]
fn failed_checks_that_block_nothing_are_explained() {
    let mut full = discussed();
    full.stack.clear();
    full.mergeable = Some(Mergeable::Ready);
    full.pull.checks.failed = 0;
    assert_eq!(note(&full), "");
    full.pull.checks.failed = 1;
    assert_eq!(note(&full), "Its failed checks aren't required");
    stack(&mut full);
    full.stack.remove(1);
    let both = "#415 merges with it, and its failed checks aren't required";
    assert_eq!(note(&full), both);
}

#[test]
fn what_blocks_it_is_said() {
    let mut full = discussed();
    for (block, why) in [
        (Block::Under(412, UnderBlock::Draft), "#412 is a draft"),
        (Block::Conflicts, "It conflicts with main"),
        (Block::Checks(1), "1 check has to pass first"),
        (Block::Checks(2), "2 checks have to pass first"),
    ] {
        full.mergeable = Some(Mergeable::Blocked(block));
        assert_eq!(stands(&full, as_of()).0, "Can't merge yet");
        assert_eq!(note(&full), why);
    }
}

#[test]
fn in_a_stack_the_rules_are_those_of_the_branch_it_all_ends_up_on() {
    let mut full = discussed();
    stack(&mut full);
    full.pull.base = "tell-the-harbor".into();
    for (block, why) in [
        (Block::Conflicts, "It conflicts with tell-the-harbor"),
        (Block::Behind, "It's behind main"),
        (Block::Rule, "A rule on main blocks it"),
    ] {
        full.mergeable = Some(Mergeable::Blocked(block));
        assert_eq!(note(&full), why);
    }
}

#[test]
fn a_merged_one_says_by_whom_and_when() {
    let mut full = discussed();
    full.pull.state = PullRequestState::Merged;
    full.merged = Some(MergedBy {
        name: "ragna".into(),
        at: as_of() - Duration::from_secs(2 * 3600),
    });
    assert_eq!(stands(&full, as_of()), ("Merged", None));
    let (by, when) = merged(&full, as_of()).unwrap();
    assert_eq!((by.as_ref(), when.as_str()), ("ragna", "2h ago"));
}

#[test]
fn a_draft_a_closed_one_and_one_you_may_not_merge_only_have_their_word() {
    let mut full = discussed();
    full.mergeable = None;
    assert_eq!(stands(&full, as_of()), ("Open", None));
    full.change(StateChange::ConvertToDraft);
    assert_eq!(stands(&full, as_of()), ("Draft", None));
    full.change(StateChange::Close);
    assert_eq!(stands(&full, as_of()), ("Closed", None));
}

#[test]
fn one_in_the_queue_says_what_s_known_of_its_place() {
    let mut full = discussed();
    let mut note_at = |place| {
        full.queue = Some(MergeQueue {
            place: Some(place),
            ..MergeQueue::default()
        });
        assert_eq!(stands(&full, as_of()).0, "In the merge queue");
        note(&full)
    };
    let first = QueuePlace {
        position: Some(1),
        checking: true,
        left: Some(Duration::from_secs(230)),
        mine: true,
    };
    let said = "1st, checks running, about 4 minutes left";
    assert_eq!(note_at(first), said);
    assert_eq!(note_at(QueuePlace::default()), "");
    for (position, said) in [(2, "2nd"), (3, "3rd"), (12, "12th"), (21, "21st")] {
        let place = QueuePlace {
            position: Some(position),
            ..QueuePlace::default()
        };
        assert_eq!(note_at(place), said);
    }
}

#[test]
fn a_dropped_one_says_so_until_something_else_is_in_the_way() {
    let mut full = discussed();
    let mut dropped = |mergeable, why| {
        let at = as_of() - Duration::from_secs(4 * 60);
        full.queue = Some(MergeQueue {
            dropped: Some(Dropped { at, why }),
            ..MergeQueue::default()
        });
        full.mergeable = mergeable;
        note(&full)
    };
    let said = "Dropped from the merge queue 4m ago";
    for mergeable in [Some(Mergeable::Ready), Some(Mergeable::Unknown), None] {
        assert_eq!(dropped(mergeable, DropReason::Other), said);
    }
    let failed = dropped(Some(Mergeable::Ready), DropReason::ChecksFailed);
    assert_eq!(failed, format!("{said}. A check failed"));
    let blocked = Some(Mergeable::Blocked(Block::Conflicts));
    let conflicts = dropped(blocked, DropReason::Conflicts);
    assert_eq!(conflicts, "It conflicts with main");
}

#[test]
fn the_open_ones_above_it_or_around_it_are_named_or_counted() {
    let mut full = discussed();
    stack(&mut full);
    assert_eq!(above(&full).unwrap(), "#421 and #424");
    assert_eq!(others(&full).unwrap(), "The 4 others in its stack");
    full.stack[4].state = PullRequestState::Closed;
    assert_eq!(above(&full).unwrap(), "#424");
    assert_eq!(others(&full).unwrap(), "#412, #415 and #424");
    full.stack[5].state = PullRequestState::Closed;
    assert_eq!(above(&full), None);
}
