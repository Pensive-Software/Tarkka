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

/// The same as [`read`], where it goes through a merge queue.
fn read_with_queue(cx: &mut TestAppContext) -> (Arc<FakeForge>, Entity<LivePullRequest>) {
    let (forge, pull) = read(cx);
    pull.read_with(cx, |pull, _| {
        forge.add_queue(pull.repository(), pull.known().pull().number);
    });
    read_again(&pull, cx);
    (forge, pull)
}

fn read_again(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) {
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
}

fn ask_to_enqueue(pull: &Entity<LivePullRequest>, commit: String, cx: &mut TestAppContext) {
    pull.update(cx, |pull, cx| {
        let plan = pull.known().full().unwrap().merge_plan(commit);
        pull.enqueue(plan, cx)
    });
    cx.run_until_parked();
}

fn enqueue(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) {
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    ask_to_enqueue(pull, commit, cx);
    pull.read_with(cx, |pull, _| {
        assert!(pull.known().full().unwrap().queued().is_some());
        assert!(pull.changing().is_none());
    });
}

fn is_queued(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> bool {
    pull.read_with(cx, |pull, _| {
        pull.known().full().unwrap().queued().is_some()
    })
}

fn make_draft_elsewhere(forge: &FakeForge, pull: &Entity<LivePullRequest>, cx: &TestAppContext) {
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&id, draft).unwrap();
}

#[gpui::test]
fn making_it_the_draft_that_someone_else_just_made_it_doesn_t_fail(cx: &mut TestAppContext) {
    let (forge, pull) = read(cx);
    make_draft_elsewhere(&forge, &pull, cx);
    let draft = StateChange::ConvertToDraft;
    pull.update(cx, |pull, cx| pull.change_state(draft, cx));
    cx.run_until_parked();
    pull.read_with(cx, |pull, _| {
        assert!(pull.known().pull().draft);
        assert!(pull.changing().is_none());
    });
}

#[gpui::test]
fn a_draft_that_someone_queued_meanwhile_isn_t_one(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    pull.read_with(cx, |pull, _| {
        let plan = pull.known().full().unwrap().merge_plan(pull.head().into());
        forge.enqueue(pull.repository(), &plan).unwrap();
    });
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.lose_writes();
    let draft = StateChange::ConvertToDraft;
    pull.update(cx, |pull, cx| pull.change_state(draft, cx));
    cx.run_until_parked();
    assert!(is_queued(&pull, cx));
    let failed = |pull: &LivePullRequest| pull.changing().is_some_and(|it| it.failed.is_some());
    assert!(pull.read_with(cx, |pull, _| failed(pull)));
}

#[gpui::test]
fn one_made_a_draft_meanwhile_isn_t_merged_or_queued(cx: &mut TestAppContext) {
    for asked in [Asked::Merge(MergeMethod::Squash), Asked::Enqueue] {
        let (forge, pull) = read_with_queue(cx);
        make_draft_elsewhere(&forge, &pull, cx);
        let refuse = |_: &dyn ForgeBackend| Err(anyhow::anyhow!("it's a draft"));
        pull.update(cx, |pull, cx| pull.ask(asked, refuse, cx));
        cx.run_until_parked();
        assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
    }
}

#[gpui::test]
fn a_draft_marked_as_ready_in_the_queue_keeps_its_place(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    enqueue(&pull, cx);
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&id, draft).unwrap();
    read_again(&pull, cx);
    assert!(is_queued(&pull, cx));

    forge.fail_reads(Some(ForgeProblem::Offline));
    let ready = StateChange::MarkReady;
    pull.update(cx, |pull, cx| pull.change_state(ready, cx));
    cx.run_until_parked();
    assert!(!pull.read_with(cx, |pull, _| pull.known().pull().draft));
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn one_the_queue_took_without_an_answer_is_in_it(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    enqueue(&pull, cx);
}

#[gpui::test]
fn asking_for_what_someone_else_just_did_doesn_t_fail(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    let summary = pull.read_with(cx, |pull, _| pull.known().pull().clone());
    enqueue(&pull, cx);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_none()));

    forge.change_state(&summary.id, StateChange::Close).unwrap();
    ask_to_enqueue(&pull, summary.head_commit.clone(), cx);
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_none()));
    assert!(!is_queued(&pull, cx));
}

#[gpui::test]
fn why_newer_commits_kept_it_out_of_the_queue_can_be_forgotten(cx: &mut TestAppContext) {
    let (_, pull) = read_with_queue(cx);
    ask_to_enqueue(&pull, "an older one".into(), cx);
    let failed = |cx: &mut TestAppContext| pull.read_with(cx, |pull, _| pull.changing().is_some());
    assert!(failed(cx));
    pull.update(cx, |pull, cx| pull.forget_newer_commits(cx));
    assert!(!failed(cx));
}
