use components::Answer;
use gpui::TestAppContext;
use model::{ConflictSide, Source};

use super::*;
use crate::{editor::keys::Undo, test_support::secondary};

fn folds(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    editor.read_with(cx, |editor, _| {
        let fold = |row: &&Row| matches!(row, Row::Fold { .. });
        editor.rows.iter().filter(fold).count()
    })
}

fn show_again(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| {
        let (document, place) = (editor.document.clone(), editor.place());
        editor.set_document(None, cx);
        editor.set_document_at(document, Some(place), cx);
    });
}

/// Leaves the text as it was, and its diff to be worked out again.
fn edit_and_undo(document: &mut Document, cx: &mut Context<Document>) {
    document.edit(0..0, "x", cx);
    document.undo(cx);
}

/// [`show_again`], with the diff not in until the test next waits.
fn show_again_early(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| {
        let (document, place) = (editor.document.clone().unwrap(), editor.place());
        editor.set_document(None, cx);
        document.update(cx, edit_and_undo);
        editor.set_document_at(Some(document), Some(place), cx);
    });
}

fn scroll_to(row: usize, editor: &Entity<Editor>, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| {
        editor.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: Pixels::ZERO,
        });
        cx.notify();
    });
    run_frames(cx, Duration::from_millis(20));
}

/// The row at the top of the view.
fn top(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    run_frames(cx, Duration::from_millis(20));
    editor.read_with(cx, |editor, _| editor.list.logical_scroll_top().item_ix)
}

fn cursor_in_view(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> bool {
    run_frames(cx, Duration::from_millis(20));
    editor.read_with(cx, |editor, cx| {
        let view = editor.list.viewport_bounds();
        let row = editor.list.bounds_for_item(editor.cursor_row(cx).unwrap());
        row.is_some_and(|row| row.top() >= view.top() && row.bottom() <= view.bottom())
    })
}

/// Opens a long file with no changes, and puts the cursor at its end.
async fn unchanged_editor(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let git = FakeGit::clean();
    let path = "crates/ui/src/root.rs";
    let (editor, _, cx) = editor_with(git, TARKKA_ROOT, Source::Uncommitted, path, cx).await;
    cx.simulate_keystrokes(&secondary("end"));
    (editor, cx)
}

#[gpui::test]
async fn an_unchanged_file_shows_whole_and_typing_in_it_folds_nothing(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    assert_eq!(folds(&editor, cx), 0);

    cx.simulate_input("x");
    cx.run_until_parked();
    assert_eq!(folds(&editor, cx), 0, "the text folded around the cursor");

    show_again(&editor, cx);
    assert_eq!(folds(&editor, cx), 1, "the file has a change to show now");
}

#[gpui::test]
async fn undoing_the_last_change_keeps_the_folds(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    cx.simulate_input("x");
    cx.run_until_parked();
    show_again(&editor, cx);

    editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
    cx.run_until_parked();
    assert_eq!(folds(&editor, cx), 1, "the text above the cursor unfolded");

    show_again(&editor, cx);
    assert_eq!(folds(&editor, cx), 0);
    assert!(cursor_in_view(&editor, cx));
}

#[gpui::test]
async fn an_unchanged_file_comes_back_where_it_was_scrolled_to(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    for show_again in [show_again, show_again_early] {
        scroll_to(10, &editor, cx);
        show_again(&editor, cx);
        assert_eq!(top(&editor, cx), 10);
    }

    show_again_early(&editor, cx);
    show_again_early(&editor, cx);
    assert_eq!(
        top(&editor, cx),
        10,
        "it was left again before its diff was in"
    );

    show_again_early(&editor, cx);
    let document = editor.read_with(cx, |editor, _| editor.document.clone().unwrap());
    document.update(cx, edit_and_undo);
    assert_eq!(
        top(&editor, cx),
        10,
        "its text changed before its diff was in"
    );

    show_again_early(&editor, cx);
    editor.update_in(cx, |editor, window, cx| {
        editor.move_cursor(0, false, window, cx)
    });
    assert_eq!(top(&editor, cx), 0, "it left the cursor behind");
}

#[gpui::test]
async fn a_file_laid_out_another_way_shows_its_cursor(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    scroll_to(10, &editor, cx);
    editor.update(cx, |editor, cx| {
        let (document, place) = (editor.document.clone().unwrap(), editor.place());
        editor.set_document(None, cx);
        editor.set_mode(Mode::Changes, cx);
        document.update(cx, edit_and_undo);
        editor.set_document_at(Some(document), Some(place), cx);
    });
    assert!(cursor_in_view(&editor, cx), "it came back in another mode");

    cx.simulate_input("x");
    cx.run_until_parked();
    show_again(&editor, cx);
    scroll_to(0, &editor, cx);
    editor.update(cx, |editor, cx| editor.set_mode(Mode::File, cx));
    assert!(cursor_in_view(&editor, cx), "another mode was picked");
}

#[gpui::test]
async fn a_late_diff_that_folds_nothing_leaves_the_scroll_position(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
    scroll_to(10, &editor, cx);
    show_again_early(&editor, cx);
    assert_eq!(top(&editor, cx), 10);
}

#[gpui::test]
async fn a_file_shown_before_its_diff_is_known_waits_for_it_to_show_whole(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    // In one update, so the diff of what's typed isn't in yet.
    let retyped = |text: &str, cx: &mut VisualTestContext| {
        let folds = editor.update(cx, |editor, cx| {
            let document = editor.document.clone().unwrap();
            editor.set_document(None, cx);
            document.update(cx, |document, cx| {
                let end = document.text().len_bytes();
                match text {
                    "" => document.undo(cx).map(|_| ()),
                    text => document.edit(end..end, text, cx).map(|_| ()),
                }
            });
            editor.set_document(Some(document), cx);
            let fold = |row: &Row| matches!(row, Row::Fold { .. });
            editor.rows.iter().any(fold)
        });
        cx.run_until_parked();
        folds
    };
    assert!(retyped("x", cx), "the whole file showed first");
    assert_eq!(folds(&editor, cx), 1);

    retyped("", cx);
    assert_eq!(folds(&editor, cx), 0, "its last change is gone");
    assert!(cursor_in_view(&editor, cx));
}

#[gpui::test]
async fn a_file_settled_as_it_was_committed_shows_whole_once_its_not_conflicted(
    cx: &mut TestAppContext,
) {
    let (editor, cx) = conflicted_editor(cx).await;
    // Too low for the whole file.
    cx.simulate_resize(size(px(800.), px(100.)));
    cx.simulate_keystrokes(&secondary("end"));
    editor.update(cx, |editor, cx| {
        for conflict in 0..2 {
            let (ours, theirs) = (ConflictSide::Ours, ConflictSide::Theirs);
            editor.answer(conflict, ours, Some(Answer::Accepted), cx);
            editor.answer(conflict, theirs, Some(Answer::Dismissed), cx);
        }
        // Theirs also brought this in outside any conflict.
        let merged = "pub const MIN_FONT: f32 = 9.0;\n\n";
        let start = editor.text(cx).unwrap().to_string().find(merged).unwrap();
        editor.edit(start..start + merged.len(), "", cx);
    });
    cx.run_until_parked();
    show_again(&editor, cx);
    editor.update(cx, |editor, cx| {
        let document = editor.document().unwrap().read(cx);
        assert!(document.diff().changes.is_empty());
        assert_eq!(editor.laid_out_as(), Mode::Changes);
        editor.set_conflicted(true, cx);
        assert_eq!(editor.laid_out_as(), Mode::Changes);
    });

    scroll_to(0, &editor, cx);
    assert!(!cursor_in_view(&editor, cx));

    editor.update(cx, |editor, cx| editor.set_conflicted(false, cx));
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.laid_out_as()),
        Mode::File
    );
    assert!(cursor_in_view(&editor, cx));
}

#[gpui::test]
async fn a_conflicted_file_with_no_changes_or_markers_shows_whole(cx: &mut TestAppContext) {
    let (editor, cx) = unchanged_editor(cx).await;
    let conflicted = |cx: &mut VisualTestContext| {
        editor.update(cx, |editor, cx| editor.set_conflicted(true, cx))
    };
    conflicted(cx);
    assert_eq!(folds(&editor, cx), 0);

    scroll_to(10, &editor, cx);
    show_again(&editor, cx);
    conflicted(cx);
    assert_eq!(top(&editor, cx), 10);
}
