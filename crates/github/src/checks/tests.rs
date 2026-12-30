use serde_json::{Value, json};

use super::*;
use crate::{
    api::Request,
    test_support::{api, ok},
};

/// A check from the `number`th run of `workflow`, which a pull request started.
fn run(workflow: &str, number: u64, name: &str, conclusion: &str) -> Value {
    json!({
        "__typename": "CheckRun",
        "name": name,
        "conclusion": conclusion,
        "checkSuite": {
            "id": format!("{workflow}-{number}"),
            "createdAt": "2026-03-01T08:00:00Z",
            "workflowRun": {
                "runNumber": number, "event": "pull_request", "workflow": { "id": workflow },
            },
        },
    })
}

/// What's left of `contexts`, by name.
fn left(contexts: &[Value]) -> Vec<(String, CheckState)> {
    let page = json!({ "pageInfo": { "hasNextPage": false }, "nodes": contexts });
    let rollup = json!({ "id": "rollup", "contexts": page });
    let api = api(|_| panic!("it has every check"));
    let checks = read(&api, serde_json::from_value(rollup).unwrap(), None).unwrap();
    let named = checks.into_iter();
    named.map(|it| (it.name.to_string(), it.state)).collect()
}

#[test]
fn a_newer_run_replaces_the_same_check_and_every_cancelled_one() {
    let checks = left(&[
        run("ci", 6, "build", "FAILURE"),
        run("ci", 6, "test (${{ matrix.os }})", "CANCELLED"),
        run("ci", 6, "docs", "FAILURE"),
        run("ci", 7, "build", "SUCCESS"),
    ]);
    let expected = [("docs", CheckState::Failed), ("build", CheckState::Passed)];
    assert_eq!(checks, expected.map(|(name, state)| (name.into(), state)));
}

#[test]
fn checks_that_only_share_a_name_are_all_kept() {
    let mut pushed = run("ci", 9, "build", "SUCCESS");
    pushed["checkSuite"]["workflowRun"]["event"] = "push".into();
    let checks = [
        run("ci", 7, "build", "SUCCESS"),
        run("ci", 7, "build", "FAILURE"),
        run("release", 8, "build", "CANCELLED"),
        pushed,
    ];
    assert_eq!(left(&checks).len(), checks.len());
}

#[test]
fn checks_past_the_first_page_are_read_too() {
    let api = api(|request| {
        let Request::Query(body) = request else {
            panic!("only queries are expected");
        };
        let body: Value = serde_json::from_str(&body)?;
        assert_eq!(
            body["variables"],
            json!({ "id": "rollup", "after": "more" })
        );
        let query = body["query"].as_str().unwrap();
        assert!(query.contains("isRequired(pullRequestNumber: 9)"));
        let page = json!({
            "pageInfo": { "hasNextPage": false }, "nodes": [run("ci", 7, "docs", "SUCCESS")],
        });
        Ok(ok(json!({ "data": { "node": { "page": page } } })))
    });
    let first = json!({
        "pageInfo": { "hasNextPage": true, "endCursor": "more" },
        "nodes": [run("ci", 7, "build", "SUCCESS")],
    });
    let rollup = json!({ "id": "rollup", "contexts": first });
    let checks = read(&api, serde_json::from_value(rollup).unwrap(), Some(9)).unwrap();
    let names: Vec<_> = checks.iter().map(|check| check.name.as_ref()).collect();
    assert_eq!(names, ["build", "docs"]);
}
