use serde_json::json;

use super::*;

/// Pictures after GitHub answered with one team, whose picture is at `address`.
fn with_team_picture_at(address: &str) -> Pictures {
    let pictures = Pictures::default();
    let team = json!({ "name": "Deck crew", "avatarUrl": address });
    pictures.keep_addresses(&json!({ "data": { "nodes": [null, { "requestedReviewer": team }] } }));
    pictures
}

#[test]
fn a_teams_picture_is_found_by_the_teams_name() {
    let pictures = with_team_picture_at("https://avatars.githubusercontent.com/t/1?s=80");
    assert!(pictures.has("Deck crew"));
    assert!(!pictures.has("vera"));
}

#[test]
fn an_address_outside_githubs_picture_host_is_refused() {
    for address in [
        "http://avatars.githubusercontent.com/t/1",
        "https://avatars.githubusercontent.com.example.invalid/t/1",
        "https://avatars.githubusercontent.com@example.invalid/t/1",
        "https://example.invalid/avatars.githubusercontent.com",
    ] {
        let pictures = with_team_picture_at(address);
        let error = pictures.read("Deck crew", &Downloads::default());
        let error = error.unwrap_err();
        assert!(error.to_string().contains("isn't one of"), "{error}");
    }
}
