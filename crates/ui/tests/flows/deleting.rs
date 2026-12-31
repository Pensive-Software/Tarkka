use std::path::Path;

use gpui::TestAppContext;
use model::{
    FileStatus, Staging,
    fixtures::{TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Key, Window};

const COLORS: &str = "crates/theme/src/colors.rs";
const ROW: &str = "crates/components/src/palette/row.rs";

fn delete(window: &mut Window, name: &str) {
    window.pick_in_menu(&format!("row:{name}"), "Delete");
}

fn is_staged_as_deleted(app: &App, path: &str) -> bool {
    let changes = app.changes(TARKKA_ROOT);
    let file = changes.file(Path::new(path));
    file.is_some_and(|it| (it.status(), it.staging()) == (FileStatus::Deleted, Staging::Staged))
}

#[gpui::test]
fn a_deleted_file_comes_back_by_discarding_that(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "README.md");
    window.click("rail:Files");
    delete(&mut window, "README.md");
    assert!(is_staged_as_deleted(&app, "README.md"));
    assert!(!window.shows("tab:README.md"));
    assert!(!window.shows("row:README.md"));

    window.click("rail:Changes");
    window.pick_in_menu("row:README.md", "Discard changes");
    assert!(app.on_disk(TARKKA_ROOT, "README.md"));
}

#[gpui::test]
fn a_changed_file_is_deleted_in_the_changes_panel(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    delete(&mut window, "colors.rs");
    assert!(is_staged_as_deleted(&app, COLORS));
    window.right_click("row:colors.rs");
    assert!(window.shows("menu-item:Discard changes"));
    assert!(!window.shows("menu-item:Delete"), "it's already gone");
}

#[gpui::test]
fn a_new_file_deleted_in_the_files_panel_offers_undo(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "row.rs");
    window.click("rail:Files");
    delete(&mut window, "row.rs");
    assert!(!app.on_disk(TARKKA_ROOT, ROW));
    window.click("undo-discard");
    assert!(app.on_disk(TARKKA_ROOT, ROW));
}

#[gpui::test]
fn a_folder_goes_with_edits_that_arent_saved(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.user_settings("editor.save = \"manual\"\n");
    let mut window = app.open_editor(TARKKA, "colors.rs");
    window.click("content");
    window.type_text("TYPED");
    window.click("rail:Files");
    delete(&mut window, "theme/src");
    assert!(is_staged_as_deleted(&app, COLORS));
    assert!(!window.shows("tab:colors.rs"));
    assert!(!window.shows("row:theme/src"));
}

#[gpui::test]
fn a_file_in_an_ignored_folder_opens_and_is_deleted(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "README.md");
    window.click("rail:Files");
    window.click("row:target");
    window.click("row:CACHEDIR.TAG");
    assert!(window.shows_file("CACHEDIR.TAG"));

    delete(&mut window, "CACHEDIR.TAG");
    assert!(!app.on_disk(TARKKA_ROOT, "target/CACHEDIR.TAG"));
    assert!(app.on_disk(TARKKA_ROOT, "target/debug/tarkka"));
    assert!(!window.shows("row:CACHEDIR.TAG"));
    assert!(!window.shows("tab:CACHEDIR.TAG"));
}

#[gpui::test]
fn an_untrusted_project_asks_before_it_deletes(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "README.md");
    app.trust_none();
    window.press(Key::Dismiss);
    window.click("rail:Files");
    delete(&mut window, "README.md");
    assert!(app.on_disk(TARKKA_ROOT, "README.md"));

    window.click("trust-repository");
    assert!(!app.on_disk(TARKKA_ROOT, "README.md"));
}
