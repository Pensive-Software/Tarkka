use std::sync::Arc;

use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use model::{PullRequest, PullRequestLists, fixtures::FakeGit};

use super::*;
use crate::{
    reading::{
        pull_request::tests::{page_with, scroll},
        tests::settle,
    },
    test_support::px,
};

const IMAGE: &str = "![](https://harbor.example/1.png)";
const OTHER: &str = "![](https://harbor.example/2.png)";
const SMALL: &str = "![](https://harbor.example/small.png)";
const BROKEN: &str = "![](https://harbor.example/1.zip)";
const NARROW: &str = "<img width=\"150\" src=\"https://harbor.example/3.png\">";
/// What someone is reading.
const HERE: &str = "<details><summary>Here</summary>More</details>";

/// `parts` one under another, with enough around them to scroll them off the page.
fn around(parts: &[&str]) -> String {
    let (over, under) = ("A line.\n\n".repeat(12), "\n\nA line.".repeat(40));
    format!("{over}{}{under}", parts.join("\n\n"))
}

/// Takes the images off the page as if none had loaded, and keeps them from loading.
fn unload(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> ImageStore {
    let images = cx.update(|_, cx| ImageStore::global(cx));
    let loaded = images.update(cx, |images, _| mem::take(images));
    view.update(cx, |view, cx| {
        let lists = cx.new(|_| PullRequestLists::new(None));
        PullRequestLists::set_global(lists, cx);
        let page = view.images.as_ref().unwrap();
        page.places.take();
        page.settled.replace(loaded.sources());
        cx.notify();
    });
    settle(cx);
    loaded
}

/// Has all of `loaded` load between two frames.
fn load(loaded: ImageStore, view: &Entity<ReadingView>, cx: &mut VisualTestContext) {
    let images = cx.update(|_, cx| ImageStore::global(cx));
    view.update(cx, |view, cx| {
        let sources = loaded.sources();
        images.update(cx, |images, _| *images = loaded);
        view.images.as_ref().unwrap().settled.replace(sources);
        cx.notify();
    });
    settle(cx);
}

fn top(what: &'static str, cx: &mut VisualTestContext) -> Pixels {
    cx.debug_bounds(what).expect("it's on the page").top()
}

/// How far what's being read moves when the images in the description load, `scrolled` that far.
fn moved(with: fn(&mut PullRequest), scrolled: f32, cx: &mut TestAppContext) -> Pixels {
    let (view, cx) = page_with(Arc::new(FakeGit::default()), with, cx);
    let loaded = unload(&view, cx);
    scroll(&view, scrolled, cx);
    let (image, was) = (cx.debug_bounds("image").unwrap(), top("section:Here", cx));
    load(loaded, &view, cx);
    let after = cx.debug_bounds("image").unwrap();
    assert!(after.size.height > image.size.height + px(100.), "it loads");
    top("section:Here", cx) - was
}

#[gpui::test]
fn what_s_under_an_image_on_the_screen_makes_room_for_it(cx: &mut TestAppContext) {
    let moved = moved(|full| full.description = around(&[IMAGE, HERE]), 0., cx);
    assert!(moved > px(100.));
}

#[gpui::test]
fn what_s_being_read_stays_where_it_is_when_images_above_the_screen_load(cx: &mut TestAppContext) {
    let pages: [fn(&mut PullRequest); 4] = [
        |full| full.description = around(&[IMAGE, HERE]),
        |full| full.description = around(&[IMAGE, IMAGE, HERE]),
        |full| {
            let row = format!("| | |\n|---|---|\n| {IMAGE} | {OTHER} |");
            full.description = around(&[&row, HERE]);
        },
        // The other one is on the screen.
        |full| full.description = around(&[IMAGE, HERE, OTHER]),
    ];
    for (at, page) in pages.into_iter().enumerate() {
        let moved = moved(page, 500., cx);
        assert!(moved.abs() < px(1.), "{at}: {moved}");
    }
}

#[gpui::test]
fn badges_on_the_screen_make_only_their_own_line_lower(cx: &mut TestAppContext) {
    let page = |full: &mut PullRequest| {
        let badges: String = (0..12)
            .map(|at| format!("![Coverage](https://harbor.example/{at}/badge.png) "))
            .collect();
        full.description = around(&[&badges, HERE]);
    };
    let (view, cx) = page_with(Arc::new(FakeGit::default()), page, cx);
    let loaded = unload(&view, cx);
    let page = view.read_with(cx, |view, _| view.bounds.get()).unwrap();
    let last = cx.debug_bounds("image").unwrap();
    scroll(&view, (last.top() - page.top()).into(), cx);
    let (line, here) = (cx.debug_bounds("image").unwrap(), top("section:Here", cx));
    load(loaded, &view, cx);
    let lower = line.size.height - cx.debug_bounds("image").unwrap().size.height;
    let moved = here - top("section:Here", cx);
    assert!(moved > px(1.) && moved <= lower, "{moved}");
}

/// Has the description be a table of `rows` with a lot around it.
fn with_table(full: &mut PullRequest, rows: &[[&str; 2]]) {
    let rows = rows
        .iter()
        .map(|cells| format!("| {} |\n", cells.join(" | ")));
    let rows: String = rows.collect();
    full.description = around(&[&format!("| | |\n|---|---|\n{rows}")]);
}

/// Where the last image is before and after they all load, with that one at the top of the screen.
fn last_image(
    with: fn(&mut PullRequest),
    cx: &mut TestAppContext,
) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let (view, cx) = page_with(Arc::new(FakeGit::default()), with, cx);
    let loaded = unload(&view, cx);
    let page = view.read_with(cx, |view, _| view.bounds.get()).unwrap();
    let image = cx.debug_bounds("image").unwrap();
    scroll(&view, (image.top() - page.top()).into(), cx);
    let was = cx.debug_bounds("image").unwrap();
    load(loaded, &view, cx);
    (was, cx.debug_bounds("image").unwrap())
}

#[gpui::test]
fn a_small_image_in_a_table_moves_no_row_over_it(cx: &mut TestAppContext) {
    let tables: [fn(&mut PullRequest); 2] = [
        |full| with_table(full, &[[IMAGE, SMALL], ["", SMALL]]),
        |full| with_table(full, &[[IMAGE, BROKEN], ["", BROKEN]]),
    ];
    for (at, table) in tables.into_iter().enumerate() {
        let (was, is) = last_image(table, cx);
        assert_ne!(is.size, was.size, "{at}: it settles");
        let moved = is.top() - was.top();
        assert!(moved.abs() < px(1.), "{at}: {moved}");
    }
}

#[gpui::test]
fn a_tables_column_is_as_wide_before_its_image_loads(cx: &mut TestAppContext) {
    let tables: [fn(&mut PullRequest); 2] = [
        |full| with_table(full, &[[IMAGE, OTHER]]),
        |full| with_table(full, &[[NARROW, OTHER]]),
    ];
    for (at, table) in tables.into_iter().enumerate() {
        let (was, is) = last_image(table, cx);
        assert_ne!(is.size, was.size, "{at}: it loads");
        let moved = is.left() - was.left();
        assert!(moved.abs() < px(1.), "{at}: {moved}");
    }
}

/// The same for a comment in the code that's `parts`, scrolled until its image is just above the screen.
fn moved_in_comment(
    with: fn(&mut PullRequest),
    whole: bool,
    under: &'static str,
    cx: &mut TestAppContext,
) -> Pixels {
    let (view, cx) = page_with(Arc::new(FakeGit::default()), with, cx);
    let id = view.read_with(cx, |view, _| view.comments.unresolved().next().unwrap().id);
    view.update(cx, |view, cx| {
        view.toggle_thread(id, cx);
        if whole {
            view.turn_part(id, (0, components::Part::Rest), cx);
        }
    });
    view.update_in(cx, |view, window, cx| view.go_to_comment(id, window, cx));
    settle(cx);
    let loaded = unload(&view, cx);
    let page = view.read_with(cx, |view, _| view.bounds.get()).unwrap();
    let image = cx.debug_bounds("image").unwrap();
    scroll(&view, (image.bottom() - page.top()).into(), cx);
    let was = top(under, cx);
    load(loaded, &view, cx);
    top(under, cx) - was
}

fn with_comment(full: &mut PullRequest, text: String) {
    full.threads.truncate(1);
    full.threads[0].comments.truncate(1);
    full.threads[0].comments[0].text = text;
}

#[gpui::test]
fn what_s_being_read_in_a_comment_stays_where_it_is(cx: &mut TestAppContext) {
    let page = |full: &mut PullRequest| with_comment(full, around(&[IMAGE, HERE]));
    let moved = moved_in_comment(page, true, "section:Here", cx);
    assert!(moved.abs() < px(1.), "{moved}");
}

#[gpui::test]
fn an_image_in_a_folded_comment_moves_nothing_under_it(cx: &mut TestAppContext) {
    let page = |full: &mut PullRequest| {
        with_comment(full, format!("{IMAGE}\n\n{}", "A line.\n\n".repeat(40)));
    };
    let moved = moved_in_comment(page, false, "more-line", cx);
    assert!(moved.abs() < px(1.), "{moved}");
}
