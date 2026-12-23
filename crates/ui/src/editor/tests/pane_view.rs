use components::Answer;
use gpui::{TestAppContext, VisualTestContext, point, size};
use model::ConflictSide;

use super::*;
use crate::{
    editor::{
        pane_render::{EMPTY_RESULT, EmptyResult},
        pane_view,
    },
    test_support::{click, px},
};

#[gpui::test]
async fn an_accepted_sides_lines_cross_into_the_result_of_the_three_panes(cx: &mut TestAppContext) {
    use components::PaneRow;
    use pane_view::Landing;

    let (editor, cx) = three_panes_editor(cx).await;
    let sliding =
        |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.panes.sliding());
    let landing = |rows| Landing { conflict: 0, rows };
    assert_eq!(sliding(cx), None);

    // The first answer leaves the file as it is, and its lines land in the band.
    editor.update(cx, |editor, cx| {
        editor.answer(0, ConflictSide::Theirs, Some(Answer::Accepted), cx);
    });
    assert_eq!(sliding(cx), Some((ConflictSide::Theirs, landing(0..1))));
    cx.executor().advance_clock(PaneRow::SLIDE);
    cx.run_until_parked();
    assert_eq!(sliding(cx), None);

    // The second settles the conflict, and its lines land under the first's.
    editor.update(cx, |editor, cx| {
        editor.answer(0, ConflictSide::Ours, Some(Answer::Accepted), cx);
    });
    assert_eq!(sliding(cx), Some((ConflictSide::Ours, landing(1..2))));
    let settled = text(&editor, cx);
    assert_eq!(
        settled.lines().nth(2),
        Some("    window.scale_factor() * settings.ui_scale")
    );
    // A dismissed side has nothing to cross.
    editor.update(cx, |editor, cx| {
        editor.answer(1, ConflictSide::Ours, Some(Answer::Dismissed), cx);
    });
    assert_eq!(sliding(cx), Some((ConflictSide::Ours, landing(1..2))));
    // An edit drops a slide under way.
    cx.simulate_input("x");
    assert_eq!(sliding(cx), None);

    // Taking an answer back moves no lines, but the result closes over the ones that leave.
    let theirs = |answer, cx: &mut VisualTestContext| {
        editor.update(cx, |editor, cx| {
            editor.answer(1, ConflictSide::Theirs, answer, cx)
        });
    };
    theirs(Some(Answer::Accepted), cx);
    assert!(sliding(cx).is_some());
    theirs(None, cx);
    let closing = Landing {
        conflict: 1,
        rows: 0..0,
    };
    assert_eq!(sliding(cx), Some((ConflictSide::Theirs, closing)));
}

#[gpui::test]
async fn a_click_in_the_closed_panes_reaches_only_the_line_the_result_draws_there(
    cx: &mut TestAppContext,
) {
    let (editor, cx) = three_panes_editor(cx).await;
    let after = editor.read_with(cx, |editor, _| editor.conflicts.framed()[0].lines.end);
    // Where the first line after the first conflict is drawn, and how many times.
    let drawn = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            let layouts = editor.layouts.borrow();
            let layouts = layouts.iter().filter(|layout| layout.line == after);
            layouts.map(|layout| layout.bounds).collect::<Vec<_>>()
        })
    };
    let cursor = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            let text = editor.text(cx).unwrap();
            text.byte_to_line(editor.selection.cursor())
        })
    };
    let closed = drawn(cx);
    assert_eq!(closed.len(), 1);

    // The sides have lines at the same height, which aren't the file's.
    for x in [px(20.), closed[0].right() + closed[0].size.width / 2.] {
        click(cx, point(x, closed[0].center().y));
        assert_eq!(cursor(cx), 0);
    }
    click(cx, closed[0].center());
    assert_eq!(cursor(cx), after);

    // Kept open, the result is as tall as the sides.
    cx.update(|_, cx| EMPTY_RESULT.set(EmptyResult::Open, cx));
    editor.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let open = drawn(cx);
    assert_eq!(open.len(), 1);
    assert!(open[0].top() > closed[0].bottom());
}

#[gpui::test]
async fn the_closed_panes_keep_the_cursor_in_view_where_the_file_scrolls(cx: &mut TestAppContext) {
    let (editor, cx) = three_panes_editor(cx).await;
    cx.simulate_resize(size(px(1200.), px(200.)));
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, cx| {
            let text = editor.text(cx).unwrap();
            let line = text.byte_to_line(editor.selection.cursor());
            let layouts = editor.layouts.borrow();
            let layout = layouts.iter().find(|layout| layout.line == line);
            let view = editor.list.viewport_bounds();
            layout.is_some_and(|it| {
                it.bounds.top() >= view.top() && it.bounds.bottom() <= view.bottom()
            })
        })
    };
    for key in ["down", "up"] {
        for step in 0..20 {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert!(shown(cx), "{key} {step}");
        }
    }
}

#[gpui::test]
async fn a_crossing_line_is_drawn_by_the_lower_of_the_rows_it_leaves_and_reaches(
    cx: &mut TestAppContext,
) {
    let (editor, cx) = three_panes_editor(cx).await;
    // Each crossing line, by the row under the conflict's bar that draws it, and how many rows
    // above that it starts and lands.
    let crossing = |side, cx: &mut VisualTestContext| {
        editor.update(cx, |editor, cx| {
            editor.answer(1, side, Some(Answer::Accepted), cx);
            let rows = 0..editor.rows.len();
            rows.filter_map(|row| {
                let up = editor.panes.crossing(row)?.up();
                Some((editor.panes.in_band(row)?.down - 1, up))
            })
            .collect::<Vec<_>>()
        })
    };
    // Both sides show a removed line above their own, which doesn't go into the result.
    assert_eq!(
        crossing(ConflictSide::Theirs, cx),
        [(1, [0, 1]), (2, [0, 1])]
    );
    assert_eq!(crossing(ConflictSide::Ours, cx), [(2, [1, 0])]);
}

#[gpui::test]
async fn a_conflict_that_goes_from_the_text_takes_the_lines_crossing_into_it(
    cx: &mut TestAppContext,
) {
    let (editor, cx) = three_panes_editor(cx).await;
    editor.update(cx, |editor, cx| {
        editor.answer(1, ConflictSide::Theirs, Some(Answer::Accepted), cx);
    });
    // A change that isn't typed, as a reload makes.
    let document = editor.read_with(cx, |editor, _| editor.document.clone().unwrap());
    document.update(cx, |document, cx| {
        let whole = 0..document.text().len_bytes();
        document.edit(whole, "fn main() {}\n", cx);
    });
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert!(editor.shows_panes());
        assert!(editor.panes.bands().is_empty());
    });
}

#[gpui::test]
async fn an_edit_in_plain_mode_keeps_the_sides_beside_their_lines(cx: &mut TestAppContext) {
    let (editor, cx) = three_panes_editor(cx).await;
    let sides = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            let rows = 0..editor.rows.len();
            rows.map(|row| editor.panes.row(row).unwrap().1)
                .collect::<Vec<_>>()
        })
    };
    let before = sides(cx);
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    editor.update(cx, |editor, cx| editor.edit(0..0, "x", cx));
    assert_eq!(sides(cx), before);
}

#[gpui::test]
async fn an_editor_too_narrow_for_three_panes_shows_its_conflicts_inline(cx: &mut TestAppContext) {
    let (editor, cx) = three_panes_editor(cx).await;
    let mut shown_at = |width: f32| {
        cx.simulate_resize(size(px(width), px(600.)));
        // The width is read from the last frame, so a new one takes a second draw.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let panes = editor.read_with(cx, |editor, _| editor.shows_panes());
        (panes, side_labels(&editor, cx))
    };
    assert_eq!(shown_at(600.), (false, 4));
    assert_eq!(shown_at(1200.), (true, 0));
}
