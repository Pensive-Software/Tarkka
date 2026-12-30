use std::time::Duration;

use model::{
    MergedBy, StateChange,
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
        name: full.me.clone(),
        at: as_of() - Duration::from_secs(20),
    });
    assert_eq!(note(&full), "By you, just now");
    full.merged = Some(MergedBy {
        name: "ragna".into(),
        at: as_of() - Duration::from_secs(2 * 3600),
    });
    assert_eq!(note(&full), "By ragna, 2h ago");
}

#[test]
fn a_draft_and_one_you_may_not_merge_say_nothing_of_merging() {
    let mut full = discussed();
    full.mergeable = None;
    assert_eq!(stands(&full, as_of()), ("Open", None));
    full.change(StateChange::ConvertToDraft);
    assert_eq!(stands(&full, as_of()).0, "Draft");
}
