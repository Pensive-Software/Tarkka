use gpui::{TestAppContext, VisualTestContext};
use model::{
    GitBackend as _,
    fixtures::{self, FakeGit, TARKKA_ROOT},
};

use super::*;
use crate::{
    test_support::{ProjectWindow, allow_whole_window},
    text_editing::TextEditing as _,
};

/// A window on the tarkka sample's view, with the fake Git it reads.
async fn project_window(cx: &mut TestAppContext) -> ProjectWindow<'_> {
    crate::test_support::project_window_on(FakeGit::default(), TARKKA_ROOT, cx).await
}

/// Stays inline: the sample language server only answers with a definition in the file it's
/// asked about, so no click reaches one in another file.
#[gpui::test]
async fn a_definition_in_another_file_opens_it_with_the_cursor_there(cx: &mut TestAppContext) {
    allow_whole_window();
    let (view, _, git, cx) = project_window(cx).await;
    let key = FileKey {
        source: Source::Uncommitted,
        path: fixtures::LANGUAGE_SAMPLE.into(),
    };
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    let editor = main_view.read_with(cx, |main_view, _| main_view.editor().clone());
    let model::Version::Text(text) = git.read_file(Path::new(TARKKA_ROOT), &key.path).unwrap()
    else {
        panic!("the sample is text");
    };
    let offset = text.find("fn shorten").unwrap() + "fn ".len();
    editor.update_in(cx, |editor, window, cx| {
        let definition = model::Definition {
            path: key.path.clone(),
            offset,
        };
        editor.show_definition(definition, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        main_view.read_with(cx, |main_view, _| main_view.selected().cloned()),
        Some(key.clone())
    );
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.document().unwrap().read(cx).key(), &key);
        assert_eq!(editor.selection().cursor(), offset);
    });
}

fn uncommitted(view: &Entity<ProjectView>, index: usize, cx: &mut VisualTestContext) -> FileKey {
    view.read_with(cx, |view, cx| FileKey {
        source: Source::Uncommitted,
        path: view.worktree.changes(cx).uncommitted[index].path.clone(),
    })
}

fn select(view: &Entity<ProjectView>, key: &FileKey, cx: &mut VisualTestContext) {
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    main_view.update(cx, |main_view, cx| main_view.select(key.clone(), None, cx));
    cx.run_until_parked();
}

/// Stays inline: the cursor is drawn only in a focused editor, and every way a flow has back
/// into the file moves the cursor or leaves the focus outside the editor.
#[gpui::test]
async fn a_tab_shows_its_file_where_the_editor_left_it(cx: &mut TestAppContext) {
    allow_whole_window();
    let (view, _, _, cx) = project_window(cx).await;
    let (first, second) = (uncommitted(&view, 0, cx), uncommitted(&view, 1, cx));
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    let editor = main_view.read_with(cx, |main_view, _| main_view.editor().clone());
    let place = |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.place());
    select(&view, &first, cx);
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    cx.simulate_keystrokes("down down");
    let left = place(cx);
    select(&view, &second, cx);
    assert_ne!(place(cx), left);
    select(&view, &first, cx);
    assert_eq!(place(cx), left);
}
