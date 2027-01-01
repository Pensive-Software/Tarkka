use std::{cell::Cell, sync::Arc, time::Duration};

use gpui::{Entity, SharedString, TestAppContext};

use super::*;
use crate::{
    Detail, DropReason, PullRequestState, Severity, WriteProblem,
    fixtures::{FakeForge, FakeGit, reading::everyday_on_forge},
};

fn read_pull_request(cx: &mut TestAppContext) -> (Arc<FakeForge>, Entity<LivePullRequest>) {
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
fn closing_succeeds_when_only_the_answer_is_lost(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    assert_eq!(close(&pull, cx), PullRequestState::Closed);
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_none()));
}

#[gpui::test]
fn closing_fails_when_the_request_is_lost_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request(cx);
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

/// Counts how often the rest of the app is told of a change.
fn count_announced(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> Rc<Cell<usize>> {
    let announced = Rc::new(Cell::new(0));
    let count = announced.clone();
    cx.update(|cx| {
        cx.subscribe(pull, move |_, _: &StateChanged, _| {
            count.set(count.get() + 1)
        })
        .detach()
    });
    announced
}

#[gpui::test]
fn a_refused_change_shows_what_someone_else_did(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request(cx);
    let announced = count_announced(&pull, cx);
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
    assert_eq!(announced.get(), 1);
}

#[gpui::test]
fn a_change_found_by_a_later_read_is_announced(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request(cx);
    let announced = count_announced(&pull, cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.fail_reads(Some(ForgeProblem::Offline));
    assert_eq!(close(&pull, cx), PullRequestState::Open);
    assert_eq!(announced.get(), 0);

    forge.fail_reads(None);
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    pull.read_with(cx, |pull, _| {
        assert_eq!(pull.known().pull().state, PullRequestState::Closed);
        assert!(pull.changing().is_none());
    });
    assert_eq!(announced.get(), 1);
}

/// The same as [`read_pull_request`], where it goes through a merge queue that it once conflicted in.
fn read_pull_request_with_queue(
    cx: &mut TestAppContext,
) -> (Arc<FakeForge>, Entity<LivePullRequest>) {
    let (forge, pull) = read_pull_request(cx);
    pull.read_with(cx, |pull, _| {
        let number = pull.known().pull().number;
        forge.add_queue(pull.repository(), number);
        let full = forge.pull_request(pull.repository(), number).unwrap();
        let plan = full.merge_plan(full.pull.head_commit.clone());
        forge.enqueue(pull.repository(), &plan).unwrap();
        forge.drop_from_queue(number, DropReason::Conflicts);
    });
    read_again(&pull, cx);
    (forge, pull)
}

fn read_again(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) {
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
}

fn enqueue_commit(pull: &Entity<LivePullRequest>, commit: String, cx: &mut TestAppContext) {
    pull.update(cx, |pull, cx| {
        let plan = pull.known().full().unwrap().merge_plan(commit);
        pull.enqueue(plan, cx)
    });
    cx.run_until_parked();
}

fn enqueue_and_check(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) {
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    enqueue_commit(pull, commit, cx);
    pull.read_with(cx, |pull, _| {
        assert!(pull.known().full().unwrap().queued().is_some());
        assert!(pull.changing().is_none());
    });
}

fn wait(seconds: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

fn is_queued(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> bool {
    pull.read_with(cx, |pull, _| {
        pull.known().full().unwrap().queued().is_some()
    })
}

/// The severity and the title of each toast about a drop, and what it says of it.
fn toasts(cx: &mut TestAppContext) -> Vec<(Severity, SharedString, Option<Detail>)> {
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| {
        let toasts = notices.toasts().iter();
        let toasts = toasts.filter(|(_, it)| it.title.contains("dropped"));
        let toasts = toasts.map(|(_, it)| (it.severity, it.title.clone(), it.detail.clone()));
        toasts.collect()
    })
}

#[gpui::test]
fn a_drop_for_failed_checks_shows_one_error_toast(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    enqueue_and_check(&pull, cx);
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    enqueue_and_check(&pull, cx);
    assert_eq!(toasts(cx), []);

    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    read_again(&pull, cx);
    read_again(&pull, cx);
    let title = format!("#{number} was dropped from the merge queue");
    let expected = (
        Severity::Error,
        title.into(),
        DropReason::ChecksFailed.words().map(Into::into),
    );
    assert_eq!(toasts(cx), [expected]);
}

fn make_draft_elsewhere(forge: &FakeForge, pull: &Entity<LivePullRequest>, cx: &TestAppContext) {
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&id, draft).unwrap();
}

#[gpui::test]
fn a_drop_of_a_queued_draft_shows_a_toast(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    enqueue_and_check(&pull, cx);
    make_draft_elsewhere(&forge, &pull, cx);
    read_again(&pull, cx);
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    read_again(&pull, cx);
    assert_eq!(toasts(cx).len(), 1);
}

#[gpui::test]
fn a_draft_made_elsewhere_keeps_a_place_that_shows_late(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(2);
    enqueue_and_check(&pull, cx);
    make_draft_elsewhere(&forge, &pull, cx);
    wait(3, cx);
    assert!(pull.read_with(cx, |pull, _| pull.known().pull().draft));
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn marking_as_ready_keeps_a_place_that_shows_late(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(3);
    enqueue_and_check(&pull, cx);
    make_draft_elsewhere(&forge, &pull, cx);
    wait(3, cx);
    let ready = StateChange::MarkReady;
    pull.update(cx, |pull, cx| pull.change_state(ready, cx));
    cx.run_until_parked();
    assert!(!pull.read_with(cx, |pull, _| pull.known().pull().draft));
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn converting_to_draft_keeps_waiting_for_a_late_place(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(2);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    enqueue_commit(&pull, commit, cx);
    forge.fail_writes(None);
    let draft = StateChange::ConvertToDraft;
    pull.update(cx, |pull, cx| pull.change_state(draft, cx));
    cx.run_until_parked();
    assert!(!is_queued(&pull, cx));
    wait(3, cx);
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn converting_to_draft_succeeds_when_someone_else_just_did(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request(cx);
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
fn converting_to_draft_fails_when_the_request_is_lost_and_someone_queued_it(
    cx: &mut TestAppContext,
) {
    let (forge, pull) = read_pull_request_with_queue(cx);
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
fn merging_and_enqueueing_fail_when_someone_else_closed_it_or_made_it_a_draft(
    cx: &mut TestAppContext,
) {
    let merges = [Asked::Merge(MergeMethod::Squash), Asked::Enqueue];
    let changes = [StateChange::ConvertToDraft, StateChange::Close];
    for (asked, change) in merges
        .into_iter()
        .flat_map(|it| changes.map(|change| (it, change)))
    {
        let (forge, pull) = read_pull_request_with_queue(cx);
        let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
        forge.change_state(&id, change).unwrap();
        let refuse = |_: &dyn ForgeBackend| Err(anyhow::anyhow!("it can't merge"));
        pull.update(cx, |pull, cx| pull.ask(asked, refuse, cx));
        cx.run_until_parked();
        assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
    }
}

#[gpui::test]
fn marking_a_queued_draft_as_ready_keeps_its_place(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    enqueue_and_check(&pull, cx);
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
fn a_drop_shows_no_toast_when_someone_else_queued_it(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    let queued = |full: &mut PullRequest| {
        full.enqueue();
        let place = full.queue.as_mut().unwrap().place.as_mut();
        place.unwrap().mine = false;
    };
    let (summary, forge, pull) = cx.update(|cx| everyday_on_forge(&git, queued, cx));
    read_again(&pull, cx);
    forge.drop_from_queue(summary.number, DropReason::ChecksFailed);
    read_again(&pull, cx);
    pull.read_with(cx, |pull, _| {
        let queue = pull.known().full().unwrap().queue.as_ref();
        assert!(queue.unwrap().dropped.is_some());
    });
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn enqueueing_again_shows_no_toast_for_the_previous_drop(cx: &mut TestAppContext) {
    let (_, pull) = read_pull_request_with_queue(cx);
    pull.update(cx, |pull, cx| pull.did(Asked::Enqueue, None, cx));
    cx.run_until_parked();
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn enqueueing_succeeds_when_only_the_answer_is_lost(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    enqueue_and_check(&pull, cx);
}

#[gpui::test]
fn enqueueing_shows_the_place_when_the_read_after_it_fails(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.fail_reads(Some(ForgeProblem::Offline));
    let added = |_: &dyn ForgeBackend| Ok(None);
    pull.update(cx, |pull, cx| pull.ask(Asked::Enqueue, added, cx));
    cx.run_until_parked();
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn a_drop_shows_a_toast_when_the_read_after_enqueueing_failed(cx: &mut TestAppContext) {
    for answers in [true, false] {
        let (forge, pull) = read_pull_request_with_queue(cx);
        let before = toasts(cx).len();
        let number = pull.read_with(cx, |pull, _| {
            let full = pull.known().full().unwrap();
            let plan = full.merge_plan(full.pull.head_commit.clone());
            forge.enqueue(pull.repository(), &plan).unwrap();
            plan.number
        });
        forge.fail_reads(Some(ForgeProblem::Offline));
        let answer = move |_: &dyn ForgeBackend| match answers {
            true => Ok(None),
            false => Err(WriteProblem::Unanswered.into()),
        };
        pull.update(cx, |pull, cx| pull.ask(Asked::Enqueue, answer, cx));
        cx.run_until_parked();
        forge.fail_reads(None);
        forge.drop_from_queue(number, DropReason::ChecksFailed);
        wait(60, cx);
        assert_eq!(toasts(cx).len(), before + 1);
    }
}

#[gpui::test]
fn a_late_place_shows_as_queued_meanwhile_and_its_drop_shows_a_toast(cx: &mut TestAppContext) {
    for late in [1, 4] {
        let (forge, pull) = read_pull_request_with_queue(cx);
        let before = toasts(cx).len();
        forge.show_queue_late(late);
        enqueue_and_check(&pull, cx);
        for seconds in [3, 3, 3, 51] {
            wait(seconds, cx);
            assert!(is_queued(&pull, cx));
        }
        let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
        forge.drop_from_queue(number, DropReason::ChecksFailed);
        wait(60, cx);
        assert_eq!(toasts(cx).len(), before + 1, "{late} reads late");
    }
}

#[gpui::test]
fn a_place_that_never_shows_is_given_up_after_a_minute(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(usize::MAX);
    enqueue_and_check(&pull, cx);
    for seconds in [3, 3, 3, 51] {
        assert!(is_queued(&pull, cx));
        wait(seconds, cx);
    }
    assert!(!is_queued(&pull, cx));
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn a_drop_before_the_place_showed_shows_a_toast(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(1);
    enqueue_and_check(&pull, cx);
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    wait(3, cx);
    assert!(!is_queued(&pull, cx));
    assert_eq!(toasts(cx).len(), 1);
}

#[gpui::test]
fn leaving_the_queue_works_before_the_place_shows(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(1);
    enqueue_and_check(&pull, cx);
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    assert!(!is_queued(&pull, cx));
}

#[gpui::test]
fn a_drop_because_someone_else_closed_it_shows_a_warning_toast(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    enqueue_and_check(&pull, cx);
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    forge.change_state(&id, StateChange::Close).unwrap();
    read_again(&pull, cx);
    assert!(!is_queued(&pull, cx));
    let severities: Vec<_> = toasts(cx).iter().map(|(severity, ..)| *severity).collect();
    assert_eq!(severities, [Severity::Warning]);
}

#[gpui::test]
fn a_drop_because_the_person_closed_it_shows_no_toast(cx: &mut TestAppContext) {
    for lost in [None, Some(WriteProblem::Unanswered)] {
        let (forge, pull) = read_pull_request_with_queue(cx);
        enqueue_and_check(&pull, cx);
        forge.fail_writes(lost);
        assert_eq!(close(&pull, cx), PullRequestState::Closed);
        assert!(!is_queued(&pull, cx));
        assert_eq!(toasts(cx), []);
    }
}

#[gpui::test]
fn a_drop_because_it_merged_shows_no_toast(cx: &mut TestAppContext) {
    let (_, pull) = read_pull_request_with_queue(cx);
    let mut merged = pull.read_with(cx, |pull, _| {
        PullRequest::clone(pull.known().full().unwrap())
    });
    enqueue_and_check(&pull, cx);
    merged.pull.state = PullRequestState::Merged;
    merged.queue.as_mut().unwrap().dropped = Some(Dropped {
        at: clock::now(),
        why: DropReason::Other,
    });
    pull.update(cx, |pull, cx| pull.toast_drop(&merged, cx));
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn a_change_that_no_longer_applies_counts_as_done(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    enqueue_and_check(&pull, cx);
    forge.drop_from_queue(number, DropReason::TakenOut("noor".into()));
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_none()));
}

#[gpui::test]
fn forgetting_newer_commits_clears_the_failed_enqueue(cx: &mut TestAppContext) {
    let (_, pull) = read_pull_request_with_queue(cx);
    enqueue_commit(&pull, "an older one".into(), cx);
    let failed = |cx: &mut TestAppContext| pull.read_with(cx, |pull, _| pull.changing().is_some());
    assert!(failed(cx));
    pull.update(cx, |pull, cx| pull.forget_newer_commits(cx));
    assert!(!failed(cx));
}

/// Asks to take it out of the queue, which the forge never gets.
fn leave_queue_but_lose_the_request(
    forge: &FakeForge,
    pull: &Entity<LivePullRequest>,
    cx: &mut TestAppContext,
) {
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.lose_writes();
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn leaving_the_queue_stays_failed_until_the_drop_shows(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(3);
    enqueue_and_check(&pull, cx);
    leave_queue_but_lose_the_request(&forge, &pull, cx);
    let failed = |cx: &mut TestAppContext| pull.read_with(cx, |pull, _| pull.changing().is_some());
    assert!(is_queued(&pull, cx) && failed(cx));
    wait(3, cx);
    assert!(is_queued(&pull, cx) && failed(cx));

    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    wait(60, cx);
    assert!(!is_queued(&pull, cx) && !failed(cx));
    assert_eq!(toasts(cx).len(), 1);
}

/// How many toasts a drop shows when the answer to enqueueing got lost. The place in the queue shows
/// after `late` reads, and the drop comes `after` those waits, in seconds.
fn drop_toasts_after_an_unanswered_enqueue(
    late: usize,
    after: &[u64],
    cx: &mut TestAppContext,
) -> usize {
    let (forge, pull) = read_pull_request_with_queue(cx);
    let before = toasts(cx).len();
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.show_queue_late(late);
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    enqueue_commit(&pull, commit, cx);
    assert!(!is_queued(&pull, cx), "it may never have been added");
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
    for &seconds in after {
        wait(seconds, cx);
    }
    if !after.is_empty() {
        assert!(is_queued(&pull, cx));
        assert!(pull.read_with(cx, |pull, _| pull.changing().is_none()));
    }
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    wait(60, cx);
    toasts(cx).len() - before
}

#[gpui::test]
fn a_drop_after_an_unanswered_enqueue_shows_one_toast(cx: &mut TestAppContext) {
    assert_eq!(drop_toasts_after_an_unanswered_enqueue(1, &[3], cx), 1);
    assert_eq!(
        drop_toasts_after_an_unanswered_enqueue(4, &[3, 3, 3, 51], cx),
        1
    );
    assert_eq!(drop_toasts_after_an_unanswered_enqueue(1, &[], cx), 1);
}

#[gpui::test]
fn rereading_stops_a_minute_after_a_lost_enqueue(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.lose_writes();
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    enqueue_commit(&pull, commit, cx);
    for seconds in [3, 3, 3, 51] {
        wait(seconds, cx);
    }
    let reads = forge.reads();
    wait(60 * 60, cx);
    assert_eq!(forge.reads(), reads);
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
}

#[gpui::test]
fn an_extra_read_keeps_waiting_for_a_late_place(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(5);
    enqueue_and_check(&pull, cx);
    for seconds in [3, 3, 3, 1] {
        wait(seconds, cx);
    }
    read_again(&pull, cx);
    assert!(is_queued(&pull, cx));
    wait(50, cx);
    let place = pull.read_with(cx, |pull, _| pull.known().full().unwrap().queued());
    assert_eq!(place.unwrap().position, Some(1), "the forge shows it");
}

#[gpui::test]
fn leaving_the_queue_long_after_enqueueing_fails_when_the_request_is_lost(cx: &mut TestAppContext) {
    let (forge, pull) = read_pull_request_with_queue(cx);
    forge.show_queue_late(5);
    enqueue_and_check(&pull, cx);
    for seconds in [3, 3, 3, 1] {
        wait(seconds, cx);
    }
    leave_queue_but_lose_the_request(&forge, &pull, cx);
    assert!(is_queued(&pull, cx));
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
}
