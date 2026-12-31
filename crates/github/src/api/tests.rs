use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
};

use model::TokenSource;

use super::*;
use crate::test_support::{TOKEN, api, ok, tokens};

/// What a query fails with when GitHub sends back `reply`, and says the token is vera's.
fn failure(reply: Reply) -> anyhow::Error {
    let api = api(move |request| {
        Ok(match request {
            Request::Query(_) => reply.clone(),
            _ => ok(json!({ "login": "vera" })),
        })
    });
    let answer = api.ask::<Value>("{ viewer { login } }", Value::Null);
    answer.unwrap_err()
}

fn problem(reply: Reply) -> ForgeProblem {
    let error = failure(reply);
    error.downcast().expect("the person can do something")
}

fn refusal(status: u16, message: &str) -> Reply {
    Reply {
        status,
        body: json!({ "message": message }).to_string(),
        remaining: Some(4_000),
        reset: Some(1_900_000_000),
        ..Reply::default()
    }
}

#[test]
fn a_token_github_refuses_says_where_it_came_from() {
    let token = TokenSource::Variable("GH_TOKEN");
    let refused = problem(refusal(401, "Bad credentials"));
    assert_eq!(refused, ForgeProblem::Refused { token });
}

#[test]
fn the_hours_limit_ends_when_github_says_whatever_status_it_comes_with() {
    let message = "API rate limit exceeded";
    let error = json!({ "type": "RATE_LIMITED", "message": message });
    let limited = ForgeProblem::RateLimited {
        until: UNIX_EPOCH + Duration::from_secs(1_900_000_000),
        me: Some("vera".into()),
    };
    for reply in [
        ok(json!({ "errors": [error] })),
        refusal(403, message),
        refusal(429, message),
    ] {
        let used_up = Reply {
            remaining: Some(0),
            reset: Some(1_900_000_000),
            ..reply
        };
        assert_eq!(problem(used_up), limited);
    }
}

#[test]
fn a_burst_waits_as_long_as_github_asks_or_a_minute() {
    let waits = |retry_after| {
        let refused = Reply {
            retry_after,
            ..refusal(403, "You have exceeded a secondary rate limit.")
        };
        let ForgeProblem::RateLimited { until, .. } = problem(refused) else {
            panic!("it isn't about a limit");
        };
        let left = until.duration_since(SystemTime::now()).unwrap();
        left.as_secs_f32().round() as u64
    };
    assert_eq!(waits(Some(300)), 300);
    assert_eq!(waits(None), 60);
}

#[test]
fn a_refusal_that_isnt_about_a_limit_gives_githubs_reason() {
    let error = failure(refusal(403, "Your account is suspended"));
    assert!(!error.is::<ForgeProblem>());
    assert!(error.to_string().contains("Your account is suspended"));
}

#[test]
fn what_the_token_can_see_is_read_without_the_rest() {
    let api = api(|_| {
        let error = json!({ "type": "NOT_FOUND", "path": ["b"], "message": "No such repository" });
        Ok(ok(
            json!({ "data": { "a": 1, "b": null }, "errors": [error] }),
        ))
    });
    let answer: Value = api.ask("{ a b }", Value::Null).unwrap();
    assert_eq!(answer, json!({ "a": 1, "b": null }));
}

#[test]
fn a_null_github_couldnt_explain_isnt_read_as_an_answer() {
    let error = json!({ "message": "Something went wrong" });
    let error = failure(ok(json!({ "data": { "a": null }, "errors": [error] })));
    assert!(error.to_string().contains("Something went wrong"));
}

#[test]
fn a_server_that_isnt_there_is_offline() {
    // Nothing listens on this port of this machine.
    let api = Api::new(tokens(), Http::at("https://127.0.0.1:1"));
    let error = api.ask::<Value>("{ a }", Value::Null).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&ForgeProblem::Offline));
}

#[test]
fn a_token_that_cant_be_sent_stays_out_of_the_error_and_debug() {
    let broken = format!("{TOKEN}\u{7}");
    let cli = crate::cli::Cli::new(Default::default());
    let tokens = Tokens::new(|_| Some(broken.clone()), cli);
    let api = Api::new(tokens, Http::at("https://127.0.0.1:1"));
    let error = api.ask::<Value>("{ a }", Value::Null).unwrap_err();
    for shown in [format!("{error:?}"), format!("{api:?}")] {
        assert!(!shown.contains(TOKEN), "{shown}");
    }
}

/// What a mutation fails with when GitHub sends back `reply`.
fn unchanged(reply: Reply) -> anyhow::Error {
    let api = api(move |_| Ok(reply.clone()));
    let changed = api.change::<Value>("resolveReviewThread", json!({}), "thread { id }");
    changed.unwrap_err()
}

fn refused_change(kind: &str, message: &str) -> anyhow::Error {
    let error = json!({ "type": kind, "message": message });
    unchanged(ok(
        json!({ "data": { "changed": null }, "errors": [error] }),
    ))
}

/// A connection that breaks once the request is out.
#[derive(Debug)]
struct Broken;

impl Transport for Broken {
    fn send(&self, _: &Token, _: Request) -> Result<Reply, NoAnswer> {
        Err(NoAnswer::Unclear(ForgeProblem::Offline.into()))
    }
}

#[test]
fn a_connection_that_breaks_is_offline_only_when_nothing_could_change() {
    let api = Api::new(tokens(), Broken);
    let read = api.ask::<Value>("{ a }", Value::Null).unwrap_err();
    assert_eq!(read.downcast_ref(), Some(&ForgeProblem::Offline));
    let changed = api.change::<Value>("resolveReviewThread", json!({}), "thread { id }");
    let changed = changed.unwrap_err();
    assert_eq!(changed.downcast_ref(), Some(&WriteProblem::Unanswered));
    assert!(!changed.is::<ForgeProblem>());
}

#[test]
fn a_change_github_may_have_made_is_never_called_refused() {
    let broke_down = json!({ "message": "Something went wrong while executing your query" });
    for reply in [
        refusal(502, "Bad gateway"),
        ok("<html>"),
        ok(json!({ "data": null, "errors": [broke_down] })),
        ok(json!({ "data": { "changed": null } })),
    ] {
        let error = unchanged(reply);
        assert_eq!(error.downcast_ref(), Some(&WriteProblem::Unanswered));
    }
    for reply in [
        refusal(403, "Your account is suspended"),
        refusal(401, "Bad credentials"),
    ] {
        assert!(!unchanged(reply).is::<WriteProblem>());
    }
}

/// GitHub said the first to a token with permissions of its own on 2026-12-27.
#[test]
fn a_token_that_can_only_read_is_told_from_a_person_who_may_not_write() {
    let read_only = WriteProblem::ReadOnly {
        token: TokenSource::Variable("GH_TOKEN"),
    };
    for (kind, message) in [
        ("FORBIDDEN", "Resource not accessible by integration"),
        (
            "INSUFFICIENT_SCOPES",
            "Your token has not been granted the required scopes",
        ),
    ] {
        assert_eq!(
            refused_change(kind, message).downcast_ref(),
            Some(&read_only)
        );
    }
    let locked = refused_change("FORBIDDEN", "The conversation is locked");
    assert!(!locked.is::<WriteProblem>());
    assert!(locked.to_string().contains("The conversation is locked"));
}

/// Without it GitHub answers as the oldest version does, which can't merge a stack.
#[test]
fn each_request_names_the_version_it_s_written_for() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
        let head: Vec<_> = lines.by_ref().take_while(|line| !line.is_empty()).collect();
        let answer = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        (&stream).write_all(answer.as_bytes()).unwrap();
        head
    });
    let agent = ureq::Agent::new_with_defaults();
    let api = Api::new(tokens(), Http { agent, address });
    api.rest(Request::Get("user".into())).unwrap();
    let version = "x-github-api-version: 2026-03-10";
    let seen = seen.join().unwrap();
    assert!(seen.iter().any(|line| line.eq_ignore_ascii_case(version)));
}
