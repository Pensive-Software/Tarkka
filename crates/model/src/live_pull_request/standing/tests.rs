use std::{cell::Cell, sync::Arc, time::Duration};

use gpui::{Entity, SharedString, TestAppContext};

use super::*;
use crate::{
    Detail, DropReason, PullRequestState, WriteProblem,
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

/// The same as [`read`], where it goes through a merge queue that it once conflicted in.
fn read_with_queue(cx: &mut TestAppContext) -> (Arc<FakeForge>, Entity<LivePullRequest>) {
    let (forge, pull) = read(cx);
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

fn wait(seconds: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

fn is_queued(pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) -> bool {
    pull.read_with(cx, |pull, _| {
        pull.known().full().unwrap().queued().is_some()
    })
}

/// The title of each toast, and what it says of it.
fn toasts(cx: &mut TestAppContext) -> Vec<(SharedString, Option<Detail>)> {
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| {
        let toasts = notices.toasts().iter();
        let toasts = toasts.map(|(_, it)| (it.title.clone(), it.detail.clone()));
        toasts.collect()
    })
}

#[gpui::test]
fn one_the_person_queued_says_once_that_it_was_dropped(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    enqueue(&pull, cx);
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    enqueue(&pull, cx);
    assert_eq!(toasts(cx), []);

    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    read_again(&pull, cx);
    read_again(&pull, cx);
    let title = format!("#{number} was dropped from the merge queue");
    let told = (
        title.into(),
        DropReason::ChecksFailed.words().map(Into::into),
    );
    assert_eq!(toasts(cx), [told]);
}

/// The severity of the toast that says it was dropped because of `why`.
fn told_of(
    why: DropReason,
    forge: &FakeForge,
    pull: &Entity<LivePullRequest>,
    cx: &mut TestAppContext,
) -> Severity {
    enqueue(pull, cx);
    let before = toasts(cx).len();
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, why);
    read_again(pull, cx);
    assert_eq!(toasts(cx).len(), before + 1);
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| notices.toasts()[before].1.severity)
}

#[gpui::test]
fn a_drop_that_someone_meant_is_no_failure(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    for (why, severity) in [
        (DropReason::Closed, Severity::Warning),
        (DropReason::TakenOut("noor".into()), Severity::Warning),
        (DropReason::ChecksFailed, Severity::Error),
        (DropReason::Under, Severity::Error),
    ] {
        assert_eq!(told_of(why, &forge, &pull, cx), severity);
    }
}

fn make_draft_elsewhere(forge: &FakeForge, pull: &Entity<LivePullRequest>, cx: &TestAppContext) {
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&id, draft).unwrap();
}

#[gpui::test]
fn a_queued_draft_says_that_it_was_dropped_too(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    enqueue(&pull, cx);
    make_draft_elsewhere(&forge, &pull, cx);
    read_again(&pull, cx);
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    read_again(&pull, cx);
    assert_eq!(toasts(cx).len(), 1);
}

#[gpui::test]
fn one_made_a_draft_before_the_forge_showed_it_in_the_queue_is_in_it(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(2);
    enqueue(&pull, cx);
    make_draft_elsewhere(&forge, &pull, cx);
    wait(3, cx);
    assert!(pull.read_with(cx, |pull, _| pull.known().pull().draft));
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn marking_it_as_ready_leaves_a_place_that_shows_late(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(3);
    enqueue(&pull, cx);
    make_draft_elsewhere(&forge, &pull, cx);
    wait(3, cx);
    let ready = StateChange::MarkReady;
    pull.update(cx, |pull, cx| pull.change_state(ready, cx));
    cx.run_until_parked();
    assert!(!pull.read_with(cx, |pull, _| pull.known().pull().draft));
    assert!(is_queued(&pull, cx));
}

#[gpui::test]
fn making_it_a_draft_doesn_t_end_the_wait_for_its_place(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(2);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    ask_to_enqueue(&pull, commit, cx);
    forge.fail_writes(None);
    let draft = StateChange::ConvertToDraft;
    pull.update(cx, |pull, cx| pull.change_state(draft, cx));
    cx.run_until_parked();
    assert!(!is_queued(&pull, cx));
    wait(3, cx);
    assert!(is_queued(&pull, cx));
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
fn one_someone_else_queued_is_dropped_without_a_word(cx: &mut TestAppContext) {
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
fn a_forge_that_doesn_t_show_it_in_the_queue_yet_tells_nothing_of_the_last_time(
    cx: &mut TestAppContext,
) {
    let (_, pull) = read_with_queue(cx);
    pull.update(cx, |pull, cx| pull.did(Asked::Enqueue, None, cx));
    cx.run_until_parked();
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn one_the_queue_took_without_an_answer_is_in_it(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    enqueue(&pull, cx);
}

#[gpui::test]
fn one_that_couldn_t_be_read_after_it_was_added_still_tells_of_a_drop(cx: &mut TestAppContext) {
    for answers in [true, false] {
        let (forge, pull) = read_with_queue(cx);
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
fn one_the_forge_shows_late_in_the_queue_is_in_it_until_it_s_dropped(cx: &mut TestAppContext) {
    for late in [1, 4] {
        let (forge, pull) = read_with_queue(cx);
        let before = toasts(cx).len();
        forge.show_queue_late(late);
        enqueue(&pull, cx);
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
fn one_the_forge_never_shows_in_the_queue_isn_t_in_it_for_good(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(usize::MAX);
    enqueue(&pull, cx);
    for seconds in [3, 3, 3, 51] {
        assert!(is_queued(&pull, cx));
        wait(seconds, cx);
    }
    assert!(!is_queued(&pull, cx));
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn one_that_was_dropped_before_the_forge_showed_it_in_the_queue_is_told_of(
    cx: &mut TestAppContext,
) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(1);
    enqueue(&pull, cx);
    let number = pull.read_with(cx, |pull, _| pull.known().pull().number);
    forge.drop_from_queue(number, DropReason::ChecksFailed);
    wait(3, cx);
    assert!(!is_queued(&pull, cx));
    assert_eq!(toasts(cx).len(), 1);
}

#[gpui::test]
fn one_taken_out_before_the_forge_showed_it_in_the_queue_is_out(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(1);
    enqueue(&pull, cx);
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
    assert!(!is_queued(&pull, cx));
}

#[gpui::test]
fn one_that_someone_else_closed_tells_that_it_was_dropped(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    enqueue(&pull, cx);
    let id = pull.read_with(cx, |pull, _| pull.known().pull().id.clone());
    forge.change_state(&id, StateChange::Close).unwrap();
    read_again(&pull, cx);
    assert!(!is_queued(&pull, cx));
    assert_eq!(toasts(cx).len(), 1);
}

#[gpui::test]
fn one_the_person_closed_tells_of_no_drop(cx: &mut TestAppContext) {
    for lost in [None, Some(WriteProblem::Unanswered)] {
        let (forge, pull) = read_with_queue(cx);
        enqueue(&pull, cx);
        forge.fail_writes(lost);
        assert_eq!(close(&pull, cx), PullRequestState::Closed);
        assert!(!is_queued(&pull, cx));
        assert_eq!(toasts(cx), []);
    }
}

#[gpui::test]
fn one_that_merged_tells_of_no_drop(cx: &mut TestAppContext) {
    let (_, pull) = read_with_queue(cx);
    let mut merged = pull.read_with(cx, |pull, _| {
        PullRequest::clone(pull.known().full().unwrap())
    });
    enqueue(&pull, cx);
    merged.pull.state = PullRequestState::Merged;
    merged.queue.as_mut().unwrap().dropped = Some(Dropped {
        at: clock::now(),
        why: DropReason::Other,
    });
    pull.update(cx, |pull, cx| pull.tell_of_drop(&merged, cx));
    assert_eq!(toasts(cx), []);
}

#[gpui::test]
fn asking_for_what_someone_else_just_did_doesn_t_fail(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    let summary = pull.read_with(cx, |pull, _| pull.known().pull().clone());
    enqueue(&pull, cx);
    forge.drop_from_queue(summary.number, DropReason::TakenOut("noor".into()));
    let leave = StateChange::LeaveQueue;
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

/// Asks to take it out of the queue, which the forge never gets.
fn lose_leaving(forge: &FakeForge, pull: &Entity<LivePullRequest>, cx: &mut TestAppContext) {
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.lose_writes();
    let leave = StateChange::LeaveQueue;
    pull.update(cx, |pull, cx| pull.change_state(leave, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn leaving_that_failed_isn_t_done_while_the_forge_shows_no_place_yet(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(3);
    enqueue(&pull, cx);
    lose_leaving(&forge, &pull, cx);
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

/// The answer to adding it got lost, and its place shows after `late` reads. Drops it `after` that many
/// seconds.
fn drops_told_of_without_an_answer(late: usize, after: &[u64], cx: &mut TestAppContext) -> usize {
    let (forge, pull) = read_with_queue(cx);
    let before = toasts(cx).len();
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.show_queue_late(late);
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    ask_to_enqueue(&pull, commit, cx);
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
fn one_the_queue_took_without_an_answer_is_found_once_its_place_shows(cx: &mut TestAppContext) {
    assert_eq!(drops_told_of_without_an_answer(1, &[3], cx), 1);
    assert_eq!(drops_told_of_without_an_answer(4, &[3, 3, 3, 51], cx), 1);
    assert_eq!(drops_told_of_without_an_answer(1, &[], cx), 1);
}

#[gpui::test]
fn one_the_queue_never_got_isn_t_looked_for_for_good(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.fail_writes(Some(WriteProblem::Unanswered));
    forge.lose_writes();
    let commit = pull.read_with(cx, |pull, _| pull.head().to_owned());
    ask_to_enqueue(&pull, commit, cx);
    for seconds in [3, 3, 3, 51] {
        wait(seconds, cx);
    }
    let reads = forge.reads();
    wait(60 * 60, cx);
    assert_eq!(forge.reads(), reads);
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
}

#[gpui::test]
fn reading_it_for_something_else_doesn_t_end_the_wait_for_its_place(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(5);
    enqueue(&pull, cx);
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
fn leaving_that_failed_later_isn_t_done_either(cx: &mut TestAppContext) {
    let (forge, pull) = read_with_queue(cx);
    forge.show_queue_late(5);
    enqueue(&pull, cx);
    for seconds in [3, 3, 3, 1] {
        wait(seconds, cx);
    }
    lose_leaving(&forge, &pull, cx);
    assert!(is_queued(&pull, cx));
    assert!(pull.read_with(cx, |pull, _| pull.changing().is_some()));
}
