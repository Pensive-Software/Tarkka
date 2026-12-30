use std::{cell::Cell, sync::Arc};

use gpui::{Entity, TestAppContext};

use super::*;
use crate::{
    PullRequestState, WriteProblem,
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

/// Counts how often the rest of the app hears of a change.
fn heard(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> Rc<Cell<usize>> {
    let heard = Rc::new(Cell::new(0));
    let count = heard.clone();
    cx.update(|cx| {
        cx.subscribe(pull, move |_, _: &StateChanged, _| {
            count.set(count.get() + 1)
        })
        .detach()
    });
    heard
}

#[gpui::test]
fn a_refused_change_shows_what_someone_else_did(cx: &mut TestAppContext) {
    let (forge, pull) = read(cx);
    let heard = heard(&pull, cx);
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    forge.change_state(&id, StateChange::Close).unwrap();
    pull.update(cx, |pull, cx| {
        pull.change_state(StateChange::ConvertToDraft, cx)
    });
    cx.run_until_parked();
    pull.read_with(cx, |pull, _| {
        assert_eq!(pull.known().pull().state, PullRequestState::Closed);
        assert!(pull.changing().is_none());
    });
    assert_eq!(heard.get(), 1);
}

#[gpui::test]
fn a_change_that_s_only_found_later_is_heard_of_too(cx: &mut TestAppContext) {
    let (forge, pull) = read(cx);
    let heard = heard(&pull, cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.fail_reads(Some(ForgeProblem::Offline));
    assert_eq!(close(&pull, cx), PullRequestState::Open);
    assert_eq!(heard.get(), 0);

    forge.fail_reads(None);
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    pull.read_with(cx, |pull, _| {
        assert_eq!(pull.known().pull().state, PullRequestState::Closed);
        assert!(pull.changing().is_none());
    });
    assert_eq!(heard.get(), 1);
}
