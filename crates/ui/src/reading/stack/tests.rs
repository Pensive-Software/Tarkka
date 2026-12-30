use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext, size};
use model::{
    PullRequest,
    fixtures::{FakeGit, pull_requests},
};

use super::*;
use crate::{
    reading::{pull_request::tests::page_with, tests::settle},
    test_support::{click, px},
};

fn page(
    with: fn(&mut PullRequest),
    cx: &mut TestAppContext,
) -> (Entity<ReadingView>, &mut VisualTestContext) {
    page_with(Arc::new(FakeGit::default()), with, cx)
}

#[gpui::test]
fn a_long_stack_leaves_room_for_the_files_and_shows_the_one_that_s_read(cx: &mut TestAppContext) {
    let long = |full: &mut PullRequest| {
        pull_requests::stack(full);
        let last = full.stack[5].clone();
        full.stack
            .extend((500..530).map(|number| PullRequestSummary {
                number,
                ..last.clone()
            }));
    };
    let (_, cx) = page(long, cx);
    let stack = cx.debug_bounds("stack").unwrap();
    let files = cx.debug_bounds("reading-files").unwrap();
    assert!(files.size.height > stack.size.height);
    let read = "row-selected:Hold boats for late trains";
    let read = cx.debug_bounds(read).unwrap();
    assert!(read.top() > stack.top() && read.bottom() <= stack.bottom());
}

#[gpui::test]
fn picking_the_one_on_the_page_closes_the_list_over_it(cx: &mut TestAppContext) {
    let (view, cx) = page(pull_requests::stack, cx);
    cx.simulate_resize(size(px(500.), px(800.)));
    settle(cx);
    assert!(cx.debug_bounds("stack").is_none());
    view.update_in(cx, |view, window, cx| view.toggle_list(window, cx));
    settle(cx);
    let row = cx.debug_bounds("row:Hold boats for late trains").unwrap();
    click(cx, row.center());
    settle(cx);
    assert!(cx.debug_bounds("stack").is_none());
}
