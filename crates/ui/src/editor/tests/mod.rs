mod blame;
mod caret;
mod conflicts;
mod definition;
mod editing;
mod find;
mod hover;
mod lines;
mod menu;
mod own_text;
mod pane_view;
mod saving;
mod selection;
mod syntax;
mod unchanged;
mod vertical;

use std::{path::Path, sync::Arc, time::Duration};

use gpui::{AppContext as _, TestAppContext, VisualTestContext, size};
use model::{
    FileKey, Source,
    fixtures::{self, CONFLICTED_SAMPLE, FakeGit, FakeLanguageServers, HARBOR_ROOT, TARKKA_ROOT},
};

use super::*;
use crate::test_support::{px, run_frames, secondary};

const PATH: &str = "crates/theme/src/colors.rs";

/// Opens tarkka's sample file at `path`, focused, with the cursor at its start.
async fn editor_on<'a>(
    source: Source,
    path: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
    editor_in(TARKKA_ROOT, source, path, cx).await
}

/// Opens a file of the repository at `root`.
async fn editor_in<'a>(
    root: &str,
    source: Source,
    path: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
    editor_with(FakeGit::default(), root, source, path, cx).await
}

async fn editor_with<'a>(
    git: FakeGit,
    root: &str,
    source: Source,
    path: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
    crate::test_support::init(cx);
    let git = Arc::new(git);
    let projects = cx.new(|cx| {
        let mut projects = fixtures::trusting(git.clone());
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
        projects
    });
    let key = FileKey {
        source,
        path: path.into(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(root.into(), key.clone(), cx)
    });
    let document = open.await.document().cloned();
    let (editor, cx) = cx.add_window_view(|window, cx| {
        Editor::new(Scope::Everywhere, window, cx).blames(projects, root.into(), cx)
    });
    editor.update_in(cx, |editor, window, cx| {
        editor.set_document(document, cx);
        editor.move_cursor(0, false, window, cx);
        window.focus(&editor.focus_handle, cx);
    });
    cx.run_until_parked();
    (editor, git, cx)
}

async fn editor(cx: &mut TestAppContext) -> (Entity<Editor>, Arc<FakeGit>, &mut VisualTestContext) {
    editor_on(Source::Uncommitted, PATH, cx).await
}

fn text(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
    editor.read_with(cx, |editor, cx| editor.text(cx).unwrap().to_string())
}

#[gpui::test]
async fn a_document_shown_again_at_its_place_has_its_cursor_and_scroll_back(
    cx: &mut TestAppContext,
) {
    let (editor, _, cx) = editor(cx).await;
    editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
    cx.simulate_keystrokes("down down end");
    editor.update_in(cx, |editor, _, cx| {
        editor.list.scroll_to(ListOffset {
            item_ix: 20,
            offset_in_item: Pixels::ZERO,
        });
        cx.notify();
    });
    cx.run_until_parked();
    let (document, place) =
        editor.read_with(cx, |editor, _| (editor.document.clone(), editor.place()));
    editor.update_in(cx, |editor, _, cx| {
        editor.set_document(None, cx);
        editor.set_document_at(document, Some(place.clone()), cx);
    });
    cx.run_until_parked();
    assert_eq!(editor.read_with(cx, |editor, _| editor.place()), place);
}

#[gpui::test]
async fn a_file_opens_on_its_first_change_and_as_much_above_it_as_fits(cx: &mut TestAppContext) {
    let path = "crates/ui/src/root.rs";
    let (editor, _, cx) = editor_on(Source::Uncommitted, path, cx).await;
    editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
    let document = editor.read_with(cx, |editor, _| editor.document.clone());
    let mut open_in = |height: Pixels| {
        cx.simulate_resize(size(px(1200.), height));
        editor.update_in(cx, |editor, _, cx| {
            editor.set_document(None, cx);
            editor.set_document(document.clone(), cx);
        });
        run_frames(cx, Duration::from_millis(20));
        editor.read_with(cx, |editor, cx| {
            let change = editor.cursor_row(cx).unwrap();
            let view = editor.list.viewport_bounds();
            let shown = editor.list.bounds_for_item(change).is_some_and(|change| {
                change.top() >= view.top() && change.bottom() <= view.bottom()
            });
            assert!(shown, "row {change} in {height}");
            editor.list.logical_scroll_top().item_ix
        })
    };
    assert_eq!(open_in(px(1200.)), 0);
    assert!(open_in(px(300.)) > 0);
}

fn retype(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(&secondary("a"));
    cx.simulate_input(text);
}

/// The sample file a merge left two conflicts in.
async fn conflicted_editor(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let source = Source::Uncommitted;
    let (editor, _, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
    editor.update(cx, |editor, cx| editor.set_conflicted(true, cx));
    (editor, cx)
}

/// As the conflict screen shows the file, with its two sides beside the result.
async fn three_panes_editor(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let source = Source::Uncommitted;
    let (editor, git, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
    let projects = cx.new(|_| fixtures::trusting(git));
    let (root, path) = (Path::new(HARBOR_ROOT), Path::new(CONFLICTED_SAMPLE));
    let read = projects.update(cx, |projects, cx| {
        projects.open_conflict_sides(root, path, cx)
    });
    let sides = read.await.unwrap();
    editor.update(cx, |editor, cx| {
        editor.on_conflict_screen = true;
        editor.set_conflicted(true, cx);
        editor.set_conflict_sides(sides.documents(), cx);
    });
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.shows_panes()));
    (editor, cx)
}

fn side_labels(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    editor.read_with(cx, |editor, _| {
        let label = |row: &&Row| matches!(row, Row::SideLabel { .. });
        editor.rows.iter().filter(label).count()
    })
}
