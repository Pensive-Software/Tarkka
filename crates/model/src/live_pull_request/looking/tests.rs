use std::sync::Arc;

use gpui::{Entity, TestAppContext};

use super::*;
use crate::{
    ForgeBackend as _, MergeQueue, Notices, PullRequest, PullRequestSummary, PullRequests,
    QueuePlace, StateChange, TokenSource, clock,
    fixtures::{FakeForge, FakeGit, reading::everyday_on_forge},
};

/// Whether a change that someone else made is heard of after `looks` that told nothing. The page closes
/// before that change, unless it `stays`.
fn hears_of_a_change_after(looks: usize, stays: bool, cx: &mut TestAppContext) -> bool {
    let git = FakeGit::default();
    let (summary, forge, pull) = cx.update(|cx| {
        let unknown = |full: &mut crate::PullRequest| full.mergeable = Some(Mergeable::Unknown);
        everyday_on_forge(&git, unknown, cx)
    });
    let page = pull.update(cx, |pull, _| pull.on_page());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    for _ in 0..looks {
        cx.executor().advance_clock(LOOK_AGAIN_AFTER);
        cx.run_until_parked();
    }
    let page = stays.then_some(page);
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&summary.id, draft).unwrap();
    cx.executor().advance_clock(LOOK_AGAIN_AFTER);
    cx.run_until_parked();
    drop(page);
    pull.read_with(cx, |pull, _| pull.known().pull().draft)
}

#[gpui::test]
fn it_looks_again_until_the_forge_knows_but_not_forever(cx: &mut TestAppContext) {
    assert!(hears_of_a_change_after(MOST_LOOKS - 1, true, cx));
    assert!(!hears_of_a_change_after(MOST_LOOKS, true, cx));
}

#[gpui::test]
fn it_stops_looking_once_no_page_shows_it(cx: &mut TestAppContext) {
    assert!(!hears_of_a_change_after(0, false, cx));
}

/// Has it in the merge queue. The person added it when it's `mine`.
fn queued(
    mine: bool,
    cx: &mut TestAppContext,
) -> (PullRequestSummary, Arc<FakeForge>, Entity<LivePullRequest>) {
    let git = FakeGit::default();
    let queued = move |full: &mut PullRequest| {
        full.mergeable = None;
        full.queue = Some(MergeQueue {
            place: Some(QueuePlace {
                mine,
                ..QueuePlace::default()
            }),
            ..MergeQueue::default()
        });
    };
    cx.update(|cx| everyday_on_forge(&git, queued, cx))
}

fn follow(cx: &mut TestAppContext) {
    cx.executor().advance_clock(FOLLOW_QUEUE_EVERY);
    cx.run_until_parked();
}

fn is_out(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> bool {
    pull.read_with(cx, |pull, _| {
        pull.known().full().unwrap().queued().is_none()
    })
}

/// Whether it's heard of within a minute that it left the merge queue, after a read in that minute
/// that failed. The person added it when it's `mine`.
fn hears_that_it_left(mine: bool, on_page: bool, cx: &mut TestAppContext) -> bool {
    let (summary, forge, pull) = queued(mine, cx);
    let page = pull.update(cx, |pull, _| pull.on_page());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    let _page = on_page.then_some(page);
    forge.fail_reads(Some(ForgeProblem::Offline));
    follow(cx);
    forge.fail_reads(None);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    follow(cx);
    is_out(&pull, cx)
}

#[gpui::test]
fn one_in_the_queue_is_followed_while_a_page_shows_it_or_the_person_waits_for_it(
    cx: &mut TestAppContext,
) {
    assert!(hears_that_it_left(false, true, cx));
    assert!(hears_that_it_left(true, false, cx));
    assert!(!hears_that_it_left(false, false, cx));
}

/// How often it's asked in half an hour in which each read fails with `problem`.
fn asks_despite(
    problem: ForgeProblem,
    forge: &FakeForge,
    pull: &Entity<LivePullRequest>,
    cx: &mut TestAppContext,
) -> usize {
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    forge.fail_reads(Some(problem));
    let before = forge.reads();
    for _ in 0..30 {
        follow(cx);
    }
    forge.fail_reads(None);
    forge.reads() - before
}

#[gpui::test]
fn it_waits_out_a_limit(cx: &mut TestAppContext) {
    let (summary, forge, pull) = queued(true, cx);
    let hour = Duration::from_secs(60 * 60);
    let until = clock::now() + hour;
    let limited = ForgeProblem::RateLimited { until, me: None };
    assert_eq!(asks_despite(limited, &forge, &pull, cx), 1);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    cx.executor().advance_clock(hour);
    cx.run_until_parked();
    assert!(is_out(&pull, cx));
}

#[gpui::test]
fn it_asks_no_more_once_the_token_is_refused(cx: &mut TestAppContext) {
    let (_, forge, pull) = queued(true, cx);
    let token = TokenSource::Cli;
    let asks = asks_despite(ForgeProblem::Refused { token }, &forge, &pull, cx);
    assert_eq!(asks, 1);
}

#[gpui::test]
fn it_looks_on_after_an_answer_it_can_t_read(cx: &mut TestAppContext) {
    let (summary, forge, pull) = queued(true, cx);
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    let serve = |open| {
        forge.serve(PullRequests {
            me: "vera".into(),
            open,
            unread: Default::default(),
        })
    };
    serve(Vec::new());
    follow(cx);
    serve(vec![summary.clone()]);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    follow(cx);
    assert!(is_out(&pull, cx));
}

#[gpui::test]
fn a_failure_is_only_told_again_once_it_worked_or_fails_another_way(cx: &mut TestAppContext) {
    let (_, forge, pull) = queued(true, cx);
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    let notices = cx.update(Notices::global);
    let told = |cx: &mut TestAppContext| {
        follow(cx);
        let told = notices.read_with(cx, |notices, _| notices.held().len());
        notices.update(cx, |notices, cx| notices.clear(cx));
        told
    };
    forge.fail_reads(Some(ForgeProblem::Offline));
    assert_eq!([told(cx), told(cx), told(cx)], [1, 0, 0]);
    forge.fail_reads(None);
    assert_eq!(told(cx), 0);
    forge.fail_reads(Some(ForgeProblem::Offline));
    assert_eq!(told(cx), 1);
    // It stops looking after this one.
    let token = TokenSource::Cli;
    forge.fail_reads(Some(ForgeProblem::Refused { token }));
    assert_eq!(told(cx), 1);
}

/// Read on a page, while the forge works out whether it conflicts.
fn unknown_with_queue(
    cx: &mut TestAppContext,
) -> (Arc<FakeForge>, Entity<LivePullRequest>, OnPage) {
    let git = FakeGit::default();
    let unknown = |full: &mut PullRequest| {
        full.mergeable = Some(Mergeable::Unknown);
        full.queue = Some(MergeQueue::default());
    };
    let (_, forge, pull) = cx.update(|cx| everyday_on_forge(&git, unknown, cx));
    let page = pull.update(cx, |pull, _| pull.on_page());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    (forge, pull, page)
}

#[gpui::test]
fn it_looks_again_whether_it_can_merge_once_it_left_the_queue(cx: &mut TestAppContext) {
    let (forge, pull, _page) = unknown_with_queue(cx);
    for _ in 0..MOST_LOOKS {
        cx.executor().advance_clock(LOOK_AGAIN_AFTER);
        cx.run_until_parked();
    }
    pull.update(cx, |pull, cx| {
        let plan = pull.known().full().unwrap();
        pull.enqueue(plan.merge_plan(pull.head().to_owned()), cx)
    });
    cx.run_until_parked();
    assert!(!is_out(&pull, cx));
    // What it reads right after it left doesn't arrive.
    forge.fail_reads(Some(ForgeProblem::Offline));
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    forge.fail_reads(None);
    cx.executor().advance_clock(SAVE_AGAIN_AFTER);
    cx.run_until_parked();
    let mergeable = pull.read_with(cx, |pull, _| pull.known().full().unwrap().mergeable);
    assert_eq!(mergeable, Some(Mergeable::Ready));
}

#[gpui::test]
fn a_look_from_before_it_was_added_doesn_t_end_the_wait_for_its_place(cx: &mut TestAppContext) {
    let (_, pull, page) = unknown_with_queue(cx);
    pull.update(cx, |pull, cx| {
        let now = cx.background_executor().now();
        pull.looking.expect_place(true, now)
    });
    drop(page);
    cx.executor().advance_clock(LOOK_AGAIN_AFTER);
    cx.run_until_parked();
    assert!(!is_out(&pull, cx));
}
