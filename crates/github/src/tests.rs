use std::{path::Path, sync::Mutex, time::SystemTime};

use jiff::Timestamp;
use model::{
    Block, ChangedPaths, Check, CheckState, Checks, CommentOnForge, CommitOnForge, DiffLine,
    ForgeId, ForgeProblem, Label, MergeMethod, Mergeable, PullRequestState, PullRequestSummary,
    Remark, Review, ReviewComment, ReviewPlace, ReviewThread, StateChange, ThreadOnForge,
    TokenSource, Verdict, WriteProblem,
    fixtures::contract::forge::{Served, fails_with},
};
use serde_json::{Value, json};

use self::{discussed::Discussed, queued::Queued};
use super::*;
use crate::{
    api::{Reply, Request},
    test_support::{api, github_with, ok},
};

mod discussed;
mod merging;
mod queued;

/// A time on the `day`th of March.
fn day(day: u32) -> String {
    format!("2026-03-{day:02}T08:00:00Z")
}

fn at(date: &str) -> SystemTime {
    date.parse::<Timestamp>().unwrap().into()
}

fn person(login: &str) -> Value {
    let picture = format!("https://avatars.githubusercontent.com/{login}");
    json!({ "__typename": "User", "login": login, "avatarUrl": picture })
}

/// The last page of a list, or the only one.
fn page(nodes: &[Value]) -> Value {
    json!({ "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": nodes })
}

/// A page with another after it, which starts at `cursor`.
fn page_before(cursor: &str, nodes: &[Value]) -> Value {
    json!({ "pageInfo": { "hasNextPage": true, "endCursor": cursor }, "nodes": nodes })
}

/// `value` with the fields of `changes` in place of its own.
fn with(mut value: Value, changes: Value) -> Value {
    let Value::Object(changes) = changes else {
        panic!("only an object has fields");
    };
    value.as_object_mut().unwrap().extend(changes);
    value
}

/// The repository of `pull`, for someone with that permission. It doesn't let anyone rebase.
fn repository_with(permission: &str, pull: Value) -> Value {
    json!({
        "nameWithOwner": "ferry/ferry",
        "viewerPermission": permission,
        "viewerDefaultMergeMethod": "SQUASH",
        "mergeCommitAllowed": true,
        "squashMergeAllowed": true,
        "rebaseMergeAllowed": false,
        "pullRequest": pull,
    })
}

/// What only a read of one pull request says of merging it.
fn messages() -> Value {
    json!({
        "mergeQueueEntry": null,
        "lastQueued": { "nodes": [] },
        "mergeTitle": "Merge pull request #12 from ferry/bell",
        "mergeBody": "Ring the bell\r\nat noon",
        "squashTitle": "Ring the bell at noon (#12)",
        "squashBody": "",
    })
}

/// A pull request last updated on the day of its number, as GitHub answers and as it should read.
fn quiet(number: usize) -> (Value, PullRequestSummary) {
    let updated = day(number as u32);
    let answer = json!({
        "id": format!("pull-{number}"),
        "number": number,
        "url": format!("https://github.com/ferry/ferry/pull/{number}"),
        "title": "Ring the bell at noon",
        "author": null,
        "state": "OPEN",
        "isDraft": true,
        "baseRefName": "main",
        "baseRefOid": "ba5e",
        "baseRef": null,
        "headRefName": "bell",
        "headRefOid": "bead",
        "additions": 3,
        "deletions": 1,
        "changedFiles": 1,
        "files": { "nodes": [{ "path": "src/bell.rs" }] },
        "labels": { "nodes": [] },
        "updatedAt": updated,
        "mergeable": "UNKNOWN",
        "mergeStateStatus": "UNKNOWN",
        "isMergeQueueEnabled": false,
        "mergeQueue": null,
        "viewerLatestReviewRequest": null,
        "latestReviews": { "nodes": [] },
        "latestOpinionatedReviews": { "nodes": [] },
        "stack": null,
        "commits": { "nodes": [
            { "commit": { "committedDate": day(1), "checkSuites": { "nodes": [] } } },
        ] },
        "statusCheckRollup": null,
    });
    let pull = PullRequestSummary {
        id: ForgeId(format!("pull-{number}")),
        number,
        url: format!("https://github.com/ferry/ferry/pull/{number}"),
        title: "Ring the bell at noon".into(),
        author: "ghost".into(),
        state: PullRequestState::Open,
        draft: true,
        base: "main".into(),
        base_commit: "ba5e".into(),
        head: "bell".into(),
        head_commit: "bead".into(),
        head_ref: format!("refs/pull/{number}/head"),
        added: 3,
        removed: 1,
        files: 1,
        paths: ChangedPaths::from_iter([Path::new("src/bell.rs").into()]),
        labels: Vec::new(),
        updated: at(&updated),
        pushed: at(&day(1)),
        checks: Checks::default(),
        conflicts: false,
        reviews: Vec::new(),
        wants_you: false,
        stack: Vec::new(),
    };
    (answer, pull)
}

/// A pull request with something in every field, stacked on one that merged. Its newest commit was
/// made on the 2nd and pushed on the 4th. Amal approved it, then only commented. Noor was
/// asked to look again, which leaves them out of the latest reviews.
fn busy() -> (Value, PullRequestSummary) {
    let (answer, pull) = quiet(12);
    let review =
        |by, state, date| json!({ "author": person(by), "state": state, "submittedAt": day(date) });
    let suite = |number: u64| {
        json!({
            "id": format!("suite-{number}"),
            "createdAt": day(4),
            "app": { "slug": "github-actions" },
            "workflowRun": {
                "runNumber": number, "event": "pull_request", "workflow": { "id": "ci" },
            },
        })
    };
    let build = |number, conclusion| {
        json!({
            "__typename": "CheckRun",
            "name": "build",
            "conclusion": conclusion,
            "startedAt": day(4),
            "completedAt": day(5),
            "detailsUrl": "https://github.com/ferry/ferry/job/1",
            "checkSuite": suite(number),
        })
    };
    let status = json!({
        "__typename": "StatusContext", "context": "harbor", "state": "PENDING", "targetUrl": null,
        "isRequired": true,
    });
    let contexts = [build(6, "FAILURE"), build(7, "SUCCESS"), status];
    let stacked = |position, number, state| json!({ "position": position, "pullRequest": { "number": number, "state": state } });
    let answer = with(
        answer,
        json!({
            "author": person("vera"),
            "isDraft": false,
            "labels": { "nodes": [{ "name": "Quick win", "color": "1c8c54" }] },
            "mergeable": "CONFLICTING",
            "mergeStateStatus": "BLOCKED",
            "viewerLatestReviewRequest": { "id": "request" },
            "latestReviews": { "nodes": [review("amal", "COMMENTED", 9)] },
            "latestOpinionatedReviews": { "nodes": [
                review("noor", "CHANGES_REQUESTED", 6), review("amal", "APPROVED", 7),
            ] },
            "stack": { "entries": { "nodes": [
                stacked(3, 10, "OPEN"), stacked(1, 5, "MERGED"), stacked(2, 12, "OPEN"),
            ] } },
            "commits": { "nodes": [ { "commit": {
                "committedDate": day(2),
                "checkSuites": { "nodes": [{ "createdAt": day(4) }] },
            } } ] },
            "statusCheckRollup": { "id": "rollup", "contexts": page(&contexts) },
        }),
    );
    let review = |by: &'static str, verdict, date| Review {
        by: by.into(),
        verdict,
        at: at(&day(date)),
    };
    let pull = PullRequestSummary {
        author: "vera".into(),
        draft: false,
        labels: vec![Label {
            name: "Quick win".into(),
            color: [0x1c, 0x8c, 0x54],
        }],
        pushed: at(&day(4)),
        checks: Checks {
            passed: 1,
            failed: 0,
            running: 1,
        },
        conflicts: true,
        reviews: vec![
            review("amal", Verdict::Approved, 9),
            review("noor", Verdict::ChangesRequested, 6),
        ],
        wants_you: true,
        stack: vec![12, 10],
        ..pull
    };
    (answer, pull)
}

const HUNK: &str = "@@ -1,4 +1,5 @@\n one\n two\n-three\n+3\n four\n+five";

/// A thread with one comment, by Noor.
fn thread(id: &str, changes: Value) -> Value {
    let comment = json!({
        "id": format!("comment-{id}"),
        "author": person("noor"),
        "body": "Why?",
        "createdAt": day(6),
        "state": "SUBMITTED",
        "diffHunk": HUNK,
    });
    let thread = json!({
        "id": id,
        "path": "src/bell.rs",
        "subjectType": "LINE",
        "isResolved": false,
        "viewerCanReply": true,
        "viewerCanResolve": false,
        "viewerCanUnresolve": false,
        "line": null,
        "diffSide": "RIGHT",
        "startLine": null,
        "startDiffSide": null,
        "originalLine": 5,
        "originalStartLine": null,
        "comments": page(&[comment]),
    });
    with(thread, changes)
}

fn read_thread(id: &str, place: ReviewPlace) -> ReviewThread {
    ReviewThread {
        path: "src/bell.rs".into(),
        place,
        comments: vec![ReviewComment {
            author: "noor".into(),
            text: "Why?".into(),
            on_forge: Some(CommentOnForge {
                id: ForgeId(format!("comment-{id}")),
                at: at(&day(6)),
                pending: false,
            }),
        }],
        resolved: false,
        on_forge: Some(ThreadOnForge {
            id: ForgeId(id.into()),
            can_reply: true,
            can_resolve: false,
        }),
    }
}

/// The one under [`busy`] in its stack, which merged.
fn merged() -> (Value, PullRequestSummary) {
    let (answer, pull) = quiet(5);
    let answer = with(answer, json!({ "state": "MERGED", "isDraft": false }));
    let pull = PullRequestSummary {
        state: PullRequestState::Merged,
        draft: false,
        ..pull
    };
    (answer, pull)
}

/// Every one in the stack of [`busy`], as GitHub answers and as they should read.
fn whole_stack() -> (Value, Vec<PullRequestSummary>) {
    let ((busy, pull), (last, last_pull)) = (busy(), quiet(10));
    let entries = [(3, last), (1, merged().0), (2, busy)];
    let entries = entries.map(|(at, pull)| json!({ "position": at, "pullRequest": pull }));
    let brief = |pull: PullRequestSummary| PullRequestSummary {
        paths: ChangedPaths::default(),
        labels: Vec::new(),
        pushed: pull.updated,
        checks: Checks::default(),
        conflicts: false,
        reviews: Vec::new(),
        wants_you: false,
        stack: Vec::new(),
        ..pull
    };
    let pulls = [merged().1, pull, last_pull].map(brief).into();
    (json!({ "entries": { "nodes": entries } }), pulls)
}

/// [`busy`] with what was said about it. Its second page of threads is [`more_threads`].
fn discussed() -> (Value, PullRequest) {
    let (answer, pull) = busy();
    let on_lines = json!({
        "line": 12, "startLine": 10, "startDiffSide": "LEFT",
        "isResolved": true, "viewerCanUnresolve": true,
    });
    let remark = |id: &str, by: Value, state: Option<&str>, date, body: &str| {
        let date = day(date);
        let remark = json!({ "id": id, "author": by, "body": body });
        match state {
            None => with(remark, json!({ "createdAt": date })),
            Some(state) => with(remark, json!({ "state": state, "submittedAt": date })),
        }
    };
    let bot = json!({ "__typename": "Bot", "login": "tide" });
    let mut unsent = remark("unsent", person("vera"), Some("PENDING"), 9, "Not yet.");
    unsent["submittedAt"] = Value::Null;
    let commit = |sha: &str, author| json!({ "commit": { "oid": sha, "author": author } });
    let reviewer = |fields: Value| json!({ "requestedReviewer": fields });
    let answer = with(
        answer,
        json!({
            "wholeStack": whole_stack().0,
            "reviewDecision": "CHANGES_REQUESTED",
            "mergedAt": null,
            "mergedBy": null,
            "viewerCanUpdate": true,
            "viewerCanClose": true,
            "viewerCanReopen": false,
            "body": "Only at *noon*.",
            "newest": { "nodes": [
                commit("cafe", json!({ "name": "Vera", "user": { "login": "vera" } })),
                commit("bead", json!({ "name": "Tide", "user": null })),
            ] },
            "reviewRequests": page(&[
                reviewer(json!({ "login": "vera" })), reviewer(json!({ "name": "Deck crew" })),
            ]),
            "reviewThreads": page_before("more", &[thread("on-lines", on_lines)]),
            "comments": page(&[remark("covered", bot, None, 8, "All tested.")]),
            "reviews": page(&[
                remark("changes", person("noor"), Some("CHANGES_REQUESTED"), 6, "Close."),
                remark("only-threads", person("amal"), Some("COMMENTED"), 6, ""),
                remark("approved", person("amal"), Some("APPROVED"), 7, ""),
                unsent,
            ]),
        }),
    );
    let answer = with(answer, messages());
    let mut on_lines = read_thread(
        "on-lines",
        ReviewPlace::Lines {
            first: DiffLine::Old(9),
            last: DiffLine::New(11),
        },
    );
    on_lines.resolved = true;
    on_lines.on_forge.as_mut().unwrap().can_resolve = true;
    let mut on_file = read_thread("on-file", ReviewPlace::File);
    let unsent = on_file.comments[0].on_forge.as_mut();
    unsent.unwrap().pending = true;
    let outdated = ReviewPlace::Outdated("-three\n+3\n four\n+five".into());
    let remark = |id: &str, author: &str, verdict, date, text: &str| Remark {
        id: ForgeId(id.into()),
        author: author.into(),
        by_bot: author == "tide",
        text: text.into(),
        at: at(&day(date)),
        verdict,
    };
    let full = PullRequest {
        pull,
        me: "vera".into(),
        description: "Only at *noon*.".into(),
        checks: vec![
            Check {
                name: "build".into(),
                state: CheckState::Passed,
                started: Some(at(&day(4))),
                ended: Some(at(&day(5))),
                log: Some("https://github.com/ferry/ferry/job/1".into()),
                required: false,
            },
            Check {
                name: "harbor".into(),
                state: CheckState::Running,
                started: None,
                ended: None,
                log: None,
                required: true,
            },
        ],
        commits: [("cafe", "vera"), ("bead", "Tide")]
            .map(|(sha, author)| CommitOnForge {
                sha: sha.into(),
                author: author.into(),
            })
            .into(),
        waiting_on: vec!["vera".into(), "Deck crew".into()],
        threads: vec![on_lines, on_file, read_thread("outdated", outdated)],
        remarks: vec![
            remark(
                "changes",
                "noor",
                Some(Verdict::ChangesRequested),
                6,
                "Close.",
            ),
            remark("approved", "amal", Some(Verdict::Approved), 7, ""),
            remark("covered", "tide", None, 8, "All tested."),
        ],
        stack: whole_stack().1,
        can: vec![StateChange::ConvertToDraft, StateChange::Close],
        mergeable: Some(Mergeable::Blocked(Block::Checks(1))),
        ways: vec![
            Merge {
                method: MergeMethod::Squash,
                title: "Ring the bell at noon (#12)".into(),
                body: String::new(),
            },
            Merge {
                method: MergeMethod::MergeCommit,
                title: "Merge pull request #12 from ferry/bell".into(),
                body: "Ring the bell\nat noon".into(),
            },
        ],
        queue: None,
        merged: None,
    };
    (answer, full)
}

/// What only a read of one pull request asks for, when it has nothing there.
fn nothing_said() -> Value {
    let nothing = json!({
        "wholeStack": null,
        "reviewDecision": null,
        "mergedAt": null,
        "mergedBy": null,
        "viewerCanUpdate": true,
        "viewerCanClose": false,
        "viewerCanReopen": false,
        "body": "",
        "newest": { "nodes": [] },
        "reviewRequests": page(&[]),
        "reviewThreads": page(&[]),
        "comments": page(&[]),
        "reviews": page(&[]),
    });
    with(nothing, messages())
}

fn more_threads() -> Value {
    let mut on_file = thread("on-file", json!({ "subjectType": "FILE" }));
    on_file["comments"]["nodes"][0]["state"] = "PENDING".into();
    page(&[on_file, thread("outdated", json!({}))])
}

/// A commit on a branch that isn't the default one, which an older pull request took in later.
const MERGED_ELSEWHERE: &str = "e15e";
/// A commit in this fork that came with one of the original's pull requests.
const FROM_ORIGINAL: &str = "f0f0";

/// A GitHub with [`busy`], a quiet pull request and the stack of [`Queued`] open, and a page for each
/// two. Everything but the quiet one can be written on.
fn github() -> GitHub {
    let discussed = Mutex::new(Discussed::new(discussed().0, more_threads()));
    let queued = Mutex::new(Queued::default());
    let api = api(move |request| {
        let mut discussed = discussed.lock().unwrap();
        let mut queued = queued.lock().unwrap();
        let body = match request {
            Request::Query(body) => body,
            Request::Post(..) => unreachable!("the contract posts nothing"),
            Request::Get(path) => return Ok(discussed.merging(&path)),
            Request::Put(path, input) => {
                let input: Value = serde_json::from_str(&input)?;
                if input["merge_action"] == "merge_queue" {
                    return Ok(queued.enqueue(&path, &input));
                }
                return Ok(discussed.merge(&path, &input));
            }
        };
        let body: Value = serde_json::from_str(&body)?;
        let query = body["query"].as_str().unwrap();
        let variables = &body["variables"];
        if let Some(change) = query.split_once("changed: ") {
            let (mutation, _) = change.1.split_once('(').unwrap();
            let input = &variables["input"];
            if Queued::has(&input["id"]) || Queued::has(&input["pullRequestId"]) {
                return Ok(ok(queued.change(mutation, input)));
            }
            return Ok(ok(discussed.change(mutation, input)));
        }
        if query.starts_with("query Page") {
            assert_eq!(variables["after"], "more");
            return Ok(ok(
                json!({ "data": { "node": { "page": discussed.more_threads() } } }),
            ));
        }
        if query.starts_with("query Pending") {
            assert_eq!(variables["id"], "pull-12");
            return Ok(ok(json!({ "data": { "node": discussed.pending() } })));
        }
        if query.starts_with("query Queued") {
            let number = variables["id"]
                .as_str()
                .and_then(|id| id.strip_prefix("pull-"));
            let pull = queued.pull(number.unwrap().parse()?);
            return Ok(ok(json!({ "data": { "node": pull } })));
        }
        let (repository, errors) = if query.starts_with("query Open") {
            let [lowest, middle, highest] = queued::go_through_one().map(|(answer, _)| answer);
            let pulls = match variables["after"].as_str() {
                None => page_before("second", &[busy().0, quiet(10).0]),
                Some("second") => page_before("third", &[highest, middle]),
                Some("third") => page(&[lowest]),
                Some(after) => panic!("no part starts at {after}"),
            };
            let pulls = with(pulls, json!({ "totalCount": 5 }));
            (json!({ "pullRequests": pulls }), json!([]))
        } else if query.starts_with("query CameWith") {
            let pull = discussed.pull();
            let of = |repository: &str, number: u64, state: &str| {
                let repository = json!({ "nameWithOwner": repository });
                let answer = json!({ "repository": repository, "number": number, "state": state });
                with(pull.clone(), answer)
            };
            let here = "ferry/ferry";
            let pulls = match variables["commit"].as_str() {
                // The one stacked on it has its commits too.
                Some(commit) if pull["headRefOid"] == commit => {
                    Some(vec![of(here, 13, "OPEN"), of(here, 12, "OPEN")])
                }
                Some(MERGED_ELSEWHERE) => Some(vec![of(here, 9, "OPEN"), of(here, 14, "MERGED")]),
                Some(FROM_ORIGINAL) => Some(vec![of("harbor/ferry", 6, "MERGED")]),
                _ => None,
            };
            let commit = pulls.map(|pulls| json!({ "associatedPullRequests": { "nodes": pulls } }));
            (
                json!({ "nameWithOwner": here, "object": commit }),
                json!([]),
            )
        } else if query.starts_with("query Steps") {
            let step = json!({ "compare": { "behindBy": 0 } });
            (json!({ "pair0": step, "pair1": step }), json!([]))
        } else if query.starts_with("query Before") {
            let pull = match variables["number"].as_u64() {
                Some(number @ 2..=4) => queued.pull(number),
                Some(12) => discussed.before(),
                number => panic!("{number:?} can't merge"),
            };
            (repository_with("WRITE", pull), json!([]))
        } else if variables["number"] == 12 {
            (repository_with("WRITE", discussed.pull()), json!([]))
        } else if variables["number"] == 5 {
            let pull = with(merged().0, nothing_said());
            (repository_with("WRITE", pull), json!([]))
        } else if let Some(number @ 2..=4) = variables["number"].as_u64() {
            (repository_with("WRITE", queued.pull(number)), json!([]))
        } else {
            let error = json!({ "type": "NOT_FOUND", "message": "No such pull request" });
            (repository_with("WRITE", Value::Null), json!([error]))
        };
        let data = json!({ "viewer": { "login": "vera" }, "repository": repository });
        Ok(ok(json!({ "data": data, "errors": errors })))
    });
    github_with(api)
}

#[test]
fn a_commit_came_with_the_one_that_merged_it_here() {
    let github = github();
    let repository = github.find(&["github.com/ferry/ferry".into()]);
    let repository = repository.unwrap().unwrap();
    let number = |commit| {
        let pull = github.came_with(&repository, commit).unwrap();
        pull.map(|pull| pull.number)
    };
    assert_eq!(number(MERGED_ELSEWHERE), Some(14));
    assert_eq!(number(FROM_ORIGINAL), None);
}

model::forge_contract!(keeps_the_forge_contract, |check| {
    let [lowest, middle, highest] = queued::go_through_one().map(|(_, pull)| pull);
    let served = Served {
        remote: "github.com/ferry/ferry".into(),
        queues: [&lowest, &middle, &highest].map(|pull| pull.number),
        open: vec![busy().1, quiet(10).1, highest, middle, lowest],
        full: discussed().1,
    };
    check(&github(), &served);
});

#[test]
fn a_repository_the_token_cant_see_says_who_is_signed_in() {
    let repository = github().find(&["github.com/ferry/ferry".into()]);
    let repository = repository.unwrap().unwrap();
    for kind in ["NOT_FOUND", "FORBIDDEN"] {
        let api = api(move |_| {
            let error = json!({ "type": kind, "message": "It isn't yours to see" });
            let data = json!({ "viewer": { "login": "vera" }, "repository": null });
            Ok(ok(json!({ "data": data, "errors": [error] })))
        });
        let hidden = ForgeProblem::Hidden {
            me: "vera".into(),
            token: TokenSource::Variable("GH_TOKEN"),
        };
        fails_with(hidden, &github_with(api), &repository);
    }
}

#[test]
fn a_token_that_cant_name_teams_reads_the_rest() {
    let asked = Mutex::new(0);
    let api = api(move |request| {
        let Request::Query(body) = request else {
            panic!("it knows who is signed in");
        };
        if body.contains("query Page") {
            return Ok(ok(
                json!({ "data": { "node": { "page": more_threads() } } }),
            ));
        }
        *asked.lock().unwrap() += 1;
        if body.contains("on Team") {
            let error = json!({ "type": "INSUFFICIENT_SCOPES", "message": "It takes read:org" });
            return Ok(ok(json!({ "errors": [error] })));
        }
        assert_eq!(*asked.lock().unwrap(), 2);
        let mut pull = discussed().0;
        pull["reviewRequests"]["nodes"][1]["requestedReviewer"] = json!({});
        let data =
            json!({ "viewer": { "login": "vera" }, "repository": repository_with("READ", pull) });
        Ok(ok(json!({ "data": data })))
    });
    let github = github_with(api);
    let repository = github.find(&["github.com/ferry/ferry".into()]);
    let read = github.pull_request(&repository.unwrap().unwrap(), 12);
    assert_eq!(read.unwrap().waiting_on, ["vera", "A team"]);
}

#[test]
fn lists_the_token_cant_see_read_as_empty() {
    let api = api(|_| {
        let hidden = json!({
            "reviewThreads": { "pageInfo": { "hasNextPage": false }, "nodes": null },
            "reviewRequests": null,
            "reviews": null,
        });
        let pull = with(discussed().0, hidden);
        let error = json!({ "type": "FORBIDDEN", "message": "It isn't yours to see" });
        let data =
            json!({ "viewer": { "login": "vera" }, "repository": repository_with("READ", pull) });
        Ok(ok(json!({ "data": data, "errors": [error] })))
    });
    let github = github_with(api);
    let repository = github.find(&["github.com/ferry/ferry".into()]);
    let read = github.pull_request(&repository.unwrap().unwrap(), 12);
    let mut expected = discussed().1;
    expected.threads.clear();
    expected.waiting_on.clear();
    expected.mergeable = None;
    expected.remarks.retain(|remark| remark.id.0 == "covered");
    assert_eq!(read.unwrap(), expected);
}

#[test]
fn a_review_started_for_a_reply_stays_when_github_doesnt_answer() {
    let started = Mutex::new(Vec::new());
    let api = api(move |request| {
        let Request::Query(body) = request else {
            panic!("it knows who is signed in");
        };
        if body.contains("query Pending") {
            let reviews = json!({ "nodes": *started.lock().unwrap() });
            return Ok(ok(json!({ "data": { "node": { "reviews": reviews } } })));
        }
        if body.contains("changed: addPullRequestReview(") {
            let empty = json!({ "id": "started", "body": "", "comments": { "totalCount": 0 } });
            started.lock().unwrap().push(empty.clone());
            let changed = json!({ "pullRequestReview": empty });
            return Ok(ok(json!({ "data": { "changed": changed } })));
        }
        // The reply may still get into the review, so deleting that could lose it.
        assert!(body.contains("changed: addPullRequestReviewThreadReply("));
        Ok(Reply {
            status: 502,
            ..Default::default()
        })
    });
    let [pull, thread] = ["pull-12", "on-lines"].map(|id| ForgeId(id.into()));
    let reply = github_with(api).reply(&pull, &thread, "Because.", true);
    let error = reply.unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&WriteProblem::Unanswered));
}
