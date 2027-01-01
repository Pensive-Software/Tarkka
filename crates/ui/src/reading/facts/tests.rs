use std::{rc::Rc, sync::Arc, time::Duration};

use gpui::{Bounds, Entity, Modifiers, TestAppContext, VisualTestContext, point, size};
use model::{CheckState, PullRequest, fixtures::FakeGit};

use super::*;
use crate::{
    reading::{
        pull_request::tests::{page_with, scroll},
        tests::settle,
    },
    test_support::{click, px},
    written::Reader,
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

#[gpui::test]
fn a_request_to_a_team_you_re_in_lists_you_too(cx: &mut TestAppContext) {
    let ask_the_team = |full: &mut PullRequest| {
        full.pull.wants_you = true;
        full.waiting_on = vec!["Deck crew".into()];
    };
    let (_, cx) = page(ask_the_team, cx);
    assert!(cx.debug_bounds("Requested:you").is_some());
    assert!(cx.debug_bounds("Requested:Deck crew").is_some());
}

#[gpui::test]
fn a_long_branch_leaves_room_for_the_rest_of_its_row(cx: &mut TestAppContext) {
    let long = |full: &mut PullRequest| full.pull.head = "hold-the-berth/".repeat(12).into();
    let (_, cx) = page(long, cx);
    for width in [500., 900., 1145., 1600.] {
        cx.simulate_resize(size(px(width), px(900.)));
        settle(cx);
        let author = cx.debug_bounds("author").unwrap();
        let branches = cx.debug_bounds("branches").unwrap();
        assert!(author.right() < branches.left() || author.bottom() <= branches.top());
        let end = cx.debug_bounds("facts-beside").map(|facts| facts.left());
        let globe = cx.debug_bounds("icon-button:Open on GitHub").unwrap();
        assert!(globe.right() <= end.unwrap_or(px(width)), "at {width}");
    }
}

#[gpui::test]
fn a_long_name_leaves_room_for_its_mark(cx: &mut TestAppContext) {
    let ask_a_team = |full: &mut PullRequest| {
        full.waiting_on =
            vec!["Everyone who has ever moored at the north pier or the south one".into()];
    };
    let (_, cx) = page(ask_a_team, cx);
    cx.simulate_resize(size(px(400.), px(900.)));
    settle(cx);
    let mark = "Requested:Everyone who has ever moored at the north pier or the south one";
    assert!(cx.debug_bounds(mark).unwrap().right() <= px(400.));
}

#[gpui::test]
fn a_check_s_tooltip_has_its_whole_name(cx: &mut TestAppContext) {
    let fail_one = |full: &mut PullRequest| {
        let check = &mut full.checks[0];
        check.name = "test (windows-latest, stable, every feature)".into();
        check.state = CheckState::Failed;
        check.ended = None;
    };
    let (_, cx) = page(fail_one, cx);
    let line = cx.debug_bounds("checks").unwrap();
    let below = line.center() + point(px(0.), line.size.height);
    cx.simulate_mouse_move(below, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(cx);
    let tooltip = "tooltip:test (windows-latest, stable, every feature): failed";
    assert!(cx.debug_bounds(tooltip).is_some());
}

fn fail_one(full: &mut PullRequest) {
    full.checks[0].name = "mocks".into();
    full.checks[0].state = CheckState::Failed;
}

#[gpui::test]
fn the_checks_start_under_their_line_s_text_along_a_guide_from_its_mark(cx: &mut TestAppContext) {
    let (_, cx) = page(fail_one, cx);
    for (width, place) in [(1200., "facts-beside"), (900., "facts-under-title")] {
        cx.simulate_resize(size(px(width), px(900.)));
        settle(cx);
        assert!(cx.debug_bounds(place).is_some());
        let mut bounds = |selector| cx.debug_bounds(selector).unwrap();
        let (mark, text) = (bounds("checks-mark"), bounds("checks-text"));
        for row in ["check:mocks", "passed-checks"] {
            assert_eq!(bounds(row).left(), text.left());
        }
        let (guide, listed) = (bounds("checks-guide"), bounds("listed-checks"));
        assert!(guide.size.width > px(0.));
        assert!((guide.center().x - mark.center().x).abs() <= px(1.));
        assert_eq!(
            (guide.top(), guide.bottom()),
            (listed.top(), listed.bottom())
        );
    }
}

#[gpui::test]
fn the_checks_are_listed_between_their_line_and_the_people(cx: &mut TestAppContext) {
    let (_, cx) = page(fail_one, cx);
    // From everyone on one line to each on their own.
    for width in [900., 480., 360., 240.] {
        cx.simulate_resize(size(px(width), px(900.)));
        settle(cx);
        let line = cx.debug_bounds("checks").unwrap();
        let listed = cx.debug_bounds("listed-checks").unwrap();
        assert!(listed.top() >= line.bottom());
        for person in ["ChangesRequested:jonas", "Commented:mira", "Requested:you"] {
            let person = cx.debug_bounds(person).unwrap();
            assert!(person.top() >= listed.bottom(), "at {width}");
        }
        click(cx, line.center());
        settle(cx);
        assert!(cx.debug_bounds("listed-checks").is_none());
        assert_eq!(cx.debug_bounds("checks").unwrap(), line, "at {width}");
        click(cx, line.center());
        settle(cx);
    }
}

#[gpui::test]
fn nothing_is_listed_once_every_check_was_skipped(cx: &mut TestAppContext) {
    let (view, cx) = page(fail_one, cx);
    cx.simulate_resize(size(px(900.), px(900.)));
    settle(cx);
    assert!(cx.debug_bounds("listed-checks").is_some());
    view.update(cx, |view, cx| {
        let overview = view.overview_mut().unwrap();
        let mut full = PullRequest::clone(overview.known.full().unwrap());
        for check in &mut full.checks {
            check.state = CheckState::Skipped;
        }
        overview.show(Rc::new(full), &Reader::default(), cx);
        cx.notify();
    });
    settle(cx);
    assert!(cx.debug_bounds("listed-checks").is_none());
}
