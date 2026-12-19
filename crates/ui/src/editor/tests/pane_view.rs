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
    assert_eq!(sliding(cx), None);

    // The first answer leaves the file as it is, and its lines land in the band.
    editor.update(cx, |editor, cx| {
        editor.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
    });
    assert_eq!(sliding(cx), Some((ConflictSide::Theirs, Landing::Band(0))));
    cx.executor().advance_clock(PaneRow::SLIDE);
    cx.run_until_parked();
    assert_eq!(sliding(cx), None);

    // The second settles the conflict, and its lines land under the first's.
    editor.update(cx, |editor, cx| {
        editor.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
    });
    assert_eq!(
        sliding(cx),
        Some((ConflictSide::Ours, Landing::Lines(2..3)))
    );
    let settled = text(&editor, cx);
    assert_eq!(
        settled.lines().nth(2),
        Some("    window.scale_factor() * settings.ui_scale")
    );
    // A dismissed side has nothing to cross.
    editor.update(cx, |editor, cx| {
        editor.answer(0, ConflictSide::Ours, Answer::Dismissed, cx);
    });
    assert_eq!(
        sliding(cx),
        Some((ConflictSide::Ours, Landing::Lines(2..3)))
    );
    // An edit drops a slide under way.
    cx.simulate_input("x");
    assert_eq!(sliding(cx), None);
}
