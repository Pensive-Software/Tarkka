use gpui::{Modifiers, TestAppContext, VisualTestContext};
use model::fixtures::{self, pull_requests::busy};

use super::*;
use crate::{
    pull_requests::columns::Column,
    test_support::{init, run_frames},
};

fn page(cx: &mut TestAppContext) -> (Entity<Page>, &mut VisualTestContext) {
    init(cx);
    let projects = cx.update(|cx| {
        let projects = fixtures::projects(cx);
        cx.new(|_| projects)
    });
    let finder = cx.new(|_| Finder::new(Some(busy())));
    let (page, cx) = cx.add_window_view(|_, cx| Page::new(finder, projects, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (page, cx)
}

fn search(page: &Entity<Page>, text: &'static str, cx: &mut VisualTestContext) {
    page.update(cx, |page, cx| {
        page.search
            .update(cx, |search, cx| search.set_text(text, cx))
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_reviews_stay_while_the_pointer_crosses_onto_them(cx: &mut TestAppContext) {
    let (_, cx) = page(cx);
    let cell = cx.debug_bounds("reviews:902").unwrap();
    cx.simulate_mouse_move(cell.center(), None, Modifiers::none());
    cx.run_until_parked();
    let reviewer = cx.debug_bounds("reviewer:noor").expect("no reviews");
    cx.simulate_mouse_move(reviewer.center(), None, Modifiers::none());
    run_frames(cx, std::time::Duration::from_millis(400));
    assert!(cx.debug_bounds("reviewer:noor").is_some(), "they closed");
    let title = cx.debug_bounds("title:913").unwrap();
    cx.simulate_mouse_move(title.center(), None, Modifiers::none());
    run_frames(cx, std::time::Duration::from_millis(400));
    assert!(cx.debug_bounds("reviewer:noor").is_none(), "they stayed");
}

#[gpui::test]
fn a_list_starts_at_its_top_once_it_lists_something_else(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    let top = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, _| {
            page.lists[&Place::All].glide.handle().offset().y
        })
    };
    let scroll = |cx: &mut VisualTestContext| {
        let rows = cx.debug_bounds("pull:913").unwrap().size.height * -20.;
        page.update(cx, |page, _| page.lists[&Place::All].glide.jump_to(rows));
        assert_eq!(top(cx), rows);
    };
    scroll(cx);
    page.update(cx, |page, cx| page.finder.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
    assert_ne!(top(cx), Pixels::ZERO, "it lists the same");
    search(&page, "a", cx);
    assert_eq!(top(cx), Pixels::ZERO);
    search(&page, "", cx);
    scroll(cx);
    page.update(cx, |page, cx| page.sort_by(Sort::Lines, cx));
    assert_eq!(top(cx), Pixels::ZERO);
}

#[gpui::test]
fn a_column_stops_widening_once_the_title_is_at_its_narrowest(cx: &mut TestAppContext) {
    use gpui::{MouseButton, point, size};
    let (page, cx) = page(cx);
    let rem = cx.update(|window, _| window.rem_size());
    cx.simulate_resize(size(dp(700.), dp(600.)).map(|side| side.to_pixels(rem)));
    cx.run_until_parked();
    let edge = cx.debug_bounds("Lines-0").unwrap().center();
    let width = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, _| page.columns.width(Column::Lines))
    };
    let before = width(cx);
    cx.simulate_mouse_move(edge, None, Modifiers::none());
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    let mut widths = Vec::new();
    for past in [5., 10., 100., 101., 102.] {
        let to = point(edge.x - dp(past).to_pixels(rem), edge.y);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        widths.push(width(cx));
    }
    assert!(widths[1] > before, "{widths:?}");
    assert!(
        widths[2..].iter().all(|&wide| wide == widths[2]),
        "{widths:?}"
    );
}
