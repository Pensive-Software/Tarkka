use serde_json::Value;

use super::*;
use crate::test_support::{api, ok};

fn repository() -> ForgeRepository {
    ForgeRepository {
        remote: "github.com/harbor/ferry".into(),
        path: "harbor/ferry".into(),
        issues: "https://github.com/harbor/ferry/issues/".into(),
    }
}

/// An API that draws every image from `address`.
fn drawing_from(address: &'static str) -> Api {
    api(move |_| {
        let image = format!("<img src=\"{address}\" data-canonical-src=\"https://a.example\">");
        Ok(ok(format!(
            "<p><a href=\"https://a.example\">{image}</a></p>"
        )))
    })
}

#[test]
fn the_address_is_the_one_github_draws_the_image_from() {
    let api = drawing_from("https://private-user-images.githubusercontent.com/1.png?a=1&amp;b=2");
    assert_eq!(
        address(&api, &repository(), "https://a.example").unwrap(),
        "https://private-user-images.githubusercontent.com/1.png?a=1&b=2"
    );
}

#[test]
fn an_address_can_have_spaces_and_any_letters() {
    let api = drawing_from("https://github.com/a/b/raw/main/\u{5c4f} 1%202.png");
    assert_eq!(
        address(&api, &repository(), "https://a.example").unwrap(),
        "https://github.com/a/b/raw/main/%E5%B1%8F%201%202.png"
    );
}

#[test]
fn an_address_cant_add_html_of_its_own() {
    let api = api(|request| {
        let Request::Post(_, input) = request else {
            panic!("it only asks for HTML");
        };
        let input: Value = serde_json::from_str(&input)?;
        let text = input["text"].as_str().unwrap();
        assert_eq!(text.matches(['<', '"']).count(), 3, "{text}");
        Ok(ok("<img src=\"https://camo.githubusercontent.com/1\">"))
    });
    let source = "https://a.example/\"><img src=\"https://b.example";
    address(&api, &repository(), source).unwrap();
}

#[test]
fn a_server_that_isnt_githubs_is_never_asked() {
    for address in [
        "https://a.example/1.png",
        "http://camo.githubusercontent.com/1",
        "https://camo.githubusercontent.com.example.invalid/1",
        "https://camo.githubusercontent.com@example.invalid/1",
        "https://notgithub.com/1.png",
    ] {
        let error = read(&drawing_from(address), &repository(), address).unwrap_err();
        assert!(error.to_string().contains("isn't one of"), "{error}");
    }
}
