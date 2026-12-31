//! What GitHub says of a pull request and those under it, and what that comes to.

use std::time::Duration;

use model::{DropReason, Dropped, MergedBy, QueuePlace, UnderBlock};

use super::{
    queued::{entry, left, queue_itself},
    *,
};

/// Number 3 and what's under it on an invented GitHub, for someone who may write.
struct Asked {
    pull: Value,
    /// From the one that merges first, without number 3.
    under: Vec<Value>,
    /// How many commits number 3 is behind the one below it.
    behind: usize,
    /// Whether GitHub keeps to itself how far behind number 2 is.
    keeps_one: bool,
    permission: &'static str,
    /// Whether GitHub breaks down when it's asked how far behind they are.
    breaks_down: bool,
    /// Whether the stack is so long that number 3 isn't in what was read of it.
    left_out: bool,
}

fn up(number: usize, state: &str) -> Value {
    let up = json!({
        "isDraft": false, "mergeStateStatus": state, "headRefName": format!("bell-{number}"),
    });
    with(quiet(number).0, up)
}

impl Asked {
    fn new(state: &str) -> Self {
        Self {
            pull: with(up(3, state), nothing_said()),
            under: Vec::new(),
            behind: 0,
            keeps_one: false,
            permission: "WRITE",
            breaks_down: false,
            left_out: false,
        }
    }

    fn with(mut self, changes: Value) -> Self {
        self.pull = with(self.pull, changes);
        self
    }

    fn on(mut self, under: &[Value]) -> Self {
        self.under = under.to_vec();
        self
    }

    fn read(self) -> PullRequest {
        let own = (!self.left_out).then(|| up(3, "CLEAN"));
        let stack = self.under.into_iter().chain(own).enumerate();
        let entries: Vec<_> = stack
            .map(|(at, pull)| json!({ "position": at + 1, "pullRequest": pull }))
            .collect();
        let entries = json!({ "entries": { "nodes": entries } });
        let pull = with(self.pull, json!({ "wholeStack": entries }));
        let api = api(move |request| {
            let Request::Query(body) = request else {
                panic!("it knows who is signed in");
            };
            let body: Value = serde_json::from_str(&body)?;
            let query = body["query"].as_str().unwrap();
            let repository = if query.starts_with("query Steps") {
                if self.breaks_down {
                    return Ok(Reply {
                        status: 502,
                        ..Reply::default()
                    });
                }
                let variables = &body["variables"];
                assert_eq!(variables["below0"], "refs/heads/bell-1");
                assert_eq!(variables["above1"], "bell-3");
                let compare = (!self.keeps_one).then(|| json!({ "behindBy": 0 }));
                json!({
                    "pair0": { "compare": compare },
                    "pair1": { "compare": { "behindBy": self.behind } },
                })
            } else {
                assert!(query.contains("isRequired(pullRequestNumber: 3)"));
                repository_with(self.permission, pull.clone())
            };
            let data = json!({ "viewer": { "login": "vera" }, "repository": repository });
            Ok(ok(json!({ "data": data })))
        });
        let github = github_with(api);
        let repository = github.find(&["github.com/ferry/ferry".into()]);
        let repository = repository.unwrap().unwrap();
        github.pull_request(&repository, 3).unwrap()
    }

    fn mergeable(self) -> Option<Mergeable> {
        self.read().mergeable
    }
}

#[test]
fn a_check_that_doesn_t_have_to_pass_blocks_nothing() {
    for state in ["CLEAN", "UNSTABLE", "HAS_HOOKS"] {
        assert_eq!(Asked::new(state).mergeable(), Some(Mergeable::Ready));
    }
    assert_eq!(Asked::new("UNKNOWN").mergeable(), Some(Mergeable::Unknown));
}

#[test]
fn what_blocks_it_is_told_from_the_rest_of_the_answer() {
    let decided = |decision| Asked::new("BLOCKED").with(json!({ "reviewDecision": decision }));
    let blocked = [
        (Asked::new("DIRTY"), Block::Conflicts),
        (Asked::new("BEHIND"), Block::Behind),
        (decided("CHANGES_REQUESTED"), Block::ChangesRequested),
        (decided("REVIEW_REQUIRED"), Block::NeedsApproval),
        (decided("APPROVED"), Block::Rule),
    ];
    for (asked, block) in blocked {
        assert_eq!(asked.mergeable(), Some(Mergeable::Blocked(block)));
    }
}

#[test]
fn one_under_it_that_can_t_merge_blocks_it() {
    let closed = with(up(2, "CLEAN"), json!({ "state": "CLOSED" }));
    let draft = with(up(2, "CLEAN"), json!({ "isDraft": true }));
    for (under, block) in [
        (closed, UnderBlock::Closed),
        (draft, UnderBlock::Draft),
        (up(2, "DIRTY"), UnderBlock::Conflicts),
        (up(2, "BLOCKED"), UnderBlock::Other),
    ] {
        let asked = Asked::new("DIRTY").on(&[up(1, "CLEAN"), under]);
        let block = Block::Under(2, block);
        assert_eq!(asked.mergeable(), Some(Mergeable::Blocked(block)));
    }
}

#[test]
fn a_stack_has_to_be_in_step_and_known() {
    let on = |state| Asked::new("CLEAN").on(&[up(1, state), up(2, "CLEAN")]);
    assert_eq!(on("CLEAN").mergeable(), Some(Mergeable::Ready));
    assert_eq!(on("UNKNOWN").mergeable(), Some(Mergeable::Unknown));
    let behind = Asked {
        behind: 2,
        ..on("CLEAN")
    };
    let out_of_step = Mergeable::Blocked(Block::OutOfStep);
    assert_eq!(behind.mergeable(), Some(out_of_step));
}

#[test]
fn what_github_doesn_t_answer_leaves_the_rest_of_the_page() {
    let asked = |state| Asked {
        breaks_down: true,
        ..Asked::new(state).on(&[up(1, "CLEAN"), up(2, "CLEAN")])
    };
    assert_eq!(asked("CLEAN").mergeable(), Some(Mergeable::Unknown));
    let behind = Mergeable::Blocked(Block::Behind);
    assert_eq!(asked("BEHIND").mergeable(), Some(behind));
}

#[test]
fn one_step_github_keeps_to_itself_isn_t_called_in_step() {
    let asked = |behind| Asked {
        behind,
        keeps_one: true,
        ..Asked::new("CLEAN").on(&[up(1, "CLEAN"), up(2, "CLEAN")])
    };
    assert_eq!(asked(0).mergeable(), Some(Mergeable::Unknown));
    let out_of_step = Mergeable::Blocked(Block::OutOfStep);
    assert_eq!(asked(1).mergeable(), Some(out_of_step));
}

#[test]
fn one_left_out_of_its_own_stack_can_t_merge() {
    let long = Asked {
        left_out: true,
        ..Asked::new("CLEAN").on(&[up(1, "CLEAN")])
    };
    let blocked = Mergeable::Blocked(Block::LongStack);
    assert_eq!(long.mergeable(), Some(blocked));
}

#[test]
fn someone_who_can_only_read_isn_t_told_about_merging() {
    let reader = Asked {
        permission: "READ",
        ..Asked::new("CLEAN")
    };
    assert_eq!(reader.mergeable(), None);
}

fn queue(seconds: u64) -> Value {
    json!({
        "isMergeQueueEnabled": true,
        "mergeQueue": { "nextEntryEstimatedTimeToMerge": seconds },
    })
}

#[test]
fn a_stack_goes_through_the_queue_of_the_branch_it_ends_up_on() {
    let merged = with(up(4, "CLEAN"), json!({ "state": "MERGED" }));
    let lowest = with(up(1, "CLEAN"), queue(638));
    let stacked = Asked::new("CLEAN").on(&[merged, lowest, up(2, "CLEAN")]);
    let full = stacked.read();
    let wait = full.queue.as_ref().and_then(|queue| queue.wait);
    assert_eq!(wait, Some(Duration::from_secs(638)));
    assert_eq!(full.mergeable, Some(Mergeable::Ready));
    assert_eq!(Asked::new("CLEAN").read().queue, None);
}

#[test]
fn anyone_sees_its_place_but_only_someone_who_may_merge_takes_it_out() {
    let queued = |permission, state| Asked {
        permission,
        ..Asked::new("UNKNOWN").with(entry("noor", state))
    };
    let full = queued("READ", "AWAITING_CHECKS").read();
    let place = QueuePlace {
        position: Some(1),
        checking: true,
        left: Some(Duration::from_secs(323)),
        mine: false,
    };
    assert_eq!(full.queued(), Some(place));
    let leave = StateChange::LeaveQueue;
    assert!(!full.can.contains(&leave));
    for state in ["LOCKED", "MERGEABLE", "UNMERGEABLE"] {
        assert!(!queued("READ", state).read().queued().unwrap().checking);
    }
    let full = queued("WRITE", "QUEUED").read();
    assert!(!full.queued().unwrap().checking);
    assert_eq!((full.can.first(), full.mergeable), (Some(&leave), None));
}

#[test]
fn how_it_left_the_queue_is_told_unless_the_person_knows() {
    let asked = || Asked::new("CLEAN").with(queue(638));
    let dropped = |changes| asked().with(changes).read().queue.unwrap().dropped;
    let tide = || json!({ "__typename": "Bot", "login": "tide" });
    for (reason, by, why) in [
        ("failed_checks", queue_itself(), DropReason::ChecksFailed),
        (
            "checks_timed_out",
            queue_itself(),
            DropReason::ChecksTookTooLong,
        ),
        ("merge_conflict", queue_itself(), DropReason::Conflicts),
        ("stack_invalidated", queue_itself(), DropReason::Under),
        ("manual", queue_itself(), DropReason::Closed),
        ("manual", tide(), DropReason::TakenOut("tide".into())),
        (
            "manual",
            person("github-merge-queue"),
            DropReason::TakenOut("github-merge-queue".into()),
        ),
        (
            "manual",
            person("noor"),
            DropReason::TakenOut("noor".into()),
        ),
        ("queue_cleared", queue_itself(), DropReason::Other),
    ] {
        let at = at(&day(9));
        assert_eq!(dropped(left(reason, by)), Some(Dropped { at, why }));
    }
    assert_eq!(dropped(left("manual", person("vera"))), None);
    assert_eq!(dropped(left("merged", queue_itself())), None);
    let back = with(
        left("failed_checks", queue_itself()),
        entry("vera", "QUEUED"),
    );
    assert_eq!(dropped(back), None);
}

#[test]
fn a_merged_one_says_who_merged_it() {
    let merged = json!({ "state": "MERGED", "mergedAt": day(8), "mergedBy": person("noor") });
    let full = Asked::new("UNKNOWN").with(merged).read();
    let by = MergedBy {
        name: "noor".into(),
        at: at(&day(8)),
    };
    assert_eq!((full.merged, full.mergeable), (Some(by), None));
}

#[test]
fn only_ways_the_branch_it_ends_up_on_allows_are_offered() {
    let ways = |asked: Asked| -> Vec<_> {
        let ways = asked.read().ways.into_iter();
        ways.map(|way| way.method).collect()
    };
    let base = |linear: bool, rules: Value| {
        let rules = json!({ "nodes": rules });
        let rule = json!({ "requiresLinearHistory": linear });
        json!({ "baseRef": { "refUpdateRule": rule, "rules": rules } })
    };
    let on = |base: Value| Asked::new("CLEAN").with(base);
    let both = [MergeMethod::Squash, MergeMethod::MergeCommit];
    let deletion = json!({ "type": "DELETION", "parameters": {} });
    assert_eq!(ways(on(base(false, json!([deletion])))), both);

    let linear = json!({ "type": "REQUIRED_LINEAR_HISTORY", "parameters": null });
    for linear in [base(true, json!([])), base(false, json!([linear]))] {
        assert_eq!(ways(on(linear)), [MergeMethod::Squash]);
    }
    let methods = json!({ "allowedMergeMethods": ["MERGE", "REBASE"] });
    let only = base(
        false,
        json!([{ "type": "PULL_REQUEST", "parameters": methods }]),
    );
    assert_eq!(ways(on(only.clone())), [MergeMethod::MergeCommit]);
    let none = json!([{ "type": "PULL_REQUEST", "parameters": { "allowedMergeMethods": [] } }]);
    let none = base(false, none);
    let queued = on(with(none.clone(), queue(638)));
    assert_eq!(
        queued.mergeable(),
        Some(Mergeable::Ready),
        "the queue has its own"
    );
    let none = on(none).read();
    let blocked = Mergeable::Blocked(Block::NoWay);
    assert_eq!((none.ways, none.mergeable), (vec![], Some(blocked)));

    let lowest = with(up(1, "CLEAN"), only);
    let stacked = on(base(true, json!([]))).on(&[lowest, up(2, "CLEAN")]);
    assert_eq!(ways(stacked), [MergeMethod::MergeCommit]);
}
