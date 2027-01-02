use model::fixtures::SYNTAX_SAMPLE;

use super::*;

const RADIUS: Pixels = px(4.);

/// How the left corners of each selected row curve, top then bottom.
fn left_bends(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<(Pixels, Pixels)> {
    editor.read_with(cx, |editor, _| {
        let rows = editor.selected_rows.borrow();
        let bends = (0..rows.len()).map(|row| rows.bends(row, RADIUS));
        bends.map(|[top, _, _, bottom]| (top, bottom)).collect()
    })
}

#[gpui::test]
async fn selected_lines_join_without_a_seam_at_any_display_scale(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor(cx).await;
    editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
    cx.simulate_keystrokes(&secondary("a"));
    for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
        cx.simulate_scale_factor_change(scale);
        cx.run_until_parked();
        let bends = left_bends(&editor, cx);
        assert!(bends.len() > 2);
        let joined = (bends.windows(2)).all(|rows| rows[0].1 == px(0.) && rows[1].0 == px(0.));
        assert!(joined, "at {scale}: {bends:?}");
        editor.read_with(cx, |editor, _| {
            let rows = editor.selected_rows.borrow();
            for rows in rows.bounds().windows(2) {
                let gap = rows[1].top() - rows[0].bottom();
                assert!(gap.abs() < px(0.01), "{gap:?} at {scale}");
            }
        });
    }
}

#[gpui::test]
async fn a_selection_that_goes_on_out_of_view_is_cut_off_square(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
    editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
    cx.simulate_resize(size(px(800.), px(300.)));
    cx.simulate_keystrokes(&secondary("a"));
    let scroll_to = |item_ix, cx: &mut VisualTestContext| {
        editor.update_in(cx, |editor, _, cx| {
            editor.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: Pixels::ZERO,
            });
            cx.notify();
        });
        cx.run_until_parked();
        let bends = left_bends(&editor, cx);
        (bends.first().unwrap().0, bends.last().unwrap().1)
    };
    assert_eq!(scroll_to(0, cx), (RADIUS, px(0.)));
    assert_eq!(scroll_to(5, cx), (px(0.), px(0.)));
}

#[gpui::test]
async fn a_fold_inside_a_selection_sets_its_sides_apart(cx: &mut TestAppContext) {
    let (editor, _, cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
    editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Changes, cx));
    cx.simulate_keystrokes(&secondary("a"));
    let bends = left_bends(&editor, cx);
    let apart = |rows: &&[(Pixels, Pixels)]| rows[0].1 == RADIUS && rows[1].0 == RADIUS;
    assert!(bends.windows(2).any(|rows| apart(&rows)), "{bends:?}");
}
