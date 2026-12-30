use std::{path::Path, sync::Arc};

use components::COPIED_FOR;
use gpui::TestAppContext;
use model::{
    GitBackend as _,
    fixtures::{
        FakeForge, HARBOR, HARBOR_ROOT, RefusedWrite, TARKKA, TARKKA_ROOT, pull_requests::busy,
    },
};

use crate::{
    driver::{App, Key, Window},
    reading::comment_saying,
};

const ROW: &str = "crates/components/src/palette/row.rs";
const SCOPE: &str = "crates/components/src/palette/scope.rs";
const LAYOUT: &str = "src/gui/layout.rs";

fn type_in(window: &mut Window, path: &str) {
    window.open_in_editor(path.rsplit('/').next().unwrap());
    window.click("content");
    window.type_text("TYPED");
}

/// Tarkka's window under `save`, the user's setting for saving, with each of `paths` typed in.
fn typed_in(save: &str, paths: &[&str], cx: &mut TestAppContext) -> (App, Window) {
    let mut app = App::new(cx);
    app.user_settings(&format!("editor.save = \"{save}\"\n"));
    let mut window = app.open_changes(TARKKA);
    for path in paths {
        type_in(&mut window, path);
    }
    (app, window)
}

fn saved(app: &App, root: &str, path: &str) -> bool {
    app.file(root, path).contains("TYPED")
}

#[gpui::test]
fn save_saves_every_file_and_quits(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[ROW, SCOPE], cx);
    window.close();
    assert!(window.is_open(), "it closed before asking");
    assert!(!saved(&app, TARKKA_ROOT, ROW));
    window.click("button:Save both");
    assert!(!window.is_open());
    for path in [ROW, SCOPE] {
        assert!(saved(&app, TARKKA_ROOT, path), "{path} wasn't saved");
    }
}

#[gpui::test]
fn dont_save_quits_and_leaves_the_file_alone(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[ROW], cx);
    window.close();
    window.click("button:Don't save");
    assert!(!window.is_open());
    assert!(!saved(&app, TARKKA_ROOT, ROW));
}

#[gpui::test]
fn cancel_keeps_the_window_and_the_edits(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("manual", &[ROW], cx);
    window.close();
    // Asking to close it again is no answer.
    window.close();
    assert!(window.shows("button:Don't save"));
    window.press(Key::Dismiss);
    assert!(window.is_open());
    assert!(!window.shows("button:Don't save"));
    assert!(!saved(&app, TARKKA_ROOT, ROW));
    window.close();
    window.click("button:Save");
    assert!(saved(&app, TARKKA_ROOT, ROW), "the edits went");
}

#[gpui::test]
fn under_auto_saving_it_saves_what_was_just_typed_and_quits(cx: &mut TestAppContext) {
    let (app, mut window) = typed_in("auto", &[ROW], cx);
    assert!(!saved(&app, TARKKA_ROOT, ROW), "it saved before closing");
    window.close();
    assert!(!window.is_open());
    assert!(saved(&app, TARKKA_ROOT, ROW));
}

#[gpui::test]
fn only_the_last_window_asks_and_about_every_project(cx: &mut TestAppContext) {
    let (mut app, mut tarkka) = typed_in("manual", &[ROW], cx);
    let mut harbor = app.open_changes(HARBOR);
    type_in(&mut harbor, LAYOUT);
    tarkka.close();
    assert!(!tarkka.is_open());
    harbor.close();
    assert!(harbor.is_open());
    harbor.click("button:Save both");
    assert!(!harbor.is_open());
    assert!(saved(&app, TARKKA_ROOT, ROW));
    assert!(saved(&app, HARBOR_ROOT, LAYOUT));
}

#[gpui::test]
fn dont_save_still_saves_a_project_under_auto_saving(cx: &mut TestAppContext) {
    let (mut app, mut tarkka) = typed_in("auto", &[], cx);
    app.project_settings(HARBOR, "editor.save = \"manual\"\n");
    let mut harbor = app.open_changes(HARBOR);
    type_in(&mut harbor, LAYOUT);
    harbor.close();
    type_in(&mut tarkka, ROW);
    tarkka.close();
    // The one file it asks about is harbor's.
    tarkka.click("button:Don't save");
    assert!(!tarkka.is_open());
    assert!(saved(&app, TARKKA_ROOT, ROW));
    assert!(!saved(&app, HARBOR_ROOT, LAYOUT));
}

#[gpui::test]
fn a_save_that_fails_asks_before_the_edits_are_lost(cx: &mut TestAppContext) {
    let ways: [fn(&mut App); 2] = [
        |app| {
            app.outside_tarkka(|git| {
                git.write_file(Path::new(TARKKA_ROOT), Path::new(ROW), b"elsewhere")
                    .unwrap()
            })
        },
        |app| app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save))),
    ];
    for save in ["manual", "auto"] {
        for fail_saves in ways {
            let (mut app, mut window) = typed_in(save, &[ROW], cx);
            fail_saves(&mut app);
            let try_to_quit = |window: &mut Window| {
                window.close();
                if save == "manual" {
                    window.click("button:Save");
                }
            };
            try_to_quit(&mut window);
            window.press(Key::Dismiss);
            assert!(window.is_open());
            try_to_quit(&mut window);
            window.click("button:Quit without saving");
            assert!(!window.is_open());
            assert!(!saved(&app, TARKKA_ROOT, ROW));
        }
    }
}

#[gpui::test]
fn quitting_with_no_window_closed_saves_only_under_auto_saving(cx: &mut TestAppContext) {
    let (mut app, _window) = typed_in("auto", &[ROW], cx);
    app.quit_from_outside();
    assert!(saved(&app, TARKKA_ROOT, ROW));

    let (mut app, _window) = typed_in("manual", &[ROW], cx);
    app.quit_from_outside();
    assert!(!saved(&app, TARKKA_ROOT, ROW));
}

#[gpui::test]
fn a_comment_is_copied_before_quitting(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    comment_saying("Why this one?", &mut window);
    window.close();
    window.press(Key::Dismiss);
    assert!(window.is_open(), "it closed though it was canceled");

    window.close();
    window.click("button:Copy as prompt");
    assert!(window.is_open(), "it closed before the comment was pasted");
    assert!(window.clipboard().unwrap().contains("Why this one?"));
    window.press(Key::Dismiss);
    window.close();
    window.click("button:Copy as prompt");
    window.click("button:Quit");
    assert!(!window.is_open());
}

#[gpui::test]
fn a_review_summary_is_copied_before_quitting(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut window = App::new(cx).with_forge(forge).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    let newest = busy().open.into_iter().max_by_key(|pull| pull.updated);
    window.click(&format!("pull:{}", newest.unwrap().number));
    window.click("button:Submit review");
    window.type_text("Nearly there.");
    window.close();
    window.click("button:Copy as prompt");
    assert!(window.clipboard().unwrap().contains("Nearly there."));
    window.click("button:Quit");
    assert!(!window.is_open());
}

#[gpui::test]
fn dont_copy_quits_and_leaves_the_clipboard_alone(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    comment_saying("Why this one?", &mut window);
    window.close();
    window.click("button:Don't copy");
    assert!(!window.is_open());
    assert_eq!(window.clipboard(), None);
}

#[gpui::test]
fn quitting_asks_about_copied_comments_only_once_undo_brought_them_back(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    comment_saying("Why this one?", &mut window);
    window.click("button:Comments 1");
    window.click("button:Copy and discard 1");
    assert!(window.clipboard().unwrap().contains("Why this one?"));
    window.press(Key::Undo);
    window.close();
    window.press(Key::Dismiss);
    assert!(window.is_open(), "it lost the comment");

    // Until the button says Copy again.
    window.wait(COPIED_FOR);
    window.click("button:Comments 1");
    window.click("button:Copy and discard 1");
    window.close();
    assert!(!window.is_open(), "it asked about a copied comment");
}

#[gpui::test]
fn comments_of_every_project_are_copied_with_where_they_are(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut tarkka = app.open_changes(TARKKA);
    comment_saying("On tarkka", &mut tarkka);
    let mut harbor = app.open_changes(HARBOR);
    comment_saying("On harbor", &mut harbor);
    tarkka.close();
    assert!(!tarkka.is_open(), "only the last window asks");
    harbor.close();
    harbor.click("button:Copy both as prompt");
    let copied = harbor.clipboard().unwrap();
    for (root, text) in [(TARKKA_ROOT, "On tarkka"), (HARBOR_ROOT, "On harbor")] {
        let its = copied.split("In ").find(|part| part.starts_with(root));
        assert!(its.unwrap().contains(text), "{copied}");
    }
}

/// However the question about the files is answered, the comments are asked about next.
#[gpui::test]
fn comments_are_asked_about_after_unsaved_files(cx: &mut TestAppContext) {
    for (answer, refused) in [
        ("Save", false),
        ("Don't save", false),
        ("Quit without saving", true),
    ] {
        let mut app = App::new(cx);
        app.user_settings("editor.save = \"manual\"\n");
        let mut window = app.open_changes(TARKKA);
        comment_saying("Why this one?", &mut window);
        type_in(&mut window, ROW);
        window.close();
        assert!(!window.shows("button:Don't copy"), "{answer}");
        if refused {
            app.outside_tarkka(|git| git.refuse_writes(Some(RefusedWrite::Save)));
            window.click("button:Save");
        }
        window.click(&format!("button:{answer}"));
        assert!(window.is_open(), "{answer} lost the comment");
        window.click("button:Don't copy");
        assert!(!window.is_open(), "{answer}");
    }
}
