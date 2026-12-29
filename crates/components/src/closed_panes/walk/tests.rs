#![expect(clippy::disallowed_methods, reason = "a walk is in window pixels")]

use gpui::px;

use super::*;

/// Rows 10 tall, but for rows 20 to 25, which only the first pane has.
struct Tens;

impl Heights for Tens {
    fn full(&mut self, _: usize) -> Pixels {
        px(10.)
    }

    fn own(&mut self, row: usize, pane: usize) -> Pixels {
        let missing = pane > 0 && (20..25).contains(&row);
        px(if missing { 0. } else { 10. })
    }

    fn snap(&self, y: Pixels) -> Pixels {
        y
    }
}

/// Where rows 0, 20 and 25 start in the first pane and in the second, in a view 90 tall with
/// `scrolled` above it.
fn starts(scrolled: f32) -> [[f32; 3]; 2] {
    let top = (scrolled / 10.) as usize;
    let past = px(scrolled - top as f32 * 10.);
    let walks = walk(100, (top, past), px(90.), &mut Tens);
    [0, 1].map(|pane| {
        let rough = |rows: Range<usize>| rows.fold(px(0.), |sum, row| sum + Tens.own(row, pane));
        [0, 20, 25].map(|row| f32::from(walks[pane].reach(row, rough)))
    })
}

#[test]
fn every_pane_starts_at_the_top_of_the_file() {
    assert_eq!(starts(0.).map(|pane| pane[0]), [0., 0.]);
}

#[test]
fn a_pane_without_the_rows_closes_over_them() {
    // Below the level row, what follows them comes up. Above it, what's before them comes down.
    assert_eq!(starts(150.), [[-150., 50., 100.], [-150., 50., 50.]]);
    assert_eq!(starts(230.), [[-230., -30., 20.], [-180., 20., 20.]]);
}

#[test]
fn scrolling_never_makes_a_pane_jump_or_turn_back() {
    let mut last = starts(0.);
    for scrolled in 1..400 {
        let next = starts(scrolled as f32);
        for (last, next) in last.iter().flatten().zip(next.iter().flatten()) {
            let moved = last - next;
            // Up to a third of the view, the level row moves down as the rows move up.
            assert!((0. ..=2.).contains(&moved), "{moved} at {scrolled}");
        }
        last = next;
    }
}
