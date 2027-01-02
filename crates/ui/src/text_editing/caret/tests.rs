use gpui::{TestAppContext, point};

use super::*;
use crate::test_support::px;

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

#[gpui::test]
fn a_moved_cursor_glides_there_and_stops(cx: &mut TestAppContext) {
    let mut caret = Caret::default();
    let start = cx.executor().now();
    assert_eq!(caret.step(0, at(0., 0.), start), None, "it starts in place");
    assert_eq!(caret.step(1, at(100., 40.), start), Some(at(0., 0.)));
    let halfway = caret.step(1, at(100., 40.), start + GLIDE / 2).unwrap();
    assert_eq!(halfway, at(87.5, 35.));
    // Another move on the way sets off from where the cursor shows.
    let moved = start + GLIDE / 2;
    assert_eq!(caret.step(2, at(200., 40.), moved), Some(halfway));
    assert_eq!(caret.step(2, at(200., 40.), moved + GLIDE), None);
}

#[gpui::test]
fn text_that_moves_takes_the_cursor_along_at_once(cx: &mut TestAppContext) {
    let mut caret = Caret::default();
    let start = cx.executor().now();
    caret.step(0, at(0., 40.), start);
    assert_eq!(caret.step(0, at(0., 20.), start), None);
    caret.step(1, at(100., 20.), start);
    let before = caret.step(1, at(100., 20.), start + GLIDE / 2).unwrap();
    let after = caret.step(1, at(100., 0.), start + GLIDE / 2).unwrap();
    assert_eq!(before - after, at(0., 20.));
}

#[gpui::test]
fn a_hidden_cursor_shows_again_in_place(cx: &mut TestAppContext) {
    let mut caret = Caret::default();
    let start = cx.executor().now();
    caret.step(0, at(0., 0.), start);
    caret.hide();
    assert_eq!(caret.step(1, at(100., 0.), start), None);
}
