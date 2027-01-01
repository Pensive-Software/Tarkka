use std::sync::Mutex;

use model::{ForgeBackend, TokenSource};
use serde_json::Value;

use super::*;
use crate::{
    GitHub,
    test_support::{api, github_with, ok},
};

const HEADLINE: &str = "Ring the bell at noon (#12)";

/// Merges number 12 the way `way` says, where nothing is under it, as [`asking`] has it.
fn merging(started: Reply, going: &[Reply], way: Merge) -> Result<Option<MergeMethod>> {
    merging_when(before(Value::Null), &[], started, going, way)
}

fn merging_when(
    pull: Value,
    under: &[usize],
    started: Reply,
    going: &[Reply],
    way: Merge,
) -> Result<Option<MergeMethod>> {
    let expected = match way.method {
        MergeMethod::Rebase => json!({ "merge_method": "rebase", "merge_action": "direct_merge" }),
        _ if way.title.is_empty() => json!({
            "merge_method": "squash", "merge_action": "direct_merge", "commit_message": "",
        }),
        _ => json!({
            "merge_method": "squash", "merge_action": "direct_merge",
            "commit_title": HEADLINE, "commit_message": "",
        }),
    };
    asking(
        pull,
        under,
        started,
        going,
        expected,
        |github, repository, plan| github.merge(repository, plan, &way),
    )
}

/// What's read of number 12 right before it merges.
fn before(stack: Value) -> Value {
    json!({
        "number": 12, "state": "OPEN", "isDraft": false, "baseRefName": "main",
        "isMergeQueueEnabled": false, "stack": stack,
    })
}

/// The same when `stack` is what was read of its stack, the first to merge first.
fn before_in(stack: &[Value]) -> Value {
    let entries = stack.iter().enumerate();
    let entries: Vec<_> = entries
        .map(|(at, pull)| json!({ "position": at + 1, "pullRequest": pull }))
        .collect();
    before(json!({ "entries": { "nodes": entries } }))
}

/// Has `ask` ask about number 12 and those `under` it on a GitHub that says `pull` of it right before.
/// There, the repository was renamed since it was found. It answers the first request, which has to be
/// `expected` for the newest commit, with `started`. Then it answers each time it's asked how that
/// goes with the next of `going`, the last again and again.
fn asking<T>(
    pull: Value,
    under: &[usize],
    started: Reply,
    going: &[Reply],
    mut expected: Value,
    ask: impl FnOnce(&GitHub, &ForgeRepository, &MergePlan) -> Result<T>,
) -> Result<T> {
    let going = going.to_vec();
    let queue = expected["merge_action"] == "merge_queue";
    expected["sha"] = "bead".into();
    let asked = Mutex::new(0);
    let api = api(move |request| match request {
        Request::Query(body) => {
            assert!(body.contains("query Before"), "GraphQL can't merge a stack");
            let repository = json!({ "nameWithOwner": "harbor/boats", "pullRequest": &pull });
            let data = json!({ "viewer": { "login": "vera" }, "repository": repository });
            Ok(ok(json!({ "data": data })))
        }
        Request::Post(..) => unreachable!("merging posts nothing"),
        Request::Get(path) if path == "user" => Ok(ok(json!({ "login": "vera" }))),
        Request::Get(path) => {
            assert_eq!(path, "repos/harbor/boats/pulls/12/merge-async/a-merge");
            let mut asked = asked.lock().unwrap();
            *asked += 1;
            Ok(going[going.len().min(*asked) - 1].clone())
        }
        Request::Put(path, input) => {
            assert_eq!(path, "repos/harbor/boats/pulls/12/merge-async");
            let input: Value = serde_json::from_str(&input)?;
            assert_eq!(input, expected);
            Ok(started.clone())
        }
    });
    let github = github_with(api);
    let repository = github.find(&["github.com/ferry/ferry".into()])?.unwrap();
    let plan = MergePlan {
        number: 12,
        commit: "bead".into(),
        target: "main".into(),
        under: under.to_vec(),
        queue,
    };
    ask(&github, &repository, &plan)
}

fn way(method: MergeMethod) -> Merge {
    Merge {
        method,
        title: HEADLINE.into(),
        body: String::new(),
    }
}

fn squash() -> Merge {
    way(MergeMethod::Squash)
}

fn reply(status: u16, body: impl ToString) -> Reply {
    Reply { status, ..ok(body) }
}

fn pending() -> Reply {
    let details = json!({ "uuid": "a-merge", "merge_method": "squash" });
    reply(202, json!({ "status": "pending", "details": details }))
}

fn merged() -> Reply {
    ok(json!({ "status": "merged", "details": {} }))
}

fn queued() -> Reply {
    ok(json!({ "status": "enqueued", "details": {} }))
}

fn failed(message: &str) -> Value {
    json!({ "status": "failed", "details": { "message": message } })
}

fn unanswered(done: Result<Option<MergeMethod>>) {
    let error = done.unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&WriteProblem::Unanswered));
    assert!(!error.is::<ForgeProblem>(), "nothing changed after one");
}

#[test]
fn only_a_commit_it_makes_has_a_message() {
    let untitled = Merge {
        title: String::new(),
        ..squash()
    };
    for way in [squash(), way(MergeMethod::Rebase), untitled] {
        merging(pending(), &[merged()], way).unwrap();
    }
}

/// GitHub said this of one that rebased when it was asked to squash it too, on 2026-12-30. It says how
/// many requests are left with any answer.
#[test]
fn one_that_was_asked_for_before_goes_on_the_way_it_started() {
    let details = json!({ "uuid": "a-merge", "merge_method": "rebase" });
    let started = Reply {
        remaining: Some(0),
        reset: Some(1_900_000_000),
        ..reply(409, json!({ "status": "pending", "details": details }))
    };
    let method = merging(started, &[merged()], squash()).unwrap();
    assert_eq!(method, Some(MergeMethod::Rebase));
}

#[test]
fn it_waits_on_when_github_breaks_down_meanwhile() {
    let down = reply(502, json!({ "message": "Bad gateway" }));
    let page = ok("<html>");
    let going = [down.clone(), pending(), page, down.clone(), merged()];
    merging(pending(), &going, squash()).unwrap();

    let nearly = vec![down.clone(); MOST_LOST - 1];
    let going = [&nearly[..], &[pending()], &nearly, &[merged()]].concat();
    merging(pending(), &going, squash()).unwrap();
    unanswered(merging(pending(), &[down], squash()));
}

#[test]
fn one_github_broke_down_on_may_have_merged() {
    let busy = Reply {
        retry_after: Some(5),
        ..reply(503, json!({ "message": "Try later" }))
    };
    unanswered(merging(busy, &[], squash()));
}

/// Asking on would only make the limit last longer.
#[test]
fn a_limit_ends_the_wait_and_it_may_have_merged() {
    let limited = Reply {
        retry_after: Some(5),
        ..reply(429, json!({ "message": "Slow down" }))
    };
    unanswered(merging(pending(), &[limited, merged()], squash()));
}

#[test]
fn one_that_only_got_into_the_merge_queue_hasn_t_merged() {
    merging(pending(), &[queued()], squash()).unwrap_err();
}

/// GitHub refused each like this on 2026-12-29.
#[test]
fn a_refusal_says_what_the_person_can_do() {
    let gone = json!({ "message": "Not Found" });
    let out_of_reach = json!({ "message": "Resource not accessible by personal access token" });
    let read_only = WriteProblem::ReadOnly {
        token: TokenSource::Variable("GH_TOKEN"),
    };
    let moved = failed("Pull request head branch was modified.");
    for (started, going, problem) in [
        (reply(404, gone), ok(""), WriteProblem::Gone),
        (reply(403, out_of_reach), ok(""), read_only),
        (reply(400, &moved), ok(""), WriteProblem::NewerCommits),
        (pending(), ok(moved), WriteProblem::NewerCommits),
    ] {
        let error = merging(started, &[going], squash()).unwrap_err();
        assert_eq!(error.downcast_ref(), Some(&problem), "{error:#}");
    }
    let said = "Pull request cannot be merged because it has a merge conflict.";
    let error = merging(pending(), &[ok(failed(said))], squash()).unwrap_err();
    assert!(!error.is::<WriteProblem>());
    assert!(error.to_string().contains(said));
}

#[test]
fn one_that_doesn_t_say_how_it_went_may_have_merged() {
    let forgot = reply(404, json!({ "message": "Not Found" }));
    for going in [pending(), forgot, ok(json!(""))] {
        unanswered(merging(pending(), &[going], squash()));
    }
}

#[test]
fn one_that_merged_already_isn_t_asked_for_again() {
    let mut pull = before(Value::Null);
    pull["state"] = "MERGED".into();
    pull["baseRefName"] = "elsewhere".into();
    let refusing = reply(400, failed("It merged already"));
    let method = merging_when(pull, &[], refusing, &[], squash()).unwrap();
    assert_eq!(method, None, "nobody knows how it merged");
}

#[test]
fn a_stack_that_isn_t_as_shown_doesn_t_merge() {
    let under = |state: &str, draft: bool| json!({ "number": 9, "state": state, "isDraft": draft, "baseRefName": "main", "isMergeQueueEnabled": false });
    let own = before(Value::Null);
    let merge = |stack: &[Value], shown: &[usize]| {
        merging_when(before_in(stack), shown, pending(), &[merged()], squash())
    };
    let open = under("OPEN", false);
    merge(&[open.clone(), own.clone()], &[9]).unwrap();
    merge(&[under("MERGED", false), own.clone()], &[]).unwrap();
    for (stack, shown) in [
        (vec![open.clone(), own.clone()], &[][..]),
        (vec![under("CLOSED", false), own.clone()], &[9]),
        (vec![under("OPEN", true), own], &[9]),
        // It's so long that number 12 isn't in what was read of it.
        (vec![open], &[]),
    ] {
        let error = merge(&stack, shown).unwrap_err();
        assert_eq!(error.downcast_ref(), Some(&WriteProblem::MergesOtherwise));
    }
}

/// Merging right away instead would go past the queue.
#[test]
fn a_queued_one_is_done_once_it_s_in_the_queue() {
    let enqueue = |end| {
        let mut pull = before(Value::Null);
        pull["isMergeQueueEnabled"] = true.into();
        enqueuing(pull, &[], &[pending(), end])
    };
    enqueue(queued()).unwrap();
    enqueue(merged()).unwrap();
    enqueue(ok(failed("It has a conflict."))).unwrap_err();
}

fn enqueuing(pull: Value, under: &[usize], going: &[Reply]) -> Result<()> {
    let expected = json!({ "merge_action": "merge_queue" });
    asking(pull, under, pending(), going, expected, GitHub::enqueue)
}

/// The queue is that of the lowest one, whose base is the branch they all end up on.
#[test]
fn a_queue_that_was_turned_on_or_off_since_is_not_what_was_shown() {
    let on = |queue: bool| {
        let mut lowest = before(Value::Null);
        lowest["number"] = 9.into();
        lowest["isMergeQueueEnabled"] = queue.into();
        before_in(&[lowest, before(Value::Null)])
    };
    merging_when(on(false), &[9], pending(), &[merged()], squash()).unwrap();
    enqueuing(on(true), &[9], &[queued()]).unwrap();
    let turned_on = merging_when(on(true), &[9], pending(), &[merged()], squash());
    let turned_off = enqueuing(on(false), &[9], &[queued()]);
    for error in [turned_on.unwrap_err(), turned_off.unwrap_err()] {
        assert_eq!(error.downcast_ref(), Some(&WriteProblem::MergesOtherwise));
    }
}
