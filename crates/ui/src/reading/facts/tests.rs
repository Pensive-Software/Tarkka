use std::sync::Arc;

use gpui::{Bounds, Entity, TestAppContext, VisualTestContext, size};
use model::{PullRequest, fixtures::FakeGit};

use super::*;
use crate::{
    reading::{
        pull_request::tests::{page_with, scroll},
        tests::settle,
    },
    test_support::px,
};

fn page(
    with: fn(&mut PullRequest),
    cx: &mut TestAppContext,
) -> (Entity<ReadingView>, &mut VisualTestContext) {
    page_with(Arc::new(FakeGit::default()), with, cx)
}

fn column(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("facts-beside").unwrap()
}

#[gpui::test]
fn the_facts_go_under_the_title_where_there_s_no_room_beside_the_text(cx: &mut TestAppContext) {
    let (_, cx) = page(|_| {}, cx);
    assert!(cx.debug_bounds("facts-beside").is_some());
    assert!(cx.debug_bounds("facts-under-title").is_none());
    cx.simulate_resize(size(px(900.), px(900.)));
    settle(cx);
    assert!(cx.debug_bounds("facts-beside").is_none());
    assert!(cx.debug_bounds("facts-under-title").is_some());
}

#[gpui::test]
fn the_column_stays_in_sight_until_the_files_start(cx: &mut TestAppContext) {
    let (view, cx) = page(|_| {}, cx);
    let before = column(cx);
    scroll(&view, 100., cx);
    assert_eq!(column(cx), before);

    let left = view.read_with(cx, |view, _| {
        view.overview_height().unwrap() - view.scroll_top()
    });
    scroll(&view, f32::from(left) - 50., cx);
    assert_eq!(column(cx).bottom(), before.top() + px(50.));
}

#[gpui::test]
fn the_files_start_under_a_column_that_s_taller_than_the_text(cx: &mut TestAppContext) {
    let nothing_said = |full: &mut PullRequest| {
        full.description.clear();
        full.threads.clear();
        full.remarks.clear();
        full.pull.reviews.truncate(1);
    };
    let (view, cx) = page(nothing_said, cx);
    let height = column(cx).size.height;
    assert_eq!(
        view.read_with(cx, |view, _| view.overview_height()),
        Some(height)
    );
}

#[test]
fn a_column_taller_than_the_screen_scrolls_until_its_end_shows() {
    let top = |scrolled| column_top(px(scrolled), px(500.), px(700.), px(2000.));
    assert_eq!(top(150.), px(0.));
    assert_eq!(top(300.), px(100.));
    assert_eq!(top(1900.), px(1300.));
}

#[gpui::test]
fn you_come_first_among_those_asked_for_a_review(cx: &mut TestAppContext) {
    let ask_noor_too = |full: &mut PullRequest| full.waiting_on.insert(0, "noor".into());
    let (_, cx) = page(ask_noor_too, cx);
    let you = cx.debug_bounds("Requested:you").unwrap();
    let noor = cx.debug_bounds("Requested:noor").unwrap();
    assert!(you.top() < noor.top());
}
