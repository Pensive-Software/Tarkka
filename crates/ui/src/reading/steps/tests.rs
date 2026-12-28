#![expect(clippy::disallowed_methods, reason = "these measure a page in pixels")]

use gpui::px;

use super::*;
use crate::{
    editor,
    reading::lines::{Body, RowKind, Under},
};

/// Two files on a page 200 tall whose rows are 20 tall: a change of `lines` lines in the first,
/// then one of two.
fn page(lines: usize) -> (Lines, Geometry) {
    let line = |line, added| editor::Row::Line {
        line,
        added,
        pair: None,
    };
    let body = |count: usize| {
        let mut rows = vec![line(0, false)];
        rows.extend((1..=count).map(|index| line(index, true)));
        rows.push(line(count + 1, false));
        Body::Code(rows)
    };
    let lines = Lines::new(&[body(lines), body(2)], []);
    let geometry = Geometry::new(lines.rows.iter().map(|_| px(20.)));
    (lines, geometry)
}

fn steps<'a>((lines, geometry): &'a (Lines, Geometry)) -> Steps<'a> {
    Steps {
        lines,
        geometry,
        lengths: Lengths {
            header: px(20.),
            line: px(20.),
            landing: px(60.),
            tolerance: px(4.),
        },
    }
}

fn band(scroll: f32) -> Band {
    Band {
        scroll: px(scroll),
        top: px(scroll + 20.),
        bottom: px(scroll + 200.),
    }
}

/// The change a step goes to and how far the page is scrolled then.
type Stop = (usize, f32);

/// Where each step from the top goes until there's no more, then each step back from there.
fn walk(page: &(Lines, Geometry)) -> (Vec<Stop>, Vec<Stop>) {
    let steps = steps(page);
    let (mut current, mut scroll) = (0, 0.);
    let mut there = Vec::new();
    loop {
        match steps.next(current, band(scroll)) {
            Next::More { scroll: to, .. } => scroll = to.into(),
            Next::Change(to) => (current, scroll) = (to, steps.landing(to).into()),
            Next::Done => break,
        }
        there.push((current, scroll));
        assert!(there.len() < 100, "a step forward goes nowhere");
    }
    let mut back = Vec::new();
    loop {
        match steps.back(current, band(scroll)) {
            Back::More(to) => scroll = to.into(),
            Back::Change(to) => (current, scroll) = (to, steps.landing(to).into()),
            Back::Start => break,
        }
        back.push((current, scroll));
        assert!(back.len() < 100, "a step back goes nowhere");
    }
    (there, back)
}

#[test]
fn a_change_that_fits_takes_one_step() {
    let (there, back) = walk(&page(3));
    assert_eq!(there, [(1, 120.)]);
    assert_eq!(back, [(0, 0.)]);
}

#[test]
fn a_long_change_goes_by_a_screen_at_a_time_both_ways() {
    let (there, back) = walk(&page(20));
    // The first line that doesn't fit lands under the header and the line before it.
    assert_eq!(there, [(0, 160.), (0, 320.), (1, 460.)]);
    assert_eq!(back, [(0, 0.)]);
}

#[test]
fn a_row_taller_than_the_page_still_goes_by() {
    let (lines, _) = page(1);
    let heights = [20., 20., 900., 20., 20., 20., 20., 20., 20.];
    let geometry = Geometry::new(heights.map(px));
    walk(&(lines, geometry));
}

#[test]
fn a_file_with_a_comment_taller_than_the_page_lands_on_its_name_then_goes_on_to_its_change() {
    let line = |line| editor::Row::Line {
        line,
        added: line == 1,
        pair: None,
    };
    let body = || Body::Code((0..3).map(line).collect());
    let comment = Under {
        file: 1,
        line: None,
        kind: RowKind::Comment(0),
    };
    let lines = Lines::new(&[body(), body()], [comment]);
    let heights = [20., 20., 20., 20., 20., 300., 20., 20., 20.];
    let (there, back) = walk(&(lines, Geometry::new(heights.map(px))));
    assert_eq!(there, [(1, 80.), (1, 380.)]);
    assert_eq!(back, [(0, 0.)]);
}

#[test]
fn a_fraction_of_a_pixel_does_not_hold_a_step_back() {
    let page = page(3);
    let steps = steps(&page);
    // The second file's change, as far above the top as a landing can leave it.
    let scroll = f32::from(page.1.top(steps.lines.changes[1].rows.start)) - 19.;
    assert_eq!(steps.back(1, band(scroll)), Back::Change(0));
}

#[test]
fn a_page_shorter_than_where_changes_land_still_goes_by() {
    let line = |line| editor::Row::Line {
        line,
        added: line == 5,
        pair: None,
    };
    let body = || Body::Code((0..8).map(line).collect());
    let lines = Lines::new(&[body(), body()], []);
    let geometry = Geometry::new(lines.rows.iter().map(|_| px(20.)));
    let page = (lines, geometry);
    let steps = steps(&page);
    let (mut current, mut scroll) = (0, 0.);
    for _ in 0..20 {
        let band = Band {
            bottom: px(scroll + 50.),
            ..band(scroll)
        };
        match steps.next(current, band) {
            Next::More { scroll: to, .. } => scroll = to.into(),
            Next::Change(to) => (current, scroll) = (to, steps.landing(to).into()),
            Next::Done => return,
        }
    }
    panic!("the steps stay on change {current}");
}
