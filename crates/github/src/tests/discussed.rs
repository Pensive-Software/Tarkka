//! A pull request on an invented GitHub that keeps what's written on it. It answers each mutation
//! the way GitHub did on 2026-12-27, when each was tried on a real pull request.

use serde_json::{Value, json};

use super::{Reply, day, ok, page, page_before, person, thread, with};

pub(super) struct Discussed {
    pull: Value,
    threads: Vec<Value>,
    reviews: Vec<Value>,
    /// How many things were written.
    written: usize,
    /// How often it was asked whether the pull request merged, once someone started that.
    merging: Option<usize>,
}

fn nodes(page: &mut Value) -> Vec<Value> {
    let Value::Array(nodes) = page["nodes"].take() else {
        panic!("a page has nodes");
    };
    nodes
}

pub(super) fn failed(kind: &str, message: &str) -> Value {
    json!({ "data": { "changed": null }, "errors": [{ "type": kind, "message": message }] })
}

impl Discussed {
    /// `more` is the second page of its threads.
    pub fn new(mut pull: Value, mut more: Value) -> Self {
        let mut threads = nodes(&mut pull["reviewThreads"]);
        threads.append(&mut nodes(&mut more));
        Self {
            threads,
            reviews: nodes(&mut pull["reviews"]),
            pull,
            written: 0,
            merging: None,
        }
    }

    /// Has it as `changes` says, in its stack too.
    fn change_state(&mut self, changes: Value) -> Value {
        let id = self.pull["id"].clone();
        let entries = self.pull["wholeStack"]["entries"]["nodes"].as_array_mut();
        let pulls = entries
            .into_iter()
            .flatten()
            .map(|it| &mut it["pullRequest"]);
        for pull in pulls.filter(|it| it["id"] == id) {
            *pull = with(pull.take(), changes.clone());
        }
        self.pull = with(self.pull.take(), changes);
        json!({})
    }

    /// Starts to merge, whatever is in the way.
    pub fn merge(&mut self, path: &str, input: &Value) -> Reply {
        assert_eq!(path, "repos/ferry/ferry/pulls/12/merge-async");
        let answer = |status, answer: Value| Reply {
            status,
            ..ok(answer)
        };
        if self.pull["state"] == "MERGED" {
            return answer(200, json!({ "status": "merged", "details": {} }));
        }
        if input["sha"] != self.pull["headRefOid"] {
            let message = "Pull request head branch was modified.";
            let details = json!({ "message": message });
            return answer(400, json!({ "status": "failed", "details": details }));
        }
        self.merging = Some(0);
        let details = json!({
            "message": "Merge request enqueued.",
            "uuid": "a-merge",
            "merge_method": input["merge_method"],
        });
        answer(202, json!({ "status": "pending", "details": details }))
    }

    /// How the merge goes. It's done the second time.
    pub fn merging(&mut self, path: &str) -> Reply {
        assert_eq!(path, "repos/ferry/ferry/pulls/12/merge-async/a-merge");
        let asked = self.merging.as_mut().expect("someone started it");
        *asked += 1;
        if *asked < 2 {
            return ok(json!({ "status": "pending", "details": {} }));
        }
        self.change_state(json!({
            "state": "MERGED",
            "mergedAt": day(20),
            "mergedBy": person("vera"),
        }));
        ok(json!({ "status": "merged", "details": { "sha": "0ff5" } }))
    }

    pub fn pull(&self) -> Value {
        let changes = json!({
            "reviewThreads": page_before("more", &self.threads[..1]),
            "reviews": page(&self.reviews),
        });
        with(self.pull.clone(), changes)
    }

    /// What's read of it right before it merges.
    pub fn before(&self) -> Value {
        let stack = json!({ "stack": self.pull["wholeStack"] });
        with(self.pull.clone(), stack)
    }

    pub fn more_threads(&self) -> Value {
        page(&self.threads[1..])
    }

    pub fn pending(&mut self) -> Value {
        let waiting = self.waiting().len();
        let pending = self.reviews.iter().find(|it| it["state"] == "PENDING");
        let pending = pending.map(|review| {
            json!({
                "id": review["id"],
                "body": review["body"],
                "comments": { "totalCount": waiting },
            })
        });
        json!({ "reviews": { "nodes": Vec::from_iter(pending) } })
    }

    fn comments(&mut self) -> impl Iterator<Item = &mut Value> {
        let threads = self.threads.iter_mut();
        threads.flat_map(|thread| thread["comments"]["nodes"].as_array_mut().unwrap())
    }

    /// The comments that aren't sent.
    fn waiting(&mut self) -> Vec<&mut Value> {
        self.comments()
            .filter(|comment| comment["state"] == "PENDING")
            .collect()
    }

    fn new_id(&mut self) -> String {
        self.written += 1;
        format!("written-{}", self.written)
    }

    fn is_pending(&self) -> bool {
        self.reviews.iter().any(|it| it["state"] == "PENDING")
    }

    /// Adds a review, or starts one that's sent later.
    fn review(&mut self, state: &str, body: &Value) -> Value {
        let id = self.new_id();
        self.reviews.push(json!({
            "id": id,
            "author": person("vera"),
            "body": body.as_str().unwrap_or_default(),
            "state": state,
            "submittedAt": (state != "PENDING").then(|| day(20)),
        }));
        json!({ "pullRequestReview": { "id": id } })
    }

    fn comment(&mut self, body: &Value) -> Value {
        json!({
            "id": self.new_id(),
            "author": person("vera"),
            "body": body,
            "createdAt": day(20),
            "state": if self.is_pending() { "PENDING" } else { "SUBMITTED" },
            "diffHunk": "",
            "originalCommit": { "oid": self.pull["headRefOid"] },
        })
    }

    pub fn change(&mut self, mutation: &str, input: &Value) -> Value {
        let state = match input["event"].as_str() {
            Some("COMMENT") => "COMMENTED",
            None => "PENDING",
            Some(event) => panic!("nobody sends {event} on their own"),
        };
        let gone = || failed("NOT_FOUND", "Could not resolve to a node with that id.");
        let changed = match mutation {
            "addPullRequestReviewThread" => {
                assert_eq!(input["pullRequestId"], self.pull["id"]);
                if !self.is_pending() {
                    self.review("PENDING", &Value::Null);
                }
                if input["path"] != "src/bell.rs" {
                    return json!({ "data": { "changed": { "thread": null } } });
                }
                let comment = self.comment(&input["body"]);
                let of = |field: &str| input.get(field).cloned().unwrap_or_default();
                let added = json!({
                    "subjectType": input["subjectType"],
                    "line": of("line"),
                    "diffSide": input["side"].as_str().unwrap_or("RIGHT"),
                    "startLine": of("startLine"),
                    "startDiffSide": of("startSide"),
                    "comments": page(std::slice::from_ref(&comment)),
                });
                let added = thread(&self.new_id(), added);
                self.threads.push(added.clone());
                json!({ "thread": with(added, json!({ "first": { "nodes": [comment] } })) })
            }
            "updatePullRequestReviewComment" => {
                let id = &input["pullRequestReviewCommentId"];
                let Some(comment) = self.comments().find(|comment| comment["id"] == *id) else {
                    return gone();
                };
                comment["body"] = input["body"].clone();
                json!({ "pullRequestReviewComment": comment })
            }
            "deletePullRequestReviewComment" => {
                if !self.comments().any(|comment| comment["id"] == input["id"]) {
                    return gone();
                }
                self.threads.retain_mut(|thread| {
                    let comments = thread["comments"]["nodes"].as_array_mut().unwrap();
                    comments.retain(|comment| comment["id"] != input["id"]);
                    !comments.is_empty()
                });
                json!({})
            }
            "deletePullRequestReview" => {
                let id = &input["pullRequestReviewId"];
                self.reviews.retain(|review| review["id"] != *id);
                json!({})
            }
            "addPullRequestReviewThreadReply" => {
                let id = &input["pullRequestReviewThreadId"];
                if !self.threads.iter().any(|thread| thread["id"] == *id) {
                    return gone();
                }
                let review = &input["pullRequestReviewId"];
                let mut pending = self.reviews.iter().filter(|it| it["state"] == "PENDING");
                if !review.is_null() && !pending.any(|it| it["id"] == *review) {
                    return json!({ "data": { "changed": { "comment": null } } });
                }
                let reply = self.comment(&input["body"]);
                let mut threads = self.threads.iter_mut();
                let thread = threads.find(|thread| thread["id"] == *id).unwrap();
                let comments = thread["comments"]["nodes"].as_array_mut();
                comments.unwrap().push(reply.clone());
                json!({ "comment": reply })
            }
            "resolveReviewThread" | "unresolveReviewThread" => {
                let mut threads = self.threads.iter_mut();
                let thread = threads.find(|thread| thread["id"] == input["threadId"]);
                thread.unwrap()["isResolved"] = (mutation == "resolveReviewThread").into();
                json!({})
            }
            "addPullRequestReview" if self.is_pending() => {
                let message = "User can only have one pending review per pull request";
                return failed("UNPROCESSABLE", message);
            }
            "addPullRequestReview" if state == "COMMENTED" && input["body"] == "" => {
                return failed("UNPROCESSABLE", "");
            }
            "addPullRequestReview" => self.review(state, &input["body"]),
            "submitPullRequestReview" => {
                for comment in self.waiting() {
                    comment["state"] = "SUBMITTED".into();
                }
                let id = &input["pullRequestReviewId"];
                let mut reviews = self.reviews.iter_mut();
                let review = reviews.find(|review| review["id"] == *id).unwrap();
                review["body"] = input["body"].clone();
                review["state"] = state.into();
                review["submittedAt"] = day(20).into();
                json!({})
            }
            "markPullRequestReadyForReview" => self.change_state(json!({ "isDraft": false })),
            "convertPullRequestToDraft" => self.change_state(json!({ "isDraft": true })),
            "closePullRequest" | "reopenPullRequest" => {
                let open = mutation == "reopenPullRequest";
                self.change_state(json!({
                    "state": if open { "OPEN" } else { "CLOSED" },
                    "viewerCanClose": open,
                    "viewerCanReopen": !open,
                }))
            }
            _ => panic!("GitHub has no {mutation}"),
        };
        json!({ "data": { "changed": changed } })
    }
}
