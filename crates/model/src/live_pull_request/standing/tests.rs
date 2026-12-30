use std::sync::Arc;

use gpui::{Entity, TestAppContext};

use super::*;
use crate::{
    PullRequestState,
    fixtures::{FakeForge, FakeGit, reading::everyday_on_forge},
};

fn read(cx: &mut TestAppContext) -> (Arc<FakeForge>, Entity<LivePullRequest>) {
    let git = FakeGit::default();
    let (_, forge, pull) = cx.update(|cx| everyday_on_forge(&git, |_| {}, cx));
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    (forge, pull)
}

fn close(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> PullRequestState {
    pull.update(cx, |pull, cx| pull.change_state(StateChange::Close, cx));
    cx.run_until_parked();
    pull.read_with(cx, |pull, _| pull.known().pull().state)
}

#[gpui::test]
fn one_the_forge_closed_without_an_answer_is_closed(cx: &mut TestAppContext) {
    let (forge, pull) = read(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    assert_eq!(close(&pull, cx), PullRequestState::Closed);
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_none()));
}

#[gpui::test]
fn one_the_forge_never_got_stays_open_and_says_why(cx: &mut TestAppContext) {
    let (forge, pull) = read(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.lose_writes();
    assert_eq!(close(&pull, cx), PullRequestState::Open);
    let failed = |cx: &TestAppContext| {
        pull.read_with(cx, |pull, _| {
            pull.changing().is_some_and(|it| it.failed.is_some())
        })
    };
    assert!(failed(cx));

    forge.fail_writes(None);
    assert_eq!(close(&pull, cx), PullRequestState::Closed);
    assert!(!failed(cx));
}
