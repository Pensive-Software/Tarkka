//! A stack of three that goes through a merge queue on an invented GitHub. It answers the way GitHub
//! did on 2026-12-30, when each of these was tried on real pull requests.

use std::sync::Arc;

use super::{discussed::failed, *};

/// Numbers 2 to 4, from the one that merges first.
pub(super) struct Queued([Value; 3]);

const NUMBERS: [usize; 3] = [2, 3, 4];

/// They can all merge.
pub(super) fn go_through_one() -> [(Value, PullRequestSummary); 3] {
    let stack = NUMBERS.map(|number| json!({ "number": number, "state": "OPEN" }));
    NUMBERS.map(|number| {
        let (answer, pull) = quiet(number);
        let head = format!("bell-{number}");
        let changes = json!({
            "isDraft": false,
            "headRefName": head,
            "mergeStateStatus": "CLEAN",
            "stack": in_order(&stack),
        });
        // Only the branch that the stack ends up on has one.
        let (base, queue) = match number {
            2 => (
                "main".into(),
                Some(json!({ "nextEntryEstimatedTimeToMerge": 638 })),
            ),
            _ => (format!("bell-{}", number - 1), None),
        };
        let on = json!({
            "baseRefName": base, "isMergeQueueEnabled": queue.is_some(), "mergeQueue": queue,
        });
        let pull = PullRequestSummary {
            draft: false,
            head: head.into(),
            base: base.into(),
            stack: NUMBERS.into(),
            ..pull
        };
        (with(with(answer, changes), on), pull)
    })
}

fn in_order(stack: &[Value]) -> Value {
    let entries = stack.iter().enumerate();
    let entries = entries.map(|(at, pull)| json!({ "position": at + 1, "pullRequest": pull }));
    json!({ "entries": { "nodes": Vec::from_iter(entries) } })
}

/// It's first in the queue.
pub(super) fn entry(by: &str, state: &str) -> Value {
    json!({ "mergeQueueEntry": {
        "position": 1, "state": state, "estimatedTimeToMerge": 323, "enqueuer": person(by),
    } })
}

pub(super) fn left(reason: &str, by: Value) -> Value {
    let left = json!({ "createdAt": day(9), "reason": reason, "actor": by });
    json!({ "lastQueued": { "nodes": [left] } })
}

/// Who takes one out that can't stay in the queue.
pub(super) fn queue_itself() -> Value {
    json!({ "__typename": "Bot", "login": "github-merge-queue" })
}

impl Default for Queued {
    fn default() -> Self {
        Self(go_through_one().map(|(answer, _)| with(answer, nothing_said())))
    }
}

impl Queued {
    pub fn has(id: &Value) -> bool {
        NUMBERS.iter().any(|number| *id == format!("pull-{number}"))
    }

    pub fn pull(&self, number: u64) -> Value {
        let stack = in_order(&self.0);
        let pull = self.0.iter().find(|pull| pull["number"] == number);
        let pull = pull.expect("it's one of them").clone();
        with(pull, json!({ "stack": stack, "wholeStack": stack }))
    }

    /// Everything under the one in `path` is added with it.
    pub fn enqueue(&mut self, path: &str, input: &Value) -> Reply {
        let is_it = |number| path == format!("repos/ferry/ferry/pulls/{number}/merge-async");
        let at = NUMBERS.into_iter().position(is_it);
        if input["sha"] != "bead" {
            let details = json!({ "message": "Pull request head branch was modified." });
            return Reply {
                status: 400,
                ..ok(json!({ "status": "failed", "details": details }))
            };
        }
        let known = json!({ "merge_action": "merge_queue", "sha": "bead" });
        assert_eq!(*input, known, "the queue sets the rest");
        for (at, pull) in self.0[..=at.expect("it's one of them")]
            .iter_mut()
            .enumerate()
        {
            let added = json!({ "lastQueued": { "nodes": [{}] }, "mergeStateStatus": "UNKNOWN" });
            *pull = with(with(pull.take(), added), entry("vera", "QUEUED"));
            pull["mergeQueueEntry"]["position"] = (at + 1).into();
        }
        ok(json!({ "status": "enqueued", "details": {} }))
    }

    pub fn change(&mut self, mutation: &str, input: &Value) -> Value {
        let id = input.get("pullRequestId").unwrap_or(&input["id"]);
        let at = self.0.iter().position(|pull| pull["id"] == *id);
        let at = at.expect("it's one of them");
        let changes = match mutation {
            "dequeuePullRequest" => {
                let base = self.0[at]["baseRefName"].as_str().unwrap();
                if base != "main" {
                    let message = format!("No merge queue found for branch '{base}'");
                    return failed("UNPROCESSABLE", &message);
                }
                if self.0[at]["mergeQueueEntry"].is_null() {
                    return failed("UNPROCESSABLE", "Failed to remove PR #2");
                }
                self.take_out(at, person("vera"));
                json!({})
            }
            "closePullRequest" => {
                self.take_out(at, queue_itself());
                json!({ "state": "CLOSED" })
            }
            "reopenPullRequest" => json!({ "state": "OPEN" }),
            "convertPullRequestToDraft" => json!({ "isDraft": true }),
            "markPullRequestReadyForReview" => json!({ "isDraft": false }),
            _ => panic!("nobody asks one of them to {mutation}"),
        };
        self.0[at] = with(self.0[at].take(), changes);
        json!({ "data": { "changed": {} } })
    }

    /// Those above `at` leave with it.
    fn take_out(&mut self, at: usize, by: Value) {
        let queued = self.0[at..].iter_mut();
        for pull in queued.filter(|pull| !pull["mergeQueueEntry"].is_null()) {
            let out = json!({ "mergeQueueEntry": null, "mergeStateStatus": "CLEAN" });
            *pull = with(with(pull.take(), out), left("manual", by.clone()));
        }
    }
}

/// Which one is taken out of the queue so that `pull-3` leaves it, which GitHub has as `node`.
fn taken_out(node: Value) -> Result<Option<String>> {
    let taken = Arc::new(Mutex::new(None));
    let seen = taken.clone();
    let api = api(move |request| {
        let Request::Query(body) = request else {
            panic!("the queue is read and changed through GraphQL");
        };
        let body: Value = serde_json::from_str(&body)?;
        if body["query"].as_str().unwrap().starts_with("query Queued") {
            return Ok(ok(json!({ "data": { "node": node } })));
        }
        let id = body["variables"]["input"]["id"].as_str().unwrap();
        *seen.lock().unwrap() = Some(id.to_owned());
        Ok(ok(json!({ "data": { "changed": {} } })))
    });
    let left = github_with(api).change_state(&ForgeId("pull-3".into()), StateChange::LeaveQueue);
    let taken = taken.lock().unwrap().take();
    left.map(|()| taken.clone())
        .inspect_err(|_| assert_eq!(taken, None))
}

/// `pull-3` with that stack, of which those in `queued` are in the queue.
fn stacked(stack: Option<&[u64]>, queued: &[u64]) -> Value {
    let entry = |number| queued.contains(&number).then(|| json!({ "id": "entry" }));
    let pull =
        |&number| json!({ "id": format!("pull-{number}"), "mergeQueueEntry": entry(number) });
    let stack = stack.map(|stack| in_order(&Vec::from_iter(stack.iter().map(pull))));
    json!({ "mergeQueueEntry": entry(3), "stack": stack })
}

#[test]
fn the_lowest_that_s_queued_is_the_one_that_s_taken_out() {
    let stack = Some(&[2, 3, 4][..]);
    for (node, lowest) in [
        (stacked(None, &[3]), "pull-3"),
        (stacked(stack, &[2, 3, 4]), "pull-2"),
        (stacked(stack, &[3, 4]), "pull-3"),
        // It was added a moment ago.
        (stacked(None, &[]), "pull-3"),
    ] {
        assert_eq!(taken_out(node).unwrap().as_deref(), Some(lowest));
    }
}

#[test]
fn a_deleted_one_can_t_leave_the_queue() {
    let gone = taken_out(Value::Null).unwrap_err();
    assert_eq!(gone.downcast_ref(), Some(&WriteProblem::Gone));
}
