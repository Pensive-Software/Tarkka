use std::sync::Arc;

use gpui::{Entity, TestAppContext};

use super::*;
use crate::{
    ForgeBackend as _, MergeQueue, Notices, PullRequest, PullRequestSummary, PullRequests,
    QueuePlace, StateChange, TokenSource, clock,
    fixtures::{FakeForge, FakeGit, reading::everyday_on_forge},
};

/// Whether a change that someone else made is found after `rereads` that found nothing. The page closes
/// before that change, unless `page_stays`.
fn finds_a_change_after(rereads: usize, page_stays: bool, cx: &mut TestAppContext) -> bool {
    let git = FakeGit::default();
    let (summary, forge, pull) = cx.update(|cx| {
        let unknown = |full: &mut crate::PullRequest| full.mergeable = Some(Mergeable::Unknown);
        everyday_on_forge(&git, unknown, cx)
    });
    let page = pull.update(cx, |pull, _| pull.page_opened());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    for _ in 0..rereads {
        cx.executor().advance_clock(REREAD_AFTER);
        cx.run_until_parked();
    }
    let page = page_stays.then_some(page);
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&summary.id, draft).unwrap();
    cx.executor().advance_clock(REREAD_AFTER);
    cx.run_until_parked();
    drop(page);
    pull.read_with(cx, |pull, _| pull.known().pull().draft)
}

#[gpui::test]
fn rereading_for_an_unknown_mergeable_stops_at_the_limit(cx: &mut TestAppContext) {
    assert!(finds_a_change_after(MOST_REREADS - 1, true, cx));
    assert!(!finds_a_change_after(MOST_REREADS, true, cx));
}

#[gpui::test]
fn rereading_stops_once_the_page_closes(cx: &mut TestAppContext) {
    assert!(!finds_a_change_after(0, false, cx));
}

/// A pull request in the merge queue, not read yet. The person added it when it's `mine`.
fn queued_pull_request(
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

fn wait_for_queue_reread(cx: &mut TestAppContext) {
    cx.executor().advance_clock(REREAD_QUEUED_EVERY);
    cx.run_until_parked();
}

fn is_queued(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> bool {
    pull.read_with(cx, |pull, _| {
        pull.known().full().unwrap().queued().is_some()
    })
}

/// Whether a read finds that it left the merge queue, after one that failed. The person added it when
/// it's `mine`. The page closes before both reads, unless `page_stays`.
fn finds_that_it_left_the_queue(mine: bool, page_stays: bool, cx: &mut TestAppContext) -> bool {
    let (summary, forge, pull) = queued_pull_request(mine, cx);
    let page = pull.update(cx, |pull, _| pull.page_opened());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    let _page = page_stays.then_some(page);
    forge.fail_reads(Some(ForgeProblem::Offline));
    wait_for_queue_reread(cx);
    forge.fail_reads(None);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    wait_for_queue_reread(cx);
    !is_queued(&pull, cx)
}

#[gpui::test]
fn a_queued_pull_request_is_reread_while_a_page_is_open_or_the_person_queued_it(
    cx: &mut TestAppContext,
) {
    assert!(finds_that_it_left_the_queue(false, true, cx));
    assert!(finds_that_it_left_the_queue(true, false, cx));
    assert!(!finds_that_it_left_the_queue(false, false, cx));
}

/// How often it's read in half an hour in which each read fails with `problem`.
fn reads_while_failing(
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
        wait_for_queue_reread(cx);
    }
    forge.fail_reads(None);
    forge.reads() - before
}

#[gpui::test]
fn rereading_waits_until_the_rate_limit_ends(cx: &mut TestAppContext) {
    let (summary, forge, pull) = queued_pull_request(true, cx);
    let hour = Duration::from_secs(60 * 60);
    let until = clock::now() + hour;
    let limited = ForgeProblem::RateLimited { until, me: None };
    assert_eq!(reads_while_failing(limited, &forge, &pull, cx), 1);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    cx.executor().advance_clock(hour);
    cx.run_until_parked();
    assert!(!is_queued(&pull, cx));
}

#[gpui::test]
fn rereading_stops_when_the_token_is_refused(cx: &mut TestAppContext) {
    let (_, forge, pull) = queued_pull_request(true, cx);
    let token = TokenSource::Cli;
    let reads = reads_while_failing(ForgeProblem::Refused { token }, &forge, &pull, cx);
    assert_eq!(reads, 1);
}

#[gpui::test]
fn rereading_continues_after_an_unexpected_error(cx: &mut TestAppContext) {
    let (summary, forge, pull) = queued_pull_request(true, cx);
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
    wait_for_queue_reread(cx);
    serve(vec![summary.clone()]);
    let leave = StateChange::LeaveQueue;
    forge.change_state(&summary.id, leave).unwrap();
    wait_for_queue_reread(cx);
    assert!(!is_queued(&pull, cx));
}

#[gpui::test]
fn a_failure_gives_one_notice_until_a_read_works_or_fails_differently(cx: &mut TestAppContext) {
    let (_, forge, pull) = queued_pull_request(true, cx);
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    let notices = cx.update(Notices::global);
    let reread_and_count_notices = |cx: &mut TestAppContext| {
        wait_for_queue_reread(cx);
        let count = notices.read_with(cx, |notices, _| notices.held().len());
        notices.update(cx, |notices, cx| notices.clear(cx));
        count
    };
    forge.fail_reads(Some(ForgeProblem::Offline));
    assert_eq!(
        [
            reread_and_count_notices(cx),
            reread_and_count_notices(cx),
            reread_and_count_notices(cx)
        ],
        [1, 0, 0]
    );
    forge.fail_reads(None);
    assert_eq!(reread_and_count_notices(cx), 0);
    forge.fail_reads(Some(ForgeProblem::Offline));
    assert_eq!(reread_and_count_notices(cx), 1);
    // It isn't read again after this one.
    let token = TokenSource::Cli;
    forge.fail_reads(Some(ForgeProblem::Refused { token }));
    assert_eq!(reread_and_count_notices(cx), 1);
}

/// Read on a page, while the forge works out whether it conflicts. It isn't in the merge queue that its
/// branch has.
fn read_with_unknown_mergeable(
    cx: &mut TestAppContext,
) -> (Arc<FakeForge>, Entity<LivePullRequest>, OpenPage) {
    let git = FakeGit::default();
    let unknown = |full: &mut PullRequest| {
        full.mergeable = Some(Mergeable::Unknown);
        full.queue = Some(MergeQueue::default());
    };
    let (_, forge, pull) = cx.update(|cx| everyday_on_forge(&git, unknown, cx));
    let page = pull.update(cx, |pull, _| pull.page_opened());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    (forge, pull, page)
}

#[gpui::test]
fn leaving_the_queue_restarts_rereading_for_an_unknown_mergeable(cx: &mut TestAppContext) {
    let (forge, pull, _page) = read_with_unknown_mergeable(cx);
    for _ in 0..MOST_REREADS {
        cx.executor().advance_clock(REREAD_AFTER);
        cx.run_until_parked();
    }
    pull.update(cx, |pull, cx| {
        let plan = pull.known().full().unwrap();
        pull.enqueue(plan.merge_plan(pull.head().to_owned()), cx)
    });
    cx.run_until_parked();
    assert!(is_queued(&pull, cx));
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
fn a_reread_planned_before_enqueueing_still_runs_after_the_page_closes(cx: &mut TestAppContext) {
    let (_, pull, page) = read_with_unknown_mergeable(cx);
    pull.update(cx, |pull, cx| {
        let now = cx.background_executor().now();
        pull.rereading.expect_place(true, now)
    });
    drop(page);
    cx.executor().advance_clock(REREAD_AFTER);
    cx.run_until_parked();
    assert!(is_queued(&pull, cx));
}
