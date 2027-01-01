use std::sync::Arc;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
use model::{PullRequest, fixtures::FakeGit};

use super::*;
use crate::{
    reading::{pull_request::tests::page_with, tests::settle},
    test_support::px,
};

fn image(name: &str) -> String {
    format!("![{name}](https://harbor.example/{name}.png)")
}

type Change = fn(&mut PullRequest);

fn page(with: Change, cx: &mut TestAppContext) -> (Entity<ReadingView>, &mut VisualTestContext) {
    page_with(Arc::new(FakeGit::default()), with, cx)
}

/// What the gallery is on and the names of all it has, or `None` while it's closed.
fn shown(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> Option<(String, Vec<String>)> {
    view.read_with(cx, |view, cx| {
        let source = &view.gallery.key()?.source;
        let listed = view.listed_images(source, cx);
        let at = place_of(source, &listed)?;
        let names = listed.iter().map(|it| it.image.alt.clone());
        Some((listed[at].image.alt.clone(), names.collect()))
    })
}

fn on(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> String {
    shown(view, cx).expect("the gallery is open").0
}

fn click(what: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    settle(cx);
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    settle(cx);
}

fn open(name: &str, view: &Entity<ReadingView>, cx: &mut VisualTestContext) {
    let source = format!("https://harbor.example/{name}.png");
    view.update_in(cx, |view, window, cx| view.show_image(&source, window, cx));
    settle(cx);
}

/// Three in the description and one in what someone said.
fn four(full: &mut PullRequest) {
    full.threads.clear();
    full.description = ["one", "two", "three"].map(image).join("\n\n");
    full.remarks.truncate(1);
    full.remarks[0].text = image("four");
    full.pull.reviews.clear();
}

#[gpui::test]
fn the_keys_go_around_every_image_and_escape_closes_it(cx: &mut TestAppContext) {
    let (view, cx) = page(four, cx);
    open("one", &view, cx);
    let (_, all) = shown(&view, cx).unwrap();
    assert_eq!(all, ["one", "two", "three", "four"]);
    for next in ["two", "three", "four", "one"] {
        press("right", cx);
        assert_eq!(on(&view, cx), next);
    }
    press("left", cx);
    assert_eq!(on(&view, cx), "four");
    press("escape", cx);
    assert_eq!(shown(&view, cx), None);
    let has_focus = |view: &mut ReadingView, window: &mut Window, _: &mut Context<ReadingView>| {
        view.focus_handle.is_focused(window)
    };
    assert!(view.update_in(cx, has_focus), "the page takes keys again");
}

#[gpui::test]
fn a_click_opens_an_image_and_one_beside_the_gallery_closes_it(cx: &mut TestAppContext) {
    let only = |full: &mut PullRequest| {
        four(full);
        full.description = image("two");
        full.remarks.clear();
    };
    let (view, cx) = page(only, cx);
    click("image", cx);
    assert_eq!(on(&view, cx), "two");
    assert!(
        cx.debug_bounds("image-count").is_none(),
        "it's the only one"
    );
    press("right", cx);
    assert_eq!(on(&view, cx), "two");
    click("large-image", cx);
    assert_eq!(on(&view, cx), "two", "a click on it does nothing");
    cx.simulate_click(gpui::point(px(5.), px(5.)), Modifiers::default());
    settle(cx);
    assert_eq!(shown(&view, cx), None);
}

#[gpui::test]
fn a_click_on_a_small_image_goes_to_it(cx: &mut TestAppContext) {
    let (view, cx) = page(four, cx);
    open("one", &view, cx);
    click("small-image:2", cx);
    assert_eq!(on(&view, cx), "three");
}

#[gpui::test]
fn links_and_badges_open_in_the_browser(cx: &mut TestAppContext) {
    let pages: [(Change, &str); 3] = [
        (
            |full| full.description = format!("[{}](https://harbor.example)", image("one")),
            "https://harbor.example",
        ),
        (
            |full| full.description = image("badge"),
            "https://harbor.example/badge.png",
        ),
        (
            |full| full.description = "![](https://harbor.example/broken.zip)".into(),
            "https://harbor.example/broken.zip",
        ),
    ];
    for (with, address) in pages {
        let (view, cx) = page(with, cx);
        click("image", cx);
        assert_eq!(cx.opened_url().as_deref(), Some(address));
        assert_eq!(shown(&view, cx), None);
    }
}

#[gpui::test]
fn it_has_each_image_once_and_no_badges(cx: &mut TestAppContext) {
    let with = |full: &mut PullRequest| {
        four(full);
        full.description = ["badge", "one", "one"].map(image).join("\n\n");
        full.remarks[0].text = format!("{}\n\n{}", image("one"), image("four"));
    };
    let (view, cx) = page(with, cx);
    open("four", &view, cx);
    let expected = ["one", "four"].map(String::from).to_vec();
    assert_eq!(shown(&view, cx), Some(("four".into(), expected)));
}

#[gpui::test]
fn images_far_down_the_page_load_when_they_show(cx: &mut TestAppContext) {
    let with = |full: &mut PullRequest| {
        four(full);
        let lines = "A line.\n\n".repeat(400);
        full.description = format!("{}\n\n{lines}\n\n{}", image("one"), image("two"));
        full.remarks.clear();
    };
    let (view, cx) = page(with, cx);
    let loaded = |view: &ReadingView, cx: &App| {
        let images = view.images.as_ref().unwrap();
        let key = images.key("https://harbor.example/two.png");
        images.store.read(cx).thumbnail(&key).is_some()
    };
    assert!(!view.read_with(cx, loaded));
    open("one", &view, cx);
    assert!(view.read_with(cx, loaded));
}

#[gpui::test]
fn the_image_stays_inside_windows_of_every_size(cx: &mut TestAppContext) {
    let (view, cx) = page(four, cx);
    open("one", &view, cx);
    for (width, height) in [(1600., 1000.), (720., 480.), (400., 900.), (900., 300.)] {
        cx.simulate_resize(size(px(width), px(height)));
        settle(cx);
        let viewer = cx.debug_bounds("image-viewer").expect("it's open");
        let image = cx.debug_bounds("large-image").expect("it's loaded");
        assert!(viewer.contains(&image.origin), "{width}×{height}");
        assert!(viewer.contains(&image.bottom_right()), "{width}×{height}");
        assert!(image.size.width > px(100.), "{width}×{height}");
    }
    assert_eq!(on(&view, cx), "one");
}
