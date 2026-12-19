use gpui::TestAppContext;
use model::fixtures::{CONFLICTED_SAMPLE, FakeGit, HARBOR_ROOT};

use super::*;
use crate::{test_support::allow_whole_window, text_editing::TextEditing as _};

/// The other file the sample merge left a conflict in, which sorts first.
const OTHER: &str = "src/gui/layout.rs";

/// Stays inline: the cursor is drawn only in a focused editor, and picking a file by its row
/// leaves the focus outside the editor, so no flow sees where coming back landed.
#[gpui::test]
async fn picking_another_file_before_a_step_arrives_drops_the_step(cx: &mut TestAppContext) {
    allow_whole_window();
    cx.update(|cx| CONFLICT_LAYOUT.set(ConflictLayout::Inline, cx));
    let (view, _, _, cx) =
        crate::test_support::project_window_on(FakeGit::default(), HARBOR_ROOT, cx).await;
    let main_view = view.read_with(cx, |view, _| view.main_view().clone());
    main_view.update(cx, |main_view, cx| {
        main_view.half.editor.update(cx, |editor, cx| {
            editor.step_conflict(ConflictStep::Previous, cx);
        });
    });
    main_view.update(cx, |main_view, cx| {
        main_view.select_uncommitted_path(Path::new(OTHER), cx)
    });
    cx.run_until_parked();
    // Coming back to the file by hand lands on its first change, not the step's last conflict.
    main_view.update(cx, |main_view, cx| {
        main_view.select_uncommitted_path(Path::new(CONFLICTED_SAMPLE), cx);
    });
    cx.run_until_parked();
    let (left, line) = main_view.read_with(cx, |main_view, cx| {
        let editor = main_view.half.editor.read(cx);
        let text = editor.document().unwrap().read(cx).text();
        (
            editor.conflict_count(),
            text.byte_to_line(editor.selection().cursor()),
        )
    });
    assert_eq!(
        main_view.read_with(cx, |main_view, _| main_view
            .selected()
            .cloned()
            .unwrap()
            .path),
        Path::new(CONFLICTED_SAMPLE)
    );
    assert_eq!((left, line), (2, 2));
}
