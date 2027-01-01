use std::cell::RefCell;

use super::*;

/// What was asked when `https://github.com/0` led to the first of `redirects`, that one to the next and
/// so on, and how it ended.
fn followed(redirects: &[&str]) -> (Vec<String>, Result<()>) {
    let asked = RefCell::new(Vec::new());
    let ask = |address: &Uri| {
        let mut asked = asked.borrow_mut();
        let answer = match redirects.get(asked.len()) {
            Some(next) => Response::builder().status(302).header(LOCATION, *next),
            None => Response::builder(),
        };
        asked.push(address.to_string());
        Ok(answer.body(())?)
    };
    let end = follow("https://github.com/0", |host| host == "github.com", ask);
    (asked.into_inner(), end.map(|_| ()))
}

#[test]
fn a_redirect_is_followed_to_an_allowed_host() {
    let (asked, end) = followed(&["https://github.com/1"]);
    assert!(end.is_ok());
    assert_eq!(asked, ["https://github.com/0", "https://github.com/1"]);
}

#[test]
fn a_redirect_to_another_host_is_never_asked() {
    for next in [
        "https://a.example/1",
        "http://github.com/1",
        "https://github.com@a.example/1",
        "//a.example/1",
        "/1",
    ] {
        let (asked, end) = followed(&["https://github.com/1", next]);
        assert!(end.is_err(), "{next}");
        assert_eq!(asked.len(), 2, "{next}");
    }
}

#[test]
fn redirects_in_a_circle_end() {
    let (asked, end) = followed(&["https://github.com/0"; 100]);
    assert!(end.is_err());
    assert_eq!(asked.len(), MOST_REDIRECTS + 1);
}
