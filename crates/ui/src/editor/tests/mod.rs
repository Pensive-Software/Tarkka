mod conflicts;
mod definition;
mod editing;
mod find;
mod hover;
mod lines;
mod own_text;
mod pane_view;
mod saving;
mod syntax;
mod vertical;

use std::{path::Path, sync::Arc};

use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use model::{
    FileKey, Source,
    fixtures::{self, CONFLICTED_SAMPLE, FakeGit, FakeLanguageServers, HARBOR_ROOT, TARKKA_ROOT},
};

use super::*;
use crate::test_support::secondary;

const PATH: &str = "crates/theme/src/colors.rs";

/// An editor in a window, focused, on tarkka's sample file at `path` from `source`, with the
/// cursor at its start.
async fn editor_on<'a>(
    source: Source,
    path: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
    editor_in(TARKKA_ROOT, source, path, cx).await
}

/// [`editor_on`] a sample file of the repository at `root`.
async fn editor_in<'a>(
    root: &str,
    source: Source,
    path: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
    crate::test_support::init(cx);
    let git = Arc::new(FakeGit::default());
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
    let (editor, cx) = cx.add_window_view(|window, cx| Editor::new(Scope::Everywhere, window, cx));
    editor.update_in(cx, |editor, window, cx| {
        editor.set_document(document, cx);
        editor.move_cursor(0, false, window, cx);
        window.focus(&editor.focus_handle, cx);
    });
    cx.run_until_parked();
    (editor, git, cx)
}

/// [`editor_on`] the uncommitted colors file.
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

/// Replaces the editor's text with `text`, as selecting everything and typing it does.
fn retype(text: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(&secondary("a"));
    cx.simulate_input(text);
}

/// An editor on the sample file a merge left two conflicts in, told that it's conflicted as
/// the project view tells it.
async fn conflicted_editor(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let source = Source::Uncommitted;
    let (editor, _, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
    editor.update(cx, |editor, cx| editor.set_conflicted(true, cx));
    (editor, cx)
}

/// [`conflicted_editor`] with the file's two sides read, so it shows three panes.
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
