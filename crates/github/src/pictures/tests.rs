use serde_json::json;

use super::*;

/// Knows only the picture of a team, which an answer deep down says is at `address`.
fn noted(address: &str) -> Pictures {
    let pictures = Pictures::default();
    let team = json!({ "name": "Deck crew", "avatarUrl": address });
    pictures.note(&json!({ "data": { "nodes": [null, { "requestedReviewer": team }] } }));
    pictures
}

#[test]
fn a_team_goes_by_its_name() {
    let pictures = noted("https://avatars.githubusercontent.com/t/1?s=80");
    assert!(pictures.has("Deck crew"));
    assert!(!pictures.has("vera"));
}

#[test]
fn only_githubs_own_pictures_are_asked_for() {
    for address in [
        "http://avatars.githubusercontent.com/t/1",
        "https://avatars.githubusercontent.com.example.invalid/t/1",
        "https://avatars.githubusercontent.com@example.invalid/t/1",
        "https://example.invalid/avatars.githubusercontent.com",
    ] {
        let error = noted(address).read("Deck crew").unwrap_err();
        assert!(error.to_string().contains("isn't one of"), "{error}");
    }
}
