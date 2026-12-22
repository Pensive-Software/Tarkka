use components::Answer;
use gpui::{TestAppContext, VisualTestContext};
use model::ConflictSide;

use super::*;
use crate::editor::pane_view;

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

    // So does taking an answer back.
    let theirs = |answer, cx: &mut VisualTestContext| {
        editor.update(cx, |editor, cx| {
            editor.answer(1, ConflictSide::Theirs, answer, cx)
        });
    };
    theirs(Some(Answer::Accepted), cx);
    assert!(sliding(cx).is_some());
    theirs(None, cx);
    assert_eq!(sliding(cx), None);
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
                let up = editor.panes.crossing(row)?.up;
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
