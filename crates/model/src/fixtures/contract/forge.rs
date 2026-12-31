//! The forge contract: what every `ForgeBackend` must do with the repository it reads and writes to.

use std::path::PathBuf;

use anyhow::Result;

use crate::{
    Checks, DiffLine, DropReason, ForgeBackend, ForgeId, ForgeProblem, ForgeRepository, MergePlan,
    NewComment, NewReview, PullRequest, PullRequestState, PullRequestSummary, ReviewPlace,
    ReviewThread, StateChange, Verdict, WriteProblem,
};

/// What the backend under test has to read, which the checks compare its answers with.
pub struct Served {
    /// The repository's remote, as [`crate::remote_key`] writes it.
    pub remote: String,
    /// Every open pull request, the one updated last first. They have to take more than one part.
    pub open: Vec<PullRequestSummary>,
    /// One of `open`, with a thread in each kind of [`ReviewPlace`], and one comment that waits in
    /// the person's unsent review. The forge should also have an older run of one of its checks that
    /// failed, which `full` leaves out. It's stacked on one that merged.
    pub full: PullRequest,
    /// The numbers of three in `open` on each other, the one that merges first first. They can merge, and
    /// have to go through a merge queue with nothing in it.
    pub queues: [usize; 3],
}

/// A check of the forge contract, run on a backend that reads what's served.
pub type Check = fn(&dyn ForgeBackend, &Served);

/// Writes the module `$module` with a test for each check of the forge contract. `$set_up` is
/// given the check, makes a backend and a [`Served`] for it to read and write to, and calls the
/// check with them. The network is never part of it. Call [`fails_with`] too, for each [`ForgeProblem`].
#[macro_export]
macro_rules! forge_contract {
    ($module:ident, $set_up:expr) => {
        $crate::forge_contract!(@checks contract_tests($module, $set_up, forge));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                a_repository_is_found_among_other_remotes,
                the_parts_add_up_to_every_open_pull_request,
                one_pull_request_reads_with_all_that_was_said,
                one_that_merged_still_reads,
                whoever_wrote_a_pull_request_has_a_picture,
                a_number_no_pull_request_has_fails,
                a_commit_leads_to_the_pull_request_it_came_with,
                a_comment_waits_unsent_until_its_deleted,
                a_comment_on_an_older_commits_lines_isnt_saved,
                a_comment_on_a_file_that_isnt_changed_has_no_place,
                a_reply_waits_only_for_a_review,
                a_reply_in_a_deleted_thread_leaves_no_review,
                a_thread_is_resolved_and_reopened,
                a_review_takes_its_comments_along,
                a_review_that_says_nothing_isnt_sent,
                a_pull_request_turns_into_a_draft_closes_and_comes_back,
                a_merge_is_done_once_it_answers_and_can_be_asked_again,
                one_in_the_merge_queue_has_a_place_until_it_leaves,
                whichever_one_leaves_the_merge_queue_takes_its_stack_along,
                one_that_already_left_the_merge_queue_takes_nobody_out,
                a_draft_stays_in_the_merge_queue,
                closing_one_takes_it_and_those_above_out_of_the_merge_queue,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::forge_contract!(@checks contract_table());

fn repository(backend: &dyn ForgeBackend, served: &Served) -> ForgeRepository {
    let found = backend.find(std::slice::from_ref(&served.remote)).unwrap();
    found.expect("the forge has the repository")
}

fn a_repository_is_found_among_other_remotes(backend: &dyn ForgeBackend, served: &Served) {
    let elsewhere = ["/srv/git/ferry", "git.example.com/ferry/ferry"].map(String::from);
    assert_eq!(backend.find(&[]).unwrap(), None);
    assert_eq!(backend.find(&elsewhere).unwrap(), None);
    let [folder, host] = elsewhere;
    let found = backend.find(&[folder, served.remote.clone(), host]);
    assert_eq!(found.unwrap().unwrap().remote, served.remote);
}

fn the_parts_add_up_to_every_open_pull_request(backend: &dyn ForgeBackend, served: &Served) {
    let repository = repository(backend, served);
    let mut open = Vec::new();
    let mut next = None;
    let mut parts = 0;
    loop {
        let part = backend.open_pull_requests(&repository, next.as_ref());
        let part = part.unwrap();
        assert_eq!(part.total, served.open.len());
        assert!(!part.pulls.is_empty(), "part {parts} has none");
        next = part.next;
        open.extend(part.pulls);
        parts += 1;
        if next.is_none() {
            break;
        }
        assert!(parts < served.open.len(), "the parts never end");
    }
    assert!(parts > 1, "one part had them all");
    assert_eq!(open, served.open);
}

fn one_pull_request_reads_with_all_that_was_said(backend: &dyn ForgeBackend, served: &Served) {
    let has = |kind: fn(&ReviewPlace) -> bool| {
        let mut threads = served.full.threads.iter();
        assert!(threads.any(|thread| kind(&thread.place)), "a kind is gone");
    };
    has(|place| matches!(place, ReviewPlace::Lines { .. }));
    has(|place| matches!(place, ReviewPlace::File));
    has(|place| matches!(place, ReviewPlace::Outdated(_)));
    let repository = repository(backend, served);
    let read = backend.pull_request(&repository, served.full.pull.number);
    let read = read.unwrap();
    assert_eq!(read, served.full);
    let counts: Checks = read.checks.iter().collect();
    assert_eq!(read.pull.checks, counts, "the counts the list shows");
}

fn one_that_merged_still_reads(backend: &dyn ForgeBackend, served: &Served) {
    let is_merged = |pull: &&PullRequestSummary| pull.state == PullRequestState::Merged;
    let merged = served.full.stack.iter().find(is_merged).unwrap();
    let read = backend.pull_request(&repository(backend, served), merged.number);
    assert_eq!(read.unwrap().pull.state, PullRequestState::Merged);
}

fn whoever_wrote_a_pull_request_has_a_picture(backend: &dyn ForgeBackend, served: &Served) {
    let pull = read(backend, served).pull;
    assert!(backend.has_picture(&pull.author));
}

fn a_commit_leads_to_the_pull_request_it_came_with(backend: &dyn ForgeBackend, served: &Served) {
    let repository = repository(backend, served);
    let came_with = |commit: &str| backend.came_with(&repository, commit).unwrap();
    let pull = &served.full.pull;
    let found = came_with(&pull.head_commit).unwrap();
    assert_eq!(found.brief(), pull.clone().brief());
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    assert_eq!(came_with(unknown), None);
}

fn a_number_no_pull_request_has_fails(backend: &dyn ForgeBackend, served: &Served) {
    let numbers = served.open.iter().map(|pull| pull.number);
    let unused = numbers.max().unwrap() + 1;
    let read = backend.pull_request(&repository(backend, served), unused);
    let error = read.unwrap_err();
    assert!(
        !error.is::<ForgeProblem>(),
        "nothing's wrong with the forge"
    );
}

fn read(backend: &dyn ForgeBackend, served: &Served) -> PullRequest {
    let repository = repository(backend, served);
    let read = backend.pull_request(&repository, served.full.pull.number);
    read.unwrap()
}

/// A comment on a line that was removed through one that was added, in a file `served` changes.
fn new_comment(served: &Served) -> NewComment {
    NewComment {
        path: served.full.pull.paths.paths()[0].clone(),
        lines: Some((DiffLine::Old(3), DiffLine::New(4))),
        text: "Why both?".into(),
    }
}

fn is_unsent(thread: &ReviewThread) -> bool {
    let mut on_forge = thread.comments.iter().map(|it| it.on_forge.as_ref());
    on_forge.all(|comment| comment.unwrap().pending)
}

/// The ids of the first comment that's sent and of its thread.
fn sent_thread(served: &Served) -> &ForgeId {
    let thread = served.full.threads.iter().find(|it| !is_unsent(it));
    &thread.unwrap().on_forge.as_ref().unwrap().id
}

fn send(backend: &dyn ForgeBackend, pull: &PullRequestSummary, text: &str) {
    let review = NewReview {
        verdict: Verdict::Commented,
        text: text.into(),
    };
    let sent = backend.send_review(&pull.id, &pull.head_commit, &review);
    sent.unwrap();
}

fn is(error: &anyhow::Error, problem: WriteProblem) {
    assert_eq!(error.downcast_ref(), Some(&problem), "{error:#}");
}

fn a_comment_waits_unsent_until_its_deleted(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    let comment = new_comment(served);
    let saved = backend.save_comment(&pull.id, &pull.head_commit, &comment);
    let saved = saved.unwrap();
    let (first, last) = comment.lines.unwrap();
    assert_eq!(saved.place, ReviewPlace::Lines { first, last });
    assert_eq!(saved.path, comment.path);
    assert_eq!(saved.comments[0].text, comment.text);
    assert!(is_unsent(&saved));
    assert!(read(backend, served).threads.contains(&saved));

    let id = &saved.comments[0].on_forge.as_ref().unwrap().id;
    let edited = backend.edit_comment(id, "Why not one?").unwrap();
    assert_eq!(edited.text, "Why not one?");
    let threads = read(backend, served).threads;
    let mut comments = threads.iter().flat_map(|thread| &thread.comments);
    assert!(comments.any(|comment| *comment == edited));

    backend.delete_comment(id).unwrap();
    assert_eq!(read(backend, served), served.full);
    backend.delete_comment(id).unwrap();
    is(
        &backend.edit_comment(id, "Too late").unwrap_err(),
        WriteProblem::Gone,
    );
}

fn a_comment_on_an_older_commits_lines_isnt_saved(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    let comment = new_comment(served);
    let refused = backend.save_comment(&pull.id, "01de4", &comment);
    is(&refused.unwrap_err(), WriteProblem::NewerCommits);
    assert_eq!(read(backend, served), served.full);
    let on_file = NewComment {
        lines: None,
        ..comment
    };
    let saved = backend.save_comment(&pull.id, "01de4", &on_file);
    assert_eq!(saved.unwrap().place, ReviewPlace::File);
}

fn a_comment_on_a_file_that_isnt_changed_has_no_place(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    let comment = NewComment {
        path: PathBuf::from("not/changed.txt"),
        ..new_comment(served)
    };
    let refuse = || {
        let refused = backend.save_comment(&pull.id, &pull.head_commit, &comment);
        is(&refused.unwrap_err(), WriteProblem::NoPlace);
    };
    refuse();
    assert_eq!(read(backend, served), served.full);
    send(backend, pull, "Sent");
    refuse();
    // Nothing waits, so no review does either.
    let reply = backend.reply(&pull.id, sent_thread(served), "Goes out", false);
    assert!(!reply.unwrap().on_forge.unwrap().pending);
}

fn a_reply_waits_only_for_a_review(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    let thread = sent_thread(served);
    let reply = |text, in_review| {
        let reply = backend.reply(&pull.id, thread, text, in_review).unwrap();
        let mut threads = read(backend, served).threads.into_iter();
        let on = threads.find(|it| it.on_forge.as_ref().unwrap().id == *thread);
        assert_eq!(on.unwrap().comments.last(), Some(&reply));
        reply.on_forge.unwrap().pending
    };
    assert!(reply("Joins what's unsent", false));
    send(backend, pull, "Two things.");
    assert!(!reply("Goes out", false));
    assert!(reply("Starts a review", true));
}

fn a_reply_in_a_deleted_thread_leaves_no_review(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    send(backend, pull, "Sent");
    let deleted = &ForgeId("deleted".into());
    let refused = backend.reply(&pull.id, deleted, "Too late", true);
    is(&refused.unwrap_err(), WriteProblem::Gone);
    let reply = backend.reply(&pull.id, sent_thread(served), "Goes out", false);
    assert!(!reply.unwrap().on_forge.unwrap().pending);
}

fn a_thread_is_resolved_and_reopened(backend: &dyn ForgeBackend, served: &Served) {
    read(backend, served);
    let id = sent_thread(served);
    for resolved in [true, true, false, false] {
        backend.set_resolved(id, resolved).unwrap();
        let mut threads = read(backend, served).threads.into_iter();
        let thread = threads.find(|it| it.on_forge.as_ref().unwrap().id == *id);
        assert_eq!(thread.unwrap().resolved, resolved);
    }
}

fn a_review_takes_its_comments_along(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    let send = |text: &str| {
        let review = NewReview {
            verdict: Verdict::Commented,
            text: text.into(),
        };
        let sent = backend.send_review(&pull.id, &pull.head_commit, &review);
        sent.unwrap();
        let read = read(backend, served);
        let newest = read.remarks.last().unwrap();
        assert_eq!(
            (newest.verdict, &*newest.text),
            (Some(review.verdict), text)
        );
        read
    };
    assert!(served.full.threads.iter().any(is_unsent));
    assert!(!send("With a comment").threads.iter().any(is_unsent));
    let again = send("With none").remarks.len();
    assert_eq!(again, served.full.remarks.len() + 2);
}

fn a_review_that_says_nothing_isnt_sent(backend: &dyn ForgeBackend, served: &Served) {
    let pull = &read(backend, served).pull;
    let review = NewReview {
        verdict: Verdict::Commented,
        text: String::new(),
    };
    assert!(!backend.takes_empty(review.verdict));
    let send = || backend.send_review(&pull.id, &pull.head_commit, &review);
    // The comment that waits is enough.
    send().unwrap();
    let before = read(backend, served);
    send().unwrap_err();
    assert_eq!(read(backend, served), before);
}

fn a_pull_request_turns_into_a_draft_closes_and_comes_back(
    backend: &dyn ForgeBackend,
    served: &Served,
) {
    let mut expected = served.full.pull.clone();
    for change in [
        StateChange::ConvertToDraft,
        StateChange::MarkReady,
        StateChange::Close,
        StateChange::Reopen,
    ] {
        let before = read(backend, served);
        assert!(before.can.contains(&change), "{:?}", before.can);
        backend.change_state(&expected.id, change).unwrap();
        expected.change(change);
        let after = read(backend, served);
        let mut stack = after.stack.iter();
        let in_stack = stack.find(|pull| pull.number == expected.number);
        for pull in [&after.pull, in_stack.unwrap()] {
            assert_eq!((pull.state, pull.draft), (expected.state, expected.draft));
        }
    }
}

/// Plans that no longer hold for `full`, and what merging by them says.
fn changed(full: &PullRequest) -> [(MergePlan, WriteProblem); 4] {
    let plan = full.merge_plan(full.pull.head_commit.clone());
    let elsewhere = MergePlan {
        target: "elsewhere".into(),
        ..plan.clone()
    };
    let with_another = MergePlan {
        under: vec![1],
        ..plan.clone()
    };
    let another_way = MergePlan {
        queue: !plan.queue,
        ..plan
    };
    [
        (full.merge_plan("01de4".into()), WriteProblem::NewerCommits),
        (elsewhere, WriteProblem::MergesOtherwise),
        (with_another, WriteProblem::MergesOtherwise),
        (another_way, WriteProblem::MergesOtherwise),
    ]
}

fn a_merge_is_done_once_it_answers_and_can_be_asked_again(
    backend: &dyn ForgeBackend,
    served: &Served,
) {
    let full = read(backend, served);
    let repository = repository(backend, served);
    let merge = |plan| backend.merge(&repository, &plan, &full.ways[0]);
    let plan = full.merge_plan(full.pull.head_commit.clone());
    for (otherwise, problem) in changed(&full) {
        is(&merge(otherwise).unwrap_err(), problem);
    }
    assert_eq!(read(backend, served), served.full);
    for method in [Some(full.ways[0].method), None] {
        assert_eq!(merge(plan.clone()).unwrap(), method);
        let after = read(backend, served);
        assert_eq!(after.pull.state, PullRequestState::Merged);
        assert_eq!(after.merged.unwrap().name, full.me);
        assert_eq!(after.mergeable, None);
    }
}

/// How each of [`Served::queues`] reads.
fn read_stack(backend: &dyn ForgeBackend, served: &Served) -> [PullRequest; 3] {
    let repository = repository(backend, served);
    let read = |number| backend.pull_request(&repository, number).unwrap();
    served.queues.map(read)
}

/// The place of each in the queue.
fn places(stack: &[PullRequest; 3]) -> [Option<usize>; 3] {
    let place = |full: &PullRequest| full.queued().map(|it| it.position.expect("it says"));
    stack.each_ref().map(place)
}

/// Adds `pull` to the queue, and gives how each of [`Served::queues`] reads then.
fn enqueue(
    backend: &dyn ForgeBackend,
    served: &Served,
    full: &PullRequest,
) -> Result<[PullRequest; 3]> {
    let plan = full.merge_plan(full.pull.head_commit.clone());
    backend.enqueue(&repository(backend, served), &plan)?;
    Ok(read_stack(backend, served))
}

fn one_in_the_merge_queue_has_a_place_until_it_leaves(backend: &dyn ForgeBackend, served: &Served) {
    let before = read_stack(backend, served);
    for full in &before {
        let queue = full.queue.as_ref().expect("its base has a queue");
        assert_eq!((queue.place, &queue.dropped), (None, &None));
        assert!(full.mergeable.is_some());
        assert!(!full.can.contains(&StateChange::LeaveQueue));
    }
    let [_, middle, _] = &before;
    let repository = repository(backend, served);
    for (otherwise, problem) in changed(middle) {
        is(
            &backend.enqueue(&repository, &otherwise).unwrap_err(),
            problem,
        );
    }
    assert_eq!(read_stack(backend, served), before);
    for _ in 0..2 {
        let queued = enqueue(backend, served, middle).unwrap();
        assert_eq!(places(&queued), [Some(1), Some(2), None]);
        for full in &queued[..2] {
            assert!(full.queued().unwrap().mine);
            assert_eq!(full.can.first(), Some(&StateChange::LeaveQueue));
            assert!(!full.can.contains(&StateChange::ConvertToDraft));
            assert_eq!(full.pull.state, PullRequestState::Open);
            assert_eq!(full.mergeable, None);
        }
    }
}

fn whichever_one_leaves_the_merge_queue_takes_its_stack_along(
    backend: &dyn ForgeBackend,
    served: &Served,
) {
    let before = read_stack(backend, served);
    let [_, _, highest] = &before;
    let leave = |full: &PullRequest| backend.change_state(&full.pull.id, StateChange::LeaveQueue);
    leave(highest).unwrap_err();
    for full in &before {
        let queued = enqueue(backend, served, highest).unwrap();
        assert_eq!(places(&queued), [Some(1), Some(2), Some(3)]);
        leave(full).unwrap();
        assert_eq!(read_stack(backend, served), before);
    }
}

fn one_that_already_left_the_merge_queue_takes_nobody_out(
    backend: &dyn ForgeBackend,
    served: &Served,
) {
    let [_, _, highest] = &read_stack(backend, served);
    enqueue(backend, served, highest).unwrap();
    let change = |change| backend.change_state(&highest.pull.id, change);
    change(StateChange::Close).unwrap();
    change(StateChange::Reopen).unwrap();
    change(StateChange::LeaveQueue).unwrap_err();
    let after = read_stack(backend, served);
    assert_eq!(places(&after), [Some(1), Some(2), None]);
}

fn a_draft_stays_in_the_merge_queue(backend: &dyn ForgeBackend, served: &Served) {
    let [_, middle, highest] = &read_stack(backend, served);
    let queued = enqueue(backend, served, highest).unwrap();
    for (change, offered) in [
        (StateChange::ConvertToDraft, true),
        (StateChange::MarkReady, false),
    ] {
        backend.change_state(&middle.pull.id, change).unwrap();
        let after = read_stack(backend, served);
        assert_eq!(places(&after), places(&queued));
        let ready = StateChange::MarkReady;
        assert_eq!(after[1].can.contains(&ready), offered);
    }
}

fn closing_one_takes_it_and_those_above_out_of_the_merge_queue(
    backend: &dyn ForgeBackend,
    served: &Served,
) {
    let [_, middle, highest] = &read_stack(backend, served);
    enqueue(backend, served, highest).unwrap();
    for change in [StateChange::Close, StateChange::Reopen] {
        backend.change_state(&middle.pull.id, change).unwrap();
        let after = read_stack(backend, served);
        assert_eq!(places(&after), [Some(1), None, None]);
        for full in &after[1..] {
            let dropped = full.queue.as_ref().unwrap().dropped.as_ref();
            assert_eq!(dropped.unwrap().why, DropReason::Closed);
        }
    }
}

/// Checks that both reads fail with `problem` on a backend whose forge has it.
pub fn fails_with(problem: ForgeProblem, backend: &dyn ForgeBackend, repository: &ForgeRepository) {
    let list = backend.open_pull_requests(repository, None).map(|_| ());
    let one = backend.pull_request(repository, 1).map(|_| ());
    for read in [list, one] {
        let error = read.unwrap_err();
        assert_eq!(error.downcast_ref(), Some(&problem), "{error:#}");
    }
}
