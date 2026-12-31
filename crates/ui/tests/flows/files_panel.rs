use std::{path::Path, time::Duration};

use gpui::TestAppContext;
use model::{
    FileStatus, GitBackend as _,
    fixtures::{TARKKA, TARKKA_ROOT},
};

use crate::driver::{App, Area, Key, Window, joined};

/// The folder of palette.rs, the file the tarkka sample's Changes panel opens on.
const FOLDER: &str = "crates/components/src";

fn name_new_file(window: &mut Window, name: &str) {
    window.press(Key::NewFile);
    window.type_text(name);
    window.press(Key::Confirm);
}

#[gpui::test]
fn ctrl_n_creates_a_file_beside_the_open_one_and_opens_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    window.press(Key::NewFile);
    assert!(window.shows(&format!("new-file-in:{FOLDER}")));

    window.type_text("rows/new.rs");
    window.press(Key::Confirm);
    let path = format!("{FOLDER}/rows/new.rs");
    assert!(window.shows("row:new.rs"), "the tree doesn't list it");
    let changes = app.changes(TARKKA_ROOT);
    let status = changes.file(Path::new(&path)).map(|file| file.status());
    assert_eq!(status, Some(FileStatus::Untracked));
    assert!(
        !window.shows(&format!("new-file-in:{FOLDER}")),
        "the row stayed open"
    );
    assert!(window.shows_file("new.rs"));
    assert!(window.focus_is_in(Area::Editor));
}

#[gpui::test]
fn a_name_thats_taken_keeps_the_row_open_and_escape_closes_it(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let palette = format!("{FOLDER}/palette.rs");
    let text = app.file(TARKKA_ROOT, &palette);

    name_new_file(&mut window, "palette.rs");
    assert!(
        window.shows(&format!("new-file-in:{FOLDER}")),
        "the row closed"
    );
    assert!(window.shows("notice-tooltip:Couldn't create file"));
    assert!(window.shows("tag:UI"), "it was left to Git to refuse");
    assert_eq!(app.file(TARKKA_ROOT, &palette), text);

    window.press(Key::Dismiss);
    assert!(!window.shows(&format!("new-file-in:{FOLDER}")));
    assert!(!window.shows("notice-tooltip:Couldn't create file"));
}

#[gpui::test]
fn a_file_the_tree_doesnt_list_yet_is_refused_by_the_backend(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_changes(TARKKA);
    let unlisted = format!("{FOLDER}/unlisted.rs");
    app.outside_tarkka(|git| {
        let root = Path::new(TARKKA_ROOT);
        git.write_file(root, Path::new(&unlisted), b"kept\n")
            .unwrap();
    });

    name_new_file(&mut window, "unlisted.rs");
    assert!(
        window.shows(&format!("new-file-in:{FOLDER}")),
        "the row closed"
    );
    assert!(window.shows("notice-tooltip:Couldn't create file"));
    assert!(window.shows("tag:Git"));
    assert_eq!(app.file(TARKKA_ROOT, &unlisted), "kept\n");
}

#[gpui::test]
fn an_open_ignored_folder_stays_open_while_a_build_makes_it_again(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open_editor(TARKKA, "README.md");
    window.click("rail:Files");
    window.click("row:target");
    assert!(window.shows("row:CACHEDIR.TAG"));
    assert!(!window.shows("row:tarkka"), "a folder inside opened too");
    window.click("row:debug");
    assert!(window.shows("row:tarkka"));

    let root = Path::new(TARKKA_ROOT);
    window.deactivate();
    app.outside_tarkka(|git| {
        git.lose_file(root, "target/debug/tarkka");
        git.lose_file(root, "target/debug/build/tarkka.log");
    });
    window.activate();
    assert!(!window.shows("row:debug"));

    window.deactivate();
    app.outside_tarkka(|git| {
        git.create_file(root, Path::new("target/debug/new.log"))
            .unwrap()
    });
    window.activate();
    assert!(window.shows("row:new.log"));
}

#[gpui::test]
fn an_open_folder_that_becomes_ignored_opens_on_one_click(cx: &mut TestAppContext) {
    let root = Path::new(TARKKA_ROOT);
    let mut app = App::new(cx);
    app.outside_tarkka(|git| git.create_file(root, Path::new("dist/app.js")).unwrap());
    let mut window = app.open_editor(TARKKA, "README.md");
    window.click("rail:Files");
    window.click("row:dist");
    assert!(window.shows("row:app.js"));

    window.deactivate();
    app.outside_tarkka(|git| git.ignore_folder(root, "dist"));
    window.activate();
    assert!(!window.shows("row:app.js"));
    window.click("row:dist");
    assert!(window.shows("row:app.js"));
}

/// colors.rs, in crates/theme/src, shows in the Files panel once it's been opened.
fn files_panel_at_colors(window: &mut Window) {
    window.click("row:colors.rs");
    window.click("rail:Files");
}

#[gpui::test]
fn the_tree_menu_names_a_new_file_in_the_folder_clicked_or_beside_the_file(
    cx: &mut TestAppContext,
) {
    let mut window = App::new(cx).open_changes(TARKKA);
    files_panel_at_colors(&mut window);
    window.pick_in_menu("row:crates", "New file");
    assert!(window.shows("new-file-in:crates"), "from the folder");
    window.press(Key::Dismiss);

    window.pick_in_menu("row:colors.rs", "New file");
    assert!(
        window.shows(&format!("new-file-in:{}", joined("crates/theme/src"))),
        "from the file"
    );
}

#[gpui::test]
fn copy_path_copies_the_path_of_the_row_right_clicked(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    files_panel_at_colors(&mut window);
    window.pick_in_menu("row:colors.rs", "Copy path");
    assert_eq!(
        window.clipboard(),
        Some(joined("crates/theme/src/colors.rs"))
    );
    assert!(!window.shows("menu-item:Copy path"), "the menu stayed open");
}

#[gpui::test]
fn a_file_or_folder_opens_in_the_file_manager(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    files_panel_at_colors(&mut window);
    for (row, path) in [
        ("row:colors.rs", "crates/theme/src/colors.rs"),
        ("row:crates", "crates"),
    ] {
        window.pick_in_menu(row, "Open in Finder");
        let shown = Path::new(TARKKA_ROOT).join(path);
        assert_eq!(window.in_file_manager(), Some(shown));
    }
}

#[gpui::test]
fn a_file_undo_brings_back_is_listed_again(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.user_settings("editor.save = \"auto\"\n");
    let mut window = app.open_editor(TARKKA, "README.md");
    window.deactivate();
    app.outside_tarkka(|git| git.lose_file(Path::new(TARKKA_ROOT), "README.md"));
    window.activate();
    window.click("rail:Files");
    assert!(!window.shows("row:README.md"));

    window.click("content");
    window.press(Key::Undo);
    window.wait(Duration::from_secs(2));
    assert!(app.on_disk(TARKKA_ROOT, "README.md"));
    assert!(window.shows("row:README.md"));
}
